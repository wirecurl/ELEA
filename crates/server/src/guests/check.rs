//! Looks into the files of guests, one at a time and with confined tools, so that the owner sees what they are and
//! nothing that the tools choke on gets any further.

use elea_media::{MediaKind, Metadata, RawProcess, Rendered, Renditions};
use rusqlite::Connection;
use uuid::Uuid;

use super::sniff;
use crate::db;
use crate::db::guests::{Look, Unchecked};
use crate::derived::Rendition;
use crate::duplicates::{Candidate, Moment, Shot, TIMED_DISTANCE, colours};
use crate::error::Error;
use crate::ingest;
use crate::jobs::{self, Job, JobError, Priority};
use crate::state::AppState;
use crate::storage::{Sha256, Storage};

const TYPES: [&str; 11] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "image/avif",
    "video/mp4",
    "video/quicktime",
    "video/x-m4v",
    "video/3gpp",
    "video/3gpp2",
];
/// More than the sensors of phones have, whose photos reach 200 million.
const MOST_PIXELS: u64 = 210_000_000;
/// The database keeps the metadata, which a photo can hold a lot of.
const MOST_METADATA: usize = 256 * 1024;

/// Why a file could not be looked into.
enum Failure {
    /// The file is at fault.
    File(String),
    /// The server is, so another run may do better.
    Server(JobError),
}

impl<E: std::error::Error + Send + Sync + 'static> From<E> for Failure {
    fn from(error: E) -> Self {
        Self::Server(error.into())
    }
}

/// The failure of a tool: one that ran and gave up, or did not come to an end, did so over the file.
fn tool(error: elea_media::Error) -> Failure {
    use elea_media::Error::{Failed, NoVideoStream, Output, Timeout, Unreadable, Unsupported};
    match error {
        Failed { .. } | Output { .. } | Timeout { .. } | Unreadable { .. } | Unsupported { .. } | NoVideoStream => {
            Failure::File(error.to_string())
        }
        error => Failure::Server(error.into()),
    }
}

/// Looks into the next file, and queues itself again while more wait.
pub async fn run(state: &AppState) -> Result<(), JobError> {
    let Some(Unchecked { file, user, given_up }) =
        state.store().write(|tx| Ok::<_, Error>(db::guests::next_unchecked(tx)?)).await?
    else {
        return Ok(());
    };
    let look = if given_up {
        None
    } else {
        // What is wrong only because a share went away is not the fault of the file.
        match state.storage().reach().using(look(state, file, user)).await {
            Ok(look) => Some(look),
            Err(Failure::File(reason)) => {
                tracing::info!(%file, reason, "a guest's file cannot be read");
                None
            }
            Err(Failure::Server(error)) => return Err(error),
        }
    };
    let now = db::now();
    let (found, more) = state
        .change(move |tx| {
            let found = db::guests::record_look(tx, file, look.as_ref(), now)?;
            let more = db::guests::any_unchecked(tx)?;
            if more {
                jobs::enqueue(tx, &Job::CheckGuestFiles, Priority::Backlog)?;
            }
            Ok((found, more))
        })
        .await?;
    if !found {
        // It was deleted meanwhile, with what was made of it until then.
        super::remove(state, &[file]).await;
    }
    if more {
        state.jobs_queued();
    }
    Ok(())
}

