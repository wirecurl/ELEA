//! A brush on the masks of a photo. What it paints stays here, and each point of a finger comes over once.

use std::sync::{Arc, Mutex};

use elea_library::masks::{self, Joining, ShapePlace};
use elea_library::stroke::{Brush, room_in};
use elea_library::{BrushStroke, MAX_AMOUNT};

use super::editor::{PhotoEditor, lock};
use super::masking::{MaskArea, MaskJoining, MaskPlace, MaskState, View, state_of};

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskBrush {
    /// 1 to 100, each step the same part larger than the one before.
    pub size: f64,
    /// 0 to 100 percent.
    pub softness: f64,
    pub erases: bool,
}

impl From<MaskBrush> for Brush {
    fn from(MaskBrush { size, softness, erases }: MaskBrush) -> Self {
        Self { size, softness: softness.clamp(0.0, MAX_AMOUNT), erases }
    }
}

/// A stroke while it is being painted.
#[derive(Debug, uniffi::Object)]
pub struct Painting {
    place: ShapePlace,
    /// Of a shape that begins with it.
    joining: Joining,
    brush: Brush,
    /// In parts of the longer side of the photo.
    radius: f64,
    view: View,
    /// How many points it may have.
    room: usize,
    path: Mutex<Vec<[f64; 2]>>,
}

impl Painting {
    fn drawn(&self) -> Option<BrushStroke> {
        let path = lock(&self.path).clone();
        self.brush.stroke_along(&path, self.radius, self.room)
    }
}

#[uniffi::export]
impl Painting {
    /// Goes on to a place in what the crop leaves of the photo.
    pub fn go_to(&self, x: f64, y: f64) {
        let place = self.view.place(x, y);
        let mut path = lock(&self.path);
        if path.last() != Some(&place) {
            path.push(place);
        }
    }

    /// How far it reaches around a place, where what the crop leaves of the photo is so wide.
    pub fn radius_at(&self, x: f64, y: f64, width: f64) -> f64 {
        self.radius * self.view.long_at(x, y, width)
    }
}

/// What a stroke begins without a word on how is a mask, for which that says nothing.
fn joined(joining: Option<MaskJoining>) -> Joining {
    joining.map_or(Joining::Add, Into::into)
}

#[uniffi::export]
impl PhotoEditor {
    /// The mask at a place as a stroke finds it that may begin there, which is after the last one of the masks or of its
    /// shapes; `None` beyond that.
    pub fn begun_mask(&self, place: MaskPlace, joining: Option<MaskJoining>) -> Option<MaskState> {
        let (mut all, index) = (lock(&self.editor).masks().to_vec(), place.mask as usize);
        let begun = masks::begun_at(&all, place.into(), joined(joining))?;
        all.truncate(index);
        all.push(begun);
        state_of(&all, index)
    }

    /// Whether a further stroke of a shape fits, or one that begins it.
    pub fn takes_stroke(&self, place: MaskPlace) -> bool {
        room_in(lock(&self.editor).masks(), place.into()) > 0
    }

    /// How far a brush reaches around a place in what the crop leaves of the photo, which is so wide.
    pub fn brush_radius(&self, brush: MaskBrush, x: f64, y: f64, width: f64) -> f64 {
        let long = View::of(&lock(&self.editor)).long_at(x, y, width);
        Brush::from(brush).radius_on(long) * long
    }

    /// Begins a stroke at a place in what the crop leaves of the photo, which is so wide. It changes nothing before
    /// [`Self::keep_stroke`].
    pub fn begin_stroke(
        &self,
        place: MaskPlace,
        joining: Option<MaskJoining>,
        brush: MaskBrush,
        x: f64,
        y: f64,
        width: f64,
    ) -> Arc<Painting> {
        let editor = lock(&self.editor);
        let (view, place, joining) = (View::of(&editor), ShapePlace::from(place), joined(joining));
        let mask = masks::begun_at(editor.masks(), place, joining).unwrap_or_default();
        let brush = Brush::from(brush).on(&mask, place.shape);
        let (radius, path) = (brush.radius_on(view.long_at(x, y, width)), vec![view.place(x, y)]);
        let room = room_in(editor.masks(), place);
        Arc::new(Painting { place, joining, brush, radius, view, room, path: Mutex::new(path) })
    }

    /// Adds what was painted in one step; whether it fits.
    pub fn keep_stroke(&self, painting: &Painting) -> bool {
        let drawn = painting.drawn();
        drawn.is_some_and(|drawn| lock(&self.editor).add_stroke(painting.place, painting.joining, drawn))
    }

    /// Where a mask is with what is being painted on it. Takes a moment.
    pub fn painted_area(&self, painting: &Painting) -> Option<MaskArea> {
        let editor = lock(&self.editor).clone();
        let room = Arc::clone(&lock(&self.negative).room);
        let mask = masks::begun_at(editor.masks(), painting.place, painting.joining)?;
        let drawn = painting.drawn()?;
        let coverage = room.area(&mask, Some((painting.place.shape, &drawn))).ok()?;
        Some(View::of(&editor).area_in(&coverage, &editor))
    }
}
