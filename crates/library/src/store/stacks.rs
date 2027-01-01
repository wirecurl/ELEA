//! Stacks of an Elea library. Where the timeline shows one it stands for all its photos: as its key photo or, where
//! that is not shown, as the earliest that is. Order and choice are the server's, so every client shows the same.

use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use rusqlite::{CachedStatement, Connection, Row, Rows, ToSql};

use super::{COLUMNS, Store, asset_row, collections, lock, trips, visible};
use crate::error::Result;
use crate::model::{AssetRow, LibraryFilter, Scope, StackMember};
use crate::search::{PhotoSearch, SearchFilters};

/// What [`Standing::read`] reads of asset `a`, after [`COLUMNS`].
pub(super) const STACK_COLUMNS: &str = "a.stack_id, a.library_id,
    a.id IS NOT (SELECT key_asset_id FROM stacks WHERE id = a.stack_id), a.is_dated, a.taken_nanos, a.id";
const FIRST_STACK_COLUMN: usize = 14;
/// Where a query has what it reads after them.
pub(super) const NEXT_COLUMN: usize = FIRST_STACK_COLUMN + 6;

/// The part of a stack in one library. A queued move may have taken some of its photos to the other library, where the
/// server will make them a stack of their own.
pub(super) type Group = (String, String);

/// Where an asset stands in its stack.
pub(super) struct Standing {
    group: Group,
    /// Whether it is another than the key photo.
    follows_key: bool,
    capture: Capture,
}

/// Orders the photos of a stack: the undated last, then by local capture time, then by id.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Capture {
    undated: bool,
    local_time: i64,
    nanos: i64,
    id: String,
}

impl Standing {
    /// Reads [`STACK_COLUMNS`]; `None` outside a stack.
    pub fn read(row: &Row<'_>, asset: &AssetRow) -> rusqlite::Result<Option<Self>> {
        let Some(stack) = row.get(FIRST_STACK_COLUMN)? else { return Ok(None) };
        let dated: bool = row.get(FIRST_STACK_COLUMN + 3)?;
        Ok(Some(Self {
            // Only Elea assets are stacked, and each is in a library.
            group: (stack, row.get(FIRST_STACK_COLUMN + 1)?),
            follows_key: row.get(FIRST_STACK_COLUMN + 2)?,
            capture: Capture {
                undated: !dated,
                local_time: if dated { asset.local_time } else { 0 },
                nanos: if dated { row.get(FIRST_STACK_COLUMN + 4)? } else { 0 },
                id: row.get(FIRST_STACK_COLUMN + 5)?,
            },
        }))
    }

    /// Its stack, and how it ranks there: the least of those a view shows stands for all.
    pub fn ranked(self) -> (Group, Rank) {
        (self.group, (self.follows_key, self.capture))
    }
}

pub(super) type Rank = (bool, Capture);

/// The asset that stands for a stack so far, and how many were seen.
struct Shown {
    position: usize,
    rank: Rank,
    count: u32,
}

/// Reads `rows` of [`COLUMNS`] and [`STACK_COLUMNS`], all that a view shows, and leaves one of each stack. `with` reads
/// what else is wanted of a row.
pub(super) fn once_each<T>(
    rows: &mut Rows<'_>,
    with: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<(AssetRow, T)>> {
    let mut assets: Vec<(AssetRow, T)> = Vec::new();
    let mut stacks: HashMap<Group, Shown> = HashMap::new();
    let mut hidden = Vec::new();
    while let Some(row) = rows.next()? {
        let asset = asset_row(row)?;
        let position = assets.len();
        assets.push((asset, with(row)?));
        let Some(standing) = Standing::read(row, &asset)? else { continue };
        let (group, rank) = standing.ranked();
        match stacks.entry(group) {
            Entry::Vacant(entry) => {
                entry.insert(Shown { position, rank, count: 1 });
            }
            Entry::Occupied(mut entry) => {
                let shown = entry.get_mut();
                shown.count += 1;
                if rank < shown.rank {
                    hidden.push(std::mem::replace(&mut shown.position, position));
                    shown.rank = rank;
                } else {
                    hidden.push(position);
                }
            }
        }
    }
    for shown in stacks.values().filter(|shown| shown.count > 1) {
        assets[shown.position].0.stack = shown.count;
    }
    hidden.sort_unstable();
    let mut hidden = hidden.into_iter().peekable();
    let mut position = 0;
    assets.retain(|_| {
        position += 1;
        hidden.next_if_eq(&(position - 1)).is_none()
    });
    Ok(assets)
}

/// Looks up the stacks of a few assets one by one, with all that a view shows of each.
pub(super) struct Stacks<'a> {
    members: CachedStatement<'a>,
    parameter: Option<(&'static str, Cow<'a, str>)>,
}

