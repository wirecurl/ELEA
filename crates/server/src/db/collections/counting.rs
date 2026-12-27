//! Counts the collections of a user in one pass through their libraries. Left to SQLite each would take one of its own,
//! and look for the copies of every photo again.
//!
//! What belongs to a collection is asked by [`Members`], as everywhere. How copies and stacks show is what
//! [`super::super::timeline::shown`] says, here for all collections at once: a set of them is one number.

use std::collections::HashMap;

use base64ct::{Base64, Encoding};
use elea_protocol::{Collection, CollectionSummary};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, named_params};
use uuid::Uuid;

use super::{ALL, Members, Order};
use crate::db::edits;
use crate::db::sight::{Libraries, seen_in};

/// Some of [`ALL`], each a bit at its place there.
type Set = u16;

/// An asset outside the archive and the trash.
struct Entry {
    id: Uuid,
    shared: bool,
    stack: Option<Uuid>,
    captured: Option<i64>,
    nanos: i64,
    created: i64,
    /// The collections it belongs to.
    of: Set,
}

/// By what the newest is found: a time, its nanoseconds and the id.
type Newness = (i64, i64, Uuid);

#[derive(Default)]
struct Tally {
    count: u32,
    newest: Option<Newness>,
}

impl Tally {
    fn add(&mut self, newness: Newness) {
        self.count += 1;
        self.newest = self.newest.max(Some(newness));
    }
}

/// What each collection of `user` that holds something shows, in the order of [`ALL`].
pub(super) fn count(
    conn: &Connection,
    libraries: Libraries,
    members: &[Members; ALL.len()],
) -> rusqlite::Result<Vec<CollectionSummary>> {
    let mut entries = entries(conn, libraries, members)?;
    let edited = mark(conn, &mut entries, members)?;
    if libraries.personal().is_some() && libraries.shared().is_some() {
        leave_out_copies(conn, &mut entries)?;
    }
    let tallies = tally(conn, &entries, &edited)?;
    let mut summaries = Vec::new();
    for (collection, tally) in ALL.into_iter().zip(tallies) {
        let Some((_, _, cover)) = tally.newest else { continue };
        summaries.push(CollectionSummary {
            collection,
            asset_count: tally.count,
            cover_asset_id: cover,
            cover_thumbhash: thumbhash(conn, cover)?,
        });
    }
    Ok(summaries)
}

/// Whether the pass through the libraries tells by itself what belongs to the collection.
fn is_plain(collection: Collection) -> bool {
    matches!(collection, Collection::RecentlyAdded | Collection::TakenByMe | Collection::Videos | Collection::Bursts)
}

fn entries(conn: &Connection, libraries: Libraries, members: &[Members]) -> rusqlite::Result<Vec<Entry>> {
    let of: Vec<String> = members
        .iter()
        .enumerate()
        .filter(|(_, members)| is_plain(members.collection))
        .map(|(bit, members)| format!("((({}) IS TRUE) << {bit})", members.takes_in("a")))
        .collect();
    // The index of the libraries would lead back and forth through the table, which takes longer than all of it in order.
    let mut statement = conn.prepare(&format!(
        "SELECT a.id, a.library_id IS :shared, a.stack_id, a.captured_local, coalesce(a.captured_nanos, 0), \
           a.created_at, {} \
         FROM assets a NOT INDEXED \
         WHERE {} AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL AND a.archived = 0",
        of.join(" | "),
        seen_in("a"),
    ))?;
    let entry = |row: &Row<'_>| {
        Ok(Entry {
            id: id(row, 0)?,
            shared: row.get(1)?,
            stack: row.get_ref(2)?.as_str_or_null()?.map(|_| id(row, 2)).transpose()?,
            captured: row.get(3)?,
            nanos: row.get(4)?,
            created: row.get(5)?,
            of: row.get(6)?,
        })
    };
    let seen = named_params! {
        ":personal": libraries.personal(),
        ":shared": libraries.shared(),
        ":viewer": libraries.viewer(),
    };
    let mut entries = statement.query_map(seen, entry)?.collect::<rusqlite::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(|entry| entry.id);
    Ok(entries)
}

/// Adds the collections that are known by a list of their assets, which is short beside the libraries. Returns when the
/// user edited what they edited last.
fn mark(conn: &Connection, entries: &mut [Entry], members: &[Members]) -> rusqlite::Result<HashMap<Uuid, i64>> {
    let mut edited = HashMap::new();
    for (bit, members) in members.iter().enumerate().filter(|(_, members)| !is_plain(members.collection)) {
        let edited_at = match members.order() {
            Some(Order::Edited(time)) => Some(time),
            _ => None,
        };
        let mut statement = conn.prepare(&format!(
            "SELECT a.id, {} FROM assets a INDEXED BY sqlite_autoindex_assets_1 WHERE {}",
            edited_at.as_deref().unwrap_or("NULL"),
            members.takes_in("a"),
        ))?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let asset = id(row, 0)?;
            let Ok(index) = entries.binary_search_by_key(&asset, |entry| entry.id) else { continue };
            entries[index].of |= 1 << bit;
            if let Some(time) = row.get(1)? {
                edited.insert(asset, time);
            }
        }
    }
    Ok(edited)
}

