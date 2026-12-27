//! The trips the server found. It tells who was on one from when to when; what they took then is looked up here.

use elea_protocol::{Destination, TripPart};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::collections::Trait;
use super::{List, Store, insert_change, lock, stacks, view};
use crate::changes::{Change, Json, TripChange};
use crate::error::Result;
use crate::model::{LibraryFilter, Scope, Trip};

/// A trip as the server sent it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ToldTrip {
    id: Uuid,
    name: Option<String>,
    hidden: bool,
    destination: Option<ToldDestination>,
    parts: Vec<TripPart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum ToldDestination {
    Known(Destination),
    /// Of a kind only a later version knows.
    Later(Value),
}

impl ToldTrip {
    /// Changes the trip the way the server will, and says whether that is any change.
    fn apply(&mut self, change: &TripChange) -> bool {
        match change {
            TripChange::Rename { name, .. } => std::mem::replace(&mut self.name, name.clone()) != *name,
            TripChange::Hide { hidden, .. } => std::mem::replace(&mut self.hidden, *hidden) != *hidden,
        }
    }
}

impl Store {
    /// Keeps the trips the server told the refresh of `epoch`, the latest first.
    pub fn keep_trips(&self, trips: &[ToldTrip], epoch: i64) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        List::Trips.let_go(&transaction, epoch)?;
        transaction.execute("DELETE FROM trips", [])?;
        transaction.execute("DELETE FROM trip_parts", [])?;
        transaction.execute("INSERT INTO trips (list) VALUES (?1)", [Json(trips)])?;
        {
            let mut insert = transaction.prepare_cached("INSERT INTO trip_parts VALUES (?1, ?2, ?3, ?4)")?;
            for (trip, part) in trips.iter().flat_map(|trip| trip.parts.iter().map(move |part| (trip, part))) {
                insert.execute(params![
                    trip.id.to_string(),
                    part.contributor_id.to_string(),
                    seconds(part.from),
                    seconds(part.to)
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// The trips of which the libraries the filter lets through show something, the latest first.
    pub fn trips(&self, filter: LibraryFilter) -> Result<Vec<Trip>> {
        let mut connection = lock(&self.slow_reader);
        let transaction = connection.transaction()?;
        let mut trips = Vec::new();
        for told in listed(&transaction)? {
            let scope = Scope::Trip(told.id.to_string());
            // No trip depends on the day.
            let Some(condition) = stacks::condition(&scope, LibraryFilter::clause_once_for_few, filter, 0) else {
                continue;
            };
            let assets = view(&transaction, &scope, &condition)?;
            let from = told.parts.iter().map(|part| seconds(part.from)).min();
            let to = told.parts.iter().map(|part| seconds(part.to)).max();
            let (Some(newest), Some(from), Some(to)) = (assets.first(), from, to) else { continue };
            trips.push(Trip {
                id: told.id.to_string(),
                name: told.name,
                is_hidden: told.hidden,
                destination: match told.destination {
                    Some(ToldDestination::Known(destination)) => Some(destination),
                    Some(ToldDestination::Later(_)) | None => None,
                },
                from,
                to,
                count: u32::try_from(assets.len()).unwrap_or(u32::MAX),
                cover: newest.key,
            });
        }
        Ok(trips)
    }

    /// Shows what the user says of a trip and queues it. Says whether it was otherwise; one that is not there is not.
    pub fn enqueue_trip(&self, change: TripChange) -> Result<bool> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let trip = listed(&transaction)?.into_iter().find(|trip| trip.id == change.trip());
        let changes = trip.is_some_and(|mut trip| trip.apply(&change));
        if changes {
            insert_change(&transaction, &Change::Trip(change), None)?;
        }
        transaction.commit()?;
        Ok(changes)
    }
}

fn seconds(local: time::PrimitiveDateTime) -> i64 {
    local.assume_utc().unix_timestamp()
}

/// What the server told with the queue on top.
fn listed(connection: &Connection) -> rusqlite::Result<Vec<ToldTrip>> {
    let told: Option<Json<Vec<ToldTrip>>> =
        connection.prepare_cached("SELECT list FROM trips")?.query_map([], |row| row.get(0))?.next().transpose()?;
    let Some(Json(mut trips)) = told else { return Ok(Vec::new()) };
    let mut queued =
        connection.prepare_cached("SELECT change FROM changes WHERE change ->> '$.kind' = 'trip' ORDER BY id")?;
    for change in queued.query_map([], |row| row.get::<_, Change>(0))? {
        let Change::Trip(change) = change? else { continue };
        if let Some(trip) = trips.iter_mut().find(|trip| trip.id == change.trip()) {
            trip.apply(&change);
        }
    }
    Ok(trips)
}

/// Whether the asset `x` was taken on the trip `:trip`, as an SQL condition. When anybody was on it comes first, by which
/// SQLite finds the few there are.
pub(super) fn taken_on(x: &str) -> String {
    let taken = format!("{x}.taken_at + {x}.utc_offset");
    format!(
        "{taken} BETWEEN (SELECT MIN(first) FROM trip_parts WHERE trip_id = :trip)
            AND (SELECT MAX(last) FROM trip_parts WHERE trip_id = :trip)
         AND {x}.is_dated = 1 AND {x}.traits & {by_contributor} != 0
         AND EXISTS (SELECT 1 FROM trip_parts p WHERE p.trip_id = :trip AND p.contributor_id = {x}.owner_id
            AND {taken} BETWEEN p.first AND p.last)",
        by_contributor = Trait::TAKEN_BY_CONTRIBUTOR,
    )
}

#[cfg(test)]
mod tests {
    use rusqlite::types::Null;
    use serde_json::json;

    use super::*;
    use crate::model::Pin;
    use crate::store::mirror::tests::Household;

    fn local(text: &str) -> String {
        format!("{text}.000000000")
    }

    fn part(who: Uuid, from: &str, to: &str) -> Value {
        json!({ "contributorId": who, "from": local(from), "to": local(to) })
    }

    /// A trip as the server sends it.
    fn trip(id: Uuid, destination: &Value, parts: &[Value]) -> Value {
        json!({
            "id": id, "name": null, "hidden": false, "destination": destination, "parts": parts,
            "coverAssetId": Uuid::nil(), "coverThumbhash": null,
        })
    }

    fn tell(home: &Household, trips: &[Value]) {
        for trip in trips {
            serde_json::from_value::<elea_protocol::Trip>(trip.clone()).expect("what the server sends");
        }
        keep(home, trips);
    }

    fn keep(home: &Household, trips: &[Value]) {
        let trips: Vec<ToldTrip> = serde_json::from_value(json!(trips)).expect("trips");
        home.store.keep_trips(&trips, home.store.begin_refresh()).expect("keep");
    }

    fn trips(home: &Household) -> Vec<Trip> {
        home.store.trips(LibraryFilter::All).expect("trips")
    }

    /// Syncs a photo by `who` with `fields` in place of the usual ones, and returns its key.
    fn taken(home: &Household, shared: bool, who: Uuid, at: &str, fields: &Value) -> i64 {
        let id = Uuid::now_v7();
        let mut asset = home.asset(id, shared, who);
        asset["takenByContributor"] = json!(true);
        asset["capture"] = json!({ "local": local(at), "offsetSeconds": 3600, "source": "offset" });
        for (name, value) in fields.as_object().expect("fields") {
            asset[name] = value.clone();
        }
        home.sync(&json!({ "assets": [asset] }));
        home.key(id)
    }

    fn plain(home: &Household, at: &str) -> i64 {
        taken(home, false, home.anna, at, &json!({}))
    }

    /// The keys the timeline of a trip shows.
    fn shown(home: &Household, trip: Uuid, filter: LibraryFilter) -> Vec<i64> {
        let rows = home.store.timeline(&Scope::Trip(trip.to_string()), filter, 0).expect("timeline");
        rows.iter().map(|row| row.key).collect()
    }

    const MAY: (&str, &str) = ("2026-05-01T10:00:00", "2026-05-03T18:30:00");

    /// Anna's trip in May.
    fn in_may(home: &Household, destination: &Value) -> Uuid {
        let id = Uuid::now_v7();
        tell(home, &[trip(id, destination, &[part(home.anna, MAY.0, MAY.1)])]);
        id
    }

    #[test]
    fn holds_what_those_on_it_took_from_its_first_second_to_its_last() {
        let home = Household::new();
        let id = in_may(&home, &json!({ "kind": "city", "name": "Cologne", "de": "Köln" }));
        let none = json!({});
        plain(&home, "2026-05-01T09:59:59");
        let first = plain(&home, MAY.0);
        let last = taken(
            &home,
            false,
            home.anna,
            "",
            &json!({ "capture": {
                "local": "2026-05-03T18:30:00.999000000", "offsetSeconds": null, "source": "local",
            } }),
        );
        plain(&home, "2026-05-03T18:30:01");
        let noon = "2026-05-02T12:00:00";
        taken(&home, true, home.ben, noon, &none);
        taken(&home, false, home.anna, noon, &json!({ "takenByContributor": false }));
        taken(&home, false, home.anna, noon, &json!({ "capture": null, "createdAt": "2026-05-02T11:00:00Z" }));
        taken(&home, false, home.anna, noon, &json!({ "archived": true }));
        taken(&home, false, home.anna, noon, &json!({ "trashedAt": "2026-06-01T00:00:00Z" }));

        assert_eq!(shown(&home, id, LibraryFilter::All), [last, first]);
        assert_eq!(shown(&home, Uuid::now_v7(), LibraryFilter::All), [] as [i64; 0]);
        let [found] = <[Trip; 1]>::try_from(trips(&home)).expect("one trip");
        let expected = Trip {
            id: id.to_string(),
            name: None,
            is_hidden: false,
            destination: Some(Destination::City { name: "Cologne".to_owned(), de: Some("Köln".to_owned()) }),
            from: 1_777_629_600,
            to: 1_777_833_000,
            count: 2,
            cover: last,
        };
        assert_eq!(found, expected);
    }

    #[test]
    fn shows_those_with_something_in_the_chosen_libraries() {
        let home = Household::new();
        let [both, bens, empty] = std::array::from_fn(|_| Uuid::now_v7());
        let nice = json!({ "kind": "countries", "countryCodes": ["FR", "IT"] });
        let parts = [part(home.anna, MAY.0, MAY.1), part(home.ben, "2026-05-02T00:00:00", "2026-05-08T00:00:00")];
        tell(
            &home,
            &[
                trip(both, &nice, &parts),
                trip(bens, &Value::Null, &[part(home.ben, "2026-04-01T00:00:00", "2026-04-02T00:00:00")]),
                trip(empty, &Value::Null, &[part(home.ben, "2026-01-01T00:00:00", "2026-01-02T00:00:00")]),
            ],
        );
        // Anna's own copy of what she put into the shared library shows once.
        let file = |shared: bool| {
            let mut asset = home.asset(Uuid::now_v7(), shared, home.anna);
            Household::set_file(&mut asset, &"ab".repeat(32));
            json!({ "resources": asset["resources"], "primaryResourceId": asset["primaryResourceId"] })
        };
        let copy = taken(&home, false, home.anna, "2026-05-02T12:00:00", &file(false));
        let contributed = taken(&home, true, home.anna, "2026-05-02T12:00:00", &file(true));
        let theirs = taken(&home, true, home.ben, "2026-05-07T12:00:00", &json!({}));
        let earlier = taken(&home, true, home.ben, "2026-04-01T12:00:00", &json!({}));

        let listed = |filter| -> Vec<(String, u32, i64)> {
            let trips = home.store.trips(filter).expect("trips");
            trips.into_iter().map(|trip| (trip.id, trip.count, trip.cover)).collect()
        };
        let in_shared = [(both.to_string(), 2, theirs), (bens.to_string(), 1, earlier)];
        assert_eq!(listed(LibraryFilter::All), in_shared);
        assert_eq!(listed(LibraryFilter::Shared), in_shared);
        assert_eq!(listed(LibraryFilter::Personal), [(both.to_string(), 1, copy)]);
        assert_eq!(shown(&home, both, LibraryFilter::All), [theirs, contributed]);
        assert_eq!(shown(&home, both, LibraryFilter::Personal), [copy]);
    }

    #[test]
    fn a_stack_counts_once() {
        let home = Household::new();
        let id = in_may(&home, &Value::Null);
        let [stack, key, other] = std::array::from_fn(|_| Uuid::now_v7());
        let assets = [(key, "2026-05-02T12:00:00"), (other, "2026-05-02T12:00:01")].map(|(photo, at)| {
            let mut asset = home.asset(photo, false, home.anna);
            asset["takenByContributor"] = json!(true);
            asset["capture"] = json!({ "local": local(at), "offsetSeconds": 0, "source": "offset" });
            asset["stackId"] = json!(stack);
            asset
        });
        home.sync(&json!({ "stacks": [home.stack(stack, false, key)], "assets": assets }));
        assert_eq!((trips(&home)[0].count, trips(&home)[0].cover), (1, home.key(key)));
        let scope = Scope::Trip(id.to_string());
        let all = home.store.with_stacks(&scope, LibraryFilter::All, &[home.key(key)], 0).expect("stack");
        assert_eq!(all, [home.key(key), home.key(other)]);
    }

    #[test]
    fn what_is_queued_shows_until_the_server_tells_it_or_refuses_it() {
        let home = Household::new();
        plain(&home, MAY.0);
        let id = in_may(&home, &Value::Null);
        let name = |name: &str| TripChange::Rename { trip: id, name: Some(name.to_owned()) };
        let hide = |hidden| TripChange::Hide { trip: id, hidden };
        let said = |change| home.store.enqueue_trip(change).expect("queue");
        let now = || (trips(&home)[0].name.clone(), trips(&home)[0].is_hidden);

        assert!(!said(TripChange::Rename { trip: id, name: None }), "has none");
        assert!(!said(hide(false)), "is shown");
        assert!(!said(TripChange::Hide { trip: Uuid::now_v7(), hidden: true }), "is not there");
        assert_eq!(home.store.pending_changes().expect("pending"), 0);

        assert!(said(name("Sea")) && !said(name("Sea")) && said(hide(true)));
        assert_eq!(now(), (Some("Sea".to_owned()), true));
        let (_, change) = home.store.next_change().expect("next").expect("queued");
        assert_eq!(change, Change::Trip(name("Sea")));
        home.refuse();
        assert_eq!(now(), (None, true));
        home.send();
        home.sync(&json!({}));
        assert_eq!(now(), (None, true), "a sync without the trips");
        let mut told = trip(id, &Value::Null, &[part(home.anna, MAY.0, MAY.1)]);
        told["name"] = json!("Lake");
        tell(&home, &[told]);
        assert_eq!(now(), (Some("Lake".to_owned()), false), "shown again elsewhere since");
        assert!(said(TripChange::Rename { trip: id, name: None }));
        assert_eq!(now(), (None, false));

        tell(&home, &[]);
        assert_eq!(trips(&home), [], "what waits for a trip that is gone names none");
        home.store.clear().expect("clear");
        assert_eq!(shown(&home, id, LibraryFilter::All), [] as [i64; 0]);
    }

    #[test]
    fn a_destination_only_a_later_version_knows_is_kept_but_not_named() {
        let home = Household::new();
        plain(&home, MAY.0);
        let later = trip(Uuid::now_v7(), &json!({ "kind": "sea", "name": "Baltic" }), &[part(home.anna, MAY.0, MAY.1)]);
        keep(&home, &[later]);
        assert_eq!(trips(&home)[0].destination, None);
        let stored: String =
            lock(&home.store.reader).query_row("SELECT list FROM trips", [], |row| row.get(0)).expect("the list");
        assert!(stored.contains("Baltic"), "{stored}");
    }

    #[test]
    fn a_trip_can_be_pinned() {
        let home = Household::new();
        let id = in_may(&home, &Value::Null);
        home.store.keep_pins(Some(&[]), 0).expect("keep");
        let pin = Pin::Trip(id.to_string());
        assert!(home.store.enqueue_pin(&pin, true).expect("pin"));
        assert_eq!(home.store.pins().expect("pins"), Some(vec![pin]));
    }

    #[test]
    fn reads_only_the_days_of_the_trip() {
        let home = Household::new();
        let connection = lock(&home.store.reader);
        let scope = Scope::Trip(String::new());
        for filter in [LibraryFilter::All, LibraryFilter::Personal, LibraryFilter::Shared] {
            let condition = stacks::condition(&scope, LibraryFilter::clause_once_for_few, filter, 0).expect("a view");
            let sql = format!("EXPLAIN QUERY PLAN {}", crate::store::view_sql(&scope, &condition));
            let mut statement = connection.prepare(&sql).expect("prepare");
            let plan: Vec<String> = statement
                .query_map([Null], |row| row.get(3))
                .expect("plan")
                .collect::<rusqlite::Result<_>>()
                .expect("plan");
            let of_the_days = "SEARCH a USING INDEX assets_by_local_time (<expr>>? AND <expr><?)";
            assert_eq!(plan[0], of_the_days, "{plan:?}");
            assert!(!plan.iter().any(|step| step.contains("TEMP B-TREE")), "{plan:?}");
        }
    }
}
