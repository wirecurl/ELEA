mod amounts;
mod close_up;
mod crop;
mod curve;
mod editor;
mod improvements;
mod looks;
mod masking;
mod masks;
mod negative;
mod painting;
mod persons;
mod pick;
mod ranges;
mod search;

use elea_library::EditStatus as Status;

pub use amounts::{Amount, ColourPart, ColourRange, Scale, Tone, scale_of};
pub use close_up::{
    CloseUpGround, PixelArea, ReadPixels, Refinement, Retouch, Unedited, close_up_ground, needed_to_refine,
};
pub use crop::{CropBox, CropGrip, CropState, Levelling, Ratio};
pub use curve::{Channel, Curve, CurvePoint, EditSection};
pub use editor::{
    Drawing, EditLock, EditMoment, EditState, GrainShape, Light, LightSearch, Opening, PhotoEditor, Widening,
};
pub use improvements::{
    Improvable, ImprovedStage, ImprovementLack, ImprovementStart, Improving, LaidImprovement, SomebodyState, Suit,
    improvements_of,
};
pub use looks::{FitProblem, Fitted, FittedLook, LaidLook, LookKind, LookOffer, LookOffers};
pub use masking::{
    MaskArea, MaskCircle, MaskGrip, MaskHandle, MaskJoining, MaskKind, MaskLimit, MaskList, MaskOutline, MaskPlace,
    MaskPoint, MaskState, NewMask, ShapeState, mask_amounts,
};
pub use masks::{BrightnessLeft, Cells, Cover, Found, Layer, TintsLeft};
pub use negative::{Corners, Detail, Development, Framing, Negative, Table, Texels};
pub use painting::{MaskBrush, Painting};
pub use persons::{PersonSide, PersonState};
pub use pick::Picking;
pub use ranges::{MaskRange, MaskTint, usual_tolerance};
pub use search::{Finding, Offer, SearchProblem, Sought, SubjectSearch};

use crate::{Engine, Problem};

/// How far the edit of a photo is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditStatus {
    /// It shows as its file is.
    None,
    Ready,
    /// The server has still to draw it.
    Pending,
    /// The server could not draw it, so the photo shows as before.
    Failed,
}

impl From<Status> for EditStatus {
    fn from(status: Status) -> Self {
        match status {
            Status::None => Self::None,
            Status::Ready => Self::Ready,
            Status::Pending => Self::Pending,
            Status::Failed => Self::Failed,
        }
    }
}

/// What a change of edits did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Edited {
    /// How many photos show differently now.
    pub count: u32,
    /// Takes it back when handed to [`Engine::undo_edits`]; empty when there is nothing to undo.
    pub undo: String,
}

impl From<elea_library::Edited> for Edited {
    fn from(edited: elea_library::Edited) -> Self {
        Self { count: u32::try_from(edited.count).unwrap_or(u32::MAX), undo: edited.undo }
    }
}

#[uniffi::export]
impl Engine {
    pub fn edit_status(&self, key: i64) -> Result<EditStatus, Problem> {
        self.ask(|library| library.edit_summary(key)).map(|summary| summary.status.into())
    }

    /// Shows photos as their files are, whoever edited them and with whatever. Shows at once and reaches the server when
    /// it can.
    pub fn reset_edits(&self, keys: Vec<i64>) -> Result<Edited, Problem> {
        self.ask(|library| library.reset_edits(&keys)).map(Edited::from)
    }

    /// Takes back what a change of edits did, except to photos edited again since.
    pub fn undo_edits(&self, undo: String) -> Result<(), Problem> {
        self.ask(|library| library.undo_edits(&undo))
    }
}
