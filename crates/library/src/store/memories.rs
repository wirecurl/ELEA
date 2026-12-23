//! The memories of a day in an Elea library, computed from the store by the rule of the server: one for each earlier
//! year in which something was taken on that day.

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::Offset;
use rusqlite::{CachedStatement, Connection};

use super::stacks::{STACK_COLUMNS, Stacks};
use super::{BY_TIME, COLUMNS, Store, VISIBLE, lock};
use crate::error::Result;
use crate::model::{AssetRow, LibraryFilter, MemoryKind, MemorySummary, flags};

const DAY: i64 = 24 * 60 * 60;

impl Store {
    /// The memories of `day` in the libraries the filter lets through, the latest year first.
    pub fn memories_of(&self, day: Date, filter: LibraryFilter) -> Result<Vec<MemorySummary>> {
        let connection = lock(&self.reader);
        let earliest: Option<i64> =
            connection.query_row("SELECT MIN(taken_at + utc_offset) FROM assets", [], |row| row.get(0))?;
        let Some(earliest) = earliest else { return Ok(Vec::new()) };
        let earliest = Offset::UTC.to_datetime(Timestamp::from_second(earliest).unwrap_or(Timestamp::MIN)).year();
        let mut assets = Assets::prepare(&connection, filter)?;
        let mut memories = Vec::new();
        for year in (earliest..day.year()).rev() {
            let rows = assets.of(day, year)?;
            let Some(newest) = rows.first() else { continue };
            let cover = rows.iter().find(|row| row.flags & flags::FAVORITE != 0).unwrap_or(newest);
            memories.push(MemorySummary {
                id: format!("{day}/{year}"),
                kind: MemoryKind::OnThisDay,
                year: year.into(),
                shown_at: newest.local_time,
                shown_from: rows.last().unwrap_or(newest).local_time,
                person_name: None,
                count: u32::try_from(rows.len()).unwrap_or(u32::MAX),
                cover: Some(cover.key),
            });
        }
        Ok(memories)
    }

    /// The assets of a memory [`Store::memories_of`] listed, as the timeline orders them.
    pub fn memory(&self, id: &str, filter: LibraryFilter) -> Result<Vec<AssetRow>> {
        let Some((day, year)) = day_and_year(id) else { return Ok(Vec::new()) };
        Assets::prepare(&lock(&self.reader), filter)?.of(day, year)
    }
}

/// Reads the assets of one memory after the other.
struct Assets<'a> {
    taken: CachedStatement<'a>,
    stacks: Stacks<'a>,
}

impl<'a> Assets<'a> {
    fn prepare(connection: &'a Connection, filter: LibraryFilter) -> Result<Self> {
        Ok(Self {
            taken: connection.prepare_cached(&assets_sql(filter))?,
            stacks: Stacks::of_the_library(connection, filter)?,
        })
    }

    /// A stack belongs to the day of the photo it is shown as, also when others of it were taken around midnight.
    fn of(&mut self, day: Date, year: i16) -> Result<Vec<AssetRow>> {
        let Some((start, end)) = span(day, year) else { return Ok(Vec::new()) };
        self.stacks.as_in_the_view(&mut self.taken.query([start, end])?)
    }
}

/// Names the index, as SQLite would rather go through a whole library.
fn assets_sql(filter: LibraryFilter) -> String {
    let shown = filter.clause_once_for_few();
    format!(
        "SELECT {COLUMNS}, {STACK_COLUMNS} FROM assets a INDEXED BY assets_by_local_time
         WHERE a.taken_at + a.utc_offset >= ?1 AND a.taken_at + a.utc_offset < ?2 AND a.is_dated = 1
            AND {VISIBLE} {shown}
         {BY_TIME}"
    )
}

fn day_and_year(id: &str) -> Option<(Date, i16)> {
    let (day, year) = id.split_once('/')?;
    Some((day.parse().ok()?, year.parse().ok()?))
}

