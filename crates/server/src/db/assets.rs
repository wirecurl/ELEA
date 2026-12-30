use std::collections::BTreeSet;

use axum::http::StatusCode;
use base64ct::{Base64, Encoding};
use elea_media::{Clip, MediaKind, RawProcess};
use elea_protocol::{
    Asset, AssetDisplay, AssetKind, AssetResource, AssetSummary, Camera, Capture, CaptureCorrection, CaptureSource,
    Coordinates, LibraryMember, LocationCorrection, Place, PlaceNames,
};
use rusqlite::types::{ToSql, Type, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use time::{OffsetDateTime, PrimitiveDateTime};

use super::edits::{shown, shows_edit};
use super::labels::{label_columns, labels};
use super::raws::raw_process;
use super::sight::{in_library_of, join_seen_by};
use super::traits::{taken_by_contributor, trait_column};
use super::trims::shown_duration;
use super::{next_seq, time, unsigned, uuid};
use crate::error::Error;
use crate::storage::Sha256;

/// The columns of asset `a` that [`place`] reads, from subqueries, so any query of assets can add them.
macro_rules! place_columns {
    () => {
        "a.place_id, (SELECT city FROM places WHERE id = a.place_id), \
         (SELECT region FROM places WHERE id = a.place_id), (SELECT country FROM places WHERE id = a.place_id), \
         (SELECT latitude FROM places WHERE id = a.place_id), (SELECT longitude FROM places WHERE id = a.place_id), \
         (SELECT city_de FROM places WHERE id = a.place_id), (SELECT region_de FROM places WHERE id = a.place_id)"
    };
}
pub(crate) use place_columns;

/// Orders the resources `r` of asset `a` as [`display_source`] chooses among them.
macro_rules! shown_first {
    () => {
        "CASE WHEN a.display = 'raw' AND r.camera_raw = 1 AND r.role IN ('photo', 'alternate_photo') THEN 0 \
         WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('full_size_photo', 'full_size_video') THEN 1 \
         WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('photo', 'video') THEN 2 \
         WHEN r.id = a.primary_resource_id THEN 3 ELSE 4 END, r.id DESC"
    };
}

/// The capture time an asset has from its resource `p` alone, as local seconds, nanoseconds, offset and source.
/// Without one in the metadata, the client's creation time stands in, marked `client`.
macro_rules! file_capture {
    () => {
        "coalesce(p.captured_local, p.client_created_at), \
         CASE WHEN p.captured_local IS NOT NULL THEN p.captured_nanos WHEN p.client_created_at IS NOT NULL THEN 0 END, \
         CASE WHEN p.captured_local IS NOT NULL THEN p.captured_offset WHEN p.client_created_at IS NOT NULL THEN 0 END, \
         CASE WHEN p.captured_local IS NOT NULL THEN p.capture_source \
           WHEN p.client_created_at IS NOT NULL THEN 'client' END"
    };
}

/// Whether asset `a` is a photo that [`video_source`] finds a video for.
macro_rules! live_photo {
    () => {
        concat!(
            "(a.kind = 'image' AND (EXISTS (SELECT 1 FROM resources r WHERE r.asset_id = a.id AND r.kind = 'video' \
               AND r.metadata IS NOT NULL AND r.role IN ('paired_video', 'full_size_paired_video')) \
             OR coalesce((SELECT r.clip_length IS NOT NULL FROM resources r \
               WHERE r.asset_id = a.id AND r.metadata IS NOT NULL ORDER BY ",
            shown_first!(),
            " LIMIT 1), 0)))"
        )
    };
}

/// Whether asset `a` moves as it is shown: an edited photo stands still.
macro_rules! shown_live_photo {
    () => {
        concat!("(", live_photo!(), " AND NOT ", shows_edit!(), ")")
    };
}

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

/// Keeps the name of the guest who sent the photo with the asset it became.
pub fn set_guest_name(conn: &Connection, asset: Uuid, name: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE assets SET guest_name = ?1 WHERE id = ?2", (name, asset.to_string()))?;
    Ok(())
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
/// the primary one is missing; size and duration are those of the resource it shows. A corrected capture time stays.
/// A new primary resource leaves the asset's place to be looked up again.
///
/// The primary resource is the asset's photo, else its video; among several, a processed photo before a RAW, then
/// the earliest.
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
         place_checked = assets.place_checked AND assets.primary_resource_id IS ?2, \
         burst_id = s.burst_id, \
         camera_photo = coalesce(s.camera_report, s.camera_make IS NOT NULL OR s.camera_model IS NOT NULL), \
         seq = ?4 \
         FROM (SELECT * FROM resources WHERE id = ?3) AS s WHERE assets.id = ?1",
        (&id, &primary, &source, next_seq(conn)?),
    )?;
    if let Some(source) = &source {
        conn.execute(
            &format!(
                "UPDATE assets SET (captured_local, captured_nanos, captured_offset, capture_source) = \
                 (SELECT {FILE_CAPTURE} FROM resources p WHERE p.id = ?2) WHERE id = ?1 AND capture_fixed = 0"
            ),
            (&id, source),
        )?;
    }
    measure(conn, asset)?;
    super::hidden::settle(conn, asset)?;
    let new_burst = conn.query_row("SELECT burst_id FROM assets WHERE id = ?1", [&id], |row| row.get(0))?;
    Ok(Refreshed { library, old_burst, new_burst, visible: primary.is_some() })
}

