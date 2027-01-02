//! Masks while they are made. One lies in the photo as its file is, in parts of its longer side; whoever moves it sees it
//! in the frame of the crop, which is turned, straightened and tilted against that.

use std::f64::consts::TAU;
use std::iter;

use elea_protocol::{
    BrightnessRange, CIRCLE_RADII, CropArea, MASK_REACH, MAX_AMOUNT, MAX_MASKS, MAX_PARTS, MAX_SHAPES, MAX_SUBJECTS,
    MIN_GRADIENT, Mask, MaskAdjustments, MaskCircle, MaskGradient, MaskPart, MaskShape, MaskSubject, PhotoEdit,
    Projection, SubjectKind,
};

use crate::colour::Setting;

/// Where a new gradient begins and ends in what the crop leaves, from its top, and how large a new circle is and how
/// softly it ends.
const NEW_GRADIENT: [f64; 2] = [0.15, 0.6];
const NEW_CIRCLE: f64 = 0.25;
const NEW_FEATHER: f64 = 50.0;
const HALF_TURN: f64 = 180.0;
/// The corners an ellipse is drawn with.
const CORNERS: u8 = 72;

/// What a mask can change, in the order in which it is offered.
pub const MASK_SETTINGS: [Setting; 12] = [
    Setting::Exposure,
    Setting::Contrast,
    Setting::Highlights,
    Setting::Shadows,
    Setting::Whites,
    Setting::Blacks,
    Setting::Temperature,
    Setting::Tint,
    Setting::Saturation,
    Setting::Texture,
    Setting::Clarity,
    Setting::Dehaze,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskKind {
    Gradient,
    Circle,
    Brush,
    Subject,
    /// All around the subject.
    Background,
    Sky,
    /// Everything but the sky.
    AroundSky,
    /// One of the persons in the photo.
    Person,
    /// Everything but one of them.
    AroundPerson,
    /// All persons the server found together.
    Everyone,
    /// All but them.
    AroundEveryone,
}

/// What a mask of a photo is called: its kind, and its number among those of that kind, from 1 on. That of a person is
/// the number of the person, which all but them has as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskName {
    pub kind: MaskKind,
    pub number: usize,
}

/// One shape of a mask, by the place of the mask and its own: 0 is that of the mask itself, those of its parts follow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShapePlace {
    pub mask: usize,
    pub shape: usize,
}

/// What a further shape does to those before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joining {
    Add,
    Subtract,
    /// Leaves only what lies within it, which is the same as taking away all around it.
    Within,
}

/// What a shape of a mask is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShapeName {
    pub kind: MaskKind,
    /// `None` for the first one, which there is nothing before.
    pub joining: Option<Joining>,
    /// Among those of the same name, from 1 on; `None` when it is the only one.
    pub number: Option<usize>,
    pub is_around: bool,
}

/// What is in the way of a further mask or shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Full {
    /// There are as many masks as can be.
    Masks,
    /// The mask has as many shapes as one can have.
    Parts,
    /// All masks together have as many as they can.
    Shapes,
    /// The masks are of as many subjects and skies as they can, and of none of this kind.
    Subjects,
    /// The mask is of the subject and this is the sky, or the other way round.
    OtherSubject,
}

/// The two ends of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradientEnd {
    /// Up to where it is whole.
    From,
    /// From where on there is nothing of it.
    To,
}

/// The two radii of a circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radius {
    Width,
    Height,
}

/// What a mask is dragged by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskGrip {
    Whole,
    End(GradientEnd),
    Side(Radius),
    /// Any place on the edge of a circle, which keeps its shape.
    Edge,
    /// What turns a circle.
    Turn,
}

/// The shape of a mask in the frame of the crop.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaskOutline {
    /// Its middle, then the two ends of a gradient or the left, right, lower and upper side of a circle. None without a
    /// shape.
    pub grips: Vec<[f64; 2]>,
    /// The two ends of a line across a gradient through each of these, or the outline of a circle and the one within
    /// which all of it is, in as many points each.
    pub lines: Vec<[f64; 2]>,
}

/// Leads from a place of a mask to the frame of the crop, in pixels of the photo, and back.
#[derive(Debug, Clone, Copy)]
pub struct MaskMap {
    there: Projection,
    back: Projection,
    /// The longer side of the photo.
    long: f64,
}

impl MaskMap {
    /// Of a photo of `width` x `height` pixels as displayed that is turned and tilted as in `edit`.
    #[must_use]
    pub fn of(edit: &PhotoEdit, width: f64, height: f64) -> Self {
        Self { there: edit.projection(width, height), back: edit.source(width, height), long: width.max(height) }
    }

    /// Where a place of a mask is in the frame.
    #[must_use]
    pub fn to_frame(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        self.there.point(x * self.long, y * self.long).into()
    }

    /// The place at a point of the frame, no further away than one may lie.
    #[must_use]
    pub fn to_photo(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        within_reach(<[f64; 2]>::from(self.back.point(x, y)).map(|side| side / self.long))
    }

    /// How many pixels of the frame the longer side of the photo would have if it were as large everywhere as at this
    /// point.
    #[must_use]
    pub fn scale_at(&self, [x, y]: [f64; 2]) -> f64 {
        let [across, down] = self.back.slopes(x, y);
        self.long / (across[0] * down[1] - across[1] * down[0]).abs().sqrt()
    }

    /// Two points of the frame on the line at right angles to a gradient, as it is in the photo, through a `place` there,
    /// `reach` away from that to either side.
    #[must_use]
    pub fn line_across(&self, MaskGradient { from, to }: &MaskGradient, place: [f64; 2], reach: f64) -> [[f64; 2]; 2] {
        // Beside the place, since a perspective has no points far away.
        let length = (to[0] - from[0]).hypot(to[1] - from[1]) * 100.0;
        let beside = [place[0] + (from[1] - to[1]) / length, place[1] + (to[0] - from[0]) / length];
        let ([x, y], [beside_x, beside_y]) = (self.to_frame(place), self.to_frame(beside));
        let part = reach / (beside_x - x).hypot(beside_y - y);
        [-part, part].map(|part| [x + (beside_x - x) * part, y + (beside_y - y) * part])
    }
}

/// What the masks of a photo are called.
#[must_use]
pub fn mask_name(masks: &[Mask], index: usize) -> Option<MaskName> {
    let mask = masks.get(index)?;
    let kind = kind_of(mask);
    let number = match &mask.subject {
        Some(subject) if subject.kind == SubjectKind::Person => number_of_person(masks, subject),
        _ => masks[..=index].iter().filter(|mask| kind_of(mask) == kind).count(),
    };
    Some(MaskName { kind, number })
}

