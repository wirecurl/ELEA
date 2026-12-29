//! Links that show an album to people without an account. A link shows what the album's owner sees in it now, so it
//! follows every change of the album, and it stops working once it expires, is revoked or its owner is disabled.

use elea_protocol::{AlbumLink, AssetKind, Change, GuestAdding, LinkAccess, PublicAlbum, PublicAsset};
use jiff::Timestamp;
use jiff::tz::Offset;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::album_access::{Source, picture, picture_columns, selection, source};
use super::albums::BY_CAPTURE;
use super::assets::asset_kind;
use super::sight::join_seen_by;
use super::{next_seq, time, unknown, uuid};
use crate::auth::token::TokenHash;

/// How long a visitor who entered a link's password may go on without entering it again, in seconds.
pub const GRANT_LIFETIME: i64 = 12 * 60 * 60;

const COLUMNS: &str =
    "id, label, created_at, expires_at, password_hash IS NOT NULL, allow_downloads, access, originals";

fn stored(access: LinkAccess) -> &'static str {
    match access {
        LinkAccess::View => "view",
        LinkAccess::ViewAndAdd => "view_and_add",
        LinkAccess::Add => "add",
    }
}

fn access(row: &Row<'_>, index: usize) -> rusqlite::Result<LinkAccess> {
    let text: String = row.get(index)?;
    match text.as_str() {
        "view" => Ok(LinkAccess::View),
        "view_and_add" => Ok(LinkAccess::ViewAndAdd),
        "add" => Ok(LinkAccess::Add),
        _ => Err(unknown(index, &text)),
    }
}

