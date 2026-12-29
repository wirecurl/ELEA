//! The timeline: the assets a user sees, by month of their local capture date or of when they were added.
//!
//! It leaves out what is in the trash or still missing its primary resource, and shows the library outside the archive,
//! its favourites outside the archive, or the archive, of all places or one, of everyone or some people, and all of it
//! or a collection. A stack shows as its key asset, or as its earliest asset the timeline would show when the key is
//! left out. In the view of both libraries a personal asset is left out when its primary file is in an asset the shared
//! library shows.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use base64ct::{Base64, Encoding};
use elea_media::MediaKind;
use elea_protocol::{
    AssetKind, MonthPlaces, PlaceSummary, StackAssets, TimelineAsset, TimelineBucket, TimelineOrder, TimelinePosition,
    TimelineStack, TimelineView,
};
use rusqlite::types::{Type, Value};
use rusqlite::{Connection, OptionalExtension, Row, ToSql, named_params};
use serde::Serialize;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use super::album_rules::Params;
use super::collections::{Members, Order};
use super::labels::Wanted;
use super::sight::{Libraries, not_hidden, seen_in};
use super::trips::Span;
use super::{edits, unsigned, uuid};

/// What a timeline shows of the assets in its libraries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    /// The archive instead of the library.
    pub archived: bool,
    pub favourites: bool,
    /// Only the assets taken at this place.
    pub place: Option<u32>,
    /// Only the assets that show every one of these people.
    pub people: Vec<Uuid>,
    /// Only the assets of this collection.
    pub collection: Option<Members>,
    /// Only the assets of this trip.
    pub trip: Option<Span>,
    pub labels: Wanted,
}

impl Filter {
    pub fn view(view: TimelineView, place: Option<u32>, person: Option<Uuid>, collection: Option<Members>) -> Self {
        let (archived, favourites) = match view {
            TimelineView::Library => (false, false),
            TimelineView::Favourites => (false, true),
            TimelineView::Archive => (true, false),
        };
        Self {
            archived,
            favourites,
            place,
            people: person.into_iter().collect(),
            collection,
            trip: None,
            labels: Wanted::default(),
        }
    }

    /// The parameters of its conditions and those of `libraries`.
    pub(super) fn params(&self, libraries: Libraries) -> rusqlite::Result<Params> {
        let mut params = vec![
            (":personal", libraries.personal().into()),
            (":shared", libraries.shared().into()),
            (":viewer", libraries.viewer().into()),
            (":place", self.place.into()),
            (":people", self.people()?.into()),
        ];
        // SQLite refuses a parameter that a statement does not name.
        params.extend(self.labels.keywords()?.map(|keywords| (":keywords", keywords.into())));
        Ok(params)
    }

    /// The value of `:people`: a JSON list, or NULL for everyone.
    pub(super) fn people(&self) -> rusqlite::Result<Option<String>> {
        if self.people.is_empty() { Ok(None) } else { json(&self.people).map(Some) }
    }
}

pub(super) fn json(value: &(impl Serialize + ?Sized)) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// When an asset is placed in the timeline: its local capture time, else when it arrived. The index
/// `assets_timeline` is on this expression.
pub(super) const PLACED: &str = "coalesce(a.captured_local, a.created_at)";

/// The local time of `seconds` as [`PLACED`] gives them.
pub(super) fn local_time(seconds: i64) -> rusqlite::Result<PrimitiveDateTime> {
    let local = OffsetDateTime::from_unix_timestamp(seconds)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Integer, error.into()))?;
    Ok(PrimitiveDateTime::new(local.date(), local.time()))
}

/// The assets that show all of `:people`.
const SHOWING: &str = "SELECT f.asset_id FROM json_each(:people) j JOIN faces f ON f.person_id = j.value \
    GROUP BY f.asset_id HAVING count(DISTINCT f.person_id) = json_array_length(:people)";

/// What a list takes in of the assets a user sees, which decides how it shows stacks and copies.
pub(super) trait View {
    /// The condition on asset `x`, apart from the trash and its library. `x` may come with a leading `+`, see
    /// [`eligible`].
    fn takes_in(&self, x: &str) -> String;
}

