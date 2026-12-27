//! The trips of each user: when they were, as [`crate::trips`] finds them, and what the user said of them. What a trip
//! holds follows from that whenever it is asked for, and so does what is told of when it was: a trip never tells of photos
//! the user does not see any more.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use base64ct::{Base64, Encoding};
use elea_protocol::{Destination, Place, TimelineScope, TimelineView, Trip, TripPart};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, named_params};
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use super::assets::known_place;
use super::collections::own_photo;
use super::counted::Counted;
use super::sight::{Libraries, join_seen_by, seen_in};
use super::timeline::{Filter, MONTH_ORDER, PLACED, json, shown};
use super::{current_seq, edits, next_seq, uuid};
use crate::error::Error;
use crate::trips::{Part, Position, Shot};

/// At most so many countries name a trip.
const MAX_COUNTRIES: usize = 3;

/// The trips of a user in a scope.
pub type Lists = Counted<(Uuid, TimelineScope), Vec<Trip>>;

/// What a trip holds: what each person took in their part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span(Vec<Part>);

impl Span {
    /// The span of a trip of `user`, which holds nothing if they have no such trip.
    pub fn of(conn: &Connection, user: Uuid, trip: Uuid) -> rusqlite::Result<Self> {
        let mut statement = conn.prepare("SELECT parts FROM trips WHERE id = ?1 AND user_id = ?2")?;
        let mut parts = statement.query_map([trip.to_string(), user.to_string()], |row| parts(row, 0))?;
        Ok(Self(parts.next().transpose()?.unwrap_or_default()))
    }

    /// The condition on asset `x`, which may come with a leading `+`. It needs no parameters: what is written into it are
    /// ids and times.
    pub(super) fn takes_in(&self, x: &str) -> String {
        let (Some(from), Some(to)) =
            (self.0.iter().map(|part| part.from).min(), self.0.iter().map(|part| part.to).max())
        else {
            return "0".to_owned();
        };
        let parts: Vec<String> = self.0.iter().map(|part| taken_in(part, &format!("+{x}"))).collect();
        // The first condition is for the index of the timeline, the plus keeps SQLite from that of the contributor, with
        // which it would go through all they ever took.
        format!(
            "coalesce({x}.captured_local, {x}.created_at) BETWEEN {from} AND {to} AND ({}) AND {}",
            parts.join(" OR "),
            own_photo(x),
        )
    }
}

/// Whether asset `x` was taken in a part of a trip.
fn taken_in(Part { from, to, person }: &Part, x: &str) -> String {
    format!("{x}.contributor_id = '{person}' AND {x}.captured_local BETWEEN {from} AND {to}")
}

struct Stored {
    id: Uuid,
    name: Option<String>,
    hidden: bool,
    parts: Vec<Part>,
}

impl Stored {
    fn is_the_users(&self) -> bool {
        self.name.is_some() || self.hidden
    }
}

/// The trips of `user` with something the scope shows, the latest first.
pub fn list(conn: &Connection, user: Uuid, scope: TimelineScope, lists: &Lists) -> rusqlite::Result<Vec<Trip>> {
    let today = Timestamp::now().to_zoned_datetime(TimeZone::UTC).date();
    lists.get(conn, today, (user, scope), || {
        let (libraries, all) = (Libraries::of(conn, user, scope)?, Libraries::of(conn, user, TimelineScope::All)?);
        let mut trips = Vec::new();
        for Stored { id, name, hidden, parts } in stored(conn, user)? {
            let span = Span(parts);
            let Some(Cover { asset, thumbhash }) = cover(conn, libraries, &span)? else { continue };
            let (mut seen, mut places) = (Vec::new(), Vec::new());
            for part in &span.0 {
                seen.extend(part_seen(conn, all, part, &mut places)?);
            }
            seen.sort_unstable();
            places.sort_by_key(|(count, place)| (Reverse(*count), place.id));
            trips.push(Trip {
                id,
                name,
                hidden,
                destination: destination(&places),
                parts: seen.iter().map(told).collect::<rusqlite::Result<_>>()?,
                cover_asset_id: asset,
                cover_thumbhash: thumbhash,
            });
        }
        trips.sort_by_key(|trip| Reverse((trip.parts.first().map(|part| part.from), trip.id)));
        Ok(trips)
    })
}

