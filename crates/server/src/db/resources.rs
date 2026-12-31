use elea_media::{Clip, Labels, MediaKind, RawProcess, Trait};
use elea_protocol::ResourceRole;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::raws::raw_process;
use super::sight::in_library_of;
use super::{sidecars, uuid};
use crate::storage::Sha256;

/// What the database keeps about a resource besides its asset and bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceFacts {
    pub role: ResourceRole,
    pub original_filename: Option<String>,
    /// When the client says the file was made, Unix seconds.
    pub client_created_at: Option<i64>,
    /// The device's report whether the camera took it.
    pub camera_report: Option<bool>,
    /// For images and videos; other files (adjustments, sidecars) have none.
    pub media: Option<MediaFacts>,
    pub sidecar: Option<sidecars::Said>,
}

/// Fields parsed from a media file's metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaFacts {
    /// exiftool's JSON object.
    pub metadata: String,
    pub kind: MediaKind,
    pub mime_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<i64>,
    pub capture: Option<Capture>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub camera_serial: Option<String>,
    pub image_number: Option<String>,
    pub image_unique_id: Option<String>,
    /// Apple's content identifier, shared by a Live Photo's photo and video.
    pub content_id: Option<String>,
    pub burst_id: Option<String>,
    pub camera_raw: bool,
    /// The video inside a motion photo.
    pub clip: Option<Clip>,
    pub traits: Vec<Trait>,
    pub labels: Labels,
}

/// A capture time as stored: the wall clock in seconds as if it were UTC, its nanoseconds, the UTC offset when known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    pub local: i64,
    pub nanos: i32,
    pub offset: Option<i32>,
    pub source: CaptureSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureSource {
    Offset,
    Gps,
    Local,
}

impl CaptureSource {
    fn name(self) -> &'static str {
        match self {
            Self::Offset => "offset",
            Self::Gps => "gps",
            Self::Local => "local",
        }
    }
}

/// The version of the parser that filled the parsed columns; a newer one reparses the stored metadata.
pub const METADATA_VERSION: i64 = 1;

/// Stores a resource of `asset` and returns its id.
pub fn insert(
    conn: &Connection,
    asset: Uuid,
    sha256: Sha256,
    facts: &ResourceFacts,
    role: ResourceRole,
    now: i64,
) -> rusqlite::Result<Uuid> {
    let id = Uuid::now_v7();
    let media = facts.media.as_ref();
    let capture = media.and_then(|media| media.capture);
    let clip = media.and_then(|media| media.clip).map(clip_columns).transpose()?;
    conn.execute(
        "INSERT INTO resources (id, asset_id, blob_sha256, role, original_filename, client_created_at, camera_report, \
         metadata, metadata_version, kind, mime_type, width, height, duration_ms, captured_local, captured_nanos, \
         captured_offset, capture_source, camera_make, camera_model, camera_serial, image_number, image_unique_id, \
         content_id, burst_id, camera_raw, clip_offset, clip_length, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, \
         ?23, ?24, ?25, ?26, ?27, ?28, ?29)",
        rusqlite::params![
            id.to_string(),
            asset.to_string(),
            sha256.to_string(),
            role_name(role),
            facts.original_filename,
            facts.client_created_at,
            facts.camera_report,
            media.map(|media| &media.metadata),
            media.map(|_| METADATA_VERSION),
            media.map(|media| kind_name(media.kind)),
            media.map(|media| &media.mime_type),
            media.and_then(|media| media.width),
            media.and_then(|media| media.height),
            media.and_then(|media| media.duration_ms),
            capture.map(|capture| capture.local),
            capture.map(|capture| capture.nanos),
            capture.and_then(|capture| capture.offset),
            capture.map(|capture| capture.source.name()),
            media.and_then(|media| media.camera_make.as_ref()),
            media.and_then(|media| media.camera_model.as_ref()),
            media.and_then(|media| media.camera_serial.as_ref()),
            media.and_then(|media| media.image_number.as_ref()),
            media.and_then(|media| media.image_unique_id.as_ref()),
            media.and_then(|media| media.content_id.as_ref()),
            media.and_then(|media| media.burst_id.as_ref()),
            media.is_some_and(|media| media.camera_raw),
            clip.map(|(offset, _)| offset),
            clip.map(|(_, length)| length),
            now,
        ],
    )?;
    if let Some(media) = media {
        super::traits::add(conn, asset, &media.traits)?;
        super::labels::add(conn, asset, &media.labels)?;
    }
    if let Some(said) = &facts.sidecar {
        sidecars::insert(conn, id, said)?;
    }
    Ok(id)
}

