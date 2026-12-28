//! Albums belong to a user, who may share them with others. They hold assets that the user who added them sees. An asset
//! somebody no longer sees or that is in the trash is left out of lists; its entry stays, so one that becomes visible
//! again is back in its albums. Who sees what is up to [`super::album_access`].

use std::collections::{BTreeSet, HashMap};

use axum::http::StatusCode;
use base64ct::{Base64, Encoding};
use elea_protocol::{Album, AlbumAsset, AlbumItem, AlbumOrder, AlbumRole, LibraryMember, RuleGone, SharedAsset};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::album_access::{
    self, ALBUMS, BELONGS, DOWNLOADABLE, IN_LIBRARY, PICTURE_COLUMNS, Source, album_role, edited_thumbhash, picture,
    picture_columns, source,
};
use super::album_counts::{self, Counts, Smart, Summary};
use super::album_rules::{self, Selection};
use super::assets::{SUMMARY, SUMMARY_COLUMNS, optional_uuid};
use super::edits;
use super::sight::in_library_of;
use super::timeline::local_time;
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

/// Shows the album by `asset`, or by the one the server picks.
pub fn set_cover(conn: &Connection, album: Uuid, asset: Option<Uuid>) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let changed = conn.execute(
        "UPDATE albums SET cover_id = ?1, seq = ?2 WHERE id = ?3 AND cover_id IS NOT ?1",
        (asset.map(|asset| asset.to_string()), seq, album.to_string()),
    )?;
    if changed > 0 {
        super::album_members::touch(conn, album, seq)?;
    }
    Ok(())
}

