//! Types of the Elea HTTP API, shared by the server and its Rust clients.
//!
//! Bodies are JSON with camelCase fields, ids are UUIDv7 strings and times RFC 3339 in UTC. The server generates the OpenAPI document from these types;
//! a copy is checked in as `openapi.json` beside this crate's manifest.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime, PrimitiveDateTime};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

mod adjustments;
mod edit;
mod eyes;
mod keyword;
mod masks;
mod perspective;
mod presets;
mod process;
mod retouch;
mod sensor;
mod trim;

pub use adjustments::{
    Adjustments, CURVE_END, ColorRange, ColorRanges, CurvePoint, Curves, Grading, Grain, Look, MAX_AMOUNT,
    MAX_CURVE_POINTS, MAX_EXPOSURE, MAX_LOOK_NAME, PROCESS, Sharpness, Tone, Vignette,
};
pub use edit::{
    AssetEdit, CropArea, EditAction, EditAuthor, EditHistory, EditHistoryEntry, EditRendering, EditState, EditStep,
    EditStyle, MAX_STRAIGHTEN, MIN_CROP, PhotoEdit, PhotoVersion, PixelArea,
};
pub use eyes::RedEye;
pub use keyword::{Keyword, MAX_KEYWORD};
pub use masks::{
    BRUSH_RADII, BrightnessRange, BrushStroke, CIRCLE_RADII, MASK_REACH, MAX_MASKS, MAX_PARTS, MAX_SHAPES,
    MAX_STROKE_POINTS, MAX_STROKES, MAX_SUBJECTS, MIN_GRADIENT, Mask, MaskAdjustments, MaskCircle, MaskGradient,
    MaskPart, MaskShape, MaskSubject, SubjectKind, TintRange,
};
pub use perspective::{MAX_TILT, Perspective, Projection};
pub use presets::{
    Preset, PresetCreate, PresetFailure, PresetFailureReason, PresetImport, PresetMove, PresetNote, PresetNoteKind,
    PresetRename, PresetSelection,
};
pub use process::{Exposing, PROCESS_SINCE, newest_process, settle};
pub use retouch::{RetouchPiece, RetouchSpot};
pub use sensor::{RAW_PROCESS, RawRefusal, SensorLight};
pub use trim::{
    AssetTrim, MIN_TRIMMED_MS, TrimAction, TrimHistory, TrimHistoryEntry, VideoTrim, VideoTrimChange, VideoTrimUndo,
};

/// The body of every error response. Clients map `error` to translated text; `message` is for logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    /// A stable `snake_case` code.
    pub error: String,
    /// An English description for logs, not shown to users.
    pub message: String,
    /// For errors about some of the assets a request names: those assets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asset_ids: Vec<Uuid>,
}

/// The answer of the health check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: String,
    pub version: String,
}

/// What a client needs to know about the server before anyone signs in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[expect(clippy::struct_excessive_bools, reason = "each says another thing about the server")]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub version: String,
    /// No account exists yet, so the first admin still has to be invited (`elea-server invite-admin`).
    pub needs_setup: bool,
    /// Users can sign in with passkeys: `ELEA_PUBLIC_URL` names an HTTPS or localhost address.
    pub passkeys: bool,
    /// Which settings of an edit the server knows beside those that every server does, which 0 stands for: from 1 on
    /// texture, clarity, dehazing and the vignette, from 2 on grain, from 3 on the perspective, from 4 on masks,
    /// from 5 on spots of retouching, from 6 on sharpness, noise and noise in colour. From 7 on it trims videos,
    /// from 8 on it draws the colour ranges of masks. From 10 on it knows masks of several parts and ranges that are
    /// inverted, from 11 on red eyes, from 12 on the `process` of an exposure, from 13 on edits that start from the sensor
    /// data of a RAW, from 14 on masks of the subject of a photo, from 15 on those of its sky and of two subjects,
    /// from 16 on those of a person in it, from 17 on those of everyone in it.
    #[serde(default)]
    pub editing: u32,
    /// What a search knows beside what it does on every server, which 0 stands for: from 1 on stars, keywords and
    /// filters without a text.
    #[serde(default)]
    pub searching: u32,
    /// Whether the server makes copies to pass on: from 1 on it does, 0 stands for one that does not.
    #[serde(default)]
    pub copying: u32,
    /// Whether album links let visitors download copies without the place: from 1 on they do unless `originals` is set,
    /// 0 stands for a server whose links always give the originals.
    #[serde(default)]
    pub linking: u32,
    /// Whether the server finds the subject of a photo for a mask. That its model is ready is only told when it is asked
    /// for one.
    #[serde(default)]
    pub subjects: bool,
    /// Whether the server finds the sky of a photo for a mask: that this is on and its models are ready.
    #[serde(default)]
    pub sky: bool,
    /// The same for the persons in it, each with a mask of their own.
    #[serde(default)]
    pub persons: bool,
}

/// What this version has for [`ServerInfo::copying`].
pub const COPYING: u32 = 2;

/// From which [`ServerInfo::copying`] on a server copies several versions of a photo. Before, it refuses to hear of any.
pub const COPY_VERSIONS_SINCE: u32 = 2;

/// What this version has for [`ServerInfo::linking`].
pub const LINKING: u32 = 1;

/// What this version has for [`ServerInfo::searching`].
pub const SEARCHING: u32 = 1;

/// What this version has for [`ServerInfo::editing`].
pub const EDITING: u32 = 17;

/// From which [`ServerInfo::editing`] on a server knows the perspective. Before, it refuses an edit that mentions one.
pub const PERSPECTIVE_SINCE: u32 = 3;

/// The same for masks.
pub const MASKS_SINCE: u32 = 4;

/// The same for spots of retouching.
pub const RETOUCH_SINCE: u32 = 5;

/// From which [`ServerInfo::editing`] on a server trims videos.
pub const TRIMMING_SINCE: u32 = 7;

/// The same as [`PERSPECTIVE_SINCE`] for the colour ranges of masks.
pub const MASK_COLORS_SINCE: u32 = 8;

/// From which [`ServerInfo::editing`] on a server keeps versions of photos. Before, it refuses to hear of any.
pub const VERSIONS_SINCE: u32 = 9;

/// The same for masks of several shapes, and for ranges that leave everything but what they say.
pub const MASK_SHAPES_SINCE: u32 = 10;

/// The same as [`PERSPECTIVE_SINCE`] for red eyes.
pub const EYES_SINCE: u32 = 11;

/// The same for edits that start from the sensor data of a RAW, which it tells of from then on.
pub const RAW_SINCE: u32 = 13;

/// The same as [`PERSPECTIVE_SINCE`] for masks of the subject.
pub const SUBJECTS_SINCE: u32 = 14;

/// The same for masks of the sky.
pub const SKY_SINCE: u32 = 15;

/// From here on the server draws masks of one person.
pub const PERSONS_SINCE: u32 = 16;

/// The signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: Uuid,
    pub username: String,
    pub name: String,
    pub is_admin: bool,
    pub personal_library_id: Uuid,
}

/// A page the navigation of the library leads to. The photos themselves are not among them, as they always stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum NavigationEntry {
    Albums,
    Collections,
    People,
    Places,
    Favourites,
    Archive,
    Duplicates,
    GuestPhotos,
    Trash,
}

/// How the user has the navigation, in every browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NavigationSettings {
    /// What the navigation leaves out. The pages themselves stay as they are.
    pub hidden: Vec<NavigationEntry>,
}

/// What an invitation link grants, shown before it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InvitationInfo {
    /// The account will be an admin.
    pub admin: bool,
    /// Nobody has an account yet, so an admin's invitation also lets a backup be restored.
    pub first: bool,
}

/// Accepting an invitation: the new account's sign-in and display name.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvitationAccept {
    /// 1 to 64 characters of `a-z`, `0-9`, `.`, `_` and `-` after trimming; upper case is lowered.
    pub username: String,
    /// 1 to 100 characters after trimming.
    pub name: String,
    /// 10 to 1024 bytes.
    pub password: String,
}

impl fmt::Debug for InvitationAccept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InvitationAccept")
            .field("username", &self.username)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Signing in to the web app with a password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionCreate {
    pub username: String,
    pub password: String,
}

impl fmt::Debug for SessionCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionCreate").field("username", &self.username).finish_non_exhaustive()
    }
}

/// The kind of system an app runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DevicePlatform {
    Ios,
    Android,
    Macos,
    Windows,
    Linux,
}

/// Signing in an app install, which gets its own device token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceCreate {
    pub username: String,
    pub password: String,
    /// 1 to 100 characters after trimming, such as "Anna's iPhone".
    pub device_name: String,
    pub platform: DevicePlatform,
}

impl fmt::Debug for DeviceCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCreate")
            .field("username", &self.username)
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

/// A new device token. It is shown only in this answer; apps send it as `Authorization: Bearer <token>`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCreated {
    pub device_id: Uuid,
    pub token: String,
}

impl fmt::Debug for DeviceCreated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCreated").field("device_id", &self.device_id).finish_non_exhaustive()
    }
}

/// An app starting to sign in through the system browser (RFC 8252) with PKCE (RFC 7636, S256).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppSignInStart {
    /// Where the browser brings the code: `http://127.0.0.1:<port>/<path>` or `http://[::1]:<port>/<path>`, without a
    /// query or fragment.
    pub redirect_uri: String,
    /// Returned unchanged with the code, so the app knows the answer is to its request: 1 to 256 visible ASCII
    /// characters.
    pub state: String,
    /// The unpadded base64url SHA-256 of the app's code verifier.
    pub code_challenge: String,
    /// 1 to 100 characters after trimming, such as "Anna's laptop".
    pub device_name: String,
    pub platform: DevicePlatform,
}

impl fmt::Debug for AppSignInStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppSignInStart")
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

/// The page that signs the app in. With `ELEA_PUBLIC_URL` it is a full URL; without, it is relative to the server
/// address the app used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppSignInStarted {
    pub url: String,
}

/// An app waiting to be signed in, as the person approving it sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppSignInRequest {
    pub device_name: String,
    pub platform: DevicePlatform,
}

/// Where to send the browser: the app's redirect URI with a `code` and its `state`, or with `error=access_denied`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppSignInAnswer {
    pub url: String,
}

/// An app trading the code the browser brought it, with its PKCE code verifier, for a device token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceCodeExchange {
    pub code: String,
    pub code_verifier: String,
}

impl fmt::Debug for DeviceCodeExchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCodeExchange").finish_non_exhaustive()
    }
}

/// A signed-in app install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: Uuid,
    pub name: String,
    pub platform: DevicePlatform,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Updated at most every few minutes.
    #[serde(with = "time::serde::rfc3339")]
    pub last_seen_at: OffsetDateTime,
    /// The device this request comes from.
    pub current: bool,
    /// Null for a device that never backed up.
    pub backup: Option<DeviceBackup>,
}

/// What the server knows about the backup of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceBackup {
    /// When it last reported or asked what to upload.
    #[serde(with = "time::serde::rfc3339")]
    pub active_at: OffsetDateTime,
    /// Null for an app that does not report.
    pub report: Option<BackupReport>,
    /// It used to back up regularly and has not been heard from for a while.
    pub silent: bool,
    /// Its owner says that it is no longer used, so nobody is told that it is silent.
    pub unused: bool,
}

/// The state of a device's backup, as the device sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupReport {
    /// Files that are still to go up.
    pub waiting: u32,
    /// Files the server refused.
    pub failed: u32,
    /// Files left out because the user deleted them for good.
    pub left_out: u32,
}

/// The server's answer to a [`BackupReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BackupReported {
    /// When the user last asked to have files they deleted for good backed up again. A device that did not know this
    /// time asks again about the files it left out.
    #[serde(with = "time::serde::rfc3339::option")]
    pub deleted_files_forgotten_at: Option<OffsetDateTime>,
}

/// Whether a device is still used for backups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceUse {
    /// Its next backup sets it to false again.
    pub unused: bool,
}

/// Changing the signed-in user's password, or setting the first one of an account that signs in with a provider.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasswordChange {
    /// Required when the account has a password, left out when it has none.
    #[serde(default)]
    pub current_password: Option<String>,
    /// 10 to 1024 bytes.
    pub new_password: String,
}

impl fmt::Debug for PasswordChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordChange").finish_non_exhaustive()
    }
}

/// What the user confirms who they are for. A confirmation for one does not stand in for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConfirmationPurpose {
    /// Adding a lasting way to sign in and what else needs a fresh confirmation, for five minutes.
    #[default]
    Account,
    /// Opening the area of what the user hides, until five minutes after the last request to it.
    Hidden,
}

/// The current password, confirmed before registering a passkey. The confirmation holds for a few minutes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasswordConfirmation {
    pub password: String,
    #[serde(default)]
    pub purpose: ConfirmationPurpose,
}

impl fmt::Debug for PasswordConfirmation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordConfirmation").field("purpose", &self.purpose).finish_non_exhaustive()
    }
}

/// A passkey of the signed-in user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Passkey {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When it last signed in or confirmed its user, if ever.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_used_at: Option<OffsetDateTime>,
}

/// Renaming a passkey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyUpdate {
    /// 1 to 100 characters after trimming.
    pub name: String,
}

/// A started passkey registration: the options for `navigator.credentials.create()`, with binary fields in
/// base64url, and the challenge to finish it with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRegistration {
    /// Valid for five minutes and once.
    pub challenge_id: Uuid,
    pub options: PasskeyCreationOptions,
}

/// `PublicKeyCredentialCreationOptionsJSON` of WebAuthn, as far as the server uses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyCreationOptions {
    pub rp: PasskeyRelyingParty,
    pub user: PasskeyUser,
    pub challenge: String,
    pub pub_key_cred_params: Vec<PasskeyAlgorithm>,
    /// In milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u32>,
    /// The user's passkeys, so an authenticator does not make a second one.
    pub exclude_credentials: Vec<PasskeyDescriptor>,
    pub authenticator_selection: PasskeySelection,
    pub attestation: PasskeyAttestationConveyance,
    pub extensions: PasskeyExtensions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRelyingParty {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyUser {
    /// The user handle, base64url.
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyAlgorithm {
    #[serde(rename = "type")]
    pub kind: PasskeyCredentialType,
    /// A COSE algorithm identifier.
    pub alg: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyDescriptor {
    #[serde(rename = "type")]
    pub kind: PasskeyCredentialType,
    /// The credential id, base64url.
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum PasskeyCredentialType {
    #[serde(rename = "public-key")]
    PublicKey,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeySelection {
    pub resident_key: PasskeyRequirement,
    pub require_resident_key: bool,
    pub user_verification: PasskeyRequirement,
}

/// How much the server asks for a feature of the authenticator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PasskeyRequirement {
    Required,
    Preferred,
    Discouraged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PasskeyAttestationConveyance {
    None,
    Indirect,
    Direct,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyExtensions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cred_props: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential_protection_policy: Option<PasskeyCredentialProtection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enforce_credential_protection_policy: Option<bool>,
}

/// The CTAP `credProtect` policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum PasskeyCredentialProtection {
    #[serde(rename = "userVerificationOptional")]
    UserVerificationOptional,
    #[serde(rename = "userVerificationOptionalWithCredentialIDList")]
    UserVerificationOptionalWithCredentialIdList,
    #[serde(rename = "userVerificationRequired")]
    UserVerificationRequired,
}

/// Finishing a passkey registration with what the authenticator created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyCreate {
    pub challenge_id: Uuid,
    /// 1 to 100 characters after trimming, such as "Firefox on Linux".
    pub name: String,
    pub credential: PasskeyAttestation,
}

/// The parts of WebAuthn's `RegistrationResponseJSON` the server checks, binary fields in base64url.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyAttestation {
    /// The credential id.
    pub id: String,
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    pub attestation_object: String,
}

/// A started passkey sign-in: the options for `navigator.credentials.get()`, which leave the choice of passkey
/// to the browser, and the challenge to finish it with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeySignInStart {
    /// Valid for five minutes and once.
    pub challenge_id: Uuid,
    pub options: PasskeyRequestOptions,
}

/// `PublicKeyCredentialRequestOptionsJSON` of WebAuthn, as far as the server uses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyRequestOptions {
    pub challenge: String,
    /// In milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u32>,
    pub rp_id: String,
    /// The passkeys that may answer; empty for a sign-in, which leaves the choice to the browser.
    pub allow_credentials: Vec<PasskeyDescriptor>,
    pub user_verification: PasskeyRequirement,
}

/// Signing in with a passkey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeySignIn {
    pub challenge_id: Uuid,
    pub credential: PasskeyAssertion,
}

/// A started passkey confirmation: the options for `navigator.credentials.get()`, which allow only the user's own
/// passkeys, and the challenge to finish it with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyConfirmationStart {
    /// Valid for five minutes, once and only for the session or device that started it.
    pub challenge_id: Uuid,
    pub options: PasskeyRequestOptions,
}

/// Confirming with one of the user's passkeys. The confirmation holds for a few minutes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyConfirmation {
    pub challenge_id: Uuid,
    pub credential: PasskeyAssertion,
    #[serde(default)]
    pub purpose: ConfirmationPurpose,
}

/// The parts of WebAuthn's `AuthenticationResponseJSON` the server checks, binary fields in base64url.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasskeyAssertion {
    /// The credential id.
    pub id: String,
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    /// Which user the passkey belongs to; a discoverable passkey always sends it.
    #[serde(default)]
    pub user_handle: Option<String>,
}

/// An admin creating an invitation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvitationCreate {
    /// The account will be an admin.
    pub admin: bool,
    /// 1 to 720 (30 days); 168 (7 days) when left out.
    #[serde(default)]
    pub expires_in_hours: Option<u32>,
}

/// A new invitation. The link is shown only in this answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InvitationCreated {
    pub id: Uuid,
    /// The link to send to the invited person.
    pub url: String,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// An invitation that is neither used nor expired.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: Uuid,
    pub admin: bool,
    /// The admin who created it; empty when it came from `elea-server invite-admin`.
    pub created_by: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
}

/// An account as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub name: String,
    pub is_admin: bool,
    /// A disabled user cannot sign in, and their sessions and devices were signed out.
    pub disabled: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// An admin changing an account. Fields left out stay as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UserUpdate {
    #[serde(default)]
    pub is_admin: Option<bool>,
    #[serde(default)]
    pub disabled: Option<bool>,
}

/// Server-wide settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// Whether the database is snapshotted every day.
    pub snapshots_enabled: bool,
    /// How many days deleted assets stay in the trash.
    pub trash_days: u16,
}