impl<'a> Stacks<'a> {
    /// `None` for a scope that shows every asset on its own.
    pub fn prepare(
        connection: &'a Connection,
        scope: &'a Scope,
        filter: LibraryFilter,
        now: i64,
    ) -> Result<Option<Self>> {
        match scope {
            Scope::Memory(_) => return Self::of_the_library(connection, filter).map(Some),
            Scope::Search(id) => return Self::of_the_search(connection, id, now).map(Some),
            _ => {}
        }
        let Some(condition) = condition(scope, LibraryFilter::clause_once_for_few, filter, now) else {
            return Ok(None);
        };
        let members = connection.prepare_cached(&members_sql(&condition))?;
        Ok(Some(Self { members, parameter: parameter(scope) }))
    }

    /// The stacks as the timeline of the whole library shows them.
    pub fn of_the_library(connection: &'a Connection, filter: LibraryFilter) -> Result<Self> {
        let condition = format!("{} {}", visible("a"), filter.clause_once_for_few(&visible("s")));
        Ok(Self { members: connection.prepare_cached(&members_sql(&condition))?, parameter: None })
    }

    /// The stacks as a search shows them: what its filters leave of each.
    pub fn of_the_search(connection: &'a Connection, id: &str, now: i64) -> Result<Self> {
        let filters = PhotoSearch::with_id(id).filters;
        let condition = searched(&filters, LibraryFilter::clause_once_for_few, now);
        let members = connection.prepare_cached(&members_sql(&condition))?;
        Ok(Self { members, parameter: wanted(&filters) })
    }

    /// What the view shows of a stack, the earliest first.
    fn members(&mut self, (stack, library): &Group) -> Result<Vec<StackMember>> {
        let mut parameters: Vec<(&str, &dyn ToSql)> = vec![(":stack", stack), (":library", library)];
        if let Some((name, value)) = &self.parameter {
            parameters.push((name, value));
        }
        let mut rows = self.members.query(&parameters[..])?;
        let mut members = Vec::new();
        while let Some(row) = rows.next()? {
            let asset = asset_row(row)?;
            if let Some(standing) = Standing::read(row, &asset)? {
                members.push((standing.capture, StackMember { asset, is_key: !standing.follows_key }));
            }
        }
        members.sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
        Ok(members.into_iter().map(|(_, member)| member).collect())
    }

    /// Leaves of `rows` those that stand for their stack in the view, with its count. `stands` picks from the photos
    /// of a stack the key of the one that does. An asset the view does not show stays as it is.
    fn once_each(
        &mut self,
        rows: &mut Rows<'_>,
        stands: impl Fn(&[StackMember], i64) -> Option<i64>,
    ) -> Result<Vec<AssetRow>> {
        let mut assets = Vec::new();
        let mut stacks: HashMap<Group, (Vec<StackMember>, Option<i64>)> = HashMap::new();
        while let Some(row) = rows.next()? {
            let mut asset = asset_row(row)?;
            if let Some(standing) = Standing::read(row, &asset)? {
                let (members, shown) = match stacks.entry(standing.group) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let members = self.members(entry.key())?;
                        entry.insert((members, None))
                    }
                };
                if members.iter().any(|member| member.asset.key == asset.key) {
                    if shown.is_none() {
                        *shown = stands(members, asset.key);
                    }
                    if *shown != Some(asset.key) {
                        continue;
                    }
                    asset.stack = count(members);
                }
            }
            assets.push(asset);
        }
        Ok(assets)
    }

    /// As the timeline of the whole view shows them: each stack as its key photo or its earliest.
    pub fn as_in_the_view(&mut self, rows: &mut Rows<'_>) -> Result<Vec<AssetRow>> {
        self.once_each(rows, |members, _| {
            members.iter().find(|member| member.is_key).or_else(|| members.first()).map(|member| member.asset.key)
        })
    }

    /// Each stack as the first of its photos among `rows`.
    pub fn by_the_first(&mut self, rows: &mut Rows<'_>) -> Result<Vec<AssetRow>> {
        self.once_each(rows, |_, first| Some(first))
    }
}

impl Store {
    /// What `scope` shows of the stack of an asset, the earliest first; empty when it shows the asset on its own.
    pub fn stack(&self, scope: &Scope, filter: LibraryFilter, key: i64, now: i64) -> Result<Vec<StackMember>> {
        let connection = lock(&self.reader);
        let Some(mut stacks) = Stacks::prepare(&connection, scope, filter, now)? else { return Ok(Vec::new()) };
        let Some(group) = group_of(&connection, key)? else { return Ok(Vec::new()) };
        let mut members = stacks.members(&group)?;
        let count = count(&members);
        if count == 0 || !members.iter().any(|member| member.asset.key == key) {
            return Ok(Vec::new());
        }
        for member in &mut members {
            member.asset.stack = count;
        }
        Ok(members)
    }

