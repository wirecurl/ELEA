//! Links that show an album to people without an account. A link shows what the album's owner sees in it now, so it
//! follows every change of the album, and it stops working once it expires, is revoked or its owner is disabled.

use base64ct::{Base64, Encoding};
use elea_protocol::{AlbumLink, Change, PublicAlbum, PublicAsset};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::albums::shown;
use super::assets::{LIVE_PHOTO, asset_kind, capture, optional_unsigned};
use super::edits::shown;
use super::{next_seq, time, uuid};
use crate::auth::token::TokenHash;

/// How long a visitor who entered a link's password may go on without entering it again, in seconds.
pub const GRANT_LIFETIME: i64 = 12 * 60 * 60;

const COLUMNS: &str = "id, label, created_at, expires_at, password_hash IS NOT NULL, allow_downloads";

fn link(row: &Row<'_>) -> rusqlite::Result<AlbumLink> {
    Ok(AlbumLink {
        id: uuid(row, 0)?,
        label: row.get(1)?,
        created_at: time(row, 2)?,
        expires_at: row.get::<_, Option<i64>>(3)?.map(|_| time(row, 3)).transpose()?,
        has_password: row.get(4)?,
        allow_downloads: row.get(5)?,
    })
}

/// A link to be stored.
#[derive(Debug, Clone, Copy)]
pub struct NewLink<'a> {
    pub album: Uuid,
    pub token: TokenHash,
    pub label: Option<&'a str>,
    pub password_hash: Option<&'a str>,
    pub expires_at: Option<i64>,
    pub allow_downloads: bool,
}

pub fn create(conn: &Connection, owner: Uuid, new: &NewLink<'_>, now: i64) -> rusqlite::Result<AlbumLink> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO album_links (id, album_id, token_hash, label, password_hash, allow_downloads, expires_at, \
           created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            id.to_string(),
            new.album.to_string(),
            new.token,
            new.label,
            new.password_hash,
            new.allow_downloads,
            new.expires_at,
            now,
        ),
    )?;
    touch(conn, owner)?;
    conn.query_row(&format!("SELECT {COLUMNS} FROM album_links WHERE id = ?1"), [id.to_string()], link)
}

/// The album's links, newest first.
pub fn list(conn: &Connection, album: Uuid) -> rusqlite::Result<Vec<AlbumLink>> {
    let mut statement = conn
        .prepare(&format!("SELECT {COLUMNS} FROM album_links WHERE album_id = ?1 ORDER BY created_at DESC, id DESC"))?;
    statement.query_map([album.to_string()], link)?.collect()
}

pub fn get(conn: &Connection, album: Uuid, id: Uuid) -> rusqlite::Result<Option<AlbumLink>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM album_links WHERE id = ?1 AND album_id = ?2"),
        (id.to_string(), album.to_string()),
        link,
    )
    .optional()
}

/// What an update changes.
#[derive(Debug, Clone, Copy)]
pub struct Update<'a> {
    pub label: Change<&'a str>,
    pub expires_at: Change<i64>,
    pub password_hash: Change<&'a str>,
    pub allow_downloads: Option<bool>,
}

/// Changes a link of `album`; `None` when it has no such link. A new password, or none, ends what visitors were
/// granted with the old one. Only a change that changes something moves the owner's sequence number.
pub fn update(
    conn: &Connection,
    owner: Uuid,
    album: Uuid,
    id: Uuid,
    update: &Update<'_>,
) -> rusqlite::Result<Option<AlbumLink>> {
    let current = conn
        .query_row(
            "SELECT label, expires_at, password_hash, allow_downloads FROM album_links WHERE id = ?1 AND album_id = ?2",
            (id.to_string(), album.to_string()),
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((label, expires_at, password_hash, allow_downloads)) = current else {
        return Ok(None);
    };
    let password_changed = match update.password_hash {
        Change::Keep => false,
        Change::Remove => password_hash.is_some(),
        Change::Set(_) => true,
    };
    let next_label = changed(update.label, label.as_deref());
    let next_expiry = changed(update.expires_at, expires_at);
    let next_downloads = update.allow_downloads.unwrap_or(allow_downloads);
    if next_label == label.as_deref()
        && next_expiry == expires_at
        && next_downloads == allow_downloads
        && !password_changed
    {
        return get(conn, album, id);
    }
    if password_changed {
        conn.execute("DELETE FROM album_link_grants WHERE link_id = ?1", [id.to_string()])?;
    }
    conn.execute(
        "UPDATE album_links SET label = ?1, expires_at = ?2, password_hash = ?3, allow_downloads = ?4 WHERE id = ?5",
        (
            next_label,
            next_expiry,
            changed(update.password_hash, password_hash.as_deref()),
            next_downloads,
            id.to_string(),
        ),
    )?;
    touch(conn, owner)?;
    get(conn, album, id)
}

fn changed<T>(change: Change<T>, current: Option<T>) -> Option<T> {
    match change {
        Change::Keep => current,
        Change::Remove => None,
        Change::Set(value) => Some(value),
    }
}

/// Revokes a link of `album`; `false` when it has no such link.
pub fn delete(conn: &Connection, owner: Uuid, album: Uuid, id: Uuid) -> rusqlite::Result<bool> {
    let deleted =
        conn.execute("DELETE FROM album_links WHERE id = ?1 AND album_id = ?2", (id.to_string(), album.to_string()))?;
    if deleted > 0 {
        touch(conn, owner)?;
    }
    Ok(deleted > 0)
}

/// Marks the owner's links changed, so the owner's other clients fetch them again.
fn touch(conn: &Connection, owner: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE users SET album_links_seq = ?1 WHERE id = ?2", (next_seq(conn)?, owner.to_string()))?;
    Ok(())
}

/// A link that works: not expired, its owner enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub id: Uuid,
    pub album: Uuid,
    pub owner: Uuid,
    pub password_hash: Option<String>,
    pub allow_downloads: bool,
}