/// A clip's offset and length as they are stored.
pub fn clip_columns(clip: Clip) -> rusqlite::Result<(i64, i64)> {
    let column =
        |bytes: u64| i64::try_from(bytes).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()));
    Ok((column(clip.offset)?, column(clip.length)?))
}

/// Whether `asset` has a resource with these bytes.
pub fn has_blob(conn: &Connection, asset: Uuid, sha256: Sha256) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM resources WHERE asset_id = ?1 AND blob_sha256 = ?2)",
        (asset.to_string(), sha256.to_string()),
        |row| row.get(0),
    )
}

/// Whether `asset` has a resource in this role.
pub fn has_role(conn: &Connection, asset: Uuid, role: ResourceRole) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM resources WHERE asset_id = ?1 AND role = ?2)",
        (asset.to_string(), role_name(role)),
        |row| row.get(0),
    )
}

/// The bytes `asset` has in this role, unless there are several files in it.
pub fn only_in_role(conn: &Connection, asset: Uuid, role: ResourceRole) -> rusqlite::Result<Option<Sha256>> {
    conn.query_row(
        "SELECT min(blob_sha256) FROM resources WHERE asset_id = ?1 AND role = ?2 HAVING count(*) = 1",
        (asset.to_string(), role_name(role)),
        |row| super::assets::sha256(row, 0),
    )
    .optional()
}

/// An asset in one of `user`'s libraries that has these bytes, preferring what the user contributed, then the oldest.
pub fn asset_with_blob(conn: &Connection, user: Uuid, sha256: Sha256) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        concat!(
            "SELECT a.id FROM resources r JOIN assets a ON a.id = r.asset_id ",
            in_library_of!("a.library_id", "?1"),
            " WHERE r.blob_sha256 = ?2 ORDER BY a.contributor_id = ?1 DESC, a.id LIMIT 1",
        ),
        (user.to_string(), sha256.to_string()),
        |row| uuid(row, 0),
    )
    .optional()
}

/// The size of these bytes when an asset in a library of `user` has them, in the trash or not, and the scrub found
/// nothing wrong with them.
pub fn known_size(conn: &Connection, user: Uuid, sha256: Sha256) -> rusqlite::Result<Option<u64>> {
    conn.query_row(
        concat!(
            "SELECT b.size FROM blobs b WHERE b.sha256 = ?2 \
             AND EXISTS (SELECT 1 FROM resources r JOIN assets a ON a.id = r.asset_id ",
            in_library_of!("a.library_id", "?1"),
            " WHERE r.blob_sha256 = b.sha256) \
             AND NOT EXISTS (SELECT 1 FROM blob_checks c WHERE c.sha256 = b.sha256 AND c.problem IS NOT NULL)",
        ),
        (user.to_string(), sha256.to_string()),
        |row| super::unsigned(0, row.get(0)?),
    )
    .optional()
}

/// The size of these bytes when an asset in a library of `user`, outside the trash, has them as a file and the scrub
/// found nothing wrong with them.
pub fn kept_size(conn: &Connection, user: Uuid, sha256: Sha256) -> rusqlite::Result<Option<u64>> {
    conn.query_row(
        concat!(
            "SELECT b.size FROM blobs b WHERE b.sha256 = ?2 \
             AND EXISTS (SELECT 1 FROM resources r JOIN assets a ON a.id = r.asset_id ",
            in_library_of!("a.library_id", "?1"),
            " WHERE r.blob_sha256 = b.sha256 AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL) \
             AND NOT EXISTS (SELECT 1 FROM blob_checks c WHERE c.sha256 = b.sha256 AND c.problem IS NOT NULL)",
        ),
        (user.to_string(), sha256.to_string()),
        |row| super::unsigned(0, row.get(0)?),
    )
    .optional()
}

