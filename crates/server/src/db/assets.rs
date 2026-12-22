use std::collections::BTreeSet;

use elea_media::MediaKind;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{next_seq, uuid};
use crate::storage::Sha256;

/// Creates an empty asset; [`refresh`] fills it from its resources.
pub fn create(
    conn: &Connection,
    library: Uuid,
    contributor: Uuid,
    kind: MediaKind,
    now: i64,
) -> rusqlite::Result<Uuid> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
        (
            id.to_string(),
            library.to_string(),
            contributor.to_string(),
            super::resources::kind_name(kind),
            now,
            next_seq(conn)?,
        ),
    )?;
    Ok(id)
}

/// Where an asset's burst stack is, before and after [`refresh`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refreshed {
    pub library: Uuid,
    pub old_burst: Option<String>,
    pub new_burst: Option<String>,
    /// The asset has its primary resource.
    pub visible: bool,
}

/// Picks the asset's primary resource and takes the asset's fields from it, or from its first media resource while
/// the primary one is missing.
///
/// The primary resource is the asset's photo, else its video; among several, a processed photo before a RAW, then
/// the earliest. Without a capture time in the metadata, the client's creation time stands in, marked `client`.
pub fn refresh(conn: &Connection, asset: Uuid) -> rusqlite::Result<Refreshed> {
    let id = asset.to_string();
    let (library, old_burst): (Uuid, Option<String>) =
        conn.query_row("SELECT library_id, burst_id FROM assets WHERE id = ?1", [&id], |row| {
            Ok((uuid(row, 0)?, row.get(1)?))
        })?;
    let primary: Option<String> = conn
        .query_row(
            "SELECT id FROM resources WHERE asset_id = ?1 AND role IN ('photo', 'video') \
             ORDER BY role = 'photo' DESC, camera_raw, id LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .optional()?;
    let source: Option<String> = match &primary {
        Some(primary) => Some(primary.clone()),
        None => conn
            .query_row("SELECT id FROM resources WHERE asset_id = ?1 ORDER BY kind IS NULL, id LIMIT 1", [&id], |row| {
                row.get(0)
            })
            .optional()?,
    };
    conn.execute(
        "UPDATE assets SET primary_resource_id = ?2, kind = coalesce(s.kind, assets.kind), \
         captured_local = coalesce(s.captured_local, s.client_created_at), \
         captured_nanos = CASE WHEN s.captured_local IS NOT NULL THEN s.captured_nanos \
           WHEN s.client_created_at IS NOT NULL THEN 0 END, \
         captured_offset = CASE WHEN s.captured_local IS NOT NULL THEN s.captured_offset \
           WHEN s.client_created_at IS NOT NULL THEN 0 END, \
         capture_source = CASE WHEN s.captured_local IS NOT NULL THEN s.capture_source \
           WHEN s.client_created_at IS NOT NULL THEN 'client' END, \
         width = s.width, height = s.height, duration_ms = s.duration_ms, burst_id = s.burst_id, \
         camera_photo = coalesce(s.camera_report, s.camera_make IS NOT NULL OR s.camera_model IS NOT NULL), \
         seq = ?4 \
         FROM (SELECT * FROM resources WHERE id = ?3) AS s WHERE assets.id = ?1",
        (&id, &primary, &source, next_seq(conn)?),
    )?;
    let new_burst = conn.query_row("SELECT burst_id FROM assets WHERE id = ?1", [&id], |row| row.get(0))?;
    Ok(Refreshed { library, old_burst, new_burst, visible: primary.is_some() })
}

/// Marks the asset as changed.
pub fn touch(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE assets SET seq = ?1 WHERE id = ?2", (next_seq(conn)?, asset.to_string()))?;
    Ok(())
}

/// The library a new asset of `user` goes to: the shared library when the user is a member and one of their
/// contribution rules matches the capture time (local seconds) and camera flag, else their personal library.
pub fn target_library(
    conn: &Connection,
    user: Uuid,
    captured_local: Option<i64>,
    camera_photo: bool,
) -> rusqlite::Result<Uuid> {
    let shared = conn
        .query_row(
            "SELECT l.id FROM libraries l JOIN library_members m ON m.library_id = l.id AND m.user_id = ?1 \
             WHERE l.kind = 'shared' AND EXISTS (SELECT 1 FROM contribution_rules r WHERE r.user_id = ?1 \
               AND (r.start_date IS NULL OR date(?2, 'unixepoch') >= r.start_date) \
               AND (r.camera_only = 0 OR ?3))",
            (user.to_string(), captured_local, camera_photo),
            |row| uuid(row, 0),
        )
        .optional()?;
    match shared {
        Some(shared) => Ok(shared),
        None => super::libraries::personal(conn, user),
    }
}

/// Inserts a blob's row unless it exists. Its file must be in place.
pub fn insert_blob(conn: &Connection, sha256: Sha256, size: u64, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        (
            sha256.to_string(),
            i64::try_from(size).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?,
            now,
        ),
    )?;
    Ok(())
}