/// Takes the size and duration of the asset from the resource it shows, as [`display_source`] chooses it, and whether it
/// moves.
fn measure(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "UPDATE assets AS a SET (width, height, duration_ms) = \
             (SELECT r.width, r.height, r.duration_ms FROM resources r WHERE r.asset_id = a.id \
               ORDER BY r.metadata IS NULL, {SHOWN_FIRST} LIMIT 1) WHERE a.id = ?1"
        ),
        [asset.to_string()],
    )?;
    super::traits::settle(conn, asset)?;
    Ok(())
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
            concat!(
                "SELECT l.id FROM libraries l ",
                in_library_of!("l.id", "?1"),
                " WHERE l.kind = 'shared' AND EXISTS (SELECT 1 FROM contribution_rules r WHERE r.user_id = ?1 \
                   AND (r.start_date IS NULL OR date(?2, 'unixepoch') >= r.start_date) \
                   AND (r.camera_only = 0 OR ?3))",
            ),
            (user.to_string(), captured_local, camera_photo),
            |row| uuid(row, 0),
        )
        .optional()?;
    match shared {
        Some(shared) => Ok(shared),
        None => super::libraries::personal(conn, user),
    }
}

/// The library the contribution rules of `user` choose for a photo or video such as `asset`.
pub fn target_library_of(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Uuid> {
    let (captured, camera_photo) =
        conn.query_row("SELECT captured_local, camera_photo FROM assets WHERE id = ?1", [asset.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    target_library(conn, user, captured, camera_photo)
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

/// Whether the asset is a photo that moves.
pub fn moves(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(&format!("SELECT {LIVE_PHOTO} FROM assets a WHERE a.id = ?1"), [asset.to_string()], |row| row.get(0))
}

/// The location of the asset, when `user` may see it.
pub fn location(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Option<Location>> {
    conn.query_row(
        concat!(
            "SELECT a.library_id, a.contributor_id, a.trashed_at IS NOT NULL FROM assets a ",
            join_seen_by!("a", "?2"),
            " WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL",
        ),
        (asset.to_string(), user.to_string()),
        |row| Ok(Location { library: uuid(row, 0)?, contributor: uuid(row, 1)?, trashed: row.get(2)? }),
    )
    .optional()
}

/// Refuses with `assets_not_found` unless `user` sees every asset, then with `asset_trashed` when some are in the
/// trash; the error lists the assets in question.
pub fn check_editable(conn: &Connection, user: Uuid, assets: &[Uuid]) -> Result<(), Error> {
    let (mut missing, mut trashed) = (Vec::new(), Vec::new());
    for &asset in assets {
        match location(conn, user, asset)? {
            None => missing.push(asset),
            Some(location) if location.trashed => trashed.push(asset),
            Some(_) => {}
        }
    }
    if !missing.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::NOT_FOUND,
            code: "assets_not_found",
            message: "some assets do not exist or are not visible",
            asset_ids: missing,
        });
    }
    if !trashed.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::CONFLICT,
            code: "asset_trashed",
            message: "some assets are in the trash",
            asset_ids: trashed,
        });
    }
    Ok(())
}

pub fn set_favourite(conn: &Connection, assets: &[Uuid], favourite: bool) -> rusqlite::Result<()> {
    set(conn, assets, "favourite", favourite).map(drop)
}

pub fn set_archived(conn: &Connection, assets: &[Uuid], archived: bool) -> rusqlite::Result<()> {
    set(conn, assets, "archived", archived).map(drop)
}

