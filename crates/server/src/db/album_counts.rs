//! How much each album of a list shows, counted for all of them at once: of those filled by hand by a look at each of
//! their entries, of the smart ones by a pass through the libraries of each owner.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use elea_protocol::TimelineScope;
use jiff::civil::Date;
use rusqlite::{Connection, named_params};
use uuid::Uuid;

use super::album_access::{ALBUMS, IN_LIBRARY, shown};
use super::album_rules::Selection;
use super::counted::{At, Counted};
use super::counting::{self, AT_ONCE, Newness, Set, Tally, each_shown, id};
use super::sight::{Libraries, seen_in};
use super::timeline::PLACED;

/// What an album shows in short.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Summary {
    pub count: u32,
    /// When the asset placed last is placed.
    pub newest: Option<i64>,
    /// The asset that stands for the album unless its owner chose one: the one added last, of a smart album the one
    /// placed last.
    pub cover: Option<Uuid>,
}

/// What albums show as last counted, to answer a list of them without counting each time.
#[derive(Debug, Default)]
pub struct Counts {
    /// By album, and by user for those who hid something: only that makes a difference between those it shows the same to.
    smart: Counted<(Uuid, Option<Uuid>), Summary>,
    /// By user, who may see more in an album than another.
    by_hand: Counted<Uuid, Arc<HashMap<Uuid, Summary>>>,
}

/// What the albums filled by hand show `user`, those they own and those shared with them; those that show nothing may be
/// left out.
pub(super) fn by_hand(
    conn: &Connection,
    user: Uuid,
    today: Date,
    counts: &Counts,
) -> rusqlite::Result<Arc<HashMap<Uuid, Summary>>> {
    counts.by_hand.get(conn, today, user, || count_entries(conn, user).map(Arc::new))
}

#[derive(Default)]
struct Entries {
    count: u32,
    newest: Option<i64>,
    /// When the asset added last was added.
    last: Option<(i64, Uuid)>,
}