/// An admin changing settings. Fields left out stay as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsUpdate {
    #[serde(default)]
    pub snapshots_enabled: Option<bool>,
    /// 1 to 365.
    #[serde(default)]
    pub trash_days: Option<u16>,
}

/// Smart search as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SmartSearch {
    pub enabled: bool,
    pub model: ModelState,
    /// How many assets the model has looked at.
    pub indexed: u64,
    /// How many assets there are to look at.
    pub total: u64,
    /// Why the process that runs the model last failed, until it works again. English, for admins.
    pub runtime_error: Option<String>,
}

/// Where the files of a model stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ModelState {
    Missing,
    Downloading(ModelDownload),
    Ready,
    Failed(ModelFailure),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelDownload {
    /// Bytes downloaded so far.
    pub done: u64,
    /// Bytes to download in all.
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelFailure {
    /// Why the download failed. English, for admins.
    pub reason: String,
}

/// An admin turning smart search on or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SmartSearchUpdate {
    pub enabled: bool,
}

/// Reading the text in photos, as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TextRecognition {
    pub enabled: bool,
    pub model: ModelState,
    /// How many photos the models have read.
    pub read: u64,
    /// How many photos there are to read.
    pub total: u64,
    /// How many photos have text.
    pub with_text: u64,
    /// Why the process that runs the models last failed, until it works again. English, for admins.
    pub runtime_error: Option<String>,
}

/// An admin turning text recognition on or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextRecognitionUpdate {
    pub enabled: bool,
}

/// Finding the subjects of photos, their sky and the persons in them, as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectSelection {
    pub enabled: bool,
    /// The model that finds the subject.
    pub model: ModelState,
    /// The models that find the sky, and with one of them persons. Without them the subject is found all the same. They
    /// are not downloaded by themselves where this was turned on before there were any.
    pub sky: ModelState,
    /// How many bytes downloading the models for the sky takes.
    pub sky_size: u64,
    /// Why the process that runs the models last failed, until it works again. English, for admins.
    pub runtime_error: Option<String>,
}

/// An admin turning finding subjects and the sky on or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubjectSelectionUpdate {
    pub enabled: bool,
}

/// What the server found when it looked for the subject of a photo or its sky.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMap {
    /// The SHA-256 of the map as lowercase hex, which names it; `null` for a photo without a clear one.
    #[schema(required, pattern = "^[0-9a-f]{64}$")]
    pub map: Option<String>,
}

/// The persons the server told apart in a photo: where somebody is, never who. Faces and names have no part in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPersons {
    /// From left to right, and always in the same order; at most 10, the largest. Empty for a photo without a clear one.
    pub persons: Vec<PhotoPerson>,
    /// The SHA-256 of the map of everyone together as lowercase hex, which names it. Those are in it, too, who are not among
    /// `persons` as they are too many or too small. `null` with less than two `persons`: one has the map already, and that
    /// there is nobody is told by the list alone. Left out by a server with an `editing` below 17.
    #[serde(default)]
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub everyone: Option<String>,
}

/// Somebody in a photo, with the frame around them as parts of the photo as its file is displayed, before any turn or
/// crop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPerson {
    /// The SHA-256 of the map as lowercase hex, which names it.
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub map: String,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Finding faces and grouping them into people, as admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceRecognition {
    pub enabled: bool,
    /// When an admin last accepted the licence of the models.
    #[serde(with = "time::serde::rfc3339::option")]
    pub licence_accepted_at: Option<OffsetDateTime>,
    pub model: ModelState,
    /// How many photos the models have looked at.
    pub scanned: u64,
    /// How many photos there are to look at.
    pub total: u64,
    /// How many faces were found and wait to be grouped.
    pub waiting: u64,
    pub faces: u64,
    /// Those with a name and the groups without.
    pub people: u64,
    /// Why the process that runs the models last failed, until it works again. English, for admins.
    pub runtime_error: Option<String>,
}

/// An admin turning the search for faces on or off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceRecognitionUpdate {
    pub enabled: bool,
    /// Turning it on needs `true`: the admin accepts the licence of the face models, which allows
    /// non-commercial research only.
    #[serde(default)]
    pub accept_licence: bool,
}

/// A snapshot of the database in the data directory's `snapshots` folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// The file name, `elea-<UTC time>.sqlite`, with `-before-restore` or `-before-update` behind the time of one made then.
    pub name: String,
    /// When it was started.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// In bytes.
    pub size: u64,
    /// Whether the server made it of the library as it was right before going back to another one.
    pub before_restore: bool,
    /// Whether the server made it right before a newer version migrated the database.
    pub before_update: bool,
    /// What it holds; empty when this server cannot read it.
    pub contents: Option<SnapshotContents>,
}

/// What a snapshot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotContents {
    /// Photos and videos outside the trash.
    pub photos: u64,
    pub albums: u64,
    pub users: u64,
}

/// What going back to a snapshot changes, compared with the library now. Photos stands for photos and videos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotChanges {
    /// Photos that are in the trash or deleted now and come back.
    pub photos_back: u64,
    /// Photos that arrived after the snapshot. They stay.
    pub photos_since: u64,
    /// Photos that get back their caption, favourite, time, place or library.
    pub photos_changed: u64,
    /// Photos that go to the trash, since they were in it then or deleted by then.
    pub photos_trashed: u64,
    /// Photos the snapshot lists whose originals were deleted for good since, so they cannot come back.
    pub photos_lost: u64,
    /// Albums that were deleted since and come back.
    pub albums_back: u64,
    /// Albums that were made since and go.
    pub albums_undone: u64,
    /// Album links that end, since their album goes or would show more than it does now.
    pub links_ended: u64,
    /// Users an album is no longer shared with, since it goes or would show them more than it does now.
    pub shares_ended: u64,
    /// Phones and computers that have to sign in again, so they send lost photos again.
    pub devices_signed_out: u64,
    /// The names of those who are in the shared library again and see its photos, though they left since.
    pub members_back: Vec<String>,
    /// The names of those who came into the shared library since and are out of it again.
    pub members_out: Vec<String>,
}

/// Where going back to a snapshot, or restoring one on a fresh server, stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RestoreState {
    /// None ran since the server started.
    Idle,
    /// Reading and checking the snapshot. Nothing is changed yet.
    Reading,
    /// Checking the originals the snapshot needs. Nothing is changed yet.
    Checking,
    /// Making a snapshot of the library as it is now.
    Saving,
    /// Putting the snapshot's state in place, in one step that happens completely or not at all.
    Switching,
    Done,
    /// It failed, and the library is as it was.
    Failed,
}

/// Going back to a snapshot, or restoring one on a fresh server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Restore {
    pub state: RestoreState,
    /// The file name of the snapshot; empty while idle.
    pub snapshot: Option<String>,
    /// How many originals were checked, of how many.
    pub checked: u64,
    pub to_check: u64,
    /// The snapshot of the library as it was before; going back to it undoes this. Empty on a fresh server.
    pub saved_as: Option<String>,
    /// What changed, once done.
    pub changes: Option<SnapshotChanges>,
    /// Originals the snapshot needs that are missing or damaged: why it failed, or what it was restored without.
    pub missing: u64,
    /// Whether stored secrets, such as the key of an Immich account, cannot be opened with the secret key.
    pub secrets_sealed: bool,
    /// Why it failed, as the `error` of an error body.
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
}

/// Goes back to a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreRequest {
    /// The name of the album each contributor gets with their photos that arrived after the snapshot.
    pub album_name: String,
}

/// Restores a snapshot on a server without accounts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackupRestoreRequest {
    /// The file name of one of the snapshots in the data directory.
    pub snapshot: String,
    /// Restore even when originals are missing or damaged. Their photos stay without a file until it is put back or
    /// arrives again.
    #[serde(default)]
    pub without_missing: bool,
}

/// What a server without accounts can be restored from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    /// The snapshots in the data directory, newest first.
    pub snapshots: Vec<Snapshot>,
    pub restore: Restore,
}

/// What the scrub found wrong with a stored original.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum OriginalProblem {
    /// There is no file.
    Missing,
    /// The file has another size than when it was stored.
    WrongSize,
    /// The file has the right size but other bytes.
    WrongHash,
    /// The file cannot be read, for example for lack of permission.
    Unreadable,
}

/// An original the scrub found missing or damaged. Restore it from a backup to
/// `originals/<first 2 hex>/<next 2 hex>/<sha256>` in the data directory; the scrub clears it once it reads it intact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityProblem {
    pub sha256: String,
    /// The size it was stored with, in bytes.
    pub size: u64,
    pub problem: OriginalProblem,
    #[serde(with = "time::serde::rfc3339")]
    pub checked_at: OffsetDateTime,
    /// When its bytes last matched; empty when the scrub never found them intact.
    #[serde(with = "time::serde::rfc3339::option")]
    pub verified_at: Option<OffsetDateTime>,
}

/// How the stored originals stand, as the scrub last read them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Integrity {
    /// Originals the server stores.
    pub originals: u64,
    /// Of those, how many the scrub has read at least once. It reads about a thirtieth of them each night.
    pub checked: u64,
    /// When the scrub last read an original.
    #[serde(with = "time::serde::rfc3339::option")]
    pub last_checked_at: Option<OffsetDateTime>,
    /// Missing or damaged originals; empty when everything read was intact.
    pub problems: Vec<IntegrityProblem>,
}

/// Background work of the server that belongs together, as administration shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum JobQueueName {
    /// Thumbnails, previews and edits.
    Pictures,
    /// Light versions and the parts that trimmed videos show.
    Videos,
    /// Imports from Immich, archives and folders.
    Imports,
    /// Looking every day for what is new in a folder on the server.
    Folder,
    /// Smart search and what photos show.
    Search,
    Faces,
    /// The text and the codes in photos.
    Text,
    /// The model that finds the subjects of photos.
    Subjects,
    Duplicates,
    /// Places and trips.
    Places,
    /// What the files of photos stored by an older server tell.
    Metadata,
    /// Copies that users pass on.
    Copies,
    /// What guests sent.
    Guests,
    Snapshots,
    /// The scrub of the originals.
    Integrity,
    /// Tidying up, the trash among it.
    Maintenance,
}

/// What keeps the jobs of a queue from starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum JobObstacle {
    /// Too little space is left on a disk.
    Space,
    /// The originals are out of reach.
    Originals,
}

/// What an admin can have a queue of jobs do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum JobAction {
    /// Look for what there is to do now.
    Run,
    /// Start only what a member waits for.
    Pause,
    /// Go on after a pause.
    Resume,
    /// Queue the jobs that ran out of attempts again.
    Retry,
}

/// The latest job that ran out of attempts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobFailure {
    /// As the server or a tool it runs worded it; may be empty.
    pub message: String,
    #[serde(with = "time::serde::rfc3339")]
    pub failed_at: OffsetDateTime,
}

/// A queue of background work and how it stands. One job may stand for many photos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobQueue {
    pub name: JobQueueName,
    /// Whether what it works for is turned on; without that its jobs do nothing.
    pub enabled: bool,
    /// Whether only jobs that a member waits for start.
    pub paused: bool,
    pub running: u64,
    pub waiting: u64,
    /// Jobs that ran out of attempts. They run again only when asked to.
    pub failed: u64,
    pub last_failure: Option<JobFailure>,
    /// Why jobs that wait cannot start, unless they only wait for their turn.
    pub obstacle: Option<JobObstacle>,
    /// What an admin can have it do as it stands.
    pub actions: Vec<JobAction>,
    /// When it starts by itself every day; missing for what starts whenever there is something to do.
    pub schedule: Option<JobSchedule>,
}

/// When something runs once a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct JobSchedule {
    pub enabled: bool,
    /// The time as `HH:MM` in the server's time zone.
    #[schema(pattern = "^([01][0-9]|2[0-3]):[0-5][0-9]$")]
    pub at: String,
    /// The next time it runs; empty while it is turned off.
    #[serde(with = "time::serde::rfc3339::option")]
    pub next_at: Option<OffsetDateTime>,
    /// How far the server's time is ahead of UTC then, or now while it is turned off.
    pub offset_seconds: i32,
    /// What the import of a folder reads; missing for all others, and until an admin chose it.
    pub folder: Option<FolderImport>,
}

/// The folder on the server whose new photos and videos come in every day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderImport {
    /// Below the server's import folder, `/` between its parts and empty for all of it.
    pub folder: String,
    /// Where new photos go; the contribution rules of the user decide without it.
    pub library: Option<LibraryKind>,
    /// Whose photos they become: the admin who chose the folder.
    pub user_id: Uuid,
    pub user_name: String,
}

/// An admin changing a queue. Fields left out stay as they are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobQueueUpdate {
    #[serde(default)]
    pub paused: Option<bool>,
    #[serde(default)]
    pub schedule: Option<JobScheduleUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JobScheduleUpdate {
    #[serde(default)]
    pub enabled: Option<bool>,
    /// The time as `HH:MM` in the server's time zone.
    #[serde(default)]
    #[schema(pattern = "^([01][0-9]|2[0-3]):[0-5][0-9]$")]
    pub at: Option<String>,
    /// Only for the import of a folder, whose photos become those of the admin who sets it.
    #[serde(default)]
    pub folder: Option<FolderImportUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderImportUpdate {
    /// Below the server's import folder, `/` between its parts and empty for all of it.
    pub folder: String,
    /// Where new photos go; the contribution rules of the user decide without it.
    #[serde(default)]
    pub library: Option<LibraryKind>,
}

/// How far the space on a disk has run out. Work stops in this order, before the disk is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SpaceLevel {
    Enough,
    /// Little is left, but nothing stops yet.
    Low,
    /// Thumbnails, transcodes, search and faces of new photos wait for space.
    DerivedWaits,
    /// Uploads and imports are refused as well.
    Full,
}

/// A disk that holds one or several of the server's directories. Sizes are in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageVolume {
    /// It holds the database and its snapshots.
    pub data: bool,
    /// It holds the originals.
    pub originals: bool,
    /// It holds the files made from the originals.
    pub derived: bool,
    pub total: u64,
    /// What the server may still write.
    pub free: u64,
    /// What the server keeps free for the database; below it, `level` is `full` on a disk with data or originals.
    pub reserve: u64,
    pub level: SpaceLevel,
}

/// What the server's files take up, in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    #[serde(with = "time::serde::rfc3339")]
    pub measured_at: OffsetDateTime,
    /// Those of every library, each file once.
    pub originals: u64,
    /// Uploads that are not finished, and the files of imports that are not over.
    pub uploads: u64,
    pub database: u64,
    pub snapshots: u64,
    /// Their copies in the directory of the originals, when that is not the one of the database.
    pub snapshot_copies: u64,
    /// Thumbnails, previews and photos in full size made for clients that cannot read their files.
    pub thumbnails: u64,
    /// Videos in a format every client plays.
    pub transcodes: u64,
    /// Cut-outs of faces.
    pub faces: u64,
    pub map_tiles: u64,
    /// The models of search and faces.
    pub models: u64,
}

/// The server's disks and what its files take up on them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageReport {
    /// The one with the originals first; a disk that holds several directories is there once. One that does not tell is
    /// missing.
    pub volumes: Vec<StorageVolume>,
    /// The directory of the originals is on a network share and out of reach. Until it is back, uploads are refused and
    /// work on originals waits.
    pub originals_away: bool,
    /// Empty while it is measured for the first time.
    pub usage: Option<StorageUsage>,
}

/// What a file is to its asset. The values follow `PHAssetResourceType` on iOS; files from cameras, the desktop and
/// Immich are `photo` or `video`, the Live Photo video of an Immich asset `pairedVideo`, metadata files `sidecar`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ResourceRole {
    /// The original photo.
    Photo,
    /// The original video.
    Video,
    Audio,
    /// The RAW of a RAW and JPEG pair.
    AlternatePhoto,
    /// The edited photo.
    FullSizePhoto,
    /// The edited video.
    FullSizeVideo,
    /// The video of a Live Photo.
    PairedVideo,
    /// The edited video of a Live Photo.
    FullSizePairedVideo,
    /// The description of an edit.
    AdjustmentData,
    AdjustmentBasePhoto,
    AdjustmentBaseVideo,
    AdjustmentBasePairedVideo,
    PhotoProxy,
    /// A metadata file such as XMP.
    Sidecar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LibraryKind {
    /// One user's own library.
    Personal,
    /// The library the household shares; there is at most one.
    Shared,
}

/// A user as other members of a library see them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMember {
    pub id: Uuid,
    pub name: String,
}

/// A library the user sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub id: Uuid,
    pub kind: LibraryKind,
    /// The shared library's name; clients show a translated name for a personal library.
    pub name: Option<String>,
    /// In the order they joined; a personal library's only member is its owner.
    pub members: Vec<LibraryMember>,
}

/// Creating or renaming the shared library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedLibraryName {
    /// 1 to 100 characters after trimming.
    pub name: String,
}

/// A member inviting another user into the shared library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedLibraryInvitationCreate {
    pub user_id: Uuid,
}

/// A pending invitation into the shared library. Nobody joins without accepting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharedLibraryInvitation {
    pub id: Uuid,
    /// The invited user.
    pub user: LibraryMember,
    pub invited_by: LibraryMember,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// What a member who leaves the shared library keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LeaveKeep {
    /// A copy of every asset in the shared library.
    Everything,
    /// A copy of each asset they contributed.
    Mine,
}

/// Leaving the shared library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedLibraryLeave {
    pub keep: LeaveKeep,
}

/// New assets that match a rule go into the shared library while the user is a member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContributionRule {
    /// Only assets captured on or after this day, by local capture time; without it, any capture time.
    pub start_date: Option<Date>,
    /// Only camera photos: those the device reports as taken with its camera, else those whose metadata names one.
    pub camera_only: bool,
}

/// A user's contribution rules. A new asset matching any of them is contributed; with none, nothing is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContributionRules {
    /// At most 16, kept in the order given.
    pub rules: Vec<ContributionRule>,
}

/// Moving assets into one of the user's libraries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetMove {
    /// 1 to 1000 assets; repeated ids count once.
    pub asset_ids: Vec<Uuid>,
    /// The user's personal library or the shared library.
    pub target: LibraryKind,
}

