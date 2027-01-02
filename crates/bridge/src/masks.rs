//! Masks of a photo in the editor. C++ names them by their places and points in pixels of the frame of the crop.

use std::iter;
use std::sync::Arc;

use elea_library::masks::{
    self, Full, GradientEnd, Joining, MaskGrip, MaskKind, MaskMap, MaskName, Radius, ShapePlace,
};
use elea_library::stroke::{Brush, room_in};
use elea_library::{
    BrightnessRange, BrushStroke, Coverage, Improvement, MAX_AMOUNT, MAX_MASKS, MAX_PARTS, MAX_SHAPES, Mask, MaskHold,
    MaskSubject, NEW_TOLERANCE, Setting, Sought, SubjectKind, SubjectMap, TintRange,
};

use crate::{Darkroom, Development, Editor, FoundSubject, at, empty_image, ffi, of_index, picked, place, texels};

/// How many masks share a picture: one in each of its channels.
const CHANNELS: usize = 4;

pub struct Stroke {
    place: ShapePlace,
    /// Of a shape that begins with it.
    joining: Joining,
    brush: Brush,
    /// In parts of the longer side of the photo.
    radius: f64,
    map: MaskMap,
    path: Vec<[f64; 2]>,
    /// How many points it may have.
    room: usize,
}

#[derive(PartialEq)]
pub struct MaskArea {
    mask: Mask,
    /// And the place of its shape.
    stroke: Option<(usize, BrushStroke)>,
}

impl From<Improvement> for ffi::Improvement {
    fn from(improvement: Improvement) -> Self {
        match improvement {
            Improvement::Bluer => Self::Bluer,
            Improvement::Dramatic => Self::Dramatic,
            Improvement::Evening => Self::Evening,
            Improvement::Brighter => Self::Brighter,
            Improvement::StandOut => Self::StandOut,
            Improvement::GreyAround => Self::GreyAround,
        }
    }
}

impl From<MaskKind> for ffi::MaskKind {
    fn from(kind: MaskKind) -> Self {
        match kind {
            MaskKind::Gradient => Self::Gradient,
            MaskKind::Circle => Self::Circle,
            MaskKind::Brush => Self::Brush,
            MaskKind::Subject => Self::Subject,
            MaskKind::Background => Self::Background,
            MaskKind::Sky => Self::Sky,
            MaskKind::AroundSky => Self::AroundSky,
            MaskKind::Person => Self::Person,
            MaskKind::AroundPerson => Self::AroundPerson,
            MaskKind::Everyone => Self::Everyone,
            MaskKind::AroundEveryone => Self::AroundEveryone,
        }
    }
}

impl From<ffi::SubjectKind> for Sought {
    fn from(kind: ffi::SubjectKind) -> Self {
        match kind {
            ffi::SubjectKind::Sky => Self::Sky,
            _ => Self::Subject,
        }
    }
}

pub(crate) fn subject_kind(kind: ffi::SubjectKind) -> SubjectKind {
    Sought::from(kind).into()
}

impl From<Joining> for ffi::MaskJoining {
    fn from(joining: Joining) -> Self {
        match joining {
            Joining::Add => Self::Add,
            Joining::Subtract => Self::Subtract,
            Joining::Within => Self::Within,
        }
    }
}

fn joining_of(joining: ffi::MaskJoining) -> Joining {
    match joining {
        ffi::MaskJoining::Subtract => Joining::Subtract,
        ffi::MaskJoining::Within => Joining::Within,
        _ => Joining::Add,
    }
}

impl From<Option<Full>> for ffi::MaskFull {
    fn from(full: Option<Full>) -> Self {
        match full {
            None => Self::Nothing,
            Some(Full::Masks) => Self::Masks,
            Some(Full::Parts) => Self::Parts,
            Some(Full::Shapes) => Self::Shapes,
            Some(Full::Subjects) => Self::Subjects,
            Some(Full::OtherSubject) => Self::OtherSubject,
        }
    }
}

