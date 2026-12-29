//! What an export holds of photos and videos as the library shows them. The picture of an edit is a copy that also says
//! when, where and with what the photo was taken: other programs sort by that. Those the server keeps say nothing of
//! it, since they go out through album links as well. The part of a trimmed video is what a download of it holds, with
//! the offset from UTC.

use std::fs;
use std::io;
use std::path::Path;

use elea_media::{Error as MediaError, Facts, Media, VideoFacts};
use jiff::tz::Offset;
use rusqlite::Connection;
use uuid::Uuid;

use super::{Asset, Made, size_of};
use crate::db;
use crate::db::edits::Rendering;
use crate::db::trims::{Download, cut};
use crate::derived::Derived;
use crate::storage::{Sha256, Storage};

/// A copy of the picture of an edit, or of the part of a trimmed video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Picture {
    pub sha256: Sha256,
    pub size: u64,
    /// Time, place and camera could not be written into it.
    pub is_bare: bool,
}

fn facts(asset: &Asset) -> Facts<'_> {
    Facts {
        taken: asset.capture.as_ref().map(|capture| (capture.local, capture.offset)),
        position: asset.location,
        camera: asset.camera.as_ref(),
        credit: None,
    }
}

/// Copies what the library shows of the asset instead of its original to `to`. `None` when it was not made or is gone.
/// Blocks, on a thread that may.
pub(super) fn copy(
    media: &Media,
    storage: &Storage,
    derived: &Derived,
    asset: &Asset,
    to: &Path,
) -> io::Result<Option<Picture>> {
    match asset.made() {
        Some(Made::Picture(drawn)) => copy_picture(media, derived, asset, drawn, to),
        Some(Made::Part(part)) => copy_part(media, storage, derived, asset.id, part, to),
        None => Ok(None),
    }
}

fn copy_picture(
    media: &Media,
    derived: &Derived,
    asset: &Asset,
    drawn: &Rendering,
    to: &Path,
) -> io::Result<Option<Picture>> {
    let copied = match fs::copy(derived.edited_path(asset.id, drawn.id, None), to) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        copied => copied?,
    };
    if copied != drawn.size {
        fs::remove_file(to)?;
        return Ok(None);
    }
    let written = tokio::runtime::Handle::current().block_on(media.write_facts(to, &facts(asset)));
    if let Err(error) = &written {
        tracing::warn!(asset = %asset.id, %error, "an edited picture goes out without time, place and camera");
    }
    let Some(size) = size_of(to)? else { return Err(io::ErrorKind::NotFound.into()) };
    Ok(Some(Picture { sha256: Storage::hash_file(to)?, size, is_bare: written.is_err() }))
}

fn copy_part(
    media: &Media,
    storage: &Storage,
    derived: &Derived,
    asset: Uuid,
    part: &Download,
    to: &Path,
) -> io::Result<Option<Picture>> {
    let original = storage.original_path(part.rendering.source);
    let facts = VideoFacts { recorded: part.recorded(), position: None };
    let copy = async {
        if part.rendering.copy.is_some() {
            let probe = media.probe(&original, None).await?;
            match media.copy_video(&original, &probe, Some(cut(part.rendering.trim)), facts, to).await {
                Ok(Some(_)) => return Ok(()),
                Ok(None) => {}
                Err(error) => tracing::warn!(%asset, %error, "a trimmed video goes out in the size it plays in"),
            }
        }
        media.copy_light_video(&derived.trimmed_path(asset, part.rendering.id, None), facts, to).await
    };
    if let Err(error) = tokio::runtime::Handle::current().block_on(copy) {
        let MediaError::Io(error) = error else {
            tracing::warn!(%asset, %error, "a trimmed video goes out without the part it shows");
            return Ok(None);
        };
        return if error.kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(error) };
    }
    let Some(size) = size_of(to)? else { return Err(io::ErrorKind::NotFound.into()) };
    Ok(Some(Picture { sha256: Storage::hash_file(to)?, size, is_bare: false }))
}

/// Stands for all that a copy is made of, so that a rerun knows whether it would become another one.
pub(super) fn recipe(asset: &Asset) -> io::Result<Option<String>> {
    let drawn = match asset.made() {
        Some(Made::Picture(drawn)) => drawn,
        Some(Made::Part(part)) => {
            let recorded =
                part.recorded().map(|recorded| (recorded.local.to_string(), recorded.offset.map(Offset::seconds)));
            let text = serde_json::to_vec(&(part.rendering.id, part.rendering.copy.is_some(), recorded))?;
            return Ok(Some(Sha256::of(&text).to_string()));
        }
        None => return Ok(None),
    };
    let Facts { taken, position, camera, credit: _ } = facts(asset);
    let taken = taken.map(|(local, offset)| (local.to_string(), offset));
    let text = serde_json::to_vec(&(drawn.sha256.to_string(), taken, position, camera))?;
    Ok(Some(Sha256::of(&text).to_string()))
}

/// About how much the pictures of the edits in `library` and the parts of its trimmed videos take.
pub(super) fn total_size(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    let pictures = conn.query_row(
        "SELECT coalesce(sum(e.size), 0) FROM edits e JOIN assets a ON a.id = e.asset_id \
         WHERE a.library_id = ?1 AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL AND e.state = 'ready'",
        [library.to_string()],
        |row| db::unsigned(0, row.get(0)?),
    )?;
    Ok(pictures.saturating_add(db::trims::total_size(conn, library)?))
}