/// Among the persons that masks are named after, in the order of their first masks.
fn number_of_person(masks: &[Mask], person: &MaskSubject) -> usize {
    let mut before: Vec<_> = masks
        .iter()
        .filter_map(|mask| mask.subject.as_ref())
        .take_while(|subject| *subject != person)
        .filter(|subject| subject.kind == SubjectKind::Person)
        .map(|subject| &subject.map)
        .collect();
    before.sort_unstable();
    before.dedup();
    before.len() + 1
}

#[must_use]
pub fn kind_of(mask: &Mask) -> MaskKind {
    kind_of_shape(&mask.shape(), mask.inverted)
}

#[must_use]
pub fn kind_of_part(part: &MaskPart) -> MaskKind {
    kind_of_shape(&part.shape(), is_part_around(part))
}

fn kind_of_shape(shape: &MaskShape<'_>, is_around: bool) -> MaskKind {
    match (shape.gradient, shape.circle, shape.subject) {
        (Some(_), ..) => MaskKind::Gradient,
        (_, Some(_), _) => MaskKind::Circle,
        (_, _, Some(subject)) => kind_of_subject(subject.kind, is_around),
        _ => MaskKind::Brush,
    }
}

pub(crate) fn kind_of_subject(kind: SubjectKind, is_around: bool) -> MaskKind {
    match (kind, is_around) {
        (SubjectKind::Subject, false) => MaskKind::Subject,
        (SubjectKind::Subject, true) => MaskKind::Background,
        (SubjectKind::Sky, false) => MaskKind::Sky,
        (SubjectKind::Sky, true) => MaskKind::AroundSky,
        (SubjectKind::Person, false) => MaskKind::Person,
        (SubjectKind::Person, true) => MaskKind::AroundPerson,
        (SubjectKind::Everyone, false) => MaskKind::Everyone,
        (SubjectKind::Everyone, true) => MaskKind::AroundEveryone,
    }
}

#[must_use]
pub fn joining_of(part: &MaskPart) -> Joining {
    match (part.subtracts, part.inverted) {
        (false, _) => Joining::Add,
        (true, false) => Joining::Subtract,
        (true, true) => Joining::Within,
    }
}

#[must_use]
pub fn joined_as(part: MaskPart, joining: Joining) -> MaskPart {
    MaskPart { subtracts: joining != Joining::Add, inverted: joining == Joining::Within, ..part }
}

/// A shape as a part that adds to a mask.
pub(crate) fn part_of(shape: MaskShape<'_>) -> MaskPart {
    let MaskShape { gradient, circle, subject, strokes, inverted } = shape;
    let (gradient, circle, subject) = (gradient.copied(), circle.copied(), subject.cloned());
    MaskPart { subtracts: false, inverted, gradient, circle, subject, strokes: strokes.to_vec() }
}

/// A shape of a mask as a mask of its own, without what it does to those before it.
#[must_use]
pub fn shape_at(mask: &Mask, shape: usize) -> Option<Mask> {
    let MaskPart { gradient, circle, subject, strokes, inverted, .. } = part_of(mask.shapes().nth(shape)?);
    Some(Mask { gradient, circle, subject, strokes, inverted, ..Mask::default() })
}

/// The mask with a shape in the place of one it has, which does the same to those before it.
#[must_use]
pub fn with_shape(mut mask: Mask, shape: usize, alone: Mask) -> Mask {
    let Mask { gradient, circle, subject, strokes, inverted, .. } = alone;
    let Some(index) = shape.checked_sub(1) else {
        return Mask { gradient, circle, subject, strokes, inverted, ..mask };
    };
    if let Some(part) = mask.parts.get_mut(index) {
        *part = MaskPart { subtracts: part.subtracts, inverted, gradient, circle, subject, strokes };
    }
    mask
}

/// The mask with a further shape, given as a mask of its own. Only one that is added may be all around it.
#[must_use]
pub fn with_further(mut mask: Mask, alone: Mask, joining: Joining) -> Mask {
    let Mask { gradient, circle, subject, strokes, inverted, .. } = alone;
    let part = joined_as(MaskPart { gradient, circle, subject, strokes, ..MaskPart::default() }, joining);
    mask.parts.push(MaskPart { inverted: part.inverted || (joining == Joining::Add && inverted), ..part });
    mask
}

/// The mask at a place, which a stroke may begin there: as a mask after the last one, or as its next shape.
#[must_use]
pub fn begun_at(masks: &[Mask], place: ShapePlace, joining: Joining) -> Option<Mask> {
    let ShapePlace { mask: index, shape } = place;
    if index == masks.len() && shape == 0 {
        return Some(Mask::default());
    }
    let mask = masks.get(index)?.clone();
    match shape.checked_sub(mask.shapes().count()) {
        None => Some(mask),
        Some(0) => Some(with_further(mask, Mask::default(), joining)),
        Some(_) => None,
    }
}

/// Whether what a shape stands for is all around it: one that is added and inverted. What lies around one that takes
/// away or that the mask is only within is still what is not painted.
#[must_use]
pub fn is_around(mask: &Mask, shape: usize) -> bool {
    match shape.checked_sub(1) {
        None => mask.inverted,
        Some(index) => mask.parts.get(index).is_some_and(is_part_around),
    }
}

fn is_part_around(part: &MaskPart) -> bool {
    part.inverted && !part.subtracts
}

/// What the shapes of a mask are called, with a number where the rest does not tell them apart.
#[must_use]
pub fn shape_names(mask: &Mask) -> Vec<ShapeName> {
    let joinings = iter::once(None).chain(mask.parts.iter().map(|part| Some(joining_of(part))));
    let kinds = iter::once(kind_of(mask)).chain(mask.parts.iter().map(kind_of_part));
    let names: Vec<_> = joinings.zip(kinds).collect();
    let count = |names: &[_], name| names.iter().filter(|other| **other == name).count();
    let name = |(index, &name): (usize, &(Option<Joining>, MaskKind))| ShapeName {
        kind: name.1,
        joining: name.0,
        number: (count(&names, name) > 1).then(|| count(&names[..=index], name)),
        is_around: is_around(mask, index),
    };
    names.iter().enumerate().map(name).collect()
}

/// What is in the way of a further mask of as many `shapes`.
#[must_use]
pub fn full_for_mask(masks: &[Mask], shapes: usize) -> Option<Full> {
    if masks.len() >= MAX_MASKS { Some(Full::Masks) } else { full_for(masks, shapes) }
}

/// What is in the way of a further shape of a mask.
#[must_use]
pub fn full_for_shape(masks: &[Mask], mask: &Mask) -> Option<Full> {
    if mask.parts.len() >= MAX_PARTS { Some(Full::Parts) } else { full_for(masks, 1) }
}

