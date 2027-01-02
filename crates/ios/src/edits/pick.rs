use std::sync::Arc;

use elea_library::Unpicked;

use super::amounts::{ColourPart, ColourRange};
use super::editor::{PhotoEditor, lock};

/// What comes of taking the white balance or a colour from a place in the photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Picking {
    Picked,
    TooBright,
    TooDark,
    TooColourful,
    /// There is nothing of the photo.
    Beside,
}

impl From<Option<Result<(), Unpicked>>> for Picking {
    fn from(picked: Option<Result<(), Unpicked>>) -> Self {
        match picked {
            Some(Ok(())) => Self::Picked,
            Some(Err(Unpicked::TooBright)) => Self::TooBright,
            Some(Err(Unpicked::TooDark)) => Self::TooDark,
            Some(Err(Unpicked::TooColourful)) => Self::TooColourful,
            None => Self::Beside,
        }
    }
}

/// Places are parts of what the edit leaves of the photo, 0 to 1 across and down.
#[uniffi::export]
impl PhotoEditor {
    /// Sets the temperature and the tint in one step so that what lies at a place becomes grey.
    pub fn pick_white(&self, x: f64, y: f64) -> Picking {
        let (at, room) = (self.in_frame(x, y), Arc::clone(&lock(&self.negative).room));
        lock(&self.editor).pick_white(&room, at).into()
    }

    /// Takes hold of this part of the ranges that change what lies at a place, for [`Self::move_aimed`], and tells
    /// them, the one that does so the most first. None where there is no colour.
    pub fn aim(&self, part: ColourPart, x: f64, y: f64) -> Vec<ColourRange> {
        let (at, room) = (self.in_frame(x, y), Arc::clone(&lock(&self.negative).room));
        let Some(aim) = lock(&self.editor).aim(&room, at, part.into()) else { return Vec::new() };
        let ranges = [Some(aim.range), aim.beside.map(|(range, _)| range)];
        ranges.into_iter().flatten().filter_map(|range| ColourRange::ALL.get(range).copied()).collect()
    }

    /// Changes what is held by so much from what it was. Until [`Self::let_go`] all of it is one step.
    pub fn move_aimed(&self, by: f64) {
        lock(&self.editor).move_aimed(by);
    }
}

impl PhotoEditor {
    pub(super) fn in_frame(&self, x: f64, y: f64) -> [f64; 2] {
        let crop = self.crop().crop;
        [crop.left + x * crop.width, crop.top + y * crop.height]
    }
}
