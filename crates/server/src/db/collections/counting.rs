//! Counts the collections of a user in one pass through their libraries.
//!
//! What belongs to a collection is asked by [`Members`], as everywhere.

use std::collections::HashMap;

use base64ct::{Base64, Encoding};
use elea_protocol::{Collection, CollectionSummary};
use rusqlite::Connection;
use uuid::Uuid;

use super::{ALL, Members, Order};
use crate::db::counting::{self, Entry, Set, Tally, each_shown, id};
use crate::db::edits;
use crate::db::sight::Libraries;

/// What each collection of `user` that holds something shows, in the order of [`ALL`].
pub(super) fn count(
    conn: &Connection,
    libraries: Libraries,
    members: &[Members; ALL.len()],
) -> rusqlite::Result<Vec<CollectionSummary>> {
    let plain: Vec<(usize, String)> = members
        .iter()
        .enumerate()
        .filter(|(_, members)| is_plain(members.collection))
        .map(|(bit, members)| (bit, members.takes_in("a")))
        .collect();
    let mut entries = counting::entries(conn, libraries, &plain, &[])?;
    let edited = mark(conn, &mut entries, members)?;
    if libraries.personal().is_some() && libraries.shared().is_some() {
        counting::leave_out_copies(conn, &mut entries, Set::MAX)?;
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

fn tally(conn: &Connection, entries: &[Entry], edited: &HashMap<Uuid, i64>) -> rusqlite::Result<[Tally; ALL.len()]> {
    let mut tallies = [Tally::default(); ALL.len()];
    each_shown(conn, entries, |bit, entry| {
        tallies[bit].add(match ALL[bit] {
            Collection::RecentlyAdded => (entry.created, 0, entry.id),
            Collection::RecentlyEdited => (edited.get(&entry.id).copied().unwrap_or(0), 0, entry.id),
            _ => (entry.placed(), entry.nanos, entry.id),
        });
    })?;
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