async fn look(state: &AppState, file: Uuid, user: Uuid) -> Result<Look, Failure> {
    let path = state.storage().guest_path(file);
    let sniffed = sniff::file(&path).await?;
    let metadata = state.strangers_media().read(&path).await.map_err(tool)?;
    let parsed = &metadata.parsed;
    if sniffed != Some(parsed.kind) || parsed.camera_raw || !TYPES.contains(&parsed.mime_type.as_str()) {
        return Err(Failure::File(format!("{} is not what it began as", parsed.mime_type)));
    }
    let pixels = parsed.width.zip(parsed.height).map(|(width, height)| u64::from(width) * u64::from(height));
    if pixels.is_none_or(|pixels| pixels > MOST_PIXELS) {
        return Err(Failure::File("it has no size or too large a one".to_owned()));
    }
    let raw = serde_json::to_string(&metadata.raw)?;
    if raw.len() > MOST_METADATA {
        return Err(Failure::File("its metadata is too large".to_owned()));
    }
    let hashed = path.clone();
    let sha256 = tokio::task::spawn_blocking(move || Storage::hash_file(&hashed)).await??;
    let rendered = render(state, file, &metadata).await?;
    let own = candidate(file, sha256, &metadata, &rendered);
    let similar = state.store().read(move |conn| similar(conn, user, &own)).await?;
    let Metadata { parsed, .. } = metadata;
    Ok(Look {
        kind: parsed.kind,
        sha256,
        metadata: raw,
        mime_type: parsed.mime_type,
        width: parsed.width,
        height: parsed.height,
        duration_ms: parsed
            .video
            .and_then(|video| video.duration)
            .and_then(|duration| i64::try_from(duration.as_millis()).ok()),
        captured_local: parsed.capture_time.and_then(ingest::capture).map(|capture| capture.local),
        thumbhash: rendered.thumbhash,
        similar,
    })
}

async fn render(state: &AppState, file: Uuid, metadata: &Metadata) -> Result<Rendered, Failure> {
    let (media, path) = (state.strangers_media(), state.storage().guest_path(file));
    tokio::fs::create_dir_all(state.derived().guest_dir(file)).await?;
    let thumbnail = state.derived().guest_path(file, Rendition::Thumbnail);
    let preview = state.derived().guest_path(file, Rendition::Preview);
    let out = Renditions { thumbnail: &thumbnail, preview: &preview };
    match metadata.parsed.kind {
        MediaKind::Image => media.render_image(&path, metadata, RawProcess::Plain, out).await,
        MediaKind::Video => match media.probe(&path, None).await {
            Ok(probe) => media.render_video(&path, &probe, out).await,
            Err(error) => Err(error),
        },
    }
    .map_err(tool)
}

/// The file as the finder of duplicates compares photos and videos.
fn candidate(file: Uuid, sha256: Sha256, metadata: &Metadata, rendered: &Rendered) -> Candidate {
    let parsed = &metadata.parsed;
    let camera = match (&parsed.serial_number, &parsed.make, &parsed.model) {
        (Some(serial), ..) => Some(serial.clone()),
        (None, Some(make), Some(model)) => Some(format!("{make} {model}")),
        (None, None, model) => model.clone(),
        (None, Some(_), None) => None,
    };
    Candidate {
        id: file,
        kind: parsed.kind,
        phash: rendered.perceptual_hash,
        width: parsed.width,
        height: parsed.height,
        duration_ms: parsed
            .video
            .as_ref()
            .and_then(|video| video.duration)
            .and_then(|duration| u64::try_from(duration.as_millis()).ok()),
        moment: parsed.capture_time.and_then(ingest::capture).and_then(|capture| {
            Some(Moment { local: capture.local, nanos: u32::try_from(capture.nanos).ok()?, offset: capture.offset })
        }),
        burst_id: parsed.burst_id.clone(),
        stack_id: None,
        primary_sha256: sha256.to_string(),
        shot: Shot {
            camera,
            image_number: parsed.image_number.clone(),
            image_unique_id: parsed.image_unique_id.clone(),
            content_id: parsed.live_photo_id.clone(),
        },
        colours: colours(&rendered.thumbhash),
    }
}

/// A photo or video of `user`'s own that shows the same.
fn similar(conn: &Connection, user: Uuid, own: &Candidate) -> Result<Option<Uuid>, Error> {
    let nearby: Vec<Uuid> = db::duplicates::hashes(conn, db::libraries::personal(conn, user)?)?
        .into_iter()
        .filter(|(_, kind, phash)| *kind == own.kind && phash.distance(own.phash) <= TIMED_DISTANCE)
        .map(|(id, ..)| id)
        .collect();
    Ok(db::duplicates::closest(conn, own, &nearby)?)
}
