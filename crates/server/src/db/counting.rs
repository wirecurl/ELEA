//! Counts many lists of a user's libraries, such as collections or smart albums, in one pass. Left to SQLite each would
//! take one of its own, and look for the copies of every photo again.
//!
//! What belongs to a list is up to whoever asks. How copies and stacks show is what [`super::timeline::shown`] says, here
//! for all lists at once: a set of them is one number.

use std::collections::HashMap;

use rusqlite::types::{Type, Value};
use rusqlite::{Connection, OptionalExtension, Row, ToSql};
use uuid::Uuid;

use super::sight::{Libraries, seen_in};

/// Some of the lists, each a bit.
pub(super) type Set = u64;

/// How many lists there are in one pass.
pub(super) const AT_ONCE: usize = 64;

/// An asset outside the archive and the trash.
pub(super) struct Entry {
    pub id: Uuid,
    pub shared: bool,
    stack: Option<Uuid>,
    captured: Option<i64>,
    pub nanos: i64,
    pub created: i64,
    /// The lists it belongs to.
    pub of: Set,
}

impl Entry {
    /// When it is placed in the timeline.
    pub fn placed(&self) -> i64 {
        self.captured.unwrap_or(self.created)
    }
}

/// What the libraries show, by id. An asset `a` belongs to the lists whose condition holds, each given with its bit;
/// `params` are those of the conditions.
pub(super) fn entries(
    conn: &Connection,
    libraries: Libraries,
    lists: &[(usize, String)],
    params: &[(String, Value)],
) -> rusqlite::Result<Vec<Entry>> {
    let of: Vec<String> = lists
        .iter()
        .map(|(bit, condition)| format!("((({condition}) IS TRUE) << {bit})"))
        .chain(["0".to_owned()])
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
            of: row.get::<_, i64>(6)?.cast_unsigned(),
        })
    };
    let seen: [(&str, &dyn ToSql); 3] =
        [(":personal", &libraries.personal()), (":shared", &libraries.shared()), (":viewer", &libraries.viewer())];
    let params: Vec<_> =
        seen.into_iter().chain(params.iter().map(|(name, value)| (name.as_str(), value as &dyn ToSql))).collect();
    let mut entries = statement.query_map(&*params, entry)?.collect::<rusqlite::Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(|entry| entry.id);
    Ok(entries)
}

/// The SHA-256 of a file as the database writes it.
type Blob = [u8; 64];

/// Takes a personal asset out of each of the lists `from` in which the shared library shows an asset with its primary
/// file.
pub(super) fn leave_out_copies(conn: &Connection, entries: &mut [Entry], from: Set) -> rusqlite::Result<()> {
    let mut personal: Vec<(usize, Blob)> = Vec::new();
    // The lists in which the shared library shows the file.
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
        let Some(entry) = entries.get(index).filter(|entry| entry.id == asset && entry.of & from != 0) else {
            continue;
        };
        let blob = row.get_ref(1)?.as_str()?.as_bytes().try_into().map_err(|error| wrong(1, error))?;
        if entry.shared {
            *shared.entry(blob).or_default() |= entry.of & from;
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

/// Tells `show` of each asset that a list shows with the bit of the list: of a stack one for each list that something of
/// it belongs to.
pub(super) fn each_shown(
    conn: &Connection,
    entries: &[Entry],
    mut show: impl FnMut(usize, &Entry),
) -> rusqlite::Result<()> {
    let mut stacked: Vec<(Uuid, &Entry)> = Vec::new();
    for entry in entries.iter().filter(|entry| entry.of != 0) {
        if let Some(stack) = entry.stack {
            stacked.push((stack, entry));
            continue;
        }
        bits(entry.of).for_each(|bit| show(bit, entry));
    }
    stacked.sort_unstable_by_key(|(stack, _)| *stack);
    let mut key = conn.prepare("SELECT key_asset_id FROM stacks WHERE id = ?1")?;
    for members in stacked.chunk_by(|(a, _), (b, _)| a == b) {
        let key = key.query_row([members[0].0.to_string()], |row| id(row, 0)).optional()?;
        for bit in bits(members.iter().fold(0, |of, (_, entry)| of | entry.of)) {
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
                show(bit, first);
            }
        }
    }
    Ok(())
}

fn bits(mut of: Set) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let bit = (of != 0).then_some(of.trailing_zeros() as usize)?;
        of &= of - 1;
        Some(bit)
    })
}

/// By what the newest is found: a time, its nanoseconds and the id.
pub(super) type Newness = (i64, i64, Uuid);

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tally {
    pub count: u32,
    pub newest: Option<Newness>,
}

impl Tally {
    pub fn add(&mut self, newness: Newness) {
        self.count += 1;
        self.newest = self.newest.max(Some(newness));
    }
}

/// Reads an id without a copy of its text, as there are hundreds of thousands.
pub(super) fn id(row: &Row<'_>, index: usize) -> rusqlite::Result<Uuid> {
    Uuid::try_parse(row.get_ref(index)?.as_str()?).map_err(|error| wrong(index, error))
}

fn wrong(index: usize, error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into())
}
