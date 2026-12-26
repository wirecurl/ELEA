//! What changed for a user after a cursor, and what disappeared for them, in the order of the server-wide sequence.
//!
//! A row counts as changed at its effective sequence number: its own `seq`, or the `seq` of the membership that shows
//! it to the user when that is later, so joining a library sends the library's rows. Rows sort by that number, then
//! by kind with tombstones first, then by id. A cursor names the last row a page delivered, so the next page goes on
//! after it even when one change touched more rows than fit a page.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use elea_protocol::{
    AlbumEntry, AlbumEntryGone, AssetSummary, CropArea, Gone, Library, LibraryMember, Stack, StackKind, SyncAlbum,
    SyncFace, SyncPage, SyncPerson, Tombstone,
};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::{SUMMARY, SUMMARY_COLUMNS, complete, optional_uuid, summary};
use super::{current_seq, time, uuid};
use crate::error::Error;

/// The kinds of rows, in the order they sort within one sequence number: tombstones first, as clients apply them
/// before the rows of a page.
mod kind {
    pub const LIBRARY_GONE: u8 = 0;
    pub const ASSET_GONE: u8 = 1;
    pub const STACK_GONE: u8 = 2;
    pub const ALBUM_GONE: u8 = 3;
    pub const ALBUM_ASSET_GONE: u8 = 4;
    pub const PERSON_GONE: u8 = 5;
    pub const FACE_GONE: u8 = 6;
    pub const USER: u8 = 7;
    pub const LIBRARY: u8 = 8;
    pub const STACK: u8 = 9;
    pub const ASSET: u8 = 10;
    pub const ALBUM: u8 = 11;
    pub const ALBUM_ASSET: u8 = 12;
    pub const PERSON: u8 = 13;
    pub const FACE: u8 = 14;

    /// The number each kind has in a cursor. Clients keep cursors across updates of the server, so a number never
    /// gets another meaning.
    pub const IN_CURSORS: [u8; 15] = [0, 1, 2, 3, 4, 11, 12, 5, 6, 7, 8, 9, 10, 13, 14];
}

/// Where a row sorts. Ids are the row's id as stored, or the album's and the asset's for album entries.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    seq: i64,
    kind: u8,
    id: String,
}

/// Where a sync stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cursor {
    /// Every change up to and including this sequence number was delivered.
    Through(i64),
    /// Delivered up to and including `last`; the client holds what there was at `since`, so later tombstones matter.
    Within { last: Key, since: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidCursor;

impl FromStr for Cursor {
    type Err = InvalidCursor;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let number = |part: &str| part.parse::<i64>().ok().filter(|value| *value >= 0).ok_or(InvalidCursor);
        let parts: Vec<&str> = text.split('.').collect();
        match parts.as_slice() {
            [seq] => Ok(Self::Through(number(seq)?)),
            [seq, kind, id, since] => {
                let number_of_kind = kind.parse::<u8>().map_err(|_| InvalidCursor)?;
                let kind = kind::IN_CURSORS.iter().position(|number| *number == number_of_kind);
                let kind = kind.and_then(|kind| u8::try_from(kind).ok()).ok_or(InvalidCursor)?;
                let valid_id = !id.is_empty()
                    && id.len() <= 72
                    && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'-');
                if !valid_id {
                    return Err(InvalidCursor);
                }
                Ok(Self::Within { last: Key { seq: number(seq)?, kind, id: (*id).to_owned() }, since: number(since)? })
            }
            _ => Err(InvalidCursor),
        }
    }
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Through(seq) => write!(f, "{seq}"),
            Self::Within { last, since } => {
                write!(f, "{}.{}.{}.{since}", last.seq, kind::IN_CURSORS[usize::from(last.kind)], last.id)
            }
        }
    }
}

/// The rows a page may hold: those of `kind` after `after`, and for tombstones, after `since` too.
struct Floor<'a> {
    after: &'a Cursor,
    since: i64,
}

impl Floor<'_> {
    /// Rows of `kind` come after this sequence number and id, compared in that order.
    fn of(&self, kind: u8) -> (i64, String) {
        let floor = match self.after {
            Cursor::Through(seq) => (seq + 1, String::new()),
            Cursor::Within { last, .. } => match kind.cmp(&last.kind) {
                Ordering::Greater => (last.seq, String::new()),
                Ordering::Equal => (last.seq, last.id.clone()),
                Ordering::Less => (last.seq + 1, String::new()),
            },
        };
        if kind < kind::USER { floor.max((self.since + 1, String::new())) } else { floor }
    }
}