impl View for Filter {
    /// Takes `:place`, `:people` and `:keywords`.
    fn takes_in(&self, x: &str) -> String {
        let archived = u8::from(self.archived);
        let favourite = if self.favourites { format!(" AND {x}.favourite = 1") } else { String::new() };
        let collection =
            self.collection.as_ref().map_or_else(String::new, |members| format!(" AND {}", members.takes_in(x)));
        let trip = self.trip.as_ref().map_or_else(String::new, |span| format!(" AND {}", span.takes_in(x)));
        let labels = self.labels.takes_in(x);
        format!(
            "{x}.archived = {archived}{favourite}{collection}{trip}{labels} AND (:place IS NULL OR {x}.place_id = :place) \
             AND (:people IS NULL OR {x}.id IN ({SHOWING}))"
        )
    }
}

/// Whether `view` would show asset `x` if it were not in a stack. Takes `:personal`, `:shared` and what the view does.
/// Give an asset that is looked up from another one as `+x`: a column behind a plus chooses no index, or SQLite would
/// go through all that the view takes in for each asset instead.
pub(super) fn eligible(x: &str, view: &impl View) -> String {
    // CROSS JOIN keeps SQLite to this order: file, its other uses, their assets. Left to choose, it goes through the
    // whole shared library for every personal asset.
    format!(
        "{seen} AND {x}.primary_resource_id IS NOT NULL \
         AND {x}.trashed_at IS NULL AND {x_view} \
         AND NOT (:shared IS NOT NULL AND {x}.library_id IS :personal AND EXISTS (\
           SELECT 1 FROM resources p CROSS JOIN resources r ON r.blob_sha256 = p.blob_sha256 \
           CROSS JOIN assets s ON s.id = r.asset_id \
           WHERE p.id = {x}.primary_resource_id AND s.library_id IS :shared AND s.primary_resource_id IS NOT NULL \
             AND s.trashed_at IS NULL AND {not_hidden} AND {s_view}))",
        seen = seen_in(x),
        not_hidden = not_hidden("s"),
        x_view = view.takes_in(x),
        s_view = view.takes_in("+s"),
    )
}

/// The order within a stack: by capture time, those without one last. A list of terms, to compare as a row value or
/// to sort by.
fn stack_order(x: &str) -> String {
    format!("{x}.captured_local IS NULL, coalesce({x}.captured_local, 0), coalesce({x}.captured_nanos, 0), {x}.id")
}

/// Whether `view` shows asset `a`: it is eligible, and no other eligible asset of its stack comes first.
pub(super) fn shown(view: &impl View) -> String {
    format!(
        "{a} AND (a.stack_id IS NULL OR NOT EXISTS (\
           SELECT 1 FROM assets o JOIN stacks k ON k.id = o.stack_id \
           WHERE o.stack_id = a.stack_id AND o.id <> a.id AND {o} \
             AND (o.id = k.key_asset_id OR (a.id <> k.key_asset_id AND ({o_order}) < ({a_order})))))",
        a = eligible("a", view),
        o = eligible("+o", view),
        o_order = stack_order("o"),
        a_order = stack_order("a"),
    )
}

/// How a timeline places its assets `a`.
pub(super) struct Placing {
    /// The time that places an asset, in seconds.
    pub time: String,
    /// The order by it.
    pub newest_first: String,
    /// The index to find the assets by. Left to choose, SQLite sorts all of a library that is shown by when it was added
    /// rather than stop once it has a part, and asks of each asset when the user edited it.
    pub index: &'static str,
}

pub(super) fn placing(filter: &Filter, order: TimelineOrder) -> Placing {
    let by = |time: String, index| Placing { newest_first: format!("{time} DESC, a.id DESC"), time, index };
    let added = || by("a.created_at".to_owned(), "INDEXED BY assets_added");
    match (filter.collection.as_ref().and_then(Members::order), order) {
        (Some(Order::Edited(time)), _) => by(time, "INDEXED BY sqlite_autoindex_assets_1"),
        (Some(Order::Added), _) | (None, TimelineOrder::Added) => added(),
        (None, TimelineOrder::Captured) => {
            Placing { time: PLACED.to_owned(), newest_first: MONTH_ORDER.to_owned(), index: "" }
        }
    }
}

