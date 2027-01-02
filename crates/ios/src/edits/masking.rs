//! The masks of a photo while somebody makes and changes them. Their places are told in what the crop leaves of the photo,
//! 0 to 1 across and down, and may lie beside that.

use std::collections::HashMap;
use std::sync::Arc;

use elea_color::Coverage;
use elea_library::masks::{self, Full, GradientEnd, MaskGrip as Held, MaskKind as Kind, MaskMap, Radius, ShapePlace};
use elea_library::{Editor, MAX_MASKS, MAX_SHAPES, Mask, MaskHold, Rect, Setting};

use super::amounts::{Amount, Place};
use super::editor::{PhotoEditor, lock};
use super::negative::count;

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

/// What a new mask is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum NewMask {
    Gradient,
    Circle,
}

/// What is in the way of a further mask, with how many there can be of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MaskLimit {
    Masks { most: u32 },
    Shapes { most: u32 },
}

/// A mask as its controls tell it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MaskState {
    pub kind: MaskKind,
    /// Among those of its kind, from 1 on.
    pub number: u32,
    /// Whether it is everywhere but there, which the name of a background says already.
    pub is_inverted: bool,
    /// How many shapes it is made of.
    pub shapes: u32,
    /// What of its circle has a number; `None` without one.
    pub circle: Option<MaskCircle>,
    /// What it adds to each of [`mask_amounts`].
    pub amounts: HashMap<Amount, f64>,
    /// Whether there is room for another one like it.
    pub can_copy: bool,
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

fn limit_of(full: Full) -> MaskLimit {
    match full {
        Full::Masks => MaskLimit::Masks { most: count(MAX_MASKS) },
        // The rest is about further shapes of one mask.
        Full::Shapes | Full::Parts | Full::Subjects | Full::OtherSubject => {
            MaskLimit::Shapes { most: count(MAX_SHAPES) }
        }
    }
}

/// From what the crop leaves of a photo to the places of its masks and back.
struct View {
    map: MaskMap,
    crop: Rect,
}

impl View {
    fn of(editor: &Editor) -> Self {
        Self { map: editor.mask_map(), crop: editor.state().crop }
    }

    fn seen(&self, [x, y]: [f64; 2]) -> MaskPoint {
        MaskPoint { x: (x - self.crop.left) / self.crop.width, y: (y - self.crop.top) / self.crop.height }
    }

    fn place(&self, x: f64, y: f64) -> [f64; 2] {
        self.map.to_photo([self.crop.left + x * self.crop.width, self.crop.top + y * self.crop.height])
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

    /// Of a photo whose sides are such parts of its longer one.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "places among a few cells"
    )]
    fn area(&self, coverage: &Coverage, sides: [f64; 2]) -> MaskArea {
        let scale = AREA_SIDE / self.crop.width.max(self.crop.height);
        let [width, height] = [self.crop.width, self.crop.height].map(|side| (side * scale).round().max(1.0) as usize);
        let (size, cells) = (coverage.size(), coverage.cells());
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

fn state_of(all: &[Mask], index: usize) -> Option<MaskState> {
    let (mask, name) = (all.get(index)?, masks::mask_name(all, index)?);
    let amount = |amount: &Amount| Some((*amount, masks::mask_amount(mask, setting_of(*amount)?)));
    let shapes = 1 + mask.parts.len();
    Some(MaskState {
        kind: name.kind.into(),
        number: count(name.number),
        is_inverted: mask.inverted,
        shapes: count(shapes),
        circle: mask.circle.map(|circle| MaskCircle { feather: circle.feather, angle: circle.angle }),
        amounts: MASK_AMOUNTS.iter().filter_map(amount).collect(),
        can_copy: masks::full_for_mask(all, shapes).is_none(),
    })
}

#[uniffi::export]
impl PhotoEditor {
    /// Whether the server draws masks, without which there is no use in making any.
    pub fn draws_masks(&self) -> bool {
        self.library.account().is_some_and(|account| account.draws_masks())
    }

    pub fn masks(&self) -> MaskList {
        let editor = lock(&self.editor);
        let all = editor.masks();
        MaskList {
            masks: (0..all.len()).filter_map(|index| state_of(all, index)).collect(),
            limit: masks::full_for_mask(all, 1).map(limit_of),
        }
    }

    /// Adds a mask in the middle of what shows, which changes nothing yet; its place, or `None` when there is no room.
    pub fn add_mask(&self, new: NewMask) -> Option<u32> {
        let mut editor = lock(&self.editor);
        let (edit, size) = (editor.geometry(), editor.size());
        let mask = match new {
            NewMask::Gradient => masks::new_gradient(&edit, size),
            NewMask::Circle => masks::new_circle(&edit, size),
        };
        editor.add_mask(mask).map(count)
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

    /// The same with how softly its circle ends.
    pub fn set_mask_feather(&self, index: u32, feather: f64) {
        let (place, hold) = (first_shape(index), Some(MaskHold::Feather(0)));
        lock(&self.editor).change_shape(place, hold, |shape| masks::with_feather(shape, feather));
    }

    /// A shape of a mask, counted from 0; `None` for what is only painted or found.
    pub fn mask_outline(&self, index: u32, shape: u32) -> Option<MaskOutline> {
        let editor = lock(&self.editor);
        let alone = masks::shape_at(editor.masks().get(index as usize)?, shape as usize)?;
        View::of(&editor).outline(&alone)
    }

    /// Drags the first shape of a mask to a place by what is held of it. Until [`Self::let_go`] all of it is one step.
    pub fn drag_mask(&self, index: u32, grip: MaskGrip, x: f64, y: f64) {
        let mut editor = lock(&self.editor);
        let place = View::of(&editor).place(x, y);
        reshape(&mut editor, index, |shape| masks::dragged(shape, grip.into(), place));
    }

    /// The same turning its circle clockwise by so many degrees.
    pub fn turn_mask(&self, index: u32, degrees: f64) {
        reshape(&mut lock(&self.editor), index, |shape| masks::turned_by(shape, degrees));
    }

    /// Where a mask is. Takes a moment.
    pub fn mask_area(&self, index: u32) -> Option<MaskArea> {
        let editor = lock(&self.editor).clone();
        let room = Arc::clone(&lock(&self.negative).room);
        // Nothing opens without the maps of its masks.
        let coverage = room.area(editor.masks().get(index as usize)?, None).ok()?;
        let (width, height) = editor.size();
        let long = f64::from(width.max(height));
        Some(View::of(&editor).area(&coverage, [width, height].map(|side| f64::from(side) / long)))
    }
}

fn reshape(editor: &mut Editor, index: u32, change: impl FnOnce(Mask) -> Mask) {
    editor.change_shape(first_shape(index), Some(MaskHold::Shape(0)), change);
}

fn first_shape(index: u32) -> ShapePlace {
    ShapePlace { mask: index as usize, shape: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_masks_can_change_is_what_the_core_has() {
        assert_eq!(MASK_AMOUNTS.map(setting_of), masks::MASK_SETTINGS.map(Some));
    }
}