enum Item {
    Gone(Tombstone),
    User(LibraryMember),
    Library(Uuid),
    Stack(Stack),
    Asset(Box<AssetSummary>),
    Album(SyncAlbum),
    AlbumAsset(AlbumEntry),
    Person(SyncPerson),
    Face(SyncFace),
}

/// Up to `limit` changes for `user` after `after`, or from the start without it. Fails with `resync_required` when
/// tombstones the client needs were pruned, or the cursor is ahead of the server.
pub fn page(conn: &Connection, user: Uuid, after: Option<&Cursor>, limit: u16) -> Result<SyncPage, Error> {
    // One snapshot, so the page and its cursor agree with each other.
    let tx = conn.unchecked_transaction()?;
    let current = current_seq(&tx)?;
    let horizon: i64 = tx.query_row("SELECT seq FROM sync_horizon WHERE id = 1", [], |row| row.get(0))?;
    let start = Cursor::Through(0);
    let floor = match after {
        None => Floor { after: &start, since: current },
        Some(cursor) => {
            let (seq, since) = match cursor {
                Cursor::Through(seq) => (*seq, *seq),
                Cursor::Within { last, since } => (last.seq, *since),
            };
            if since < horizon || seq > current || since > current {
                return Err(Error::gone("resync_required", "the cursor is too old or unknown; sync from the start"));
            }
            Floor { after: cursor, since }
        }
    };
    let user_id = user.to_string();
    let take = i64::from(limit) + 1;
    let mut items = Vec::new();
    for (kind, inner) in SOURCES {
        let (seq, id) = floor.of(*kind);
        let sql =
            format!("SELECT * FROM ({inner}) WHERE eseq > ?2 OR (eseq = ?2 AND key > ?3) ORDER BY eseq, key LIMIT ?4");
        let mut statement = tx.prepare(&sql)?;
        let rows = statement.query_map((&user_id, seq, &id, take), |row| {
            Ok((Key { seq: row.get(0)?, kind: *kind, id: row.get(1)? }, item(*kind, row)?))
        })?;
        for row in rows {
            items.push(row?);
        }
    }
    for rows in [&ASSETS, &FACES] {
        in_libraries(&tx, &user_id, rows, &floor.of(rows.kind), take, &mut items)?;
    }
    items.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    let has_more = items.len() > usize::from(limit);
    items.truncate(usize::from(limit));
    let cursor = match items.last() {
        Some((last, _)) if has_more => Cursor::Within { last: last.clone(), since: floor.since },
        _ => Cursor::Through(current),
    };
    let mut libraries: HashMap<Uuid, Library> =
        super::libraries::list(&tx, user)?.into_iter().map(|library| (library.id, library)).collect();
    let mut page = SyncPage {
        users: Vec::new(),
        libraries: Vec::new(),
        stacks: Vec::new(),
        assets: Vec::new(),
        albums: Vec::new(),
        album_assets: Vec::new(),
        people: Vec::new(),
        faces: Vec::new(),
        tombstones: Vec::new(),
        cursor: cursor.to_string(),
        has_more,
        trash_days: super::settings::get(&tx)?.trash_days,
    };
    for (_, item) in items {
        match item {
            Item::Gone(tombstone) => page.tombstones.push(tombstone),
            Item::User(user) => page.users.push(user),
            Item::Library(id) => {
                page.libraries.push(libraries.remove(&id).ok_or_else(|| Error::internal("a library vanished"))?);
            }
            Item::Stack(stack) => page.stacks.push(stack),
            Item::Asset(mut asset) => {
                complete(&tx, user, &mut asset)?;
                asset.resources.extend(super::edits::resource(&tx, asset.id)?);
                page.assets.push(*asset);
            }
            Item::Album(album) => page.albums.push(album),
            Item::AlbumAsset(entry) => page.album_assets.push(entry),
            Item::Person(person) => page.people.push(person),
            Item::Face(mut face) => {
                if let Some(edited) = super::edits::rendering(&tx, face.asset_id)? {
                    let area = CropArea { left: face.left, top: face.top, width: face.width, height: face.height };
                    CropArea { left: face.left, top: face.top, width: face.width, height: face.height } =
                        edited.place(area);
                }
                page.faces.push(face);
            }
        }
    }
    Ok(page)
}