    /// The assets with `keys`, each followed by the others `scope` shows of its stack.
    pub fn with_stacks(&self, scope: &Scope, filter: LibraryFilter, keys: &[i64], now: i64) -> Result<Vec<i64>> {
        let connection = lock(&self.reader);
        let Some(mut stacks) = Stacks::prepare(&connection, scope, filter, now)? else { return Ok(keys.to_vec()) };
        let mut seen = std::collections::HashSet::new();
        let mut all = Vec::with_capacity(keys.len());
        for &key in keys {
            if seen.insert(key) {
                all.push(key);
            }
            let Some(group) = group_of(&connection, key)? else { continue };
            let members = stacks.members(&group)?;
            if members.iter().any(|member| member.asset.key == key) {
                all.extend(members.iter().map(|member| member.asset.key).filter(|&member| seen.insert(member)));
            }
        }
        Ok(all)
    }
}

/// How many photos a tile stands for; 0 when only for itself.
fn count(members: &[StackMember]) -> u32 {
    if members.len() > 1 { u32::try_from(members.len()).unwrap_or(u32::MAX) } else { 0 }
}

fn group_of(connection: &Connection, key: i64) -> Result<Option<Group>> {
    let mut statement =
        connection.prepare_cached("SELECT stack_id, library_id FROM assets WHERE key = ?1 AND stack_id IS NOT NULL")?;
    let mut rows = statement.query([key])?;
    Ok(rows.next()?.map(|row| Ok::<_, rusqlite::Error>((row.get(0)?, row.get(1)?))).transpose()?)
}

fn members_sql(condition: &str) -> String {
    format!(
        "SELECT {COLUMNS}, {STACK_COLUMNS} FROM assets a INDEXED BY assets_by_stack
         WHERE a.stack_id = :stack AND a.library_id = :library AND {condition}"
    )
}

/// What a scope that shows stacks shows, as an SQL condition on asset `a` with the [`parameter`] of the scope; `None` for
/// the others. `once` is how the library filter leaves out copies. A person is of one library, so no filter applies.
pub(super) fn condition(
    scope: &Scope,
    once: impl Fn(LibraryFilter, &str) -> String,
    filter: LibraryFilter,
    now: i64,
) -> Option<String> {
    if let Scope::Search(id) = scope {
        return PhotoSearch::filters_alone(id).map(|filters| searched(&filters, once, now));
    }
    let condition = shown(scope, "a", now)?;
    if matches!(scope, Scope::Person(_)) {
        return Some(condition);
    }
    // A personal copy steps back only for one this scope shows as well.
    Some(format!("{condition} {}", once(filter, &shown(scope, "s", now)?)))
}

/// What the `filters` of a search leave, whichever libraries the timeline shows.
fn searched(filters: &SearchFilters, once: impl Fn(LibraryFilter, &str) -> String, now: i64) -> String {
    let fits = |x| {
        let view = if filters.archived { format!("{x}.is_trashed = 0") } else { visible(x) };
        format!("{view}{}", passes(filters, x, now))
    };
    format!("{} {}", fits("a"), once(filters.library, &fits("s")))
}

/// The condition of the `filters` but the library on the asset `x`, each part of which begins with AND, with their
/// [`wanted`].
pub(super) fn passes(filters: &SearchFilters, x: &str, now: i64) -> String {
    let within = filters
        .collection
        .map(|collection| format!(" AND ({})", collections::fits(collection, x, now)))
        .unwrap_or_default();
    format!("{}{within}{}", filters.facts(x), filters.labels(x))
}

pub(super) fn wanted(filters: &SearchFilters) -> Option<(&'static str, Cow<'static, str>)> {
    filters.keyword_keys().map(|keys| (":keywords", keys.into()))
}

/// The part of [`condition`] without the libraries, on the asset `x`.
fn shown(scope: &Scope, x: &str, now: i64) -> Option<String> {
    let visible = visible(x);
    Some(match scope {
        Scope::Library => visible,
        // Immich keeps archived favourites among them; an Elea server does not.
        Scope::Favorites => format!(
            "{x}.is_favorite = 1 AND {x}.is_trashed = 0
                AND ({x}.visibility = 'timeline' OR {x}.visibility = 'archive' AND {x}.library_id IS NULL)"
        ),
        Scope::Collection(collection) => format!("{visible} AND {}", collections::fits(*collection, x, now)),
        Scope::Archive => format!("{x}.visibility = 'archive' AND {x}.is_trashed = 0"),
        Scope::Place(_) => format!("{visible} AND {x}.city = :place"),
        Scope::Trip(_) => format!("{} AND {visible}", trips::taken_on(x)),
        // Immich shows archived photos of a person too; it names them as members, an Elea server by their faces.
        Scope::Person(_) => format!(
            "{x}.is_trashed = 0 AND ({x}.visibility = 'timeline' OR {x}.library_id IS NULL) AND {x}.id IN (
                SELECT asset_id FROM members WHERE collection = 'person:' || :person
                UNION ALL SELECT asset_id FROM faces WHERE person_id = :person)"
        ),
        Scope::Trash
        | Scope::Album(_)
        | Scope::Memory(_)
        | Scope::Search(_)
        | Scope::Notice(_)
        | Scope::Hidden
        | Scope::Guests(_) => return None,
    })
}

