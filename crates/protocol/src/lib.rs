//! Types of the Elea HTTP API, shared by the server and its Rust clients.
//!
//! Bodies are JSON with camelCase fields, ids are UUIDv7 strings and times RFC 3339 in UTC. The server generates the OpenAPI document from these types;
//! a copy is checked in as `openapi.json` beside this crate's manifest.

use std::fmt;

use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use utoipa::ToSchema;
use uuid::Uuid;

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
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub version: String,
    /// No account exists yet, so the first admin still has to be invited (`elea-server invite-admin`).
    pub needs_setup: bool,
}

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

/// What an invitation link grants, shown before it is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InvitationInfo {
    /// The account will be an admin.
    pub admin: bool,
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
}

/// Changing the signed-in user's password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PasswordChange {
    pub current_password: String,
    /// 10 to 1024 bytes.
    pub new_password: String,
}

impl fmt::Debug for PasswordChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PasswordChange").finish_non_exhaustive()
    }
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
    /// Whether the database is snapshotted every night.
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
