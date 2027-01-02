//! The masks of a photo while somebody makes and changes them. Their places are told in what the crop leaves of the photo,
//! 0 to 1 across and down, and may lie beside that.

use std::collections::HashMap;
use std::sync::Arc;

use elea_color::{Coverage, Subject};
use elea_library::masks::{
    self, Full, GradientEnd, Joining, MaskGrip as Held, MaskKind as Kind, MaskMap, Radius, ShapePlace,
};
use elea_library::{Editor, MAX_MASKS, MAX_PARTS, MAX_SHAPES, Mask, MaskHold, MaskShape, Rect, Setting};
use elea_protocol::MAX_SUBJECTS;

use super::amounts::{Amount, Place};
use super::editor::{PhotoEditor, lock};
use super::negative::count;
use super::ranges::{MaskRange, MaskTint};

/// What masks can change, in the order in which it is offered.
const MASK_AMOUNTS: [Amount; 12] = [
    Amount::Exposure,
    Amount::Contrast,
    Amount::Highlights,
    Amount::Shadows,
    Amount::Whites,
    Amount::Blacks,
    Amount::Temperature,
    Amount::Tint,
    Amount::Saturation,
    Amount::Texture,
    Amount::Clarity,
    Amount::Dehaze,
];

/// The cells of a [`MaskArea`] along its longer side: no more than the core has for a whole photo.
const AREA_SIDE: f64 = 1024.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MaskKind {
    Gradient,
    Circle,
    Brush,
    Subject,
    Background,
    Sky,
    AroundSky,
    Person,
    AroundPerson,
    Everyone,
    AroundEveryone,
}

impl From<Kind> for MaskKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Gradient => Self::Gradient,
            Kind::Circle => Self::Circle,
            Kind::Brush => Self::Brush,
            Kind::Subject => Self::Subject,
            Kind::Background => Self::Background,
            Kind::Sky => Self::Sky,
            Kind::AroundSky => Self::AroundSky,
            Kind::Person => Self::Person,
            Kind::AroundPerson => Self::AroundPerson,
            Kind::Everyone => Self::Everyone,
            Kind::AroundEveryone => Self::AroundEveryone,
        }
    }
}

/// What a new mask or shape is that does not begin with a stroke.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum NewMask {
    Gradient,
    Circle,
    Subject,
    Background,
    Sky,
    AroundSky,
    /// Somebody of [`PhotoEditor::persons`] by the name of their map.
    Person {
        map: String,
    },
    AroundPerson {
        map: String,
    },
}

/// What is in the way of a further mask or shape, with how many there can be of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MaskLimit {
    Masks {
        most: u32,
    },
    /// Of one mask.
    Parts {
        most: u32,
    },
    /// Of all masks together.
    Shapes {
        most: u32,
    },
    /// What the server found in the photo.
    Subjects {
        most: u32,
    },
    /// The mask is of something else that the server found.
    OtherSubject,
}

/// What a further shape of a mask does to those before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MaskJoining {
    Add,
    Subtract,
    /// Leaves only what lies within it.
    Within,
}

impl From<Joining> for MaskJoining {
    fn from(joining: Joining) -> Self {
        match joining {
            Joining::Add => Self::Add,
            Joining::Subtract => Self::Subtract,
            Joining::Within => Self::Within,
        }
    }
}

impl From<MaskJoining> for Joining {
    fn from(joining: MaskJoining) -> Self {
        match joining {
            MaskJoining::Add => Self::Add,
            MaskJoining::Subtract => Self::Subtract,
            MaskJoining::Within => Self::Within,
        }
    }
}

/// A shape of a mask by the places of both, from 0 on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct MaskPlace {
    pub mask: u32,
    pub shape: u32,
}

impl From<MaskPlace> for ShapePlace {
    fn from(MaskPlace { mask, shape }: MaskPlace) -> Self {
        Self { mask: mask as usize, shape: shape as usize }
    }
}

/// A shape of a mask as its controls tell it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ShapeState {
    pub kind: MaskKind,
    /// `None` for the first one.
    pub joining: Option<MaskJoining>,
    /// Among those that are called the same, from 1 on; `None` for the only one.
    pub number: Option<u32>,
    /// Whether it stands for what is all around it, unless its kind says so already.
    pub is_around: bool,
    /// What of its circle has a number; `None` without one.
    pub circle: Option<MaskCircle>,
}