/// Each kind but assets and faces, as a query of `eseq`, `key` and its columns for user `?1`.
const SOURCES: &[(u8, &str)] = &[
    (kind::LIBRARY_GONE, "SELECT seq AS eseq, library_id AS key, library_id FROM member_departures WHERE user_id = ?1"),
    (
        kind::ASSET_GONE,
        "SELECT DISTINCT d.seq AS eseq, d.asset_id AS key, d.asset_id FROM asset_departures d \
         JOIN library_members m ON m.library_id = d.library_id AND m.user_id = ?1 WHERE d.seq > m.seq",
    ),
    (
        kind::STACK_GONE,
        "SELECT DISTINCT d.seq AS eseq, d.stack_id AS key, d.stack_id FROM stack_deletions d \
         JOIN library_members m ON m.library_id = d.library_id AND m.user_id = ?1 WHERE d.seq > m.seq",
    ),
    (
        kind::ALBUM_GONE,
        "SELECT DISTINCT seq AS eseq, album_id AS key, album_id FROM album_deletions WHERE user_id = ?1",
    ),
    (
        kind::ALBUM_ASSET_GONE,
        "SELECT DISTINCT seq AS eseq, album_id || asset_id AS key, album_id, asset_id FROM album_departures \
         WHERE user_id = ?1",
    ),
    (
        kind::PERSON_GONE,
        "SELECT DISTINCT d.seq AS eseq, d.person_id AS key, d.person_id FROM person_departures d \
         JOIN library_members m ON m.library_id = d.library_id AND m.user_id = ?1 WHERE d.seq > m.seq",
    ),
    (
        kind::FACE_GONE,
        "SELECT DISTINCT d.seq AS eseq, coalesce(d.face_id, d.library_id) AS key, d.face_id, d.library_id \
         FROM face_departures d \
         JOIN library_members m ON m.library_id = d.library_id AND m.user_id = ?1 WHERE d.seq > m.seq",
    ),
    (kind::USER, "SELECT seq AS eseq, id AS key, id, name FROM users"),
    (
        kind::LIBRARY,
        "SELECT max(l.seq, m.seq) AS eseq, l.id AS key, l.id FROM libraries l \
         JOIN library_members m ON m.library_id = l.id AND m.user_id = ?1",
    ),
    (
        kind::STACK,
        "SELECT max(s.seq, m.seq) AS eseq, s.id AS key, s.id, s.library_id, s.kind, s.key_asset_id FROM stacks s \
         JOIN library_members m ON m.library_id = s.library_id AND m.user_id = ?1",
    ),
    (
        kind::ALBUM,
        "SELECT seq AS eseq, id AS key, id, name, created_at FROM albums WHERE user_id = ?1 AND rule IS NULL",
    ),
    (
        kind::ALBUM_ASSET,
        "SELECT max(e.seq, a.seq, m.seq) AS eseq, e.album_id || e.asset_id AS key, e.album_id, e.asset_id, e.added_at \
         FROM album_assets e JOIN albums al ON al.id = e.album_id AND al.user_id = ?1 \
         JOIN assets a ON a.id = e.asset_id AND a.primary_resource_id IS NOT NULL \
         JOIN library_members m ON m.library_id = a.library_id AND m.user_id = ?1",
    ),
    (
        kind::PERSON,
        "SELECT max(p.seq, m.seq) AS eseq, p.id AS key, p.id, p.library_id, p.name, p.hidden, p.cover_face_id \
         FROM people p JOIN library_members m ON m.library_id = p.library_id AND m.user_id = ?1",
    ),
];