/// The months with assets, newest first.
pub fn buckets(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    order: TimelineOrder,
) -> rusqlite::Result<Vec<TimelineBucket>> {
    let Placing { time: placed, newest_first, index } = placing(filter, order);
    let sql = format!(
        "SELECT strftime('%Y-%m', {placed}, 'unixepoch'), {width}, {height}, pl.id, pl.city, pl.city_de FROM assets a {index} \
         LEFT JOIN places pl ON pl.id = a.place_id WHERE {shown} ORDER BY {newest_first}",
        width = edits::shown!("width"),
        height = edits::shown!("height"),
        shown = shown(filter),
    );
    let mut statement = conn.prepare(&sql)?;
    let mut rows = statement.query(named_params! {
        ":personal": libraries.personal(),
        ":shared": libraries.shared(),
        ":viewer": libraries.viewer(),
        ":place": filter.place,
        ":people": filter.people()?,
    })?;
    let mut buckets = Vec::new();
    let mut month: Option<MonthBucket> = None;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        if month.as_ref().is_none_or(|current| current.bucket.month != key) {
            buckets.extend(month.take().map(MonthBucket::finish));
            month = Some(MonthBucket::new(key));
        }
        if let Some(current) = month.as_mut() {
            current.add(row)?;
        }
    }
    buckets.extend(month.map(MonthBucket::finish));
    Ok(buckets)
}

/// The order of a month's assets: newest first.
pub(super) const MONTH_ORDER: &str =
    "coalesce(a.captured_local, a.created_at) DESC, coalesce(a.captured_nanos, 0) DESC, a.id DESC";

/// A month of [`buckets`] while its assets are read.
struct MonthBucket {
    bucket: TimelineBucket,
    /// The places by id, with the city, what it is called in German and how many assets were taken there.
    places: HashMap<u32, (String, Option<String>, u32)>,
}

impl MonthBucket {
    fn new(month: String) -> Self {
        let bucket =
            TimelineBucket { month, count: 0, aspects: String::new(), places: Vec::new(), more_places: 0, de: None };
        Self { bucket, places: HashMap::new() }
    }

    fn add(&mut self, row: &Row<'_>) -> rusqlite::Result<()> {
        self.bucket.count += 1;
        self.bucket.aspects.push(aspect_code(aspect_ratio(row.get(1)?, row.get(2)?)));
        if let Some(place) = row.get(3)? {
            match self.places.entry(place) {
                Entry::Occupied(mut known) => known.get_mut().2 += 1,
                Entry::Vacant(new) => {
                    new.insert((row.get(4)?, row.get(5)?, 1));
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> TimelineBucket {
        let default = month_places(self.places.values().map(|(city, _, count)| (city, *count)));
        let german =
            month_places(self.places.values().map(|(city, german, count)| (german.as_ref().unwrap_or(city), *count)));
        self.bucket.de = Some(german).filter(|german| *german != default);
        MonthPlaces { places: self.bucket.places, more_places: self.bucket.more_places } = default;
        self.bucket
    }
}

/// The two cities with the most assets and how many others there are, from each place's city and its assets.
fn month_places<'a>(places: impl Iterator<Item = (&'a String, u32)>) -> MonthPlaces {
    let mut cities: HashMap<&String, u32> = HashMap::new();
    for (city, count) in places {
        *cities.entry(city).or_default() += count;
    }
    let mut cities: Vec<_> = cities.into_iter().collect();
    cities.sort_by(|(a, a_count), (b, b_count)| b_count.cmp(a_count).then_with(|| a.cmp(b)));
    MonthPlaces {
        more_places: u32::try_from(cities.len().saturating_sub(2)).unwrap_or(u32::MAX),
        places: cities.into_iter().take(2).map(|(city, _)| city.clone()).collect(),
    }
}

/// Width over height as displayed; 1 when the size is unknown.
fn aspect_ratio(width: Option<u32>, height: Option<u32>) -> f64 {
    match (width, height) {
        (Some(width), Some(height)) => f64::from(width) / f64::from(height),
        _ => 1.0,
    }
}

/// The characters of [`TimelineBucket::aspects`], from the narrowest aspect ratio to the widest.
const ASPECT_CODES: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/// The lowest ratio of the second character, 2^(-63/32), and the factor to the lowest of the next, 2^(1/16).
const FIRST_ASPECT_BOUNDARY: f64 = 0.255_474_287_163_529_16;
const ASPECT_STEP: f64 = 1.044_273_782_427_413_8;

/// The character of an asset in [`TimelineBucket::aspects`]. The boundaries are multiplied out one by one, as the
/// field's documentation tells clients to, so both agree to the bit.
fn aspect_code(aspect_ratio: f64) -> char {
    let mut code = 0;
    let mut boundary = FIRST_ASPECT_BOUNDARY;
    while code + 1 < ASPECT_CODES.len() && aspect_ratio >= boundary {
        code += 1;
        boundary *= ASPECT_STEP;
    }
    char::from(ASPECT_CODES[code])
}

/// The places of the library view, the one with the most first, each with what the view shows of that place and the
/// newest of it.
pub fn places(conn: &Connection, libraries: Libraries) -> rusqlite::Result<Vec<PlaceSummary>> {
    let everywhere = Filter::view(TimelineView::Library, None, None, None);
    let mut statement = conn.prepare(&places_sql(&everywhere))?;
    statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":people": everywhere.people()?,
            },
            |row| {
                Ok(PlaceSummary {
                    place: super::assets::known_place(row, 3)?,
                    asset_count: row.get(0)?,
                    cover_asset_id: uuid(row, 1)?,
                    cover_thumbhash: row.get::<_, Option<Vec<u8>>>(2)?.map(|bytes| Base64::encode_string(&bytes)),
                })
            },
        )?
        .collect()
}

