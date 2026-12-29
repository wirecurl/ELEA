//! Who sees what in an album. A user reaches an album as its owner or as somebody the owner shares it with, and through
//! it assets of libraries they do not belong to. This second way to an asset, beside the libraries' members, is decided
//! here alone: nothing else in the server takes an album for a reason to show an asset to a user.
//!
//! An entry shows while whoever added it still belongs to the album, is enabled and sees the asset in one of their own
//! libraries, and to a user who sees the asset in theirs in any case. Assets in the trash never show, nor do those the
//! user hid from themselves, whoever vouches for them.
//!
//! A smart album has no entries: it shows everybody what its criteria match with the eyes of its owner, who alone
//! vouches for it.

use axum::http::StatusCode;
use base64ct::{Base64, Encoding};
use elea_protocol::{AlbumRole, PublicAsset};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::album_rules::{self, Params, Selection};
use super::assets::{LIVE_PHOTO, asset_kind, capture, optional_unsigned};
use super::edits::shown;
use super::sight::{hidden_by, seen_by, seen_by_enabled};
use super::{albums, unknown, uuid};
use crate::error::Error;

/// Whether user `?1` sees asset `a` in one of their own libraries.
pub(super) const IN_LIBRARY: &str = seen_by!("a", "?1");

/// Whether user `?1` hid asset `a`.
const HIDDEN: &str = hidden_by!("a.id", "?1");

/// Whether the one who added entry `e` of album `s` vouches for its asset `a`.
const VOUCHED: &str = concat!(
    seen_by_enabled!("a", "e.added_by"),
    " AND (e.added_by = s.user_id \
       OR EXISTS (SELECT 1 FROM album_members p WHERE p.album_id = s.id AND p.user_id = e.added_by))"
);

/// Whether user `?1` owns album `s`, or is one of its members while the owner is enabled.
pub(super) const BELONGS: &str = "(s.user_id = ?1 OR EXISTS (SELECT 1 FROM album_members p JOIN users o ON o.id = s.user_id \
     WHERE p.album_id = s.id AND p.user_id = ?1 AND o.disabled_at IS NULL))";

/// What user `?1` is shown of the album `album` names that is filled by hand: the entries as `e`, their assets as `a` and
/// the album as `s`. Nothing for a user the album is not shared with, and of a smart album.
pub(super) fn shown(album: &str) -> String {
    format!(
        "album_assets e JOIN albums s ON s.id = e.album_id JOIN assets a ON a.id = e.asset_id \
         WHERE e.album_id = {album} AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL \
           AND {BELONGS} AND NOT {HIDDEN} AND ({IN_LIBRARY} OR ({VOUCHED}))"
    )
}

/// Assets as `a`, the source of a statement up to its condition, with the parameters it takes.
pub(super) struct Source {
    pub from: String,
    pub params: Params,
}

/// What `user` is shown of the album. The statement may take more parameters, by names that come after `from`: SQLite
/// would give one before it the number of `?1`.
pub(super) fn source(conn: &Connection, user: Uuid, album: Uuid) -> rusqlite::Result<Source> {
    let mut params = vec![("?1", Value::Text(user.to_string())), ("?2", Value::Text(album.to_string()))];
    let Some(selection) = selection(conn, album)? else {
        return Ok(Source { from: shown("?2"), params });
    };
    params.extend(selection.params());
    let from = format!(
        "albums s CROSS JOIN assets a WHERE s.id = ?2 AND {BELONGS} AND NOT {HIDDEN} AND {}",
        selection.shown()
    );
    Ok(Source { from, params })
}

/// What the criteria of a smart album match; `None` when the album is filled by hand.
pub(super) fn selection(conn: &Connection, album: Uuid) -> rusqlite::Result<Option<Selection>> {
    let Some(rule) = album_rules::rule(conn, album)? else {
        return Ok(None);
    };
    Selection::of(conn, albums::owner(conn, album)?, rule).map(Some)
}

/// The albums user `?1` owns or is a member of, by id, also those whose owner is disabled.
pub(super) const ALBUMS: &str = "SELECT id FROM albums WHERE user_id = ?1 \
     UNION ALL SELECT album_id FROM album_members WHERE user_id = ?1";

/// What `user` is in the album, or `album_not_found` when they do not reach it.
pub fn role(conn: &Connection, user: Uuid, album: Uuid) -> Result<AlbumRole, Error> {
    let role = conn
        .query_row(
            &format!(
                "SELECT iif(s.user_id = ?1, 'owner', \
                   (SELECT p.role FROM album_members p WHERE p.album_id = s.id AND p.user_id = ?1)) \
                 FROM albums s WHERE s.id = ?2 AND {BELONGS}"
            ),
            (user.to_string(), album.to_string()),
            |row| album_role(row, 0),
        )
        .optional()?;
    role.ok_or_else(|| Error::not_found("album_not_found"))
}