/// The row of `kind` from the columns after `eseq` and `key`.
fn item(kind: u8, row: &Row<'_>) -> rusqlite::Result<Item> {
    let gone = |index| uuid(row, index).map(|id| Gone { id });
    Ok(match kind {
        kind::LIBRARY_GONE => Item::Gone(Tombstone::Library(gone(2)?)),
        kind::ASSET_GONE => Item::Gone(Tombstone::Asset(gone(2)?)),
        kind::STACK_GONE => Item::Gone(Tombstone::Stack(gone(2)?)),
        kind::ALBUM_GONE => Item::Gone(Tombstone::Album(gone(2)?)),
        kind::ALBUM_ASSET_GONE => {
            Item::Gone(Tombstone::AlbumAsset(AlbumEntryGone { album_id: uuid(row, 2)?, asset_id: uuid(row, 3)? }))
        }
        kind::PERSON_GONE => Item::Gone(Tombstone::Person(gone(2)?)),
        kind::FACE_GONE => Item::Gone(match optional_uuid(row, 2)? {
            Some(id) => Tombstone::Face(Gone { id }),
            None => Tombstone::LibraryFaces(gone(3)?),
        }),
        kind::USER => Item::User(LibraryMember { id: uuid(row, 2)?, name: row.get(3)? }),
        kind::LIBRARY => Item::Library(uuid(row, 2)?),
        kind::STACK => {
            let stack_kind: String = row.get(4)?;
            let stack_kind = match stack_kind.as_str() {
                "burst" => StackKind::Burst,
                "bracket" => StackKind::Bracket,
                _ => return Err(super::unknown(4, &stack_kind)),
            };
            Item::Stack(Stack {
                id: uuid(row, 2)?,
                library_id: uuid(row, 3)?,
                kind: stack_kind,
                key_asset_id: uuid(row, 5)?,
            })
        }
        kind::ALBUM => Item::Album(SyncAlbum { id: uuid(row, 2)?, name: row.get(3)?, created_at: time(row, 4)? }),
        kind::ALBUM_ASSET => {
            Item::AlbumAsset(AlbumEntry { album_id: uuid(row, 2)?, asset_id: uuid(row, 3)?, added_at: time(row, 4)? })
        }
        kind::PERSON => Item::Person(SyncPerson {
            id: uuid(row, 2)?,
            library_id: uuid(row, 3)?,
            name: row.get(4)?,
            hidden: row.get(5)?,
            cover_face_id: optional_uuid(row, 6)?,
        }),
        _ => return Err(super::unknown(1, &format!("kind {kind}"))),
    })
}

