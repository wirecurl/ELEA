//! Smart albums: which assets the criteria of an album match. They are worked out anew each time, with the eyes of the
//! album's owner, so the album follows whatever happens to the photos and to what the owner sees.
//!
//! Something a rule names that is gone matches nothing, and nothing at all when it is somebody to leave out: an album
//! never shows more because a criterion lost its meaning.

use std::collections::{BTreeMap, BTreeSet};

use axum::http::StatusCode;
use elea_protocol::{
    AlbumCriteria, AlbumPreview, AlbumRule, AssetKind, CameraSummary, Keyword, PeopleMatch, RuleCamera, RuleGone,
    RuleTime, SpanUnit, TimelineAsset, TimelineScope,
};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, named_params};
use serde::Serialize;
use time::PrimitiveDateTime;
use uuid::Uuid;

use super::album_access::BELONGS;
use super::collections::Members;
use super::counted::Counted;
use super::sight::{Libraries, in_library_of, join_seen_by, seen_in};
use super::timeline::{self, MONTH_ORDER, PLACED, View};
use super::{next_seq, uuid};
use crate::error::Error;

/// The parameters of a statement by name.
pub(super) type Params = Vec<(&'static str, Value)>;

/// How many assets a preview shows.
const PREVIEWED: u32 = 12;

/// The rule of an album; `None` when it is filled by hand or there is no such album.
pub fn rule(conn: &Connection, album: Uuid) -> rusqlite::Result<Option<AlbumRule>> {
    let rule: Option<Option<String>> =
        conn.query_row("SELECT rule FROM albums WHERE id = ?1", [album.to_string()], |row| row.get(0)).optional()?;
    let Some(rule) = rule.flatten() else { return Ok(None) };
    serde_json::from_str(&rule)
        .map(Some)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error)))
}

fn json(value: &impl Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Gives the album this rule, for the owner and everybody who sees the album.
pub fn set(conn: &Connection, album: Uuid, rule: &AlbumRule) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    conn.execute("UPDATE albums SET rule = ?1, seq = ?2 WHERE id = ?3", (json(rule)?, seq, album.to_string()))?;
    super::album_members::touch(conn, album, seq)
}

