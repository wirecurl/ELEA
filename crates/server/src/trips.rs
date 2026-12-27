//! Finds trips by themselves: unbroken runs of photos taken far from where somebody usually is.
//!
//! Each person's photos are looked at on their own. Home is around where they come from in the most weeks of the year
//! about a quarter, so it moves along when they do, and a long journey with photos every day does not become it. Other
//! places with photos in enough months of that year are usual ones, such as grandparents, and count as home. What several
//! people took at once and near each other is one trip.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::geocoding::distance;

/// How far from home and every usual place a trip is, in metres. People who travel together are as close to each other.
const AWAY: f64 = 50_000.0;
/// How far around a place still is that place, in metres.
const NEAR: f64 = 25_000.0;
/// More days than this without a photo that has a place end a trip.
const GAP: i64 = 4;
/// The fewest photos and videos of a trip.
const PHOTOS: usize = 10;
/// A place with photos in so many months of a year is a usual one.
const USUAL: usize = 6;
/// A year with photos on fewer days does not tell where home is.
const KNOWN: usize = 20;
/// The most places that count as home at once.
const HOMES: usize = 8;
/// Of how many places the surroundings are looked at to find the next one.
const LIKELY: usize = 20;

const DAY: i64 = 24 * 60 * 60;
/// What was taken before belongs to the evening, so that a late way home is no night away.
const MORNING: i64 = 5 * 60 * 60;
const WEEK: i64 = 7;
const MONTH: i64 = 30;
const QUARTER: i64 = 91;
const YEAR: i64 = 365;

/// Latitude and longitude.
pub type Position = (f64, f64);

/// A photo or video of a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shot {
    /// The local capture time in seconds.
    pub time: i64,
    /// The id of the place it was taken at, if that is known.
    pub place: Option<u32>,
}

/// Somebody's share in a trip: all they took from `from` to `to`, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Part {
    pub from: i64,
    pub to: i64,
    pub person: Uuid,
}

/// The trips of people from their shots in the order they were taken, each trip as its parts in the order of time, the
/// earliest trip first. `places` holds the position of every place.
pub fn find(people: &BTreeMap<Uuid, Vec<Shot>>, places: &HashMap<u32, Position>) -> Vec<Vec<Part>> {
    let mut runs: Vec<Run> = people.iter().flat_map(|(person, shots)| runs(*person, shots, places)).collect();
    runs.sort_by_key(|run| run.part);
    let mut trips: Vec<Vec<Run>> = Vec::new();
    for run in runs {
        // It may join what was apart so far.
        let (with, mut apart): (Vec<_>, Vec<_>) =
            trips.into_iter().partition(|trip| trip.iter().any(|other| other.is_with(&run, places)));
        let mut joined: Vec<Run> = with.into_iter().flatten().collect();
        joined.push(run);
        apart.push(joined);
        trips = apart;
    }
    let mut trips: Vec<Vec<Part>> = trips
        .into_iter()
        .filter(|trip| trip.iter().map(|run| run.shots).sum::<usize>() >= PHOTOS)
        .map(|trip| {
            let mut parts: Vec<Part> = trip.into_iter().map(|run| run.part).collect();
            parts.sort_unstable();
            parts
        })
        .collect();
    trips.sort_unstable();
    trips
}

/// What one person took away from home without a break.
struct Run {
    part: Part,
    shots: usize,
    places: BTreeSet<u32>,
}

impl Run {
    fn is_with(&self, other: &Self, places: &HashMap<u32, Position>) -> bool {
        self.part.from <= other.part.to
            && other.part.from <= self.part.to
            && self.places.iter().any(|a| other.places.iter().any(|b| apart(places, *a, *b) <= AWAY))
    }
}

