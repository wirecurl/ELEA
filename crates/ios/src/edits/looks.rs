use std::sync::Arc;

use elea_library::{Base, Fitting, FittingProblem, Ground, Offer, PresetNote, PresetNoteKind, Sitting};
use elea_protocol::EditStyle;

use super::editor::{PhotoEditor, lock};
use super::negative::Negative;
use crate::{Engine, Picture, Problem};

/// Something that can be laid on a photo.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookOffer {
    pub id: String,
    pub kind: LookKind,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum LookKind {
    /// Light and colour are only corrected.
    Correction,
    /// A look of the app by its key.
    BuiltIn { key: String },
    /// One of the user's own.
    Preset { name: String, group: Option<String>, notes: Vec<PresetNote> },
}

/// Something a preset does not do as the file it was imported from says.
#[uniffi::remote(Record)]
pub struct PresetNote {
    pub kind: PresetNoteKind,
    pub detail: Option<String>,
}

#[uniffi::remote(Enum)]
pub enum PresetNoteKind {
    Profile,
    LookTable,
    OldProcess,
    WhiteBalance,
    Automatic,
    Masks,
    PointColor,
    Calibration,
    Texture,
    Clarity,
    Dehaze,
    Sharpening,
    NoiseReduction,
    Grain,
    Vignette,
    LensCorrection,
    LensBlur,
    Transform,
    Crop,
    Hdr,
    ParametricCurve,
    Other,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LookOffers {
    /// The correction, the looks of the app in their order and the presets.
    pub offers: Vec<LookOffer>,
    /// How many presets are not among them, because only a later version knows all their settings.
    pub later: u32,
}

/// The look, preset or correction a photo has.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LaidLook {
    /// The offer it is; `None` when that was changed or deleted since.
    pub offer: Option<String>,
    /// That of the preset, or of an imported look.
    pub name: Option<String>,
    /// In percent.
    pub strength: f64,
    /// Whether the strength can change: not of what a later version laid on in a way only it knows.
    pub is_mixable: bool,
    /// Laid on with its values as they are instead of fitted to the photo.
    pub is_exact: bool,
}

/// Why a look is not fitted to a photo now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FitProblem {
    Offline,
    /// The server has no small picture of the photo yet.
    NotReady,
    Failed,
}

/// All of a look on a photo, until something else of its light, colour or frame changes.
#[derive(Debug, uniffi::Object)]
pub struct FittedLook {
    ground: Ground,
    style: EditStyle,
}

/// What comes of fitting a look to a photo.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Fitted {
    /// With a problem it has its values as they are. `None` for what could not be shown so.
    pub look: Option<Arc<FittedLook>>,
    /// The middle of the photo in it, as a square.
    pub tile: Option<Picture>,
    pub problem: Option<FitProblem>,
}

/// A photo as looks are fitted to it.
#[derive(Debug)]
pub(super) struct Seated {
    ground: Ground,
    negative: Arc<Negative>,
    sitting: Sitting,
    side: u32,
}

#[uniffi::export]
impl Engine {
    pub fn look_offers(&self) -> Result<LookOffers, Problem> {
        let offers = self.ask(elea_library::Library::offers)?;
        let later = self.ask(elea_library::Library::later_presets)?;
        Ok(LookOffers {
            offers: offers.iter().map(LookOffer::from).collect(),
            later: u32::try_from(later).unwrap_or(u32::MAX),
        })
    }

    /// Reads the presets again in the background; [`crate::Event::PresetsChanged`] tells of new ones.
    pub fn refresh_presets(&self) {
        self.library.refresh_presets();
    }
}

#[uniffi::export]
impl PhotoEditor {
    /// The look the photo has; `None` without one.
    pub fn look(&self) -> Option<LaidLook> {
        let editor = lock(&self.editor).clone();
        let style = editor.style()?;
        Some(LaidLook {
            // Without the offers it is as if it were none of them.
            offer: self.library.offer_of(&style).ok().flatten(),
            strength: style.strength,
            is_mixable: editor.can_change_strength(),
            is_exact: style.exact,
            name: style.name,
        })
    }