/// The rules of the smart albums that others share with `user`, with who that is.
pub(super) fn shared_with(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<(Uuid, AlbumRule)>> {
    let mut statement = conn.prepare(
        "SELECT s.user_id, s.id FROM album_members p JOIN albums s ON s.id = p.album_id \
         JOIN users o ON o.id = s.user_id WHERE p.user_id = ?1 AND s.rule IS NOT NULL AND o.disabled_at IS NULL",
    )?;
    let albums: Vec<(Uuid, Uuid)> =
        statement.query_map([user.to_string()], |row| Ok((uuid(row, 0)?, uuid(row, 1)?)))?.collect::<Result<_, _>>()?;
    let mut rules = Vec::with_capacity(albums.len());
    for (owner, album) in albums {
        rules.extend(rule(conn, album)?.map(|rule| (owner, rule)));
    }
    Ok(rules)
}

/// What the smart albums of `user` match that others see at the time `now`, as members or by a link.
pub(super) fn handed_out(conn: &Connection, user: Uuid, now: i64) -> rusqlite::Result<Vec<Selection>> {
    let mut statement = conn.prepare(&format!(
        "SELECT s.id FROM albums s WHERE s.user_id = ?1 AND s.rule IS NOT NULL AND ({} OR EXISTS ( \
           SELECT 1 FROM album_members p JOIN users u ON u.id = p.user_id \
           WHERE p.album_id = s.id AND u.disabled_at IS NULL))",
        super::album_links::linked("s.id", "?2"),
    ))?;
    let albums =
        statement.query_map((user.to_string(), now), |row| uuid(row, 0))?.collect::<rusqlite::Result<Vec<Uuid>>>()?;
    let mut selections = Vec::with_capacity(albums.len());
    for album in albums {
        if let Some(rule) = rule(conn, album)? {
            selections.push(Selection::of(conn, user, rule)?);
        }
    }
    Ok(selections)
}

/// When something was last put into or taken out of the albums the rule names, or one of them was deleted.
pub(super) fn latest_entry(conn: &Connection, rule: &AlbumRule) -> rusqlite::Result<i64> {
    if rule.albums.is_empty() {
        return Ok(0);
    }
    conn.query_row(
        "WITH named (id) AS (SELECT value FROM json_each(?1)) SELECT max( \
           ifnull((SELECT max(e.seq) FROM named n JOIN album_assets e ON e.album_id = n.id), 0), \
           ifnull((SELECT max(seq) FROM album_departures WHERE album_id IN (SELECT id FROM named)), 0), \
           ifnull((SELECT max(seq) FROM album_deletions WHERE album_id IN (SELECT id FROM named)), 0))",
        [json(&rule.albums)?],
        |row| row.get(0),
    )
}

/// Has the rules of `user`'s albums go on with `copies` of the people they name, which the user sees no more. Called
/// while they still do.
pub(super) fn follow_people(conn: &Connection, user: Uuid, copies: &BTreeMap<Uuid, Uuid>) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT id FROM albums WHERE user_id = ?1 AND rule IS NOT NULL")?;
    let albums: Vec<Uuid> = statement.query_map([user.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    for album in albums {
        let Some(mut rule) = rule(conn, album)? else { continue };
        let mut changed = false;
        for person in rule.people.iter_mut().chain(&mut rule.without_people) {
            if let Some(copy) = successor(conn, user, *person)?.and_then(|now| copies.get(&now)) {
                *person = *copy;
                changed = true;
            }
        }
        if changed {
            set(conn, album, &rule)?;
        }
    }
    Ok(())
}

/// Refuses with `smart_album` when the album fills itself.
pub fn check_by_hand(conn: &Connection, album: Uuid) -> Result<(), Error> {
    if rule(conn, album)?.is_some() {
        return Err(Error::conflict("smart_album", "a smart album fills itself and is only looked at by others"));
    }
    Ok(())
}

/// Refuses to show a smart album to somebody new unless its owner knows what that means.
pub fn check_handing_out(conn: &Connection, album: Uuid, accepts_future_photos: bool) -> Result<(), Error> {
    rule(conn, album)?.map_or(Ok(()), |rule| check_shareable(&rule, accepts_future_photos))
}

/// Changes the rule of a smart album, which others may see already.
pub fn replace(conn: &Connection, album: Uuid, new: &AlbumRule, accepts_future_photos: bool) -> Result<(), Error> {
    if rule(conn, album)?.is_none() {
        return Err(Error::conflict("not_a_smart_album", "the album is filled by hand"));
    }
    let seen: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM album_members WHERE album_id = ?1) \
           OR EXISTS (SELECT 1 FROM album_links WHERE album_id = ?1)",
        [album.to_string()],
        |row| row.get(0),
    )?;
    if seen {
        check_shareable(new, accepts_future_photos)?;
    }
    Ok(set(conn, album, new)?)
}

/// What is left out is left out as far as it is known: a face nobody recognised or a photo without a place would hand out
/// the very photos that were to stay back. So an album that leaves something out is not shared at all.
fn check_shareable(rule: &AlbumRule, accepts_future_photos: bool) -> Result<(), Error> {
    if !rule.without_people.is_empty() || !rule.without_places.is_empty() {
        return Err(Error::conflict("album_not_shareable", "an album that leaves people or places out is not shared"));
    }
    if !accepts_future_photos {
        return Err(Error::conflict(
            "future_photos_not_accepted",
            "a smart album hands out what matches it later without anybody looking",
        ));
    }
    Ok(())
}

/// Refuses with `criteria_gone` a rule that names something `user` does not see, and with `user_not_found` one that
/// names an unknown user.
pub fn check(conn: &Connection, user: Uuid, rule: &AlbumRule) -> Result<(), Error> {
    let mut known = conn.prepare("SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1)")?;
    for contributor in &rule.contributors {
        if !known.query_row([contributor.to_string()], |row| row.get(0))? {
            return Err(Error::not_found("user_not_found"));
        }
    }
    if criteria(conn, user, rule.clone())?.gone != RuleGone::default() {
        return Err(Error::client(
            StatusCode::CONFLICT,
            "criteria_gone",
            "the criteria name people, places or albums that are gone",
        ));
    }
    Ok(())
}