impl From<ffi::ShapePlace> for ShapePlace {
    fn from(ffi::ShapePlace { mask, shape }: ffi::ShapePlace) -> Self {
        Self { mask: at(mask), shape: at(shape) }
    }
}

pub(crate) fn most_mask_shapes() -> usize {
    MAX_PARTS + 1
}

pub(crate) fn most_shapes() -> usize {
    MAX_SHAPES
}

pub(crate) fn most_masks() -> usize {
    MAX_MASKS
}

pub(crate) const fn new_tolerance() -> f64 {
    NEW_TOLERANCE
}

pub(crate) fn number(name: &MaskName) -> u32 {
    small(name.number)
}

fn small(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn shapes_of(mask: &Mask) -> Vec<ffi::ShapeSummary> {
    let summary = |(name, shape): (masks::ShapeName, elea_library::MaskShape<'_>)| ffi::ShapeSummary {
        kind: name.kind.into(),
        joining: name.joining.unwrap_or(Joining::Add).into(),
        number: name.number.map_or(0, small),
        is_around: name.is_around,
        angle: shape.circle.map_or(0.0, |circle| circle.angle),
    };
    masks::shape_names(mask).into_iter().zip(mask.shapes()).map(summary).collect()
}

fn spots(points: Vec<[f64; 2]>) -> Vec<ffi::Spot> {
    points.into_iter().map(|[x, y]| ffi::Spot { x, y }).collect()
}

fn brush_of(&ffi::Brush { size, softness, erases }: &ffi::Brush) -> Brush {
    Brush { size, softness: softness.clamp(0.0, MAX_AMOUNT), erases }
}

pub(crate) fn brush_radius(editor: &Editor, brush: &ffi::Brush, x: f64, y: f64, scaling: f64) -> f64 {
    let long = editor.0.mask_map().scale_at([x, y]) * scaling;
    brush_of(brush).radius_on(long) * long
}

impl Editor {
    fn mask(&self, index: u32) -> Option<&Mask> {
        self.0.masks().get(at(index))
    }

    fn shape(&self, place: ffi::ShapePlace) -> Option<Mask> {
        masks::shape_at(self.mask(place.mask)?, at(place.shape))
    }

    pub(crate) fn masks(&self) -> Vec<ffi::MaskSummary> {
        let masks = self.0.masks();
        let summary = |(index, mask): (usize, &Mask)| {
            let name = masks::mask_name(masks, index)?;
            Some(ffi::MaskSummary {
                kind: name.kind.into(),
                number: number(&name),
                inverted: mask.inverted,
                low: mask.brightness.map_or(0.0, |range| range.low),
                high: mask.brightness.map_or(MAX_AMOUNT, |range| range.high),
                but_range: mask.brightness.is_some_and(|range| range.inverted),
                has_colour: mask.color.is_some(),
                colour: mask.color.map_or([0; 3], elea_library::swatch),
                tolerance: mask.color.map_or(0.0, |range| range.tolerance),
                but_colour: mask.color.is_some_and(|range| range.inverted),
                shapes: small(mask.shapes().count()),
                is_of_person: mask.subject().is_some_and(|subject| subject.kind == SubjectKind::Person),
            })
        };
        masks.iter().enumerate().filter_map(summary).collect()
    }

    /// What is known of this kind, before all else that which `mask` is of already: it takes no other. Of the persons it is
    /// who was chosen last, as another mask may be of somebody else.
    fn subject<'a>(&'a self, kind: SubjectKind, mask: Option<&'a Mask>) -> Option<&'a MaskSubject> {
        let used = match kind {
            SubjectKind::Person => Vec::new(),
            _ => Mask::subjects_of(self.0.masks()),
        };
        let own = mask.and_then(Mask::subject);
        own.into_iter().chain(used).chain(&self.1).find(|subject| subject.kind == kind)
    }

    pub(crate) fn use_subject(&mut self, found: &FoundSubject) {
        if let Some(found) = &found.0 {
            self.1.retain(|known| known.kind != found.subject.kind);
            self.1.push(found.subject.clone());
        }
    }

    pub(crate) fn has_subject(&self, kind: ffi::SubjectKind) -> bool {
        self.subject(subject_kind(kind), None).is_some()
    }

    /// For a mask of its own or as a further shape of `mask`. None for a brush, which begins with its first stroke, and for
    /// what is still to be found.
    fn new_shape(&self, kind: ffi::MaskKind, mask: Option<&Mask>) -> Option<Mask> {
        let (geometry, size) = (self.0.geometry(), self.0.size());
        let of = |kind, is_around| Some(masks::new_subject(self.subject(kind, mask)?.clone(), is_around));
        match kind {
            ffi::MaskKind::Gradient => Some(masks::new_gradient(&geometry, size)),
            ffi::MaskKind::Circle => Some(masks::new_circle(&geometry, size)),
            ffi::MaskKind::Subject => of(SubjectKind::Subject, false),
            ffi::MaskKind::Background => of(SubjectKind::Subject, true),
            ffi::MaskKind::Sky => of(SubjectKind::Sky, false),
            ffi::MaskKind::AroundSky => of(SubjectKind::Sky, true),
            ffi::MaskKind::Person => of(SubjectKind::Person, false),
            ffi::MaskKind::AroundPerson => of(SubjectKind::Person, true),
            _ => None,
        }
    }

    pub(crate) fn add_mask(&mut self, kind: ffi::MaskKind) -> i32 {
        let mask = self.new_shape(kind, None);
        place(mask.and_then(|mask| self.0.add_mask(mask)))
    }

    pub(crate) fn add_shape(&mut self, index: u32, kind: ffi::MaskKind, joining: ffi::MaskJoining) -> i32 {
        let shape = self.new_shape(kind, self.mask(index));
        place(shape.and_then(|shape| self.0.add_shape(at(index), shape, joining_of(joining))))
    }

    pub(crate) fn shapes(&self, place: ffi::ShapePlace, joining: ffi::MaskJoining) -> Vec<ffi::ShapeSummary> {
        let mask = masks::begun_at(self.0.masks(), place.into(), joining_of(joining));
        mask.as_ref().map(shapes_of).unwrap_or_default()
    }

    pub(crate) fn mask_room(&self, index: u32) -> ffi::MaskRoom {
        let (all, mask) = (self.0.masks(), self.mask(index));
        let further = masks::full_for_mask(all, 1);
        let shape = mask.and_then(|mask| masks::full_for_shape(all, mask));
        let of = |full: Option<Full>, kind, mask| full.or_else(|| masks::full_for_subject(all, kind, mask)).into();
        ffi::MaskRoom {
            mask: further.into(),
            subject: of(further, SubjectKind::Subject, None),
            sky: of(further, SubjectKind::Sky, None),
            person: of(further, SubjectKind::Person, None),
            shape: shape.into(),
            shape_of_subject: of(shape, SubjectKind::Subject, mask),
            shape_of_sky: of(shape, SubjectKind::Sky, mask),
            shape_of_person: of(shape, SubjectKind::Person, mask),
            copy: mask.and_then(|mask| masks::full_for_mask(all, mask.shapes().count())).into(),
        }
    }

    pub(crate) fn join_shape(&mut self, place: ffi::ShapePlace, joining: ffi::MaskJoining) {
        self.0.join_shape(place.into(), joining_of(joining));
    }

    pub(crate) fn invert_shape(&mut self, place: ffi::ShapePlace) {
        self.0.change_shape(place.into(), None, |shape| Mask { inverted: !shape.inverted, ..shape });
    }

    pub(crate) fn remove_shape(&mut self, place: ffi::ShapePlace) {
        self.0.remove_shape(place.into());
    }

    pub(crate) fn feather(&self, place: ffi::ShapePlace) -> f64 {
        self.shape(place).and_then(|shape| shape.circle).map_or(0.0, |circle| circle.feather)
    }

    pub(crate) fn set_feather(&mut self, place: ffi::ShapePlace, value: f64) {
        let place = ShapePlace::from(place);
        self.0.change_shape(place, Some(MaskHold::Feather(place.shape)), |shape| masks::with_feather(shape, value));
    }

    pub(crate) fn duplicate_mask(&mut self, index: u32) -> i32 {
        let mask = self.mask(index).cloned();
        place(mask.and_then(|mask| self.0.add_mask(mask)))
    }

    pub(crate) fn remove_mask(&mut self, index: u32) {
        self.0.remove_mask(at(index));
    }

    pub(crate) fn invert_mask(&mut self, index: u32) {
        self.0.change_mask(at(index), None, masks::inverted);
    }

    pub(crate) fn mask_amount(&self, index: u32, setting: ffi::LightSetting) -> f64 {
        self.mask(index).map_or(0.0, |mask| masks::mask_amount(mask, of_index(setting, 0)))
    }

    pub(crate) fn set_mask_amount(&mut self, index: u32, setting: ffi::LightSetting, value: f64) {
        let setting: Setting = of_index(setting, 0);
        self.0.change_mask(at(index), Some(MaskHold::Amount(setting)), |mask| {
            masks::with_mask_amount(mask, setting, value)
        });
    }

    pub(crate) fn set_mask_range(&mut self, index: u32, low: f64, high: f64) {
        self.0.change_mask(at(index), Some(MaskHold::Brightness), |mask| masks::with_brightness(mask, low, high));
    }

    pub(crate) fn invert_mask_range(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| {
            let brightness = mask.brightness.map(|range| BrightnessRange { inverted: !range.inverted, ..range });
            Mask { brightness, ..mask }
        });
    }

    pub(crate) fn invert_mask_colour(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| {
            let color = mask.color.map(|range| TintRange { inverted: !range.inverted, ..range });
            Mask { color, ..mask }
        });
    }

    pub(crate) fn pick_mask_colour(&mut self, room: &Darkroom, index: u32, x: f64, y: f64) -> ffi::Pick {
        picked(self.0.pick_tint(&room.0, at(index), [x, y]))
    }

    pub(crate) fn set_mask_tolerance(&mut self, index: u32, tolerance: f64) {
        self.0.change_mask(at(index), Some(MaskHold::Tolerance), |mask| masks::with_tolerance(mask, tolerance));
    }

    pub(crate) fn clear_mask_colour(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| Mask { color: None, ..mask });
    }

    pub(crate) fn mask_outline(&self, place: ffi::ShapePlace, reach: f64) -> ffi::MaskOutline {
        let outline =
            self.shape(place).map(|shape| masks::outline(&shape, &self.0.mask_map(), reach)).unwrap_or_default();
        ffi::MaskOutline { grips: spots(outline.grips), lines: spots(outline.lines) }
    }

    pub(crate) fn mask_edge(&self, place: ffi::ShapePlace, x: f64, y: f64) -> ffi::Spot {
        let map = self.0.mask_map();
        let circle = self.shape(place).and_then(|shape| shape.circle);
        let [x, y] = circle.map_or([x, y], |circle| map.to_frame(masks::edge_towards(&circle, map.to_photo([x, y]))));
        ffi::Spot { x, y }
    }

    /// While it is dragged.
    fn reshape(&mut self, place: ffi::ShapePlace, change: impl FnOnce(Mask) -> Mask) {
        let place = ShapePlace::from(place);
        self.0.change_shape(place, Some(MaskHold::Shape(place.shape)), change);
    }

    pub(crate) fn drag_mask(&mut self, place: ffi::ShapePlace, grip: ffi::MaskGrip, x: f64, y: f64) {
        let grip = match grip {
            ffi::MaskGrip::From => MaskGrip::End(GradientEnd::From),
            ffi::MaskGrip::To => MaskGrip::End(GradientEnd::To),
            ffi::MaskGrip::Width => MaskGrip::Side(Radius::Width),
            ffi::MaskGrip::Height => MaskGrip::Side(Radius::Height),
            ffi::MaskGrip::Edge => MaskGrip::Edge,
            ffi::MaskGrip::Turn => MaskGrip::Turn,
            _ => MaskGrip::Whole,
        };
        let point = self.0.mask_map().to_photo([x, y]);
        self.reshape(place, |shape| masks::dragged(shape, grip, point));
    }

    pub(crate) fn turn_mask(&mut self, place: ffi::ShapePlace, degrees: f64) {
        self.reshape(place, |shape| masks::turned_by(shape, degrees));
    }

    pub(crate) fn takes_stroke(&self, place: ffi::ShapePlace) -> bool {
        room_in(self.0.masks(), place.into()) > 0
    }

    pub(crate) fn begin_stroke(
        &self,
        place: ffi::ShapePlace,
        joining: ffi::MaskJoining,
        brush: &ffi::Brush,
        x: f64,
        y: f64,
        scaling: f64,
    ) -> Box<Stroke> {
        let map = self.0.mask_map();
        let (place, joining) = (ShapePlace::from(place), joining_of(joining));
        let mask = masks::begun_at(self.0.masks(), place, joining).unwrap_or_default();
        let brush = brush_of(brush).on(&mask, place.shape);
        let radius = brush.radius_on(map.scale_at([x, y]) * scaling);
        let path = vec![map.to_photo([x, y])];
        Box::new(Stroke { place, joining, brush, radius, map, path, room: room_in(self.0.masks(), place) })
    }

    pub(crate) fn add_stroke(&mut self, stroke: &Stroke) -> i32 {
        let fits = stroke.drawn().is_some_and(|drawn| self.0.add_stroke(stroke.place, stroke.joining, drawn));
        place(fits.then_some(stroke.place.mask))
    }

    pub(crate) fn area(&self, index: u32) -> Box<MaskArea> {
        Box::new(MaskArea { mask: self.mask(index).cloned().unwrap_or_default(), stroke: None })
    }

    pub(crate) fn painted_area(&self, stroke: &Stroke) -> Box<MaskArea> {
        let mask = masks::begun_at(self.0.masks(), stroke.place, stroke.joining).unwrap_or_default();
        Box::new(MaskArea { mask, stroke: stroke.drawn().map(|drawn| (stroke.place.shape, drawn)) })
    }
}