/// Deletes the album with its entries and records the deletion for sync, which knows no smart albums. An album copied
/// from Immich stays deleted.
pub fn delete(conn: &Connection, album: Uuid, now: i64) -> rusqlite::Result<()> {
    let (owner, seq) = (owner(conn, album)?, next_seq(conn)?);
    super::album_members::touch(conn, album, seq)?;
    let smart = super::album_rules::rule(conn, album)?.is_some();
    conn.execute("DELETE FROM album_assets WHERE album_id = ?1", [album.to_string()])?;
    conn.execute("UPDATE immich_albums SET album_id = NULL WHERE album_id = ?1", [album.to_string()])?;
    super::pins::forget_album(conn, album)?;
    conn.execute("DELETE FROM albums WHERE id = ?1", [album.to_string()])?;
    if smart {
        return Ok(());
    }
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

/// Gives the albums that hold one of `others` or are shown by it the asset `kept` in its place, as added by who added
/// the other, where it is in a library of theirs.
pub fn follow(conn: &Connection, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(concat!(
        "SELECT e.album_id, e.added_at, e.added_by, e.downloads FROM album_assets e JOIN assets k ON k.id = ?1 ",
        in_library_of!("k.library_id", "e.added_by"),
        " WHERE e.asset_id = ?2 ORDER BY e.album_id",
    ))?;
    for other in others {
        conn.execute("UPDATE albums SET cover_id = ?1 WHERE cover_id = ?2", (kept.to_string(), other.to_string()))?;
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
/// `album_entry_forbidden` when a member names others the album shows them; those it does not show are ignored, also
/// when the user hid them.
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
        if super::hidden::is_hidden(conn, user, asset)? {
            continue;
        }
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
    let copies: HashMap<Uuid, Uuid> = copies.iter().copied().collect();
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
    for (asset, copy) in copies {
        conn.execute(
            "UPDATE albums SET cover_id = ?1 WHERE cover_id = ?2 AND (rule IS NOT NULL AND user_id = ?3 \
               OR EXISTS (SELECT 1 FROM album_assets e WHERE e.album_id = albums.id AND e.asset_id = ?1))",
            (copy.to_string(), asset.to_string(), user.to_string()),
        )?;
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

/// The user's albums and those shared with them, newest first. With `only_known`, a smart album that would have to be
/// counted comes without its count.
pub fn list(conn: &Connection, user: Uuid, counts: &Counts, only_known: bool) -> rusqlite::Result<Vec<Album>> {
    // One snapshot, so the counts agree with the covers and with the number they are told as of.
    let tx = conn.unchecked_transaction()?;
    let as_of = super::current_seq(&tx)?;
    let id = user.to_string();
    let mut statement = tx.prepare(&format!(
        "SELECT al.id, al.name, al.created_at, o.id, o.name, iif(p.role IS NULL, 'owner', p.role), \
           (SELECT count(*) FROM album_members c WHERE c.album_id = al.id), al.rule IS NOT NULL, al.cover_id \
         FROM albums al JOIN users o ON o.id = al.user_id \
         LEFT JOIN album_members p ON p.album_id = al.id AND p.user_id = ?1 \
         WHERE al.id IN ({ALBUMS}) AND (al.user_id = ?1 OR o.disabled_at IS NULL) \
         ORDER BY al.created_at DESC, al.id DESC"
    ))?;
    let mut albums = statement
        .query_map([&id], |row| {
            let album = Album {
                id: uuid(row, 0)?,
                name: row.get(1)?,
                created_at: time(row, 2)?,
                asset_count: 0,
                counted: true,
                cover_asset_id: None,
                cover_thumbhash: None,
                cover_in_library: false,
                cover_chosen: false,
                owner: LibraryMember { id: uuid(row, 3)?, name: row.get(4)? },
                role: album_role(row, 5)?,
                member_count: row.get(6)?,
                smart: row.get(7)?,
                criteria_gone: false,
                newest_local: None,
                as_of: Some(as_of),
            };
            Ok((album, optional_uuid(row, 8)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let today = album_rules::today();
    let mut smart = Vec::new();
    for (album, _) in albums.iter_mut().filter(|(album, _)| album.smart) {
        let Some(rule) = album_rules::rule(&tx, album.id)? else { continue };
        let selection = Selection::of(&tx, album.owner.id, rule)?;
        // That its criteria name something gone is the owner's to know.
        album.criteria_gone = album.role == AlbumRole::Owner && selection.gone != RuleGone::default();
        smart.push(Smart { album: album.id, owner: album.owner.id, selection });
    }
    let smart = album_counts::smart(&tx, user, &smart, today, counts, only_known)?;
    let by_hand = album_counts::by_hand(&tx, user, today, counts)?;
    let mut cover = tx.prepare(&format!(
        "SELECT {IN_LIBRARY}, iif({IN_LIBRARY}, {own}, {shared}) FROM assets a WHERE a.id = ?2",
        own = edits::shown!("thumbhash"),
        shared = edited_thumbhash!(),
    ))?;
    for (album, chosen) in &mut albums {
        let summary = if album.smart { &smart } else { &*by_hand }.get(&album.id).copied();
        album.counted = summary.is_some() || !album.smart;
        let Summary { count, newest, cover: automatic } = summary.unwrap_or_default();
        album.asset_count = count;
        album.newest_local = newest.map(local_time).transpose()?;
        let chosen = match *chosen {
            Some(chosen) if album_access::shows(&tx, user, album.id, chosen)? => Some(chosen),
            _ => None,
        };
        album.cover_chosen = chosen.is_some();
        if let Some(asset) = chosen.or(automatic) {
            let (in_library, thumbhash) = cover
                .query_row((&id, asset.to_string()), |row| Ok((row.get(0)?, row.get::<_, Option<Vec<u8>>>(1)?)))?;
            album.cover_asset_id = Some(asset);
            album.cover_in_library = in_library;
            album.cover_thumbhash = thumbhash.map(|bytes| Base64::encode_string(&bytes));
        }
    }
    Ok(albums.into_iter().map(|(album, _)| album).collect())
}

/// The names of the user's albums and those shared with them that hold each of `assets`, which are in libraries of
/// theirs.
pub fn names_holding(
    conn: &Connection,
    user: Uuid,
    assets: &[Uuid],
) -> rusqlite::Result<HashMap<Uuid, BTreeSet<String>>> {
    let assets = super::timeline::json(assets)?;
    let mut names: HashMap<Uuid, BTreeSet<String>> = HashMap::new();
    let mut by_hand = conn.prepare(&format!(
        "SELECT e.asset_id, s.name FROM json_each(?2) j JOIN album_assets e ON e.asset_id = j.value \
         JOIN albums s ON s.id = e.album_id WHERE {BELONGS}"
    ))?;
    for entry in by_hand.query_map((user.to_string(), &assets), |row| Ok((uuid(row, 0)?, row.get(1)?)))? {
        let (asset, name) = entry?;
        names.entry(asset).or_default().insert(name);
    }
    let mut smart =
        conn.prepare(&format!("SELECT id, name FROM albums WHERE rule IS NOT NULL AND id IN ({ALBUMS})"))?;
    for album in smart.query_map([user.to_string()], |row| Ok((uuid(row, 0)?, row.get::<_, String>(1)?)))? {
        let (album, name) = album?;
        let Source { from, mut params } = source(conn, user, album)?;
        params.push((":assets", Value::Text(assets.clone())));
        let mut shown =
            conn.prepare(&format!("SELECT a.id FROM {from} AND a.id IN (SELECT value FROM json_each(:assets))"))?;
        for asset in shown.query_map(&*params, |row| uuid(row, 0))? {
            names.entry(asset?).or_default().insert(name.clone());
        }
    }
    Ok(names)
}

/// The order of the assets `a` in an album unless another is asked for.
pub(super) const BY_CAPTURE: &str = "a.captured_local IS NULL, a.captured_local, a.captured_nanos, a.id";
const NEWEST_FIRST: &str = "a.captured_local IS NULL, a.captured_local DESC, a.captured_nanos DESC, a.id DESC";

/// Up to `limit` of what the album shows `user` after skipping `offset`, and whether more follow.
pub fn items(
    conn: &Connection,
    user: Uuid,
    album: Uuid,
    order: AlbumOrder,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<(Vec<AlbumItem>, bool)> {
    const REST: usize = SUMMARY_COLUMNS + PICTURE_COLUMNS;
    let Source { from, mut params } = source(conn, user, album)?;
    let order = match order {
        AlbumOrder::Oldest => BY_CAPTURE.to_owned(),
        AlbumOrder::Newest => NEWEST_FIRST.to_owned(),
        // A smart album has no entries.
        AlbumOrder::Added => format!(
            "ifnull((SELECT t.added_at FROM album_assets t WHERE t.album_id = ?2 AND t.asset_id = a.id), a.created_at) DESC, \
               {NEWEST_FIRST}"
        ),
    };
    params.extend([(":limit", Value::Integer(i64::from(limit) + 1)), (":offset", Value::Integer(i64::from(offset)))]);
    // The page is picked by id first: sorting whole rows would work out every column of the album. The owner of a smart
    // album counts as who added what it holds, and nobody takes that out.
    let mut statement = conn.prepare(&format!(
        "SELECT {SUMMARY}, {picture}, {IN_LIBRARY}, {DOWNLOADABLE}, u.id, u.name, \
           s.rule IS NULL AND (s.user_id = ?1 OR e.added_by = ?1) \
         FROM (SELECT a.id, row_number() OVER (ORDER BY {order}) AS place FROM {from} \
           ORDER BY place LIMIT :limit OFFSET :offset) page \
         JOIN assets a ON a.id = page.id JOIN albums s ON s.id = ?2 \
         LEFT JOIN album_assets e ON e.album_id = s.id AND e.asset_id = a.id \
         JOIN users u ON u.id = ifnull(e.added_by, s.user_id) ORDER BY page.place",
        picture = picture_columns(),
    ))?;
    let mut items = statement
        .query_map(&*params, |row| {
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
            super::assets::complete(conn, user, asset)?;
        }
    }
    Ok((items, has_more))
}