/// A mask as its controls tell it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskState {
    pub kind: MaskKind,
    /// Among those of its kind, from 1 on.
    pub number: u32,
    /// Whether it is everywhere but there, which the name of a background says already.
    pub is_inverted: bool,
    /// What it is made of, at least one.
    pub shapes: Vec<ShapeState>,
    /// What it adds to each of [`mask_amounts`].
    pub amounts: HashMap<Amount, f64>,
    /// Whether there is room for another one like it.
    pub can_copy: bool,
    /// What is in the way of a further shape.
    pub limit: Option<MaskLimit>,
    /// What leaves it only in a part of its shapes.
    pub range: Option<MaskRange>,
    pub tint: Option<MaskTint>,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskCircle {
    /// On how many percent of the way to its middle it fades.
    pub feather: f64,
    /// In degrees, clockwise.
    pub angle: f64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskList {
    pub masks: Vec<MaskState>,
    pub limit: Option<MaskLimit>,
}

/// What a mask is dragged by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum MaskGrip {
    Middle,
    /// Up to where a gradient is whole.
    From,
    /// From where on there is nothing of it.
    To,
    Left,
    Right,
    Bottom,
    /// Any place on the edge of a circle, which keeps its shape.
    Edge,
    /// The top of a circle, towards which it turns.
    Turn,
}

impl From<MaskGrip> for Held {
    fn from(grip: MaskGrip) -> Self {
        match grip {
            MaskGrip::Middle => Self::Whole,
            MaskGrip::From => Self::End(GradientEnd::From),
            MaskGrip::To => Self::End(GradientEnd::To),
            MaskGrip::Left | MaskGrip::Right => Self::Side(Radius::Width),
            MaskGrip::Bottom => Self::Side(Radius::Height),
            MaskGrip::Edge => Self::Edge,
            MaskGrip::Turn => Self::Turn,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskHandle {
    pub grip: MaskGrip,
    pub at: MaskPoint,
}

/// A shape of a mask.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskOutline {
    /// Its middle first.
    pub handles: Vec<MaskHandle>,
    /// Across a gradient through each of its handles, or the edge of a circle and within that the line up to which all of
    /// it is, which lead back to where they begin.
    pub lines: Vec<Vec<MaskPoint>>,
    pub is_closed: bool,
}

/// How much of a mask is where in what the crop leaves of the photo: a byte for each cell, in rows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MaskArea {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[uniffi::export]
pub fn mask_amounts() -> Vec<Amount> {
    MASK_AMOUNTS.to_vec()
}

fn setting_of(amount: Amount) -> Option<Setting> {
    match amount.into() {
        Place::Colour(setting) => Some(setting),
        Place::Straighten | Place::Tilt(_) => None,
    }
}

pub(super) fn limit_of(full: Full) -> MaskLimit {
    match full {
        Full::Masks => MaskLimit::Masks { most: count(MAX_MASKS) },
        Full::Parts => MaskLimit::Parts { most: count(MAX_PARTS + 1) },
        Full::Shapes => MaskLimit::Shapes { most: count(MAX_SHAPES) },
        Full::Subjects => MaskLimit::Subjects { most: count(MAX_SUBJECTS) },
        Full::OtherSubject => MaskLimit::OtherSubject,
    }
}

/// From what the crop leaves of a photo to the places of its masks and back.
#[derive(Debug)]
pub(super) struct View {
    pub(super) map: MaskMap,
    crop: Rect,
}

impl View {
    pub(super) fn of(editor: &Editor) -> Self {
        Self { map: editor.mask_map(), crop: editor.state().crop }
    }

    pub(super) fn seen(&self, [x, y]: [f64; 2]) -> MaskPoint {
        MaskPoint { x: (x - self.crop.left) / self.crop.width, y: (y - self.crop.top) / self.crop.height }
    }

    pub(super) fn in_frame(&self, x: f64, y: f64) -> [f64; 2] {
        [self.crop.left + x * self.crop.width, self.crop.top + y * self.crop.height]
    }

    pub(super) fn place(&self, x: f64, y: f64) -> [f64; 2] {
        self.map.to_photo(self.in_frame(x, y))
    }

    /// How long the longer side of the photo would be around a place where what the crop leaves of it is so wide.
    pub(super) fn long_at(&self, x: f64, y: f64, width: f64) -> f64 {
        self.map.scale_at(self.in_frame(x, y)) * width / self.crop.width
    }

    fn outline(&self, mask: &Mask) -> Option<MaskOutline> {
        let outline = masks::outline(mask, &self.map, self.crop.width + self.crop.height);
        let (grips, is_closed): (&[MaskGrip], _) = if mask.circle.is_some() {
            (&[MaskGrip::Middle, MaskGrip::Left, MaskGrip::Right, MaskGrip::Bottom, MaskGrip::Turn], true)
        } else {
            (&[MaskGrip::Middle, MaskGrip::From, MaskGrip::To], false)
        };
        let handles: Vec<_> = (grips.iter().zip(&outline.grips))
            .map(|(grip, point)| MaskHandle { grip: *grip, at: self.seen(*point) })
            .collect();
        let points = if is_closed { outline.lines.len() / 2 } else { 2 };
        let lines =
            outline.lines.chunks(points.max(1)).map(|line| line.iter().map(|point| self.seen(*point)).collect());
        (!handles.is_empty()).then(|| MaskOutline { lines: lines.collect(), handles, is_closed })
    }

    pub(super) fn area_in(&self, coverage: &Coverage, editor: &Editor) -> MaskArea {
        let (width, height) = editor.size();
        let long = f64::from(width.max(height));
        self.area(coverage.size(), &coverage.cells(), [width, height].map(|side| f64::from(side) / long))
    }

    /// Of what the server found, whose map is made for the shape of its photo.
    #[expect(clippy::cast_precision_loss, reason = "a few cells")]
    pub(super) fn area_of(&self, found: &Subject) -> MaskArea {
        let (width, height) = found.size();
        let long = width.max(height) as f64;
        self.area(found.size(), found.cells(), [width, height].map(|side| side as f64 / long))
    }

    /// Of a photo whose sides are such parts of its longer one.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "places among a few cells"
    )]
    fn area(&self, size: (usize, usize), cells: &[u8], sides: [f64; 2]) -> MaskArea {
        let scale = AREA_SIDE / self.crop.width.max(self.crop.height);
        let [width, height] = [self.crop.width, self.crop.height].map(|side| (side * scale).round().max(1.0) as usize);
        let part = |index: usize, count: usize| (index as f64 + 0.5) / count as f64;
        // The two cells around a place and how far it is on the way from the first to the second.
        let between = |place: f64, count: usize| {
            let place = (place * count as f64 - 0.5).clamp(0.0, (count - 1) as f64);
            (place as usize, (place as usize + 1).min(count - 1), place.fract() as f32)
        };
        let cell = |x: usize, y: usize| f32::from(cells[y * size.0 + x]);
        let at = |index: usize| {
            let [x, y] = self.place(part(index % width, width), part(index / width, height));
            let ((left, right, across), (above, below, down)) =
                (between(x / sides[0], size.0), between(y / sides[1], size.1));
            let row = |y: usize| cell(left, y) + (cell(right, y) - cell(left, y)) * across;
            (row(above) + (row(below) - row(above)) * down + 0.5) as u8
        };
        MaskArea { width: count(width), height: count(height), bytes: (0..width * height).map(at).collect() }
    }
}