pub(super) fn album_role(row: &Row<'_>, index: usize) -> rusqlite::Result<AlbumRole> {
    let text: String = row.get(index)?;
    match text.as_str() {
        "owner" => Ok(AlbumRole::Owner),
        "contributor" => Ok(AlbumRole::Contributor),
        "viewer" => Ok(AlbumRole::Viewer),
        _ => Err(unknown(index, &text)),
    }
}

fn forbidden(message: &'static str) -> Error {
    Error::client(StatusCode::FORBIDDEN, "album_forbidden", message)
}

/// Refuses with `album_not_found` unless `user` reaches the album, and with `album_forbidden` unless it is theirs.
pub fn check_owner(conn: &Connection, user: Uuid, album: Uuid) -> Result<(), Error> {
    match role(conn, user, album)? {
        AlbumRole::Owner => Ok(()),
        AlbumRole::Contributor | AlbumRole::Viewer => Err(forbidden("only the owner of the album may do this")),
    }
}

/// Refuses with `album_not_found` unless `user` reaches the album, and with `album_forbidden` when they only look.
pub fn check_contributor(conn: &Connection, user: Uuid, album: Uuid) -> Result<(), Error> {
    match role(conn, user, album)? {
        AlbumRole::Owner | AlbumRole::Contributor => Ok(()),
        AlbumRole::Viewer => Err(forbidden("the user only looks at this album")),
    }
}

/// Whether `user` is shown the asset in the album.
pub fn shows(conn: &Connection, user: Uuid, album: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    let Source { from, mut params } = source(conn, user, album)?;
    params.push((":asset", Value::Text(asset.to_string())));
    conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {from} AND a.id = :asset)"), &*params, |row| row.get(0))
}

/// Whether the originals behind entry `e` of album `s`, or any of a smart album, may be downloaded by those it shows to.
pub(super) const DOWNLOADABLE: &str = "(s.allow_downloads AND (s.rule IS NOT NULL OR ifnull(e.downloads, 0)))";

/// Whether an asset the album shows may be downloaded from it.
pub fn is_downloadable(conn: &Connection, album: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM albums s LEFT JOIN album_assets e ON e.album_id = s.id AND e.asset_id = ?2 \
             WHERE s.id = ?1 AND {DOWNLOADABLE})"
        ),
        (album.to_string(), asset.to_string()),
        |row| row.get(0),
    )
}

/// Whether the asset is in the album and somebody vouches for it, in the trash or not.
pub(super) fn is_vouched(conn: &Connection, album: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM album_assets e JOIN albums s ON s.id = e.album_id \
             JOIN assets a ON a.id = e.asset_id WHERE e.album_id = ?1 AND e.asset_id = ?2 AND {VOUCHED})"
        ),
        (album.to_string(), asset.to_string()),
        |row| row.get(0),
    )
}

/// The thumbhash of asset `a` for somebody who gets its edit or its trim alone: none until that is made.
macro_rules! edited_thumbhash {
    () => {
        concat!(
            "iif(EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id AND e.state <> 'ready') \
               OR EXISTS (SELECT 1 FROM trims t WHERE t.asset_id = a.id AND t.state <> 'ready'), NULL, ",
            crate::db::edits::shown!("thumbhash"),
            ")"
        )
    };
}
pub(super) use edited_thumbhash;

/// How many columns [`picture_columns`] selects.
pub(super) const PICTURE_COLUMNS: usize = 11;

/// The columns of asset `a` for [`picture`].
pub(super) fn picture_columns() -> String {
    format!(
        "a.id, a.kind, a.captured_local, a.captured_nanos, a.captured_offset, a.capture_source, {width}, {height}, \
         {duration}, {thumbhash}, {LIVE_PHOTO} AND NOT EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id)",
        width = shown!("width"),
        height = shown!("height"),
        duration = super::trims::shown_duration!(),
        thumbhash = edited_thumbhash!(),
    )
}

/// What somebody is told of an asset they do not see in a library of theirs, from [`picture_columns`] at `first`.
pub(super) fn picture(row: &Row<'_>, first: usize) -> rusqlite::Result<PublicAsset> {
    Ok(PublicAsset {
        id: uuid(row, first)?,
        kind: asset_kind(row, first + 1)?,
        captured_local: capture(row, first + 2)?.map(|capture| capture.local),
        width: row.get(first + 6)?,
        height: row.get(first + 7)?,
        duration_ms: optional_unsigned(row, first + 8)?,
        thumbhash: row.get::<_, Option<Vec<u8>>>(first + 9)?.map(|bytes| Base64::encode_string(&bytes)),
        live_photo: row.get(first + 10)?,
    })
}

/// Whether `user` owns the album or is one of its members.
pub(super) fn belongs(conn: &Connection, user: Uuid, album: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM albums WHERE id = ?1 AND user_id = ?2) \
           OR EXISTS (SELECT 1 FROM album_members WHERE album_id = ?1 AND user_id = ?2)",
        (album.to_string(), user.to_string()),
        |row| row.get(0),
    )
}