/// Sets the caption as somebody, or an import from elsewhere, decided. No sidecar changes it from then on.
pub fn set_caption(conn: &Connection, asset: Uuid, caption: Option<&str>) -> rusqlite::Result<()> {
    set(conn, &[asset], "caption", caption)?;
    decide_caption(conn, asset)
}

/// Remembers that the caption of the asset, or that it has none, is decided.
pub(super) fn decide_caption(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO caption_origins (asset_id, chosen) VALUES (?1, 1) ON CONFLICT DO UPDATE SET chosen = 1",
        [asset.to_string()],
    )?;
    Ok(())
}

/// Sets the caption to that of a sidecar, which holds until somebody decides.
pub(super) fn take_caption(conn: &Connection, asset: Uuid, caption: Option<&str>) -> rusqlite::Result<()> {
    set(conn, &[asset], "caption", caption)?;
    let sql = match caption {
        Some(_) => "INSERT INTO caption_origins (asset_id, chosen) VALUES (?1, 0) ON CONFLICT DO UPDATE SET chosen = 0",
        None => "DELETE FROM caption_origins WHERE asset_id = ?1",
    };
    conn.execute(sql, [asset.to_string()])?;
    Ok(())
}

/// Sets which file the assets show and returns those whose choice changed.
pub fn set_display(conn: &Connection, assets: &[Uuid], display: AssetDisplay) -> rusqlite::Result<Vec<Uuid>> {
    let name = match display {
        AssetDisplay::Processed => "processed",
        AssetDisplay::Raw => "raw",
    };
    let changed = set(conn, assets, "display", name)?;
    for &asset in &changed {
        measure(conn, asset)?;
    }
    Ok(changed)
}

/// Sets `column` of the assets where it differs, all at one sequence number, and returns those it changed.
fn set(conn: &Connection, assets: &[Uuid], column: &'static str, value: impl ToSql) -> rusqlite::Result<Vec<Uuid>> {
    let seq = next_seq(conn)?;
    let mut statement =
        conn.prepare(&format!("UPDATE assets SET {column} = ?1, seq = ?2 WHERE id = ?3 AND {column} IS NOT ?1"))?;
    let mut changed = Vec::new();
    for &asset in assets {
        if statement.execute((&value, seq, asset.to_string()))? > 0 {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Whether the asset has a RAW it can show.
pub fn has_raw(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM resources WHERE asset_id = ?1 AND camera_raw = 1 AND metadata IS NOT NULL \
         AND role IN ('photo', 'alternate_photo'))",
        [asset.to_string()],
        |row| row.get(0),
    )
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
        super::faces::moved(conn, *asset, library, now)?;
        super::hidden::settle(conn, *asset)?;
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

/// Copies an asset with its resources and edit into `library` for `contributor`: the copy shares the blobs and
/// duplicates the metadata, but not the keys, the stack or the trash.
pub fn copy(conn: &Connection, asset: Uuid, library: Uuid, contributor: Uuid, now: i64) -> rusqlite::Result<Uuid> {
    let copy = Uuid::now_v7();
    conn.execute(
        "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, captured_offset, \
           capture_source, capture_fixed, width, height, duration_ms, camera_photo, favourite, archived, caption, \
           display, burst_id, thumbhash, phash, latitude, longitude, altitude, location_fixed, place_id, place_checked, \
           guest_name, raw_process, created_at, seq) \
         SELECT ?1, ?2, ?3, kind, captured_local, captured_nanos, captured_offset, capture_source, capture_fixed, \
           width, height, duration_ms, camera_photo, favourite, archived, caption, display, burst_id, thumbhash, phash, \
           latitude, longitude, altitude, location_fixed, place_id, place_checked, guest_name, \
           raw_process, ?4, ?5 \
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
               image_number, image_unique_id, content_id, burst_id, camera_raw, clip_offset, clip_length, clip_pending, \
               created_at) \
             SELECT ?1, ?2, blob_sha256, role, original_filename, client_created_at, camera_report, metadata, \
               metadata_version, kind, mime_type, width, height, duration_ms, captured_local, captured_nanos, \
               captured_offset, capture_source, camera_make, camera_model, camera_serial, image_number, \
               image_unique_id, content_id, burst_id, camera_raw, clip_offset, clip_length, clip_pending, created_at \
             FROM resources WHERE id = ?3",
            (&id, copy.to_string(), &resource),
        )?;
        super::sidecars::copy(conn, &resource, &id)?;
        if primary.as_ref() == Some(&resource) {
            conn.execute("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", (&id, copy.to_string()))?;
        }
    }
    super::edits::copy(conn, asset, copy)?;
    super::trims::copy(conn, asset, copy)?;
    super::traits::copy(conn, asset, copy)?;
    super::raws::copy(conn, asset, copy)?;
    super::labels::copy(conn, asset, copy)?;
    conn.execute(
        "INSERT INTO caption_origins (asset_id, chosen) SELECT ?2, chosen FROM caption_origins WHERE asset_id = ?1",
        (asset.to_string(), copy.to_string()),
    )?;
    super::hidden::settle(conn, copy)?;
    Ok(copy)
}