fn places_sql(everywhere: &Filter) -> String {
    format!(
        "SELECT s.count, s.cover, {thumbhash}, \
           p.id, p.city, p.region, p.country, p.latitude, p.longitude, p.city_de, p.region_de FROM ( \
           SELECT a.place_id AS place, count(*) AS count, a.id AS cover, max({PLACED}) FROM assets a \
           WHERE a.place_id IS NOT NULL AND {shown} GROUP BY a.place_id) AS s \
         JOIN places p ON p.id = s.place JOIN assets a ON a.id = s.cover ORDER BY s.count DESC, p.city, p.id",
        // As the view of the asset's own place, where a copy and a stack count only with what they have there.
        shown = shown(everywhere).replace(":place", "a.place_id"),
        thumbhash = edits::shown!("thumbhash"),
    )
}

/// The part of a month's list to read: `limit` assets from the one at `offset`, or all from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Part {
    pub offset: u32,
    pub limit: Option<u32>,
}

/// The assets of one month, or a part of them, newest first.
pub fn month(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    order: TimelineOrder,
    month: (i32, Month),
    part: Part,
) -> rusqlite::Result<Vec<TimelineAsset>> {
    let (from, to) = span(month)?;
    let sql = format!("{} LIMIT :limit OFFSET :offset", month_sql(&columns(filter), filter, order));
    let mut statement = conn.prepare(&sql)?;
    statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":place": filter.place,
                ":people": filter.people()?,
                ":from": from,
                ":to": to,
                // SQLite reads a negative limit as none.
                ":limit": part.limit.map_or(-1, i64::from),
                ":offset": part.offset,
            },
            timeline_asset,
        )?
        .collect()
}

/// Lists `columns` of the assets a month shows, from `:from` to before `:to`, newest first.
pub(super) fn month_sql(columns: &str, filter: &Filter, order: TimelineOrder) -> String {
    let Placing { time: placed, newest_first, index } = placing(filter, order);
    format!(
        "SELECT {columns} FROM assets a {index} WHERE {placed} >= :from AND {placed} < :to AND {shown} \
         ORDER BY {newest_first}",
        shown = shown(filter),
    )
}

/// The first second of a month and that of the next one.
fn span((year, month): (i32, Month)) -> rusqlite::Result<(i64, i64)> {
    let from = Date::from_calendar_date(year, month, 1)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?
        .midnight()
        .assume_utc()
        .unix_timestamp();
    Ok((from, from + i64::from(month.length(year)) * 86_400))
}

