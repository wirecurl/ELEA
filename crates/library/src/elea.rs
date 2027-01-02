//! The client of an Elea server. An install signs in once, with a password or through the browser, and then sends its
//! own device token with every request.

use std::io::Read;
use std::time::Duration;

use elea_protocol::{
    Album, AlbumItemPage, AlbumLink, AlbumLinkCreate, AlbumLinkCreated, AlbumLinkUpdate, AlbumMemberUpdate, AlbumOrder,
    AlbumSharing, AlbumSharingUpdate, AppSignInStart, AppSignInStarted, Asset, AssetCodes, AssetMove, AssetSelection,
    AssetText, BackupReport, BackupReported, CameraSummary, CollectionProgress, CommandResult, ContributionRule,
    ContributionRules, Copies, CopyProgress, DeviceCodeExchange, DeviceCreate, DeviceCreated, DevicePlatform,
    DeviceUse, ErrorBody, GuestFileFilter, GuestFileIds, GuestFilePage, HiddenPage, HidingPreview, LeaveKeep, Library,
    LibraryMember, Me, NoticePage, NoticeSettings, NoticesSeen, PasswordConfirmation, PeopleList, PeopleSuggestions,
    PhotoPerson, PhotoPersons, Place, PlaceSummary, PresetCreate, SearchQuery, SearchResults, SensorLight, ServerInfo,
    SharedLibraryInvitation, SharedLibraryInvitationCreate, SharedLibraryLeave, SharedLibraryName, SubjectKind,
    SubjectMap, TimelineAsset, TimelineScope, TrimHistory, TrimHistoryEntry, UploadCheck, UploadCheckResult,
    UploadChecked,
};
use flate2::read::GzDecoder;
use reqwest::header::{ACCEPT_ENCODING, AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, IF_MATCH, LOCATION, RANGE};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Url, redirect};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::criteria::{CriteriaAnswer, PreviewAnswer};
use crate::edits::Sought;
use crate::map::Tile;
use crate::search::{PhotoSearch, SearchFilters};
use crate::store::ToldTrip;
use sync::SyncedPage;

#[cfg(test)]
mod album_tests;
pub(crate) mod browser;
#[cfg(test)]
mod collection_tests;
#[cfg(test)]
mod content_tests;
pub(crate) mod events;
#[cfg(test)]
mod guest_tests;
#[cfg(test)]
mod hidden_tests;
#[cfg(test)]
mod label_tests;
#[cfg(test)]
mod light_tests;
pub(crate) mod notices;
#[cfg(test)]
mod picture_tests;
#[cfg(test)]
mod pin_tests;
#[cfg(test)]
pub(crate) mod server_tests;
pub(crate) mod sharing;
#[cfg(test)]
mod similar_tests;
#[cfg(test)]
mod subject_tests;
pub(crate) mod sync;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod text_tests;
#[cfg(test)]
mod trim_tests;
#[cfg(test)]
mod trip_tests;
#[cfg(test)]
pub(crate) mod version_tests;

/// The codes of errors that come from the server's answer, as the API names them.
pub(crate) mod code {
    pub const INVALID_CREDENTIALS: &str = "invalid_credentials";
    pub const WRONG_PASSWORD: &str = "wrong_password";
    pub const CONFIRMATION_REQUIRED: &str = "confirmation_required";
    pub const TOO_MANY_ATTEMPTS: &str = "too_many_attempts";
    pub const RESYNC_REQUIRED: &str = "resync_required";
    /// The server is older than what it was asked for.
    pub const NOT_FOUND: &str = "not_found";
    pub const ASSET_NOT_FOUND: &str = "asset_not_found";
    pub const ASSETS_NOT_FOUND: &str = "assets_not_found";
    pub const ASSET_TRASHED: &str = "asset_trashed";
    pub const ASSET_NOT_STACKED: &str = "asset_not_stacked";
    pub const DELETE_FORBIDDEN: &str = "delete_forbidden";
    pub const MOVE_FORBIDDEN: &str = "move_forbidden";
    pub const NOT_A_MEMBER: &str = "not_a_member";
    pub const SHARED_LIBRARY_NOT_FOUND: &str = "shared_library_not_found";
    pub const SHARED_LIBRARY_EXISTS: &str = "shared_library_exists";
    pub const ALREADY_MEMBER: &str = "already_member";
    pub const ALREADY_INVITED: &str = "already_invited";
    pub const USER_NOT_FOUND: &str = "user_not_found";
    pub const LIBRARY_INVITATION_NOT_FOUND: &str = "library_invitation_not_found";
    pub const NOTICE_NOT_FOUND: &str = "notice_not_found";
    pub const DEVICE_NOT_FOUND: &str = "device_not_found";
    pub const PERSON_NOT_FOUND: &str = "person_not_found";
    pub const FACES_NOT_FOUND: &str = "faces_not_found";
    pub const FACE_NOT_FOUND: &str = "face_not_found";
    pub const PICTURE_CHANGED: &str = "picture_changed";
    pub const PLACE_TAKEN: &str = "place_taken";
    pub const TOO_MANY_FACES: &str = "too_many_faces";
    pub const FACE_NOT_DRAWN: &str = "face_not_drawn";
    pub const ANOTHER_LIBRARY: &str = "another_library";
    pub const NOT_A_PHOTO: &str = "not_a_photo";
    pub const INVALID_EDIT: &str = "invalid_edit";
    pub const NOT_READY: &str = "not_ready";
    pub const ORIGINALS_UNAVAILABLE: &str = "originals_unavailable";
    pub const RENDITION_UNAVAILABLE: &str = "rendition_unavailable";
    pub const NOT_TRIMMED: &str = "not_trimmed";
    pub const NOT_A_VIDEO: &str = "not_a_video";
    pub const INVALID_TRIM: &str = "invalid_trim";
    pub const VIDEO_TRIM_NOT_FOUND: &str = "video_trim_not_found";
    pub const PHOTOS_NOT_READY: &str = "photos_not_ready";
    pub const PHOTOS_CHANGED: &str = "photos_changed";
    pub const TOO_MANY_PRESETS: &str = "too_many_presets";
    pub const TOO_MANY_PINS: &str = "too_many_pins";
    pub const VERSION_NOT_FOUND: &str = "version_not_found";
    pub const VERSION_EXISTS: &str = "version_exists";
    pub const TOO_MANY_VERSIONS: &str = "too_many_versions";
    pub const INVALID_VERSION_NAME: &str = "invalid_version_name";
    pub const PLACE_NOT_FOUND: &str = "place_not_found";
    pub const PHOTO_EDIT_NOT_FOUND: &str = "photo_edit_not_found";
    pub const EDIT_NOT_FOUND: &str = "edit_not_found";
    pub const CORRECTION_NOT_FOUND: &str = "correction_not_found";
    pub const INVALID_CAPTURE_TIME: &str = "invalid_capture_time";
    pub const NO_CAPTURE_TIME: &str = "no_capture_time";
    pub const ALBUM_NOT_FOUND: &str = "album_not_found";
    pub const TRIP_NOT_FOUND: &str = "trip_not_found";
    pub const ALBUM_FORBIDDEN: &str = "album_forbidden";
    pub const ALBUM_ENTRY_FORBIDDEN: &str = "album_entry_forbidden";
    pub const ALBUM_CHANGE_NOT_FOUND: &str = "album_change_not_found";
    pub const HIDING_NOT_FOUND: &str = "hiding_not_found";
    pub const SMART_ALBUM: &str = "smart_album";
    pub const ALBUM_MEMBER_NOT_FOUND: &str = "album_member_not_found";
    pub const ALBUM_NOT_SHAREABLE: &str = "album_not_shareable";
    pub const GUEST_FILE_NOT_FOUND: &str = "guest_file_not_found";
    pub const GUEST_FILES_NOT_READY: &str = "guest_files_not_ready";
    pub const LINK_NOT_FOUND: &str = "link_not_found";
    pub const INVALID_LINK_EXPIRY: &str = "invalid_link_expiry";
    pub const FUTURE_PHOTOS_NOT_ACCEPTED: &str = "future_photos_not_accepted";
    pub const CRITERIA_GONE: &str = "criteria_gone";
    pub const ASSET_NOT_IN_ALBUM: &str = "asset_not_in_album";
    pub const DOWNLOADS_NOT_ALLOWED: &str = "downloads_not_allowed";
    pub const INSUFFICIENT_STORAGE: &str = "insufficient_storage";
    pub const COPY_TOO_LARGE: &str = "copy_too_large";
    pub const TOO_MANY_COPIES: &str = "too_many_copies";
    pub const COPY_NOT_FOUND: &str = "copy_not_found";
    pub const TEXT_NOT_DRAWABLE: &str = "text_not_drawable";
    pub const SEARCH_DISABLED: &str = "search_disabled";
    pub const SEARCH_NOT_READY: &str = "search_not_ready";
    pub const SEARCH_UNAVAILABLE: &str = "search_unavailable";
    pub const SUBJECTS_DISABLED: &str = "subjects_disabled";
    pub const MODEL_NOT_READY: &str = "model_not_ready";
    pub const TOO_MANY_SUBJECTS: &str = "too_many_subjects";
    pub const NOT_ENOUGH_MEMORY: &str = "not_enough_memory";
    pub const SUBJECT_FAILED: &str = "subject_failed";
    pub const MAP_NOT_FOUND: &str = "map_not_found";
}