fn runs(person: Uuid, shots: &[Shot], places: &HashMap<u32, Position>) -> Vec<Run> {
    let homes = homes(shots, places);
    let mut runs = Vec::new();
    let mut open: Option<Run> = None;
    for shot in shots {
        let Some(place) = shot.place else { continue };
        let is_away = homes
            .get(&quarter(day(shot.time)))
            .is_some_and(|homes| homes.iter().all(|home| apart(places, *home, place) > AWAY));
        runs.extend(open.take_if(|run| !is_away || day(shot.time) - day(run.part.to) > GAP));
        if is_away {
            let run = open.get_or_insert_with(|| Run {
                part: Part { from: shot.time, to: shot.time, person },
                shots: 0,
                places: BTreeSet::new(),
            });
            run.part.to = shot.time;
            run.places.insert(place);
        }
    }
    runs.extend(open);
    runs.retain(|run| day(run.part.to) > day(run.part.from));
    for run in &mut runs {
        let before = |time: i64| shots.partition_point(|shot| shot.time < time);
        run.shots = before(run.part.to + 1) - before(run.part.from);
    }
    runs
}

/// The places that count as home in each quarter, which is without any where too little is known.
fn homes(shots: &[Shot], places: &HashMap<u32, Position>) -> HashMap<i64, Vec<u32>> {
    let mut visited: BTreeMap<i64, BTreeSet<u32>> = BTreeMap::new();
    for shot in shots {
        if let Some(place) = shot.place {
            visited.entry(day(shot.time)).or_default().insert(place);
        }
    }
    let quarters: BTreeSet<i64> = visited.keys().map(|day| quarter(*day)).collect();
    let mut homes = HashMap::new();
    for quarter in quarters {
        let middle = quarter * QUARTER + QUARTER / 2;
        let mut days: BTreeMap<u32, BTreeSet<i64>> = BTreeMap::new();
        let mut known = 0;
        for (day, seen) in visited.range(middle - YEAR / 2..=middle + YEAR / 2) {
            known += 1;
            for place in seen {
                days.entry(*place).or_default().insert(*day);
            }
        }
        if known >= KNOWN {
            homes.insert(quarter, usual(days, places));
        }
    }
    homes
}

/// Home and the usual places of a year, from the days with photos of each place.
fn usual(mut days: BTreeMap<u32, BTreeSet<i64>>, places: &HashMap<u32, Position>) -> Vec<u32> {
    let mut found = Vec::new();
    while found.len() < HOMES {
        let mut likely: Vec<(usize, u32)> = days.iter().map(|(place, days)| (spans(days, WEEK), *place)).collect();
        likely.sort_unstable_by(|a, b| b.cmp(a));
        likely.truncate(LIKELY);
        let around = |place: u32| -> BTreeSet<i64> {
            days.iter()
                .filter(|(other, _)| apart(places, place, **other) <= NEAR)
                .flat_map(|(_, days)| days.iter().copied())
                .collect()
        };
        let best = likely
            .into_iter()
            .map(|(_, place)| (around(place), place))
            .max_by_key(|(around, place)| (spans(around, WEEK), around.len(), *place));
        let Some((around, best)) = best else { break };
        if !found.is_empty() && spans(&around, MONTH) < USUAL {
            break;
        }
        found.push(best);
        days.retain(|place, _| apart(places, best, *place) > NEAR);
    }
    found
}

/// In how many spans of `length` days the days lie.
fn spans(days: &BTreeSet<i64>, length: i64) -> usize {
    days.iter().map(|day| day.div_euclid(length)).collect::<BTreeSet<_>>().len()
}

fn day(time: i64) -> i64 {
    (time - MORNING).div_euclid(DAY)
}

fn quarter(day: i64) -> i64 {
    day.div_euclid(QUARTER)
}