/// Whether the user has the trip and sees something of it.
pub(super) fn is_seen(conn: &Connection, user: Uuid, trip: Uuid) -> rusqlite::Result<bool> {
    let span = Span::of(conn, user, trip)?;
    Ok(cover(conn, Libraries::of(conn, user, TimelineScope::All)?, &span)?.is_some())
}

pub fn rename(conn: &Connection, user: Uuid, trip: Uuid, name: Option<&str>) -> Result<(), Error> {
    change(conn, user, trip, "UPDATE trips SET name = ?3 WHERE id = ?1 AND user_id = ?2", name)
}

pub fn set_hidden(conn: &Connection, user: Uuid, trip: Uuid, hidden: bool) -> Result<(), Error> {
    change(conn, user, trip, "UPDATE trips SET hidden = ?3 WHERE id = ?1 AND user_id = ?2", hidden)
}

fn change(conn: &Connection, user: Uuid, trip: Uuid, sql: &str, value: impl ToSql) -> Result<(), Error> {
    // One of which the user hides everything has to answer as if it were none.
    if !is_seen(conn, user, trip)? {
        return Err(Error::not_found("trip_not_found"));
    }
    conn.execute(sql, (trip.to_string(), user.to_string(), value))?;
    changed(conn, user)?;
    Ok(())
}

fn changed(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE users SET trips_seq = ?1 WHERE id = ?2", (next_seq(conn)?, user.to_string()))?;
    Ok(())
}

/// The photos and videos that tell where people were.
#[derive(Debug, Default)]
pub struct Seen {
    /// The latest change when they were read.
    seq: i64,
    /// What each person took, in that order.
    pub people: BTreeMap<Uuid, Vec<Shot>>,
    pub places: HashMap<u32, Position>,
}

/// What `user` sees of what people took, or `None` if nothing changed since trips were last looked for in it.
pub fn seen(conn: &Connection, user: Uuid) -> rusqlite::Result<Option<Seen>> {
    // One snapshot, so nothing that changes meanwhile is taken for looked at.
    let tx = conn.unchecked_transaction()?;
    let seq = current_seq(&tx)?;
    let found_at: i64 =
        tx.query_row("SELECT trips_found_at FROM users WHERE id = ?1", [user.to_string()], |row| row.get(0))?;
    if found_at == seq {
        return Ok(None);
    }
    let mut people: BTreeMap<Uuid, Vec<Shot>> = BTreeMap::new();
    let mut statement = tx.prepare(&format!(
        "SELECT a.contributor_id, a.captured_local, a.place_id FROM assets a INDEXED BY assets_taken {} \
         WHERE a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL AND a.archived = 0 \
           AND a.captured_local IS NOT NULL AND {} ORDER BY a.captured_local",
        join_seen_by!("a", "?1"),
        own_photo("a"),
    ))?;
    let mut rows = statement.query([user.to_string()])?;
    while let Some(row) = rows.next()? {
        people.entry(uuid(row, 0)?).or_default().push(Shot { time: row.get(1)?, place: row.get(2)? });
    }
    let places = tx
        .prepare("SELECT id, latitude, longitude FROM places")?
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Seen { seq, people, places }))
}

/// Has `user` have the trips `found` in what they saw. One they had already stays the same trip, going by the time both
/// have in common, those the user named or hid before the others.
pub fn settle(conn: &Connection, user: Uuid, seen: &Seen, found: &[Vec<Part>]) -> rusqlite::Result<()> {
    let stored = stored(conn, user)?;
    let mut alike: Vec<_> = stored
        .iter()
        .enumerate()
        .flat_map(|(old, trip)| {
            found.iter().enumerate().map(move |(new, parts)| {
                ((trip.is_the_users(), in_common(&trip.parts, parts), Reverse(trip.id)), old, new)
            })
        })
        .filter(|((_, in_common, _), ..)| *in_common > 0)
        .collect();
    alike.sort_unstable_by(|a, b| b.cmp(a));
    let mut now: Vec<Option<usize>> = vec![None; stored.len()];
    let mut taken = HashSet::new();
    for (_, old, new) in alike {
        if now[old].is_none() && taken.insert(new) {
            now[old] = Some(new);
        }
    }
    let mut changes = 0;
    for (trip, now) in stored.iter().zip(now) {
        match now {
            Some(new) if trip.parts != found[new] => {
                changes += conn
                    .execute("UPDATE trips SET parts = ?2 WHERE id = ?1", (trip.id.to_string(), json(&found[new])?))?;
            }
            None if !trip.is_the_users() => {
                super::pins::forget_trip(conn, trip.id)?;
                changes += conn.execute("DELETE FROM trips WHERE id = ?1", [trip.id.to_string()])?;
            }
            _ => {}
        }
    }
    let mut insert = conn.prepare("INSERT INTO trips (id, user_id, parts) VALUES (?1, ?2, ?3)")?;
    for (_, parts) in found.iter().enumerate().filter(|(new, _)| !taken.contains(new)) {
        changes += insert.execute((Uuid::now_v7().to_string(), user.to_string(), json(parts)?))?;
    }
    if changes > 0 {
        changed(conn, user)?;
    }
    conn.execute("UPDATE users SET trips_found_at = ?1 WHERE id = ?2", (seen.seq, user.to_string()))?;
    Ok(())
}