/// Set on an original that is not light, when the player asks for the best it decodes.
pub(crate) const HAS_LIGHT_VERSION: &str = "elea-has-light-version";

/// What a player asks for of a video.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct VideoRequest<'a> {
    /// Only one that starts at once will do.
    pub light: bool,
    /// How much of a trimmed one, as [`VideoExtent::query`](crate::VideoExtent::query) tells.
    pub extent: Option<(&'a str, &'a str)>,
    /// Its `Range` header.
    pub range: Option<&'a str>,
    /// The `ETag` of the file it plays already; another one is refused.
    pub etag: Option<&'a str>,
}

/// Everything that can go wrong when talking to an Elea server.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not reach the server: {0}")]
    Network(#[source] reqwest::Error),
    /// The device token no longer works: the device was signed out or its user disabled.
    #[error("the server signed this device out")]
    SignedOut,
    #[error("the server answered {status} {code}: {message}")]
    Api {
        status: u16,
        code: String,
        message: String,
        /// Those the error is about, when it is about some of the assets a request names.
        asset_ids: Vec<Uuid>,
    },
    #[error("unexpected response from the server: {0}")]
    Malformed(String),
    /// Found when signing in, such as for an address without its port.
    #[error("another kind of server is at this address: {0}")]
    AnotherServer(Box<Error>),
}

impl Error {
    /// Whether retrying the same request later can succeed.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Api { status, .. } => *status >= 500 || *status == 429,
            Self::SignedOut | Self::Malformed(_) | Self::AnotherServer(_) => false,
        }
    }

    /// The API's code of the error, when the server answered with one.
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Api { code, .. } => Some(code),
            _ => None,
        }
    }

    /// The assets the server says are not there, or not for this user, when nothing but them kept it from doing what it
    /// was asked.
    #[must_use]
    pub fn gone(&self) -> &[Uuid] {
        match self {
            Self::Api { code, asset_ids, .. } if code == code::ASSETS_NOT_FOUND => asset_ids,
            _ => &[],
        }
    }

    /// The assets that are gone, in the trash or not ready to have a style fitted to them, when nothing but them kept
    /// the server from doing what it was asked.
    #[must_use]
    pub fn in_the_way(&self) -> &[Uuid] {
        match self {
            Self::Api { code, asset_ids, .. }
                if matches!(code.as_str(), code::ASSETS_NOT_FOUND | code::ASSET_TRASHED | code::PHOTOS_NOT_READY) =>
            {
                asset_ids
            }
            _ => &[],
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

/// What the server knows this install as.
pub(crate) const PLATFORM: DevicePlatform =
    if cfg!(target_os = "ios") { DevicePlatform::Ios } else { DevicePlatform::Linux };
const USER_AGENT: &str = if cfg!(target_os = "ios") {
    concat!("elea-ios/", env!("CARGO_PKG_VERSION"))
} else {
    concat!("elea-desktop/", env!("CARGO_PKG_VERSION"))
};

/// A device token. Never shown in debug output or logs.
#[derive(Clone)]
struct Token(String);

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(…)")
    }
}

/// A connection to one Elea server, signed in with a device token.
#[derive(Debug, Clone)]
pub(crate) struct Client {
    http: reqwest::Client,
    base: Url,
    token: Token,
}

/// Where the user sees an asset, by which the server knows whether they may.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sight {
    Library,
    /// Through this album alone.
    Album(Uuid),
    /// In the area of what they hide.
    Hidden,
}