pub(super) fn state_of(all: &[Mask], index: usize) -> Option<MaskState> {
    let (mask, name) = (all.get(index)?, masks::mask_name(all, index)?);
    let amount = |amount: &Amount| Some((*amount, masks::mask_amount(mask, setting_of(*amount)?)));
    let shape = |(name, shape): (masks::ShapeName, MaskShape<'_>)| ShapeState {
        kind: name.kind.into(),
        joining: name.joining.map(Into::into),
        number: name.number.map(count),
        is_around: name.is_around && shape.subject.is_none(),
        circle: shape.circle.map(|circle| MaskCircle { feather: circle.feather, angle: circle.angle }),
    };
    let shapes: Vec<_> = masks::shape_names(mask).into_iter().zip(mask.shapes()).map(shape).collect();
    Some(MaskState {
        kind: name.kind.into(),
        number: count(name.number),
        is_inverted: mask.inverted,
        can_copy: masks::full_for_mask(all, shapes.len()).is_none(),
        shapes,
        amounts: MASK_AMOUNTS.iter().filter_map(amount).collect(),
        limit: masks::full_for_shape(all, mask).map(limit_of),
        range: mask.brightness.map(Into::into),
        tint: mask.color.map(Into::into),
    })
}

#[uniffi::export]
impl PhotoEditor {
    /// Whether the server draws masks, without which there is no use in making any.
    pub fn draws_masks(&self) -> bool {
        self.library.account().is_some_and(|account| account.draws_masks())
    }

    /// The same for masks of several shapes.
    pub fn draws_shapes(&self) -> bool {
        self.library.account().is_some_and(|account| account.draws_mask_shapes())
    }