fn link(row: &Row<'_>) -> rusqlite::Result<AlbumLink> {
    Ok(AlbumLink {
        id: uuid(row, 0)?,
        label: row.get(1)?,
        created_at: time(row, 2)?,
        expires_at: row.get::<_, Option<i64>>(3)?.map(|_| time(row, 3)).transpose()?,
        has_password: row.get(4)?,
        allow_downloads: row.get(5)?,
        access: access(row, 6)?,
        originals: row.get(7)?,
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
    pub originals: bool,
    pub access: LinkAccess,
}

pub fn create(conn: &Connection, owner: Uuid, new: &NewLink<'_>, now: i64) -> rusqlite::Result<AlbumLink> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO album_links (id, album_id, token_hash, label, password_hash, allow_downloads, expires_at, \
           created_at, access, originals) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            id.to_string(),
            new.album.to_string(),
            new.token,
            new.label,
            new.password_hash,
            new.allow_downloads,
            new.expires_at,
            now,
            stored(new.access),
            new.originals,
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
    pub originals: Option<bool>,
    pub access: Option<LinkAccess>,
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
            "SELECT label, expires_at, password_hash, allow_downloads, access, originals FROM album_links \
             WHERE id = ?1 AND album_id = ?2",
            (id.to_string(), album.to_string()),
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, bool>(3)?,
                    access(row, 4)?,
                    row.get::<_, bool>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((label, expires_at, password_hash, allow_downloads, access, originals)) = current else {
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
    let next_access = update.access.unwrap_or(access);
    let next_originals = update.originals.unwrap_or(originals);
    if next_label == label.as_deref()
        && next_expiry == expires_at
        && next_downloads == allow_downloads
        && next_access == access
        && next_originals == originals
        && !password_changed
    {
        return get(conn, album, id);
    }
    if password_changed {
        conn.execute("DELETE FROM album_link_grants WHERE link_id = ?1", [id.to_string()])?;
    }
    conn.execute(
        "UPDATE album_links SET label = ?1, expires_at = ?2, password_hash = ?3, allow_downloads = ?4, access = ?5, \
           originals = ?6 WHERE id = ?7",
        (
            next_label,
            next_expiry,
            changed(update.password_hash, password_hash.as_deref()),
            next_downloads,
            stored(next_access),
            next_originals,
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
    /// Downloads are the originals, with all that their files tell.
    pub originals: bool,
    pub access: LinkAccess,
    /// Guests may add: the link is for that, and an admin lets links be.
    pub adds: bool,
}

/// Whether album `album` is shown by a link at the time `now`.
pub(super) fn linked(album: &str, now: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM album_links l WHERE l.album_id = {album} AND l.access <> 'add' \
           AND (l.expires_at IS NULL OR l.expires_at > {now}))"
    )
}

/// The link a token opens, unless it expired or its owner is disabled.
pub fn find_live(conn: &Connection, token: TokenHash, now: i64) -> rusqlite::Result<Option<Live>> {
    conn.query_row(
        "SELECT l.id, l.album_id, al.user_id, l.password_hash, l.allow_downloads, l.access, \
           (SELECT guests_may_add FROM settings WHERE id = 1), l.originals \
         FROM album_links l JOIN albums al ON al.id = l.album_id JOIN users u ON u.id = al.user_id \
         WHERE l.token_hash = ?1 AND (l.expires_at IS NULL OR l.expires_at > ?2) AND u.disabled_at IS NULL",
        (token, now),
        |row| {
            let access = access(row, 5)?;
            Ok(Live {
                id: uuid(row, 0)?,
                album: uuid(row, 1)?,
                owner: uuid(row, 2)?,
                password_hash: row.get(3)?,
                allow_downloads: row.get(4)?,
                originals: row.get(7)?,
                access,
                adds: access.adds() && row.get(6)?,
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

/// What the link shows, unless it is only for adding: what is in the album, outside the trash and in a library of the
/// owner's. What members of a shared album added of theirs is not the owner's to give away.
fn shown(conn: &Connection, link: &Live) -> rusqlite::Result<Source> {
    if !link.access.shows() {
        return Ok(Source { from: "assets a WHERE 0".to_owned(), params: Vec::new() });
    }
    if selection(conn, link.album)?.is_some() {
        return source(conn, link.owner, link.album);
    }
    let from = concat!(
        "album_assets e JOIN assets a ON a.id = e.asset_id ",
        join_seen_by!("a", "?1"),
        " WHERE e.album_id = ?2 AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL",
    );
    let params = vec![("?1", Value::Text(link.owner.to_string())), ("?2", Value::Text(link.album.to_string()))];
    Ok(Source { from: from.to_owned(), params })
}

/// The album as the link shows it, with `adding` when guests may add to it.
pub fn album(conn: &Connection, link: &Live, adding: GuestAdding) -> rusqlite::Result<PublicAlbum> {
    let asset_count = if link.access.shows() {
        let Source { from, params } = shown(conn, link)?;
        Some(conn.query_row(&format!("SELECT count(*) FROM {from}"), &*params, |row| row.get(0))?)
    } else {
        None
    };
    let title = conn.query_row("SELECT name FROM albums WHERE id = ?1", [link.album.to_string()], |row| row.get(0))?;
    Ok(PublicAlbum {
        title,
        asset_count,
        allow_downloads: link.allow_downloads && link.access.shows(),
        adding: link.adds.then_some(adding),
    })
}

/// Up to `limit` of the assets the link shows after skipping `offset`, in the album's order, and whether more follow.
pub fn assets(conn: &Connection, link: &Live, offset: u32, limit: u16) -> rusqlite::Result<(Vec<PublicAsset>, bool)> {
    let Source { from, mut params } = shown(conn, link)?;
    params.extend([(":limit", Value::Integer(i64::from(limit) + 1)), (":offset", Value::Integer(i64::from(offset)))]);
    let mut statement = conn.prepare(&format!(
        "SELECT {} FROM {from} ORDER BY {BY_CAPTURE} LIMIT :limit OFFSET :offset",
        picture_columns(),
    ))?;
    let mut assets = statement.query_map(&*params, |row| picture(row, 0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = assets.len() > usize::from(limit);
    assets.truncate(usize::from(limit));
    Ok((assets, has_more))
}

/// What a download of the asset is called, without its extension: when it was taken by the clock there, and which of
/// those that is which the link shows of that second. `None` when the link does not show the asset.
pub fn download_name(conn: &Connection, link: &Live, asset: Uuid) -> rusqlite::Result<Option<String>> {
    let Source { from, params } = shown(conn, link)?;
    let columns = "a.captured_local, a.captured_nanos, a.kind";
    let mut of_asset = params.clone();
    of_asset.push((":asset", Value::Text(asset.to_string())));
    let found = conn
        .query_row(&format!("SELECT {columns} FROM {from} AND a.id = :asset"), &*of_asset, |row| {
            Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?, asset_kind(row, 2)?))
        })
        .optional()?;
    let Some((taken, nanos, kind)) = found else { return Ok(None) };
    let mut up_to_it = params;
    up_to_it.extend([
        (":asset", Value::Text(asset.to_string())),
        (":taken", taken.into()),
        (":nanos", nanos.unwrap_or_default().into()),
    ]);
    let position: i64 = conn.query_row(
        &format!(
            "SELECT count(*) FROM {from} AND a.captured_local IS :taken \
               AND (ifnull(a.captured_nanos, 0), a.id) <= (:nanos, :asset)"
        ),
        &*up_to_it,
        |row| row.get(0),
    )?;
    let taken = taken.and_then(|seconds| Timestamp::from_second(seconds).ok());
    let name = match (taken, kind) {
        (Some(taken), _) => Offset::UTC.to_datetime(taken).strftime("%Y-%m-%d_%H-%M-%S").to_string(),
        (None, AssetKind::Image) => "photo".to_owned(),
        (None, AssetKind::Video) => "video".to_owned(),
    };
    Ok(Some(if position > 1 { format!("{name}_{position}") } else { name }))
}

/// Whether the link shows the asset.
pub fn shows(conn: &Connection, link: &Live, asset: Uuid) -> rusqlite::Result<bool> {
    let Source { from, mut params } = shown(conn, link)?;
    params.push((":asset", Value::Text(asset.to_string())));
    conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {from} AND a.id = :asset)"), &*params, |row| row.get(0))
}