impl Sight {
    fn path(self, asset: Uuid, name: &str) -> String {
        match self {
            Self::Library => format!("assets/{asset}/{name}"),
            Self::Album(album) => format!("albums/{album}/assets/{asset}/{name}"),
            Self::Hidden => format!("hidden/assets/{asset}/{name}"),
        }
    }
}

impl Client {
    /// `base` comes from [`elea_immich::parse_server_address`], which applies to any server address.
    pub fn new(base: Url, token: &str) -> Result<Self> {
        Ok(Self { http: http(&base)?, base, token: Token(token.to_owned()) })
    }

    /// One that waits for an answer for as long as whoever asks does.
    pub fn patient(&self) -> Result<Self> {
        let http = http_waiting(&self.base, None)?;
        Ok(Self { http, base: self.base.clone(), token: Token(self.token.0.clone()) })
    }

    /// Whether both are signed in as the same device.
    pub fn shares_token(&self, other: &Self) -> bool {
        self.token.0 == other.token.0
    }

    /// What the server at `base` says of itself to anyone.
    pub async fn server_info(base: &Url) -> Result<ServerInfo> {
        let response = http(base)?.get(url(base, "server")).send().await.map_err(Error::Network)?;
        first_answer(response).await
    }

    /// Signs this install in with the user's password; the answer holds the new device's token.
    pub async fn create_device(base: &Url, username: &str, password: &str, device_name: &str) -> Result<DeviceCreated> {
        let body = DeviceCreate {
            username: username.to_owned(),
            password: password.to_owned(),
            device_name: device_name.to_owned(),
            platform: PLATFORM,
        };
        let response = http(base)?.post(url(base, "auth/device")).json(&body).send().await.map_err(Error::Network)?;
        first_answer(response).await
    }

    /// Starts a sign-in through the browser; the answer names the page to open there.
    pub async fn start_app_sign_in(base: &Url, body: &AppSignInStart) -> Result<AppSignInStarted> {
        let response =
            http(base)?.post(url(base, "auth/app-sign-ins")).json(body).send().await.map_err(Error::Network)?;
        first_answer(response).await
    }

    /// Trades the code the browser brought, and the verifier its challenge came from, for a device token.
    pub async fn create_device_from_code(base: &Url, code: &str, verifier: &str) -> Result<DeviceCreated> {
        let body = DeviceCodeExchange { code: code.to_owned(), code_verifier: verifier.to_owned() };
        let response =
            http(base)?.post(url(base, "auth/device/code")).json(&body).send().await.map_err(Error::Network)?;
        json(check(response).await?).await
    }

    pub async fn me(&self) -> Result<Me> {
        json(self.send(self.request(Method::GET, "me")).await?).await
    }

    pub async fn server(&self) -> Result<ServerInfo> {
        json(self.send(self.request(Method::GET, "server")).await?).await
    }