/// A kind with too many rows to sort them all for a page.
struct Rows {
    kind: u8,
    columns: &'static str,
    /// How many `columns` there are.
    width: usize,
    table: &'static str,
    /// Which rows a user sees.
    shown: &'static str,
    read: fn(&Row<'_>) -> rusqlite::Result<Item>,
}

const ASSETS: Rows = Rows {
    kind: kind::ASSET,
    columns: SUMMARY,
    width: SUMMARY_COLUMNS,
    table: "assets",
    shown: "a.primary_resource_id IS NOT NULL",
    read: |row| Ok(Item::Asset(Box::new(summary(row)?))),
};

const FACES: Rows = Rows {
    kind: kind::FACE,
    columns: "a.id, a.asset_id, a.person_id, a.\"left\", a.top, a.width, a.height",
    width: 7,
    table: "faces",
    shown: "EXISTS (SELECT 1 FROM assets s WHERE s.id = a.asset_id AND s.primary_resource_id IS NOT NULL)",
    read: |row| {
        Ok(Item::Face(SyncFace {
            id: uuid(row, 0)?,
            asset_id: uuid(row, 1)?,
            person_id: optional_uuid(row, 2)?,
            left: row.get(3)?,
            top: row.get(4)?,
            width: row.get(5)?,
            height: row.get(6)?,
        }))
    },
};

/// The `rows` in the user's libraries after `floor`. Per library, those older than the membership count as changed
/// when it began, in id order; the rest at their own `seq`, which an index on `(library_id, seq, id)` serves.
fn in_libraries(
    conn: &Connection,
    user: &str,
    rows: &Rows,
    (seq, id): &(i64, String),
    take: i64,
    items: &mut Vec<(Key, Item)>,
) -> rusqlite::Result<()> {
    let Rows { kind, columns, width, table, shown, read } = *rows;
    let mut memberships = conn.prepare("SELECT library_id, seq FROM library_members WHERE user_id = ?1")?;
    let memberships: Vec<(String, i64)> =
        memberships.query_map([user], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
    let mut joined = conn.prepare(&format!(
        "SELECT {columns}, a.id, ?2 FROM {table} a WHERE a.library_id = ?1 AND {shown} \
         AND a.seq <= ?2 AND a.id > ?3 ORDER BY a.id LIMIT ?4"
    ))?;
    let mut changed = conn.prepare(&format!(
        "SELECT {columns}, a.id, a.seq FROM {table} a WHERE a.library_id = ?1 AND {shown} \
         AND (a.seq > ?2 OR (a.seq = ?2 AND a.id > ?3)) ORDER BY a.seq, a.id LIMIT ?4"
    ))?;
    let keyed = |row: &Row<'_>| Ok((Key { seq: row.get(width + 1)?, kind, id: row.get(width)? }, read(row)?));
    for (library, member_since) in memberships {
        let after = match member_since.cmp(seq) {
            Ordering::Greater => Some(""),
            Ordering::Equal => Some(id.as_str()),
            Ordering::Less => None,
        };
        if let Some(after) = after {
            for item in joined.query_map((&library, member_since, after, take), keyed)? {
                items.push(item?);
            }
        }
        let (from, after) = if *seq > member_since { (*seq, id.as_str()) } else { (member_since + 1, "") };
        for item in changed.query_map((&library, from, after, take), keyed)? {
            items.push(item?);
        }
    }
    Ok(())
}

/// The highest sequence numbers at which something changed for a user, 0 before anything did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Latest {
    pub anything: i64,
    /// Without faces, people and what the server suggests about them.
    pub library: i64,
}

/// What changed last for `user`. It moves when a sync of the user would return something new or the invitations,
/// duplicate suggestions, contribution rules, album links, notices, files of guests, shared albums, pins or suggestions
/// about people they see changed, which are not synced. An asset of a shared album counts with every change, also of what the
/// album does not tell, and for a shared smart album whatever changed about its owner's photos, any of which may come
/// into it or go. Other changes the user cannot see never do.
pub fn latest(conn: &Connection, user: Uuid) -> rusqlite::Result<Latest> {
    // One snapshot, so a change committed between the queries cannot be half counted.
    let tx = conn.unchecked_transaction()?;
    let mut latest = changed(&tx, user, |_| true)?;
    let (unsynced, suggested): (i64, i64) = tx
        .query_row(
            "SELECT max(u.invitations_seq, u.rules_seq, u.album_links_seq, u.notices_seq, u.guest_files_seq, \
                 u.pins_seq, coalesce(l.library, 0)), \
               coalesce(l.people, 0) FROM users u, \
               (SELECT max(max(l.invitations_seq, l.duplicates_seq)) AS library, max(l.people_seq) AS people \
                FROM libraries l JOIN library_members m ON m.library_id = l.id AND m.user_id = ?1) AS l \
             WHERE u.id = ?1",
            [user.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    latest.with(unsynced.max(super::album_members::latest(&tx, user)?), suggested);
    for (owner, rule) in super::album_rules::shared_with(&tx, user)? {
        let by_people = !rule.people.is_empty();
        let seen = changed(&tx, owner, |kind| {
            matches!(
                kind,
                kind::LIBRARY_GONE | kind::ASSET_GONE | kind::STACK_GONE | kind::LIBRARY | kind::STACK | kind::ASSET
            ) || by_people && is_about_people(kind)
        })?;
        latest.with(seen.library.max(super::album_rules::latest_entry(&tx, &rule)?), seen.anything);
    }
    Ok(latest)
}

impl Latest {
    fn with(&mut self, library: i64, people: i64) {
        self.library = self.library.max(library);
        self.anything = self.anything.max(self.library).max(people);
    }
}

fn is_about_people(kind: u8) -> bool {
    matches!(kind, kind::PERSON_GONE | kind::FACE_GONE | kind::PERSON | kind::FACE)
}

/// When something of `kinds` changed last for `user`.
fn changed(tx: &Connection, user: Uuid, kinds: impl Fn(u8) -> bool) -> rusqlite::Result<Latest> {
    let user = user.to_string();
    let mut latest = Latest::default();
    let mut count = |kind: u8, seq: Option<i64>| {
        let seq = seq.unwrap_or(0);
        if is_about_people(kind) { latest.with(0, seq) } else { latest.with(seq, 0) }
    };
    for (kind, inner) in SOURCES.iter().filter(|(kind, _)| kinds(*kind)) {
        let mut statement = tx.prepare(&format!("SELECT max(eseq) FROM ({inner})"))?;
        // Users are seen by everyone, so that query takes no user.
        let seq: Option<i64> = if statement.parameter_count() == 0 {
            statement.query_row([], |row| row.get(0))?
        } else {
            statement.query_row([&user], |row| row.get(0))?
        };
        count(*kind, seq);
    }
    // A row older than the membership counts at the membership's number, which its library row covers already.
    let mut memberships = tx.prepare("SELECT library_id FROM library_members WHERE user_id = ?1")?;
    let libraries: Vec<String> = memberships.query_map([&user], |row| row.get(0))?.collect::<Result<_, _>>()?;
    for Rows { kind, table, shown, .. } in [ASSETS, FACES].iter().filter(|rows| kinds(rows.kind)) {
        let mut newest = tx.prepare(&format!(
            "SELECT a.seq FROM {table} a WHERE a.library_id = ?1 AND {shown} ORDER BY a.seq DESC LIMIT 1"
        ))?;
        for library in &libraries {
            count(*kind, newest.query_row([library], |row| row.get(0)).optional()?);
        }
    }
    Ok(latest)
}

/// The tables of tombstones.
const TOMBSTONES: [&str; 7] = [
    "member_departures",
    "asset_departures",
    "stack_deletions",
    "album_deletions",
    "album_departures",
    "person_departures",
    "face_departures",
];

/// Has every client sync from the start, as after the library went back to an earlier state. Every sequence number from
/// here on is above `ahead` and any in use, so no cursor out there is taken for a current one.
pub fn start_over(conn: &Connection, ahead: i64) -> rusqlite::Result<()> {
    for table in TOMBSTONES {
        conn.execute(&format!("DELETE FROM {table}"), [])?;
    }
    let seq: i64 =
        conn.query_row("UPDATE sequence SET value = max(value, ?1) + 1 RETURNING value", [ahead], |row| row.get(0))?;
    conn.execute("UPDATE sync_horizon SET seq = ?1", [seq])?;
    conn.execute(
        "UPDATE users SET invitations_seq = ?1, rules_seq = ?1, album_links_seq = ?1, notices_seq = ?1, \
           shared_albums_seq = ?1, guest_files_seq = ?1, pins_seq = ?1",
        [seq],
    )?;
    conn.execute("UPDATE libraries SET invitations_seq = ?1, duplicates_seq = ?1, people_seq = ?1", [seq])?;
    Ok(())
}

/// The sequence number up to which what disappeared is no longer known.
pub fn horizon(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT seq FROM sync_horizon", [], |row| row.get(0))
}

/// Forgets tombstones recorded before `before` and moves the horizon past them, so a cursor that still needs them is
/// told to sync from the start.
pub fn prune(conn: &Connection, before: i64) -> rusqlite::Result<()> {
    for table in TOMBSTONES {
        conn.execute(
            &format!(
                "UPDATE sync_horizon SET seq = max(seq, coalesce((SELECT max(seq) FROM {table} WHERE created_at < ?1), 0)) \
                 WHERE id = 1"
            ),
            [before],
        )?;
        conn.execute(&format!("DELETE FROM {table} WHERE created_at < ?1"), [before])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Cursor, InvalidCursor, Key, kind};

    #[test]
    fn a_cursor_reads_back_what_it_wrote() {
        let within = Cursor::Within {
            last: Key {
                seq: 12,
                kind: kind::ALBUM_ASSET,
                id: format!("{}{}", uuid::Uuid::now_v7(), uuid::Uuid::now_v7()),
            },
            since: 3,
        };

        for cursor in [Cursor::Through(0), Cursor::Through(41), within] {
            assert_eq!(cursor.to_string().parse::<Cursor>(), Ok(cursor));
        }
        assert_eq!("1.15.ab.0".parse::<Cursor>(), Err(InvalidCursor));
        assert_eq!(kind::IN_CURSORS[usize::from(kind::ALBUM_ASSET)], 10, "as cursors out there have it");
        assert_eq!(format!("1.10.{}.0", "a".repeat(73)).parse::<Cursor>(), Err(InvalidCursor));
    }
}