/// The SHA-256 of a file as the database writes it.
type Blob = [u8; 64];

/// Takes a personal asset out of each collection in which the shared library shows an asset with its primary file.
fn leave_out_copies(conn: &Connection, entries: &mut [Entry]) -> rusqlite::Result<()> {
    let mut personal: Vec<(usize, Blob)> = Vec::new();
    // The collections in which the shared library shows the file.
    let mut shared: HashMap<Blob, Set> = HashMap::new();
    let mut statement = conn.prepare(
        "SELECT asset_id, blob_sha256 FROM resources INDEXED BY sqlite_autoindex_resources_2 ORDER BY asset_id",
    )?;
    let mut rows = statement.query([])?;
    let mut index = 0;
    while let Some(row) = rows.next()? {
        let asset = id(row, 0)?;
        while entries.get(index).is_some_and(|entry| entry.id < asset) {
            index += 1;
        }
        let Some(entry) = entries.get(index).filter(|entry| entry.id == asset && entry.of != 0) else { continue };
        let blob = row.get_ref(1)?.as_str()?.as_bytes().try_into().map_err(|error| wrong(1, error))?;
        if entry.shared {
            *shared.entry(blob).or_default() |= entry.of;
        } else {
            personal.push((index, blob));
        }
    }
    let mut is_primary = conn.prepare(
        "SELECT EXISTS (SELECT 1 FROM assets a JOIN resources p ON p.id = a.primary_resource_id \
           WHERE a.id = ?1 AND p.blob_sha256 = ?2)",
    )?;
    for files in personal.chunk_by(|(a, _), (b, _)| a == b) {
        for (index, blob) in files {
            let Some(of_copies) = shared.get(blob) else { continue };
            if files.len() > 1 {
                let blob = std::str::from_utf8(blob)?;
                if !is_primary.query_row((entries[*index].id.to_string(), blob), |row| row.get(0))? {
                    continue;
                }
            }
            entries[*index].of &= !of_copies;
        }
    }
    Ok(())
}

/// Counts what is left, a stack once in each collection something of it belongs to.
fn tally(conn: &Connection, entries: &[Entry], edited: &HashMap<Uuid, i64>) -> rusqlite::Result<[Tally; ALL.len()]> {
    let mut tallies: [Tally; ALL.len()] = Default::default();
    let newness = |bit: usize, entry: &Entry| match ALL[bit] {
        Collection::RecentlyAdded => (entry.created, 0, entry.id),
        Collection::RecentlyEdited => (edited.get(&entry.id).copied().unwrap_or(0), 0, entry.id),
        _ => (entry.captured.unwrap_or(entry.created), entry.nanos, entry.id),
    };
    let mut stacked: Vec<(Uuid, &Entry)> = Vec::new();
    for entry in entries.iter().filter(|entry| entry.of != 0) {
        if let Some(stack) = entry.stack {
            stacked.push((stack, entry));
            continue;
        }
        for (bit, tally) in tallies.iter_mut().enumerate().filter(|(bit, _)| entry.of >> bit & 1 == 1) {
            tally.add(newness(bit, entry));
        }
    }
    stacked.sort_unstable_by_key(|(stack, _)| *stack);
    let mut key = conn.prepare("SELECT key_asset_id FROM stacks WHERE id = ?1")?;
    for members in stacked.chunk_by(|(a, _), (b, _)| a == b) {
        let key = key.query_row([members[0].0.to_string()], |row| id(row, 0)).optional()?;
        for (bit, tally) in tallies.iter_mut().enumerate() {
            let first =
                members.iter().map(|(_, entry)| *entry).filter(|entry| entry.of >> bit & 1 == 1).min_by_key(|entry| {
                    (
                        Some(entry.id) != key,
                        entry.captured.is_none(),
                        entry.captured.unwrap_or(0),
                        entry.nanos,
                        entry.id,
                    )
                });
            if let Some(first) = first {
                tally.add(newness(bit, first));
            }
        }
    }
    Ok(tallies)
}

fn thumbhash(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<String>> {
    let bytes: Option<Vec<u8>> = conn.query_row(
        &format!("SELECT {} FROM assets a WHERE a.id = ?1", edits::shown!("thumbhash")),
        [asset.to_string()],
        |row| row.get(0),
    )?;
    Ok(bytes.map(|bytes| Base64::encode_string(&bytes)))
}

/// Reads an id without a copy of its text, as there are hundreds of thousands.
fn id(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    Uuid::try_parse(row.get_ref(index)?.as_str()?).map_err(|error| wrong(index, error))
}

fn wrong(index: usize, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into())
}