/// The link a token opens, unless it expired or its owner is disabled.
pub fn find_live(conn: &Connection, token: TokenHash, now: i64) -> rusqlite::Result<Option<Live>> {
    conn.query_row(
        "SELECT l.id, l.album_id, al.user_id, l.password_hash, l.allow_downloads \
         FROM album_links l JOIN albums al ON al.id = l.album_id JOIN users u ON u.id = al.user_id \
         WHERE l.token_hash = ?1 AND (l.expires_at IS NULL OR l.expires_at > ?2) AND u.disabled_at IS NULL",
        (token, now),
        |row| {
            Ok(Live {
                id: uuid(row, 0)?,
                album: uuid(row, 1)?,
                owner: uuid(row, 2)?,
                password_hash: row.get(3)?,
                allow_downloads: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Records that the visitor holding `token` entered the link's password. Grants that ran out are removed on the way.
pub fn grant(conn: &Connection, link: Uuid, token: TokenHash, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM album_link_grants WHERE expires_at <= ?1", [now])?;
    conn.execute(
        "INSERT INTO album_link_grants (token_hash, link_id, expires_at) VALUES (?1, ?2, ?3)",
        (token, link.to_string(), now + GRANT_LIFETIME),
    )?;
    Ok(())
}

/// Whether one of `tokens` holds a grant for the link that has not run out.
pub fn is_granted(conn: &Connection, link: Uuid, tokens: &[TokenHash], now: i64) -> rusqlite::Result<bool> {
    let mut statement = conn.prepare(
        "SELECT EXISTS (SELECT 1 FROM album_link_grants WHERE token_hash = ?1 AND link_id = ?2 AND expires_at > ?3)",
    )?;
    for token in tokens {
        if statement.query_row((token, link.to_string(), now), |row| row.get::<_, bool>(0))? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The album as the link shows it.
pub fn album(conn: &Connection, link: &Live) -> rusqlite::Result<PublicAlbum> {
    conn.query_row(
        &format!("SELECT al.name, (SELECT count(*) FROM {}) FROM albums al WHERE al.id = ?2", shown("?2")),
        (link.owner.to_string(), link.album.to_string()),
        |row| Ok(PublicAlbum { title: row.get(0)?, asset_count: row.get(1)?, allow_downloads: link.allow_downloads }),
    )
}

/// Up to `limit` of the assets the link shows, a photo whose edit is not drawn yet without a thumbhash, after skipping `offset`, in the album's order, and whether more follow.
pub fn assets(conn: &Connection, link: &Live, offset: u32, limit: u16) -> rusqlite::Result<(Vec<PublicAsset>, bool)> {
    let mut statement = conn.prepare(&format!(
        "SELECT a.id, a.kind, a.captured_local, a.captured_nanos, a.captured_offset, a.capture_source, {width}, \
           {height}, a.duration_ms, \
           iif(EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id AND e.state <> 'ready'), NULL, {thumbhash}), \
           {LIVE_PHOTO} AND NOT EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id) \
         FROM {} \
         ORDER BY a.captured_local IS NULL, a.captured_local, a.captured_nanos, a.id LIMIT ?3 OFFSET ?4",
        shown("?2"),
        width = shown!("width"),
        height = shown!("height"),
        thumbhash = shown!("thumbhash"),
    ))?;
    let mut assets = statement
        .query_map((link.owner.to_string(), link.album.to_string(), i64::from(limit) + 1, offset), public_asset)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = assets.len() > usize::from(limit);
    assets.truncate(usize::from(limit));
    Ok((assets, has_more))
}

fn public_asset(row: &Row<'_>) -> rusqlite::Result<PublicAsset> {
    Ok(PublicAsset {
        id: uuid(row, 0)?,
        kind: asset_kind(row, 1)?,
        captured_local: capture(row, 2)?.map(|capture| capture.local),
        width: row.get(6)?,
        height: row.get(7)?,
        duration_ms: optional_unsigned(row, 8)?,
        thumbhash: row.get::<_, Option<Vec<u8>>>(9)?.map(|bytes| Base64::encode_string(&bytes)),
        live_photo: row.get(10)?,
    })
}

/// Whether the link shows the asset: it is in the album, outside the trash, and the owner sees it.
pub fn shows(conn: &Connection, link: &Live, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {} AND a.id = ?3)", shown("?2")),
        (link.owner.to_string(), link.album.to_string(), asset.to_string()),
        |row| row.get(0),
    )
}