/// The rule as it stands now, and what it names that is gone.
pub fn criteria(conn: &Connection, owner: Uuid, mut rule: AlbumRule) -> rusqlite::Result<AlbumCriteria> {
    let mut gone = RuleGone::default();
    for people in [&mut rule.people, &mut rule.without_people] {
        let mut living = Vec::with_capacity(people.len());
        for person in people.drain(..) {
            let now = successor(conn, owner, person)?;
            if now.is_none() {
                gone.people.push(person);
            }
            let person = now.unwrap_or(person);
            if !living.contains(&person) {
                living.push(person);
            }
        }
        *people = living;
    }
    // A place somebody else alone has photos of is as little known to the owner as one nobody has.
    let mut place = conn.prepare(concat!(
        "SELECT EXISTS (SELECT 1 FROM assets a ",
        join_seen_by!("a", "?1"),
        " WHERE a.place_id = ?2 AND a.primary_resource_id IS NOT NULL)",
    ))?;
    for &id in rule.places.iter().chain(&rule.without_places) {
        if !place.query_row((owner.to_string(), id), |row| row.get(0))? {
            gone.places.push(id);
        }
    }
    let mut album = conn
        .prepare(&format!("SELECT EXISTS (SELECT 1 FROM albums s WHERE s.id = ?2 AND s.rule IS NULL AND {BELONGS})"))?;
    for &id in &rule.albums {
        if !album.query_row((owner.to_string(), id.to_string()), |row| row.get(0))? {
            gone.albums.push(id);
        }
    }
    Ok(AlbumCriteria { rule, gone })
}

/// Who `person` is now, whom `owner` sees: the person, or who took over from them.
pub(super) fn successor(conn: &Connection, owner: Uuid, person: Uuid) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        concat!(
            "WITH RECURSIVE led (id) AS (SELECT ?1 UNION \
               SELECT s.successor_id FROM person_successors s JOIN led ON s.person_id = led.id) \
             SELECT p.id FROM led JOIN people p ON p.id = led.id ",
            in_library_of!("p.library_id", "?2"),
        ),
        (person.to_string(), owner.to_string()),
        |row| uuid(row, 0),
    )
    .optional()
}

/// The person and those of the same name in the owner's other library, whose photos show the same human being.
fn namesakes(conn: &Connection, owner: Uuid, person: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(concat!(
        "SELECT o.id FROM people p JOIN people o ON o.name = p.name AND o.library_id <> p.library_id ",
        in_library_of!("o.library_id", "?2"),
        " WHERE p.id = ?1",
    ))?;
    let mut people = vec![person];
    for namesake in statement.query_map((person.to_string(), owner.to_string()), |row| uuid(row, 0))? {
        people.push(namesake?);
    }
    Ok(people)
}

/// A rule as a view of the timeline: what the owner's library shows of what matches.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Selection {
    libraries: Libraries,
    /// Conditions on an asset, which they call `{x}`.
    conditions: Vec<String>,
    params: Params,
    today: Date,
    pub gone: RuleGone,
}

impl View for Selection {
    fn takes_in(&self, x: &str) -> String {
        format!("{x}.archived = 0{}", self.conditions.concat()).replace("{x}", x)
    }
}

impl Selection {
    /// What the rule of an album of `owner` matches today.
    pub fn of(conn: &Connection, owner: Uuid, rule: AlbumRule) -> rusqlite::Result<Self> {
        Self::on(conn, owner, rule, Timestamp::now().to_zoned_datetime(TimeZone::system()).date())
    }