/// When in `year` what belongs to the memories of `day` was taken, in local time; `None` when that year does not have
/// the day. A common year remembers 29 February with the 28th, so its photos come up every year.
fn span(day: Date, year: i16) -> Option<(i64, i64)> {
    let first = Date::new(year, day.month(), day.day()).ok()?;
    let with_leap_day = (day.month(), day.day()) == (2, 28) && !day.in_leap_year() && first.in_leap_year();
    let start = Offset::UTC.to_timestamp(first.at(0, 0, 0, 0)).ok()?.as_second();
    Some((start, start + if with_leap_day { 2 * DAY } else { DAY }))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::Change;
    use crate::model::Scope;
    use crate::store::mirror::tests::Household;

    const TODAY: &str = "2026-12-23";

    /// Syncs an asset of anna's taken at `local`, with `fields` in place of the usual ones, and returns its key.
    fn taken(home: &Household, local: &str, fields: &Value) -> i64 {
        let id = Uuid::now_v7();
        let mut asset = home.asset(id, false, home.anna);
        asset["capture"] = json!({ "local": format!("{local}.000000000"), "offsetSeconds": 3600, "source": "offset" });
        for (name, value) in fields.as_object().expect("fields") {
            asset[name] = value.clone();
        }
        home.sync(&json!({ "assets": [asset] }));
        home.key(id)
    }

    fn plain(home: &Household, local: &str) -> i64 {
        taken(home, local, &json!({}))
    }

    fn listed(home: &Household, day: &str, filter: LibraryFilter) -> Vec<MemorySummary> {
        home.store.memories_of(day.parse().expect("a day"), filter).expect("memories")
    }

    /// The years with a memory on `day` and what each holds.
    fn remembered(home: &Household, day: &str, filter: LibraryFilter) -> Vec<(i32, Vec<i64>)> {
        listed(home, day, filter)
            .into_iter()
            .map(|memory| {
                let rows = home.store.memory(&memory.id, filter).expect("memory");
                assert_eq!(rows.len(), usize::try_from(memory.count).expect("small"));
                (memory.year, rows.iter().map(|row| row.key).collect())
            })
            .collect()
    }

    fn all(home: &Household, day: &str) -> Vec<(i32, Vec<i64>)> {
        remembered(home, day, LibraryFilter::All)
    }

    #[test]
    fn remembers_the_day_in_each_earlier_year_the_latest_first() {
        let home = Household::new();
        assert_eq!(all(&home, TODAY), [], "an empty library remembers nothing");
        let old = plain(&home, "1969-12-23T12:00:00");
        let earlier = plain(&home, "2023-12-23T09:00:00");
        let later = plain(&home, "2023-12-23T18:00:00");
        let last = plain(&home, "2025-12-23T12:00:00");
        for other in ["2026-12-23T08:00:00", "2027-12-23T08:00:00", "2025-11-23T12:00:00", "2025-12-22T12:00:00"] {
            plain(&home, other);
        }

        assert_eq!(all(&home, TODAY), [(2025, vec![last]), (2023, vec![later, earlier]), (1969, vec![old])]);
        let first = &listed(&home, TODAY, LibraryFilter::All)[1];
        assert_eq!((first.kind, first.cover, first.person_name.as_deref()), (MemoryKind::OnThisDay, Some(later), None));
        let second = |time: &str| time.parse::<Timestamp>().expect("time").as_second();
        assert_eq!(first.shown_at, second("2023-12-23T18:00:00Z"));
        assert_eq!(first.shown_from, second("2023-12-23T09:00:00Z"));
    }

    #[test]
    fn a_favourite_is_the_cover() {
        let home = Household::new();
        plain(&home, "2025-12-23T20:00:00");
        let favourite = taken(&home, "2025-12-23T15:00:00", &json!({ "favourite": true }));
        taken(&home, "2025-12-23T10:00:00", &json!({ "favourite": true }));
        assert_eq!(listed(&home, TODAY, LibraryFilter::All)[0].cover, Some(favourite));
    }

    #[test]
    fn a_day_goes_from_midnight_to_midnight_where_it_was_taken() {
        let home = Household::new();
        let at = |local: &str, offset: Option<i32>| {
            taken(
                &home,
                local,
                &json!({ "capture": { "local": format!("{local}.900000000"), "offsetSeconds": offset, "source": "local" } }),
            )
        };
        at("2025-12-22T23:59:59", Some(-8 * 3600));
        let first = at("2025-12-23T00:00:00", Some(14 * 3600));
        let unknown = at("2025-12-23T12:00:00", None);
        let last = at("2025-12-23T23:59:59", Some(-8 * 3600));
        at("2025-12-24T00:00:00", Some(14 * 3600));
        assert_eq!(all(&home, TODAY), [(2025, vec![last, unknown, first])]);
    }

    #[test]
    fn a_common_year_remembers_the_leap_day_with_the_day_before() {
        let home = Household::new();
        let common = plain(&home, "2023-02-28T12:00:00");
        let before = plain(&home, "2024-02-28T12:00:00");
        let leap = plain(&home, "2024-02-29T12:00:00");
        plain(&home, "2024-03-01T12:00:00");
        plain(&home, "2023-03-01T00:00:00");

        assert_eq!(all(&home, "2026-02-28"), [(2024, vec![leap, before]), (2023, vec![common])]);
        assert_eq!(all(&home, "2028-02-28"), [(2024, vec![before]), (2023, vec![common])]);
        assert_eq!(all(&home, "2028-02-29"), [(2024, vec![leap])]);
    }

    #[test]
    fn leaves_out_what_is_trashed_archived_or_without_a_capture_time() {
        let home = Household::new();
        let shown = plain(&home, "2025-12-23T12:00:00");
        taken(&home, "2025-12-23T12:00:00", &json!({ "archived": true }));
        taken(&home, "2025-12-23T12:00:00", &json!({ "trashedAt": "2026-01-01T00:00:00Z" }));
        taken(&home, "", &json!({ "capture": null, "createdAt": "2025-12-23T12:00:00Z" }));
        assert_eq!(all(&home, TODAY), [(2025, vec![shown])]);

        let ids = home.store.asset_ids(&[shown]).expect("ids");
        home.store.enqueue(&[Change::Trash { ids }]).expect("trash");
        assert_eq!(all(&home, TODAY), []);
        home.store.reject(home.store.next_change().expect("next").expect("queued").0).expect("reject");
        assert_eq!(all(&home, TODAY), [(2025, vec![shown])]);
    }

    #[test]
    fn an_undone_deletion_does_not_make_up_a_capture_time() {
        let home = Household::new();
        let undated = taken(&home, "", &json!({ "capture": null, "createdAt": "2025-12-23T12:00:00Z" }));
        let ids = home.store.asset_ids(&[undated]).expect("ids");
        home.store.enqueue(&[Change::Delete { ids }]).expect("delete");
        home.store.reject(home.store.next_change().expect("next").expect("queued").0).expect("reject");
        assert_eq!(home.store.timeline(&Scope::Library, LibraryFilter::All, 0).expect("timeline").len(), 1);
        assert_eq!(all(&home, TODAY), []);
    }

    #[test]
    fn follows_the_library_filter_and_shows_a_copy_once() {
        let home = Household::new();
        let copy = |shared: bool| {
            let resource = Uuid::now_v7();
            let library = if shared { home.shared } else { home.personal };
            taken(
                &home,
                "2025-12-23T12:00:00",
                &json!({ "libraryId": library, "primaryResourceId": resource, "resources": [{
                    "id": resource, "role": "photo", "sha256": "ab", "size": 1, "originalFilename": null, "mimeType": null,
                    "width": null, "height": null, "durationMs": null, "cameraRaw": false,
                    "createdAt": "2026-12-20T10:00:00Z",
                }] }),
            )
        };
        let mine = plain(&home, "2024-12-23T12:00:00");
        let (personal, shared) = (copy(false), copy(true));

        assert_eq!(all(&home, TODAY), [(2025, vec![shared]), (2024, vec![mine])]);
        assert_eq!(remembered(&home, TODAY, LibraryFilter::Personal), [(2025, vec![personal]), (2024, vec![mine])]);
        assert_eq!(remembered(&home, TODAY, LibraryFilter::Shared), [(2025, vec![shared])]);
    }

    #[test]
    fn a_stack_counts_once_on_the_day_of_the_photo_it_is_shown_as() {
        let home = Household::new();
        let stack = Uuid::now_v7();
        let burst: Vec<i64> = ["2025-12-22T23:59:59", "2025-12-23T00:00:00", "2025-12-23T00:00:01"]
            .iter()
            .map(|local| taken(&home, local, &json!({ "stackId": stack })))
            .collect();
        let other = plain(&home, "2025-12-23T12:00:00");
        let shown_as = |key: i64| {
            let ids = home.store.asset_ids(&[key]).expect("ids");
            home.store.enqueue(&[Change::KeyPhoto { id: ids[0].clone() }]).expect("key photo");
        };
        home.sync(&json!({ "stacks": [home.stack(stack, false, home.id(burst[2]))] }));

        assert_eq!(all(&home, TODAY), [(2025, vec![other, burst[2]])]);
        let memory = &listed(&home, TODAY, LibraryFilter::All)[0];
        assert_eq!(home.store.memory(&memory.id, LibraryFilter::All).expect("memory")[1].stack, 3);
        assert_eq!(all(&home, "2026-12-22"), []);

        shown_as(burst[0]);
        assert_eq!(all(&home, TODAY), [(2025, vec![other])]);
        assert_eq!(all(&home, "2026-12-22"), [(2025, vec![burst[0]])]);

        // Without its key photo it is shown as the earliest that is left.
        let ids = home.store.asset_ids(&burst[..1]).expect("ids");
        home.store.enqueue(&[Change::Archive { ids, archived: true }]).expect("archive");
        assert_eq!(all(&home, TODAY), [(2025, vec![other, burst[1]])]);
    }

    #[test]
    fn an_id_that_names_no_memory_holds_nothing() {
        let home = Household::new();
        plain(&home, "2025-12-23T12:00:00");
        for id in ["", "2026-12-23", "2026-12-23/", "2026-12-23/2024", "2024-02-29/2025", "2026-13-01/2025", "a/b"] {
            assert_eq!(home.store.memory(id, LibraryFilter::All).expect("memory"), [], "{id}");
        }
    }

    #[test]
    fn reads_a_range_of_the_timelines_index() {
        let home = Household::new();
        let connection = lock(&home.store.reader);
        for filter in [LibraryFilter::All, LibraryFilter::Personal, LibraryFilter::Shared] {
            let mut statement =
                connection.prepare(&format!("EXPLAIN QUERY PLAN {}", assets_sql(filter))).expect("prepare");
            let plan: Vec<String> = statement
                .query_map([0, 1], |row| row.get(3))
                .expect("plan")
                .collect::<rusqlite::Result<_>>()
                .expect("plan");
            assert!(
                plan[0].starts_with("SEARCH a USING INDEX assets_by_local_time (<expr>>? AND <expr><?)"),
                "{plan:?}"
            );
            assert!(!plan.iter().any(|step| step.contains("TEMP B-TREE")), "{plan:?}");
        }
    }
}