/// What is in the way of a further mask because it is of this `kind`, or of such a shape of `mask`.
#[must_use]
pub fn full_for_subject(masks: &[Mask], kind: SubjectKind, mask: Option<&Mask>) -> Option<Full> {
    if let Some(own) = mask.and_then(Mask::subject) {
        return (own.kind != kind).then_some(Full::OtherSubject);
    }
    let subjects = Mask::subjects_of(masks);
    let is_new = subjects.iter().all(|subject| subject.kind != kind);
    (is_new && subjects.len() >= MAX_SUBJECTS).then_some(Full::Subjects)
}

/// What is in the way of a further mask because it is of this very person, or of such a shape of `mask`.
#[must_use]
pub fn full_for_person(masks: &[Mask], person: &MaskSubject, mask: Option<&Mask>) -> Option<Full> {
    if let Some(own) = mask.and_then(Mask::subject) {
        return (own != person).then_some(Full::OtherSubject);
    }
    let subjects = Mask::subjects_of(masks);
    (!subjects.contains(&person) && subjects.len() >= MAX_SUBJECTS).then_some(Full::Subjects)
}

fn full_for(masks: &[Mask], more: usize) -> Option<Full> {
    (masks.iter().flat_map(Mask::shapes).count() + more > MAX_SHAPES).then_some(Full::Shapes)
}

/// A gradient that changes nothing yet, downwards in the middle of what `edit` shows of a photo of this size.
#[must_use]
pub fn new_gradient(edit: &PhotoEdit, size: (u32, u32)) -> Mask {
    let ([left, top, width, height], map) = shown(edit, size);
    let [from, to] = NEW_GRADIENT.map(|part| map.to_photo([left + width / 2.0, top + part * height]));
    Mask { gradient: Some(MaskGradient { from, to }), ..Mask::default() }
}

/// A circle that changes nothing yet, in the middle of what `edit` shows of a photo of this size.
#[must_use]
pub fn new_circle(edit: &PhotoEdit, size: (u32, u32)) -> Mask {
    let ([left, top, width, height], map) = shown(edit, size);
    let middle = [left + width / 2.0, top + height / 2.0];
    let radius = limited(NEW_CIRCLE * width.min(height) / map.scale_at(middle), CIRCLE_RADII);
    let circle = MaskCircle { centre: map.to_photo(middle), radii: [radius; 2], angle: 0.0, feather: NEW_FEATHER };
    Mask { circle: Some(circle), ..Mask::default() }
}

/// What of a photo is in its `map`, or all around that, which changes nothing yet.
#[must_use]
pub fn new_subject(map: MaskSubject, is_around: bool) -> Mask {
    Mask { subject: Some(map), inverted: is_around, ..Mask::default() }
}

/// The left, the top, the width and the height of the crop in the frame, and the way there.
pub(crate) fn shown(edit: &PhotoEdit, (width, height): (u32, u32)) -> ([f64; 4], MaskMap) {
    let frame = edit.turned(width, height);
    let (across, down) = (f64::from(frame.0), f64::from(frame.1));
    let CropArea { left, top, width: part_across, height: part_down } = edit.crop;
    let crop = [left * across, top * down, part_across * across, part_down * down];
    (crop, MaskMap::of(edit, f64::from(width), f64::from(height)))
}

/// The middle of the shape of a mask; `None` for one of strokes alone.
#[must_use]
pub fn middle_of(mask: &Mask) -> Option<[f64; 2]> {
    let of_gradient = |MaskGradient { from, to }: &MaskGradient| [0, 1].map(|axis| f64::midpoint(from[axis], to[axis]));
    mask.gradient.as_ref().map(of_gradient).or(mask.circle.map(|circle| circle.centre))
}

/// The mask with the middle of its shape somewhere else, as far as all of it may lie there.
#[must_use]
pub fn moved_to(mut mask: Mask, place: [f64; 2]) -> Mask {
    if let Some(circle) = &mut mask.circle {
        circle.centre = within_reach(place);
    }
    if let (Some(middle), Some(MaskGradient { from, to })) = (middle_of(&mask), &mut mask.gradient) {
        for axis in 0..2 {
            let (least, most) = (from[axis].min(to[axis]), from[axis].max(to[axis]));
            let way = limited(place[axis] - middle[axis], [-MASK_REACH - least, MASK_REACH - most]);
            from[axis] += way;
            to[axis] += way;
        }
    }
    mask
}

/// The mask with one end of its gradient somewhere else, but never on the other one.
#[must_use]
pub fn with_end(mut mask: Mask, end: GradientEnd, place: [f64; 2]) -> Mask {
    if let Some(gradient) = &mut mask.gradient {
        let (moved, other) = match end {
            GradientEnd::From => (&mut gradient.from, gradient.to),
            GradientEnd::To => (&mut gradient.to, gradient.from),
        };
        let place = within_reach(place);
        if (place[0] - other[0]).hypot(place[1] - other[1]) >= MIN_GRADIENT {
            *moved = place;
        }
    }
    mask
}

/// The mask with what is held of it at a place.
#[must_use]
pub fn dragged(mask: Mask, grip: MaskGrip, place: [f64; 2]) -> Mask {
    match grip {
        MaskGrip::Whole => moved_to(mask, place),
        MaskGrip::End(end) => with_end(mask, end, place),
        MaskGrip::Side(radius) => with_radius(mask, radius, place),
        MaskGrip::Edge => resized_to(mask, place),
        MaskGrip::Turn => turned_to(mask, place),
    }
}

/// How a mask is seen, the lines of a gradient `reach` pixels long to either side.
#[must_use]
pub fn outline(mask: &Mask, map: &MaskMap, reach: f64) -> MaskOutline {
    let Some(middle) = middle_of(mask) else { return MaskOutline::default() };
    let seen = |places: Vec<[f64; 2]>| places.into_iter().map(|place| map.to_frame(place)).collect();
    if let Some(gradient) = &mask.gradient {
        let places = [middle, gradient.from, gradient.to];
        let lines = places.iter().flat_map(|place| map.line_across(gradient, *place, reach)).collect();
        return MaskOutline { grips: seen(places.to_vec()), lines };
    }
    let Some(circle) = &mask.circle else { return MaskOutline::default() };
    let sides = [[-1.0, 0.0], [1.0, 0.0], [0.0, 1.0], [0.0, -1.0]].map(|[x, y]| on_circle(circle, x, y));
    let edge = |part: f64| {
        (0..CORNERS).map(move |corner| {
            let (sin, cos) = (f64::from(corner) / f64::from(CORNERS) * TAU).sin_cos();
            on_circle(circle, part * cos, part * sin)
        })
    };
    let lines = edge(1.0).chain(edge(1.0 - circle.feather / MAX_AMOUNT)).collect();
    MaskOutline { grips: seen([&[middle], &sides[..]].concat()), lines: seen(lines) }
}

