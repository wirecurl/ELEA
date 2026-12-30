//! The one way files enter the library: plain and resumable uploads, the Immich import and the desktop all end here.
//!
//! [`ingest`] stores the bytes once, reads the metadata and then, in one write transaction, finds the asset the file
//! belongs to or creates one (see [`place`] for the order of the checks).

use elea_media::{CaptureTimeSource, Labels, MediaKind, Metadata, Sidecar};
use elea_protocol::{LibraryKind, ResourceRole};
use jiff::tz::Offset;
use rusqlite::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::captions;
use crate::db;
use crate::db::keys::{Key, KeyKind};
use crate::db::resources::{Capture, CaptureSource, MediaFacts, ResourceFacts};
use crate::db::sidecars::Said;
use crate::error::Error;
use crate::jobs::Priority;
use crate::state::AppState;
use crate::storage::StagedFile;

mod place;
#[cfg(test)]
mod tests;

/// Who is adding the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uploader {
    pub user: Uuid,
    /// The app install it comes from; needed for a device's local id.
    pub device: Option<Uuid>,
}

/// What the client says about the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFacts {
    pub role: ResourceRole,
    /// A path is cut to its last component; control characters are dropped.
    pub original_filename: Option<String>,
    pub created_at: Option<OffsetDateTime>,
    /// The asset's id on the uploading device, such as a `PHAsset` local identifier.
    pub device_local_id: Option<String>,
    /// The iCloud identifier, the same on all of the user's Apple devices.
    pub cloud_id: Option<String>,
    pub immich: Option<ImmichKey>,
    /// Whether the device reports that its camera took the photo.
    pub camera_photo: Option<bool>,
    /// Where a new asset goes; the contribution rules decide when the client does not say.
    pub library: Option<LibraryKind>,
}

/// An asset's id on an Immich server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImmichKey {
    /// The import source, which names the Immich account and the user it imports for; it must be the uploader's.
    pub source: Uuid,
    pub id: String,
}

/// What happened to the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It is the first file of a new asset.
    Created,
    /// It was added to an existing asset.
    Extended,
    /// An asset the uploader sees has these bytes already; nothing was added.
    AlreadyPresent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ingested {
    pub asset: Uuid,
    pub outcome: Outcome,
    pub told: Told,
}

/// What a sidecar told that was news.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Told {
    /// The asset has other stars, keywords or another caption since.
    pub news: bool,
    /// The caption is only the beginning of the one in the file.
    pub caption_cut: bool,
}

/// The largest `.xmp` file the server takes, in bytes. exiftool reads the whole of it into memory.
pub const MAX_SIDECAR: u64 = 8 * 1024 * 1024;
/// The longest key the server keeps, in bytes.
const MAX_KEY: usize = 512;
/// The longest original filename the server keeps, in bytes.
const MAX_FILENAME: usize = 255;

/// Adds a staged file to the uploader's library. Thumbnails are queued at `priority`.
pub async fn ingest(
    state: &AppState,
    staged: StagedFile,
    uploader: Uploader,
    facts: ClientFacts,
    priority: Priority,
) -> Result<Ingested, Error> {
    ingest_into(state, staged, uploader, facts, None, priority, |_, _| Ok(())).await
}

/// Like [`ingest`], but adds the file to the asset `to` when one is given, which the caller found to be the
/// uploader's to change. `record` writes more in the transaction that places the file.
pub async fn ingest_into<F>(
    state: &AppState,
    staged: StagedFile,
    uploader: Uploader,
    facts: ClientFacts,
    to: Option<Uuid>,
    priority: Priority,
    record: F,
) -> Result<Ingested, Error>
where
    F: FnOnce(&Connection, Ingested) -> Result<(), Error> + Send + 'static,
{
    let work = add(state, staged, uploader, facts, to, priority, record);
    // What a tool says about a file that went away with its share is no answer.
    state.storage().reach().using(work).await
}

async fn add<F>(
    state: &AppState,
    staged: StagedFile,
    uploader: Uploader,
    facts: ClientFacts,
    to: Option<Uuid>,
    priority: Priority,
    record: F,
) -> Result<Ingested, Error>
where
    F: FnOnce(&Connection, Ingested) -> Result<(), Error> + Send + 'static,
{
    let keys = keys(uploader, &facts)?;
    if let Some(immich) = &facts.immich {
        let source = immich.source;
        let owner = state.store().read(move |conn| Ok::<_, Error>(db::immich::owner(conn, source)?)).await?;
        if owner != Some(uploader.user) {
            return Err(Error::bad_request("invalid_asset_key", "an Immich id needs an import source of the uploader"));
        }
    }
    let original_filename = facts.original_filename.as_deref().and_then(filename);
    let (mut sidecar, mut caption_cut) = (None, false);
    let media = if is_media(facts.role) {
        let metadata = state.media().read(staged.path()).await.map_err(unsupported)?;
        let media = media_facts(state, &staged, metadata, original_filename.as_deref()).await?;
        if expected_kind(facts.role) != Some(media.kind) {
            return Err(Error::bad_request("role_mismatch", "the file's kind does not fit its resource role"));
        }
        Some(media)
    } else {
        if facts.role == ResourceRole::Sidecar {
            let said = state.media().read_sidecar(staged.path()).await.map_err(unsupported)?;
            let (said, is_cut) = said_beside(said, facts.created_at.map(OffsetDateTime::unix_timestamp));
            (sidecar, caption_cut) = (Some(said), is_cut);
        }
        None
    };
    let resource = ResourceFacts {
        role: facts.role,
        original_filename,
        client_created_at: facts.created_at.map(OffsetDateTime::unix_timestamp),
        camera_report: facts.camera_photo,
        media,
        sidecar,
    };
    let arriving =
        Arriving { uploader, resource, caption_cut, to, keys, library: facts.library, guest_name: None, priority };
    store(state, staged, arriving, record).await
}