/// Where a visible asset is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub library: Uuid,
    pub contributor: Uuid,
    pub trashed: bool,
}

/// The location of the asset, when `user` may see it.
pub fn location(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Option<Location>> {
    conn.query_row(
        "SELECT a.library_id, a.contributor_id, a.trashed_at IS NOT NULL FROM assets a \
         JOIN library_members m ON m.library_id = a.library_id \
         WHERE a.id = ?1 AND m.user_id = ?2 AND a.primary_resource_id IS NOT NULL",
        (asset.to_string(), user.to_string()),
        |row| Ok(Location { library: uuid(row, 0)?, contributor: uuid(row, 1)?, trashed: row.get(2)? }),
    )
    .optional()
}

/// Moves the assets into `library`, records where they left for sync and restacks their bursts on both sides.
pub fn move_into(conn: &Connection, assets: &[Uuid], library: Uuid, now: i64) -> rusqlite::Result<()> {
    let mut bursts = BTreeSet::new();
    for asset in assets {
        let (from, burst): (Uuid, Option<String>) =
            conn.query_row("SELECT library_id, burst_id FROM assets WHERE id = ?1", [asset.to_string()], |row| {
                Ok((uuid(row, 0)?, row.get(1)?))
            })?;
        if from == library {
            continue;
        }
        let seq = next_seq(conn)?;
        conn.execute(
            "UPDATE assets SET library_id = ?1, seq = ?2 WHERE id = ?3",
            (library.to_string(), seq, asset.to_string()),
        )?;
        conn.execute(
            "INSERT INTO asset_departures (asset_id, library_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
            (asset.to_string(), from.to_string(), seq, now),
        )?;
        if let Some(burst) = burst {
            bursts.insert((from, burst.clone()));
            bursts.insert((library, burst));
        }
    }
    for (library, burst) in bursts {
        super::stacks::restack_burst(conn, library, &burst, now)?;
    }
    Ok(())
}

/// Copies an asset with its resources into `library` for `contributor`: the copy shares the blobs and duplicates the
/// metadata, but not the keys, the stack or the trash.
pub fn copy(conn: &Connection, asset: Uuid, library: Uuid, contributor: Uuid, now: i64) -> rusqlite::Result<Uuid> {
    let copy = Uuid::now_v7();
    conn.execute(
        "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, captured_offset, \
           capture_source, width, height, duration_ms, camera_photo, favourite, archived, caption, display, burst_id, \
           thumbhash, phash, created_at, seq) \
         SELECT ?1, ?2, ?3, kind, captured_local, captured_nanos, captured_offset, capture_source, width, height, \
           duration_ms, camera_photo, favourite, archived, caption, display, burst_id, thumbhash, phash, ?4, ?5 \
         FROM assets WHERE id = ?6",
        (copy.to_string(), library.to_string(), contributor.to_string(), now, next_seq(conn)?, asset.to_string()),
    )?;
    let primary: Option<String> =
        conn.query_row("SELECT primary_resource_id FROM assets WHERE id = ?1", [asset.to_string()], |row| row.get(0))?;
    let mut statement = conn.prepare("SELECT id FROM resources WHERE asset_id = ?1 ORDER BY id")?;
    let resources: Vec<String> =
        statement.query_map([asset.to_string()], |row| row.get(0))?.collect::<Result<_, _>>()?;
    for resource in resources {
        let id = Uuid::now_v7().to_string();
        conn.execute(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, original_filename, client_created_at, \
               camera_report, metadata, metadata_version, kind, mime_type, width, height, duration_ms, captured_local, \
               captured_nanos, captured_offset, capture_source, camera_make, camera_model, camera_serial, \
               image_number, image_unique_id, content_id, burst_id, camera_raw, created_at) \
             SELECT ?1, ?2, blob_sha256, role, original_filename, client_created_at, camera_report, metadata, \
               metadata_version, kind, mime_type, width, height, duration_ms, captured_local, captured_nanos, \
               captured_offset, capture_source, camera_make, camera_model, camera_serial, image_number, \
               image_unique_id, content_id, burst_id, camera_raw, created_at \
             FROM resources WHERE id = ?3",
            (&id, copy.to_string(), &resource),
        )?;
        if primary.as_ref() == Some(&resource) {
            conn.execute("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", (&id, copy.to_string()))?;
        }
    }
    Ok(copy)
}