/// The way from the centre of a circle to a place, along its width and along its height.
fn own(circle: &MaskCircle, [x, y]: [f64; 2]) -> [f64; 2] {
    let (sin, cos) = circle.angle.to_radians().sin_cos();
    let (right, below) = (x - circle.centre[0], y - circle.centre[1]);
    [right * cos + below * sin, below * cos - right * sin]
}

/// The place so many radii from the centre of a circle along its width and along its height.
#[must_use]
pub fn on_circle(circle: &MaskCircle, along: f64, beside: f64) -> [f64; 2] {
    let (sin, cos) = circle.angle.to_radians().sin_cos();
    let (right, below) = (along * circle.radii[0], beside * circle.radii[1]);
    [circle.centre[0] + right * cos - below * sin, circle.centre[1] + right * sin + below * cos]
}

/// The place on the edge of a circle on the way from its centre to a place.
#[must_use]
pub fn edge_towards(circle: &MaskCircle, place: [f64; 2]) -> [f64; 2] {
    let [along, beside] = own(circle, place);
    let (wide, high) = (along / circle.radii[0], beside / circle.radii[1]);
    let off = wide.hypot(high);
    if off == 0.0 { on_circle(circle, 1.0, 0.0) } else { on_circle(circle, wide / off, high / off) }
}

/// The mask with the edge of its circle at a place, on the side of its width or its height.
#[must_use]
pub fn with_radius(mask: Mask, radius: Radius, place: [f64; 2]) -> Mask {
    with_circle(mask, |circle| {
        let axis = match radius {
            Radius::Width => 0,
            Radius::Height => 1,
        };
        circle.radii[axis] = limited(own(circle, place)[axis].abs(), CIRCLE_RADII);
    })
}

/// The mask with its circle as much larger as brings its edge to a place, in the same shape.
#[must_use]
pub fn resized_to(mask: Mask, place: [f64; 2]) -> Mask {
    with_circle(mask, |circle| {
        let ([along, beside], [wide, high]) = (own(circle, place), circle.radii);
        let wanted = (along / wide).hypot(beside / high);
        let [least, most] = CIRCLE_RADII;
        let factor = limited(wanted, [least / wide.min(high), most / wide.max(high)]);
        circle.radii = circle.radii.map(|radius| limited(radius * factor, CIRCLE_RADII));
    })
}

/// The mask with its circle turned clockwise by so many degrees, in tenths of them and within half a turn either way.
#[must_use]
pub fn turned_by(mask: Mask, degrees: f64) -> Mask {
    with_circle(mask, |circle| {
        let angle = circle.angle + degrees;
        let whole = angle - 2.0 * HALF_TURN * (angle / (2.0 * HALF_TURN)).round();
        // Without the sign a zero may have.
        circle.angle = (whole * 10.0).round() / 10.0 + 0.0;
    })
}

/// The mask with the top of its circle towards a place.
#[must_use]
pub fn turned_to(mask: Mask, place: [f64; 2]) -> Mask {
    let Some([along, beside]) = mask.circle.map(|circle| own(&circle, place)) else { return mask };
    turned_by(mask, along.atan2(-beside).to_degrees())
}

/// The mask with an edge of its circle that fades on so many percent of the way to its centre.
#[must_use]
pub fn with_feather(mask: Mask, feather: f64) -> Mask {
    with_circle(mask, |circle| circle.feather = limited(feather, [0.0, MAX_AMOUNT]).round())
}

fn with_circle(mut mask: Mask, change: impl FnOnce(&mut MaskCircle)) -> Mask {
    mask.circle.as_mut().map(change);
    mask
}

/// The mask where it was not, within the same ranges: what was added to it is taken away from the rest, and the other way
/// round.
#[must_use]
pub fn inverted(mask: Mask) -> Mask {
    let parts = mask.parts.into_iter().map(|part| MaskPart { subtracts: !part.subtracts, ..part }).collect();
    Mask { inverted: !mask.inverted, parts, ..mask }
}

/// The mask only where the photo is this bright, from 0 to 100, or everywhere but there if it was so before. All of that is
/// no range, unless it is to leave nothing.
#[must_use]
pub fn with_brightness(mask: Mask, low: f64, high: f64) -> Mask {
    let [low, high] = [low, high].map(|end| limited(end, [0.0, MAX_AMOUNT]).round());
    let inverted = mask.brightness.is_some_and(|range| range.inverted);
    let range = BrightnessRange { low, high: high.max(low), inverted };
    let is_all = range == BrightnessRange { low: 0.0, high: MAX_AMOUNT, inverted: false };
    Mask { brightness: (!is_all).then_some(range), ..mask }
}

/// The mask where the photo has colours that differ so much from that of its range, if it has one, from 0 to 100.
#[must_use]
pub fn with_tolerance(mut mask: Mask, tolerance: f64) -> Mask {
    if let Some(range) = &mut mask.color {
        range.tolerance = limited(tolerance, [0.0, MAX_AMOUNT]).round();
    }
    mask
}

/// What a mask adds to a setting; 0 for one it cannot change.
#[must_use]
pub fn mask_amount(mask: &Mask, setting: Setting) -> f64 {
    let mut adjustments = mask.adjustments;
    place_of(&mut adjustments, setting).map_or(0.0, |amount| *amount)
}

/// The mask with another amount of a setting, or as far towards it as the slider goes.
#[must_use]
pub fn with_mask_amount(mut mask: Mask, setting: Setting, value: f64) -> Mask {
    if let Some(amount) = place_of(&mut mask.adjustments, setting) {
        *amount = setting.within_limits(value);
    }
    mask
}

pub(crate) fn place_of(adjustments: &mut MaskAdjustments, setting: Setting) -> Option<&mut f64> {
    Some(match setting {
        Setting::Exposure => &mut adjustments.exposure,
        Setting::Contrast => &mut adjustments.contrast,
        Setting::Highlights => &mut adjustments.highlights,
        Setting::Shadows => &mut adjustments.shadows,
        Setting::Whites => &mut adjustments.whites,
        Setting::Blacks => &mut adjustments.blacks,
        Setting::Temperature => &mut adjustments.temperature,
        Setting::Tint => &mut adjustments.tint,
        Setting::Saturation => &mut adjustments.saturation,
        Setting::Texture => &mut adjustments.texture,
        Setting::Clarity => &mut adjustments.clarity,
        Setting::Dehaze => &mut adjustments.dehaze,
        _ => return None,
    })
}

fn limited(value: f64, [least, most]: [f64; 2]) -> f64 {
    value.max(least).min(most)
}

/// The nearest place a mask may have.
pub(crate) fn within_reach(place: [f64; 2]) -> [f64; 2] {
    place.map(|side| limited(side, [-MASK_REACH, MASK_REACH]))
}

#[cfg(test)]
mod tests {
    use elea_color::Coverage;
    use elea_protocol::{BrushStroke, MAX_PARTS, Perspective, TintRange};

    use super::*;