fn count_entries(conn: &Connection, user: Uuid) -> rusqlite::Result<HashMap<Uuid, Summary>> {
    let libraries = Libraries::of(conn, user, TimelineScope::All)?;
    // Looking each entry up takes several times as long as reading all there is in order.
    let mut statement = conn.prepare(&format!(
        "SELECT a.id, {PLACED} FROM assets a NOT INDEXED \
         WHERE {} AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL",
        seen_in("a"),
    ))?;
    let seen = statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
            },
            |row| Ok((id(row, 0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<HashMap<Uuid, i64>>>()?;

    let mut albums: HashMap<Uuid, Entries> = HashMap::new();
    // Those with something the user does not see in their own libraries, which somebody else may show them.
    let mut others: HashSet<Uuid> = HashSet::new();
    let mut statement = conn.prepare(&format!(
        "SELECT e.album_id, e.asset_id, e.added_at, e.added_by = ?1 FROM album_assets e WHERE e.album_id IN ({ALBUMS})"
    ))?;
    let mut rows = statement.query([user.to_string()])?;
    while let Some(row) = rows.next()? {
        let (album, asset) = (id(row, 0)?, id(row, 1)?);
        if let Some(&placed) = seen.get(&asset) {
            let entries = albums.entry(album).or_default();
            entries.count += 1;
            entries.newest = entries.newest.max(Some(placed));
            entries.last = entries.last.max(Some((row.get(2)?, asset)));
        } else if !row.get(3)? {
            others.insert(album);
        }
    }

    let from = format!("{} AND e.added_by <> ?1 AND NOT {IN_LIBRARY}", shown("?2"));
    let mut summary = conn.prepare(&format!("SELECT count(*), max({PLACED}) FROM {from}"))?;
    let mut last = conn
        .prepare(&format!("SELECT e.added_at, a.id FROM {from} ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1"))?;
    for album in others {
        let ids = (user.to_string(), album.to_string());
        let (count, newest): (u32, Option<i64>) =
            summary.query_row((&ids.0, &ids.1), |row| Ok((row.get(0)?, row.get(1)?)))?;
        if count > 0 {
            let entries = albums.entry(album).or_default();
            entries.count += count;
            entries.newest = entries.newest.max(newest);
            entries.last =
                entries.last.max(Some(last.query_row((&ids.0, &ids.1), |row| Ok((row.get(0)?, id(row, 1)?)))?));
        }
    }
    let summary = |entries: Entries| Summary {
        count: entries.count,
        newest: entries.newest,
        cover: entries.last.map(|(_, id)| id),
    };
    Ok(albums.into_iter().map(|(album, entries)| (album, summary(entries))).collect())
}

/// A smart album and what its rule matches.
pub(super) struct Smart {
    pub album: Uuid,
    pub owner: Uuid,
    pub selection: Selection,
}

/// What the smart albums show `user`; with `only_known`, those are missing that would have to be counted.
pub(super) fn smart(
    conn: &Connection,
    user: Uuid,
    albums: &[Smart],
    today: Date,
    counts: &Counts,
    only_known: bool,
) -> rusqlite::Result<HashMap<Uuid, Summary>> {
    let hidden = conn
        .prepare("SELECT asset_id FROM hidden_assets WHERE user_id = ?1")?
        .query_map([user.to_string()], |row| id(row, 0))?
        .collect::<rusqlite::Result<HashSet<Uuid>>>()?;
    let question = |album| (album, if hidden.is_empty() { None } else { Some(user) });
    let at = At::on(conn, today)?;
    let mut summaries = HashMap::new();
    let mut unknown: BTreeMap<Uuid, Vec<&Smart>> = BTreeMap::new();
    for album in albums {
        if let Some(known) = counts.smart.known(at, &question(album.album)) {
            summaries.insert(album.album, known);
        } else if !only_known {
            unknown.entry(album.owner).or_default().push(album);
        }
    }
    for albums in unknown.values().flat_map(|of_owner| of_owner.chunks(AT_ONCE)) {
        let selections: Vec<&Selection> = albums.iter().map(|album| &album.selection).collect();
        let counted = count_matches(conn, albums[0].owner, &selections, &hidden)?;
        let counted = || albums.iter().map(|album| album.album).zip(counted.iter().copied());
        counts.smart.keep(at, counted().map(|(album, summary)| (question(album), summary)));
        summaries.extend(counted());
    }
    Ok(summaries)
}

/// What at most [`AT_ONCE`] rules of `owner` match, without what is `hidden`.
fn count_matches(
    conn: &Connection,
    owner: Uuid,
    selections: &[&Selection],
    hidden: &HashSet<Uuid>,
) -> rusqlite::Result<Vec<Summary>> {
    let libraries = Libraries::of(conn, owner, TimelineScope::All)?;
    let (mut conditions, mut params) = (Vec::new(), Vec::new());
    // The lists that show something of the personal and of the shared library.
    let (mut personal, mut shared): (Set, Set) = (0, 0);
    for (list, selection) in selections.iter().enumerate() {
        let (condition, taken) = selection.condition(list);
        conditions.push((list, condition));
        params.extend(taken);
        personal |= Set::from(selection.libraries().personal().is_some()) << list;
        shared |= Set::from(selection.libraries().shared().is_some()) << list;
    }
    let mut entries = counting::entries(conn, libraries, &conditions, &params)?;
    for entry in &mut entries {
        entry.of &= if entry.shared { shared } else { personal };
    }
    if personal & shared != 0 {
        counting::leave_out_copies(conn, &mut entries, personal & shared)?;
    }
    let mut tallies = vec![Tally::default(); selections.len()];
    each_shown(conn, &entries, |list, entry| {
        if !hidden.contains(&entry.id) {
            tallies[list].add((entry.placed(), entry.nanos, entry.id));
        }
    })?;
    let summary = |tally: Tally| {
        let (newest, cover) = tally.newest.map(|(placed, _, asset): Newness| (placed, asset)).unzip();
        Summary { count: tally.count, newest, cover }
    };
    Ok(tallies.into_iter().map(summary).collect())
}

#[cfg(test)]
pub(crate) mod tests;