/// The assets `user` contributed to a library they see that hold the other half of a camera's RAW and processed
/// pair, unless a guest sent it: same camera body, same capture time to the subsecond, no contradicting image number or
/// unique id, and no file of the incoming half's type yet.
pub fn camera_pair_candidates(conn: &Connection, user: Uuid, media: &MediaFacts) -> rusqlite::Result<Vec<Uuid>> {
    let (Some(model), Some(capture)) = (&media.camera_model, media.capture) else {
        return Ok(Vec::new());
    };
    let mut statement = conn.prepare(concat!(
        "SELECT DISTINCT a.id, r.image_number, r.image_unique_id FROM resources r JOIN assets a ON a.id = r.asset_id ",
        in_library_of!("a.library_id", "?1"),
        " WHERE a.contributor_id = ?1 AND a.guest_name IS NULL AND r.kind = 'image' \
         AND r.role IN ('photo', 'alternate_photo') \
         AND r.camera_raw != ?2 AND r.captured_local = ?3 AND r.captured_nanos = ?4 \
         AND r.camera_model = ?5 AND r.camera_make IS ?6 \
         AND (r.camera_serial IS NULL OR ?7 IS NULL OR r.camera_serial = ?7) \
         AND (r.image_number IS NULL OR ?8 IS NULL OR r.image_number = ?8) \
         AND (r.image_unique_id IS NULL OR ?9 IS NULL OR r.image_unique_id = ?9) \
         AND NOT EXISTS (SELECT 1 FROM resources o WHERE o.asset_id = a.id \
           AND o.role IN ('photo', 'alternate_photo') AND o.camera_raw = ?2)",
    ))?;
    let rows = statement.query_map(
        rusqlite::params![
            user.to_string(),
            media.camera_raw,
            capture.local,
            capture.nanos,
            model,
            media.camera_make,
            media.camera_serial,
            media.image_number,
            media.image_unique_id,
        ],
        |row| Ok((uuid(row, 0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?)),
    )?;
    let mut assets = Vec::new();
    for row in rows {
        let (asset, number, unique_id) = row?;
        // A time without subseconds is shared by every frame of a burst, so it needs a number or id to agree on.
        let distinct = capture.nanos != 0
            || (media.image_number.is_some() && number == media.image_number)
            || (media.image_unique_id.is_some() && unique_id == media.image_unique_id);
        if distinct && !assets.contains(&asset) {
            assets.push(asset);
        }
    }
    Ok(assets)
}

/// The assets `user` contributed to a library they see, not from a guest, that hold the other half of a Live Photo with
/// this content identifier and nothing of the incoming half's kind yet.
pub fn live_photo_candidates(
    conn: &Connection,
    user: Uuid,
    content_id: &str,
    kind: MediaKind,
) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(concat!(
        "SELECT DISTINCT a.id FROM resources r JOIN assets a ON a.id = r.asset_id ",
        in_library_of!("a.library_id", "?1"),
        " WHERE a.contributor_id = ?1 AND a.guest_name IS NULL AND r.content_id = ?2 AND r.kind != ?3 \
         AND r.role IN ('photo', 'video', 'paired_video') \
         AND NOT EXISTS (SELECT 1 FROM resources o WHERE o.asset_id = a.id AND o.kind = ?3 \
           AND o.role IN ('photo', 'video', 'paired_video'))",
    ))?;
    statement.query_map((user.to_string(), content_id, kind_name(kind)), |row| uuid(row, 0))?.collect()
}

/// Gives the asset's resources of role `from` and this kind the role `to`.
pub fn change_role(
    conn: &Connection,
    asset: Uuid,
    from: ResourceRole,
    to: ResourceRole,
    kind: MediaKind,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE resources SET role = ?3 WHERE asset_id = ?1 AND role = ?2 AND kind = ?4",
        (asset.to_string(), role_name(from), role_name(to), kind_name(kind)),
    )?;
    Ok(())
}