    const SIZE: (u32, u32) = (4000, 3000);

    fn map(edit: &PhotoEdit) -> MaskMap {
        MaskMap::of(edit, 4000.0, 3000.0)
    }

    fn gradient() -> Mask {
        let gradient = MaskGradient { from: [0.2, 0.1], to: [0.2, 0.5] };
        with_mask_amount(Mask { gradient: Some(gradient), ..Mask::default() }, Setting::Exposure, 1.0)
    }

    fn turned_circle(angle: f64) -> Mask {
        let circle = MaskCircle { centre: [0.5, 0.4], radii: [0.2, 0.1], angle, feather: 50.0 };
        Mask { circle: Some(circle), inverted: true, ..Mask::default() }
    }

    fn strokes() -> Mask {
        let stroke = BrushStroke { radius: 0.1, softness: 0.0, erases: false, points: vec![[0.5, 0.5]] };
        Mask { strokes: vec![stroke], ..Mask::default() }
    }

    fn ends(mask: &Mask) -> [[f64; 2]; 2] {
        mask.gradient.map(|MaskGradient { from, to }| [from, to]).expect("a gradient")
    }

    fn circle(mask: &Mask) -> MaskCircle {
        mask.circle.expect("a circle")
    }

    #[track_caller]
    fn assert_near(place: [f64; 2], expected: [f64; 2]) {
        let is_near = place.iter().zip(expected).all(|(one, other)| (one - other).abs() < 1e-6);
        assert!(is_near, "{place:?} is not {expected:?}");
    }

    #[test]
    fn a_mask_lies_in_the_photo_as_its_file_is_in_parts_of_the_longer_side() {
        let plain = map(&PhotoEdit::none());
        assert_near(plain.to_frame([0.5, 0.25]), [2000.0, 1000.0]);
        assert!((plain.scale_at([5.0, 5.0]) - 4000.0).abs() < 1e-6);
        // Turned to the right, its upper left corner is at the top right.
        let turned = map(&PhotoEdit::none().turned_by(1));
        assert_near(turned.to_frame([0.0, 0.0]), [3000.0, 0.0]);
        assert_near(turned.to_photo([3000.0, 0.0]), [0.0, 0.0]);
        assert_eq!(plain.to_photo([1e6, -1e6]), [MASK_REACH, -MASK_REACH]);
    }

    #[test]
    fn a_place_is_found_again_wherever_it_is_seen() {
        let perspective = Some(Perspective { vertical: 40.0, horizontal: -20.0 });
        let edit = PhotoEdit { mirrored: true, quarter_turns: 1, straighten: 7.0, perspective, ..PhotoEdit::none() };
        let map = map(&edit);
        for place in [[0.1, 0.1], [0.9, 0.2], [0.5, 0.7]] {
            let seen = map.to_frame(place);
            assert_near(map.to_photo(seen), place);
            // As far to the right in the frame as the scale there says.
            let step = 0.001 * map.scale_at(seen);
            let [x, y] = map.to_photo([seen[0] + step, seen[1]]);
            let [down_x, down_y] = map.to_photo([seen[0], seen[1] + step]);
            let area = (x - place[0]) * (down_y - place[1]) - (y - place[1]) * (down_x - place[0]);
            assert!((area.abs().sqrt() - 0.001).abs() < 1e-5, "{area}");
        }
        let [from, to] = map.line_across(&MaskGradient { from: [0.2, 0.2], to: [0.7, 0.4] }, [0.5, 0.5], 900.0);
        assert!(((from[0] - to[0]).hypot(from[1] - to[1]) - 1800.0).abs() < 1e-6);
        let [[x, y], [to_x, to_y]] = [from, to].map(|end| map.to_photo(end));
        assert!(((to_x - x) * 0.5 + (to_y - y) * 0.2).abs() < 1e-6, "at right angles in the photo");
        let off = (0.5 - x) * (to_y - y) - (0.5 - y) * (to_x - x);
        assert!(off.abs() < 1e-6, "through the place");
    }

    #[test]
    fn a_mask_is_seen_by_what_it_is_dragged_by_and_the_lines_through_it() {
        let turned = map(&PhotoEdit::none().turned_by(1));
        let MaskOutline { grips, lines } = outline(&gradient(), &turned, 500.0);
        let places = [[0.2, 0.3], [0.2, 0.1], [0.2, 0.5]];
        assert_eq!((grips.len(), lines.len()), (3, 6));
        for ((grip, line), place) in grips.iter().zip(lines.as_chunks::<2>().0).zip(places) {
            assert_near(*grip, turned.to_frame(place));
            assert_near([0, 1].map(|axis| f64::midpoint(line[0][axis], line[1][axis])), *grip);
            assert!(((line[1][0] - line[0][0]).hypot(line[1][1] - line[0][1]) - 1000.0).abs() < 1e-6);
        }

        let MaskOutline { grips, lines } = outline(&turned_circle(0.0), &map(&PhotoEdit::none()), 500.0);
        let sides = [[0.5, 0.4], [0.3, 0.4], [0.7, 0.4], [0.5, 0.5], [0.5, 0.3]];
        assert_eq!((grips.len(), lines.len()), (5, 144));
        for (grip, [x, y]) in grips.into_iter().zip(sides) {
            assert_near(grip, [x * 4000.0, y * 4000.0]);
        }
        assert_near(lines[0], [2800.0, 1600.0]);
        assert_near(lines[72], [2400.0, 1600.0]);
        assert_eq!(outline(&strokes(), &turned, 500.0), MaskOutline::default());
    }

    #[test]
    fn a_mask_goes_where_what_is_held_of_it_does() {
        let place = [0.6, 0.45];
        let line = |grip| ends(&dragged(gradient(), grip, place));
        assert_eq!(line(MaskGrip::End(GradientEnd::From)), [place, [0.2, 0.5]]);
        assert_eq!(line(MaskGrip::End(GradientEnd::To)), [[0.2, 0.1], place]);
        assert_eq!(dragged(gradient(), MaskGrip::Whole, place), moved_to(gradient(), place));
        let round = turned_circle(0.0);
        assert_eq!(dragged(round.clone(), MaskGrip::Whole, place), moved_to(round.clone(), place));
        let radii = |grip| circle(&dragged(round.clone(), grip, place)).radii;
        assert_near(radii(MaskGrip::Side(Radius::Width)), [0.1, 0.1]);
        assert_near(radii(MaskGrip::Side(Radius::Height)), [0.2, 0.05]);
        assert_eq!(dragged(round.clone(), MaskGrip::Edge, place), resized_to(round.clone(), place));
        assert_eq!(dragged(round.clone(), MaskGrip::Turn, place), turned_to(round, place));
    }

