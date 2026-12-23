//! Albums belong to a user and hold any asset the user sees. Lists leave out assets in the trash and those the user
//! no longer sees; their entries stay, so an asset that becomes visible again is back in its albums.

use base64ct::{Base64, Encoding};
use elea_protocol::{Album, AssetSummary};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::SUMMARY;
use super::edits;
use super::{next_seq, time, uuid};
use crate::error::Error;

/// The entries of the album `album` names that user `?1` sees and that are not in the trash, as `e` and `a`.
pub(super) fn shown(album: &str) -> String {
    format!(
        "album_assets e JOIN assets a ON a.id = e.asset_id \
         JOIN library_members m ON m.library_id = a.library_id AND m.user_id = ?1 \
         WHERE e.album_id = {album} AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL"
    )
}

pub fn create(conn: &Connection, user: Uuid, album: Uuid, name: &str, now: i64) -> Result<(), Error> {
    let added = conn.execute(
        "INSERT INTO albums (id, user_id, name, created_at, seq) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
        (album.to_string(), user.to_string(), name, now, next_seq(conn)?),
    )?;
    if added == 0 {
        return Err(Error::conflict("album_exists", "an album with this id exists"));
    }
    Ok(())
}

/// Refuses with `album_not_found` unless the album is one of `user`'s.
pub fn check_owned(conn: &Connection, user: Uuid, album: Uuid) -> Result<(), Error> {
    let owned: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM albums WHERE id = ?1 AND user_id = ?2)",
        (album.to_string(), user.to_string()),
        |row| row.get(0),
    )?;
    if owned { Ok(()) } else { Err(Error::not_found("album_not_found")) }
}

pub fn name(conn: &Connection, album: Uuid) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT name FROM albums WHERE id = ?1", [album.to_string()], |row| row.get(0)).optional()
}

pub fn rename(conn: &Connection, album: Uuid, name: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE albums SET name = ?1, seq = ?2 WHERE id = ?3 AND name IS NOT ?1",
        (name, next_seq(conn)?, album.to_string()),
    )?;
    Ok(())
}

/// Deletes the album with its entries and records the deletion for sync. An album copied from Immich stays deleted.
pub fn delete(conn: &Connection, user: Uuid, album: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM album_assets WHERE album_id = ?1", [album.to_string()])?;
    conn.execute("UPDATE immich_albums SET album_id = NULL WHERE album_id = ?1", [album.to_string()])?;
    conn.execute("DELETE FROM albums WHERE id = ?1", [album.to_string()])?;
    conn.execute(
        "INSERT INTO album_deletions (album_id, user_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
        (album.to_string(), user.to_string(), next_seq(conn)?, now),
    )?;
    Ok(())
}

/// Adds the assets that are not in the album yet.
pub fn add(conn: &Connection, album: Uuid, assets: &[Uuid], now: i64) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let mut statement = conn.prepare(
        "INSERT INTO album_assets (album_id, asset_id, added_at, seq) VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
    )?;
    for asset in assets {
        statement.execute((album.to_string(), asset.to_string(), now, seq))?;
    }
    Ok(())
}

/// Takes the assets out of the album, recording for sync each that was in it.
pub fn remove(conn: &Connection, user: Uuid, album: Uuid, assets: &[Uuid], now: i64) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let mut delete = conn.prepare("DELETE FROM album_assets WHERE album_id = ?1 AND asset_id = ?2")?;
    let mut record = conn.prepare(
        "INSERT INTO album_departures (album_id, asset_id, user_id, seq, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for asset in assets {
        if delete.execute((album.to_string(), asset.to_string()))? > 0 {
            record.execute((album.to_string(), asset.to_string(), user.to_string(), seq, now))?;
        }
    }
    Ok(())
}

/// The user's albums, newest first.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Album>> {
    let shown = shown("al.id");
    let mut statement = conn.prepare(&format!(
        "SELECT al.id, al.name, al.created_at, (SELECT count(*) FROM {shown}), \
           (SELECT e.asset_id FROM {shown} ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1), \
           (SELECT {thumbhash} FROM {shown} ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1) \
         FROM albums al WHERE al.user_id = ?1 ORDER BY al.created_at DESC, al.id DESC",
        thumbhash = edits::shown!("thumbhash"),
    ))?;
    statement
        .query_map([user.to_string()], |row| {
            Ok(Album {
                id: uuid(row, 0)?,
                name: row.get(1)?,
                created_at: time(row, 2)?,
                asset_count: row.get(3)?,
                cover_asset_id: row.get::<_, Option<String>>(4)?.map(|_| uuid(row, 4)).transpose()?,
                cover_thumbhash: row.get::<_, Option<Vec<u8>>>(5)?.map(|bytes| Base64::encode_string(&bytes)),
            })
        })?
        .collect()
}

/// Up to `limit` of the album's assets after skipping `offset`, by capture time, and whether more follow.
pub fn assets(
    conn: &Connection,
    user: Uuid,
    album: Uuid,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<(Vec<AssetSummary>, bool)> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SUMMARY} FROM {} \
         ORDER BY a.captured_local IS NULL, a.captured_local, a.captured_nanos, a.id LIMIT ?3 OFFSET ?4",
        shown("?2")
    ))?;
    let mut assets = statement
        .query_map((user.to_string(), album.to_string(), i64::from(limit) + 1, offset), super::assets::summary)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = assets.len() > usize::from(limit);
    assets.truncate(usize::from(limit));
    for asset in &mut assets {
        super::assets::add_resources(conn, asset)?;
    }
    Ok((assets, has_more))
}