/// Prepares an export of one library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportCreate {
    /// One of the user's libraries.
    pub library_id: Uuid,
    /// About how many bytes a part has, 100 MB to 100 GB. A single larger photo or video makes a larger part.
    pub part_bytes: u64,
    /// Takes along what the user hides too, which needs the area open.
    #[serde(default)]
    pub include_hidden: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ExportState {
    /// The server is working out what each part holds.
    Preparing,
    /// The parts can be downloaded.
    Ready,
    /// It could not be prepared; `error` says why.
    Failed,
    /// It holds what the user hides too, whose area is closed: nothing else is told of it until that is open.
    Locked,
}

/// Everything of one library as it was when the export was prepared, in ZIP archives the user downloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub id: Uuid,
    pub library_id: Uuid,
    pub state: ExportState,
    /// Whether what the user hides was to be taken along.
    pub includes_hidden: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Until when it can be downloaded, once ready.
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    /// How many photos and videos it holds.
    pub photos: u64,
    /// The bytes of all parts together.
    pub size: u64,
    /// Files that are left out since they are missing on the server's disk.
    pub missing: u64,
    pub parts: Vec<ExportPart>,
    /// Why it failed, as the `error` of an error body.
    pub error: Option<String>,
}

/// One ZIP archive of an export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportPart {
    /// 1 for the first.
    pub number: u32,
    pub photos: u64,
    pub size: u64,
    /// The first and last day its photos and videos were taken, as `YYYY-MM-DD`; empty when none has a time.
    pub from: Option<String>,
    pub to: Option<String>,
    /// Whether it was downloaded to its end once.
    pub downloaded: bool,
}

/// Assets to download together as one ZIP archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DownloadRequest {
    /// 1 to 1000 assets; repeated ids count once.
    pub asset_ids: Vec<Uuid>,
}

/// A download that is ready to be fetched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    /// Fetch the archive at `/api/downloads/{id}` within 10 minutes.
    pub id: Uuid,
}

/// The most assets of a [`CopyRequest`].
pub const COPY_ASSETS: usize = 500;
/// The most characters of the line of text on a copy.
pub const COPY_TEXT_LENGTH: usize = 80;
/// What [`CopyRequest::longest_side`] may be.
pub const COPY_SIDES: [u32; 2] = [2048, 4096];

/// Assets to make copies of that are passed on. A copy tells when it was taken, whom the file names as its artist and
/// its copyright, and nothing else unless it is asked for.
#[derive(Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyRequest {
    /// 1 to 500 assets; repeated ids count once.
    pub asset_ids: Vec<Uuid>,
    /// 2048 or 4096: the most pixels of a photo's longer side; a smaller photo keeps its size. A video is its light
    /// version then. Without it photos and videos keep their full size.
    #[serde(default)]
    pub longest_side: Option<u32>,
    /// Whether the copies tell where they were taken, and the time zone with the time.
    #[serde(default)]
    pub keep_place: bool,
    /// Stands in the lower right corner of each photo, but not of a video. 1 to 80 characters after trimming, on one
    /// line.
    #[serde(default)]
    pub text: Option<String>,
    /// Copies the one photo in `asset_ids` in each of these states, in this order, and not as it shows: 1 to 22, none
    /// twice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 22)]
    pub versions: Vec<CopyVersion>,
}

/// The most [`CopyRequest::versions`]: all that are kept, what the photo shows and the original.
pub const COPY_VERSIONS: usize = MAX_VERSIONS + 2;

/// A state of a photo to copy: the original, what the photo shows, or one that is kept as a version. It is told by its
/// settings, as a name may belong to another state by now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyVersion {
    #[serde(with = "edit::StrictEdit")]
    pub edit: PhotoEdit,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "edit::strict_style")]
    pub style: Option<EditStyle>,
}

impl fmt::Debug for CopyRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CopyRequest")
            .field("asset_ids", &self.asset_ids)
            .field("longest_side", &self.longest_side)
            .field("keep_place", &self.keep_place)
            .finish_non_exhaustive()
    }
}

/// Copies that are being made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Copies {
    /// Ask at `/api/copies/{id}` how far they are.
    pub id: Uuid,
}

/// How far copies are. All are done once `made`, `failed` and `failed_versions` add up to `total`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CopyProgress {
    pub total: u32,
    pub made: u32,
    /// The assets no copy could be made of, or that are no longer visible.
    pub failed: Vec<Uuid>,
    /// The same for `versions` of the request, by their places in it from 0; `failed` is empty then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_versions: Vec<u32>,
    /// Those of `failed` that the user still sees, once all are done. The others are gone, or the user no longer sees
    /// them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub still_there: Vec<UncopiedAsset>,
}

/// An asset that is there and has no copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UncopiedAsset {
    pub id: Uuid,
    /// The name it arrived with.
    pub name: Option<String>,
    pub trashed: bool,
}

/// Whether an asset is a photo or a video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AssetKind {
    Image,
    Video,
}

/// The looks of the map, for light and for dark interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum MapTheme {
    #[default]
    Light,
    Dark,
}

/// The languages of the names on the map. A place without a name in it has its own, in Latin letters if there are any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
pub enum MapLanguage {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "de")]
    German,
}

/// Where a capture time comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaptureSource {
    /// The file states the offset.
    Offset,
    /// The offset is that of the place the file names.
    Gps,
    /// The file has neither; the time is the camera's clock in an unknown zone.
    Local,
    /// The file has no time; the device's creation time of the file stands in, in UTC.
    Client,
}

/// When an asset was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Capture {
    /// The wall-clock time where it was taken, without offset, such as `2024-05-01T12:34:56.500000000`.
    #[serde(with = "local_date_time")]
    #[schema(value_type = String)]
    pub local: PrimitiveDateTime,
    /// Seconds east of UTC, when known.
    pub offset_seconds: Option<i32>,
    pub source: CaptureSource,
}

/// Which of its files an asset with a RAW shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AssetDisplay {
    /// The processed or edited file.
    Processed,
    Raw,
}

/// One of the files behind an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetResource {
    pub id: Uuid,
    pub role: ResourceRole,
    /// The SHA-256 of the bytes in lowercase hex.
    pub sha256: String,
    pub size: u64,
    pub original_filename: Option<String>,
    /// Known for photos and videos.
    pub mime_type: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    pub camera_raw: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AssetKeyKind {
    /// The id of the asset in a device's photo library.
    DeviceLocal,
    /// The id of the asset in the user's cloud photo library, the same on each of their devices.
    Cloud,
}

/// An id under which one of the user's own clients knows the asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetKey {
    pub kind: AssetKeyKind,
    /// The device, for a `deviceLocal` key.
    pub device_id: Option<Uuid>,
    pub key: String,
}

/// The camera an asset was taken with, as its metadata names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    pub make: Option<String>,
    pub model: Option<String>,
    pub lens: Option<String>,
}

/// Where an asset was taken, in WGS 84 degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Coordinates {
    pub latitude: f64,
    pub longitude: f64,
    /// Metres above sea level.
    pub altitude: Option<f64>,
}

/// The populated place nearest to where an asset was taken, as the server's offline extract of GeoNames names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    /// The place's GeoNames id.
    pub id: u32,
    /// The city, town or village.
    pub city: String,
    /// The first-level division of the country, such as a state or province.
    pub region: Option<String>,
    /// ISO 3166-1 alpha-2, such as `DE`; GeoNames adds `XK` for Kosovo.
    pub country_code: String,
    /// What the place is called in German; missing when city and region have no other name there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub de: Option<PlaceNames>,
    /// Where the place lies, in WGS 84 degrees.
    pub latitude: f64,
    pub longitude: f64,
}

/// What a place is called in one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PlaceNames {
    pub city: String,
    pub region: Option<String>,
}

/// What a corrected capture time replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CaptureCorrection {
    /// The capture time the asset has without the correction; missing when its file tells none.
    pub original: Option<Capture>,
}

/// What a corrected location replaces.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocationCorrection {
    /// The location the asset has without the correction; missing when its file tells none.
    pub original: Option<Coordinates>,
}

/// A place and the assets taken there that the library timeline shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlaceSummary {
    pub place: Place,
    /// A stack counts once.
    pub asset_count: u32,
    /// The newest of them, to show for the place.
    pub cover_asset_id: Uuid,
    /// The thumbhash of the cover, which is new whenever its thumbnail is.
    pub cover_thumbhash: Option<String>,
}

/// Photos and videos that belong together by what is known about them. Nobody fills or keeps a collection: it always
/// holds what fits now, for each user what they see.
///
/// `collection-cases.json` beside this crate's manifest holds the photos of a household, as they were `added` and `edited`
/// so many seconds after midnight in UTC, with what each collection shows Anna of them, to test a client's rules against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum Collection {
    /// What arrived in the last 30 days, by when it did.
    RecentlyAdded,
    /// The photos with an edit that the user themselves edited in the last 30 days, by when they last did.
    RecentlyEdited,
    /// What the user contributed and took with a camera: neither what a guest sent nor what they took over from another
    /// member when leaving the shared library.
    TakenByMe,
    Videos,
    LivePhotos,
    Selfies,
    /// Photos put together from several, photo spheres among them.
    Panoramas,
    /// Photos taken in a burst, which show as stacks.
    Bursts,
    Screenshots,
    /// Photos with a camera RAW file.
    Raw,
    /// Photos of written pages and forms, invoices among them, but neither receipts nor screenshots.
    Documents,
    Receipts,
    Handwriting,
    /// Drawn, painted or made on a computer.
    Illustrations,
    /// Photos with a QR code that could be read.
    QrCodes,
}

/// A collection that holds something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSummary {
    pub collection: Collection,
    /// A stack counts once.
    pub asset_count: u32,
    /// The first the timeline of the collection shows.
    pub cover_asset_id: Uuid,
    /// The thumbhash of the cover, which is new whenever its thumbnail is.
    pub cover_thumbhash: Option<String>,
}

/// What a user can pin to the top of their collections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Pin {
    Favourites,
    /// The page of all places, on the map or in a list.
    Places,
    #[serde(rename_all = "camelCase")]
    Collection {
        collection: Collection,
    },
    #[serde(rename_all = "camelCase")]
    Album {
        album_id: Uuid,
    },
    #[serde(rename_all = "camelCase")]
    Person {
        person_id: Uuid,
    },
    #[serde(rename_all = "camelCase")]
    Trip {
        trip_id: Uuid,
    },
    #[serde(rename_all = "camelCase")]
    Place {
        /// The GeoNames id.
        place_id: u32,
    },
}

/// A trip the server found in what the user sees: an unbroken run of photos and videos away from where they were taken
/// otherwise. It holds what each person took with a camera in their part of it, outside the archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Trip {
    pub id: Uuid,
    /// What the user called it.
    pub name: Option<String>,
    /// Whether the user does not want it listed among the others.
    pub hidden: bool,
    /// What to call it without a name; missing when nothing of it has a place any more.
    pub destination: Option<Destination>,
    /// Who was on it when, in the order they set out.
    pub parts: Vec<TripPart>,
    /// The newest of what the scope shows of it, to show for the trip.
    pub cover_asset_id: Uuid,
    /// The thumbhash of the cover, which is new whenever its thumbnail is.
    pub cover_thumbhash: Option<String>,
}

/// From when to when somebody was on a trip, as the local times of the first and the last of what they took. To the second:
/// what they took within the last one belongs to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TripPart {
    pub contributor_id: Uuid,
    #[serde(with = "local_date_time")]
    #[schema(value_type = String)]
    pub from: PrimitiveDateTime,
    #[serde(with = "local_date_time")]
    #[schema(value_type = String)]
    pub to: PrimitiveDateTime,
}

/// Where most of a trip was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Destination {
    /// The city, town or village with at least half of it.
    City {
        name: String,
        /// What it is called in German, if that is something else.
        #[serde(skip_serializing_if = "Option::is_none")]
        de: Option<String>,
    },
    /// The first-level division of a country with at least half of it.
    Region {
        name: String,
        /// What it is called in German, if that is something else.
        #[serde(skip_serializing_if = "Option::is_none")]
        de: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Countries {
        /// One to three ISO 3166-1 alpha-2 codes, the country with the most first.
        country_codes: Vec<String>,
    },
}

/// An asset with its files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
pub struct Asset {
    pub id: Uuid,
    pub library_id: Uuid,
    /// Who brought it into the library.
    pub contributor: LibraryMember,
    /// The name a guest gave who sent it through a link, before the contributor took it in.
    // A server from before guests could add sends none, and a client may be newer than its server.
    #[serde(default)]
    #[schema(required)]
    pub guest_name: Option<String>,
    pub kind: AssetKind,
    pub capture: Option<Capture>,
    /// Set when someone corrected the capture time or a merge of duplicates took over another.
    pub capture_correction: Option<CaptureCorrection>,
    /// From the metadata of the primary resource, when it names any.
    pub camera: Option<Camera>,
    /// From the metadata of the primary resource unless it was corrected.
    pub location: Option<Coordinates>,
    /// Set when someone corrected or removed the location or a merge of duplicates took over another.
    pub location_correction: Option<LocationCorrection>,
    /// Set while a photo is shown another way than its file, or will be. In the shared library an edit is the same for
    /// every member.
    pub edit: Option<AssetEdit>,
    /// The states of a photo that are kept under names, in the order they came. Left out when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(required = false)]
    pub versions: Vec<PhotoVersion>,
    /// Set while a part of a video is shown, or will be. In the shared library it is the same for every member.
    #[serde(default)]
    pub trim: Option<AssetTrim>,
    /// The place nearest to the location; missing while it is looked up and far from any place.
    pub place: Option<Place>,
    /// Of what the asset shows, as is `height`.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// That of the thumbnail in base64, once it is made: another one with every picture the asset shows.
    pub thumbhash: Option<String>,
    /// Of what the asset shows: a trimmed video is as long as its part from the moment it is trimmed.
    pub duration_ms: Option<u64>,
    /// A photo with a motion video, in a file of its own or inside the photo, which plays from the video address. An
    /// edited photo stands still: its motion would show what a crop took away.
    pub live_photo: bool,
    /// Taken with a camera, as opposed to a screenshot or a saved image.
    pub camera_photo: bool,
    pub favourite: bool,
    pub archived: bool,
    pub caption: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub trashed_at: Option<OffsetDateTime>,
    pub display: AssetDisplay,
    /// The resource the asset is shown from when nothing else is chosen.
    pub primary_resource_id: Uuid,
    pub stack_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Oldest first.
    pub resources: Vec<AssetResource>,
    /// Only the user's own keys.
    pub keys: Vec<AssetKey>,
    /// The faces in it, found by the server or drawn by users, from left to right.
    pub faces: Vec<AssetFace>,
    // An older server sends none.
    #[serde(default)]
    #[schema(required)]
    pub traits: AssetTraits,
    /// 1 to 5 stars, as a member of its library chose or else as its files say.
    #[serde(default)]
    pub rating: Option<u8>,
    /// What it is about, as its files and the members of its library say, in alphabetical order.
    #[serde(default)]
    #[schema(required)]
    pub keywords: Vec<String>,
}

/// A face in a photo. The box is in fractions of the photo's width and height as displayed. In an edited photo it is
/// where the edit moved it; of a face that was cut away it is empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetFace {
    pub id: Uuid,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Whether a user drew the frame, so it can be moved.
    pub drawn: bool,
    /// Whose face it is, once the server or a user knows.
    pub person: Option<FacePerson>,
    /// Who it may be, for a user to say. Only people with a name.
    pub suggestion: Option<FacePerson>,
}

/// A person a face shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FacePerson {
    pub id: Uuid,
    pub name: Option<String>,
    pub hidden: bool,
}

/// A person of a library, or a group of faces nobody named yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonSummary {
    pub id: Uuid,
    /// The people of a library are seen and changed by its members alone.
    pub library_id: Uuid,
    pub name: Option<String>,
    /// Left out where people are listed, unless a user asks for them.
    pub hidden: bool,
    /// The face to show for the person; missing while all their photos are in the trash.
    pub cover_face_id: Option<Uuid>,
    /// The photos of the library outside the archive that show the person; a stack counts once.
    pub photo_count: u32,
}

/// The people of the libraries in a scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeopleList {
    /// Whether the server looks for faces. People found before it stopped stay.
    pub enabled: bool,
    /// Those with a name first, then by their number of photos.
    pub people: Vec<PersonSummary>,
    /// How many suggestions wait for an answer.
    pub suggestion_count: u32,
}

/// A face and the photo it is in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FaceRef {
    pub id: Uuid,
    pub asset_id: Uuid,
}

/// Some faces of a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonFaces {
    pub faces: Vec<FaceRef>,
    /// More follow after these.
    pub has_more: bool,
}

/// What the server is not sure about; it changes nothing until a user answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeopleSuggestions {
    /// The people the suggestions are about.
    pub people: Vec<PersonSummary>,
    /// Those with the most faces first.
    pub faces: Vec<SuggestedFaces>,
    /// The most alike first.
    pub alike: Vec<AlikePeople>,
}

/// Faces that may be a person's. `assignFaces` says yes, `rejectFaces` no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedFaces {
    pub person_id: Uuid,
    /// The best looking, at most 60; the next come once these are answered.
    pub faces: Vec<FaceRef>,
    /// How many there are in all.
    pub count: u32,
}

/// Two people who may be one. `mergePeople` says yes, `keepPeopleApart` no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlikePeople {
    pub person_id: Uuid,
    pub other_id: Uuid,
}

/// An Immich account whose assets are imported into the personal library of an Elea user. Its API key is stored
/// encrypted and never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImmichSource {
    pub id: Uuid,
    /// The address of the Immich server as it is used, such as `http://192.168.1.5:2283/`.
    pub base_url: String,
    /// The user whose personal library the assets go to.
    pub user: LibraryMember,
    /// The name of the Immich account the API key belongs to.
    pub immich_user_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub import: ImmichImport,
}

/// Where the import of a source stands, and how its last run went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImmichImport {
    pub state: ImmichImportState,
    /// When the last run started; empty before the first.
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    /// When the last run ended; empty while it runs.
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// How many assets the account had in Immich when the last run started; empty when Immich did not say.
    pub total: Option<u64>,
    /// Assets of the last run whose files were imported.
    pub imported: u64,
    /// Assets of the last run that had nothing new to fetch.
    pub skipped: u64,
    /// Assets of the last run that failed; they are tried again in the next run.
    pub failed: u64,
    /// Why the last run stopped, or else the last asset or album that failed, in English.
    pub last_error: Option<String>,
    /// Whether an admin stopped the last run before it was through.
    pub stopped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ImmichImportState {
    Idle,
    /// A run is waiting for its turn.
    Queued,
    Running,
    /// An admin asked the run to stop; it ends after the asset it is on.
    Stopping,
}