/// The parameter in the [`condition`] of a scope.
pub(super) fn parameter(scope: &Scope) -> Option<(&'static str, Cow<'_, str>)> {
    match scope {
        Scope::Place(city) => Some((":place", city.into())),
        Scope::Person(id) => Some((":person", id.into())),
        Scope::Trip(id) => Some((":trip", id.into())),
        Scope::Search(id) => wanted(&PhotoSearch::with_id(id).filters),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use elea_protocol::Collection;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::Change;
    use crate::error::Error;
    use crate::model::flags;
    use crate::store::mirror::tests::Household;

    /// A burst of three of anna's with its id and keys, the earliest first and the second its key photo.
    struct Burst {
        home: Household,
        id: Uuid,
        photos: [i64; 3],
    }

    fn burst(shared: bool, contributors: [fn(&Household) -> Uuid; 3], fields: &Value) -> Burst {
        let home = Household::new();
        let id = Uuid::now_v7();
        // Uploaded in another order than taken, all within one second.
        let ids: [Uuid; 3] = std::array::from_fn(|_| Uuid::now_v7());
        let nanos = [(ids[2], 100_000_000), (ids[0], 400_000_000), (ids[1], 700_000_000)];
        let assets: Vec<Value> = nanos
            .iter()
            .zip(contributors)
            .map(|(&(photo, nanos), contributor)| {
                let mut asset = home.asset(photo, shared, contributor(&home));
                asset["stackId"] = json!(id);
                asset["capture"] = json!({
                    "local": format!("2026-12-20T10:00:00.{nanos:09}"), "offsetSeconds": 3600, "source": "offset"
                });
                for (name, value) in fields.as_object().expect("fields") {
                    asset[name] = value.clone();
                }
                asset
            })
            .collect();
        home.sync(&json!({ "assets": assets, "stacks": [home.stack(id, shared, nanos[1].0)] }));
        let photos = nanos.map(|(photo, _)| home.key(photo));
        Burst { home, id, photos }
    }

    fn anna(home: &Household) -> Uuid {
        home.anna
    }

    fn ben(home: &Household) -> Uuid {
        home.ben
    }

    fn mine() -> Burst {
        burst(false, [anna; 3], &json!({}))
    }

    impl Burst {
        /// The keys a scope shows with what each stands for.
        fn shown_in(&self, scope: &Scope, filter: LibraryFilter) -> Vec<(i64, u32)> {
            let rows = self.home.store.timeline(scope, filter, 0).expect("timeline");
            rows.iter().map(|row| (row.key, row.stack)).collect()
        }

        fn shown(&self) -> Vec<(i64, u32)> {
            self.shown_in(&Scope::Library, LibraryFilter::All)
        }

        /// The photos of the stack in a scope with the key photo's place among them.
        fn opened(&self, scope: &Scope, key: i64) -> (Vec<i64>, Option<usize>) {
            let members = self.home.store.stack(scope, LibraryFilter::All, key, 0).expect("stack");
            assert!(members.iter().all(|member| usize::try_from(member.asset.stack) == Ok(members.len())));
            (members.iter().map(|member| member.asset.key).collect(), members.iter().position(|member| member.is_key))
        }

        fn whole(&self, scope: &Scope, keys: &[i64]) -> Vec<i64> {
            self.home.store.with_stacks(scope, LibraryFilter::All, keys, 0).expect("stacks")
        }

        fn ids(&self, keys: &[i64]) -> Vec<String> {
            self.home.store.asset_ids(keys).expect("ids")
        }

        fn change(&self, change: Change) {
            self.home.store.enqueue(&[change]).expect("change");
        }

        fn pick(&self, key: i64) {
            self.change(Change::KeyPhoto { id: self.ids(&[key]).remove(0) });
        }

        /// The server refuses the next change.
        fn refuse(&self) {
            let (id, _) = self.home.store.next_change().expect("next").expect("queued");
            self.home.store.reject(id).expect("reject");
        }
    }

    #[test]
    fn a_stack_shows_once_as_its_key_photo() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        assert_eq!(burst.shown(), [(key, 3)]);
        for member in burst.photos {
            assert_eq!(burst.opened(&Scope::Library, member), (vec![first, key, last], Some(1)), "earliest first");
        }
    }

    #[test]
    fn a_stack_without_its_key_photo_shows_as_its_earliest() {
        type Leave = fn(Vec<String>) -> Change;
        let leaves: [(Leave, Scope); 2] = [
            (|ids| Change::Trash { ids }, Scope::Trash),
            (|ids| Change::Archive { ids, archived: true }, Scope::Archive),
        ];
        for (leave, gone) in leaves {
            let burst = mine();
            let [first, key, last] = burst.photos;
            burst.change(leave(burst.ids(&[key])));
            assert_eq!(burst.shown(), [(first, 2)]);
            assert_eq!(burst.opened(&Scope::Library, first), (vec![first, last], None));
            assert_eq!(burst.shown_in(&gone, LibraryFilter::All), [(key, 0)], "on its own");
            assert_eq!(burst.opened(&gone, key), (vec![], None));
            assert_eq!(burst.opened(&Scope::Library, key), (vec![], None), "it is not in the timeline");

            // The last one left is no stack to look at.
            burst.change(leave(burst.ids(&[first])));
            assert_eq!(burst.shown(), [(last, 0)]);
            assert_eq!(burst.opened(&Scope::Library, last), (vec![], None));

            burst.refuse();
            burst.refuse();
            assert_eq!(burst.shown(), [(key, 3)]);
        }
    }

    #[test]
    fn a_stack_that_came_before_what_is_known_of_it_shows_as_its_earliest() {
        let burst = mine();
        lock(&burst.home.store.writer).execute("DELETE FROM stacks", []).expect("delete");
        assert_eq!(burst.shown(), [(burst.photos[0], 3)]);
    }

    #[test]
    fn photos_without_a_capture_time_come_last() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        let mut undated = burst.home.asset(burst.home.id(first), false, burst.home.anna);
        undated["stackId"] = json!(burst.id);
        burst.home.sync(&json!({ "assets": [undated] }));
        assert_eq!(burst.opened(&Scope::Library, key).0, [key, last, first]);
        burst.change(Change::Trash { ids: burst.ids(&[key]) });
        assert_eq!(burst.shown(), [(last, 2)]);
    }

    #[test]
    fn every_view_shows_a_stack_by_what_it_shows_of_it() {
        let place = json!({ "id": 1, "city": "Lisbon", "region": null, "countryCode": "PT", "latitude": 38.7, "longitude": -9.1 });
        let burst = burst(false, [anna; 3], &json!({ "place": place }));
        let [first, key, last] = burst.photos;
        burst.change(Change::Favorite { ids: burst.ids(&[first, last]), favorite: true });
        assert_eq!(burst.shown_in(&Scope::Favorites, LibraryFilter::All), [(first, 2)], "the key photo is none");
        assert_eq!(burst.opened(&Scope::Favorites, last).0, [first, last]);
        assert_eq!(burst.shown_in(&Scope::Collection(Collection::RecentlyAdded), LibraryFilter::All), [(key, 3)]);
        assert_eq!(burst.shown_in(&Scope::Collection(Collection::Videos), LibraryFilter::All), []);

        let lisbon = Scope::Place("Lisbon".to_owned());
        assert_eq!(burst.shown_in(&lisbon, LibraryFilter::All), [(key, 3)]);
        assert_eq!(burst.opened(&lisbon, key), (vec![first, key, last], Some(1)));
        assert_eq!(burst.shown_in(&Scope::Place("Porto".to_owned()), LibraryFilter::All), []);

        burst.change(Change::Archive { ids: burst.ids(&burst.photos), archived: true });
        assert_eq!(burst.shown_in(&Scope::Archive, LibraryFilter::All), [(key, 3)]);
        assert_eq!(burst.opened(&Scope::Archive, key).0, [first, key, last]);
        assert_eq!(burst.shown(), []);
    }

    #[test]
    fn a_place_counts_a_stack_once_by_what_was_taken_there() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        let update = "UPDATE assets SET city = ?2 WHERE key = ?1";
        for (photo, city) in [(first, "Porto"), (key, "Lisbon"), (last, "Porto")] {
            lock(&burst.home.store.writer).execute(update, rusqlite::params![photo, city]).expect("city");
        }
        let places = |filter| -> Vec<(String, u32, i64)> {
            let places = burst.home.store.places(filter).expect("places");
            places.into_iter().map(|place| (place.city, place.count, place.cover)).collect()
        };
        assert_eq!(places(LibraryFilter::All), [("Lisbon".to_owned(), 1, key), ("Porto".to_owned(), 1, first)]);
        assert_eq!(places(LibraryFilter::Shared), []);
        assert_eq!(burst.shown_in(&Scope::Place("Lisbon".to_owned()), LibraryFilter::All), [(key, 0)]);
        assert_eq!(burst.shown_in(&Scope::Place("Porto".to_owned()), LibraryFilter::All), [(first, 2)]);

        burst.change(Change::Trash { ids: burst.ids(&[key]) });
        assert_eq!(places(LibraryFilter::Personal), [("Porto".to_owned(), 1, first)]);
    }

    #[test]
    fn albums_and_the_trash_show_every_photo_on_its_own() {
        let burst = mine();
        let all: Vec<(i64, u32)> = burst.photos.iter().rev().map(|&key| (key, 0)).collect();
        let sorted = |mut rows: Vec<(i64, u32)>| {
            rows.sort_unstable();
            rows
        };
        let album = Scope::Album("album".to_owned());
        burst.change(Change::AddToAlbum { album: "album".to_owned(), ids: burst.ids(&burst.photos) });
        assert_eq!(sorted(burst.shown_in(&album, LibraryFilter::All)), sorted(all.clone()));
        assert_eq!(burst.opened(&album, burst.photos[1]).0, Vec::<i64>::new());
        assert_eq!(burst.whole(&album, &burst.photos[1..2]), burst.photos[1..2]);

        burst.change(Change::Trash { ids: burst.ids(&burst.photos) });
        assert_eq!(sorted(burst.shown_in(&Scope::Trash, LibraryFilter::All)), sorted(all));
        assert_eq!(burst.whole(&Scope::Trash, &burst.photos[1..2]), burst.photos[1..2]);
    }

    #[test]
    fn a_search_shows_a_stack_as_its_best_match() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        let scope = Scope::Search("sea".to_owned());
        burst.home.store.set_search_results("sea", &burst.ids(&[last, key]), 0).expect("results");
        assert_eq!(burst.shown_in(&scope, LibraryFilter::Shared), [(last, 3)], "with all of the stack");
        assert_eq!(burst.opened(&scope, last), (vec![first, key, last], Some(1)));

        // Found, archived since: on its own, and the next match stands for the rest.
        burst.change(Change::Archive { ids: burst.ids(&[last]), archived: true });
        assert_eq!(burst.shown_in(&scope, LibraryFilter::All), [(last, 0), (key, 2)]);
    }

    #[test]
    fn a_photo_on_its_way_to_the_other_library_leaves_the_stack() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        burst.home.move_to(true, &[key]).expect("move");
        let mut shown = burst.shown();
        shown.sort_unstable();
        let mut expected = [(first, 2), (key, 0)];
        expected.sort_unstable();
        assert_eq!(shown, expected);
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Shared), [(key, 0)]);
        let row = burst.home.store.timeline(&Scope::Library, LibraryFilter::Shared, 0).expect("timeline")[0];
        assert_eq!(row.flags & flags::SHARED, flags::SHARED);
        assert_eq!(burst.opened(&Scope::Library, first), (vec![first, last], None));

        burst.home.move_to(true, &[first, last]).expect("move the rest");
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Shared), [(key, 3)]);
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Personal), []);

        burst.refuse();
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Personal), [(key, 0)]);
    }

    #[test]
    fn what_is_done_to_a_stack_reaches_all_a_view_shows_of_it() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        let (_, other) = burst.home.add(false, burst.home.anna);
        assert_eq!(burst.whole(&Scope::Library, &[other, key]), [other, key, first, last]);
        assert_eq!(burst.whole(&Scope::Library, &[last, key]), [last, first, key], "each once");
        assert_eq!(burst.whole(&Scope::Library, &[4711]), [4711]);

        burst.change(Change::Archive { ids: burst.ids(&[first]), archived: true });
        assert_eq!(burst.whole(&Scope::Library, &[key]), [key, last], "what is in the archive already stays out");
        assert_eq!(burst.whole(&Scope::Archive, &[first]), [first]);
    }

    #[test]
    fn a_stack_with_photos_of_others_does_not_go_back_as_a_whole() {
        let burst = burst(true, [ben, anna, anna], &json!({}));
        let [first, key, last] = burst.photos;
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Shared), [(key, 3)]);
        assert!(matches!(burst.home.move_to(false, &burst.whole(&Scope::Library, &[key])), Err(Error::Unmovable)));
        burst.home.move_to(false, &[key]).expect("only this one");
        assert_eq!(burst.shown_in(&Scope::Library, LibraryFilter::Shared), [(first, 2)]);
        assert_eq!(burst.opened(&Scope::Library, first).0, [first, last]);
    }

    #[test]
    fn another_key_photo_shows_at_once_and_goes_when_refused() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        burst.pick(last);
        assert_eq!(burst.shown(), [(last, 3)]);
        assert_eq!(burst.opened(&Scope::Library, last), (vec![first, key, last], Some(2)));
        let queued = burst.home.store.next_change().expect("next").expect("queued").1;
        assert_eq!(queued, Change::KeyPhoto { id: burst.ids(&[last]).remove(0) });

        burst.pick(first);
        burst.refuse();
        assert_eq!(burst.shown(), [(first, 3)], "the later pick still counts");
        burst.refuse();
        assert_eq!(burst.shown(), [(key, 3)]);
    }

    #[test]
    fn the_favourites_leave_out_the_archive() {
        let home = Household::new();
        let photo = |shared, favourite, archived| {
            let id = Uuid::now_v7();
            let mut asset = home.asset(id, shared, home.anna);
            asset["favourite"] = json!(favourite);
            asset["archived"] = json!(archived);
            home.sync(&json!({ "assets": [asset] }));
            home.key(id)
        };
        let shown = |scope| -> HashSet<i64> {
            let rows = home.store.timeline(&scope, LibraryFilter::All, 0).expect("timeline");
            rows.iter().map(|row| row.key).collect()
        };
        let [mine, ours] = [false, true].map(|shared| photo(shared, true, false));
        let archived = [false, true].map(|shared| photo(shared, true, true));
        photo(false, false, false);
        assert_eq!(shown(Scope::Favorites), HashSet::from([mine, ours]));
        assert_eq!(shown(Scope::Archive), HashSet::from(archived));
    }

    /// A photo and its copy in the shared library, each with its own fields.
    fn copies(home: &Household, mine: &Value, shared: &Value) -> [i64; 2] {
        [(false, mine), (true, shared)].map(|(is_shared, fields)| {
            let id = Uuid::now_v7();
            let mut asset = home.asset(id, is_shared, home.anna);
            Household::set_file(&mut asset, "ab");
            for (name, value) in fields.as_object().expect("fields") {
                asset[name] = value.clone();
            }
            home.sync(&json!({ "assets": [asset] }));
            home.key(id)
        })
    }

    #[test]
    fn a_copy_steps_back_only_where_the_view_shows_the_shared_one() {
        let lisbon = json!({ "id": 1, "city": "Lisbon", "region": null, "countryCode": "PT", "latitude": 38.7, "longitude": -9.1 });
        let porto = json!({ "id": 2, "city": "Porto", "region": null, "countryCode": "PT", "latitude": 41.1, "longitude": -8.6 });
        let place = Scope::Place("Lisbon".to_owned());
        let (yes, no) = (json!({ "favourite": true }), json!({}));
        let trashed = json!({ "favourite": true, "trashedAt": "2026-12-21T10:00:00Z", "trashedBy": null });
        let archived = json!({ "archived": true });
        let recent = json!({ "createdAt": "2026-12-20T10:00:00Z" });
        let old = json!({ "createdAt": "2026-01-20T10:00:00Z" });
        let (here, there) = (json!({ "place": lisbon }), json!({ "place": porto }));
        let video = json!({ "kind": "video", "durationMs": 1000 });
        let hidden_video = json!({ "kind": "video", "durationMs": 1000, "archived": true });
        let [mine, shared] = [[true, false], [false, true]];
        let neither = [false, false];
        for (scope, fields, expected) in [
            (Scope::Library, [&no, &no], shared),
            (Scope::Library, [&no, &archived], mine),
            (Scope::Favorites, [&yes, &no], mine),
            (Scope::Favorites, [&no, &yes], shared),
            (Scope::Favorites, [&yes, &yes], shared),
            (Scope::Favorites, [&yes, &trashed], mine),
            (Scope::Collection(Collection::Videos), [&video, &video], shared),
            (Scope::Collection(Collection::Videos), [&video, &hidden_video], mine),
            (Scope::Collection(Collection::RecentlyAdded), [&recent, &old], mine),
            (Scope::Collection(Collection::RecentlyAdded), [&old, &recent], shared),
            (Scope::Collection(Collection::RecentlyAdded), [&recent, &recent], shared),
            (Scope::Archive, [&archived, &no], mine),
            (Scope::Archive, [&archived, &archived], shared),
            (place.clone(), [&here, &there], mine),
            (place.clone(), [&here, &here], shared),
            (place, [&there, &no], neither),
        ] {
            let home = Household::new();
            let keys = copies(&home, fields[0], fields[1]);
            let now = 1_798_000_000; // 23 December 2026
            let rows = home.store.timeline(&scope, LibraryFilter::All, now).expect("timeline");
            assert_eq!(keys.map(|key| rows.iter().any(|row| row.key == key)), expected, "{scope:?} of {fields:?}");
            if let Scope::Place(city) = &scope {
                let places = home.store.places(LibraryFilter::All).expect("places");
                let listed = places.iter().find(|place| place.city == *city).map(|place| (place.count, place.cover));
                let cover = keys.into_iter().zip(expected).find_map(|(key, shows)| shows.then_some((1, key)));
                assert_eq!(listed, cover, "the list counts what the place shows");
            }
        }
    }

    #[test]
    fn a_stack_of_copies_steps_back_photo_by_photo() {
        let home = Household::new();
        let (mine, ours) = (Uuid::now_v7(), Uuid::now_v7());
        let fields = |stack: Uuid, favourite| json!({ "stackId": stack, "favourite": favourite });
        let [first, _] = copies(&home, &fields(mine, true), &fields(ours, false));
        let mut second = home.asset(Uuid::now_v7(), false, home.anna);
        second["stackId"] = json!(mine);
        second["favourite"] = json!(true);
        home.sync(&json!({ "assets": [second], "stacks": [home.stack(mine, false, home.id(first))] }));
        let shown = |scope: &Scope| -> HashSet<(i64, u32)> {
            let rows = home.store.timeline(scope, LibraryFilter::All, 0).expect("timeline");
            rows.iter().map(|row| (row.key, row.stack)).collect()
        };
        assert_eq!(shown(&Scope::Favorites), HashSet::from([(first, 2)]));
        let members = home.store.stack(&Scope::Favorites, LibraryFilter::All, first, 0).expect("stack");
        assert_eq!(members.len(), 2);
        assert!(!shown(&Scope::Library).iter().any(|&(key, _)| key == first), "the shared library shows that one");
    }

    #[test]
    fn a_key_photo_for_an_asset_in_no_stack_changes_nothing() {
        let burst = mine();
        let (_, other) = burst.home.add(false, burst.home.anna);
        burst.pick(other);
        assert!(burst.shown().contains(&(burst.photos[1], 3)));
        burst.refuse();
        assert!(burst.shown().contains(&(burst.photos[1], 3)));
    }

    #[test]
    fn a_queued_key_photo_stays_on_top_until_the_server_has_it() {
        let burst = mine();
        let [first, key, last] = burst.photos;
        let from_the_server = |key: i64| json!({ "stacks": [burst.home.stack(burst.id, false, burst.home.id(key))] });
        burst.pick(last);
        burst.home.sync(&from_the_server(key));
        assert_eq!(burst.shown(), [(last, 3)]);

        // A sync that began before the server had it does not take it back.
        let epoch = burst.home.store.begin_refresh();
        burst.home.send();
        burst.home.sync_since(epoch, &from_the_server(key));
        assert_eq!(burst.shown(), [(last, 3)]);

        // Someone else picked another since: the server's word counts, also when a page before the last brought it.
        let epoch = burst.home.store.begin_refresh();
        let mut page = from_the_server(first);
        page["hasMore"] = json!(true);
        burst.home.sync_since(epoch, &page);
        burst.home.sync_since(epoch, &json!({}));
        assert_eq!(burst.shown(), [(first, 3)]);
    }

    #[test]
    fn a_dissolved_stack_shows_each_photo() {
        let burst = mine();
        burst.home.sync(&json!({ "tombstones": [{ "kind": "stack", "id": burst.id }] }));
        assert_eq!(burst.shown().len(), 3);
        assert!(burst.shown().iter().all(|&(_, stack)| stack == 0));
    }

    #[test]
    fn looks_a_stack_up_by_its_index_and_reads_the_timeline_in_its_order() {
        let home = Household::new();
        let connection = lock(&home.store.reader);
        let plan = |sql: &str, bind: usize| -> Vec<String> {
            let mut statement = connection.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).expect("prepare");
            assert_eq!(statement.parameter_count(), bind);
            let nothing = vec![rusqlite::types::Null; bind];
            let rows = statement.query_map(rusqlite::params_from_iter(nothing), |row| row.get(3)).expect("plan");
            rows.collect::<rusqlite::Result<_>>().expect("plan")
        };
        let place = Scope::Place("Lisbon".to_owned());
        for filter in [LibraryFilter::All, LibraryFilter::Personal, LibraryFilter::Shared] {
            let few = condition(&place, LibraryFilter::clause_once_for_few, filter, 0).expect("a view");
            let steps = plan(&members_sql(&few), 3);
            assert_eq!(steps[0], "SEARCH a USING INDEX assets_by_stack (stack_id=?)", "{steps:?}");
            let scans = |step: &&String| step.starts_with("SCAN") && *step != "SCAN libraries";
            assert_eq!(steps.iter().find(scans), None);
        }
        let both = LibraryFilter::All;
        let library = condition(&Scope::Library, LibraryFilter::clause_once, both, 0).expect("a view");
        let steps = plan(&crate::store::view_sql(&Scope::Library, &library), 0);
        assert!(steps.contains(&"SCAN a USING INDEX assets_by_local_time".to_owned()), "{steps:?}");
    }
}