    /// Signs the device out for good: its token stops working.
    pub async fn revoke_device(&self, id: Uuid) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("devices/{id}"))).await.map(drop)
    }

    /// One page of what changed after `after`, the cursor of the page before; from the start without one.
    pub async fn sync(&self, after: Option<&str>, limit: u32) -> Result<SyncedPage> {
        let mut query = vec![("limit", limit.to_string())];
        if let Some(after) = after {
            query.push(("after", after.to_owned()));
        }
        // Not the `gzip` of reqwest, a feature that would have every client of the workspace unpack what it fetches.
        let request = self.request(Method::GET, "sync").query(&query).header(ACCEPT_ENCODING, "gzip");
        let response = self.send(request).await?;
        let is_packed = response.headers().get(CONTENT_ENCODING).is_some_and(|encoding| encoding == "gzip");
        let bytes = response.bytes().await.map_err(Error::Network)?;
        let page = if is_packed {
            unpacked(&bytes).and_then(|json| Ok(SyncedPage::read(&json)?))
        } else {
            SyncedPage::read(&bytes).map_err(Into::into)
        };
        page.map_err(|error| Error::Malformed(error.to_string()))
    }

    /// The stream of change events; see [`events`].
    pub async fn events(&self) -> Result<Response> {
        // The stream stays open for minutes; the server's keep-alive comments come well within the read timeout.
        self.send(self.request(Method::GET, "events").header(reqwest::header::ACCEPT, "text/event-stream")).await
    }

    /// Sends a [`CommandRequest`](elea_protocol::CommandRequest), or the JSON of one.
    pub async fn command(&self, request: &impl Serialize) -> Result<CommandResult> {
        json(self.send(self.request(Method::POST, "commands").json(request)).await?).await
    }

    /// Moves all the assets or, when it refuses one, none.
    pub async fn move_assets(&self, assets: &AssetMove) -> Result<()> {
        self.send(self.request(Method::POST, "assets/move").json(assets)).await.map(drop)
    }

    /// A page of the user's notices, newest first.
    pub async fn notices(&self, offset: u32, limit: u32) -> Result<NoticePage> {
        let query = [("offset", offset), ("limit", limit)];
        json(self.send(self.request(Method::GET, "me/notices").query(&query)).await?).await
    }

    pub async fn mark_notices_seen(&self, ids: &[Uuid]) -> Result<()> {
        let body = NoticesSeen { notice_ids: ids.to_vec() };
        self.send(self.request(Method::POST, "me/notices/seen").json(&body)).await.map(drop)
    }

    pub async fn notice_settings(&self) -> Result<NoticeSettings> {
        json(self.send(self.request(Method::GET, "me/notice-settings")).await?).await
    }

    /// Says whether a device of the user is still used for backups.
    pub async fn set_device_use(&self, id: Uuid, used: DeviceUse) -> Result<()> {
        self.send(self.request(Method::PUT, &format!("devices/{id}/use")).json(&used)).await.map(drop)
    }

    /// Answers with the settings now in force.
    pub async fn set_notice_settings(&self, settings: NoticeSettings) -> Result<NoticeSettings> {
        json(self.send(self.request(Method::PUT, "me/notice-settings").json(&settings)).await?).await
    }

    /// The users of the server.
    pub async fn users(&self) -> Result<Vec<LibraryMember>> {
        json(self.send(self.request(Method::GET, "users")).await?).await
    }

    /// The libraries the user is in.
    pub async fn libraries(&self) -> Result<Vec<Library>> {
        json(self.send(self.request(Method::GET, "libraries")).await?).await
    }

    pub async fn create_shared_library(&self, name: &str) -> Result<()> {
        let body = SharedLibraryName { name: name.to_owned() };
        self.send(self.request(Method::POST, "libraries/shared").json(&body)).await.map(drop)
    }

    pub async fn rename_shared_library(&self, name: &str) -> Result<()> {
        let body = SharedLibraryName { name: name.to_owned() };
        self.send(self.request(Method::PATCH, "libraries/shared").json(&body)).await.map(drop)
    }

    /// Those the user received and, for a member, all that wait for an answer.
    pub async fn shared_library_invitations(&self) -> Result<Vec<SharedLibraryInvitation>> {
        json(self.send(self.request(Method::GET, "libraries/shared/invitations")).await?).await
    }

    pub async fn invite(&self, user_id: Uuid) -> Result<()> {
        let body = SharedLibraryInvitationCreate { user_id };
        self.send(self.request(Method::POST, "libraries/shared/invitations").json(&body)).await.map(drop)
    }

    pub async fn answer_invitation(&self, id: Uuid, accept: bool) -> Result<()> {
        let answer = if accept { "accept" } else { "decline" };
        let path = format!("libraries/shared/invitations/{id}/{answer}");
        self.send(self.request(Method::POST, &path)).await.map(drop)
    }

    pub async fn leave_shared_library(&self, keep: LeaveKeep) -> Result<()> {
        let body = SharedLibraryLeave { keep };
        self.send(self.request(Method::POST, "libraries/shared/leave").json(&body)).await.map(drop)
    }

    pub async fn contribution_rules(&self) -> Result<Vec<ContributionRule>> {
        let answer: ContributionRules =
            json(self.send(self.request(Method::GET, "me/contribution-rules")).await?).await?;
        Ok(answer.rules)
    }

    /// Replaces them all.
    pub async fn set_contribution_rules(&self, rules: Vec<ContributionRule>) -> Result<()> {
        let body = ContributionRules { rules };
        self.send(self.request(Method::PUT, "me/contribution-rules").json(&body)).await.map(drop)
    }

    /// A photo and those of the same subject taken around it, in the order they were taken.
    pub async fn nearby(&self, id: Uuid) -> Result<Vec<TimelineAsset>> {
        json(self.send(self.request(Method::GET, &format!("assets/{id}/nearby"))).await?).await
    }

    /// The results of a search from the one at `offset` on, the best first.
    pub async fn search(&self, search: &PhotoSearch, offset: u32, limit: u32) -> Result<SearchResults> {
        let SearchFilters {
            library,
            archived,
            favorites,
            kind,
            place,
            people,
            from,
            to,
            collection,
            rating,
            unrated,
            keywords,
            keywords_match,
        } = search.filters.clone();
        let body = SearchQuery {
            text: search.text.clone(),
            scope: library.into(),
            kind,
            favourites: favorites,
            archived,
            place,
            people,
            from,
            to,
            collection,
            rating,
            unrated,
            keywords,
            keywords_match,
            offset: (offset > 0).then_some(offset),
            limit: Some(limit),
        };
        json(self.send(self.request(Method::POST, "search").json(&body)).await?).await
    }

    /// Whether the server knows collections, and with them tells of each asset what it is besides its kind.
    pub async fn tells_collections(&self) -> Result<bool> {
        let request = self.request(Method::GET, "collections").query(&[("scope", TimelineScope::All)]);
        // Read, as a network that wants a sign-in first says something, too.
        Ok(json_unless_missing::<Vec<IgnoredAny>>(self.send(request).await).await?.is_some())
    }

    /// How far the server is with recognising what the photos in `scope` show; none from one that does not.
    pub async fn collection_progress(&self, scope: TimelineScope) -> Result<Option<CollectionProgress>> {
        let request = self.request(Method::GET, "collections/progress").query(&[("scope", scope)]);
        json_unless_missing(self.send(request).await).await
    }

    /// The people of the libraries in `scope`, and whether the server looks for more.
    pub async fn people(&self, scope: TimelineScope) -> Result<PeopleList> {
        json(self.send(self.request(Method::GET, "people").query(&[("scope", scope)])).await?).await
    }

    /// What the server is not sure about.
    pub async fn people_suggestions(&self, scope: TimelineScope) -> Result<PeopleSuggestions> {
        json(self.send(self.request(Method::GET, "people/suggestions").query(&[("scope", scope)])).await?).await
    }

    /// Up to 20 places whose names begin with `name`, the best match first.
    pub async fn find_places(&self, name: &str) -> Result<Vec<Place>> {
        json(self.send(self.request(Method::GET, "places/search").query(&[("name", name)])).await?).await
    }

    pub async fn asset(&self, id: Uuid) -> Result<Asset> {
        let response = self.send(self.request(Method::GET, &format!("assets/{id}"))).await?;
        read(response, sync::without_unreadable).await
    }

    /// The text in a photo with the words of the search text `find` marked, where it lies in the server's picture or in
    /// the file, which are one without an edit.
    pub async fn text(&self, id: Uuid, find: &str, of_file: bool) -> Result<AssetText> {
        let mut request = self.request(Method::GET, &format!("assets/{id}/text"));
        if !find.is_empty() {
            request = request.query(&[("find", find)]);
        }
        if of_file {
            request = request.query(&[("original", true)]);
        }
        json(self.send(request).await?).await
    }

    /// The QR codes in a photo, where they lie in the server's picture or in the file. Empty from a server that reads
    /// none.
    pub async fn codes(&self, id: Uuid, of_file: bool) -> Result<AssetCodes> {
        let mut request = self.request(Method::GET, &format!("assets/{id}/codes"));
        if of_file {
            request = request.query(&[("original", true)]);
        }
        let codes = json_unless_missing(self.send(request).await).await?;
        Ok(codes.unwrap_or(AssetCodes { codes: Vec::new() }))
    }

    /// The thumbnail (512 pixels) or the preview (2048 pixels) of an asset, as JPEG; with `unedited` as its file is.
    pub async fn rendition(&self, id: Uuid, preview: bool, unedited: bool) -> Result<Vec<u8>> {
        let name = if preview { "preview" } else { "thumbnail" };
        let mut request = self.request(Method::GET, &format!("assets/{id}/{name}"));
        if unedited {
            request = request.query(&[("unedited", true)]);
        }
        let response = self.send(request).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The preview of a photo without its edit in Display P3, which the server draws edits from; `None` when sRGB has all
    /// its colours. An older server finds nothing. The file is named so that no cache on the way takes one for another.
    pub async fn wide_preview(&self, asset: Uuid, resource: Uuid) -> Result<Option<Vec<u8>>> {
        let request = self.request(Method::GET, &format!("assets/{asset}/unedited/preview")).query(&[("v", resource)]);
        let response = self.send(request).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        Ok(Some(response.bytes().await.map_err(Error::Network)?.to_vec()))
    }

    /// What the server says of the light on the sensor behind a photo with a RAW.
    pub async fn sensor_light(&self, asset: Uuid) -> Result<SensorLight> {
        json(self.send(self.request(Method::GET, &format!("assets/{asset}/sensor-light"))).await?).await
    }

    /// The picture of that light, as large as that of [`Self::wide_preview`] and named in the same way.
    pub async fn sensor_light_picture(&self, asset: Uuid, resource: Uuid) -> Result<Vec<u8>> {
        let request =
            self.request(Method::GET, &format!("assets/{asset}/sensor-light/picture")).query(&[("v", resource)]);
        Ok(self.send(request).await?.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// Has the server look for the subject of a photo or for its sky and returns the name of the map; `None` when there is
    /// none to tell. The server may say nothing for minutes, which only a [`patient`](Self::patient) client waits for.
    pub async fn find_subject(&self, asset: Uuid, sought: Sought) -> Result<Option<String>> {
        let request = self.request(Method::POST, &format!("assets/{asset}/subject"));
        let request = match sought {
            Sought::Subject => request,
            Sought::Sky => request.query(&[("kind", SubjectKind::Sky)]),
        };
        json(self.send(request).await?).await.map(|SubjectMap { map }| map)
    }

    /// Has the server tell the persons in a photo apart, which takes as long.
    pub async fn find_persons(&self, asset: Uuid) -> Result<Vec<PhotoPerson>> {
        let request = self.request(Method::POST, &format!("assets/{asset}/persons"));
        json(self.send(request).await?).await.map(|PhotoPersons { persons, .. }| persons)
    }

    /// The map of a subject as PNG.
    pub async fn subject_map(&self, asset: Uuid, map: &str) -> Result<Vec<u8>> {
        let response = self.send(self.request(Method::GET, &format!("assets/{asset}/subject/{map}"))).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// Every edit a photo ever had, as they are sent, since a later version may have added to them.
    pub async fn edits(&self, id: Uuid) -> Result<Vec<Value>> {
        #[derive(Deserialize)]
        struct History {
            entries: Vec<Value>,
        }
        let history: History = json(self.send(self.request(Method::GET, &format!("assets/{id}/edits"))).await?).await?;
        Ok(history.entries)
    }

    /// Every trim a video ever had, the oldest first.
    pub async fn trims(&self, id: Uuid) -> Result<Vec<TrimHistoryEntry>> {
        let request = self.request(Method::GET, &format!("assets/{id}/trims"));
        let history: TrimHistory = json(self.send(request).await?).await?;
        Ok(history.entries)
    }

    /// The part that a trimmed video shows, once the server has made it.
    pub async fn trimmed(&self, id: Uuid) -> Result<Response> {
        self.send(self.request(Method::GET, &format!("assets/{id}/trimmed"))).await
    }

    /// Has copies to pass on made; the answer names them.
    pub(crate) async fn order_copies(&self, order: &crate::copies::Sent) -> Result<Uuid> {
        let copies: Copies = json(self.send(self.request(Method::POST, "copies").json(order)).await?).await?;
        Ok(copies.id)
    }

    /// How far copies are. The server gives them up once nobody asks for 2 minutes.
    pub async fn copies(&self, id: Uuid) -> Result<CopyProgress> {
        json(self.send(self.request(Method::GET, &format!("copies/{id}"))).await?).await
    }

    /// The copy of one asset, or of the version of it at this place of the order.
    pub async fn copy(&self, id: Uuid, asset: Uuid, version: Option<u32>) -> Result<Response> {
        let version = version.map(|version| ("version", version));
        self.send(self.request(Method::GET, &format!("copies/{id}/files/{asset}")).query(version.as_slice())).await
    }

    pub async fn forget_copies(&self, id: Uuid) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("copies/{id}"))).await.map(drop)
    }

    /// The table of an imported look.
    pub async fn look(&self, sha256: &str) -> Result<Vec<u8>> {
        let response = self.send(self.request(Method::GET, &format!("luts/{sha256}"))).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The user's presets as they are sent, since a later version may have added to them.
    pub async fn presets(&self) -> Result<Vec<Value>> {
        json(self.send(self.request(Method::GET, "presets")).await?).await
    }

    pub async fn create_preset(&self, preset: &PresetCreate) -> Result<()> {
        self.send(self.request(Method::POST, "presets").json(preset)).await.map(drop)
    }

    /// A face cut out of its photo, as JPEG.
    pub async fn face(&self, id: Uuid) -> Result<Vec<u8>> {
        let response = self.send(self.request(Method::GET, &format!("faces/{id}/thumbnail"))).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// A file of an asset as it was uploaded.
    pub async fn original(&self, asset: Uuid, resource: Uuid) -> Result<Response> {
        self.send(self.request(Method::GET, &format!("assets/{asset}/resources/{resource}/original"))).await
    }

    /// All of such a file.
    pub async fn file(&self, asset: Uuid, resource: Uuid) -> Result<Vec<u8>> {
        let response = self.original(asset, resource).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// A photo without its edit as an upright JPEG in full size, for a file that cannot be read here. That is named so
    /// that no cache on the way takes one for another; the server ignores it.
    pub async fn unedited(&self, asset: Uuid, resource: Uuid) -> Result<Vec<u8>> {
        let request = self.request(Method::GET, &format!("assets/{asset}/unedited")).query(&[("v", resource)]);
        Ok(self.send(request).await?.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The user's albums and those shared with them.
    pub async fn albums(&self) -> Result<Vec<Album>> {
        json(self.send(self.request(Method::GET, "albums")).await?).await
    }

    /// What the user pinned to the top of their collections, as it is sent, since a later version may know more to pin;
    /// `None` from a server that knows no pins.
    pub async fn pins(&self) -> Result<Option<Vec<Value>>> {
        json_unless_missing(self.send(self.request(Method::GET, "pins")).await).await
    }

    /// The user's trips in both libraries, hidden ones too, the latest first; `None` from a server that finds none.
    pub async fn trips(&self) -> Result<Option<Vec<ToldTrip>>> {
        let request = self.request(Method::GET, "trips").query(&[("scope", TimelineScope::All)]);
        json_unless_missing(self.send(request).await).await
    }

    /// Whom an album is shared with.
    pub async fn album_sharing(&self, id: Uuid) -> Result<AlbumSharing> {
        json(self.send(self.request(Method::GET, &format!("albums/{id}/sharing"))).await?).await
    }

    pub async fn set_album_sharing(&self, id: Uuid, sharing: AlbumSharingUpdate) -> Result<()> {
        self.send(self.request(Method::PUT, &format!("albums/{id}/sharing")).json(&sharing)).await.map(drop)
    }

    /// Shares an album of the user's with somebody, or changes what they may do.
    pub async fn put_album_member(&self, id: Uuid, user: Uuid, member: AlbumMemberUpdate) -> Result<()> {
        self.send(self.request(Method::PUT, &format!("albums/{id}/members/{user}")).json(&member)).await.map(drop)
    }

    /// Ends sharing an album with somebody, or has the user leave one of somebody else.
    pub async fn remove_album_member(&self, id: Uuid, user: Uuid) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("albums/{id}/members/{user}"))).await.map(drop)
    }

    /// The criteria of a smart album of the user's.
    pub async fn album_criteria(&self, id: Uuid) -> Result<CriteriaAnswer> {
        json(self.send(self.request(Method::GET, &format!("albums/{id}/criteria"))).await?).await
    }

    /// Whether the criteria of a smart album of the user's leave something out, so that others may not see it.
    pub async fn album_leaves_out(&self, id: Uuid) -> Result<bool> {
        self.album_criteria(id).await.map(|criteria| criteria.leaves_out())
    }

    /// The links to an album of the user's, the newest first.
    pub async fn album_links(&self, id: Uuid) -> Result<Vec<AlbumLink>> {
        json(self.send(self.request(Method::GET, &format!("albums/{id}/links"))).await?).await
    }

    pub async fn create_album_link(&self, id: Uuid, link: &AlbumLinkCreate) -> Result<AlbumLinkCreated> {
        json(self.send(self.request(Method::POST, &format!("albums/{id}/links")).json(link)).await?).await
    }

    pub async fn update_album_link(&self, id: Uuid, link: Uuid, update: &AlbumLinkUpdate) -> Result<()> {
        let request = self.request(Method::PATCH, &format!("albums/{id}/links/{link}"));
        self.send(request.json(update)).await.map(drop)
    }

    pub async fn revoke_album_link(&self, id: Uuid, link: Uuid) -> Result<()> {
        self.send(self.request(Method::DELETE, &format!("albums/{id}/links/{link}"))).await.map(drop)
    }

    /// Whether an admin lets guests add photos through links.
    pub async fn guests_may_add(&self) -> Result<bool> {
        #[derive(Deserialize)]
        struct Guests {
            enabled: bool,
        }
        let request = self.request(Method::GET, "guest-files").query(&[("limit", 1)]);
        json::<Guests>(self.send(request).await?).await.map(|guests| guests.enabled)
    }

    /// A page of what guests sent, by batch, the latest batch first.
    pub async fn guest_files(&self, show: GuestFileFilter, offset: u32, limit: u32) -> Result<GuestFilePage> {
        let request = self.request(Method::GET, "guest-files").query(&[("show", show)]);
        json(self.send(request.query(&[("offset", offset), ("limit", limit)])).await?).await
    }

    /// Does what the API calls `action` to at most 500 files of guests, to all of them or none.
    pub async fn decide_guest_files(&self, action: &str, ids: &[Uuid]) -> Result<()> {
        let body = GuestFileIds { file_ids: ids.to_vec() };
        self.send(self.request(Method::POST, &format!("guest-files/{action}")).json(&body)).await.map(drop)
    }

    /// The JPEG the server made of a file of a guest.
    pub async fn guest_picture(&self, id: Uuid, preview: bool) -> Result<Vec<u8>> {
        let name = if preview { "preview" } else { "thumbnail" };
        let response = self.send(self.request(Method::GET, &format!("guest-files/{id}/{name}"))).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// Where a link opens, for a server that does not know the address people reach it at.
    pub fn album_link_url(&self, token: &str) -> String {
        let mut url = self.base.clone();
        url.set_path(&format!("{}s/{token}", self.base.path()));
        url.into()
    }

    /// What an album with these criteria would show.
    pub async fn preview_album(&self, rule: &Map<String, Value>) -> Result<PreviewAnswer> {
        let request = self.request(Method::POST, "albums/preview").json(&serde_json::json!({ "rule": rule }));
        json(self.send(request).await?).await
    }

    /// The cameras of what the user sees in their libraries, the one with the most first.
    pub async fn cameras(&self) -> Result<Vec<CameraSummary>> {
        json(self.send(self.request(Method::GET, "cameras").query(&[("scope", "all")])).await?).await
    }

    /// The places of what the user sees in their libraries, the one with the most first.
    pub async fn places(&self) -> Result<Vec<PlaceSummary>> {
        json(self.send(self.request(Method::GET, "places").query(&[("scope", "all")])).await?).await
    }

    /// A page of what an album shows the user.
    pub async fn album_items(&self, id: Uuid, order: AlbumOrder, offset: u32, limit: u32) -> Result<AlbumItemPage> {
        let request = self.request(Method::GET, &format!("albums/{id}/assets"));
        let request = request.query(&[("order", order)]).query(&[("offset", offset), ("limit", limit)]);
        json(self.send(request).await?).await
    }

    /// Like [`Client::rendition`], of what is in none of the user's libraries as they see them.
    pub async fn rendition_in(&self, sight: Sight, id: Uuid, preview: bool) -> Result<Vec<u8>> {
        let name = if preview { "preview" } else { "thumbnail" };
        let response = self.send(self.request(Method::GET, &sight.path(id, name))).await?;
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// The file of what is in none of the user's libraries as they see them, as far as the album allows downloads.
    pub async fn original_in(&self, sight: Sight, id: Uuid) -> Result<Response> {
        self.send(self.request(Method::GET, &sight.path(id, "original"))).await
    }

    /// Confirms who the user is with their password.
    pub async fn confirm(&self, confirmation: &PasswordConfirmation) -> Result<()> {
        self.send(self.request(Method::POST, "me/confirmation").json(confirmation)).await.map(drop)
    }

    /// What hiding at most [`MAX_COMMAND_ASSETS`](elea_protocol::MAX_COMMAND_ASSETS) assets comes to.
    pub async fn hiding_preview(&self, ids: &[Uuid]) -> Result<HidingPreview> {
        let body = AssetSelection { asset_ids: ids.to_vec() };
        json(self.send(self.request(Method::POST, "hidden/preview").json(&body)).await?).await
    }

    /// A page of what the user hides, the newest first, while its area is open.
    pub async fn hidden_assets(&self, offset: u32, limit: u32) -> Result<HiddenPage> {
        let request = self.request(Method::GET, "hidden/assets").query(&[("offset", offset), ("limit", limit)]);
        json(self.send(request).await?).await
    }

    /// Does what the API calls `action` to hidden assets.
    pub async fn change_hidden(&self, action: &str, ids: &[Uuid]) -> Result<()> {
        let body = AssetSelection { asset_ids: ids.to_vec() };
        self.send(self.request(Method::POST, &format!("hidden/assets/{action}")).json(&body)).await.map(drop)
    }

    pub async fn close_hidden(&self) -> Result<()> {
        self.send(self.request(Method::DELETE, "hidden/open")).await.map(drop)
    }

    /// The video an asset plays, in a form the player decodes: `codecs` lists them as the API names them. Answers
    /// `202 Accepted` while the server makes its light version.
    pub async fn video(
        &self,
        id: Uuid,
        sight: Sight,
        codecs: &str,
        VideoRequest { light, extent, range, etag }: VideoRequest<'_>,
    ) -> Result<Response> {
        let mut request = self.request(Method::GET, &sight.path(id, "video")).query(&[("codecs", codecs)]);
        if light {
            request = request.query(&[("quality", "light")]);
        }
        if let Some(extent) = extent {
            request = request.query(&[extent]);
        }
        for (name, value) in [(RANGE, range), (IF_MATCH, etag)] {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        self.send(request).await
    }

    /// A tile of the map, as PNG.
    pub async fn map_tile(&self, Tile { style, z, x, y }: Tile) -> Result<Vec<u8>> {
        let request = self.request(Method::GET, &format!("map/tiles/{z}/{x}/{y}")).query(&style.query());
        let response = self.send(request).await?;
        // Such as the page of a network that wants a sign-in first, which must not be kept as a tile.
        if response.headers().get(CONTENT_TYPE).is_none_or(|kind| kind != "image/png") {
            return Err(Error::Malformed("not a tile of the map".to_owned()));
        }
        Ok(response.bytes().await.map_err(Error::Network)?.to_vec())
    }

    /// Which of these files the server has, in the same order.
    pub async fn check_uploads(&self, check: &UploadCheck) -> Result<Vec<UploadCheckResult>> {
        let answer = self.send(self.request(Method::POST, "uploads/check").json(check)).await?;
        let UploadChecked { items } = json(answer).await?;
        if items.len() != check.items.len() {
            return Err(Error::Malformed(format!("{} answers to {} files", items.len(), check.items.len())));
        }
        Ok(items)
    }

    /// Begins an upload of `length` bytes that can be interrupted; `facts` are the headers that describe the file.
    pub async fn create_upload(&self, facts: Vec<(&'static str, String)>, length: u64) -> Result<Uuid> {
        let request = self.request(Method::POST, "uploads").header("upload-complete", "?0");
        let request = facts
            .into_iter()
            .fold(request.header("upload-length", length), |request, (name, value)| request.header(name, value));
        let answer = self.send(request).await?;
        header(&answer, LOCATION.as_str())
            .and_then(|location| Uuid::parse_str(location.rsplit('/').next()?).ok())
            .ok_or_else(|| Error::Malformed("an upload without its address".to_owned()))
    }

    /// How much of an upload arrived, or `None` when the server does not know it any more.
    pub async fn upload_offset(&self, id: Uuid) -> Result<Option<u64>> {
        match self.send(self.request(Method::HEAD, &format!("uploads/{id}"))).await {
            Ok(answer) => header(&answer, "upload-offset")
                .and_then(|offset| offset.parse().ok())
                .map(Some)
                .ok_or_else(|| Error::Malformed("an upload without its offset".to_owned())),
            Err(Error::Api { status: 404, .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Tells how far the backup of this device is.
    pub async fn report_backup(&self, report: &BackupReport) -> Result<BackupReported> {
        json(self.send(self.request(Method::PUT, "devices/current/backup").json(report)).await?).await
    }

    /// The address of `path`, for a request that something else sends.
    pub fn address(&self, path: &str) -> String {
        url(&self.base, path).into()
    }

    /// What such a request says in its `Authorization` header.
    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.token.0)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, url(&self.base, path)).header(AUTHORIZATION, self.bearer())
    }

    async fn send(&self, request: RequestBuilder) -> Result<Response> {
        check(request.send().await.map_err(Error::Network)?).await
    }
}

fn http(base: &Url) -> Result<reqwest::Client> {
    http_waiting(base, Some(Duration::from_secs(60)))
}

/// Waits so long for the next part of an answer.
fn http_waiting(base: &Url, for_more: Option<Duration>) -> Result<reqwest::Client> {
    let origin = base.origin();
    // The token travels in a header, so a redirect to another origin must not be followed.
    let redirects = redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 5 || attempt.url().origin() != origin {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    let builder =
        reqwest::Client::builder().user_agent(USER_AGENT).connect_timeout(Duration::from_secs(10)).redirect(redirects);
    let builder = match for_more {
        Some(for_more) => builder.read_timeout(for_more),
        None => builder,
    };
    builder.build().map_err(Error::Network)
}

fn url(base: &Url, path: &str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("{}api/{path}", base.path()));
    url
}

fn header<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response.headers().get(name)?.to_str().ok()
}

async fn check(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let text = response.text().await.unwrap_or_default();
    let body = serde_json::from_str::<ErrorBody>(&text).ok();
    if status == StatusCode::UNAUTHORIZED && body.as_ref().is_some_and(|body| body.error == "unauthenticated") {
        return Err(Error::SignedOut);
    }
    let (code, message, asset_ids) = match body {
        Some(body) => (body.error, body.message, body.asset_ids),
        None => (String::new(), text.chars().take(200).collect(), Vec::new()),
    };
    Err(Error::Api { status: status.as_u16(), code, message, asset_ids })
}

/// The answer to a sign-in, the first request to an address, where any server may be.
async fn first_answer<T: DeserializeOwned>(response: Response) -> Result<T> {
    let answer = match check(response).await {
        Ok(response) => json(response).await,
        Err(error) => Err(error),
    };
    answer.map_err(|error| match &error {
        Error::Malformed(_) => Error::AnotherServer(Box::new(error)),
        // Every address a sign-in uses is there on an Elea server, and its errors have a code.
        Error::Api { status, code, .. }
            if !error.is_transient() && (matches!(status, 404 | 405) || code.is_empty()) =>
        {
            Error::AnotherServer(Box::new(error))
        }
        _ => error,
    })
}

/// What an older server does not know is none.
async fn json_unless_missing<T: DeserializeOwned>(answer: Result<Response>) -> Result<Option<T>> {
    match answer {
        Ok(response) => json(response).await.map(Some),
        Err(Error::Api { status: 404, .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

fn unpacked(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut unpacked = Vec::new();
    GzDecoder::new(bytes).read_to_end(&mut unpacked)?;
    Ok(unpacked)
}

async fn json<T: DeserializeOwned>(response: Response) -> Result<T> {
    read(response, |bytes| serde_json::from_slice(bytes)).await
}

async fn read<T>(response: Response, of: impl Fn(&[u8]) -> serde_json::Result<T>) -> Result<T> {
    let path = response.url().path().to_owned();
    let bytes = response.bytes().await.map_err(Error::Network)?;
    of(&bytes).map_err(|error| Error::Malformed(format!("{path}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorKind;

    #[test]
    fn paths_go_below_the_api_of_the_server_address() {
        let base = elea_immich::parse_server_address("https://photos.example/elea/").expect("address");
        assert_eq!(url(&base, "sync").as_str(), "https://photos.example/elea/api/sync");
        let root = elea_immich::parse_server_address("http://localhost:8470").expect("address");
        assert_eq!(url(&root, "assets/x/video").as_str(), "http://localhost:8470/api/assets/x/video");
    }

    #[test]
    fn links_open_below_the_server_address() {
        let link = |base: &str| {
            let base = elea_immich::parse_server_address(base).expect("address");
            Client::new(base, "secret").expect("client").album_link_url("token")
        };
        assert_eq!(link("https://photos.example/elea/"), "https://photos.example/elea/s/token");
        assert_eq!(link("http://localhost:8470"), "http://localhost:8470/s/token");
    }

    #[tokio::test]
    async fn signing_in_tells_another_server_from_a_refusal() {
        use wiremock::{Mock, MockServer, ResponseTemplate, matchers::any};
        let page = || ResponseTemplate::new(200).set_body_string("<html>Router</html>");
        let coded = |status, code: &str| {
            ResponseTemplate::new(status).set_body_json(serde_json::json!({ "error": code, "message": "x" }))
        };
        for (answer, kind) in [
            (page(), ErrorKind::AnotherServer),
            (ResponseTemplate::new(404), ErrorKind::AnotherServer),
            (ResponseTemplate::new(403).set_body_string("Forbidden"), ErrorKind::AnotherServer),
            // Immich.
            (coded(404, "Not Found"), ErrorKind::AnotherServer),
            (coded(401, code::INVALID_CREDENTIALS), ErrorKind::InvalidCredentials),
            // The proxy before a server that is being restarted.
            (ResponseTemplate::new(502).set_body_string("Bad Gateway"), ErrorKind::Offline),
        ] {
            let server = MockServer::start().await;
            Mock::given(any()).respond_with(answer).mount(&server).await;
            let base = elea_immich::parse_server_address(&server.uri()).expect("address");
            let start = AppSignInStart {
                redirect_uri: "http://127.0.0.1:1".into(),
                state: "state".into(),
                code_challenge: "challenge".into(),
                device_name: "test".into(),
                platform: PLATFORM,
            };
            let info = Client::server_info(&base).await.expect_err("no server");
            let password = Client::create_device(&base, "anna", "x", "test").await.expect_err("no sign-in");
            let browser = Client::start_app_sign_in(&base, &start).await.expect_err("no sign-in");
            assert_eq!(crate::Error::from(info).kind(), kind);
            assert_eq!(crate::Error::from(password).kind(), kind);
            assert_eq!(crate::Error::from(browser).kind(), kind);
        }
    }

    #[tokio::test]
    async fn reads_a_page_of_the_sync_packed_or_not() {
        use std::io::Write;
        use wiremock::{
            Mock, MockServer, ResponseTemplate,
            matchers::{header, path},
        };
        let page = serde_json::json!({
            "users": [], "libraries": [], "stacks": [], "assets": [], "albums": [], "albumAssets": [], "people": [],
            "faces": [], "tombstones": [], "cursor": "after this", "hasMore": false, "trashDays": 30,
        })
        .to_string();
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(page.as_bytes()).expect("packed");
        let packed = encoder.finish().expect("packed");
        let gzip =
            |body: &[u8]| ResponseTemplate::new(200).insert_header("content-encoding", "gzip").set_body_bytes(body);
        for (answer, is_read) in [
            (gzip(&packed), true),
            (ResponseTemplate::new(200).set_body_string(page.clone()), true),
            (gzip(&packed[..packed.len() / 2]), false),
            (gzip(page.as_bytes()), false),
        ] {
            let server = MockServer::start().await;
            let asked = Mock::given(path("/api/sync")).and(header("accept-encoding", "gzip"));
            asked.respond_with(answer).expect(1).mount(&server).await;
            let base = elea_immich::parse_server_address(&server.uri()).expect("address");
            let synced = Client::new(base, "secret").expect("client").sync(None, 500).await;
            match synced {
                Ok(page) => assert!(is_read && page.rows.cursor == "after this"),
                Err(error) => assert!(!is_read && matches!(error, Error::Malformed(_)), "{error}"),
            }
        }
    }

    #[test]
    fn the_token_never_shows_in_debug_output() {
        let base = elea_immich::parse_server_address("https://photos.example").expect("address");
        let client = Client::new(base, "secret-token").expect("client");
        assert!(!format!("{client:?}").contains("secret-token"));
    }

    #[test]
    fn only_network_trouble_and_overload_are_worth_a_retry() {
        let api = |status: u16, code: &str| Error::Api {
            status,
            code: code.to_owned(),
            message: String::new(),
            asset_ids: Vec::new(),
        };
        assert!(api(503, "").is_transient());
        assert!(api(429, code::TOO_MANY_ATTEMPTS).is_transient());
        assert!(!api(409, code::ASSET_TRASHED).is_transient());
        assert!(!api(410, code::RESYNC_REQUIRED).is_transient());
        assert!(!Error::SignedOut.is_transient());
        assert_eq!(api(409, code::ASSET_TRASHED).code(), Some(code::ASSET_TRASHED));
        assert_eq!(Error::SignedOut.code(), None);
    }
}