/// In metres; a place without a position is far from every other.
fn apart(places: &HashMap<u32, Position>, a: u32, b: u32) -> f64 {
    if a == b {
        return 0.0;
    }
    match (places.get(&a), places.get(&b)) {
        (Some(a), Some(b)) => distance(a.0, a.1, b.0, b.1),
        _ => f64::INFINITY,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use uuid::Uuid;

    use super::{DAY, Part, Position, Shot, day, find};

    const HOME: u32 = 1;
    /// 390 km from [`HOME`].
    const NEW_HOME: u32 = 2;
    /// 190 km from [`HOME`].
    const GRANDMA: u32 = 3;
    const SEA: u32 = 4;
    const ALPS: u32 = 5;
    /// 40 km from [`SEA`], and [`BAY`] as far from it on the other side.
    const HARBOUR: u32 = 6;
    const BAY: u32 = 7;
    const PLACES: [(u32, Position); 7] = [
        (HOME, (50.0, 8.0)),
        (NEW_HOME, (53.5, 10.0)),
        (GRANDMA, (51.4, 9.6)),
        (SEA, (43.0, 5.0)),
        (ALPS, (46.8, 11.0)),
        (HARBOUR, (43.36, 5.0)),
        (BAY, (42.64, 5.0)),
    ];

    fn shot(time: i64, place: u32) -> Shot {
        Shot { time, place: Some(place) }
    }

    /// A photo at noon on every `step`th of the days.
    fn life(place: u32, days: std::ops::Range<i64>, step: usize) -> Vec<Shot> {
        days.step_by(step).map(|day| shot(day * DAY + 43_200, place)).collect()
    }

    /// Three years at home but for the days 500 to 510.
    fn away_from_home() -> Vec<Shot> {
        life(HOME, 0..1100, 3).into_iter().filter(|shot| !(500..=510).contains(&(shot.time / DAY))).collect()
    }

    /// `each` photos a day from ten in the morning on, 50 minutes apart.
    fn stay(place: u32, days: std::ops::RangeInclusive<i64>, each: i64) -> Vec<Shot> {
        days.flat_map(|day| (0..each).map(move |n| shot(day * DAY + 36_000 + n * 3_000, place))).collect()
    }

    fn found(people: Vec<Vec<Shot>>) -> Vec<Vec<Part>> {
        let people = people
            .into_iter()
            .zip(1..)
            .map(|(mut shots, id)| {
                shots.sort_by_key(|shot| shot.time);
                (Uuid::from_u128(id), shots)
            })
            .collect::<BTreeMap<_, _>>();
        find(&people, &HashMap::from(PLACES))
    }

    /// The first and the last day of each trip.
    fn days(people: Vec<Vec<Shot>>) -> Vec<(i64, i64)> {
        found(people)
            .iter()
            .map(|parts| {
                let last = parts.iter().map(|part| part.to).max().expect("a part");
                (day(parts[0].from), day(last))
            })
            .collect()
    }

    #[test]
    fn what_one_person_does_is_a_trip_or_none() {
        let with = |more: Vec<Vec<Shot>>| [vec![away_from_home()], more].concat().concat();
        let visits =
            |days: i64| (0..36).flat_map(move |month| stay(GRANDMA, month * 30 + 1..=month * 30 + days, 6)).collect();
        let few_at_home =
            life(HOME, 0..1100, 15).into_iter().filter(|shot| !(500..=528).contains(&(shot.time / DAY))).collect();
        for (what, shots, expected) in [
            ("nobody travels", life(HOME, 0..1100, 3), vec![]),
            ("a week away", with(vec![stay(SEA, 500..=507, 6)]), vec![(500, 507)]),
            ("a day out until two at night", with(vec![stay(SEA, 500..=500, 20)]), vec![]),
            (
                "a day out and the next morning",
                with(vec![stay(SEA, 500..=500, 20), stay(SEA, 501..=501, 1)]),
                vec![(500, 501)],
            ),
            ("nine photos", with(vec![stay(SEA, 500..=502, 3)]), vec![]),
            ("ten photos", with(vec![stay(SEA, 500..=501, 5)]), vec![(500, 501)]),
            ("a move", [life(HOME, 0..700, 3), life(NEW_HOME, 700..1400, 3)].concat(), vec![]),
            ("grandparents every month", [life(HOME, 0..1080, 2), visits(2)].concat(), vec![]),
            (
                "two journeys with a day at home between",
                with(vec![stay(SEA, 501..=502, 6), stay(HOME, 503..=503, 1), stay(ALPS, 504..=506, 6)]),
                vec![(501, 502), (504, 506)],
            ),
            (
                "one journey over two places",
                with(vec![stay(SEA, 500..=503, 6), stay(ALPS, 504..=507, 6)]),
                vec![(500, 507)],
            ),
            (
                "three days without photos",
                with(vec![stay(SEA, 500..=502, 6), stay(SEA, 506..=508, 6)]),
                vec![(500, 508)],
            ),
            (
                "four days without photos",
                with(vec![stay(SEA, 500..=502, 6), stay(SEA, 507..=509, 6)]),
                vec![(500, 502), (507, 509)],
            ),
            (
                "four weeks away from a home with few photos",
                [few_at_home, stay(SEA, 500..=527, 6)].concat(),
                vec![(500, 527)],
            ),
            ("too little to know a home", [life(HOME, 0..30, 3), stay(SEA, 31..=38, 6)].concat(), vec![]),
        ] {
            assert_eq!(days(vec![shots]), expected, "{what}");
        }
        assert_eq!(days(vec![]), [], "no photos at all");
    }

    #[test]
    fn photos_without_a_place_count_within_a_trip_and_do_not_make_it_longer() {
        let nowhere = |day: i64| Shot { time: day * DAY + 40_000, place: None };
        let mut shots = [away_from_home(), stay(SEA, 500..=502, 3)].concat();
        assert_eq!(days(vec![shots.clone()]), []);
        shots.push(nowhere(501));
        shots.push(nowhere(503));

        assert_eq!(days(vec![shots]), [(500, 502)]);
    }

    #[test]
    fn a_place_of_which_the_position_is_unknown_is_no_home() {
        let unknown = life(99, 0..1100, 3);

        assert_eq!(days(vec![unknown]), []);
        assert_eq!(days(vec![[away_from_home(), stay(99, 500..=507, 6)].concat()]), [(500, 507)]);
    }

    #[test]
    fn people_who_travel_together_are_on_one_trip() {
        let (anna, ben) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let annas = [away_from_home(), stay(SEA, 500..=507, 6)].concat();
        let person = |place: u32, days| [away_from_home(), stay(place, days, 6)].concat();

        let together = found(vec![annas.clone(), person(SEA, 501..=508)]);
        assert_eq!(together.len(), 1);
        assert_eq!(
            together[0].iter().map(|part| (part.person, day(part.from))).collect::<Vec<_>>(),
            [(anna, 500), (ben, 501)]
        );

        let at_home = found(vec![annas.clone(), life(HOME, 0..1100, 3)]);
        assert_eq!(at_home.iter().map(Vec::len).collect::<Vec<_>>(), [1], "who stayed at home was not on it");
        assert_eq!(days(vec![annas.clone(), person(ALPS, 500..=507)]), [(500, 507), (500, 507)], "at once, but apart");
        assert_eq!(days(vec![annas, person(SEA, 508..=510)]), [(500, 507), (508, 510)], "one after the other");
    }

    #[test]
    fn who_was_with_both_of_two_others_makes_them_one_trip() {
        let person = |place: u32, days| [away_from_home(), stay(place, days, 6)].concat();

        assert_eq!(days(vec![person(HARBOUR, 500..=504), person(BAY, 500..=504)]).len(), 2, "80 km apart");
        for people in [
            vec![person(HARBOUR, 500..=504), person(BAY, 500..=504), person(SEA, 502..=506)],
            vec![person(SEA, 502..=506), person(BAY, 500..=504), person(HARBOUR, 500..=504)],
        ] {
            assert_eq!(days(people), [(500, 506)]);
        }
    }

    #[test]
    fn a_few_photos_of_each_are_enough_together() {
        let person = |place: u32| [away_from_home(), stay(place, 500..=502, 2)].concat();

        assert_eq!(days(vec![person(SEA)]), []);
        assert_eq!(days(vec![person(SEA), person(SEA)]), [(500, 502)]);
    }
}
