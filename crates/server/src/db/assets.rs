use elea_media::MediaKind;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::next_seq;
use crate::storage::Sha256;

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