/// Photos, videos and albums a user brings from elsewhere: a Google Takeout, or folders and ZIP archives of files.
/// Its files are collected, looked through and shown as a preview; nothing changes before the user starts it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Import {
    pub id: Uuid,
    /// The folder below the server's import folder it reads, `/` between its parts and empty for all of it; missing
    /// for an import of uploaded files.
    pub folder: Option<String>,
    pub state: ImportState,
    /// Whether the server started it by itself, to bring what is new in the folder.
    pub automatic: bool,
    /// Whether it waits for the import of somebody else to end.
    pub waiting: bool,
    /// Why it paused by itself or failed, as an error code.
    pub problem: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When the user started it; empty before.
    #[serde(with = "time::serde::rfc3339::option")]
    pub started_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// When the server drops it with its uploaded files, unless something happens with it before; empty while it works
    /// and once it is over.
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub files: ImportFiles,
    /// What the user chose when they started it.
    pub options: ImportOptions,
    /// What the files hold, once they were looked through.
    pub preview: Option<ImportPreview>,
    /// The albums of earlier imports that others see and this one adds to when the user starts it with `albums`. Told
    /// while the state is `ready`.
    pub shared_albums: Vec<ImportSharedAlbum>,
    pub progress: ImportProgress,
    /// The bytes of uploaded files the server removed because everything in them is through.
    pub freed_bytes: u64,
    /// Whether the user can still take back what it brought.
    pub undoable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ImportState {
    /// Its files are being uploaded.
    Collecting,
    /// The server looks through its files.
    Scanning,
    /// The preview is there; it waits for the user to start it.
    Ready,
    Running,
    Paused,
    /// It could not go on, and can be tried again.
    Failed,
    Done,
    /// The user ended it, or it was left alone for too long; what it brought until then stays.
    Cancelled,
    /// What it brought is on its way to the trash.
    Undoing,
    Undone,
}

/// The files an import reads, uploaded or in the folder on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportFiles {
    pub count: u64,
    /// How many of them arrived whole.
    pub complete: u64,
    /// How many of them were looked through.
    pub scanned: u64,
    /// The size of all of them, and how much of it arrived.
    pub bytes: u64,
    pub received_bytes: u64,
}

/// What of the files comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportOptions {
    /// Whether the albums, or folders, become albums.
    pub albums: bool,
    /// Whether archived photos come along; they stay archived.
    pub archived: bool,
    /// Whether photos of other people come along, from partner sharing and shared albums.
    pub others: bool,
    /// Where new photos go; the user's contribution rules decide without it.
    pub library: Option<LibraryKind>,
}

/// What an import would bring, counted in photos and videos: files with the same bytes count once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreview {
    /// Whether it is a Google Takeout.
    pub takeout: bool,
    pub photos: u64,
    pub videos: u64,
    /// The `.xmp` files that go with one of them.
    pub sidecars: u64,
    /// The albums of a Takeout, or the folders that hold photos.
    pub albums: u64,
    /// The size of the photos and videos that are not in Elea yet.
    pub new_bytes: u64,
    pub already_there: u64,
    /// Those the user deleted for good in Elea or has in the trash; they stay out.
    pub deleted_before: u64,
    /// Those without a capture time, neither in the file nor from Google.
    pub without_date: u64,
    pub from_others: u64,
    pub archived: u64,
    /// Those in Google's trash and in its locked folder; they stay out.
    pub trashed: u64,
    pub locked: u64,
    pub unreadable: u64,
    /// Files that are neither photos nor videos, and `.xmp` files that go with none.
    pub other_files: u64,
    /// Photos and videos of a Takeout that Google's data is missing for.
    pub without_data: u64,
    /// Google's data for photos that are in none of the files, which hints at a missing part.
    pub without_file: u64,
    /// The photos and videos that came in with an earlier part of the Takeout and that these files have Google's data for.
    #[serde(default)]
    #[schema(required)]
    pub described_before: u64,
    /// The names of parts of the Takeout that are missing between those that are there.
    pub missing_parts: Vec<String>,
    /// The archives that cannot be read, or not to their end.
    pub broken_archives: Vec<String>,
}

/// An album an import adds to, whose new photos and videos others see at once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportSharedAlbum {
    pub id: Uuid,
    pub name: String,
    /// How many users the user shares it with.
    pub member_count: u32,
    /// How many of its links work.
    pub link_count: u32,
}

/// How far the running or finished import came, counted in files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    /// The photos and videos found.
    pub total: u64,
    /// New photos and videos.
    pub created: u64,
    /// Files that joined a photo, such as its edited version or the video of a Live Photo.
    pub extended: u64,
    /// Those that were there already.
    pub present: u64,
    /// Photos and videos from before that gained something: stars, keywords or a caption from an `.xmp` file, or what
    /// Google says about them.
    pub updated: u64,
    /// Further copies of photos and videos in the import, such as those in the folders of a Takeout's albums.
    pub repeated: u64,
    /// Those left out on purpose; the report says why.
    pub skipped: u64,
    pub failed: u64,
    /// Those taken back.
    pub undone: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportCreate {
    /// The folder below the server's import folder to read; without it the files are uploaded.
    pub folder: Option<String>,
}

/// An uploaded file of an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportFile {
    pub id: Uuid,
    /// Its path below what the user picked.
    pub name: String,
    pub bytes: u64,
    /// How many bytes arrived; the rest is appended at `/api/imports/{id}/files/{file}`.
    pub received_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportFilePage {
    pub files: Vec<ImportFile>,
    pub has_more: bool,
}

/// The user's imports and what they can start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Imports {
    /// Newest first.
    pub imports: Vec<Import>,
    /// Whether the user may import from the server's import folder.
    pub folder_available: bool,
}

/// The folders in a folder of the server's import folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportFolders {
    /// Names, sorted.
    pub folders: Vec<String>,
    /// How many files are in the folder itself.
    pub files: u64,
}

/// A file that did not come in, or came in with something to know about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportRemark {
    /// The file or archive it was in, by name.
    pub file: String,
    pub path: String,
    pub outcome: ImportOutcome,
    pub reason: ImportReason,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub remarks: Vec<ImportRemark>,
    /// Where the next page starts; empty after the last.
    pub next: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ImportOutcome {
    /// It is in Elea.
    Imported,
    /// It was left out on purpose.
    Skipped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ImportReason {
    /// Neither a photo nor a video.
    NotMedia,
    /// An archive inside a folder or another archive, which is not opened.
    ArchiveInside,
    /// It belongs to another Google service than Google Photos.
    OtherService,
    Empty,
    /// Its bytes are damaged or missing.
    Broken,
    Encrypted,
    /// It is packed in a way Elea cannot read.
    UnsupportedCompression,
    /// Its path leads outside the archive or is too long to be one.
    UnsafePath,
    /// It is a link to another file.
    Link,
    TooLarge,
    /// Elea cannot read this kind of photo or video.
    UnsupportedMedia,
    GoogleTrash,
    GoogleLocked,
    ArchivedLeftOut,
    OthersLeftOut,
    /// The user deleted it for good in Elea.
    DeletedBefore,
    /// It is in Elea's trash.
    InTrash,
    /// The photo has its moving part already.
    MotionIncluded,
    /// An `.xmp` file without the photo it is for.
    SidecarAlone,
    /// An `.xmp` file that may be that of several photos.
    SidecarAmbiguous,
    /// The photo of the `.xmp` file is only in the library that was not chosen.
    SidecarElsewhere,
    /// The server failed; trying again may help.
    Internal,
    /// It came in, but Google has another date for it than the file, which counts.
    DateDiffers,
    /// It came in with the beginning of its caption, which is longer than Elea takes.
    CaptionCut,
}

/// The server's import folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportFolder {
    /// Whether the operator named one.
    pub configured: bool,
    /// Whether every user may import from it, and so see what is in it; admins always may.
    pub open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportFolderUpdate {
    pub open: bool,
}

/// An OIDC provider people sign in with, as admins see it. The client secret is never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcProvider {
    pub id: Uuid,
    /// The name on the sign-in button, such as "Authentik".
    pub name: String,
    /// The issuer URL as the provider names it in its tokens. It cannot change once saved.
    pub issuer: String,
    pub client_id: String,
    pub enabled: bool,
    /// How many accounts have an identity at the provider.
    pub linked_users: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// The OIDC providers and what to register at each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcProviders {
    /// The redirect URI to register at a provider, `<ELEA_PUBLIC_URL>/api/auth/oidc/callback`. Empty without
    /// `ELEA_PUBLIC_URL`, and then no provider can be enabled.
    pub redirect_uri: Option<String>,
    pub providers: Vec<OidcProvider>,
}

/// An admin adding an OIDC provider.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OidcProviderCreate {
    /// 1 to 100 characters after trimming.
    pub name: String,
    /// The issuer URL, such as `https://auth.example.org/application/o/elea/`. HTTPS; plain HTTP only on the local
    /// network.
    pub issuer: String,
    /// 1 to 255 characters.
    pub client_id: String,
    /// 1 to 1024 characters.
    pub client_secret: String,
    /// Needs `ELEA_PUBLIC_URL`.
    pub enabled: bool,
}

impl fmt::Debug for OidcProviderCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OidcProviderCreate")
            .field("name", &self.name)
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

/// An admin changing a provider. Fields left out stay as they are; the issuer cannot change.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OidcProviderUpdate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

impl fmt::Debug for OidcProviderUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OidcProviderUpdate")
            .field("name", &self.name)
            .field("client_id", &self.client_id)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

/// A provider people can sign in with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcProviderName {
    pub id: Uuid,
    pub name: String,
}

/// Starting a sign-in with a provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OidcSignIn {
    /// The path of the web app to open after signing in, such as `/albums`; the start page when left out.
    #[serde(default)]
    pub redirect: Option<String>,
}

/// Starting to confirm the session at a provider the account is linked to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OidcConfirmationStart {
    /// The path of the web app to go back to, such as `/app-sign-in?request=…`; the account page when left out.
    #[serde(default)]
    pub redirect: Option<String>,
    #[serde(default)]
    pub purpose: ConfirmationPurpose,
}

/// Starting to accept an invitation with a provider: the new account's username and display name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OidcInvitationAccept {
    pub provider_id: Uuid,
    /// As in [`InvitationAccept`].
    pub username: String,
    /// As in [`InvitationAccept`].
    pub name: String,
}

/// Where to send the browser to continue at the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcAuthorization {
    pub url: String,
}

/// An identity at a provider that signs in as the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcIdentity {
    pub provider_id: Uuid,
    pub provider_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub linked_at: OffsetDateTime,
}

/// How the signed-in user can sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignInMethods {
    /// The account has a password.
    pub password: bool,
    pub identities: Vec<OidcIdentity>,
}

/// An admin setting up the import of an Immich account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImmichSourceCreate {
    /// The Immich server, such as `http://192.168.1.5:2283` or `https://photos.example.org`. Without a scheme it is
    /// HTTPS; plain HTTP only on the local network.
    pub base_url: String,
    /// An API key of the Immich account. Reading is all the import does.
    pub api_key: String,
    /// The user whose personal library the assets go to; each user has at most one source.
    pub user_id: Uuid,
}

impl fmt::Debug for ImmichSourceCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImmichSourceCreate")
            .field("base_url", &self.base_url)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// An admin changing a source's address or API key. Fields left out stay as they are; the key must still belong to
/// the same Immich account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImmichSourceUpdate {
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

impl fmt::Debug for ImmichSourceUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImmichSourceUpdate").field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

/// Which of the user's libraries a timeline shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimelineScope {
    /// Both libraries; a personal asset whose primary file the shared library shows as well is left out.
    All,
    Personal,
    Shared,
}

/// Which assets a timeline shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimelineView {
    /// Everything outside the archive.
    #[default]
    Library,
    /// The favourites outside the archive.
    Favourites,
    /// The archive.
    Archive,
}

/// What the timeline goes by. What was added or edited last is always in that order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimelineOrder {
    /// When an asset was taken, by the local time there; one without a capture time by when it arrived.
    #[default]
    Captured,
    /// When an asset arrived, in UTC.
    Added,
}

/// The order of what an album holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AlbumOrder {
    /// By capture time, the earliest first, those without one last.
    #[default]
    Oldest,
    /// By capture time, the latest first, those without one last.
    Newest,
    /// What was added to the album last comes first; of a smart album what arrived last in the library.
    Added,
}

/// Which albums a list of them counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum CountedAlbums {
    /// Those the server knows the count of already. Counting the others takes a while in a large library.
    Known,
}

/// A month of the timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBucket {
    /// `YYYY-MM`, by local capture date or, in the order by it, by when the assets were added.
    pub month: String,
    /// The assets the month shows; a stack counts once.
    pub count: u32,
    /// The aspect ratio of each of these assets, in the order the month lists them, so a client can lay the month out
    /// before its assets load. One character per asset from `A`–`Z`, `a`–`z`, `0`–`9`, `-`, `_`; the n-th of them,
    /// counted from 0, stands for a width over height of 2^((n − 32) / 16): 1:4 for `A`, 1:1 for `g`, 3.8:1 for `_`.
    /// An asset gets the n-th where n is how many of the boundaries b₁ < … < b₆₃ its ratio reaches, b₁ being
    /// 0.25547428716352916 and each next one the one before times 1.0442737824274138 in double precision: the nearest
    /// character, which a client derives alike from the assets' `aspectRatio`.
    pub aspects: String,
    /// The cities the month's assets were taken in, the one with the most first; at most two.
    pub places: Vec<String>,
    /// How many further cities they were taken in.
    pub more_places: u32,
    /// The same with the German names; missing when it says nothing else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub de: Option<MonthPlaces>,
}

/// Where the assets of a month were taken, in one language, as in [`TimelineBucket`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MonthPlaces {
    pub places: Vec<String>,
    pub more_places: u32,
}

/// A stack shown as one of its assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineStack {
    pub id: Uuid,
    /// The stack's assets the timeline would show, this one included.
    pub size: u32,
}

/// An asset as the timeline shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineAsset {
    pub id: Uuid,
    pub library_id: Uuid,
    /// Who brought it into the library.
    pub contributor_id: Uuid,
    pub kind: AssetKind,
    /// Width over height as displayed; 1 when the size is unknown.
    pub aspect_ratio: f64,
    /// The thumbhash in standard base64, once the thumbnail is made.
    pub thumbhash: Option<String>,
    /// Without it, the asset is placed by the time it arrived.
    pub capture: Option<Capture>,
    pub duration_ms: Option<u64>,
    pub favourite: bool,
    /// A photo with a motion video, in a file of its own or inside the photo.
    pub live_photo: bool,
    /// One of its photos is a camera RAW.
    pub raw: bool,
    /// Set when the asset stands for a stack.
    pub stack: Option<TimelineStack>,
}

/// An earlier year in which assets were taken on a calendar day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub year: i32,
    /// How many assets it holds; a stack counts once.
    pub count: u32,
    /// The local days its earliest and its latest asset were taken on. They are the same day, except that the memories
    /// of 28 February in a common year hold 29 February too.
    pub first_day: Date,
    pub last_day: Date,
    /// Up to three of the assets to show for it: favourites first, then the newest.
    pub cover: Vec<TimelineAsset>,
}

/// Assets of a memory, newest first like the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MemoryAssets {
    pub assets: Vec<TimelineAsset>,
    /// More follow after this page.
    pub has_more: bool,
}

/// A search of the assets a user sees by what they show, the text in them, their captions, the names of their files and
/// the cameras that took them. The filters narrow it like the timeline's. Without a text it has all that pass them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchQuery {
    /// What to look for, in English, German or another language; up to 300 characters. May be empty beside a filter.
    pub text: String,
    pub scope: TimelineScope,
    /// Only photos or only videos.
    #[serde(default)]
    pub kind: Option<AssetKind>,
    /// Only favourites.
    #[serde(default)]
    pub favourites: bool,
    /// The archive instead of the library.
    #[serde(default)]
    pub archived: bool,
    /// Only the assets taken at the place with this id.
    #[serde(default)]
    pub place: Option<u32>,
    /// Only the assets that show every one of these people; at most 10.
    #[serde(default)]
    pub people: Vec<Uuid>,
    /// The first day, by local capture date.
    #[serde(default)]
    pub from: Option<Date>,
    /// The last day, by local capture date.
    #[serde(default)]
    pub to: Option<Date>,
    /// Only the assets of this collection.
    // Left out where there is none, as a server from before refuses what it does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    /// Only the assets with at least so many stars, 1 to 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    /// Only the assets without stars; not together with `rating`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unrated: bool,
    /// Only the assets with these keywords; at most 10.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Whether an asset has all of `keywords` or any of them.
    #[serde(default, skip_serializing_if = "KeywordsMatch::is_all")]
    pub keywords_match: KeywordsMatch,
    /// How many results to skip; none when left out.
    #[serde(default)]
    pub offset: Option<u32>,
    /// 1 to 500; 100 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// How many of several keywords an asset has.
///
/// `label-cases.json` beside this crate's manifest holds the photos of a household with their stars and keywords and what
/// a search without a text shows Anna of them, to test a client's rules against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum KeywordsMatch {
    #[default]
    All,
    Any,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands a reference")]
impl KeywordsMatch {
    fn is_all(&self) -> bool {
        *self == Self::All
    }

    fn any() -> Self {
        Self::Any
    }

    fn is_any(&self) -> bool {
        *self == Self::Any
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands a reference")]
fn is_false(value: &bool) -> bool {
    !value
}

/// The assets that match a search, the best match first: those that have every word of it in their text, caption, keywords
/// or file names, then those that show it, then those that have it only with the name of their camera. A stack shows as
/// its best match. Without a text the newest come first, and a stack shows as in the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub assets: Vec<TimelineAsset>,
    /// How many match in all.
    pub total: u32,
    /// The words for which those among `assets` were found that have what was looked for.
    #[serde(default)]
    pub texts: Vec<FoundText>,
    /// Whether what the photos show was searched, too. Without a text there is nothing to search for in them.
    #[serde(default)]
    pub pictures: PictureSearch,
}

/// Whether a search looked at what the photos show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PictureSearch {
    #[default]
    Searched,
    /// Smart search is turned off.
    Disabled,
    /// Its model is not in place yet.
    NotReady,
    /// Its model cannot run now.
    Unavailable,
}