    fn on(conn: &Connection, owner: Uuid, rule: AlbumRule, today: Date) -> rusqlite::Result<Self> {
        let AlbumCriteria { rule, gone } = criteria(conn, owner, rule)?;
        let libraries = Libraries::of(conn, owner, rule.scope)?;
        let mut selection = Self { libraries, conditions: Vec::new(), params: Vec::new(), today, gone };
        selection.people(conn, owner, &rule)?;
        if let Some(time) = rule.time {
            let (from, before) = span(time, today)
                .ok_or_else(|| rusqlite::Error::ToSqlConversionFailure("a time out of range".into()))?;
            for (sign, name, limit) in [(">=", ":rule_from", from), ("<", ":rule_before", before)] {
                if let Some(limit) = limit {
                    let placed = PLACED.replace("a.", "{x}.");
                    selection.push(&format!("{placed} {sign} {name}"), Some((name, Value::Integer(limit))));
                }
            }
        }
        if !rule.places.is_empty() {
            selection.list(
                "{x}.place_id IN (SELECT value FROM json_each(:rule_places))",
                ":rule_places",
                &rule.places,
            )?;
        }
        if !rule.without_places.is_empty() {
            selection.list(
                "({x}.place_id IS NULL OR {x}.place_id NOT IN (SELECT value FROM json_each(:rule_elsewhere)))",
                ":rule_elsewhere",
                &rule.without_places,
            )?;
        }
        if let Some(kind) = rule.kind {
            let kind = match kind {
                AssetKind::Image => "image",
                AssetKind::Video => "video",
            };
            selection.push(&format!("{{x}}.kind = '{kind}'"), None);
        }
        if rule.favourites {
            selection.push("{x}.favourite = 1", None);
        }
        if !rule.cameras.is_empty() {
            selection.list(
                "EXISTS (SELECT 1 FROM resources c JOIN json_each(:rule_cameras) j \
                   ON c.camera_model = j.value ->> 'model' AND c.camera_make IS j.value ->> 'make' \
                 WHERE c.id = {x}.primary_resource_id)",
                ":rule_cameras",
                &rule.cameras,
            )?;
        }
        if !rule.contributors.is_empty() {
            selection.list(
                "{x}.contributor_id IN (SELECT value FROM json_each(:rule_contributors))",
                ":rule_contributors",
                &rule.contributors,
            )?;
        }
        if !rule.albums.is_empty() {
            let albums: Vec<Uuid> =
                rule.albums.into_iter().filter(|album| !selection.gone.albums.contains(album)).collect();
            selection.list(
                "{x}.id IN (SELECT e.asset_id FROM json_each(:rule_albums) j JOIN album_assets e ON e.album_id = j.value)",
                ":rule_albums",
                &albums,
            )?;
        }
        if let Some(stars) = rule.rating {
            selection.push(
                "{x}.id IN (SELECT asset_id FROM asset_ratings WHERE rating >= :rule_rating)",
                Some((":rule_rating", Value::Integer(stars.into()))),
            );
        }
        if !rule.keywords.is_empty() {
            let keys: Vec<String> =
                rule.keywords.iter().filter_map(|name| Keyword::new(name)).map(|keyword| keyword.key).collect();
            selection.list(
                "{x}.id IN (SELECT k.asset_id FROM json_each(:rule_keywords) j \
                   JOIN asset_keywords k ON k.key = j.value AND k.belongs = 1)",
                ":rule_keywords",
                &keys,
            )?;
        }
        if let Some(collection) = rule.collection {
            let members = Members::on(collection, owner, today);
            selection.push(&members.takes_in("{x}"), None);
        }
        Ok(selection)
    }