/// What a sidecar says, as it is stored, and whether that has only the beginning of its caption. `modified_at` stands in
/// for the time it does not name. One that claims to come from the future would never be outdone, so it counts as new.
fn said_beside(sidecar: Sidecar, modified_at: Option<i64>) -> (Said, bool) {
    let now = db::now();
    let caption = sidecar.caption.as_deref().map(captions::fitting);
    let (caption, caption_cut) = caption.filter(|(caption, _)| !caption.is_empty()).unzip();
    let said = Said {
        written_at: sidecar.written_at.or(modified_at).map_or(now, |written_at| written_at.min(now)),
        rating: sidecar.rating,
        keywords: sidecar.keywords,
        caption,
    };
    (said, caption_cut.unwrap_or_default())
}

/// The answer to a file that is not what its role says.
fn unsupported(error: elea_media::Error) -> Error {
    match error {
        elea_media::Error::Unsupported { .. } | elea_media::Error::Unreadable { .. } | elea_media::Error::NotXmp => {
            Error::client(axum::http::StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media", error.to_string())
        }
        error => Error::internal(error),
    }
}

/// What a guest sent and the server has looked into before.
#[derive(Debug, Clone)]
pub struct FromGuest {
    pub guest_name: String,
    pub filename: String,
    pub modified_at: Option<i64>,
    pub metadata: Metadata,
}

/// Adds a photo or video of a guest to the personal library of `user`, who decided to take it in. It stays on its own:
/// what its metadata claims to belong to is not looked at, or a stranger could put something into a photo of the
/// user's, or in front of one.
pub async fn ingest_from_guest<F>(
    state: &AppState,
    staged: StagedFile,
    user: Uuid,
    sent: FromGuest,
    record: F,
) -> Result<Ingested, Error>
where
    F: FnOnce(&Connection, Ingested) -> Result<(), Error> + Send + 'static,
{
    let original_filename = filename(&sent.filename);
    let look = media_facts(state, &staged, sent.metadata, original_filename.as_deref());
    let facts = state.storage().reach().using(look).await?;
    let media = MediaFacts { burst_id: None, ..facts };
    let arriving = Arriving {
        uploader: Uploader { user, device: None },
        resource: ResourceFacts {
            role: match media.kind {
                MediaKind::Image => ResourceRole::Photo,
                MediaKind::Video => ResourceRole::Video,
            },
            original_filename,
            client_created_at: sent.modified_at,
            camera_report: None,
            media: Some(media),
            sidecar: None,
        },
        caption_cut: false,
        to: None,
        keys: Vec::new(),
        library: Some(LibraryKind::Personal),
        guest_name: Some(sent.guest_name),
        priority: Priority::Upload,
    };
    state.storage().reach().using(store(state, staged, arriving, record)).await
}

/// A file with all that is known about it.
struct Arriving {
    uploader: Uploader,
    resource: ResourceFacts,
    /// Whether it is a sidecar whose caption is too long to be taken whole.
    caption_cut: bool,
    to: Option<Uuid>,
    keys: Vec<Key>,
    library: Option<LibraryKind>,
    guest_name: Option<String>,
    priority: Priority,
}

/// Puts the bytes into their place and the file into the library.
async fn store<F>(state: &AppState, staged: StagedFile, arriving: Arriving, record: F) -> Result<Ingested, Error>
where
    F: FnOnce(&Connection, Ingested) -> Result<(), Error> + Send + 'static,
{
    let Arriving { uploader, resource, caption_cut, to, keys, library, guest_name, priority } = arriving;
    // Nothing removes the original again before the database knows it.
    let kept = state.storage().keep_all().await;
    let placed = state.storage().place(staged).await.map_err(Error::internal)?;
    let now = db::now();
    let incoming = place::Incoming {
        uploader,
        sha256: placed.sha256,
        size: placed.size,
        resource,
        caption_cut,
        to,
        keys,
        library,
        guest_name,
        priority,
        now,
    };
    // The guard comes back once this is written, which goes on without anybody who waits for it.
    let (ingested, derive_queued, _kept) = state
        .change(move |tx| {
            let placement = place::place(tx, &incoming)?;
            let ingested = Ingested { asset: placement.asset, outcome: placement.outcome, told: placement.told };
            record(tx, ingested)?;
            Ok((ingested, placement.derive_queued, kept))
        })
        .await?;
    if derive_queued {
        state.jobs_queued();
    }
    Ok(ingested)
}

/// Checks what the client says, with the errors [`ingest`] would give, before any bytes are taken.
pub fn check_facts(uploader: Uploader, facts: &ClientFacts) -> Result<(), Error> {
    keys(uploader, facts).map(drop)
}

/// The keys the client gave, checked.
fn keys(uploader: Uploader, facts: &ClientFacts) -> Result<Vec<Key>, Error> {
    let mut keys = Vec::new();
    if let Some(local_id) = &facts.device_local_id {
        let device = uploader.device.ok_or_else(|| {
            Error::bad_request("invalid_asset_key", "a device's local id needs the device it comes from")
        })?;
        keys.push(Key { kind: KeyKind::DeviceLocal, scope: device.to_string(), value: key(local_id)? });
    }
    if let Some(cloud_id) = &facts.cloud_id {
        keys.push(Key { kind: KeyKind::Cloud, scope: uploader.user.to_string(), value: key(cloud_id)? });
    }
    if let Some(immich) = &facts.immich {
        keys.push(Key { kind: KeyKind::Immich, scope: immich.source.to_string(), value: key(&immich.id)? });
    }
    Ok(keys)
}

/// Checks a key's value: 1 to 512 bytes without control characters.
pub fn key(value: &str) -> Result<String, Error> {
    if (1..=MAX_KEY).contains(&value.len()) && !value.chars().any(char::is_control) {
        Ok(value.to_owned())
    } else {
        Err(Error::bad_request("invalid_asset_key", "a key has 1 to 512 bytes and no control characters"))
    }
}

/// The last path component without control characters, cut to [`MAX_FILENAME`] bytes; `None` when nothing is left.
pub fn filename(value: &str) -> Option<String> {
    let name = value.rsplit(['/', '\\']).next().unwrap_or(value);
    let mut kept = String::new();
    for c in name.chars().filter(|c| !c.is_control()) {
        if kept.len() + c.len_utf8() > MAX_FILENAME {
            break;
        }
        kept.push(c);
    }
    let kept = kept.trim();
    (!kept.is_empty() && kept != "." && kept != "..").then(|| kept.to_owned())
}

/// Whether files of this role are images or videos whose metadata is read.
fn is_media(role: ResourceRole) -> bool {
    expected_kind(role).is_some()
}

fn expected_kind(role: ResourceRole) -> Option<elea_media::MediaKind> {
    use elea_media::MediaKind::{Image, Video};
    match role {
        ResourceRole::Photo
        | ResourceRole::AlternatePhoto
        | ResourceRole::FullSizePhoto
        | ResourceRole::AdjustmentBasePhoto
        | ResourceRole::PhotoProxy => Some(Image),
        ResourceRole::Video
        | ResourceRole::FullSizeVideo
        | ResourceRole::PairedVideo
        | ResourceRole::FullSizePairedVideo
        | ResourceRole::AdjustmentBaseVideo
        | ResourceRole::AdjustmentBasePairedVideo => Some(Video),
        ResourceRole::Audio | ResourceRole::AdjustmentData | ResourceRole::Sidecar => None,
    }
}

/// What the metadata and the file itself say about a photo or video of this name.
async fn media_facts(
    state: &AppState,
    staged: &StagedFile,
    metadata: Metadata,
    filename: Option<&str>,
) -> Result<MediaFacts, Error> {
    let Metadata { raw, parsed } = metadata;
    let clip = state.media().find_clip(staged.path(), &raw).await.map_err(Error::internal)?;
    let traits = state.media().traits(staged.path(), &raw, filename).await.map_err(Error::internal)?;
    let duration_ms = parsed
        .video
        .as_ref()
        .and_then(|video| video.duration)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX));
    Ok(MediaFacts {
        metadata: serde_json::to_string(&raw).map_err(Error::internal)?,
        kind: parsed.kind,
        width: parsed.width,
        height: parsed.height,
        duration_ms,
        capture: parsed.capture_time.and_then(capture),
        camera_make: parsed.make,
        camera_model: parsed.model,
        camera_serial: parsed.serial_number,
        image_number: parsed.image_number,
        image_unique_id: parsed.image_unique_id,
        content_id: parsed.live_photo_id,
        burst_id: parsed.burst_id,
        camera_raw: parsed.camera_raw,
        mime_type: parsed.mime_type,
        clip,
        traits,
        labels: Labels::of(&raw),
    })
}

pub fn capture(time: elea_media::CaptureTime) -> Option<Capture> {
    let local = Offset::UTC.to_timestamp(time.local).ok()?.as_second();
    Some(Capture {
        local,
        nanos: time.local.subsec_nanosecond(),
        offset: time.offset.map(Offset::seconds),
        source: match time.source {
            CaptureTimeSource::Offset => CaptureSource::Offset,
            CaptureTimeSource::Gps => CaptureSource::Gps,
            CaptureTimeSource::Local => CaptureSource::Local,
        },
    })
}