/// What of the photos and videos in a scope a search cannot find yet, as they are still to be looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SearchProgress {
    /// Looking at what they show; missing once that is done and while smart search is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pictures: Option<ReadSoFar>,
    /// Reading the text in photos; missing once that is done and while text recognition is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texts: Option<ReadSoFar>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ReadSoFar {
    pub read: u64,
    /// Including those read.
    pub total: u64,
}

/// How far the server is with recognising what the collections of a scope hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CollectionProgress {
    /// Documents, receipts, handwriting and illustrations.
    pub contents: Recognition,
    pub qr_codes: Recognition,
}

/// How far recognising something in the photos of a scope is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Recognition {
    pub state: RecognitionState,
    /// How many photos were looked at. Until that is all of them, there may be more than is shown.
    pub photos: ReadSoFar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RecognitionState {
    /// What it goes by is turned off, so nothing new is recognised. What was found stays.
    Off,
    /// Its model is not in place yet.
    ModelMissing,
    /// The server cannot run what recognises it now, and tries again.
    Unavailable,
    Working,
    /// Every photo was looked at.
    Complete,
}

/// The rows of text of an asset that hold what was looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FoundText {
    pub asset_id: Uuid,
    /// The first few: of its caption, the name of its file, the text in it and the name of its camera.
    pub rows: Vec<FoundRow>,
    /// The first of its keywords that was found. Not one of `rows`, as clients from before refuse a source they do not
    /// know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyword: Vec<FoundPart>,
}

/// A row of text, shortened around what was found in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FoundRow {
    pub source: FoundIn,
    /// One after the other they are the row, with its spaces.
    pub parts: Vec<FoundPart>,
}

/// Where a row of text is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum FoundIn {
    Caption,
    FileName,
    /// It is written in the photo.
    Photo,
    Camera,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FoundPart {
    pub text: String,
    /// Whether it is what was looked for.
    pub found: bool,
}

/// What a client asks about the text in a photo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct AssetTextQuery {
    /// A search text whose words to mark; at most 300 characters.
    pub find: Option<String>,
    /// Whether to say where the text is in the untouched photo instead of the edited one.
    pub original: Option<bool>,
}

/// The text in a photo as the server read it, in the order one reads it. Empty for a photo without text, for one not
/// read yet and while text recognition is off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetText {
    pub lines: Vec<AssetTextLine>,
}

/// A line of text. In an edited photo it holds the words that still show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetTextLine {
    /// The four corners of the rectangle around the line, from where the text begins along its upper edge and back along
    /// its lower one.
    #[schema(min_items = 4, max_items = 4)]
    pub corners: Vec<PhotoPoint>,
    pub words: Vec<AssetTextWord>,
    /// Whether it stands beside the line before, in the same row, such as a price beside its product.
    pub goes_on: bool,
}

/// What a client asks about the QR codes in a photo.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct AssetCodesQuery {
    /// Whether to say where the codes are in the untouched photo instead of the edited one.
    pub original: Option<bool>,
}

/// The QR codes in a photo. Empty for a photo without one and for one not looked at yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetCodes {
    pub codes: Vec<AssetCode>,
}

/// A QR code that shows in a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetCode {
    /// What the code says, unchecked: whoever made it chose it. The server never follows it.
    pub text: String,
    /// The four corners of the code, from its upper left one on clockwise.
    #[schema(min_items = 4, max_items = 4)]
    pub corners: Vec<PhotoPoint>,
}

/// A point of a photo in fractions of its width and height as displayed. It may lie a little outside.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetTextWord {
    pub text: String,
    /// Where it begins and ends along the line, in fractions of its length.
    pub start: f64,
    pub end: f64,
    /// Whether it is what `find` looks for.
    pub found: bool,
}

/// Where a timeline view shows an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePosition {
    /// The month as [`TimelineBucket`] names it.
    pub month: String,
    /// How many assets the month lists before it.
    pub index: u32,
}

/// A stack's assets as a timeline view shows them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StackAssets {
    pub id: Uuid,
    /// The key photo. When the view leaves it out, the timeline shows the earliest of `assets` instead.
    pub key_asset_id: Uuid,
    /// Earliest first.
    pub assets: Vec<TimelineAsset>,
}

/// What an upload did to the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum UploadOutcome {
    /// The file is the first of a new asset.
    Created,
    /// The file was added to an existing asset.
    Extended,
    /// An asset the uploader sees has these bytes already; nothing was added.
    AlreadyPresent,
}

/// The answer to a finished upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Uploaded {
    /// The asset the file belongs to now.
    pub asset_id: Uuid,
    pub outcome: UploadOutcome,
}

/// A failed resumable upload request of a kind the resumable upload draft names a problem type for (RFC 9457), with
/// the API's own `error` and `message` beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct UploadProblem {
    /// `https://iana.org/assignments/http-problem-types#mismatching-upload-offset` or `…#inconsistent-upload-length`.
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub error: String,
    pub message: String,
    /// For a mismatching offset: where the upload stands.
    #[serde(rename = "expected-offset", default, skip_serializing_if = "Option::is_none")]
    pub expected_offset: Option<u64>,
    /// For a mismatching offset: what the request said.
    #[serde(rename = "provided-offset", default, skip_serializing_if = "Option::is_none")]
    pub provided_offset: Option<u64>,
}

/// A file the client is about to upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadCheckItem {
    /// The asset's id on the device, 1 to 512 bytes without control characters.
    pub local_id: String,
    pub role: ResourceRole,
    /// The SHA-256 of the file in lowercase hex, when the client knows it.
    #[serde(default)]
    pub sha256: Option<String>,
}

/// Asking which files the server holds already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadCheck {
    /// 1 to 200 files.
    pub items: Vec<UploadCheckItem>,
}

/// How the server knows a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum UploadFound {
    /// An asset the user sees has a file of this role under the device's local id, but none has the bytes, if asked for.
    Key,
    /// An asset the user sees has a file with these bytes.
    Sha256,
}

/// The answer for one file, in the order asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadCheckResult {
    pub local_id: String,
    pub role: ResourceRole,
    /// Set when the server holds the file, so the client skips it.
    pub found: Option<UploadFound>,
    /// The user deleted a file with these bytes for good, and the server no longer has it. An automatic backup leaves
    /// it out, without taking it for backed up. Uploading it all the same works and forgets the deletion.
    pub deleted: bool,
    /// For a file its key found and the client named no hash of: the SHA-256 of the one the server holds and has on its
    /// disk, by which the client knows what it did not read itself.
    #[serde(default)]
    pub sha256: Option<String>,
}

/// The files the user deleted for good, which their devices do not back up again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeletedFiles {
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadChecked {
    pub items: Vec<UploadCheckResult>,
}

/// Asking which files the server keeps, before a client removes its own copies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UploadConfirm {
    /// The SHA-256 of 1 to 200 files in lowercase hex.
    pub sha256: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadConfirmed {
    /// Those of the hashes asked for whose bytes are safe on the server.
    pub stored: Vec<String>,
}

/// An asset as lists and sync carry it: its files, who trashed it and its thumbhash, but no keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
pub struct AssetSummary {
    pub id: Uuid,
    pub library_id: Uuid,
    /// Who brought it into the library.
    pub contributor_id: Uuid,
    pub kind: AssetKind,
    pub capture: Option<Capture>,
    /// The place nearest to where it was taken; missing while it is looked up and far from any place.
    pub place: Option<Place>,
    /// Set while a photo is shown another way than its file, or will be.
    pub edit: Option<AssetEdit>,
    /// The states of a photo that are kept under names, in the order they came. Left out when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(required = false)]
    pub versions: Vec<PhotoVersion>,
    /// Set while a part of a video is shown, or will be.
    #[serde(default)]
    pub trim: Option<AssetTrim>,
    /// Of what the asset shows, as is `height`.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    /// A photo with a motion video, in a file of its own or inside the photo, which plays from the video address. An
    /// edited photo stands still.
    pub live_photo: bool,
    pub camera_photo: bool,
    /// The contributor took it with a camera, as [`Collection::TakenByMe`] counts.
    #[serde(default)]
    pub taken_by_contributor: bool,
    #[serde(default)]
    pub traits: AssetTraits,
    /// When the user themselves last edited the photo; missing when they did not or it shows no edit.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub own_edit_at: Option<OffsetDateTime>,
    pub favourite: bool,
    pub archived: bool,
    pub caption: Option<String>,
    /// 1 to 5 stars.
    // An older server sends neither these nor keywords.
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    #[schema(required)]
    pub keywords: Vec<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub trashed_at: Option<OffsetDateTime>,
    /// Who moved it to the trash.
    pub trashed_by: Option<Uuid>,
    pub display: AssetDisplay,
    pub primary_resource_id: Uuid,
    pub stack_id: Option<Uuid>,
    /// A tiny placeholder of the thumbnail, base64; missing until the thumbnail is made.
    pub thumbhash: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Oldest first.
    pub resources: Vec<AssetResource>,
}

/// What kind of photo it is, as far as its files say so, and what it shows, as far as the server recognised it or a member
/// of its library said so. One can be several.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
pub struct AssetTraits {
    /// Taken with the front camera of a phone.
    pub selfie: bool,
    /// Put together from several photos, as photo spheres are.
    pub panorama: bool,
    pub screenshot: bool,
    pub document: bool,
    pub receipt: bool,
    pub handwriting: bool,
    pub illustration: bool,
    pub qr_code: bool,
}

/// What the server recognises in a photo by how it looks, and what a member of its library can correct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PhotoContent {
    Document,
    Receipt,
    Handwriting,
    Illustration,
}

impl PhotoContent {
    pub const ALL: [Self; 4] = [Self::Document, Self::Receipt, Self::Handwriting, Self::Illustration];
}

/// Which part of a list to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct Paging {
    /// How many items to skip; none when left out.
    #[serde(default)]
    pub offset: Option<u32>,
    /// 1 to 500; 100 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// An asset in the trash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrashedAsset {
    pub asset: AssetSummary,
    /// Who moved it to the trash; the contributor is told when it was someone else.
    pub trashed_by: LibraryMember,
    /// When it is deleted for good, by the server's current trash setting.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// Whole days until then, rounded up; 0 when it is due.
    pub days_left: u16,
}

/// The trash of the user's libraries, most recently trashed first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrashPage {
    pub assets: Vec<TrashedAsset>,
    /// More follow after this page.
    pub has_more: bool,
}

/// A hidden asset of the user's that is in the trash, where nobody else is told that the user hid it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InTrash {
    pub trashed_by: LibraryMember,
    /// When it is deleted for good, by the server's current trash setting.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// Whole days until then, rounded up; 0 when it is due.
    pub days_left: u16,
}

/// An asset the user hides from themselves. The routes below `/api/hidden` alone know it for them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HiddenAsset {
    /// Every asset of a stack stands for itself here.
    pub asset: TimelineAsset,
    /// When the asset arrived, by which it is placed without a capture time.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Set while it is in the trash.
    pub trash: Option<InTrash>,
}

/// What the user hides, the newest photos first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HiddenPage {
    pub assets: Vec<HiddenAsset>,
    /// More follow after this page.
    pub has_more: bool,
}

/// What hiding assets comes to, with the rest of their stacks and what has the same file, which are hidden with them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HidingPreview {
    /// The photos and videos of which there is something to say, and all that were not asked about but go along. Each
    /// is told alike by every preview of a part of its stack, so the previews of a large selection can be laid
    /// together.
    pub photos: Vec<PhotoToHide>,
}

/// What hiding a photo or video comes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoToHide {
    /// Its asset and those with the same file, by their ids in ascending order.
    pub asset_ids: Vec<Uuid>,
    /// It is in the shared library, where the other members go on seeing it.
    pub in_shared_library: bool,
    /// Those of its assets there that the user contributed, which they may move to their personal library first.
    pub contributed: Vec<Uuid>,
    /// It disappears for others too, who see it in an album of the user's, through a link to one, or because the user
    /// added it to an album.
    pub leaves_albums: bool,
}

/// The key with which a device opens the area of what its user hides, instead of asking for the password. The server
/// keeps a hash of it, the device keeps it where only the user's fingerprint gets at it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HiddenKey {
    pub key: String,
}

impl fmt::Debug for HiddenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HiddenKey(..)")
    }
}

/// Which part of the trash to return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct TrashQuery {
    /// How many items to skip; none when left out.
    #[serde(default)]
    pub offset: Option<u32>,
    /// 1 to 500; 100 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Only the assets one of the user's notices names that are still in the trash.
    #[serde(default)]
    pub notice: Option<Uuid>,
}

/// Other members put assets the user contributed to the shared library in the trash.
///
/// While the user has not seen it, further assets put in the trash join it. A restored asset leaves it, and a notice
/// left without assets is gone. It asks for attention until it is seen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrashNotice {
    pub id: Uuid,
    /// Who put them in the trash, the latest first.
    pub trashed_by: Vec<LibraryMember>,
    /// When an asset last joined it.
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// When the user marked it as seen.
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
    /// How many assets it names.
    pub count: u32,
    /// How many of them were deleted for good since.
    pub deleted: u32,
    /// Those still in the trash.
    pub asset_ids: Vec<Uuid>,
    /// The latest few of them, to show.
    pub previews: Vec<AssetSummary>,
}

/// Somebody shares an album with the user. It goes when the user leaves the album.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumNotice {
    pub id: Uuid,
    pub album_id: Uuid,
    /// The album's name now.
    pub name: String,
    pub owner: LibraryMember,
    pub role: AlbumMemberRole,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When the user marked it as seen.
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
}

/// Files of guests wait for the user, or will soon be deleted because nobody decided about them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestNotice {
    pub id: Uuid,
    /// How many files it is about.
    pub count: u32,
    /// Who sent the last of them, as they call themselves.
    pub guest_name: String,
    /// Other guests sent some of them too.
    pub others: bool,
    /// The album's name now. Missing when the album is gone.
    pub album: Option<String>,
    /// Set when they are about to be deleted: the first of them then.
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    /// When the user marked it as seen.
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
}

/// The user's notices, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoticePage {
    pub notices: Vec<TrashNotice>,
    /// How many of all the user's `notices` are not seen, on every page.
    pub unseen: u32,
    /// Everything that needs the user's attention, on every page, newest first.
    pub alerts: Vec<Alert>,
    /// The albums somebody shared with the user lately, on every page, newest first.
    // A server from before shared albums sends none, and a client may be newer than its server.
    #[serde(default)]
    #[schema(required)]
    pub albums: Vec<AlbumNotice>,
    /// What guests sent through the user's links, on every page, newest first.
    #[serde(default)]
    #[schema(required)]
    pub guests: Vec<GuestNotice>,
    /// More follow after this page.
    pub has_more: bool,
}

/// Something that needs attention and goes by itself once it is solved. When it gets worse, a new one that is not seen
/// yet takes its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// When the user marked it as seen.
    #[serde(with = "time::serde::rfc3339::option")]
    pub seen_at: Option<OffsetDateTime>,
    pub about: AlertSubject,
}

/// What an [`Alert`] is about. All but `silentDevice` go to every admin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AlertSubject {
    /// A disk of the server fills up.
    Space {
        level: SpaceLevel,
        /// The disk holds the originals, not only derived files.
        originals: bool,
        /// The disk holds the database, but not the originals.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        database: bool,
        /// The disk with the originals is out of reach; `level` is `full`, as uploads are refused as well.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        away: bool,
    },
    /// The daily snapshot of the database failed.
    SnapshotFailed,
    /// Snapshots of the database are on, but there was none for two days.
    SnapshotOverdue,
    /// The integrity check found originals missing or damaged.
    Damage { originals: u32 },
    /// A device of the user that backed up regularly has not been heard from for a while.
    #[serde(rename_all = "camelCase")]
    SilentDevice {
        device_id: Uuid,
        name: String,
        platform: DevicePlatform,
        #[serde(with = "time::serde::rfc3339")]
        last_seen_at: OffsetDateTime,
    },
}

/// Which kinds of notice the user gets. Turning a kind off marks its notices as seen and records no new ones; turning
/// it on again tells of what happens from then on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoticeSettings {
    /// Other members put assets the user contributed to the shared library in the trash.
    pub trashed: bool,
}

/// Notices of any kind and alerts the user has seen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoticesSeen {
    /// 1 to 500 of the user's notices and alerts.
    pub notice_ids: Vec<Uuid>,
}

/// What a group of suggested duplicates holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum DuplicateKind {
    /// The same photo or video in different files of one library: recompressed, resized, stripped of its metadata or
    /// converted, such as a HEIC and its JPEG.
    Similar,
    /// A personal asset whose file the shared library holds as well; merging removes the personal copy.
    PersonalCopy,
}

/// Why a group suggests keeping the asset it does, by the first rule that tells it from the next best.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum KeepReason {
    /// The asset of the shared library stays and the personal copy goes.
    SharedLibrary,
    /// It has the most pixels.
    MorePixels,
    /// As many pixels in a more original format: RAW, HEIC, AVIF, PNG, TIFF or MOV before JPEG or MP4 before
    /// anything else.
    OriginalFormat,
    /// It kept more of the metadata.
    MoreMetadata,
    /// Its file is larger.
    LargerFile,
    /// Nothing else tells them apart; it arrived first.
    ArrivedFirst,
}

/// How a photo was exposed, as its camera wrote it; settings it did not write are empty.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Exposure {
    pub iso: Option<u32>,
    pub f_number: Option<f64>,
    /// The shutter speed in seconds.
    pub exposure_time: Option<f64>,
    /// The real focal length in millimetres, not the 35 mm equivalent.
    pub focal_length: Option<f64>,
}

/// The file an asset shows: its RAW when chosen, else its newest edit, else its newest processed original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShownFile {
    /// Its original is served at `/api/assets/{id}/resources/{resourceId}/original`.
    pub resource_id: Uuid,
    pub mime_type: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// An asset of a group of suggested duplicates, with what tells it from the others. File facts are those of its