/// Whether `user` may see the asset: it is in one of their libraries and its primary resource has arrived.
pub fn is_visible(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM assets a ",
            join_seen_by!("a", "?2"),
            " WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL)",
        ),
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
    pub mime_type: Option<String>,
    pub filename: Option<String>,
    pub raw: RawProcess,
}

pub fn exists(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM assets WHERE id = ?1)", [asset.to_string()], |row| row.get(0))
}

/// The resource a visible asset shows: its RAW when the user chose that, else its newest edited rendition, else
/// its newest processed original, else its primary resource.
pub fn display_source(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<DisplaySource>> {
    conn.query_row(
        &format!(
            "SELECT r.blob_sha256, r.kind, r.metadata, r.mime_type, r.original_filename, {RAW_PROCESS} \
             FROM assets a JOIN resources r ON r.asset_id = a.id \
             WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND r.metadata IS NOT NULL \
             ORDER BY {SHOWN_FIRST} LIMIT 1"
        ),
        [asset.to_string()],
        display_row,
    )
    .optional()
}

/// A photo among the resources of an asset, and how it is developed if it is a RAW.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShownPhoto {
    pub resource: Uuid,
    pub raw: RawProcess,
}

/// The photo a visible asset shows, before any edit; `None` when that is a video.
pub fn shown_photo(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<ShownPhoto>> {
    let shown = conn
        .query_row(
            &format!(
                "SELECT r.id, r.kind, {RAW_PROCESS} FROM assets a JOIN resources r ON r.asset_id = a.id \
                 WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND r.metadata IS NOT NULL \
                 ORDER BY {SHOWN_FIRST} LIMIT 1"
            ),
            [asset.to_string()],
            |row| {
                let photo = ShownPhoto { resource: uuid(row, 0)?, raw: super::raws::process(row, 2)? };
                Ok((photo, kind(row, 1)?))
            },
        )
        .optional()?;
    Ok(shown.and_then(|(photo, kind)| (kind == MediaKind::Image).then_some(photo)))
}

pub(super) const SHOWN_FIRST: &str = shown_first!();
pub(super) const LIVE_PHOTO: &str = live_photo!();
pub(super) const SHOWN_LIVE_PHOTO: &str = shown_live_photo!();
pub(super) const FILE_CAPTURE: &str = file_capture!();
const RAW_PROCESS: &str = raw_process!();

/// The original file behind what an asset shows, to hand out as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownOriginal {
    pub sha256: Sha256,
    pub size: u64,
    pub mime_type: Option<String>,
    pub filename: Option<String>,
    /// The name the asset arrived with, which an edited rendition does not carry.
    pub primary_filename: Option<String>,
    pub captured_local: Option<i64>,
}

/// The original of the resource a visible asset shows, as [`display_source`] chooses it; before any resource is
/// processed, the best of the unprocessed ones.
pub fn shown_original(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<ShownOriginal>> {
    conn.query_row(
        &format!(
            "SELECT r.blob_sha256, b.size, r.mime_type, r.original_filename, p.original_filename, a.captured_local \
             FROM assets a JOIN resources r ON r.asset_id = a.id JOIN blobs b ON b.sha256 = r.blob_sha256 \
             JOIN resources p ON p.id = a.primary_resource_id \
             WHERE a.id = ?1 \
             ORDER BY r.metadata IS NULL, {SHOWN_FIRST} LIMIT 1"
        ),
        [asset.to_string()],
        |row| {
            Ok(ShownOriginal {
                sha256: sha256(row, 0)?,
                size: unsigned(1, row.get(1)?)?,
                mime_type: row.get(2)?,
                filename: row.get(3)?,
                primary_filename: row.get(4)?,
                captured_local: row.get(5)?,
            })
        },
    )
    .optional()
}

/// The video an asset plays: a file, or the clip inside the photo it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoSource {
    pub sha256: Sha256,
    pub mime_type: Option<String>,
    pub clip: Option<Clip>,
}