impl Stroke {
    pub(crate) fn go_to(&mut self, x: f64, y: f64) {
        self.path.push(self.map.to_photo([x, y]));
    }

    pub(crate) fn radius_at(&self, x: f64, y: f64, scaling: f64) -> f64 {
        self.radius * self.map.scale_at([x, y]) * scaling
    }

    fn drawn(&self) -> Option<BrushStroke> {
        self.brush.stroke_along(&self.path, self.radius, self.room)
    }
}

impl MaskArea {
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self == other
    }
}

/// A picture of as many cells as a coverage has.
#[expect(clippy::cast_possible_truncation, reason = "sides of a coverage, all small")]
fn cells((width, height): (usize, usize), pixels: Vec<u8>) -> ffi::Image {
    ffi::Image { width: width as u32, height: height as u32, pixels }
}

/// Of what a product of two channels is divided by.
const HALF: u32 = 255 * 255 / 2;

/// As much of a colour as there is of something in each of these cells.
#[expect(clippy::cast_possible_truncation, reason = "channels of 8 bits, and the places in a table of them")]
pub(crate) fn tinted(size: (usize, usize), amounts: &[u8], color: [u8; 4]) -> ffi::Image {
    let [red, green, blue, alpha] = color.map(u32::from);
    let part = |cell: u8| {
        let alpha = alpha * u32::from(cell);
        let channel = |channel: u32| ((channel * alpha + HALF) / (255 * 255)) as u8;
        [channel(red), channel(green), channel(blue), ((alpha + 127) / 255) as u8]
    };
    let parts: [_; 256] = std::array::from_fn(|cell| part(cell as u8));
    cells(size, amounts.iter().flat_map(|cell| parts[usize::from(*cell)]).collect())
}

