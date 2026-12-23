//! Albums belong to a user, who may share them with others. They hold assets that the user who added them sees. An asset
//! somebody no longer sees or that is in the trash is left out of lists; its entry stays, so one that becomes visible
//! again is back in its albums. Who sees what is up to [`super::album_access`].

use axum::http::StatusCode;
use base64ct::{Base64, Encoding};
use elea_protocol::{Album, AlbumAsset, AlbumItem, AlbumRole, LibraryMember, SharedAsset};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::album_access::{
    self, ALBUMS, BELONGS, DOWNLOADABLE, IN_LIBRARY, PICTURE_COLUMNS, album_role, edited_thumbhash, picture,
    picture_columns, shown,
};
use super::assets::{SUMMARY, SUMMARY_COLUMNS};
use super::edits;
use super::{next_seq, time, uuid};
use crate::error::Error;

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

pub fn name(conn: &Connection, album: Uuid) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT name FROM albums WHERE id = ?1", [album.to_string()], |row| row.get(0)).optional()
}

pub(super) fn owner(conn: &Connection, album: Uuid) -> rusqlite::Result<Uuid> {
    conn.query_row("SELECT user_id FROM albums WHERE id = ?1", [album.to_string()], |row| uuid(row, 0))
}

pub fn rename(conn: &Connection, album: Uuid, name: &str) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let renamed = conn.execute(
        "UPDATE albums SET name = ?1, seq = ?2 WHERE id = ?3 AND name IS NOT ?1",
        (name, seq, album.to_string()),
    )?;
    if renamed > 0 {
        super::album_members::touch(conn, album, seq)?;
    }
    Ok(())
}

/// Deletes the album with its entries and records the deletion for sync. An album copied from Immich stays deleted.
pub fn delete(conn: &Connection, album: Uuid, now: i64) -> rusqlite::Result<()> {
    let (owner, seq) = (owner(conn, album)?, next_seq(conn)?);
    super::album_members::touch(conn, album, seq)?;
    conn.execute("DELETE FROM album_assets WHERE album_id = ?1", [album.to_string()])?;
    conn.execute("UPDATE immich_albums SET album_id = NULL WHERE album_id = ?1", [album.to_string()])?;
    conn.execute("DELETE FROM albums WHERE id = ?1", [album.to_string()])?;
    conn.execute(
        "INSERT INTO album_deletions (album_id, user_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
        (album.to_string(), owner.to_string(), seq, now),
    )?;
    Ok(())
}

/// What an entry of an album says beside its asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    added_at: i64,
    added_by: Uuid,
    downloads: bool,
}

fn entry(conn: &Connection, album: Uuid, asset: Uuid) -> rusqlite::Result<Option<(Entry, i64)>> {
    conn.query_row(
        "SELECT added_at, added_by, downloads, seq FROM album_assets WHERE album_id = ?1 AND asset_id = ?2",
        (album.to_string(), asset.to_string()),
        |row| Ok((Entry { added_at: row.get(0)?, added_by: uuid(row, 1)?, downloads: row.get(2)? }, row.get(3)?)),
    )
    .optional()
}

fn put(conn: &Connection, album: Uuid, asset: Uuid, entry: Entry, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO UPDATE SET added_at = excluded.added_at, \
           added_by = excluded.added_by, downloads = excluded.downloads, seq = excluded.seq",
        (album.to_string(), asset.to_string(), entry.added_at, entry.added_by.to_string(), entry.downloads, seq),
    )?;
    Ok(())
}

/// Takes the asset out and tells the owner's clients, which mirror the album.
fn take_out(conn: &Connection, owner: Uuid, album: Uuid, asset: Uuid, seq: i64, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM album_assets WHERE album_id = ?1 AND asset_id = ?2",
        (album.to_string(), asset.to_string()),
    )?;
    conn.execute(
        "INSERT INTO album_departures (album_id, asset_id, user_id, seq, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        (album.to_string(), asset.to_string(), owner.to_string(), seq, now),
    )?;
    Ok(())
}