/// The video a visible asset plays: the one it shows, else the motion video of a Live Photo, its newest edited
/// rendition before its newest original, else the clip of the motion photo it shows.
pub fn video_source(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<VideoSource>> {
    let shown = conn
        .query_row(
            &format!(
                "SELECT r.blob_sha256, r.mime_type, r.clip_offset, r.clip_length, r.kind \
                 FROM assets a JOIN resources r ON r.asset_id = a.id \
                 WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND r.metadata IS NOT NULL \
                 ORDER BY {SHOWN_FIRST} LIMIT 1"
            ),
            [asset.to_string()],
            |row| Ok((video_row(row)?, kind(row, 4)?)),
        )
        .optional()?;
    let Some((shown, kind)) = shown else { return Ok(None) };
    if kind == MediaKind::Video {
        return Ok(Some(shown));
    }
    let paired = conn
        .query_row(
            "SELECT blob_sha256, mime_type, clip_offset, clip_length FROM resources \
             WHERE asset_id = ?1 AND metadata IS NOT NULL AND kind = 'video' \
               AND role IN ('full_size_paired_video', 'paired_video') \
             ORDER BY role = 'paired_video', id DESC \
             LIMIT 1",
            [asset.to_string()],
            video_row,
        )
        .optional()?;
    Ok(paired.or_else(|| shown.clip.is_some().then_some(shown)))
}

/// Whether the asset plays a video as it is shown: an edited photo stands still.
pub fn plays(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT a.kind = 'video' OR {SHOWN_LIVE_PHOTO} FROM assets a WHERE a.id = ?1"),
        [asset.to_string()],
        |row| row.get(0),
    )
}

/// Every visible asset outside the trash that plays a video as it is shown, newest first.
pub fn all_that_play(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(&format!(
        "SELECT a.id FROM assets a WHERE a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
           AND (a.kind = 'video' OR {SHOWN_LIVE_PHOTO}) \
         ORDER BY a.id DESC"
    ))?;
    statement.query_map([], |row| uuid(row, 0))?.collect()
}

fn video_row(row: &Row<'_>) -> rusqlite::Result<VideoSource> {
    let clip = match (optional_unsigned(row, 2)?, optional_unsigned(row, 3)?) {
        (Some(offset), Some(length)) => Some(Clip { offset, length }),
        _ => None,
    };
    Ok(VideoSource { sha256: sha256(row, 0)?, mime_type: row.get(1)?, clip })
}

/// A photo whose file was not looked through for a clip yet.
#[derive(Debug, Clone)]
pub struct ClipPending {
    pub resource: String,
    pub asset: Uuid,
    pub sha256: Sha256,
    /// exiftool's JSON object.
    pub metadata: String,
}

/// The next `limit` photos to look through, newest first; those that could not be read come last.
pub fn clips_pending(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<ClipPending>> {
    let mut statement = conn.prepare(
        "SELECT id, asset_id, blob_sha256, metadata FROM resources WHERE clip_pending > 0 \
         ORDER BY clip_pending, id DESC LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            Ok(ClipPending {
                resource: row.get(0)?,
                asset: uuid(row, 1)?,
                sha256: sha256(row, 2)?,
                metadata: row.get(3)?,
            })
        })?
        .collect()
}

/// Records what a photo's file holds; one with a clip changes its asset.
pub fn record_clip(conn: &Connection, pending: &ClipPending, clip: Option<Clip>) -> rusqlite::Result<()> {
    let (offset, length) = clip.map(super::resources::clip_columns).transpose()?.unzip();
    let changed = conn.execute(
        "UPDATE resources SET clip_offset = ?1, clip_length = ?2, clip_pending = 0 WHERE id = ?3",
        (offset, length, &pending.resource),
    )?;
    if clip.is_some() && changed > 0 {
        touch(conn, pending.asset)?;
        super::traits::settle(conn, pending.asset)?;
    }
    Ok(())
}

/// Puts a photo that could not be read behind the others.
pub fn postpone_clip(conn: &Connection, pending: &ClipPending) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE resources SET clip_pending = clip_pending + 1 WHERE id = ?1 AND clip_pending > 0",
        [&pending.resource],
    )?;
    Ok(())
}

fn display_row(row: &Row<'_>) -> rusqlite::Result<DisplaySource> {
    Ok(DisplaySource {
        sha256: sha256(row, 0)?,
        kind: kind(row, 1)?,
        metadata: row.get(2)?,
        mime_type: row.get(3)?,
        filename: row.get(4)?,
        raw: super::raws::process(row, 5)?,
    })
}

