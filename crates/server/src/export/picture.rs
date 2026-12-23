//! The pictures of edits in an export, each a copy that also says when, where and with what the photo was taken: other
//! programs sort by that. Those the server keeps say nothing of it, since they go out through album links as well.

use std::fs;
use std::io;
use std::path::Path;

use elea_media::{Facts, Media};
use rusqlite::Connection;
use uuid::Uuid;

use super::{Asset, size_of};
use crate::db;
use crate::derived::Derived;
use crate::storage::{Sha256, Storage};

/// A copy of the picture of an edit.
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
    }
}

/// Copies the picture of the asset's edit to `to`. `None` when it was not drawn or is gone. Blocks, on a thread that
/// may.
pub(super) fn copy(media: &Media, derived: &Derived, asset: &Asset, to: &Path) -> io::Result<Option<Picture>> {
    let Some(drawn) = asset.drawn() else { return Ok(None) };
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

/// Stands for all that a copy is made of, so that a rerun knows whether it would become another one.
pub(super) fn recipe(asset: &Asset) -> io::Result<Option<String>> {
    let Some(drawn) = asset.drawn() else { return Ok(None) };
    let Facts { taken, position, camera } = facts(asset);
    let taken = taken.map(|(local, offset)| (local.to_string(), offset));
    let text = serde_json::to_vec(&(drawn.sha256.to_string(), taken, position, camera))?;
    Ok(Some(Sha256::of(&text).to_string()))
}

/// How much the pictures of the edits in `library` take.
pub(super) fn total_size(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT coalesce(sum(e.size), 0) FROM edits e JOIN assets a ON a.id = e.asset_id \
         WHERE a.library_id = ?1 AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL AND e.state = 'ready'",
        [library.to_string()],
        |row| db::unsigned(0, row.get(0)?),
    )
}