/// primary file, which the suggestion compares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the asset")]
pub struct DuplicateAsset {
    pub id: Uuid,
    pub library_id: Uuid,
    /// Who brought it into the library.
    pub contributor: LibraryMember,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub kind: AssetKind,
    /// The name its primary file arrived with.
    pub filename: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    /// The media type of its primary file.
    pub mime_type: Option<String>,
    /// Of a video, the codec as its container names it, such as `avc1` or `hvc1`.
    pub codec: Option<String>,
    /// It has a camera RAW.
    pub raw: bool,
    /// The size of its primary file in bytes.
    pub size: u64,
    /// How many metadata tags its primary file kept.
    pub metadata_tags: u32,
    pub capture: Option<Capture>,
    pub camera: Option<Camera>,
    /// Empty when the camera wrote none of the settings.
    pub exposure: Option<Exposure>,
    /// Where it was taken: a location stored with the asset, else the GPS in its metadata.
    pub location: Option<Coordinates>,
    /// The place nearest to where it was taken; missing while it is looked up and far from any place.
    pub place: Option<Place>,
    /// It is shown edited. What is said of its picture here is that of the photo without the edit, which is what was
    /// compared; its renditions come with `unedited`.
    pub edited: bool,
    pub caption: Option<String>,
    pub favourite: bool,
    /// 1 to 5 stars; `null` without any.
    pub rating: Option<u8>,
    /// Sorted, each as the asset got it first.
    pub keywords: Vec<String>,
    /// How many of the user's albums hold it.
    pub album_count: u32,
    /// It is a Live Photo, with a motion video.
    pub live_photo: bool,
    /// The stack it is part of, such as a burst.
    pub stack_id: Option<Uuid>,
    pub shown: ShownFile,
    /// A tiny placeholder of the thumbnail, base64.
    pub thumbhash: Option<String>,
}

/// Assets that look like the same photo or video. Merging keeps one and moves the others to the trash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub id: Uuid,
    pub kind: DuplicateKind,
    /// Best first: the first is the one to keep.
    pub assets: Vec<DuplicateAsset>,
    pub keep_reason: KeepReason,
    /// When the captions differ, one asset per caption to pick from as `captionFrom` when merging; empty otherwise.
    pub caption_choices: Vec<Uuid>,
    /// When the capture times differ, one asset per time to pick from as `captureFrom`; empty otherwise.
    pub capture_choices: Vec<Uuid>,
}

/// The suggested duplicates the user can resolve, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatePage {
    pub groups: Vec<DuplicateGroup>,
    /// More follow after this page.
    pub has_more: bool,
    /// How many days merged assets stay in the trash, where restoring them undoes the merge.
    pub trash_days: u16,
}

/// A change a client asks for, under an id the client made (a UUIDv7) so that a retry is safe. Sent again with the
/// same id and content, an applied command is not applied again and answers with its first result; the same id with
/// other content is refused with `command_conflict`. A command that was refused changed nothing and may be sent again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommandRequest {
    pub id: Uuid,
    pub command: Command,
}