/// Keeps what was in the album before `command` changed the entry of `asset`.
fn remember(
    conn: &Connection,
    command: Uuid,
    album: Uuid,
    asset: Uuid,
    before: Option<Entry>,
    seq: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO replaced_album_entries (command_id, album_id, asset_id, seq, added_at, added_by, downloads) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            command.to_string(),
            album.to_string(),
            asset.to_string(),
            seq,
            before.map(|entry| entry.added_at),
            before.map(|entry| entry.added_by.to_string()),
            before.map(|entry| entry.downloads),
        ),
    )?;
    Ok(())
}

/// `user`, who sees the assets and belongs to the album, adds those nobody in it vouches for yet. A change by `command`
/// can be undone.
pub fn add(
    conn: &Connection,
    user: Uuid,
    command: Option<Uuid>,
    album: Uuid,
    assets: &[Uuid],
    now: i64,
) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let downloads: bool = conn.query_row(
        "SELECT user_id = ?2 OR allow_downloads FROM albums WHERE id = ?1",
        (album.to_string(), user.to_string()),
        |row| row.get(0),
    )?;
    let mut changed = false;
    for &asset in assets {
        if album_access::is_vouched(conn, album, asset)? {
            continue;
        }
        let before = entry(conn, album, asset)?.map(|(entry, _)| entry);
        put(conn, album, asset, Entry { added_at: now, added_by: user, downloads }, seq)?;
        if let Some(command) = command {
            remember(conn, command, album, asset, before, seq)?;
        }
        changed = true;
    }
    if changed { super::album_members::touch(conn, album, seq) } else { Ok(()) }
}

/// Gives the albums that hold one of `others` the asset `kept` in its place, as added by who added the other, where they
/// see it.
pub fn follow(conn: &Connection, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "SELECT e.album_id, e.added_at, e.added_by, e.downloads FROM album_assets e JOIN assets k ON k.id = ?1 \
         JOIN library_members m ON m.library_id = k.library_id AND m.user_id = e.added_by \
         WHERE e.asset_id = ?2 ORDER BY e.album_id",
    )?;
    for other in others {
        let entries = statement
            .query_map((kept.to_string(), other.to_string()), |row| {
                Ok((uuid(row, 0)?, Entry { added_at: row.get(1)?, added_by: uuid(row, 2)?, downloads: row.get(3)? }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (album, entry) in entries {
            if !album_access::is_vouched(conn, album, kept)? {
                let seq = next_seq(conn)?;
                put(conn, album, kept, entry, seq)?;
                super::album_members::touch(conn, album, seq)?;
            }
        }
    }
    Ok(())
}

/// `user` takes the assets out of the album: the owner any, a member those they added. Refuses with
/// `album_entry_forbidden` when a member names others the album shows them; those it does not show are ignored.
pub fn remove(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    album: Uuid,
    assets: &[Uuid],
    now: i64,
) -> Result<(), Error> {
    let owns = album_access::role(conn, user, album)? == AlbumRole::Owner;
    let (mut own, mut forbidden) = (Vec::new(), Vec::new());
    for &asset in assets {
        match entry(conn, album, asset)? {
            Some((entry, _)) if owns || entry.added_by == user => own.push((asset, entry)),
            Some(_) if album_access::shows(conn, user, album, asset)? => forbidden.push(asset),
            _ => {}
        }
    }
    if !forbidden.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::FORBIDDEN,
            code: "album_entry_forbidden",
            message: "only the owner of the album takes out what others added",
            asset_ids: forbidden,
        });
    }
    if own.is_empty() {
        return Ok(());
    }
    let (owner, seq) = (owner(conn, album)?, next_seq(conn)?);
    for (asset, entry) in own {
        take_out(conn, owner, album, asset, seq, now)?;
        remember(conn, command, album, asset, Some(entry), seq)?;
    }
    super::album_members::touch(conn, album, seq)?;
    Ok(())
}