/// For how many seconds the same people were on both trips.
fn in_common(a: &[Part], b: &[Part]) -> i64 {
    a.iter()
        .flat_map(|a| b.iter().filter(|b| a.person == b.person).map(|b| a.to.min(b.to) - a.from.max(b.from) + 1))
        .filter(|seconds| *seconds > 0)
        .sum()
}

fn filter(span: &Span) -> Filter {
    Filter { trip: Some(span.clone()), ..Filter::view(TimelineView::Library, None, None, None) }
}

/// What stands for a trip: the newest of what the libraries show of it.
struct Cover {
    asset: Uuid,
    thumbhash: Option<String>,
}

/// The cover of a trip, if the libraries show anything of it. Goes back from the end of the trip, as asking of everything
/// whether it is shown takes long where a copy is in the other library.
fn cover(conn: &Connection, libraries: Libraries, span: &Span) -> rusqlite::Result<Option<Cover>> {
    let mut times = conn.prepare(&times_sql(span))?;
    let mut times = times.query(named_params! { ":personal": libraries.personal(), ":shared": libraries.shared() })?;
    let mut newest = conn.prepare(&cover_sql(span))?;
    let mut last = None;
    while let Some(row) = times.next()? {
        let time: i64 = row.get(0)?;
        if last.replace(time) == Some(time) {
            continue;
        }
        let cover = newest
            .query_row(
                named_params! {
                    ":time": time,
                    ":personal": libraries.personal(),
                    ":shared": libraries.shared(),
                    ":viewer": libraries.viewer(),
                    ":place": None::<u32>,
                    ":people": None::<String>,
                },
                |row| {
                    let thumbhash = row.get::<_, Option<Vec<u8>>>(1)?.map(|bytes| Base64::encode_string(&bytes));
                    Ok(Cover { asset: uuid(row, 0)?, thumbhash })
                },
            )
            .optional()?;
        if cover.is_some() {
            return Ok(cover);
        }
    }
    Ok(None)
}

/// What the libraries show of a trip as taken at `:time`.
fn cover_sql(span: &Span) -> String {
    format!(
        "SELECT a.id, {thumbhash} FROM assets a WHERE {PLACED} = :time AND {shown} ORDER BY {MONTH_ORDER} LIMIT 1",
        thumbhash = edits::shown!("thumbhash"),
        shown = shown(&filter(span)),
    )
}

/// When something of a trip was taken, the latest first. By library, so that SQLite reads both in that order and only as
/// far as it is asked to.
fn times_sql(span: &Span) -> String {
    let of = |library: &str| {
        format!("SELECT {PLACED} AS time FROM assets a WHERE a.library_id = {library} AND {}", span.takes_in("a"))
    };
    format!("{} UNION ALL {} ORDER BY time DESC", of(":personal"), of(":shared"))
}

/// The part of a trip as far as the user of the libraries sees what was taken in it, for what was found reaches as far as
/// what they saw then. Adds the places with how much was taken at each to `places`.
fn part_seen(
    conn: &Connection,
    libraries: Libraries,
    part: &Part,
    places: &mut Vec<(u32, Place)>,
) -> rusqlite::Result<Option<Part>> {
    let mut statement = conn.prepare(&part_sql(part))?;
    let mut rows = statement.query(named_params! {
        ":personal": libraries.personal(),
        ":shared": libraries.shared(),
        ":viewer": libraries.viewer(),
    })?;
    let mut seen: Option<Part> = None;
    while let Some(row) = rows.next()? {
        let (from, to) = (row.get(1)?, row.get(2)?);
        let so_far = seen.get_or_insert(Part { from, to, person: part.person });
        (so_far.from, so_far.to) = (so_far.from.min(from), so_far.to.max(to));
        if row.get::<_, Option<u32>>(3)?.is_some() {
            places.push((row.get(0)?, known_place(row, 3)?));
        }
    }
    Ok(seen)
}