    /// Fits an offer to the photo and shows that `side` pixels wide and high. `None` when there is no such offer any more.
    /// Takes a while.
    pub fn fit(&self, offer: String, side: u32) -> Result<Option<Fitted>, Problem> {
        let seated = self.seated(side);
        let ask = |error| Problem::of(&error, "");
        let Some(Fitting { style, problem }) = self.library.fitting(&seated.sitting, &offer).map_err(ask)? else {
            return Ok(None);
        };
        let tile = style.as_ref().map(|style| self.tile_of(&seated, Some(style))).transpose()?;
        let look = style.map(|style| Arc::new(FittedLook { ground: seated.ground.clone(), style }));
        Ok(Some(Fitted { look, tile, problem: problem.map(FitProblem::from) }))
    }

    /// The same without any look.
    pub fn plain_tile(&self, side: u32) -> Result<Picture, Problem> {
        self.tile_of(&self.seated(side), None)
    }

    /// Whether the look is still fitted to what the photo is now.
    pub fn fits(&self, look: &FittedLook) -> bool {
        lock(&self.editor).ground() == look.ground
    }

    /// Lays so many percent of a look on the photo in the place of the one it had; all else stays. Says whether it did: not
    /// when it no longer [fits](Self::fits).
    pub fn lay(&self, look: &FittedLook, strength: f64) -> bool {
        let mut editor = lock(&self.editor);
        let fits = editor.ground() == look.ground;
        if fits {
            editor.lay(look.style.clone(), strength);
        }
        fits
    }

    /// Leaves the look its values as they are instead of fitted to the photo.
    pub fn lay_exactly(&self) {
        lock(&self.editor).lay_exactly();
    }

    pub fn remove_look(&self) {
        lock(&self.editor).remove_style();
    }

    /// The end of a drag, all of which is undone at once.
    pub fn let_go(&self) {
        lock(&self.editor).settle();
    }

    /// In percent.
    pub fn set_strength(&self, strength: f64) {
        lock(&self.editor).set_strength(strength);
    }

    /// Whether a preset of light and colour may leave out exposure and white balance: not when it would be nothing then.
    pub fn has_more_than_exposure(&self) -> bool {
        lock(&self.editor).has_more_than_exposure()
    }

    /// Keeps light and colour as a preset of the user, with exposure and white balance only if `is_whole`: they are right for
    /// this one photo.
    pub fn create_preset(&self, name: String, group: Option<String>, is_whole: bool) -> Result<(), Problem> {
        let adjustments = lock(&self.editor).adjustments().clone();
        let server = self.library.account().map(|account| account.server).unwrap_or_default();
        self.library
            .create_preset(Base::Picture, &adjustments, &name, group.as_deref(), is_whole)
            .map_err(|error| Problem::of(&error, &server))
    }
}

impl PhotoEditor {
    fn seated(&self, side: u32) -> Arc<Seated> {
        let ground = lock(&self.editor).ground();
        let mut held = lock(&self.seated);
        if let Some(seated) = held.as_ref().filter(|seated| seated.ground == ground && seated.side == side) {
            return Arc::clone(seated);
        }
        let negative = Arc::clone(&lock(&self.negative));
        let sitting = self.library.sitting(self.key, &ground, &negative.room, side);
        let seated = Arc::new(Seated { ground, negative, sitting, side });
        *held = Some(Arc::clone(&seated));
        seated
    }

    fn tile_of(&self, seated: &Seated, style: Option<&EditStyle>) -> Result<Picture, Problem> {
        let tile = self.library.tile(&seated.negative.room, &seated.sitting, style);
        let tile = tile.map_err(|error| Problem::of(&error, ""))?;
        Ok(Picture { width: tile.width, height: tile.height, pixels: tile.pixels, version: 0, stands_in: false })
    }
}

impl From<&Offer> for LookOffer {
    fn from(offer: &Offer) -> Self {
        let kind = match offer {
            Offer::Correction => LookKind::Correction,
            Offer::Look(key) => LookKind::BuiltIn { key: key.clone() },
            Offer::Preset(preset) => {
                LookKind::Preset { name: preset.name.clone(), group: preset.group.clone(), notes: preset.notes.clone() }
            }
        };
        Self { id: offer.id(), kind }
    }
}

impl From<FittingProblem> for FitProblem {
    fn from(problem: FittingProblem) -> Self {
        match problem {
            FittingProblem::Offline => Self::Offline,
            FittingProblem::NotReady => Self::NotReady,
            FittingProblem::Failed => Self::Failed,
        }
    }
}
