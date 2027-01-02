use std::sync::Arc;

use elea_library::{Editor, Grip, Levelling as Came, Projection, Ratio as Kept, Rect};

use super::editor::{PhotoEditor, lock};
use super::negative::{Corners, corners, rows};

/// What a crop can be kept to, whichever of its sides is the longer one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Ratio {
    Free,
    /// That of the photo.
    Original,
    Square,
    FourToThree,
    ThreeToTwo,
    SixteenToNine,
}

impl From<Kept> for Ratio {
    fn from(ratio: Kept) -> Self {
        match ratio {
            Kept::Free => Self::Free,
            Kept::Original => Self::Original,
            Kept::Square => Self::Square,
            Kept::FourToThree => Self::FourToThree,
            Kept::ThreeToTwo => Self::ThreeToTwo,
            Kept::SixteenToNine => Self::SixteenToNine,
        }
    }
}

impl From<Ratio> for Kept {
    fn from(ratio: Ratio) -> Self {
        match ratio {
            Ratio::Free => Self::Free,
            Ratio::Original => Self::Original,
            Ratio::Square => Self::Square,
            Ratio::FourToThree => Self::FourToThree,
            Ratio::ThreeToTwo => Self::ThreeToTwo,
            Ratio::SixteenToNine => Self::SixteenToNine,
        }
    }
}

/// What came of levelling a photo by its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Levelling {
    Changed,
    /// It was so already.
    Level,
    /// Nothing in it tells.
    Unclear,
}

/// A part of the frame, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CropBox {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl From<Rect> for CropBox {
    fn from(Rect { left, top, width, height }: Rect) -> Self {
        Self { left, top, width, height }
    }
}

/// Which side or corner of a crop is dragged: -1 is left and top, 1 right and bottom. With both 0 all of it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CropGrip {
    pub across: i8,
    pub down: i8,
}

/// How a photo lies in the frame that it is cropped in, which is as large as the photo after its quarter turns.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CropState {
    pub frame_width: f64,
    pub frame_height: f64,
    pub crop: CropBox,
    /// From a place in the frame to the one in the photo, both 0 to 1 across and down: the rows of the matrix. Around
    /// the crop, also outside of the frame, there may be nothing of the photo.
    pub rows: Vec<f32>,
    /// As in a [`super::Drawing`], of the crop.
    pub corners: Option<Corners>,
    pub ratio: Ratio,
    /// The ratio the crop has just now, whether it is kept to it or not.
    pub near_ratio: Option<Ratio>,
    /// Whether the crop is kept upright, which only some ratios are.
    pub is_upright: bool,
    pub has_orientation: bool,
}

impl CropState {
    pub(super) fn of(editor: &Editor) -> Self {
        let state = editor.state();
        let (width, height) = (state.frame_width, state.frame_height);
        let to_photo = editor.geometry().source(state.width, state.height);
        let in_parts = Projection::affine([state.width.recip(), 0.0, 0.0], [0.0, state.height.recip(), 0.0]);
        let map = Projection::affine([width, 0.0, 0.0], [0.0, height, 0.0]).then(&to_photo).then(&in_parts);
        Self {
            frame_width: width,
            frame_height: height,
            crop: state.crop.into(),
            rows: rows(&map),
            corners: corners(&editor.adjustments().vignette, state.pixel_width, state.pixel_height),
            ratio: state.ratio.into(),
            near_ratio: editor.near_ratio().map(Ratio::from),
            is_upright: state.upright,
            has_orientation: state.has_orientation,
        }
    }
}

#[uniffi::export]
impl PhotoEditor {
    pub fn crop(&self) -> CropState {
        CropState::of(&lock(&self.editor))
    }

    /// Whether the server draws a photo in perspective, without which none is to be made.
    pub fn draws_perspective(&self) -> bool {
        self.library.account().is_some_and(|account| account.draws_perspective())
    }

    /// Takes hold of the crop as it is, for [`Self::drag_crop`].
    pub fn grab_crop(&self) {
        lock(&self.editor).grab();
    }

    /// Drags the crop by pixels of the frame since [`Self::grab_crop`], or from where it is without that, as far as
    /// there is something of the photo. Until [`Self::let_go`] all of it is one step.
    pub fn drag_crop(&self, grip: CropGrip, x: f64, y: f64) {
        lock(&self.editor).drag(Grip { x: grip.across, y: grip.down }, x, y);
    }

    /// Has the crop show the photo `factor` times as large as it does now around a point of the frame, in one step with
    /// what is dragged.
    pub fn zoom_crop(&self, factor: f64, x: f64, y: f64) {
        lock(&self.editor).zoom(factor, x, y);
    }

    /// Whether the photo is large enough to be cut to a ratio.
    pub fn takes_ratio(&self, ratio: Ratio) -> bool {
        lock(&self.editor).takes_ratio(ratio.into())
    }

    pub fn set_ratio(&self, ratio: Ratio) {
        lock(&self.editor).set_ratio(ratio.into());
    }

    pub fn set_upright(&self, is_upright: bool) {
        lock(&self.editor).set_upright(is_upright);
    }

    /// Turns the photo clockwise by quarters.
    pub fn turn(&self, quarters: u8) {
        lock(&self.editor).turn(quarters);
    }

    pub fn mirror(&self) {
        lock(&self.editor).mirror();
    }

    /// Straightens the photo as its lines tell, and tilts it where the server draws that. Takes a few pictures of the
    /// screen.
    pub fn level(&self) -> Levelling {
        let room = Arc::clone(&lock(&self.negative).room);
        match lock(&self.editor).level(&room, self.draws_perspective()) {
            Came::Changed => Levelling::Changed,
            Came::Level => Levelling::Level,
            Came::Unclear => Levelling::Unclear,
        }
    }
}