/// Where the timeline shows `asset`, or the asset its stack is shown as; `None` when it shows neither.
pub fn position(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    order: TimelineOrder,
    asset: Uuid,
) -> rusqlite::Result<Option<TimelinePosition>> {
    let Placing { time: placed, .. } = placing(filter, order);
    let sql = format!(
        "SELECT a.id, {placed} FROM assets a \
         WHERE (a.id = :asset OR a.stack_id = (SELECT stack_id FROM assets WHERE id = :asset)) AND {shown}",
        shown = shown(filter),
    );
    let found = conn
        .query_row(
            &sql,
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":place": filter.place,
                ":people": filter.people()?,
                ":asset": asset.to_string(),
            },
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?;
    let Some((id, seconds)) = found else {
        return Ok(None);
    };
    let date = OffsetDateTime::from_unix_timestamp(seconds)
        .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(1, seconds))?
        .date();
    let (from, to) = span((date.year(), date.month()))?;
    let mut statement = conn.prepare(&month_sql("a.id", filter, order))?;
    let mut rows = statement.query(named_params! {
        ":personal": libraries.personal(),
        ":shared": libraries.shared(),
        ":viewer": libraries.viewer(),
        ":place": filter.place,
        ":people": filter.people()?,
        ":from": from,
        ":to": to,
    })?;
    let mut index = 0;
    while let Some(row) = rows.next()? {
        if row.get_ref(0)?.as_str()? == id {
            let month = format!("{:04}-{:02}", date.year(), u8::from(date.month()));
            return Ok(Some(TimelinePosition { month, index }));
        }
        index += 1;
    }
    Ok(None)
}

/// A stack's assets the timeline would show with `filter`, earliest first; `None` when it shows none of them.
pub fn stack(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    stack: Uuid,
) -> rusqlite::Result<Option<StackAssets>> {
    let key = conn
        .query_row("SELECT key_asset_id FROM stacks WHERE id = ?1", [stack.to_string()], |row| uuid(row, 0))
        .optional()?;
    let Some(key) = key else {
        return Ok(None);
    };
    let sql = format!(
        "SELECT {columns} FROM assets a WHERE a.stack_id = :stack AND {eligible} ORDER BY {order}",
        columns = columns(filter),
        eligible = eligible("a", filter),
        order = stack_order("a"),
    );
    let mut statement = conn.prepare(&sql)?;
    let assets: Vec<TimelineAsset> = statement
        .query_map(
            named_params! {
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":place": filter.place,
                ":people": filter.people()?,
                ":stack": stack.to_string(),
            },
            timeline_asset,
        )?
        .collect::<Result<_, _>>()?;
    Ok((!assets.is_empty()).then_some(StackAssets { id: stack, key_asset_id: key, assets }))
}

/// The assets in any library that show all the people of `filter`, are in its collection and have its labels; `None`
/// when it asks for none of it.
pub fn candidates(conn: &Connection, filter: &Filter) -> rusqlite::Result<Option<HashSet<Uuid>>> {
    let showing = match filter.people()? {
        Some(people) => Some(ids(conn, SHOWING, named_params! { ":people": people })?),
        None => None,
    };
    let collection = filter.collection.as_ref().map(|members| format!(" AND {}", members.takes_in("a")));
    let narrower = collection.unwrap_or_default() + &filter.labels.takes_in("a");
    if narrower.is_empty() {
        return Ok(showing);
    }
    let keywords = filter.labels.keywords()?;
    let params: Vec<(&str, &dyn ToSql)> = keywords.iter().map(|keys| (":keywords", keys as &dyn ToSql)).collect();
    let mut taken_in = ids(conn, &format!("SELECT a.id FROM assets a WHERE 1{narrower}"), &*params)?;
    if let Some(showing) = showing {
        taken_in.retain(|asset| showing.contains(asset));
    }
    Ok(Some(taken_in))
}

