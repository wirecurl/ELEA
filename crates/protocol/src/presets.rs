//! Presets: light and colour under a name, which a user applies to photos.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::adjustments::{Adjustments, strict};

/// A preset of a user. Photos take over its settings, so changing or deleting it changes no photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: Uuid,
    pub name: String,
    /// The group it is listed under, if any.
    pub group: Option<String>,
    pub adjustments: Adjustments,
    /// What the file it was imported from sets that Elea cannot draw. Without notes it does all the file says.
    pub notes: Vec<PresetNote>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Something a preset file sets that is left out or only close.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresetNote {
    pub kind: PresetNoteKind,
    /// The name of the profile, or the names of the settings as they are in the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a [`PresetNote`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PresetNoteKind {
    /// A camera or colour profile, which only the maker's software has.
    Profile,
    /// A look with a table of its own.
    LookTable,
    /// Settings of an old process version, which mean something else.
    OldProcess,
    /// A fixed colour temperature, which only fits a raw file, or one chosen by the program.
    WhiteBalance,
    /// Tones or colours the program chooses for each photo.
    Automatic,
    /// Changes of a part of the photo.
    Masks,
    /// Colours picked one by one.
    PointColor,
    /// The colours of the camera's primaries.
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
    /// A crop, which a preset never touches here.
    Crop,
    Hdr,
    /// The regions of the parametric curve: they are drawn, but only close to it.
    ParametricCurve,
    /// Settings Elea does not know, named in `detail`.
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetCreate {
    pub name: String,
    #[serde(default)]
    pub group: Option<String>,
    /// Their temperature is that of a picture, also when they come from a photo that starts from sensor data.
    #[serde(deserialize_with = "strict::adjustments")]
    pub adjustments: Adjustments,
}

/// The new name and group of a preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetRename {
    pub name: String,
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetSelection {
    pub preset_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetMove {
    pub preset_ids: Vec<Uuid>,
    /// The group they go to; missing to take them out of theirs.
    pub group: Option<String>,
}

/// What came of a file with presets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresetImport {
    /// The new ones.
    pub presets: Vec<Preset>,
    /// How many the user had already, exactly the same.
    pub existing: u32,
    /// How many the user had from an earlier import that could only note what they do now.
    pub updated: u32,
    pub failed: Vec<PresetFailure>,
    /// How many files of an archive are something else than presets.
    pub ignored: u32,
}

/// A file that gave no preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PresetFailure {
    /// Its name, without the folders of an archive.
    pub file: String,
    pub reason: PresetFailureReason,
    /// What it would set, when that is nothing Elea can draw.
    pub notes: Vec<PresetNote>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PresetFailureReason {
    /// It is no preset in a form Elea reads.
    NotAPreset,
    /// It is broken or cut off.
    Damaged,
    TooLarge,
    /// A camera or colour profile, not a preset.
    Profile,
    /// All it sets is something Elea cannot draw.
    NothingUsable,
    /// An archive in the archive, or of a kind Elea does not open.
    Archive,
    /// It needs a password.
    Encrypted,
    /// The user has as many presets, or tables of looks, as there may be.
    Full,
}
