//! The QR codes in photos, as `elea-ml` read them. That a photo has some is a trait of it.

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::touch;
use super::uuid;
use crate::codes::Code;

/// Up to `limit` photos outside the trash with a preview `reader` has not looked at, the newest first, each with the
/// thumbhash of what it shows.
pub fn unread(conn: &Connection, reader: &str, limit: u32) -> rusqlite::Result<Vec<(Uuid, Vec<u8>)>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.thumbhash FROM assets a WHERE a.kind = 'image' AND a.thumbhash IS NOT NULL \
         AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM photo_codes c WHERE c.asset_id = a.id AND c.model = ?1) \
         ORDER BY a.id DESC LIMIT ?2",
    )?;
    statement.query_map((reader, limit), |row| Ok((uuid(row, 0)?, row.get(1)?)))?.collect()
}

/// A photo `reader` could look at before.
pub fn readable(conn: &Connection, reader: &str) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        "SELECT c.asset_id FROM photo_codes c JOIN assets a ON a.id = c.asset_id \
         WHERE c.model = ?1 AND c.codes IS NOT NULL AND a.thumbhash IS NOT NULL LIMIT 1",
        [reader],
        |row| uuid(row, 0),
    )
    .optional()
}

/// Stores what `reader` read in `asset` while it showed the picture with `thumbhash`, `None` when it could not look at
/// it; a photo that shows another picture by now is looked at again.
pub fn record(
    conn: &Connection,
    reader: &str,
    asset: Uuid,
    thumbhash: &[u8],
    codes: Option<&[Code]>,
) -> rusqlite::Result<()> {
    let id = asset.to_string();
    let json = codes
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let recorded = conn.execute(
        "INSERT OR REPLACE INTO photo_codes (asset_id, model, codes) \
         SELECT id, ?2, ?3 FROM assets WHERE id = ?1 AND thumbhash = ?4",
        (&id, reader, json, thumbhash),
    )?;
    if recorded == 0 {
        return Ok(());
    }
    let changed = if codes.is_some_and(|codes| !codes.is_empty()) {
        conn.execute("INSERT INTO asset_traits (trait, asset_id) VALUES ('qr_code', ?1) ON CONFLICT DO NOTHING", [&id])?
    } else {
        conn.execute("DELETE FROM asset_traits WHERE trait = 'qr_code' AND asset_id = ?1", [&id])?
    };
    if changed > 0 {
        touch(conn, asset)?;
    }
    Ok(())
}

/// The codes in `asset`, in fractions of its untouched file.
pub fn of(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Code>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT codes FROM photo_codes WHERE asset_id = ?1 AND codes IS NOT NULL",
            [asset.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    json.map_or_else(
        || Ok(Vec::new()),
        |json| {
            serde_json::from_str(&json)
                .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
        },
    )
}

/// Has `asset` looked at again once its picture was rendered. That it has a code holds until then, unless it is
/// `another` picture.
pub fn rescan(conn: &Connection, asset: Uuid, another: bool) -> rusqlite::Result<()> {
    let id = asset.to_string();
    conn.execute("DELETE FROM photo_codes WHERE asset_id = ?1", [&id])?;
    if another && conn.execute("DELETE FROM asset_traits WHERE trait = 'qr_code' AND asset_id = ?1", [&id])? > 0 {
        touch(conn, asset)?;
    }
    Ok(())
}

/// Gives the `copy` of an asset the codes in it.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO photo_codes (asset_id, model, codes) \
         SELECT ?2, model, codes FROM photo_codes WHERE asset_id = ?1",
        (asset.to_string(), copy.to_string()),
    )?;
    Ok(())
}