    fn push(&mut self, condition: &str, param: Option<(&'static str, Value)>) {
        self.conditions.push(format!(" AND {condition}"));
        self.params.extend(param);
    }

    fn list(&mut self, condition: &str, name: &'static str, values: &impl Serialize) -> rusqlite::Result<()> {
        self.push(condition, Some((name, Value::Text(json(values)?))));
        Ok(())
    }

    fn people(&mut self, conn: &Connection, owner: Uuid, rule: &AlbumRule) -> rusqlite::Result<()> {
        let gone: BTreeSet<Uuid> = self.gone.people.iter().copied().collect();
        let living = |people: &[Uuid]| -> rusqlite::Result<Vec<Vec<Uuid>>> {
            people
                .iter()
                .filter(|person| !gone.contains(person))
                .map(|&person| namesakes(conn, owner, person))
                .collect()
        };
        if !rule.people.is_empty() {
            let people = living(&rule.people)?;
            let needed = match rule.people_match {
                PeopleMatch::All => rule.people.len(),
                PeopleMatch::Any => 1,
            };
            self.list(
                &format!(
                    "{{x}}.id IN (SELECT f.asset_id FROM json_each(:rule_people) g CROSS JOIN json_each(g.value) j \
                       CROSS JOIN faces f ON f.person_id = j.value \
                     GROUP BY f.asset_id HAVING count(DISTINCT g.key) >= {needed})"
                ),
                ":rule_people",
                &people,
            )?;
        }
        if rule.without_people.iter().any(|person| gone.contains(person)) {
            self.push("0", None);
        } else if !rule.without_people.is_empty() {
            self.list(
                "{x}.id NOT IN (SELECT f.asset_id FROM json_each(:rule_without) j JOIN faces f ON f.person_id = j.value)",
                ":rule_without",
                &living(&rule.without_people)?.concat(),
            )?;
        }
        Ok(())
    }

    /// The condition that the selection shows asset `a`, whose parameters are [`Self::params`].
    pub fn shown(&self) -> String {
        timeline::shown(self)
    }

    pub fn params(&self) -> Params {
        let library = |id: Option<String>| id.map_or(Value::Null, Value::Text);
        let mut params = self.params.clone();
        params.push((":personal", library(self.libraries.personal())));
        params.push((":shared", library(self.libraries.shared())));
        params.push((":viewer", Value::Text(self.libraries.viewer())));
        params
    }

    /// Whether it shows the asset.
    pub fn shows(&self, conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
        let mut params = self.params();
        params.push((":asset", Value::Text(asset.to_string())));
        conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM assets a WHERE a.id = :asset AND {})", self.shown()),
            &*params,
            |row| row.get(0),
        )
    }

    /// What it shows `user` in short, as the album `album`.
    pub fn summary(&self, conn: &Connection, album: Uuid, user: Uuid, counts: &Counts) -> rusqlite::Result<Summary> {
        // Only what they hid makes a difference between those it shows the same to.
        let hiding = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM hidden_assets WHERE user_id = ?1)",
            [user.to_string()],
            |row| row.get(0),
        )?;
        let hiding = if hiding { Some(user) } else { None };
        counts.get(conn, self.today, (album, hiding), || self.count(conn, user))
    }

    fn count(&self, conn: &Connection, user: Uuid) -> rusqlite::Result<Summary> {
        let mut params = self.params();
        params.push((":user", Value::Text(user.to_string())));
        conn.query_row(
            &format!(
                "SELECT count(*), a.id, max({PLACED}) FROM assets a WHERE {} \
                 AND a.id NOT IN (SELECT asset_id FROM hidden_assets WHERE user_id = :user)",
                self.shown(),
            ),
            &*params,
            |row| {
                Ok(Summary {
                    count: row.get(0)?,
                    newest: super::assets::optional_uuid(row, 1)?,
                    newest_local: timeline::local(row, 2)?,
                })
            },
        )
    }

    /// How many assets it shows and the ones placed last, in one go: each look costs a pass through all that matches.
    fn preview(&self, conn: &Connection) -> rusqlite::Result<(u32, Vec<TimelineAsset>)> {
        let mut statement = conn.prepare(&format!(
            "SELECT {columns}, m.total FROM (SELECT a.id, count(*) OVER () AS total FROM assets a WHERE {shown} \
               ORDER BY {MONTH_ORDER} LIMIT {PREVIEWED}) m CROSS JOIN assets a ON a.id = m.id ORDER BY {MONTH_ORDER}",
            columns = timeline::columns(self),
            shown = self.shown(),
        ))?;
        let mut count = 0;
        let assets = statement
            .query_map(&*self.params(), |row| {
                count = row.get("total")?;
                timeline::timeline_asset(row)
            })?
            .collect::<Result<_, _>>()?;
        Ok((count, assets))
    }
}

/// What a smart album shows in short.
#[derive(Debug, Clone, Copy)]
pub struct Summary {
    pub count: u32,
    /// The asset placed last.
    pub newest: Option<Uuid>,
    /// The local time it is placed at.
    pub newest_local: Option<PrimitiveDateTime>,
}

/// What the smart albums show, to answer a list of them without a pass through the library for each. By album, and by
/// user for those who hid something.
pub type Counts = Counted<(Uuid, Option<Uuid>), Summary>;