fn ids(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> rusqlite::Result<HashSet<Uuid>> {
    conn.prepare(sql)?.query_map(params, |row| uuid(row, 0))?.collect()
}

/// Of which kind assets are and from and before which times they are placed; `None` for all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Bounds {
    pub kind: Option<MediaKind>,
    pub from: Option<i64>,
    pub before: Option<i64>,
}

/// The assets whose ids are given. CROSS JOIN keeps SQLite to this order: left to choose, it goes through the whole
/// library and looks for each of its assets among the ids.
const BY_ID: &str = "json_each(:given) j CROSS JOIN assets a ON a.id = j.value";

/// Which of `assets` the timeline would take in with `filter` if they were not in a stack, the newest first.
pub fn matching(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    bounds: Bounds,
    assets: &[Uuid],
) -> rusqlite::Result<Vec<TimelineAsset>> {
    let limit = i64::try_from(assets.len()).unwrap_or(i64::MAX);
    narrowed(conn, libraries, filter, bounds, &Source { sql: BY_ID, given: json(assets)?, limit })
}

/// The newest `limit` assets whose words meet the full-text query `expression`, as [`matching`] takes them in.
pub fn saying(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    bounds: Bounds,
    expression: String,
    limit: i64,
) -> rusqlite::Result<Vec<TimelineAsset>> {
    // CROSS JOIN keeps SQLite to this order: the words, then the assets that have them.
    let sql = "search_index i CROSS JOIN asset_words w ON w.id = i.rowid AND i.search_index MATCH :given \
               CROSS JOIN assets a ON a.id = w.asset_id";
    narrowed(conn, libraries, filter, bounds, &Source { sql, given: expression, limit })
}

/// Where assets `a` come from, with the value of `:given` in it, and how many of them are wanted.
struct Source {
    sql: &'static str,
    given: String,
    limit: i64,
}

fn narrowed_sql(filter: &Filter, source: &str) -> String {
    format!(
        "SELECT {columns} FROM {source} WHERE {eligible} \
         AND (:kind IS NULL OR a.kind = :kind) AND (:from IS NULL OR {PLACED} >= :from) \
         AND (:before IS NULL OR {PLACED} < :before) ORDER BY {PLACED} DESC, a.id DESC LIMIT :limit",
        columns = columns(filter),
        eligible = eligible("a", filter),
    )
}

fn narrowed(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    bounds: Bounds,
    source: &Source,
) -> rusqlite::Result<Vec<TimelineAsset>> {
    let kind = bounds.kind.map(kind_name);
    let mut params = filter.params(libraries)?;
    params.extend([
        (":given", Value::from(source.given.clone())),
        (":kind", kind.map(str::to_owned).into()),
        (":from", bounds.from.into()),
        (":before", bounds.before.into()),
        (":limit", source.limit.into()),
    ]);
    conn.prepare(&narrowed_sql(filter, source.sql))?.query_map(&*params, timeline_asset)?.collect()
}

fn kind_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Image => "image",
        MediaKind::Video => "video",
    }
}

/// What a filter takes in within bounds, which decide about stacks and copies as well.
struct Within<'a> {
    filter: &'a Filter,
    bounds: Bounds,
}

impl View for Within<'_> {
    fn takes_in(&self, x: &str) -> String {
        let placed = PLACED.replace("a.", &format!("{x}."));
        let kind = self.bounds.kind.map(|kind| format!("{x}.kind = '{}'", kind_name(kind)));
        let from = self.bounds.from.map(|from| format!("{placed} >= {from}"));
        let before = self.bounds.before.map(|before| format!("{placed} < {before}"));
        [Some(self.filter.takes_in(x)), kind, from, before].into_iter().flatten().collect::<Vec<_>>().join(" AND ")
    }
}