/// Gives the asset's RAW photos the role of the RAW in a pair.
pub fn demote_raw_photos(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE resources SET role = 'alternate_photo' WHERE asset_id = ?1 AND role = 'photo' AND camera_raw = 1",
        [asset.to_string()],
    )?;
    Ok(())
}

pub fn role(row: &Row<'_>, index: usize) -> rusqlite::Result<ResourceRole> {
    let name: String = row.get(index)?;
    Ok(match name.as_str() {
        "photo" => ResourceRole::Photo,
        "video" => ResourceRole::Video,
        "audio" => ResourceRole::Audio,
        "alternate_photo" => ResourceRole::AlternatePhoto,
        "full_size_photo" => ResourceRole::FullSizePhoto,
        "full_size_video" => ResourceRole::FullSizeVideo,
        "paired_video" => ResourceRole::PairedVideo,
        "full_size_paired_video" => ResourceRole::FullSizePairedVideo,
        "adjustment_data" => ResourceRole::AdjustmentData,
        "adjustment_base_photo" => ResourceRole::AdjustmentBasePhoto,
        "adjustment_base_video" => ResourceRole::AdjustmentBaseVideo,
        "adjustment_base_paired_video" => ResourceRole::AdjustmentBasePairedVideo,
        "photo_proxy" => ResourceRole::PhotoProxy,
        "sidecar" => ResourceRole::Sidecar,
        _ => return Err(super::unknown(index, &name)),
    })
}

/// What serving the bytes of a resource needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Original {
    pub sha256: Sha256,
    pub mime_type: Option<String>,
    pub filename: Option<String>,
}

/// The original of `resource` when it belongs to `asset`.
pub fn original(conn: &Connection, asset: Uuid, resource: Uuid) -> rusqlite::Result<Option<Original>> {
    conn.query_row(
        "SELECT blob_sha256, mime_type, original_filename FROM resources WHERE id = ?1 AND asset_id = ?2",
        (resource.to_string(), asset.to_string()),
        |row| Ok(Original { sha256: super::assets::sha256(row, 0)?, mime_type: row.get(1)?, filename: row.get(2)? }),
    )
    .optional()
}

/// What rendering a photo among the resources of an asset needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub sha256: Sha256,
    /// exiftool's JSON object.
    pub metadata: String,
    pub raw: RawProcess,
}

/// `resource` when it belongs to `asset` and is a photo that could be read.
pub fn picture(conn: &Connection, asset: Uuid, resource: Uuid) -> rusqlite::Result<Option<Picture>> {
    conn.query_row(
        concat!(
            "SELECT r.blob_sha256, r.metadata, ",
            raw_process!(),
            " FROM resources r JOIN assets a ON a.id = r.asset_id \
             WHERE r.id = ?1 AND a.id = ?2 AND r.kind = 'image' AND r.metadata IS NOT NULL",
        ),
        (resource.to_string(), asset.to_string()),
        |row| {
            Ok(Picture {
                sha256: super::assets::sha256(row, 0)?,
                metadata: row.get(1)?,
                raw: super::raws::process(row, 2)?,
            })
        },
    )
    .optional()
}

pub fn role_name(role: ResourceRole) -> &'static str {
    match role {
        ResourceRole::Photo => "photo",
        ResourceRole::Video => "video",
        ResourceRole::Audio => "audio",
        ResourceRole::AlternatePhoto => "alternate_photo",
        ResourceRole::FullSizePhoto => "full_size_photo",
        ResourceRole::FullSizeVideo => "full_size_video",
        ResourceRole::PairedVideo => "paired_video",
        ResourceRole::FullSizePairedVideo => "full_size_paired_video",
        ResourceRole::AdjustmentData => "adjustment_data",
        ResourceRole::AdjustmentBasePhoto => "adjustment_base_photo",
        ResourceRole::AdjustmentBaseVideo => "adjustment_base_video",
        ResourceRole::AdjustmentBasePairedVideo => "adjustment_base_paired_video",
        ResourceRole::PhotoProxy => "photo_proxy",
        ResourceRole::Sidecar => "sidecar",
    }
}

pub fn kind_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
    }
}