/// Takes out everything `member` added to the album, for good.
pub(super) fn remove_added_by(conn: &Connection, album: Uuid, member: Uuid, now: i64) -> rusqlite::Result<()> {
    let ids = (album.to_string(), member.to_string());
    let mut statement = conn.prepare("SELECT asset_id FROM album_assets WHERE album_id = ?1 AND added_by = ?2")?;
    let assets: Vec<Uuid> = statement.query_map((&ids.0, &ids.1), |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    let (owner, seq) = (owner(conn, album)?, next_seq(conn)?);
    for asset in assets {
        take_out(conn, owner, album, asset, seq, now)?;
    }
    conn.execute("DELETE FROM replaced_album_entries WHERE album_id = ?1 AND added_by = ?2", ids)?;
    Ok(())
}

/// `user` leaves the shared `library`: what they added to albums of its assets goes on as `copies`, the copies they
/// keep of some of them, and the rest is taken out.
pub(super) fn leave_library(
    conn: &Connection,
    library: Uuid,
    user: Uuid,
    copies: &[(Uuid, Uuid)],
    now: i64,
) -> rusqlite::Result<()> {
    let copies: std::collections::HashMap<Uuid, Uuid> = copies.iter().copied().collect();
    let mut statement = conn.prepare(
        "SELECT e.album_id, e.asset_id, e.added_at, e.downloads FROM album_assets e JOIN assets a ON a.id = e.asset_id \
         WHERE e.added_by = ?1 AND a.library_id = ?2 ORDER BY e.album_id, e.asset_id",
    )?;
    let entries = statement
        .query_map((user.to_string(), library.to_string()), |row| {
            Ok((uuid(row, 0)?, uuid(row, 1)?, Entry { added_at: row.get(2)?, added_by: user, downloads: row.get(3)? }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let seq = next_seq(conn)?;
    for (album, asset, entry) in entries {
        take_out(conn, owner(conn, album)?, album, asset, seq, now)?;
        if let Some(&copy) = copies.get(&asset) {
            put(conn, album, copy, entry, seq)?;
        }
        super::album_members::touch(conn, album, seq)?;
    }
    conn.execute(
        "DELETE FROM replaced_album_entries WHERE added_by = ?1 \
           AND asset_id IN (SELECT id FROM assets WHERE library_id = ?2)",
        (user.to_string(), library.to_string()),
    )?;
    Ok(())
}

/// Undoes what `user` did to an album with `command`. An asset somebody took out or added again since stays as it is, and
/// what somebody added who left the album is not brought back.
pub fn undo(conn: &Connection, user: Uuid, command: Uuid, now: i64) -> Result<(), Error> {
    let mut statement = conn.prepare(
        "SELECT r.album_id, r.asset_id, r.seq, r.added_at, r.added_by, r.downloads FROM replaced_album_entries r \
         JOIN commands c ON c.id = r.command_id WHERE r.command_id = ?1 AND c.user_id = ?2 ORDER BY r.asset_id",
    )?;
    let replaced = statement
        .query_map((command.to_string(), user.to_string()), |row| {
            let before = match row.get::<_, Option<i64>>(3)? {
                Some(added_at) => Some(Entry { added_at, added_by: uuid(row, 4)?, downloads: row.get(5)? }),
                None => None,
            };
            Ok((uuid(row, 0)?, uuid(row, 1)?, row.get::<_, i64>(2)?, before))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(&(album, ..)) = replaced.first() else {
        return Err(Error::not_found("album_change_not_found"));
    };
    if replaced.iter().any(|(.., before)| before.is_some()) {
        album_access::check_contributor(conn, user, album)?;
    } else {
        album_access::role(conn, user, album)?;
    }
    let (owner, seq) = (owner(conn, album)?, next_seq(conn)?);
    for (_, asset, left, before) in replaced {
        let current = entry(conn, album, asset)?;
        if current.is_some_and(|(_, seq)| seq != left) {
            continue;
        }
        match before {
            Some(before) if album_access::belongs(conn, before.added_by, album)? => {
                put(conn, album, asset, before, seq)?;
            }
            _ if current.is_some() => take_out(conn, owner, album, asset, seq, now)?,
            _ => {}
        }
    }
    conn.execute("DELETE FROM replaced_album_entries WHERE command_id = ?1", [command.to_string()])?;
    super::album_members::touch(conn, album, seq)?;
    Ok(())
}

/// The user's albums and those shared with them, newest first.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Album>> {
    // One snapshot, so the counts agree with the covers.
    let tx = conn.unchecked_transaction()?;
    let user = user.to_string();
    let mut statement = tx.prepare(&format!(
        "SELECT al.id, al.name, al.created_at, o.id, o.name, iif(p.role IS NULL, 'owner', p.role), \
           (SELECT count(*) FROM album_members c WHERE c.album_id = al.id), (SELECT count(*) FROM {shown}) \
         FROM albums al JOIN users o ON o.id = al.user_id \
         LEFT JOIN album_members p ON p.album_id = al.id AND p.user_id = ?1 \
         WHERE al.id IN ({ALBUMS}) AND (al.user_id = ?1 OR o.disabled_at IS NULL) \
         ORDER BY al.created_at DESC, al.id DESC",
        shown = shown("al.id"),
    ))?;
    let mut albums = statement
        .query_map([&user], |row| {
            Ok(Album {
                id: uuid(row, 0)?,
                name: row.get(1)?,
                created_at: time(row, 2)?,
                asset_count: row.get(7)?,
                cover_asset_id: None,
                cover_thumbhash: None,
                cover_in_library: false,
                owner: LibraryMember { id: uuid(row, 3)?, name: row.get(4)? },
                role: album_role(row, 5)?,
                member_count: row.get(6)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut cover = tx.prepare(&format!(
        "SELECT a.id, {IN_LIBRARY}, iif({IN_LIBRARY}, {own}, {shared}) \
         FROM {} ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1",
        shown("?2"),
        own = edits::shown!("thumbhash"),
        shared = edited_thumbhash!(),
    ))?;
    for album in &mut albums {
        let found = cover
            .query_row((&user, album.id.to_string()), |row| {
                Ok((uuid(row, 0)?, row.get(1)?, row.get::<_, Option<Vec<u8>>>(2)?))
            })
            .optional()?;
        if let Some((asset, in_library, thumbhash)) = found {
            album.cover_asset_id = Some(asset);
            album.cover_in_library = in_library;
            album.cover_thumbhash = thumbhash.map(|bytes| Base64::encode_string(&bytes));
        }
    }
    Ok(albums)
}

/// The names of the user's albums and those shared with them that hold an asset of a library of theirs.
pub fn names_holding(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(&format!(
        "SELECT s.name FROM album_assets e JOIN albums s ON s.id = e.album_id \
         WHERE e.asset_id = ?2 AND {BELONGS} ORDER BY s.name, s.id"
    ))?;
    statement.query_map((user.to_string(), asset.to_string()), |row| row.get(0))?.collect()
}

/// The order of the assets `a` in an album.
const BY_CAPTURE: &str = "a.captured_local IS NULL, a.captured_local, a.captured_nanos, a.id";

/// Up to `limit` of what the album shows `user` after skipping `offset`, by capture time, and whether more follow.
pub fn items(
    conn: &Connection,
    user: Uuid,
    album: Uuid,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<(Vec<AlbumItem>, bool)> {
    const REST: usize = SUMMARY_COLUMNS + PICTURE_COLUMNS;
    // The page is picked by id first: sorting whole rows would work out every column of the album.
    let mut statement = conn.prepare(&format!(
        "SELECT {SUMMARY}, {picture}, {IN_LIBRARY}, {DOWNLOADABLE}, e.added_by, \
           (SELECT u.name FROM users u WHERE u.id = e.added_by), s.user_id = ?1 OR e.added_by = ?1 \
         FROM (SELECT a.id FROM {shown} ORDER BY {BY_CAPTURE} LIMIT ?3 OFFSET ?4) page \
         JOIN assets a ON a.id = page.id JOIN albums s ON s.id = ?2 \
         JOIN album_assets e ON e.album_id = s.id AND e.asset_id = a.id ORDER BY {BY_CAPTURE}",
        picture = picture_columns(),
        shown = shown("?2")
    ))?;
    let mut items = statement
        .query_map((user.to_string(), album.to_string(), i64::from(limit) + 1, offset), |row| {
            let asset = if row.get(REST)? {
                AlbumAsset::Library(Box::new(super::assets::summary(row)?))
            } else {
                AlbumAsset::Album(SharedAsset {
                    picture: picture(row, SUMMARY_COLUMNS)?,
                    can_download: row.get(REST + 1)?,
                })
            };
            Ok(AlbumItem {
                asset,
                added_by: LibraryMember { id: uuid(row, REST + 2)?, name: row.get(REST + 3)? },
                can_remove: row.get(REST + 4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = items.len() > usize::from(limit);
    items.truncate(usize::from(limit));
    for item in &mut items {
        if let AlbumAsset::Library(asset) = &mut item.asset {
            super::assets::add_resources(conn, asset)?;
        }
    }
    Ok((items, has_more))
}