/// What a command changes. Lists of assets hold 1 to 1000 ids, repeated ids count once, and a command applies to all
/// of them or to none. Fields are last-writer-wins. Edits of an asset in the trash are refused with `asset_trashed`:
/// a deletion wins over an edit made at the same time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    /// Favourites of an asset in the shared library are the same for every member.
    SetFavourite(FavouriteChange),
    SetArchived(ArchiveChange),
    /// The caption of an asset in the shared library is the same for every member.
    SetCaption(CaptionChange),
    /// The stars of an asset in the shared library are the same for every member. They stand above what its files say.
    SetRating(RatingChange),
    /// The keywords of an asset in the shared library are the same for every member. One that is taken away stays away,
    /// also when a file that says it arrives later.
    ChangeKeywords(KeywordChange),
    /// Which file of a RAW pair the assets show.
    SetDisplay(DisplayChange),
    /// Say what photos show or do not, for every member of their library. The server never changes that.
    SetContent(ContentChange),
    /// Move assets to the trash of their library, for everyone who sees them. Any member of the shared library may
    /// trash its assets; the contributor sees who did. Assets in the trash already stay as they are.
    Trash(AssetSelection),
    /// Take assets out of the trash. Any member of the library may.
    Restore(AssetSelection),
    /// Delete assets in the trash for good, with their files unless another asset shares them. In the shared
    /// library only the contributor may.
    DeletePermanently(AssetSelection),
    /// Hide assets from the user, in the shared library too, where the others go on seeing them. The rest of a stack
    /// and what has the same file is hidden with them, and what joins them later. For the user they are as if they did
    /// not exist. Albums the user added them to show them only to those who see them in a library of their own.
    Hide(AssetSelection),
    /// Take back a `hide` of the user's within five minutes.
    UndoHide(HidingUndo),
    /// Create an album of the user's under an id the client made (a UUIDv7).
    CreateAlbum(AlbumName),
    /// Create a smart album of the user's under an id the client made (a UUIDv7).
    CreateSmartAlbum(Box<SmartAlbum>),
    /// Change the criteria of one of the user's smart albums.
    SetAlbumRule(Box<AlbumRuleChange>),
    RenameAlbum(AlbumName),
    /// Choose the asset one of the user's albums is shown by, out of what it shows them, or leave the choice to the
    /// server again.
    SetAlbumCover(AlbumCover),
    /// Delete one of the user's albums; its assets stay where they are.
    DeleteAlbum(AlbumSelection),
    /// Add assets the user sees in their own libraries to an album of theirs or one they contribute to; those in it
    /// already stay as they are.
    AddToAlbum(AlbumAssets),
    /// Take assets out of an album: any out of one of the user's, those they added out of one shared with them. Assets
    /// the album does not show the user are ignored.
    RemoveFromAlbum(AlbumAssets),
    /// Undo a command of the user's that added assets to an album or took them out. What was taken out is back as added
    /// by who had added it; an asset changed in the album since stays as it is. A command can be undone once, for 30
    /// days.
    UndoAlbumChange(AlbumChangeUndo),
    /// Keep one asset of a suggested group and move the others to the trash. The kept asset takes over what the others
    /// add: favourite, album memberships, a location and a caption or capture time it lacks. Restoring the others
    /// undoes the trashing, not the takeover.
    MergeDuplicates(DuplicateMerge),
    /// Make an asset the key photo of its stack, which the stack is shown as. The key stays while the asset is in the
    /// stack.
    SetStackKey(StackKeyChange),
    /// Name a person, or take the name away. Several people may have the same name.
    RenamePerson(PersonName),
    /// Leave a person out where people are listed, or show them again.
    SetPersonHidden(PersonHiding),
    /// Pick the face a person is shown by.
    SetPersonCover(PersonCover),
    /// Make several people one, who keeps their name or, without one, takes the first of the others'. The others are
    /// gone. Can be undone.
    MergePeople(PeopleMerge),
    /// Create a person from faces, under an id the client made (a UUIDv7), as to separate two people the server took
    /// for one: whoever the faces were before is not suggested as the same person again. Can be undone.
    CreatePerson(PersonCreate),
    /// Say that faces are a person's. The server never changes that. Can be undone.
    AssignFaces(FacesOfPerson),
    /// Say that faces are not a person's. The server does not give them to the person again. Can be undone.
    RejectFaces(FacesOfPerson),
    /// Say that two people are not the same, so they are not suggested as one again. Can be undone.
    KeepPeopleApart(PeoplePair),
    /// Add a face the server did not find to a photo, under an id the client made (a UUIDv7). It is nobody's until a
    /// command above says whose it is, and becomes one with the face the server finds there later. Works while the
    /// server looks for no faces. Can be undone.
    AddFace(FaceAddition),
    /// Move or resize the frame of a face that a user drew. Can be undone.
    MoveFace(FaceMove),
    /// Say that something is not a face. The server does not find it at that place again. Can be undone.
    DismissFace(FaceDismissal),
    /// Undo what one of the user's commands above that can be changed about faces and people, except where somebody
    /// changed it again since. Possible for 30 days, once.
    UndoPeopleEdit(PeopleEdit),
    /// Correct the capture time of assets to one time. A correction stays when the files are read again and never
    /// changes them; in the shared library it is the same for every member. It moves no asset between libraries.
    SetCaptureTime(CaptureTimeChange),
    /// Move the capture time of assets by the same difference, keeping their offsets. Every asset must have a capture
    /// time, else `no_capture_time`.
    ShiftCaptureTime(CaptureTimeShift),
    /// Set the UTC offset of the capture times and keep their local time. Every asset must have a capture time, else
    /// `no_capture_time`.
    SetCaptureOffset(CaptureOffsetChange),
    /// Go back to the capture time of the files.
    ResetCaptureTime(AssetSelection),
    /// Correct where assets were taken. The capture time and its offset stay.
    SetLocation(LocationChange),
    /// Leave assets without a location, whatever their files say.
    RemoveLocation(AssetSelection),
    /// Go back to the location of the files.
    ResetLocation(AssetSelection),
    /// Undo one of the user's corrections of capture times or locations while its command is kept, for 30 days. An
    /// asset corrected again since keeps the later correction. Assets the user no longer sees are left out, those in
    /// the trash are not.
    UndoCorrection(CorrectionUndo),
    /// Edit a photo, instead of any edit it has. The file stays as it is, and an edit that changes nothing is none.
    /// The photo shows what it did until the server has drawn the edit. Videos are refused with `not_a_photo`.
    SetPhotoEdit(Box<PhotoEditChange>),
    /// Turn photos as they are shown, on top of the edits they have.
    TurnPhotos(PhotoTurn),
    /// Change light and colour of photos and keep how they are turned and cropped.
    AdjustPhotos(Box<PhotosAdjustment>),
    /// Show photos as their files are again.
    ResetPhotoEdit(AssetSelection),
    /// Undo one of the user's edits of photos. A photo edited again since keeps the later edit; undoing that one then
    /// leads back to before both. The names of versions that came with it go, too, and those it took return. Photos the
    /// user no longer sees are left out, those in the trash are not.
    UndoPhotoEdit(PhotoEditUndo),
    /// Keep a state of a photo as a version, under a name, whether it shows now or did once. A state has one name, and
    /// a name one state: the latest counts. Anybody who may edit the photo may name its versions, and what was
    /// called something else stays in the history.
    KeepPhotoVersion(Box<PhotoVersionKeep>),
    /// Give a version of a photo another name, which no other version has.
    RenamePhotoVersion(PhotoVersionRename),
    /// Take the name of a version away. The state stays in the history of the photo.
    DropPhotoVersion(PhotoVersionDrop),
    /// Show only a part of a video, at least a second of it, instead of any part before. The file stays as it is. A trim
    /// that leaves the whole video is none. Photos are refused with `not_a_video`, whether anything in them moves or
    /// not.
    SetVideoTrim(VideoTrimChange),
    /// Show the whole of videos again.
    ResetVideoTrim(AssetSelection),
    /// Undo one of the user's trims of videos, in the way of `undoPhotoEdit`.
    UndoVideoTrim(VideoTrimUndo),
    /// Pin something to the end of what the user has at the top of their collections. What is pinned stays where it is.
    Pin(PinSelection),
    /// Take a pin away, if it is still there.
    Unpin(PinSelection),
    /// Move a pin among the others. One that was taken away in the meantime stays away.
    MovePin(PinMove),
    /// Name one of the user's trips, or take the name away. A trip with a name stays one as it is, whatever the server
    /// finds later.
    RenameTrip(TripName),
    /// Leave a trip out where the user's trips are listed, or show it again.
    SetTripHidden(TripHiding),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripName {
    pub trip_id: Uuid,
    /// 1 to 100 characters after trimming; left out takes the name away.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TripHiding {
    pub trip_id: Uuid,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonName {
    pub person_id: Uuid,
    /// 1 to 100 characters after trimming; left out takes the name away.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonHiding {
    pub person_id: Uuid,
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonCover {
    pub person_id: Uuid,
    /// One of the person's faces.
    pub face_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeopleMerge {
    pub person_id: Uuid,
    /// 1 to 100 other people of the same library.
    pub other_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonCreate {
    pub person_id: Uuid,
    pub faces: FaceSelection,
    /// 1 to 100 characters after trimming.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FacesOfPerson {
    pub person_id: Uuid,
    pub faces: FaceSelection,
}

/// Where a face is, in fractions of the width and height of the picture the photo shows. It lies within the picture, and
/// each side is at least 0.005.
///
/// A face the edit cut a part of has the place of what is left. Edges that stay where they were keep what is behind
/// them, so moving another one does not cut the face to the picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FacePlace {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceAddition {
    pub face_id: Uuid,
    pub asset_id: Uuid,
    pub place: FacePlace,
    /// Which picture of the photo the place is in: the `geometryId` of the `rendering` of its edit, missing when there
    /// is none. The command is refused when the photo is turned or cropped otherwise by now.
    #[serde(default)]
    pub geometry_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceMove {
    pub face_id: Uuid,
    pub place: FacePlace,
    /// Which picture of the photo the place is in: the `geometryId` of the `rendering` of its edit, missing when there
    /// is none. The command is refused when the photo is turned or cropped otherwise by now.
    #[serde(default)]
    pub geometry_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceDismissal {
    pub face_id: Uuid,
}

/// Which faces a command is about, all of one library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "by", rename_all = "camelCase")]
pub enum FaceSelection {
    Ids(FaceIds),
    /// The faces of a person in some photos, and in the rest of the stacks these are in.
    Photos(PersonPhotos),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FaceIds {
    /// 1 to 1000.
    pub face_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonPhotos {
    pub person_id: Uuid,
    pub asset_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeoplePair {
    pub person_id: Uuid,
    pub other_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PeopleEdit {
    /// The id of the command to undo.
    pub command_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetSelection {
    pub asset_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HidingUndo {
    /// The `hide` to take back.
    pub command_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FavouriteChange {
    pub asset_ids: Vec<Uuid>,
    pub favourite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArchiveChange {
    pub asset_ids: Vec<Uuid>,
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentChange {
    pub asset_ids: Vec<Uuid>,
    pub content: PhotoContent,
    /// Whether the photos show it.
    pub belongs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptionChange {
    pub asset_id: Uuid,
    /// At most 2000 characters after trimming, line breaks allowed; empty or left out removes the caption.
    #[serde(default)]
    pub caption: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RatingChange {
    pub asset_ids: Vec<Uuid>,
    /// 1 to 5 stars; left out takes them away.
    #[serde(default)]
    pub rating: Option<u8>,
}

/// Keywords are the same whatever their case and however Unicode composes their letters. Each has at most 100 characters,
/// each list at most 100 of them and one of the lists at least one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeywordChange {
    pub asset_ids: Vec<Uuid>,
    /// Those an asset has already stay as they are written.
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DisplayChange {
    /// To show the RAW, every asset must have one.
    pub asset_ids: Vec<Uuid>,
    pub display: AssetDisplay,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StackKeyChange {
    pub asset_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureTimeChange {
    pub asset_ids: Vec<Uuid>,
    /// Wall-clock time where the assets were taken, `YYYY-MM-DDThh:mm:ss.nnnnnnnnn`, from 1800 to tomorrow.
    #[serde(with = "local_date_time")]
    #[schema(value_type = String, example = "2024-05-01T12:34:56.000000000")]
    pub local: PrimitiveDateTime,
    /// The UTC offset of `local`, at most 14 hours; missing when it is unknown.
    #[serde(default)]
    pub offset_seconds: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureTimeShift {
    pub asset_ids: Vec<Uuid>,
    /// Forward, or back when negative. Every time must stay from 1800 to tomorrow.
    pub seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptureOffsetChange {
    pub asset_ids: Vec<Uuid>,
    /// At most 14 hours either way.
    pub offset_seconds: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LocationChange {
    pub asset_ids: Vec<Uuid>,
    /// -90 to 90 degrees.
    pub latitude: f64,
    /// -180 to 180 degrees.
    pub longitude: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectionUndo {
    /// The command that corrected them.
    pub command_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoEditChange {
    pub asset_id: Uuid,
    #[serde(with = "edit::StrictEdit")]
    pub edit: PhotoEdit,
    /// The style that is in the light and colour of `edit`. Left out, the one the photo has stays for as long as
    /// `edit` does not change them.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "edit::strict_style")]
    pub style: Option<EditStyle>,
    /// What the photo went through in the editor since the edit it had, at most 200 steps, the last of them `edit`.
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "edit::strict_steps")]
    pub steps: Vec<EditStep>,
    /// Keeps `edit` as a version. Refused, the edit is saved all the same, and the result says why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub keep: Option<VersionNames>,
}

/// The most characters the name of a version has.
pub const MAX_VERSION_NAME: usize = 80;

/// The most versions a photo has.
pub const MAX_VERSIONS: usize = 20;

/// What a saved edit is kept as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionNames {
    /// 1 to 80 characters without control characters. A version that has the name already loses it.
    pub name: String,
    /// The same for the state the photo showed before, so that both are kept. The photo is only given a version more
    /// when that state has no name yet and no version has this one; the original needs none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub earlier: Option<String>,
}

/// Why a saved edit was not kept as a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum VersionRefusal {
    InvalidName,
    TooManyVersions,
    /// The photo shows its file, which is always there to go back to.
    Original,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoVersionKeep {
    pub asset_id: Uuid,
    /// As in `VersionNames`.
    pub name: String,
    /// A state the photo has or had.
    #[serde(with = "edit::StrictEdit")]
    pub edit: PhotoEdit,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "edit::strict_style")]
    pub style: Option<EditStyle>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoVersionRename {
    pub asset_id: Uuid,
    pub from: String,
    /// As in `VersionNames`.
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoVersionDrop {
    pub asset_id: Uuid,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoTurn {
    pub asset_ids: Vec<Uuid>,
    /// 1 to 3, clockwise.
    #[schema(minimum = 1, maximum = 3)]
    pub quarter_turns: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotosAdjustment {
    pub asset_ids: Vec<Uuid>,
    #[serde(deserialize_with = "adjustments::strict::adjustments")]
    pub adjustments: Adjustments,
    /// How much of them, 0 to 100 percent.
    pub strength: f64,
    pub mode: AdjustmentMode,
    /// Lay a style on the photos exactly as it is. Else it is fitted to what each of them needs, and one that sets
    /// nothing only corrects their light and colour. Settings that replace all of a photo's are always exact.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schema(required = false)]
    pub exact: bool,
    /// The style that is in them, when all light and colour of a photo are given to others.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "edit::strict_style")]
    pub style: Option<EditStyle>,
    /// The preset they come from, for the history of the photos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// [`PhotoEdit::raw`] of the photo whose light and colour are given to others. Those with a RAW then start from its
    /// data, too, and the others get the temperature that does the same to a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, maximum = 1)]
    pub raw: Option<u8>,
}

/// What of a photo's own light and colour gives way to new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum AdjustmentMode {
    /// All of it: the photos look like the one the settings are from.
    Replace,
    /// A style laid on what the user made of the photo, in the place of the style it has: exposure and white balance
    /// stay where the new settings have none, and settings that are nothing but a look replace only the look.
    Style,
}

/// A photo as an editor has it, and the styles to fit to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StylesToFit {
    /// How the photo is turned and cropped, and its light and colour without a style.
    #[serde(with = "edit::StrictEdit")]
    pub edit: PhotoEdit,
    /// Whether to fit all built-in looks.
    #[serde(default)]
    #[schema(required = false)]
    pub looks: bool,
    /// At most 50 of the user's presets.
    #[serde(default)]
    #[schema(required = false)]
    pub preset_ids: Vec<Uuid>,
}

/// What light and colour of a photo become with all of each style.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FittedStyles {
    /// The correction without a style.
    pub correction: Adjustments,
    /// By the key of the look.
    pub looks: BTreeMap<String, Adjustments>,
    /// By the id of the preset.
    pub presets: BTreeMap<Uuid, Adjustments>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhotoEditUndo {
    /// The command that edited them.
    pub command_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PinSelection {
    pub pin: Pin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PinMove {
    pub pin: Pin,
    /// The pin it comes right before; left out for the end, where it also goes when that one is gone.
    #[serde(default)]
    pub before: Option<Pin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumName {
    pub album_id: Uuid,
    /// 1 to 100 characters after trimming.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumCover {
    pub album_id: Uuid,
    /// Left out for the one the server picks.
    #[serde(default)]
    pub asset_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SmartAlbum {
    pub album_id: Uuid,
    pub name: String,
    pub rule: AlbumRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumRuleChange {
    pub album_id: Uuid,
    pub rule: AlbumRule,
    /// Needed when others see the album, by a link too: the user was told that they see whatever the new criteria
    /// match, now and later.
    #[serde(default)]
    pub accepts_future_photos: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumSelection {
    pub album_id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DuplicateMerge {
    pub group_id: Uuid,
    /// The assets of the group as the user reviewed them; when the group shows others now, the merge is refused with
    /// `duplicates_changed`.
    pub asset_ids: Vec<Uuid>,
    /// The asset to keep; the group's first when left out. Of a personal copy, an asset of the shared library.
    #[serde(default)]
    pub keep_asset_id: Option<Uuid>,
    /// The asset whose caption the kept one takes. Needed when the captions differ, else `caption_conflict`.
    #[serde(default)]
    pub caption_from: Option<Uuid>,
    /// The asset whose capture time the kept one takes. Needed when the times differ, else `capture_conflict`.
    #[serde(default)]
    pub capture_from: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumAssets {
    pub album_id: Uuid,
    pub asset_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumChangeUndo {
    /// The command that added the assets or took them out.
    pub command_id: Uuid,
}

/// What a user is in an album.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AlbumRole {
    /// Made it: names and deletes it, shares it, and takes any asset out.
    Owner,
    /// Adds assets and takes out those they added.
    Contributor,
    /// Looks at it, and takes out what they added while they were a contributor.
    Viewer,
}

/// What the owner of an album lets somebody they share it with do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AlbumMemberRole {
    Contributor,
    Viewer,
}

/// An album of the user's or one shared with them. Assets in the trash and those the album does not show the user are
/// left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the album")]
pub struct Album {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Zero as long as it is not `counted`.
    pub asset_count: u32,
    /// Whether the server knows what the album shows. It always does, unless it was asked for what it knows alone: then a
    /// smart album comes without its count, its newest asset and the cover the server picks.
    #[serde(default = "is_counted")]
    #[schema(required)]
    pub counted: bool,
    /// The asset to show for the album: the one its owner chose while the album shows it to the user, else the one
    /// added last, of a smart album the one taken last.
    pub cover_asset_id: Option<Uuid>,
    /// The thumbhash of the cover, which is new whenever its thumbnail is.
    pub cover_thumbhash: Option<String>,
    /// The user sees the cover in their own libraries. Else its thumbnail comes from
    /// `/api/albums/{id}/assets/{assetId}/thumbnail` alone.
    pub cover_in_library: bool,
    /// The owner chose the cover.
    pub cover_chosen: bool,
    pub owner: LibraryMember,
    /// What the user is in it.
    pub role: AlbumRole,
    /// How many users the owner shares it with.
    pub member_count: u32,
    /// It fills itself by criteria: nobody adds assets to it or takes them out.
    pub smart: bool,
    /// The user's own smart album names something in its criteria that is gone.
    pub criteria_gone: bool,
    /// The local time its newest asset was taken, or when that arrived if nobody knows; missing without assets.
    #[serde(with = "local_date_time::option")]
    #[schema(value_type = Option<String>)]
    pub newest_local: Option<PrimitiveDateTime>,
    /// The album is told with every change up to this sequence number and none after it, as all of one list are. Missing
    /// from an older server.
    #[serde(default)]
    pub as_of: Option<i64>,
}

/// A server that does not say so has counted.
fn is_counted() -> bool {
    true
}

/// The version of an [`AlbumRule`] without a collection. A client that meets a higher one than it knows shows the album
/// without its criteria.
pub const ALBUM_RULE_VERSION: u32 = 1;
/// The version of an [`AlbumRule`] with a collection. Rules that need none of it stay at 1, so every client reads them.
pub const COLLECTION_RULE_VERSION: u32 = 2;
/// The version of an [`AlbumRule`] with stars or keywords, whether it has a collection or not.
pub const LABEL_RULE_VERSION: u32 = 3;
/// The version of an [`AlbumRule`] that wants all of its keywords or no stars.
pub const STRICT_LABEL_RULE_VERSION: u32 = 4;

/// The criteria of a smart album, which fills itself. An asset is in it while the owner's library view shows it, so
/// neither from the archive nor from the trash, and all criteria hold. At least one is set. Lists hold at most 10.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumRule {
    /// The version of this format: 1, 2 with a collection, 3 with a rating or keywords, or 4 where all of the keywords
    /// are wanted or no stars.
    pub version: u32,
    /// A criterion as well when it is not `all`.
    pub scope: TimelineScope,
    /// People the assets show. Somebody of the same name in the owner's other library is the same person.
    #[serde(default)]
    pub people: Vec<Uuid>,
    /// Whether an asset shows all of `people` or any of them.
    #[serde(default)]
    pub people_match: PeopleMatch,
    /// People the assets do not show, as far as their faces are known.
    #[serde(default)]
    pub without_people: Vec<Uuid>,
    #[serde(default)]
    pub time: Option<RuleTime>,
    /// The assets were taken at one of these places.
    #[serde(default)]
    pub places: Vec<u32>,
    /// The assets were taken at none of these places. Those without a place count as elsewhere.
    #[serde(default)]
    pub without_places: Vec<u32>,
    /// Only photos or only videos.
    #[serde(default)]
    pub kind: Option<AssetKind>,
    /// Only favourites.
    #[serde(default)]
    pub favourites: bool,
    /// The assets were taken with one of these cameras.
    #[serde(default)]
    pub cameras: Vec<RuleCamera>,
    /// One of these users added the assets to the library.
    #[serde(default)]
    pub contributors: Vec<Uuid>,
    /// The assets are in one of these albums, which are not smart albums themselves.
    #[serde(default)]
    pub albums: Vec<Uuid>,
    /// The assets are in this collection as the owner of the album has it.
    // Left out where there is none, as clients that know version 1 only refuse what they do not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    /// The assets have at least so many stars, 1 to 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    /// The assets have no stars; not together with `rating`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unrated: bool,
    /// The assets have these keywords.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// Whether an asset has any of `keywords`, which it is without a word on it, or all of them.
    #[serde(default = "KeywordsMatch::any", skip_serializing_if = "KeywordsMatch::is_any")]
    pub keywords_match: KeywordsMatch,
}

impl AlbumRule {
    /// The version a rule with these criteria is in: the first that has them all, so every client that can reads it.
    #[must_use]
    pub fn needed_version(&self) -> u32 {
        if self.unrated || self.keywords_match == KeywordsMatch::All {
            STRICT_LABEL_RULE_VERSION
        } else if self.rating.is_some() || !self.keywords.is_empty() {
            LABEL_RULE_VERSION
        } else if self.collection.is_some() {
            COLLECTION_RULE_VERSION
        } else {
            ALBUM_RULE_VERSION
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum PeopleMatch {
    #[default]
    All,
    Any,
}

/// When the assets of a smart album were taken, by local capture date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RuleTime {
    Year(RuleYear),
    Dates(RuleDates),
    Last(RuleSpan),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleYear {
    /// 1800 to 9998.
    pub year: i32,
}

/// The first and the last day; one of them may be missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleDates {
    #[serde(default)]
    pub from: Option<Date>,
    #[serde(default)]
    pub to: Option<Date>,
}

/// The time since the day so many days or months before today, where the server is. When that month is too short for the
/// day, since its last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleSpan {
    /// 1 to 1000.
    pub count: u32,
    pub unit: SpanUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SpanUnit {
    Days,
    Months,
}

/// A camera as its files name it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleCamera {
    #[serde(default)]
    pub make: Option<String>,
    pub model: String,
}

/// A camera that took assets the user sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CameraSummary {
    pub camera: RuleCamera,
    pub asset_count: u32,
}

/// The stars and keywords of an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetLabels {
    pub asset_id: Uuid,
    /// 1 to 5 stars; `null` without any.
    pub rating: Option<u8>,
    /// Sorted, each as the asset got it first.
    pub keywords: Vec<String>,
}

/// A keyword of assets the user sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KeywordSummary {
    /// As the first of them spells it.
    pub name: String,
    pub asset_count: u32,
}

/// What a rule names that is gone, or that the owner does not see any more. It matches nothing: an album does not show
/// more because of it, and none of it at all when somebody to leave out is gone.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RuleGone {
    pub people: Vec<Uuid>,
    /// Places where no asset was taken any more.
    pub places: Vec<u32>,
    pub albums: Vec<Uuid>,
}

/// The criteria of a smart album as they stand now: a person who was merged into another is the other one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumCriteria {
    pub rule: AlbumRule,
    pub gone: RuleGone,
}

/// What a smart album with this rule would show the user now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumPreviewRequest {
    pub rule: AlbumRule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPreview {
    pub asset_count: u32,
    /// The newest of them, at most 12.
    pub assets: Vec<TimelineAsset>,
    pub gone: RuleGone,
}

/// An asset in an album as it shows to one user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumItem {
    pub asset: AlbumAsset,
    pub added_by: LibraryMember,
    /// The user may take it out of the album.
    pub can_remove: bool,
}

/// How a user sees an asset of an album.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "source", rename_all = "camelCase")]
pub enum AlbumAsset {
    /// In one of their own libraries as well.
    Library(Box<AssetSummary>),
    /// Through the album alone.
    Album(SharedAsset),
}

/// An asset a user sees through a shared album alone. It comes from the routes below `/api/albums/{id}/assets`; the
/// others do not know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharedAsset {
    pub picture: PublicAsset,
    /// The original may be downloaded, of an edited photo the edited picture.
    pub can_download: bool,
}

/// A part of what an album holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumItemPage {
    pub items: Vec<AlbumItem>,
    /// More follow after this page.
    pub has_more: bool,
}

/// Who an album is shared with, as everybody in it sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSharing {
    pub owner: LibraryMember,
    /// By name.
    pub members: Vec<AlbumMember>,
    /// Members may download the originals, with all their metadata such as the place: those of what the owner added, and
    /// of what members added while this was on.
    pub allow_downloads: bool,
}

/// Somebody an album is shared with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumMember {
    pub user: LibraryMember,
    pub role: AlbumMemberRole,
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
    /// How many assets they added that the album shows; these go with them.
    pub asset_count: u32,
}

/// The owner sharing their album with a user, or changing what that user may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumMemberUpdate {
    pub role: AlbumMemberRole,
    /// Needed to share a smart album with somebody new: the user was told that it hands out whatever matches its
    /// criteria later, without anybody looking.
    #[serde(default)]
    pub accepts_future_photos: bool,
}

/// The owner changing how their album is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumSharingUpdate {
    pub allow_downloads: bool,
}

/// A part of a list of assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetPage {
    pub assets: Vec<AssetSummary>,
    /// More follow after this page.
    pub has_more: bool,
}

/// An applied command. A retry of the command gets the same answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub applied_at: OffsetDateTime,
    /// What is told as of this sequence number or a later one has what the command did. Missing from an older server and
    /// for a command that one applied.
    #[serde(default)]
    pub seq: Option<i64>,
    /// Why `setPhotoEdit` did not keep the edit as a version, which it saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub version_refused: Option<VersionRefusal>,
}

/// The data of each `change` event on `/api/events`: the highest sequence number at which something the user sees
/// changed. The first event comes right after connecting; a client syncs whenever one arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangeEvent {
    /// Moves when anything the user sees changes.
    pub seq: i64,
    /// Moves only when something other than faces and people changes, which the server may work on for days.
    pub library_seq: i64,
}

/// Where a sync continues.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct SyncQuery {
    /// The `cursor` of the previous page; left out for a first sync.
    #[serde(default)]
    pub after: Option<String>,
    /// 1 to 1000 rows; 500 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Every row the user sees that changed after the cursor, and every row that disappeared for them as a tombstone.
///
/// Apply the tombstones first, then the rows; a row replaces what the client has under its id. Pages follow the
/// order of changes, so a client that applied every page up to `hasMore: false` holds what the server holds. A
/// library tombstone removes the library with the assets, stacks and people the client has in it; an asset tombstone
/// removes the asset with its album entries and faces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncPage {
    /// Every user of the server, by name.
    pub users: Vec<LibraryMember>,
    pub libraries: Vec<Library>,
    pub stacks: Vec<Stack>,
    pub assets: Vec<AssetSummary>,
    pub albums: Vec<SyncAlbum>,
    pub album_assets: Vec<AlbumEntry>,
    // A server from before people sends neither, and a client may be newer than its server.
    #[serde(default)]
    #[schema(required)]
    pub people: Vec<SyncPerson>,
    #[serde(default)]
    #[schema(required)]
    pub faces: Vec<SyncFace>,
    pub tombstones: Vec<Tombstone>,
    /// Pass it as `after` for the next page, or once `hasMore` is false, for the next sync.
    pub cursor: String,
    pub has_more: bool,
    /// Once `hasMore` is false, the pages brought every change up to this sequence number. Missing from an older server.
    #[serde(default)]
    pub seq: Option<i64>,
    /// How many days assets stay in the trash, for showing when they go.
    pub trash_days: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StackKind {
    /// Taken in one burst; stacked by the camera's burst id.
    Burst,
    /// An exposure bracket.
    Bracket,
}

/// Separate exposures shown as one by their key asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stack {
    pub id: Uuid,
    pub library_id: Uuid,
    pub kind: StackKind,
    pub key_asset_id: Uuid,
}

/// One of the user's albums as sync carries it; its assets come as album entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncAlbum {
    pub id: Uuid,
    pub name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// An asset in one of the user's albums.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumEntry {
    pub album_id: Uuid,
    pub asset_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub added_at: OffsetDateTime,
}

/// A person of a library as sync carries them. Those without a name are groups of faces nobody named yet; show one
/// only while it has a face in a photo outside the trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncPerson {
    pub id: Uuid,
    pub library_id: Uuid,
    pub name: Option<String>,
    pub hidden: bool,
    /// The face to show for the person; missing while all their photos are in the trash.
    pub cover_face_id: Option<Uuid>,
}

/// A face in an asset. The box is in fractions of the asset's width and height as displayed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncFace {
    pub id: Uuid,
    pub asset_id: Uuid,
    /// Missing while nobody knows who it is.
    pub person_id: Option<Uuid>,
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Something that disappeared for the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Tombstone {
    /// The user left the library.
    Library(Gone),
    /// The asset was deleted, or left a library for one the user does not see.
    Asset(Gone),
    Stack(Gone),
    Album(Gone),
    /// The asset was taken out of the album.
    AlbumAsset(AlbumEntryGone),
    Person(Gone),
    Face(Gone),
    /// All faces of the library with this id. Those that are still there come again.
    LibraryFaces(Gone),
    /// Read by a client from before the kind; the server never sends it. It names nothing that client holds.
    #[serde(other, skip_serializing)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Gone {
    pub id: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumEntryGone {
    pub album_id: Uuid,
    pub asset_id: Uuid,
}

/// A link that shows one of the user's albums to people without an account, as its owner sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumLink {
    pub id: Uuid,
    /// A note only the owner sees, such as whom the link went to.
    pub label: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// After this time the link no longer works.
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    /// Visitors enter a password first.
    pub has_password: bool,
    /// Visitors may download what they see.
    pub allow_downloads: bool,
    /// What they download are the originals, with all their metadata such as the place. Else photos are drawn anew as
    /// JPEGs in full size that tell when they were taken, the artist and the copyright, and videos come as they play.
    // Every link of a server from before there was a choice gives the originals.
    #[serde(default = "yes")]
    #[schema(required)]
    pub originals: bool,
    // A server from before guests could add sends none, and a client may be newer than its server.
    #[serde(default)]
    #[schema(required)]
    pub access: LinkAccess,
}

fn yes() -> bool {
    true
}

/// What a link is for. Guests only add while an admin lets them (`GET /api/guest-files` says whether); until then a
/// link that shows the album still does, and one that only adds shows nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum LinkAccess {
    /// Guests look at the album.
    #[default]
    View,
    /// Guests look at it and send photos and videos for the owner to take in.
    ViewAndAdd,
    /// Guests send photos and videos and see nothing of the album but its title.
    Add,
}

impl LinkAccess {
    #[must_use]
    pub fn shows(self) -> bool {
        self != Self::Add
    }

    #[must_use]
    pub fn adds(self) -> bool {
        self != Self::View
    }
}

/// The owner of an album creating a link to it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumLinkCreate {
    /// 1 to 100 characters.
    #[serde(default)]
    pub label: Option<String>,
    /// In the future.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    /// 10 to 1024 bytes.
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub allow_downloads: bool,
    /// Downloads are the originals, with all their metadata such as the place.
    // A server from before there was a choice refuses what it does not know.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub originals: bool,
    /// Needed for a smart album: the user was told that it hands out whatever matches its criteria later, without
    /// anybody looking.
    #[serde(default)]
    pub accepts_future_photos: bool,
    /// Guests may only add to an album filled by hand.
    #[serde(default)]
    pub access: LinkAccess,
}

impl fmt::Debug for AlbumLinkCreate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlbumLinkCreate")
            .field("label", &self.label)
            .field("expires_at", &self.expires_at)
            .field("allow_downloads", &self.allow_downloads)
            .field("originals", &self.originals)
            .field("accepts_future_photos", &self.accepts_future_photos)
            .field("access", &self.access)
            .finish_non_exhaustive()
    }
}

/// A new link. Its token is shown only in this answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlbumLinkCreated {
    pub link: AlbumLink,
    /// The secret that opens the link, at `/s/<token>` on the server's web app.
    pub token: String,
    /// The whole link, when the server knows the address people reach it at (`ELEA_PUBLIC_URL`).
    pub url: Option<String>,
}

/// The owner changing a link. Fields left out stay as they are; `null` removes the label, the expiry or the password.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AlbumLinkUpdate {
    /// 1 to 100 characters.
    #[serde(default, skip_serializing_if = "Change::is_keep")]
    #[schema(value_type = Option<String>)]
    pub label: Change<String>,
    /// In the future, unless it is the link's expiry already.
    #[serde(default, with = "change_time", skip_serializing_if = "Change::is_keep")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub expires_at: Change<OffsetDateTime>,
    /// 10 to 1024 bytes. A new password, or none, asks visitors who entered the old one again.
    #[serde(default, skip_serializing_if = "Change::is_keep")]
    #[schema(value_type = Option<String>)]
    pub password: Change<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_downloads: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub originals: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<LinkAccess>,
}

/// A field of a partial update: left out it stays as it is, `null` removes it, a value sets it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Change<T> {
    #[default]
    Keep,
    Remove,
    Set(T),
}

impl<T> Change<T> {
    pub fn is_keep(&self) -> bool {
        matches!(self, Self::Keep)
    }
}

impl<T: Serialize> Serialize for Change<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(value) => value.serialize(serializer),
            Self::Keep | Self::Remove => serializer.serialize_none(),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Change<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Option::<T>::deserialize(deserializer)?.map_or(Self::Remove, Self::Set))
    }
}