    pub fn masks(&self) -> MaskList {
        let editor = lock(&self.editor);
        let all = editor.masks();
        MaskList {
            masks: (0..all.len()).filter_map(|index| state_of(all, index)).collect(),
            limit: masks::full_for_mask(all, 1).map(limit_of),
        }
    }

    /// Adds a mask in the middle of what shows or of what is found in the photo, which changes nothing yet; its place, or
    /// `None` when there is no room or nothing of the kind is found.
    pub fn add_mask(&self, new: NewMask) -> Option<u32> {
        let mask = self.made(new, None)?;
        lock(&self.editor).add_mask(mask).map(count)
    }

    /// The same with a further shape of a mask.
    pub fn add_shape(&self, index: u32, new: NewMask, joining: MaskJoining) -> Option<u32> {
        let shape = self.made(new, Some(index))?;
        lock(&self.editor).add_shape(index as usize, shape, joining.into()).map(count)
    }

    /// Has a further shape do something else to those before it.
    pub fn join_shape(&self, place: MaskPlace, joining: MaskJoining) {
        lock(&self.editor).join_shape(place.into(), joining.into());
    }

    pub fn invert_shape(&self, place: MaskPlace) {
        lock(&self.editor).change_shape(place.into(), None, |shape| Mask { inverted: !shape.inverted, ..shape });
    }

    /// Takes a shape from its mask, which goes with the first one.
    pub fn remove_shape(&self, place: MaskPlace) {
        lock(&self.editor).remove_shape(place.into());
    }

    /// The same with another one like a mask.
    pub fn copy_mask(&self, index: u32) -> Option<u32> {
        let mut editor = lock(&self.editor);
        let mask = editor.masks().get(index as usize)?.clone();
        editor.add_mask(mask).map(count)
    }

    pub fn remove_mask(&self, index: u32) {
        lock(&self.editor).remove_mask(index as usize);
    }

    pub fn invert_mask(&self, index: u32) {
        lock(&self.editor).change_mask(index as usize, None, masks::inverted);
    }

    /// Sets what a mask adds to a number, or as far towards it as the slider goes. Until [`Self::let_go`] all of it is one
    /// step.
    pub fn set_mask_amount(&self, index: u32, amount: Amount, value: f64) {
        if let Some(setting) = setting_of(amount) {
            let hold = Some(MaskHold::Amount(setting));
            lock(&self.editor).change_mask(index as usize, hold, |mask| masks::with_mask_amount(mask, setting, value));
        }
    }

    /// The same with how softly the circle of a shape ends.
    pub fn set_mask_feather(&self, place: MaskPlace, feather: f64) {
        let place = ShapePlace::from(place);
        let hold = Some(MaskHold::Feather(place.shape));
        lock(&self.editor).change_shape(place, hold, |shape| masks::with_feather(shape, feather));
    }

    /// `None` for a shape that is only painted or found.
    pub fn mask_outline(&self, place: MaskPlace) -> Option<MaskOutline> {
        let editor = lock(&self.editor);
        let alone = masks::shape_at(editor.masks().get(place.mask as usize)?, place.shape as usize)?;
        View::of(&editor).outline(&alone)
    }

    /// Drags a shape to a point by what is held of it. Until [`Self::let_go`] all of it is one step.
    pub fn drag_mask(&self, place: MaskPlace, grip: MaskGrip, x: f64, y: f64) {
        let mut editor = lock(&self.editor);
        let point = View::of(&editor).place(x, y);
        reshape(&mut editor, place, |shape| masks::dragged(shape, grip.into(), point));
    }

    /// The same turning its circle clockwise by so many degrees.
    pub fn turn_mask(&self, place: MaskPlace, degrees: f64) {
        reshape(&mut lock(&self.editor), place, |shape| masks::turned_by(shape, degrees));
    }

    /// Where a mask is. Takes a moment.
    pub fn mask_area(&self, index: u32) -> Option<MaskArea> {
        let editor = lock(&self.editor).clone();
        let room = Arc::clone(&lock(&self.negative).room);
        // Nothing opens without the maps of its masks.
        let coverage = room.area(editor.masks().get(index as usize)?, None).ok()?;
        Some(View::of(&editor).area_in(&coverage, &editor))
    }
}

fn reshape(editor: &mut Editor, place: MaskPlace, change: impl FnOnce(Mask) -> Mask) {
    let place = ShapePlace::from(place);
    editor.change_shape(place, Some(MaskHold::Shape(place.shape)), change);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_masks_can_change_is_what_the_core_has() {
        assert_eq!(MASK_AMOUNTS.map(setting_of), masks::MASK_SETTINGS.map(Some));
    }
}