/// How much was taken at each place in a part of a trip, and there the first and the last of it.
fn part_sql(part: &Part) -> String {
    format!(
        "SELECT s.count, s.first, s.last, p.id, p.city, p.region, p.country, p.latitude, p.longitude, p.city_de, \
           p.region_de FROM ( \
           SELECT a.place_id AS place, count(*) AS count, min(a.captured_local) AS first, max(a.captured_local) AS last \
           FROM assets a INDEXED BY assets_taken WHERE {} AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
             AND a.archived = 0 AND {} AND {} GROUP BY a.place_id) s \
         LEFT JOIN places p ON p.id = s.place",
        seen_in("a"),
        taken_in(part, "a"),
        own_photo("a"),
    )
}

/// Where a trip went, by its places with what was taken at each: the city or else the region with at least half of that,
/// or else the countries with a fifth of it or more.
fn destination(places: &[(u32, Place)]) -> Option<Destination> {
    let total: u32 = places.iter().map(|(count, _)| count).sum();
    let city = most(places, |place| Some((&place.country_code, &place.region, &place.city)));
    if let Some((count, Place { city, de, .. })) = city.first()
        && count * 2 >= total
    {
        return Some(Destination::City { name: city.clone(), de: de.as_ref().map(|de| de.city.clone()) });
    }
    let regions = most(places, |place| place.region.as_ref().map(|region| (&place.country_code, region)));
    if let Some((count, Place { region: Some(region), de, .. })) = regions.first()
        && count * 2 >= total
    {
        return Some(Destination::Region { name: region.clone(), de: de.as_ref().and_then(|de| de.region.clone()) });
    }
    let countries = most(places, |place| Some(&place.country_code));
    let country_codes: Vec<String> = countries
        .iter()
        .enumerate()
        .take(MAX_COUNTRIES)
        .filter(|(index, (count, _))| *index == 0 || count * 5 >= total)
        .map(|(_, (_, place))| place.country_code.clone())
        .collect();
    (!country_codes.is_empty()).then_some(Destination::Countries { country_codes })
}

/// What was taken at the places that are the same by `key`, with one of them, the one with the most first.
fn most<'a, Key: Ord>(places: &'a [(u32, Place)], key: impl Fn(&'a Place) -> Option<Key>) -> Vec<(u32, &'a Place)> {
    let mut sums: BTreeMap<Key, (u32, &Place)> = BTreeMap::new();
    for (count, place) in places {
        if let Some(key) = key(place) {
            sums.entry(key).or_insert((0, place)).0 += count;
        }
    }
    let mut sums: Vec<_> = sums.into_values().collect();
    sums.sort_by_key(|(count, _)| Reverse(*count));
    sums
}

fn told(part: &Part) -> rusqlite::Result<TripPart> {
    let local = |seconds: i64| {
        let time = OffsetDateTime::from_unix_timestamp(seconds)
            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, seconds))?;
        Ok::<_, rusqlite::Error>(PrimitiveDateTime::new(time.date(), time.time()))
    };
    Ok(TripPart { contributor_id: part.person, from: local(part.from)?, to: local(part.to)? })
}