/// How many assets the timeline shows with `filter` within `bounds`, and up to `limit` of them, the newest first.
pub fn newest(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    bounds: Bounds,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<(u32, Vec<TimelineAsset>)> {
    let view = Within { filter, bounds };
    let shown = shown(&view);
    let mut params = filter.params(libraries)?;
    params.extend([(":limit", limit.into()), (":offset", offset.into())]);
    // In one go, as each look costs a pass through all that is shown; the columns only for those on the page.
    let mut statement = conn.prepare(&format!(
        "SELECT {columns}, m.total FROM (SELECT a.id, count(*) OVER () AS total FROM assets a WHERE {shown} \
           ORDER BY {MONTH_ORDER} LIMIT :limit OFFSET :offset) m CROSS JOIN assets a ON a.id = m.id \
         ORDER BY {MONTH_ORDER}",
        columns = columns(&view),
    ))?;
    let mut total = None;
    let assets = statement
        .query_map(&*params, |row| {
            total = Some(row.get("total")?);
            timeline_asset(row)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if total.is_none() && offset > 0 {
        params.truncate(params.len() - 2);
        let count = format!("SELECT count(*) FROM assets a WHERE {shown}");
        total = Some(conn.query_row(&count, &*params, |row| row.get(0))?);
    }
    Ok((total.unwrap_or(0), assets))
}

/// The columns [`timeline_asset`] reads, for asset `a` in `view`.
pub(super) fn columns(view: &impl View) -> String {
    columns_of(&format!(
        "a.stack_id, CASE WHEN a.stack_id IS NOT NULL THEN \
           (SELECT count(*) FROM assets o WHERE o.stack_id = a.stack_id AND {o}) END",
        o = eligible("+o", view),
    ))
}

/// How many columns [`columns_of`] names; a query's further columns follow them.
pub(super) const COLUMNS: usize = 17;
/// The `stack` of [`columns_of`] where every asset stands for itself.
pub(super) const UNSTACKED: &str = "NULL, NULL";

/// The columns [`timeline_asset`] reads for asset `a`, with the id and the size of the stack it stands for.
pub(super) fn columns_of(stack: &str) -> String {
    format!(
        "a.id, a.library_id, a.contributor_id, a.kind, {width}, {height}, {thumbhash}, a.captured_local, \
         a.captured_nanos, a.captured_offset, a.capture_source, {duration}, a.favourite, \
         {raw}, {stack}, {live_photo}",
        width = edits::shown!("width"),
        height = edits::shown!("height"),
        thumbhash = edits::shown!("thumbhash"),
        duration = super::trims::shown_duration!(),
        live_photo = super::assets::SHOWN_LIVE_PHOTO,
        raw = super::traits::HAS_RAW,
    )
}

pub(super) fn timeline_asset(row: &Row<'_>) -> rusqlite::Result<TimelineAsset> {
    let width: Option<u32> = row.get(4)?;
    let height: Option<u32> = row.get(5)?;
    let thumbhash: Option<Vec<u8>> = row.get(6)?;
    let stack = match row.get::<_, Option<String>>(14)? {
        Some(_) => Some(TimelineStack { id: uuid(row, 14)?, size: row.get(15)? }),
        None => None,
    };
    Ok(TimelineAsset {
        id: uuid(row, 0)?,
        library_id: uuid(row, 1)?,
        contributor_id: uuid(row, 2)?,
        kind: match super::assets::kind(row, 3)? {
            elea_media::MediaKind::Image => AssetKind::Image,
            elea_media::MediaKind::Video => AssetKind::Video,
        },
        aspect_ratio: aspect_ratio(width, height),
        thumbhash: thumbhash.map(|bytes| Base64::encode_string(&bytes)),
        capture: super::assets::capture(row, 7)?,
        duration_ms: row.get::<_, Option<i64>>(11)?.map(|value| unsigned(11, value)).transpose()?,
        favourite: row.get(12)?,
        live_photo: row.get(16)?,
        raw: row.get(13)?,
        stack,
    })
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Collection, TimelineOrder, TimelineView};
    use uuid::Uuid;

    use super::{BY_ID, Filter, Members, aspect_code, aspect_ratio, month_sql, narrowed_sql, places_sql, shown};
    use crate::testing::TestApp;

    #[tokio::test]
    async fn looks_for_a_file_in_the_shared_library_by_its_hash_not_through_the_whole_library() {
        let filter = Filter::view(TimelineView::Library, None, None, None);

        for sql in [format!("SELECT a.id FROM assets a WHERE {}", shown(&filter)), places_sql(&filter)] {
            let plan = TestApp::new().query_plan(sql).await;

            let of = |table: &str| plan.iter().filter(|step| step.starts_with(table)).collect::<Vec<_>>();
            assert_eq!(of("SEARCH r "), ["SEARCH r USING INDEX resources_blob (blob_sha256=?)"; 2], "{plan:#?}");
            assert_eq!(of("SEARCH s "), ["SEARCH s USING INDEX sqlite_autoindex_assets_1 (id=?)"; 2], "{plan:#?}");
            assert_eq!(of("SEARCH o "), ["SEARCH o USING INDEX assets_stack (stack_id=?)"], "{plan:#?}");
        }
    }

    #[tokio::test]
    async fn looks_up_given_assets_by_id_not_through_the_whole_library() {
        let filter = Filter::view(TimelineView::Library, None, None, None);

        let plan = TestApp::new().query_plan(narrowed_sql(&filter, BY_ID)).await;

        assert!(plan.contains(&"SEARCH a USING INDEX sqlite_autoindex_assets_1 (id=?)".to_owned()), "{plan:#?}");
    }

    #[tokio::test]
    async fn reads_a_part_of_what_was_added_without_sorting_all_of_it() {
        let filter = Filter::view(TimelineView::Library, None, None, None);

        let plan = TestApp::new().query_plan(month_sql("a.id", &filter, TimelineOrder::Added)).await;

        assert_eq!(plan[0], "SEARCH a USING INDEX assets_added (created_at>? AND created_at<?)", "{plan:#?}");
        assert!(!plan.iter().any(|step| step.ends_with("FOR ORDER BY")), "{plan:#?}");
    }

    #[tokio::test]
    async fn goes_through_what_the_user_edited_and_not_the_library_for_when_that_was() {
        let edited = Members::of(Collection::RecentlyEdited, Uuid::nil());
        let filter = Filter::view(TimelineView::Library, None, None, Some(edited));

        let plan = TestApp::new().query_plan(month_sql("a.id", &filter, TimelineOrder::Captured)).await;

        assert_eq!(plan[0], "SEARCH a USING INDEX sqlite_autoindex_assets_1 (id=?)", "{plan:#?}");
        let times: Vec<_> = plan
            .windows(2)
            .filter(|steps| steps[0].starts_with("CORRELATED") && steps[1].starts_with("SEARCH h "))
            .map(|steps| steps[1].as_str())
            .collect();
        assert_eq!(times, ["SEARCH h USING INDEX edit_history_asset (asset_id=?)"; 3], "{plan:#?}");
    }

    #[test]
    fn an_aspect_ratio_gets_the_character_nearest_it() {
        let codes: String =
            [1.0, 1.5, 4.0 / 3.0, 16.0 / 9.0, 2.0 / 3.0, 0.75, 9.0 / 16.0, 2.5].into_iter().map(aspect_code).collect();
        assert_eq!(codes, "gpntXZT1");
    }

    #[test]
    fn the_boundaries_between_characters_are_those_clients_compute() {
        for (ratio, code) in [
            (0.255_474_287_163_529_16, 'B'),
            (0.255_474_287_163_529_1, 'A'),
            (1.021_897_148_654_114, 'h'),
            (1.021_897_148_654_113_7, 'g'),
            (3.748_335_268_220_58, '_'),
            (3.748_335_268_220_579_5, '-'),
        ] {
            assert_eq!(aspect_code(ratio), code, "{ratio}");
        }
    }

    #[test]
    fn ratios_beyond_the_range_get_the_first_or_last_character() {
        for (ratio, code) in [(0.0, 'A'), (0.01, 'A'), (0.25, 'A'), (4.0, '_'), (100.0, '_'), (f64::INFINITY, '_')] {
            assert_eq!(aspect_code(ratio), code, "{ratio}");
        }
    }

    #[test]
    fn an_unknown_size_is_square() {
        assert_eq!(aspect_code(aspect_ratio(None, None)), 'g');
        assert_eq!(aspect_code(aspect_ratio(Some(4000), None)), 'g');
        assert_eq!(aspect_code(aspect_ratio(None, Some(3000))), 'g');
        assert_eq!(aspect_code(aspect_ratio(Some(3000), Some(4000))), 'Z');
    }
}