/// From when until before when `time` is, as the timeline places assets. The time up to today takes in tomorrow, where
/// somebody may be already, but not what a wrong clock put into later years.
fn span(time: RuleTime, today: Date) -> Option<(Option<i64>, Option<i64>)> {
    let midnight = |day: Date| {
        Some(day.to_datetime(Time::midnight()).to_zoned_datetime(TimeZone::UTC).ok()?.timestamp().as_second())
    };
    let stored = |day: time::Date| day.midnight().assume_utc().unix_timestamp();
    Some(match time {
        RuleTime::Year(year) => {
            let first = |year: i32| midnight(Date::new(i16::try_from(year).ok()?, 1, 1).ok()?);
            (Some(first(year.year)?), Some(first(year.year + 1)?))
        }
        RuleTime::Dates(dates) => (dates.from.map(stored), dates.to.and_then(time::Date::next_day).map(stored)),
        RuleTime::Last(span) => {
            let span_back = match span.unit {
                SpanUnit::Days => i64::from(span.count).days(),
                SpanUnit::Months => i64::from(span.count).months(),
            };
            (Some(midnight(today.checked_sub(span_back).ok()?)?), Some(midnight(today.checked_add(2.days()).ok()?)?))
        }
    })
}

/// What an album of `user` with this rule would show.
pub fn preview(conn: &Connection, user: Uuid, rule: AlbumRule) -> rusqlite::Result<AlbumPreview> {
    let selection = Selection::of(conn, user, rule)?;
    let (asset_count, assets) = selection.preview(conn)?;
    Ok(AlbumPreview { asset_count, assets, gone: selection.gone })
}