impl fmt::Debug for AlbumLinkUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AlbumLinkUpdate")
            .field("label", &self.label)
            .field("expires_at", &self.expires_at)
            .field("allow_downloads", &self.allow_downloads)
            .field("originals", &self.originals)
            .field("access", &self.access)
            .finish_non_exhaustive()
    }
}

/// A visitor entering the password of a link.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkUnlock {
    pub password: String,
}

impl fmt::Debug for LinkUnlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkUnlock").finish_non_exhaustive()
    }
}

/// The album a link shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicAlbum {
    pub title: String,
    /// Missing when the link shows nothing of the album.
    pub asset_count: Option<u32>,
    /// The originals may be downloaded, of edited photos the edited pictures.
    pub allow_downloads: bool,
    /// Set while guests may add photos and videos.
    pub adding: Option<GuestAdding>,
}

/// What a guest who adds photos should know before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestAdding {
    pub max_file_bytes: u64,
    /// After this many days the owner no longer has what they did not take in.
    pub kept_days: u16,
}

/// A guest who begins to send files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuestBatchCreate {
    /// Who sends them, for the owner: 1 to 100 characters.
    pub name: String,
}

/// What the files of a guest are sent to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestBatchCreated {
    /// A secret between the guest and the server.
    pub id: Uuid,
}

/// A guest's file that arrived whole. The answer is the same whatever the owner has already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestFileReceived {
    pub bytes: u64,
}

/// Files guests sent through links to the user's albums. Nobody but the user sees them until they are taken in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestFilePage {
    /// Whether an admin lets links take files of guests.
    pub enabled: bool,
    /// How many files wait for a decision, on every page.
    pub waiting: u32,
    /// How many are refused and can still be taken back, on every page.
    pub refused: u32,
    /// Those asked for, by batch, the latest batch first.
    pub files: Vec<GuestFile>,
    /// The batches of `files`.
    pub batches: Vec<GuestBatch>,
    /// More files follow after this page.
    pub has_more: bool,
}

/// What one guest sent in one go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestBatch {
    pub id: Uuid,
    /// The name the guest gave. Anybody with the link can give any name.
    pub guest_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// The album the files go to when they are taken in. Missing when it is gone; they then only go to the library.
    pub album: Option<GuestAlbum>,
    /// The note the user gave the link.
    pub link_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestAlbum {
    pub id: Uuid,
    pub name: String,
}

/// How far the server is with a file of a guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum GuestFileState {
    /// It waits for the server to look into it.
    Checking,
    /// It can be looked at and taken in.
    Ready,
    /// It is damaged or not what it claims to be, and can only be refused.
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestFile {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub state: GuestFileState,
    /// As the guest's device calls it.
    pub filename: String,
    pub bytes: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub sent_at: OffsetDateTime,
    /// Set once it was refused.
    #[serde(with = "time::serde::rfc3339::option")]
    pub refused_at: Option<OffsetDateTime>,
    /// When the server deletes it unless the user decides otherwise.
    #[serde(with = "time::serde::rfc3339")]
    pub deleted_at: OffsetDateTime,
    /// These are known once it is `ready`.
    pub kind: Option<AssetKind>,
    /// As displayed, as is `height`.
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    /// The wall-clock time where it was taken, when the file says it.
    #[serde(with = "local_date_time::option")]
    #[schema(value_type = Option<String>)]
    pub taken_at: Option<PrimitiveDateTime>,
    /// In base64.
    pub thumbhash: Option<String>,
    /// What the user has already.
    pub duplicate: Option<GuestDuplicate>,
}

/// A photo or video of the user's that a guest sent as well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestDuplicate {
    pub asset_id: Uuid,
    /// The same file, as opposed to one that looks the same.
    pub exact: bool,
    /// It is in the trash. Taking the same file in brings it back.
    pub trashed: bool,
}

/// Which files of guests to list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum GuestFileFilter {
    #[default]
    Waiting,
    Refused,
}

/// The files a decision is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuestFileIds {
    /// 1 to 500 files.
    #[schema(min_items = 1, max_items = 500)]
    pub file_ids: Vec<Uuid>,
}

/// What became of files that were taken in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestFilesTaken {
    /// The user's photos and videos, in the order of the files. One they had already is named as it is.
    pub asset_ids: Vec<Uuid>,
}

/// Whether links may let guests add photos and videos. The server then opens files of strangers with its media tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GuestAccess {
    pub enabled: bool,
    /// Whether each of these tools is kept to the file it works on, without a network. Not every system can do that.
    pub tools_confined: bool,
}

/// An admin letting guests add photos and videos, or no longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuestAccessUpdate {
    pub enabled: bool,
}

/// An asset as a link shows it: no place, camera, caption, people or file names. Of an edited photo a visitor gets the
/// edited picture alone; that it is one is not told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicAsset {
    pub id: Uuid,
    pub kind: AssetKind,
    /// The wall-clock time where it was taken, such as `2024-05-01T12:34:56.500000000`.
    #[serde(with = "local_date_time::option")]
    #[schema(value_type = Option<String>)]
    pub captured_local: Option<PrimitiveDateTime>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    /// A photo with a motion video, which plays from the video address.
    pub live_photo: bool,
    /// A tiny placeholder of the thumbnail, base64; missing until the thumbnail is made.
    pub thumbhash: Option<String>,
}

/// A part of the assets a link shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicAssetPage {
    pub assets: Vec<PublicAsset>,
    /// More follow after this page.
    pub has_more: bool,
}

/// A [`Change`] of an RFC 3339 time.
mod change_time {
    use serde::{Deserialize, Deserializer, Serializer};
    use time::OffsetDateTime;

    use super::Change;

    pub fn serialize<S: Serializer>(value: &Change<OffsetDateTime>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Change::Set(time) => time::serde::rfc3339::serialize(time, serializer),
            Change::Keep | Change::Remove => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Change<OffsetDateTime>, D::Error> {
        #[derive(Deserialize)]
        struct Wrapped(#[serde(with = "time::serde::rfc3339")] OffsetDateTime);
        Ok(Option::<Wrapped>::deserialize(deserializer)?.map_or(Change::Remove, |Wrapped(time)| Change::Set(time)))
    }
}

/// A wall-clock time without offset in ISO 8601 with nanoseconds, strictly: an offset is an error, not ignored.
mod local_date_time {
    use serde::de::Error as _;
    use serde::ser::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};
    use time::PrimitiveDateTime;
    use time::format_description::BorrowedFormatItem;

    fn format() -> Result<Vec<BorrowedFormatItem<'static>>, time::error::InvalidFormatDescription> {
        time::format_description::parse_borrowed::<2>(
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]",
        )
    }

    pub fn serialize<S: Serializer>(value: &PrimitiveDateTime, serializer: S) -> Result<S::Ok, S::Error> {
        let format = format().map_err(S::Error::custom)?;
        serializer.serialize_str(&value.format(&format).map_err(S::Error::custom)?)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PrimitiveDateTime, D::Error> {
        let text = String::deserialize(deserializer)?;
        PrimitiveDateTime::parse(&text, &format().map_err(D::Error::custom)?).map_err(D::Error::custom)
    }

    pub mod option {
        use serde::{Deserialize, Deserializer, Serializer};
        use time::PrimitiveDateTime;

        #[expect(clippy::ref_option, reason = "serde's `with` passes a reference to the field")]
        pub fn serialize<S: Serializer>(value: &Option<PrimitiveDateTime>, serializer: S) -> Result<S::Ok, S::Error> {
            match value {
                Some(value) => super::serialize(value, serializer),
                None => serializer.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<PrimitiveDateTime>, D::Error> {
            #[derive(Deserialize)]
            struct Wrapped(#[serde(with = "super")] PrimitiveDateTime);
            Ok(Option::<Wrapped>::deserialize(deserializer)?.map(|Wrapped(value)| value))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};
    use uuid::Uuid;

    use super::{
        AlbumLink, AlbumLinkCreate, AlbumLinkUpdate, Capture, CaptureSource, Change, Command, CommandRequest,
        CopyProgress, CopyRequest, FavouriteChange, ImmichSourceCreate, ImmichSourceUpdate, LinkAccess, LinkUnlock,
        OidcProviderCreate, OidcProviderUpdate, PublicAsset, ServerInfo,
    };

    #[test]
    fn a_capture_time_has_no_offset_in_its_local_time() {
        let local = PrimitiveDateTime::new(
            Date::from_calendar_date(2024, Month::May, 1).expect("date"),
            Time::from_hms_milli(12, 34, 56, 500).expect("time"),
        );
        let capture = Capture { local, offset_seconds: None, source: CaptureSource::Local };
        let value = json!({ "local": "2024-05-01T12:34:56.500000000", "offsetSeconds": null, "source": "local" });

        assert_eq!(serde_json::to_value(capture).expect("serialized"), value);
        assert_eq!(serde_json::from_value::<Capture>(value).expect("parsed"), capture);
        for local in [
            "2024-05-01T12:34:56.500000000Z",
            "2024-05-01T12:34:56.500000000+02:00",
            "2024-05-01 12:34:56.500000000",
            "2024-02-30T00:00:00.000000000",
            "2024-05-01T12:34:56",
        ] {
            let parsed =
                serde_json::from_value::<Capture>(json!({ "local": local, "offsetSeconds": 0, "source": "gps" }));
            assert!(parsed.is_err(), "{local}");
        }
    }

    #[test]
    fn immich_api_keys_never_show_up_in_debug_output() {
        let create = ImmichSourceCreate {
            base_url: "nas:2283".to_owned(),
            api_key: "secret-value".to_owned(),
            user_id: uuid::Uuid::nil(),
        };
        let update = ImmichSourceUpdate { base_url: None, api_key: Some("secret-value".to_owned()) };

        for debug in [format!("{create:?}"), format!("{update:?}")] {
            assert!(!debug.contains("secret-value"), "{debug}");
        }
        assert!(format!("{create:?}").contains("nas:2283"));
    }

    #[test]
    fn oidc_client_secrets_never_show_up_in_debug_output() {
        let create = OidcProviderCreate {
            name: "Authentik".to_owned(),
            issuer: "https://auth.example.org/".to_owned(),
            client_id: "elea".to_owned(),
            client_secret: "secret-value".to_owned(),
            enabled: true,
        };
        let update = OidcProviderUpdate {
            name: None,
            client_id: None,
            client_secret: Some("secret-value".to_owned()),
            enabled: None,
        };

        for debug in [format!("{create:?}"), format!("{update:?}")] {
            assert!(!debug.contains("secret-value"), "{debug}");
        }
        assert!(format!("{create:?}").contains("auth.example.org"));
    }

    #[test]
    fn a_command_is_tagged_by_its_type_and_rejects_unknown_fields() {
        let id = uuid::Uuid::from_u128(7);
        let value = json!({ "id": id, "command": { "type": "setFavourite", "assetIds": [id], "favourite": true } });
        let request: CommandRequest = serde_json::from_value(value.clone()).expect("parsed");

        assert_eq!(request.command, Command::SetFavourite(FavouriteChange { asset_ids: vec![id], favourite: true }));
        assert_eq!(serde_json::to_value(&request).expect("serialized"), value);
        for command in [
            json!({ "type": "setFavourite", "assetIds": [id], "favourite": true, "extra": 1 }),
            json!({ "type": "favourite", "assetIds": [id], "favourite": true }),
            json!({ "assetIds": [id], "favourite": true }),
        ] {
            assert!(serde_json::from_value::<CommandRequest>(json!({ "id": id, "command": command })).is_err());
        }
    }

    #[test]
    fn a_link_update_tells_a_field_left_out_from_one_removed() {
        let parse = |value| serde_json::from_value::<AlbumLinkUpdate>(value);

        let kept = parse(json!({})).expect("empty");
        assert_eq!((kept.label, kept.expires_at, kept.password), (Change::Keep, Change::Keep, Change::Keep));
        let removed = parse(json!({ "label": null, "expiresAt": null, "password": null })).expect("nulls");
        assert_eq!(
            (&removed.label, &removed.expires_at, &removed.password),
            (&Change::Remove, &Change::Remove, &Change::Remove)
        );
        let set = parse(json!({ "label": "Grandma", "expiresAt": "2027-01-31T22:59:59Z", "allowDownloads": true }))
            .expect("values");
        assert_eq!(set.label, Change::Set("Grandma".to_owned()));
        assert_eq!(set.expires_at, Change::Set(OffsetDateTime::from_unix_timestamp(1_801_436_399).expect("time")));
        assert_eq!(set.allow_downloads, Some(true));
        assert_eq!(serde_json::to_value(&set).expect("serialized")["expiresAt"], "2027-01-31T22:59:59Z");
        assert_eq!(
            serde_json::to_value(&removed).expect("serialized"),
            json!({ "label": null, "expiresAt": null, "password": null })
        );
        assert_eq!(serde_json::to_value(AlbumLinkUpdate::default()).expect("serialized"), json!({}));
        for invalid in [json!({ "token": "x" }), json!({ "expiresAt": "tomorrow" }), json!({ "label": 1 })] {
            assert!(parse(invalid.clone()).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_server_from_before_the_choice_gives_originals_and_hears_of_none() {
        let link = json!({
            "id": uuid::Uuid::nil(), "label": null, "createdAt": "2027-01-31T22:59:59Z", "expiresAt": null,
            "hasPassword": false, "allowDownloads": true, "access": "view"
        });
        let link: AlbumLink = serde_json::from_value(link).expect("parsed");
        assert!(link.originals);
        let create: AlbumLinkCreate = serde_json::from_value(json!({ "allowDownloads": true })).expect("parsed");
        assert!(!create.originals);
        assert_eq!(serde_json::to_value(&create).expect("serialized").get("originals"), None);
    }

    #[test]
    fn link_passwords_never_show_up_in_debug_output() {
        let create = AlbumLinkCreate {
            label: Some("Grandma".to_owned()),
            expires_at: None,
            password: Some("secret-value".to_owned()),
            allow_downloads: false,
            originals: false,
            accepts_future_photos: false,
            access: LinkAccess::View,
        };
        let update = AlbumLinkUpdate { password: Change::Set("secret-value".to_owned()), ..AlbumLinkUpdate::default() };
        let unlock = LinkUnlock { password: "secret-value".to_owned() };

        for debug in [format!("{create:?}"), format!("{update:?}"), format!("{unlock:?}")] {
            assert!(!debug.contains("secret-value"), "{debug}");
        }
        assert!(format!("{create:?}").contains("Grandma"));
    }

    #[test]
    fn a_server_that_says_nothing_of_editing_knows_what_all_do() {
        let info: ServerInfo =
            serde_json::from_value(json!({ "version": "1", "needsSetup": false, "passkeys": true })).expect("parsed");
        assert_eq!((info.editing, info.linking), (0, 0));
    }

    #[test]
    fn an_order_without_versions_is_what_servers_know_from_before() {
        let id = Uuid::nil();
        let order = CopyRequest {
            asset_ids: vec![id],
            longest_side: Some(2048),
            keep_place: false,
            text: None,
            versions: Vec::new(),
        };
        let written = format!(r#"{{"assetIds":["{id}"],"longestSide":2048,"keepPlace":false,"text":null}}"#);
        assert_eq!(serde_json::to_string(&order).expect("written"), written);

        let progress: CopyProgress =
            serde_json::from_value(json!({ "total": 1, "made": 1, "failed": [] })).expect("parsed");
        assert_eq!(progress.failed_versions, [0; 0]);
    }

    #[test]
    fn a_public_asset_may_lack_a_capture_time() {
        let value = json!({
            "id": uuid::Uuid::nil(), "kind": "image", "capturedLocal": null, "width": null, "height": null,
            "durationMs": null, "livePhoto": false, "thumbhash": null
        });
        let asset: PublicAsset = serde_json::from_value(value.clone()).expect("parsed");

        assert_eq!(asset.captured_local, None);
        assert_eq!(serde_json::to_value(&asset).expect("serialized"), value);
        let mut dated = value;
        dated["capturedLocal"] = json!("2024-05-01T12:34:56.500000000");
        let asset: PublicAsset = serde_json::from_value(dated.clone()).expect("parsed");
        assert_eq!(
            asset.captured_local,
            Some(PrimitiveDateTime::new(
                Date::from_calendar_date(2024, Month::May, 1).expect("date"),
                Time::from_hms_milli(12, 34, 56, 500).expect("time")
            ))
        );
        assert_eq!(serde_json::to_value(&asset).expect("serialized"), dated);
        dated["capturedLocal"] = json!("2024-05-01T12:34:56Z");
        assert!(serde_json::from_value::<PublicAsset>(dated).is_err());
    }
}