/// Whether `user` may see the asset: it is in one of their libraries and its primary resource has arrived.
pub fn is_visible(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM assets a JOIN library_members m ON m.library_id = a.library_id \
         WHERE a.id = ?1 AND m.user_id = ?2 AND a.primary_resource_id IS NOT NULL)",
        (asset.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// The file an asset shows, with what rendering it needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplaySource {
    pub sha256: Sha256,
    pub kind: MediaKind,
    /// exiftool's JSON object.
    pub metadata: String,
}

/// The resource a visible asset shows: its RAW when the user chose that, else its newest edited rendition, else
/// its newest processed original, else its primary resource.
pub fn display_source(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<DisplaySource>> {
    conn.query_row(
        "SELECT r.blob_sha256, r.kind, r.metadata FROM assets a JOIN resources r ON r.asset_id = a.id \
         WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND r.metadata IS NOT NULL \
         ORDER BY CASE \
           WHEN a.display = 'raw' AND r.camera_raw = 1 AND r.role IN ('photo', 'alternate_photo') THEN 0 \
           WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('full_size_photo', 'full_size_video') THEN 1 \
           WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('photo', 'video') THEN 2 \
           WHEN r.id = a.primary_resource_id THEN 3 \
           ELSE 4 END, r.id DESC \
         LIMIT 1",
        [asset.to_string()],
        |row| Ok(DisplaySource { sha256: sha256(row, 0)?, kind: kind(row, 1)?, metadata: row.get(2)? }),
    )
    .optional()
}

pub fn set_hashes(conn: &Connection, asset: Uuid, thumbhash: &[u8], phash: u64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE assets SET thumbhash = ?1, phash = ?2, seq = ?3 WHERE id = ?4",
        (thumbhash, i64::from_be_bytes(phash.to_be_bytes()), next_seq(conn)?, asset.to_string()),
    )?;
    Ok(())
}

pub(super) fn sha256(row: &Row<'_>, index: usize) -> rusqlite::Result<Sha256> {
    let text: String = row.get(index)?;
    text.parse().map_err(|error: crate::storage::InvalidSha256| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into())
    })
}

pub(super) fn kind(row: &Row<'_>, index: usize) -> rusqlite::Result<MediaKind> {
    let text: String = row.get(index)?;
    match text.as_str() {
        "image" => Ok(MediaKind::Image),
        "video" => Ok(MediaKind::Video),
        _ => Err(rusqlite::Error::FromSqlConversionFailure(index, Type::Text, format!("unknown kind {text}").into())),
    }
}