/// The cameras that took the assets the library view shows, the one with the most first.
pub fn cameras(conn: &Connection, user: Uuid, scope: TimelineScope) -> rusqlite::Result<Vec<CameraSummary>> {
    let libraries = Libraries::of(conn, user, scope)?;
    let mut statement = conn.prepare(&format!(
        "SELECT r.camera_make, r.camera_model, count(*) FROM assets a JOIN resources r ON r.id = a.primary_resource_id \
         WHERE {seen} AND a.trashed_at IS NULL AND a.archived = 0 AND r.camera_model IS NOT NULL \
         GROUP BY r.camera_make, r.camera_model ORDER BY count(*) DESC, r.camera_model, r.camera_make",
        seen = seen_in("a"),
    ))?;
    statement
        .query_map(named_params! { ":personal": libraries.personal(), ":shared": libraries.shared(), ":viewer": libraries.viewer() }, |row| {
            Ok(CameraSummary { camera: RuleCamera { make: row.get(0)?, model: row.get(1)? }, asset_count: row.get(2)? })
        })?
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use elea_protocol::{AlbumRule, RuleSpan, RuleTime, RuleYear, SpanUnit};
    use jiff::civil::{Date, date};
    use rusqlite::{Connection, Transaction};
    use serde_json::json;
    use uuid::Uuid;

    use super::{Counts, Selection, span};
    use crate::error::Error;
    use crate::testing::TestApp;

    const DAY: i64 = 86_400;

    #[test]
    fn a_time_up_to_today_moves_with_the_day_and_a_month_without_the_day_ends_earlier() {
        let last = |count, unit, today| {
            let (from, before) = span(RuleTime::Last(RuleSpan { count, unit }), today).expect("a time");
            (from.expect("a start"), before.expect("an end"))
        };
        // 2024-05-15 00:00.
        let today = 1_715_731_200;

        assert_eq!(last(1, SpanUnit::Days, date(2024, 5, 15)), (today - DAY, today + 2 * DAY));
        assert_eq!(last(1, SpanUnit::Days, date(2024, 5, 16)), (today, today + 3 * DAY));
        assert_eq!(last(12, SpanUnit::Months, date(2024, 5, 15)), (today - 366 * DAY, today + 2 * DAY));
        let (from, _) = last(1, SpanUnit::Months, date(2024, 3, 31));
        assert_eq!(from, 1_709_164_800, "2024-02-29");
        assert!(last(1000, SpanUnit::Months, date(2024, 5, 15)).0 < 0, "1941");
    }

    #[test]
    fn a_year_ends_where_the_next_begins() {
        let year = |year| span(RuleTime::Year(RuleYear { year }), date(2024, 5, 15));

        assert_eq!(year(2024), Some((Some(1_704_067_200), Some(1_735_689_600))));
        assert!(year(9998).is_some(), "the last the API takes");
        assert_eq!(year(9999), None);
    }

    /// What `counts` says of a smart album of the last ten days on `today`.
    async fn counted(app: &TestApp, counts: &Arc<Counts>, owner: Uuid, today: Date) -> u32 {
        let counts = Arc::clone(counts);
        let rule: AlbumRule = serde_json::from_value(json!({
            "version": 1, "scope": "all", "time": { "type": "last", "count": 10, "unit": "days" },
        }))
        .expect("a rule");
        let count = move |conn: &Connection| {
            let selection = Selection::on(conn, owner, rule, today)?;
            Ok::<_, Error>(selection.summary(conn, Uuid::nil(), owner, &counts)?.count)
        };
        app.store().read(count).await.expect("a count")
    }

    #[tokio::test]
    async fn a_count_holds_until_something_changes_or_the_day_does() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (owner, counts) = (anna.id.parse().expect("an id"), Arc::default());
        let photo = |tx: &Transaction<'_>| {
            Ok::<_, Error>(tx.execute_batch(
                "INSERT INTO blobs (sha256, size, created_at) VALUES (hex(zeroblob(32)), 1, 0);
                 INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq, \
                   captured_local, captured_nanos, capture_source) \
                   SELECT id, id, owner_id, 'image', 0, 0, 1, unixepoch('2024-05-01'), 0, 'local' FROM libraries;
                 INSERT INTO resources (id, asset_id, role, blob_sha256, created_at) \
                   SELECT 'r', id, 'photo', hex(zeroblob(32)), 0 FROM assets;
                 UPDATE assets SET primary_resource_id = 'r';",
            )?)
        };
        app.store().write(photo).await.expect("a photo");
        let on = |day| counted(&app, &counts, owner, day);

        assert_eq!(on(date(2024, 5, 5)).await, 1);
        app.sql("UPDATE assets SET archived = 1", []).await;
        assert_eq!(on(date(2024, 5, 5)).await, 1, "nothing said that anything changed, so nothing was counted");
        assert_eq!(on(date(2024, 5, 6)).await, 0, "a new day");
        app.sql("UPDATE assets SET archived = 0", []).await;
        app.sql("UPDATE sequence SET value = value + 1", []).await;
        assert_eq!(on(date(2024, 5, 6)).await, 1);
    }

    /// A stack or a copy is looked up for each asset, so going through what matches there takes seconds.
    #[tokio::test]
    async fn looks_up_stacks_and_copies_by_their_own_indexes_whatever_the_criteria() {
        let app = TestApp::new();
        let owner = app.sign_up("anna", false).await.id.parse().expect("an id");
        let rule: AlbumRule = serde_json::from_value(json!({
            "version": 1, "scope": "all", "people": [Uuid::nil()], "withoutPlaces": [1], "albums": [Uuid::nil()],
            "time": { "type": "year", "year": 2024 },
        }))
        .expect("a rule");
        let shown =
            move |conn: &Connection| Ok::<_, Error>(Selection::on(conn, owner, rule, date(2024, 5, 5))?.shown());
        let shown = app.store().read(shown).await.expect("a condition");

        let plan = app.query_plan(format!("SELECT a.id FROM assets a WHERE {shown}")).await;

        let of = |table: &str| plan.iter().filter(|step| step.starts_with(table)).collect::<Vec<_>>();
        assert_eq!(of("SEARCH r "), ["SEARCH r USING INDEX resources_blob (blob_sha256=?)"; 2], "{plan:#?}");
        assert_eq!(of("SEARCH s "), ["SEARCH s USING INDEX sqlite_autoindex_assets_1 (id=?)"; 2], "{plan:#?}");
        assert_eq!(of("SEARCH o "), ["SEARCH o USING INDEX assets_stack (stack_id=?)"], "{plan:#?}");
    }
}