    #[test]
    fn a_new_mask_is_in_the_middle_of_what_the_crop_leaves() {
        let crop = CropArea { left: 0.5, top: 0.0, width: 0.5, height: 0.5 };
        let edit = PhotoEdit { crop, ..PhotoEdit::none() };
        let [from, to] = ends(&new_gradient(&edit, SIZE));
        assert_near(from, [0.75, 0.05625]);
        assert_near(to, [0.75, 0.225]);
        let round = new_circle(&edit, SIZE);
        assert_near(circle(&round).centre, [0.75, 0.1875]);
        // A quarter of 1500 pixels.
        assert_near(circle(&round).radii, [0.09375, 0.09375]);
        assert!(Mask::are_valid(&[round, new_gradient(&edit, SIZE)]));
        // Down in a photo turned to the right is to the right in its file.
        let [from, to] = ends(&new_gradient(&PhotoEdit::none().turned_by(1), SIZE));
        assert!(to[0] > from[0] && (to[1] - from[1]).abs() < 1e-9);
        let tiny = new_circle(&PhotoEdit::none(), (4000, 20));
        assert_eq!(circle(&tiny).radii, [CIRCLE_RADII[0]; 2]);
    }

    #[test]
    fn moving_takes_all_of_the_shape_along_and_leaves_the_rest() {
        let moved = moved_to(gradient(), [0.5, 0.5]);
        let [from, to] = ends(&moved);
        assert_near(from, [0.5, 0.3]);
        assert_near(to, [0.5, 0.7]);
        assert_eq!(moved.adjustments, gradient().adjustments);
        let round = moved_to(turned_circle(0.0), [0.1, 0.2]);
        assert_eq!(circle(&round), MaskCircle { centre: [0.1, 0.2], ..circle(&turned_circle(0.0)) });
        assert_eq!((middle_of(&strokes()), moved_to(strokes(), [0.0, 0.0])), (None, strokes()));
        // As long as before at the end of where it may lie.
        let [from, to] = ends(&moved_to(gradient(), [9.0, 9.0]));
        assert_near(from, [MASK_REACH, MASK_REACH - 0.4]);
        assert_near(to, [MASK_REACH, MASK_REACH]);
    }

    #[test]
    fn the_ends_of_a_gradient_never_meet() {
        assert_eq!(ends(&with_end(gradient(), GradientEnd::To, [0.4, 0.4])), [[0.2, 0.1], [0.4, 0.4]]);
        assert_eq!(ends(&with_end(gradient(), GradientEnd::From, [0.3, 0.2])), [[0.3, 0.2], [0.2, 0.5]]);
        assert_eq!(with_end(gradient(), GradientEnd::From, [0.2, 0.5]), gradient());
        assert_eq!(with_end(turned_circle(0.0), GradientEnd::From, [0.0, 0.0]), turned_circle(0.0));
    }

    #[test]
    fn the_edge_of_a_circle_turns_with_it() {
        let (upright, turned) = (circle(&turned_circle(0.0)), circle(&turned_circle(90.0)));
        assert_near(on_circle(&upright, 1.0, 0.0), [0.7, 0.4]);
        assert_near(on_circle(&turned, 1.0, 0.0), [0.5, 0.6]);
        assert_near(edge_towards(&turned, [0.5, 3.0]), [0.5, 0.6]);
        assert_near(edge_towards(&upright, upright.centre), [0.7, 0.4]);
        let radii = |mask: Mask, radius, place| circle(&with_radius(mask, radius, place)).radii;
        assert_near(radii(turned_circle(0.0), Radius::Width, [0.9, 0.9]), [0.4, 0.1]);
        assert_near(radii(turned_circle(0.0), Radius::Height, [0.9, 0.9]), [0.2, 0.5]);
        assert_near(radii(turned_circle(90.0), Radius::Width, [0.5, 0.7]), [0.3, 0.1]);
        assert_near(radii(turned_circle(0.0), Radius::Width, [0.5, 0.4]), [CIRCLE_RADII[0], 0.1]);
        for (place, expected) in
            [([0.9, 0.4], [0.4, 0.2]), ([0.5, 0.4], [0.01, 0.005]), ([-MASK_REACH, 0.4], [2.0, 1.0])]
        {
            assert_near(circle(&resized_to(turned_circle(0.0), place)).radii, expected);
        }
    }

    #[test]
    fn a_circle_turns_towards_a_place_within_half_a_turn() {
        let angle = |mask: Mask| circle(&mask).angle;
        assert_eq!(angle(turned_to(turned_circle(0.0), [0.9, 0.4])), 90.0);
        assert_eq!(angle(turned_to(turned_circle(90.0), [0.9, 0.4])), 90.0);
        assert_eq!(angle(turned_by(turned_circle(175.0), 15.0)), -170.0);
        assert_eq!(angle(turned_by(turned_circle(-175.0), -15.0)), 170.0);
        let still = turned_by(turned_circle(0.04), -0.05);
        assert!(angle(still.clone()) == 0.0 && angle(still).is_sign_positive());
    }

    #[test]
    fn what_a_circle_has_is_nothing_to_a_gradient() {
        let place = [0.0, 0.0];
        for same in [
            with_radius(gradient(), Radius::Width, place),
            resized_to(gradient(), place),
            turned_to(gradient(), place),
            with_feather(gradient(), 5.0),
        ] {
            assert_eq!(same, gradient());
        }
    }

    #[test]
    fn numbers_stay_within_their_limits() {
        assert_eq!(circle(&with_feather(turned_circle(0.0), 140.2)).feather, 100.0);
        let range = |low, high| with_brightness(gradient(), low, high).brightness.map(|range| (range.low, range.high));
        assert_eq!(range(20.4, 60.0), Some((20.0, 60.0)));
        assert_eq!(range(60.0, 20.0), Some((60.0, 60.0)));
        assert_eq!((range(-5.0, 105.0), range(0.0, 99.0)), (None, Some((0.0, 99.0))));
        let tinted =
            Mask { color: Some(TintRange { red: 1.0, yellow: 2.0, tolerance: 30.0, inverted: false }), ..gradient() };
        let tolerance = |mask, amount| with_tolerance(mask, amount).color.map(|range| range.tolerance);
        assert_eq!(
            [120.0, 44.6, -1.0].map(|amount| tolerance(tinted.clone(), amount)),
            [Some(100.0), Some(45.0), Some(0.0)]
        );
        assert_eq!(tolerance(gradient(), 50.0), None);
        let mut mask = gradient();
        for setting in MASK_SETTINGS {
            mask = with_mask_amount(mask, setting, 1000.0);
            assert_eq!(mask_amount(&mask, setting), setting.limits().1);
        }
        assert!(mask.is_valid());
        assert_eq!(mask_amount(&with_mask_amount(mask.clone(), Setting::Tint, f64::NAN), Setting::Tint), 0.0);
        assert_eq!(with_mask_amount(mask.clone(), Setting::Vibrance, 5.0), mask, "no mask has it");
        assert_eq!(mask_amount(&mask, Setting::Vibrance), 0.0);
    }