/// The asset with its resources, its faces and the keys of `user`, when `user` may see it.
pub fn detail(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Option<Asset>> {
    let found = conn
        .query_row(
            concat!(
                "SELECT a.library_id, a.contributor_id, u.name, a.kind, a.captured_local, a.captured_nanos, \
                   a.captured_offset, a.capture_source, ",
                shown!("width"),
                ", ",
                shown!("height"),
                ", ",
                shown_duration!(),
                ", a.camera_photo, \
                   a.favourite, a.archived, a.caption, a.trashed_at, a.display, a.primary_resource_id, a.stack_id, \
                   a.created_at, p.metadata, a.latitude, a.longitude, a.altitude, a.location_fixed, \
                   a.capture_fixed, ",
                file_capture!(),
                ", ",
                place_columns!(),
                ", ",
                shown_live_photo!(),
                ", ",
                shown!("thumbhash"),
                ", a.guest_name, ",
                trait_column!(),
                ", ",
                label_columns!(),
                " FROM assets a JOIN users u ON u.id = a.contributor_id \
                 JOIN resources p ON p.id = a.primary_resource_id ",
                join_seen_by!("a", "?2"),
                " WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL",
            ),
            (asset.to_string(), user.to_string()),
            |row| {
                let (camera, in_file) = camera_and_location(row.get(20)?);
                let location_fixed: bool = row.get(24)?;
                let capture_fixed: bool = row.get(25)?;
                let (rating, keywords) = labels(row, 42)?;
                Ok(Asset {
                    id: asset,
                    library_id: uuid(row, 0)?,
                    contributor: LibraryMember { id: uuid(row, 1)?, name: row.get(2)? },
                    guest_name: row.get(40)?,
                    kind: asset_kind(row, 3)?,
                    capture: capture(row, 4)?,
                    capture_correction: if capture_fixed {
                        Some(CaptureCorrection { original: capture(row, 26)? })
                    } else {
                        None
                    },
                    camera,
                    location: location_of(row, 21, in_file)?,
                    location_correction: location_fixed.then_some(LocationCorrection { original: in_file }),
                    edit: None,
                    versions: Vec::new(),
                    trim: None,
                    place: place(row, 30)?,
                    width: row.get(8)?,
                    height: row.get(9)?,
                    thumbhash: thumbhash(row, 39)?,
                    duration_ms: optional_unsigned(row, 10)?,
                    live_photo: row.get(38)?,
                    camera_photo: row.get(11)?,
                    favourite: row.get(12)?,
                    archived: row.get(13)?,
                    caption: row.get(14)?,
                    trashed_at: optional_time(row, 15)?,
                    display: display(row, 16)?,
                    primary_resource_id: uuid(row, 17)?,
                    stack_id: optional_uuid(row, 18)?,
                    created_at: time(row, 19)?,
                    resources: Vec::new(),
                    keys: Vec::new(),
                    faces: Vec::new(),
                    traits: super::traits::traits(row, 41)?,
                    rating,
                    keywords,
                })
            },
        )
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    found.edit = super::edits::of_asset(conn, asset)?;
    found.versions = super::edits::versions::of_asset(conn, asset)?;
    found.trim = super::trims::of_asset(conn, asset)?;
    found.resources = resources_of(conn, asset)?;
    found.keys = super::keys::own(conn, user, asset)?;
    found.faces = super::faces::of_asset(conn, asset)?;
    Ok(Some(found))
}

/// The columns of `assets a` that [`summary`] reads, in its order.
pub const SUMMARY: &str = concat!(
    "a.id, a.library_id, a.contributor_id, a.kind, a.captured_local, a.captured_nanos, a.captured_offset, \
     a.capture_source, ",
    shown!("width"),
    ", ",
    shown!("height"),
    ", ",
    shown_duration!(),
    ", a.camera_photo, a.favourite, a.archived, a.caption, a.trashed_at, a.trashed_by, a.display, \
     a.primary_resource_id, a.stack_id, ",
    shown!("thumbhash"),
    ", a.created_at, ",
    place_columns!(),
    ", ",
    shown_live_photo!(),
    ", ",
    taken_by_contributor!(),
    ", ",
    trait_column!(),
    ", ",
    label_columns!(),
);
/// How many columns [`SUMMARY`] names; a query's further columns follow them.
pub const SUMMARY_COLUMNS: usize = 35;

fn thumbhash(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<String>> {
    Ok(row.get::<_, Option<Vec<u8>>>(index)?.map(|bytes| Base64::encode_string(&bytes)))
}

/// The place from the columns of `place_columns!` starting at `index`.
pub(crate) fn place(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Place>> {
    if row.get_ref(index)? == ValueRef::Null { Ok(None) } else { known_place(row, index).map(Some) }
}

/// The place from its id, city, region, country, position and German city and region, starting at `index`.
pub(super) fn known_place(row: &Row<'_>, index: usize) -> rusqlite::Result<Place> {
    let german: Option<String> = row.get(index + 6)?;
    let region_de = row.get(index + 7)?;
    Ok(Place {
        id: row.get(index)?,
        city: row.get(index + 1)?,
        region: row.get(index + 2)?,
        country_code: row.get(index + 3)?,
        latitude: row.get(index + 4)?,
        longitude: row.get(index + 5)?,
        de: german.map(|city| PlaceNames { city, region: region_de }),
    })
}

/// An asset from the columns of [`SUMMARY`], without its edit, versions, trim and resources; [`complete`] adds them.
pub fn summary(row: &Row<'_>) -> rusqlite::Result<AssetSummary> {
    let (rating, keywords) = labels(row, 33)?;
    Ok(AssetSummary {
        id: uuid(row, 0)?,
        library_id: uuid(row, 1)?,
        contributor_id: uuid(row, 2)?,
        kind: asset_kind(row, 3)?,
        capture: capture(row, 4)?,
        width: row.get(8)?,
        height: row.get(9)?,
        duration_ms: optional_unsigned(row, 10)?,
        live_photo: row.get(30)?,
        camera_photo: row.get(11)?,
        taken_by_contributor: row.get(31)?,
        traits: super::traits::traits(row, 32)?,
        own_edit_at: None,
        favourite: row.get(12)?,
        archived: row.get(13)?,
        caption: row.get(14)?,
        rating,
        keywords,
        trashed_at: optional_time(row, 15)?,
        trashed_by: optional_uuid(row, 16)?,
        display: display(row, 17)?,
        primary_resource_id: uuid(row, 18)?,
        stack_id: optional_uuid(row, 19)?,
        thumbhash: thumbhash(row, 20)?,
        created_at: time(row, 21)?,
        place: place(row, 22)?,
        edit: None,
        versions: Vec::new(),
        trim: None,
        resources: Vec::new(),
    })
}

/// Adds the edit, the versions, the trim and the resources of the asset, for `user`.
pub fn complete(conn: &Connection, user: Uuid, asset: &mut AssetSummary) -> rusqlite::Result<()> {
    asset.edit = super::edits::of_asset(conn, asset.id)?;
    asset.versions = super::edits::versions::of_asset(conn, asset.id)?;
    asset.trim = super::trims::of_asset(conn, asset.id)?;
    if asset.edit.is_some() {
        asset.own_edit_at = super::collections::own_edit_at(conn, user, asset.id)?;
    }
    asset.resources = resources_of(conn, asset.id)?;
    Ok(())
}

/// The asset's resources, oldest first.
fn resources_of(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<AssetResource>> {
    let mut statement = conn.prepare(
        "SELECT r.id, r.role, r.blob_sha256, b.size, r.original_filename, r.mime_type, r.width, r.height, \
           r.duration_ms, r.camera_raw, r.created_at \
         FROM resources r JOIN blobs b ON b.sha256 = r.blob_sha256 WHERE r.asset_id = ?1 ORDER BY r.id",
    )?;
    statement
        .query_map([asset.to_string()], |row| {
            Ok(AssetResource {
                id: uuid(row, 0)?,
                role: super::resources::role(row, 1)?,
                sha256: row.get(2)?,
                size: unsigned(3, row.get(3)?)?,
                original_filename: row.get(4)?,
                mime_type: row.get(5)?,
                width: row.get(6)?,
                height: row.get(7)?,
                duration_ms: optional_unsigned(row, 8)?,
                camera_raw: row.get(9)?,
                created_at: time(row, 10)?,
            })
        })?
        .collect()
}

pub(super) fn asset_kind(row: &Row<'_>, index: usize) -> rusqlite::Result<AssetKind> {
    Ok(match kind(row, index)? {
        MediaKind::Image => AssetKind::Image,
        MediaKind::Video => AssetKind::Video,
    })
}

fn display(row: &Row<'_>, index: usize) -> rusqlite::Result<AssetDisplay> {
    let display: String = row.get(index)?;
    match display.as_str() {
        "processed" => Ok(AssetDisplay::Processed),
        "raw" => Ok(AssetDisplay::Raw),
        _ => Err(super::unknown(index, &display)),
    }
}

pub(super) fn optional_unsigned(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<u64>> {
    row.get::<_, Option<i64>>(index)?.map(|value| unsigned(index, value)).transpose()
}

pub(super) fn optional_time(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<OffsetDateTime>> {
    row.get::<_, Option<i64>>(index)?.map(|_| time(row, index)).transpose()
}

pub(super) fn optional_uuid(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Uuid>> {
    row.get::<_, Option<String>>(index)?.map(|_| uuid(row, index)).transpose()
}

/// The camera and the place that the metadata of a primary resource names.
pub(crate) fn camera_and_location(metadata: Option<String>) -> (Option<Camera>, Option<Coordinates>) {
    let Some(parsed) = primary_metadata(metadata) else {
        return (None, None);
    };
    let location =
        parsed.gps.map(|gps| Coordinates { latitude: gps.latitude, longitude: gps.longitude, altitude: gps.altitude });
    let camera = Camera { make: parsed.make, model: parsed.model, lens: parsed.lens };
    let camera = (camera.make.is_some() || camera.model.is_some() || camera.lens.is_some()).then_some(camera);
    (camera, location)
}

/// The parsed metadata of a primary resource; `None` without metadata or when it no longer parses.
fn primary_metadata(raw: Option<String>) -> Option<elea_media::Parsed> {
    let raw: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&raw?).ok()?;
    elea_media::parse(&raw).ok()
}

/// Where an asset was taken: the location its file names, unless `location_fixed` says that the one stored with the
/// asset wins, or that it has none. Reads `latitude`, `longitude`, `altitude` and `location_fixed` at `index`.
pub(crate) fn location_of(
    row: &Row<'_>,
    index: usize,
    in_file: Option<Coordinates>,
) -> rusqlite::Result<Option<Coordinates>> {
    if !row.get::<_, bool>(index + 3)? {
        return Ok(in_file);
    }
    Ok(match (row.get::<_, Option<f64>>(index)?, row.get::<_, Option<f64>>(index + 1)?) {
        (Some(latitude), Some(longitude)) => Some(Coordinates { latitude, longitude, altitude: row.get(index + 2)? }),
        _ => None,
    })
}

/// The capture time from the columns local seconds, nanoseconds, offset and source, starting at `index`.
pub(super) fn capture(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Capture>> {
    let (Some(seconds), Some(nanos), Some(source)) = (
        row.get::<_, Option<i64>>(index)?,
        row.get::<_, Option<i64>>(index + 1)?,
        row.get::<_, Option<String>>(index + 3)?,
    ) else {
        return Ok(None);
    };
    let local = OffsetDateTime::from_unix_timestamp_nanos(i128::from(seconds) * 1_000_000_000 + i128::from(nanos))
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Integer, error.into()))?;
    let source = match source.as_str() {
        "offset" => CaptureSource::Offset,
        "gps" => CaptureSource::Gps,
        "local" => CaptureSource::Local,
        "client" => CaptureSource::Client,
        _ => return Err(super::unknown(index + 3, &source)),
    };
    Ok(Some(Capture {
        local: PrimitiveDateTime::new(local.date(), local.time()),
        offset_seconds: row.get(index + 2)?,
        source,
    }))
}

/// Returns whether the asset showed another picture before.
pub fn set_hashes(conn: &Connection, asset: Uuid, thumbhash: &[u8], phash: u64) -> rusqlite::Result<bool> {
    let (id, phash) = (asset.to_string(), i64::from_be_bytes(phash.to_be_bytes()));
    let another = conn
        .query_row(
            "SELECT thumbhash IS NOT ?1 OR phash IS NOT ?2 FROM assets WHERE id = ?3 AND thumbhash IS NOT NULL",
            (thumbhash, phash, &id),
            |row| row.get(0),
        )
        .optional()?;
    conn.execute(
        "UPDATE assets SET thumbhash = ?1, phash = ?2, seq = ?3 WHERE id = ?4",
        (thumbhash, phash, next_seq(conn)?, &id),
    )?;
    Ok(another.unwrap_or(false))
}

pub(crate) fn sha256(row: &Row<'_>, index: usize) -> rusqlite::Result<Sha256> {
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
        _ => Err(super::unknown(index, &text)),
    }
}