fn stored(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Stored>> {
    conn.prepare("SELECT id, name, hidden, parts FROM trips WHERE user_id = ?1")?
        .query_map([user.to_string()], |row| {
            Ok(Stored { id: uuid(row, 0)?, name: row.get(1)?, hidden: row.get(2)?, parts: parts(row, 3)? })
        })?
        .collect()
}

fn parts(row: &Row<'_>, index: usize) -> rusqlite::Result<Vec<Part>> {
    serde_json::from_str(row.get_ref(index)?.as_str()?)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Destination, Place, PlaceNames, TimelineOrder};
    use uuid::Uuid;

    use super::{Span, cover_sql, destination, filter, part_sql, times_sql};
    use crate::db::timeline::month_sql;
    use crate::testing::TestApp;
    use crate::trips::Part;

    fn place(city: &str, region: Option<&str>, country: &str) -> Place {
        Place {
            id: 1,
            city: city.to_owned(),
            region: region.map(str::to_owned),
            country_code: country.to_owned(),
            de: Some(PlaceNames { city: format!("{city}-de"), region: region.map(|region| format!("{region}-de")) }),
            latitude: 0.0,
            longitude: 0.0,
        }
    }

    #[test]
    fn a_trip_is_called_by_the_smallest_place_that_holds_half_of_it() {
        let city = |name: &str| Some(Destination::City { name: name.to_owned(), de: Some(format!("{name}-de")) });
        let region = |name: &str| Some(Destination::Region { name: name.to_owned(), de: Some(format!("{name}-de")) });
        let countries = |codes: &[&str]| {
            Some(Destination::Countries { country_codes: codes.iter().map(|&code| code.to_owned()).collect() })
        };
        let (pisa, siena) = (place("Pisa", Some("Tuscany"), "IT"), place("Siena", Some("Tuscany"), "IT"));
        let (rome, graz) = (place("Rome", Some("Lazio"), "IT"), place("Graz", Some("Styria"), "AT"));
        let (bled, split) = (place("Bled", None, "SI"), place("Split", None, "HR"));
        for (places, expected) in [
            (vec![], None),
            (vec![(1, pisa.clone())], city("Pisa")),
            (vec![(5, pisa.clone()), (5, siena.clone())], city("Pisa")),
            (vec![(4, rome.clone()), (3, pisa.clone()), (3, siena.clone())], region("Tuscany")),
            (vec![(4, rome.clone()), (3, graz.clone()), (3, pisa.clone())], countries(&["IT", "AT"])),
            (vec![(40, rome.clone()), (30, pisa.clone()), (17, graz.clone()), (13, bled.clone())], countries(&["IT"])),
            (vec![(3, bled.clone()), (3, split), (3, graz), (3, pisa)], countries(&["AT", "HR", "IT"])),
            // Where no region is known it is not taken for one.
            (
                vec![(4, bled.clone()), (3, place("Koper", None, "SI")), (3, place("Piran", None, "SI"))],
                countries(&["SI"]),
            ),
            // Two towns of one name are two.
            (vec![(4, place("Bled", Some("Lazio"), "IT")), (4, bled), (3, rome)], region("Lazio")),
        ] {
            assert_eq!(destination(&places), expected, "{places:?}");
        }
    }

    #[tokio::test]
    async fn looks_through_the_time_of_the_trip_and_not_the_whole_library() {
        let parts =
            [Part { from: 5, to: 7, person: Uuid::from_u128(1) }, Part { from: 6, to: 9, person: Uuid::from_u128(2) }];
        for parts in [&parts[..1], &parts] {
            let span = Span(parts.to_vec());
            for (sql, by) in [
                (month_sql("a.id", &filter(&span), TimelineOrder::Captured), "(library_id=? AND <expr>"),
                (times_sql(&span), "(library_id=? AND <expr>"),
                (cover_sql(&span), "(library_id=? AND <expr>=?)"),
            ] {
                let plan = TestApp::new().query_plan(sql).await;

                let steps: Vec<_> = plan.iter().filter(|step| step.starts_with("SEARCH a ")).collect();
                assert!(!steps.is_empty(), "{plan:#?}");
                for step in steps {
                    assert!(step.starts_with(&format!("SEARCH a USING INDEX assets_timeline {by}")), "{plan:#?}");
                }
            }
            let plan = TestApp::new().query_plan(times_sql(&span)).await;
            assert!(!plan.iter().any(|step| step.contains("TEMP B-TREE")), "sorts it all: {plan:#?}");
        }
    }

    #[tokio::test]
    async fn counts_a_part_of_a_trip_by_the_index_alone() {
        let plan = TestApp::new().query_plan(part_sql(&Part { from: 5, to: 7, person: Uuid::from_u128(1) })).await;

        let of_the_part = "SEARCH a USING COVERING INDEX assets_taken \
            (library_id=? AND contributor_id=? AND captured_local>? AND captured_local<?)";
        assert!(plan.iter().any(|step| step == of_the_part), "{plan:#?}");
    }
}