    #[test]
    fn a_range_that_is_inverted_stays_so_whatever_its_ends_are() {
        let others = |low, high| {
            let brightness = Some(BrightnessRange { low: 40.0, high: 60.0, inverted: true });
            with_brightness(Mask { brightness, ..gradient() }, low, high).brightness
        };
        assert_eq!(others(30.0, 70.0), Some(BrightnessRange { low: 30.0, high: 70.0, inverted: true }));
        assert_eq!(others(0.0, 100.0), Some(BrightnessRange { low: 0.0, high: 100.0, inverted: true }), "nothing");
    }

    /// Numbers that are the same every time, 0 to 1.
    fn numbers() -> impl FnMut() -> f64 {
        let mut state = 11u32;
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(state >> 16) / 65_536.0
        }
    }

    #[test]
    fn inverting_a_mask_of_any_parts_leaves_exactly_the_rest() {
        let mut number = numbers();
        let mut part = || {
            let mut place = || [number() * 1.2 - 0.1, number() * 0.9 - 0.1];
            let (from, to, line) = (place(), place(), vec![place(), place(), place()]);
            let kind = number();
            let circle = MaskCircle {
                centre: from,
                radii: [0.05 + number() * 0.4, 0.05 + number() * 0.4],
                angle: number() * 90.0,
                feather: number() * 100.0,
            };
            let erases = number() < 0.5;
            let stroke =
                BrushStroke { radius: 0.02 + number() * 0.2, softness: number() * 100.0, erases, points: line };
            MaskPart {
                subtracts: number() < 0.5,
                inverted: number() < 0.5,
                gradient: (kind < 0.35).then_some(MaskGradient { from, to }),
                circle: (0.35..0.7).contains(&kind).then_some(circle),
                strokes: if kind < 0.7 && number() < 0.5 { Vec::new() } else { vec![stroke] },
                ..MaskPart::default()
            }
        };
        for count in (0..=MAX_PARTS).cycle().take(40) {
            let MaskPart { inverted: turned, gradient, circle, strokes, .. } = part();
            let parts = (0..count).map(|_| part()).collect();
            let mask = Mask { gradient, circle, strokes, inverted: turned, parts, ..Mask::default() };
            assert!(mask.is_valid(), "{mask:?}");
            let rest = inverted(mask.clone());
            let [all, left] = [&mask, &rest].map(|mask| Coverage::new(mask, (300, 200), None).expect("no subject"));
            // A half is rounded up on both sides.
            let is_rest = |(one, other): (&u8, &u8)| (255..=256).contains(&(u16::from(*one) + u16::from(*other)));
            assert!(all.cells().iter().zip(left.cells().iter()).all(is_rest), "{mask:?}");
            assert_eq!(inverted(rest), mask);
        }
    }

    #[test]
    fn inverting_a_mask_leaves_its_ranges() {
        let brightness = Some(BrightnessRange { low: 40.0, high: 100.0, inverted: false });
        let color = Some(TintRange { red: 1.0, yellow: 2.0, tolerance: 30.0, inverted: true });
        let mask = inverted(Mask { brightness, color, ..gradient() });
        assert_eq!((mask.inverted, mask.brightness, mask.color), (true, brightness, color));
    }

    #[test]
    fn masks_are_counted_by_their_kind() {
        let masks = [gradient(), turned_circle(0.0), gradient(), strokes()];
        let names = [0, 1, 2, 3].map(|index| mask_name(&masks, index).map(|name| (name.kind, name.number)));
        let expected = [(MaskKind::Gradient, 1), (MaskKind::Circle, 1), (MaskKind::Gradient, 2), (MaskKind::Brush, 1)];
        assert_eq!(names, expected.map(Some));
        assert_eq!(mask_name(&masks, 4), None);
    }

    #[test]
    fn shapes_are_told_apart_by_what_they_do_their_kind_and_a_number() {
        let circle = Mask { inverted: false, ..turned_circle(0.0) };
        let mask = [Joining::Subtract, Joining::Add, Joining::Subtract, Joining::Within]
            .into_iter()
            .fold(turned_circle(0.0), |mask, joining| with_further(mask, circle.clone(), joining));
        let mut mask = with_further(mask, gradient(), Joining::Add);
        mask.parts[4].inverted = true;
        let name = |joining, number| ShapeName { kind: MaskKind::Circle, joining, number, is_around: false };
        assert_eq!(
            shape_names(&mask),
            [
                ShapeName { is_around: true, ..name(None, None) },
                name(Some(Joining::Subtract), Some(1)),
                name(Some(Joining::Add), None),
                name(Some(Joining::Subtract), Some(2)),
                name(Some(Joining::Within), None),
                ShapeName { kind: MaskKind::Gradient, is_around: true, ..name(Some(Joining::Add), None) },
            ]
        );
    }

    #[test]
    fn a_subject_is_called_the_background_only_where_that_is_what_it_adds() {
        let map = MaskSubject { map: "0a".repeat(32), kind: SubjectKind::Subject };
        let [subject, background] = [false, true].map(|is_around| new_subject(map.clone(), is_around));
        assert_eq!((kind_of(&subject), kind_of(&background)), (MaskKind::Subject, MaskKind::Background));
        assert_eq!((kind_of(&inverted(subject.clone())), kind_of(&inverted(background.clone()))), {
            (MaskKind::Background, MaskKind::Subject)
        });
        let masks = [subject.clone(), background.clone(), subject.clone()];
        let numbers = [0, 1, 2].map(|index| mask_name(&masks, index).map(|name| name.number));
        assert_eq!(numbers, [Some(1), Some(1), Some(2)]);
        let map = MaskSubject { map: "5b".repeat(32), kind: SubjectKind::Sky };
        let [sky, around] = [false, true].map(|is_around| new_subject(map.clone(), is_around));
        assert_eq!((kind_of(&sky), kind_of(&around)), (MaskKind::Sky, MaskKind::AroundSky));
        let map = MaskSubject { map: "7e".repeat(32), kind: SubjectKind::Everyone };
        let [everyone, all_else] = [false, true].map(|is_around| new_subject(map.clone(), is_around));
        assert_eq!((kind_of(&everyone), kind_of(&all_else)), (MaskKind::Everyone, MaskKind::AroundEveryone));
        let both = [subject.clone(), sky.clone()];
        assert_eq!(mask_name(&both, 1).map(|name| name.number), Some(1), "each kind is counted alone");

        let joined = |alone: &Mask, joining| with_further(gradient(), alone.clone(), joining);
        for (alone, joining, kind) in [
            (&subject, Joining::Add, MaskKind::Subject),
            (&background, Joining::Add, MaskKind::Background),
            (&subject, Joining::Subtract, MaskKind::Subject),
            (&subject, Joining::Within, MaskKind::Subject),
            (&sky, Joining::Add, MaskKind::Sky),
            (&around, Joining::Add, MaskKind::AroundSky),
            (&sky, Joining::Subtract, MaskKind::Sky),
            (&sky, Joining::Within, MaskKind::Sky),
            (&everyone, Joining::Add, MaskKind::Everyone),
            (&all_else, Joining::Add, MaskKind::AroundEveryone),
            (&everyone, Joining::Within, MaskKind::Everyone),
        ] {
            let mask = joined(alone, joining);
            let is_around = matches!(kind, MaskKind::Background | MaskKind::AroundSky | MaskKind::AroundEveryone);
            let name = ShapeName { kind, joining: Some(joining), number: None, is_around };
            assert_eq!((shape_names(&mask)[1], kind_of_part(&mask.parts[0])), (name, kind), "{joining:?}");
            assert_eq!(joining_of(&mask.parts[0]), joining);
        }
        let taken = joined_as(joined(&background, Joining::Add).parts.remove(0), Joining::Subtract);
        assert_eq!(kind_of_part(&taken), MaskKind::Subject, "what lies around it is what is left");
    }

    #[test]
    fn a_mask_of_a_person_has_the_number_of_the_person() {
        let of = |map: &str, kind, inverted| Mask {
            subject: Some(MaskSubject { map: map.repeat(32), kind }),
            inverted,
            ..Mask::default()
        };
        let person = |map, inverted| of(map, SubjectKind::Person, inverted);
        let masks = [
            of("0a", SubjectKind::Subject, false),
            person("5b", true),
            person("0a", false),
            person("5b", true),
            person("5b", false),
        ];
        let names: Vec<_> = (0..masks.len()).filter_map(|index| mask_name(&masks, index)).collect();
        let name = |kind, number| MaskName { kind, number };
        let (of, around) = (MaskKind::Person, MaskKind::AroundPerson);
        assert_eq!(
            names,
            [name(MaskKind::Subject, 1), name(around, 1), name(of, 2), name(around, 1), name(of, 1)],
            "whoever has the first mask is the first, with all masks of them and around them"
        );
    }

    #[test]
    fn a_subject_has_nothing_to_be_dragged_by() {
        let subject = new_subject(MaskSubject { map: "0a".repeat(32), kind: SubjectKind::Subject }, false);
        assert_eq!(outline(&subject, &map(&PhotoEdit::none()), 100.0), MaskOutline::default());
        assert_eq!(dragged(subject.clone(), MaskGrip::Whole, [0.1, 0.1]), subject);
        assert_eq!(with_feather(subject.clone(), 10.0), subject);
    }

    #[test]
    fn there_is_no_room_beyond_the_limits() {
        let further = |count| (0..count).fold(gradient(), |mask, _| with_further(mask, gradient(), Joining::Add));
        let most = further(MAX_PARTS);
        assert_eq!(
            (full_for_shape(&[further(MAX_PARTS - 1)], &further(MAX_PARTS - 1)), full_for_mask(&[], 1)),
            (None, None)
        );
        assert_eq!(full_for_shape(std::slice::from_ref(&most), &most), Some(Full::Parts));
        let full = [most.clone(), most.clone(), further(MAX_PARTS - 1)];
        assert_eq!((full_for_mask(&full, 1), full_for_mask(&full, 2)), (None, Some(Full::Shapes)));
        let all = [most.clone(), most.clone(), most];
        assert_eq!(
            (full_for_mask(&all, 1), full_for_shape(&all, &gradient())),
            (Some(Full::Shapes), Some(Full::Shapes))
        );
        assert_eq!(full_for_mask(&vec![gradient(); MAX_MASKS], 1), Some(Full::Masks));
    }

    #[test]
    fn only_those_with_a_mask_can_have_another_one_beside_two_subjects() {
        let of = |map: &str, kind| MaskSubject { map: map.repeat(32), kind };
        let [anybody, somebody, another] = ["0a", "5b", "77"].map(|map| of(map, SubjectKind::Person));
        let mask = |subject: &MaskSubject| new_subject(subject.clone(), false);
        let subject = mask(&of("3c", SubjectKind::Subject));
        let two = [mask(&anybody), mask(&somebody)];
        let beside = [subject.clone(), mask(&anybody)];
        for (masks, person, joined, full) in [
            (&[][..], &anybody, None, None),
            (&two[..1], &another, None, None),
            (&two[..], &somebody, None, None),
            (&two[..], &another, None, Some(Full::Subjects)),
            (&beside[..], &somebody, None, Some(Full::Subjects)),
            (&beside[..], &anybody, Some(&gradient()), None),
            (&beside[..], &somebody, Some(&gradient()), Some(Full::Subjects)),
            (&two[..1], &anybody, Some(&two[0]), None),
            (&two[..1], &somebody, Some(&two[0]), Some(Full::OtherSubject)),
            (&beside[..1], &anybody, Some(&subject), Some(Full::OtherSubject)),
        ] {
            assert_eq!(full_for_person(masks, person, joined), full, "{person:?} for {joined:?} of {masks:?}");
        }
    }

    #[test]
    fn a_mask_is_of_one_subject_and_a_photo_of_two() {
        let of = |map: &str, kind| new_subject(MaskSubject { map: map.repeat(32), kind }, false);
        let [subject, sky, other] = [("0a", SubjectKind::Subject), ("5b", SubjectKind::Sky), ("77", SubjectKind::Sky)]
            .map(|(map, kind)| of(map, kind));
        let painted = with_further(gradient(), sky.clone(), Joining::Within);
        let both = [subject.clone(), sky.clone()];
        let skies = [sky.clone(), other.clone()];
        for (masks, kind, mask, full) in [
            (&[][..], SubjectKind::Sky, None, None),
            (&both[..1], SubjectKind::Sky, None, None),
            (&both[..], SubjectKind::Sky, None, None),
            (&both[..], SubjectKind::Subject, Some(&gradient()), None),
            (&skies[..], SubjectKind::Sky, None, None),
            (&skies[..], SubjectKind::Subject, None, Some(Full::Subjects)),
            (&skies[..], SubjectKind::Subject, Some(&gradient()), Some(Full::Subjects)),
            (&skies[..], SubjectKind::Subject, Some(&other), Some(Full::OtherSubject)),
            (&both[..], SubjectKind::Sky, Some(&sky), None),
            (&both[..], SubjectKind::Sky, Some(&subject), Some(Full::OtherSubject)),
            (&both[..], SubjectKind::Subject, Some(&painted), Some(Full::OtherSubject)),
        ] {
            assert_eq!(full_for_subject(masks, kind, mask), full, "{kind:?} for {mask:?} of {masks:?}");
        }
    }
}
