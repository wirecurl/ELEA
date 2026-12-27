//! What is written in photos, as `elea-ml` read it, and about them. The database keeps the full-text index over it itself.

use std::collections::HashMap;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{unsigned, uuid};
use crate::text::{Line, indexed};

/// Up to `limit` photos outside the trash with a preview `model` has not read, the newest first, each with the
/// thumbhash of what it shows.
pub fn unread(conn: &Connection, model: &str, limit: u32) -> rusqlite::Result<Vec<(Uuid, Vec<u8>)>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.thumbhash FROM assets a WHERE a.kind = 'image' AND a.thumbhash IS NOT NULL \
         AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM photo_texts t WHERE t.asset_id = a.id AND t.model = ?1) \
         ORDER BY a.id DESC LIMIT ?2",
    )?;
    statement.query_map((model, limit), |row| Ok((uuid(row, 0)?, row.get(1)?)))?.collect()
}

/// A photo `model` could read before.
pub fn readable(conn: &Connection, model: &str) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        "SELECT t.asset_id FROM photo_texts t JOIN assets a ON a.id = t.asset_id \
         WHERE t.model = ?1 AND t.lines IS NOT NULL AND a.thumbhash IS NOT NULL ORDER BY t.id DESC LIMIT 1",
        [model],
        |row| uuid(row, 0),
    )
    .optional()
}

/// How far reading the photos is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub read: u64,
    pub total: u64,
}

pub fn progress(conn: &Connection, model: &str) -> rusqlite::Result<Progress> {
    conn.query_row(
        "SELECT count(t.asset_id), count(*) FROM assets a \
         LEFT JOIN photo_texts t ON t.asset_id = a.id AND t.model = ?1 \
         WHERE a.kind = 'image' AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL",
        [model],
        |row| Ok(Progress { read: unsigned(0, row.get(0)?)?, total: unsigned(1, row.get(1)?)? }),
    )
}

/// How many photos have text, whichever models read it.
pub fn count(conn: &Connection) -> rusqlite::Result<u64> {
    conn.query_row("SELECT count(*) FROM photo_texts WHERE words IS NOT NULL", [], |row| unsigned(0, row.get(0)?))
}

/// Stores what `model` read in `asset` while it showed the picture with `thumbhash`, `None` when it could not read it;
/// a photo that shows another picture by now is read again.
pub fn record(
    conn: &Connection,
    model: &str,
    asset: Uuid,
    thumbhash: &[u8],
    lines: Option<&[Line]>,
    now: i64,
) -> rusqlite::Result<()> {
    let id = asset.to_string();
    let shown: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM assets WHERE id = ?1 AND thumbhash = ?2)",
        (&id, thumbhash),
        |row| row.get(0),
    )?;
    if !shown {
        return Ok(());
    }
    forget(conn, asset)?;
    let json = lines
        .map(serde_json::to_string)
        .transpose()
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let (words, joined) = lines.and_then(indexed).map(|index| (index.words, index.joined)).unzip();
    conn.execute(
        "INSERT INTO photo_texts (asset_id, model, lines, words, joined, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (id, model, json, words, joined, now),
    )?;
    Ok(())
}

/// Forgets what is written in `asset`, as when it is purged or shows another picture.
pub fn forget(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM photo_texts WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Forgets what is written in every photo.
pub fn forget_all(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM photo_texts", [])?;
    Ok(())
}

/// Gives each copy of `pairs` the text of its original.
pub(super) fn copy(conn: &Connection, pairs: &[(Uuid, Uuid)]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "INSERT INTO photo_texts (asset_id, model, lines, words, joined, created_at) \
         SELECT ?2, model, lines, words, joined, created_at FROM photo_texts WHERE asset_id = ?1",
    )?;
    for (original, copy) in pairs {
        statement.execute((original.to_string(), copy.to_string()))?;
    }
    Ok(())
}

/// The lines in each of `assets` that has some, in fractions of their untouched files.
pub fn lines(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<HashMap<Uuid, Vec<Line>>> {
    let ids = serde_json::to_string(assets).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let mut statement = conn.prepare(
        "SELECT t.asset_id, t.lines FROM json_each(?1) j JOIN photo_texts t ON t.asset_id = j.value \
         WHERE t.words IS NOT NULL",
    )?;
    statement.query_map([ids], |row| Ok((uuid(row, 0)?, parsed(row, 1)?)))?.collect()
}

/// What names an asset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Named {
    pub caption: Option<String>,
    /// Of the original files a user knows it by.
    pub files: Vec<String>,
    pub cameras: Vec<String>,
    pub keywords: Vec<String>,
}

/// What names each of `assets`.
pub fn named(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<HashMap<Uuid, Named>> {
    let ids = serde_json::to_string(assets).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    // The files as in the view `file_words`. A model that names its maker stands alone, as in the apps.
    let mut statement = conn.prepare(
        "SELECT a.id, a.caption, r.original_filename, iif(instr(lower(r.camera_model), lower(r.camera_make)) = 1, \
           r.camera_model, nullif(concat_ws(' ', r.camera_make, r.camera_model), '')) \
         FROM json_each(?1) j JOIN assets a ON a.id = j.value LEFT JOIN resources r ON r.asset_id = a.id \
           AND r.role IN ('photo', 'video', 'alternate_photo') \
         ORDER BY r.id IS NOT a.primary_resource_id, r.id",
    )?;
    let mut named: HashMap<Uuid, Named> = HashMap::new();
    let mut rows = statement.query([&ids])?;
    while let Some(row) = rows.next()? {
        let entry = named.entry(uuid(row, 0)?).or_default();
        entry.caption = row.get(1)?;
        for (names, name) in [(&mut entry.files, row.get::<_, Option<String>>(2)?), (&mut entry.cameras, row.get(3)?)] {
            names.extend(name.filter(|name| !names.contains(name)));
        }
    }
    let mut statement = conn.prepare(
        "SELECT k.asset_id, k.name FROM json_each(?1) j \
         JOIN asset_keywords k ON k.asset_id = j.value AND k.belongs = 1 ORDER BY k.asset_id, k.key",
    )?;
    let mut rows = statement.query([&ids])?;
    while let Some(row) = rows.next()? {
        named.entry(uuid(row, 0)?).or_default().keywords.push(row.get(1)?);
    }
    Ok(named)
}

fn parsed(row: &Row<'_>, index: usize) -> rusqlite::Result<Vec<Line>> {
    let json: String = row.get(index)?;
    serde_json::from_str(&json)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}