impl Darkroom {
    pub(crate) fn area(&self, area: &MaskArea, color: [u8; 4]) -> ffi::Image {
        let stroke = area.stroke.as_ref().map(|(shape, stroke)| (*shape, stroke));
        let Ok(area) = self.0.area(&area.mask, stroke) else { return empty_image() };
        tinted(area.size(), &area.cells(), color)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics card counts in f32")]
impl Development {
    pub(crate) fn mask_amounts(&self) -> Vec<f32> {
        self.0.mask_amounts().into_iter().flatten().map(|amount| amount as f32).collect()
    }

    pub(crate) fn mask_ranges(&self) -> Vec<f32> {
        self.0.masks().iter().flat_map(elea_library::MaskLayer::range).collect()
    }

    pub(crate) fn mask_inversions(&self) -> Vec<f32> {
        self.0
            .masks()
            .iter()
            .flat_map(elea_library::MaskLayer::inverted_ranges)
            .map(|is| f32::from(u8::from(is)))
            .collect()
    }

    pub(crate) fn mask_tints(&self) -> Vec<f32> {
        self.0.masks().iter().flat_map(|mask| mask.tints().into_iter().flatten()).collect()
    }

    pub(crate) fn covers_as(&self, other: &Self) -> bool {
        let (ours, theirs) = (self.0.masks(), other.0.masks());
        let is_same = |(one, other): (&Arc<Coverage>, &Arc<Coverage>)| Arc::ptr_eq(one, other);
        ours.len() == theirs.len()
            && ours.iter().zip(theirs).all(|(one, other)| is_same((one.coverage(), other.coverage())))
    }

    /// Each once, in the order of the masks.
    fn subjects(&self) -> Vec<&Arc<SubjectMap>> {
        let mut subjects: Vec<&Arc<SubjectMap>> = Vec::new();
        for map in self.0.masks().iter().filter_map(|mask| mask.coverage().subject()) {
            if !subjects.iter().any(|known| Arc::ptr_eq(known, map)) {
                subjects.push(map);
            }
        }
        subjects
    }

    pub(crate) fn subject_count(&self) -> u32 {
        small(self.subjects().len())
    }

    pub(crate) fn subject_maps(&self) -> ffi::Texels {
        let subjects = self.subjects();
        // All are of the same photo, and so equally large.
        match subjects.first() {
            None => texels(1, iter::once([0.0; 4])),
            Some(first) => texels(first.size().0, subjects.iter().flat_map(|map| map.texels().iter().copied())),
        }
    }

    pub(crate) fn mask_subjects(&self) -> Vec<f32> {
        let second = self.subjects().get(1).copied();
        let is_second = |map: &Arc<SubjectMap>| second.is_some_and(|second| Arc::ptr_eq(second, map));
        let masks = self.0.masks().iter();
        masks.map(|mask| f32::from(u8::from(mask.coverage().subject().is_some_and(is_second)))).collect()
    }

    pub(crate) fn coverage(&self) -> ffi::Image {
        let masks = self.0.masks();
        let Some(first) = masks.first() else { return empty_image() };
        let (width, height) = first.coverage().size();
        let (count, planes) = (width * height, masks.len().div_ceil(CHANNELS));
        let ends = if self.subjects().is_empty() { 1 } else { 2 };
        let mut pixels = vec![0; count * CHANNELS * planes * ends];
        for (index, layer) in masks.iter().enumerate() {
            for (end, cells) in layer.coverage().ends().into_iter().take(ends).enumerate() {
                let plane = &mut pixels[(end * planes + index / CHANNELS) * count * CHANNELS..][..count * CHANNELS];
                for (pixel, cell) in plane.as_chunks_mut::<CHANNELS>().0.iter_mut().zip(cells) {
                    pixel[index % CHANNELS] = *cell;
                }
            }
        }
        cells((width, height * planes * ends), pixels)
    }
}
