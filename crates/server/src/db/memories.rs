//! Memories: the earlier years in which assets were taken on a calendar day. They hold what the library view of the
//! timeline shows, in its order, without the assets that have no capture time: when those arrived says nothing about
//! the day they were taken.

use elea_protocol::{Memory, MemoryAssets, TimelineAsset, TimelineView};
use rusqlite::{Connection, Statement, named_params};
use time::util::is_leap_year;
use time::{Date, Month, OffsetDateTime};

use super::sight::Libraries;
use super::timeline::{Filter, MONTH_ORDER, PLACED, columns, shown, timeline_asset};

const DAY: i64 = 24 * 60 * 60;
/// How many assets a memory names for its cover.
const COVER: usize = 3;

/// The memories of `date`, the latest year first.
pub fn list(conn: &Connection, libraries: Libraries, date: Date) -> rusqlite::Result<Vec<Memory>> {
    let Some(earliest) = earliest_year(conn, libraries)? else {
        return Ok(Vec::new());
    };
    let mut statement = prepare(conn)?;
    let mut memories = Vec::new();
    for year in (earliest..date.year()).rev() {
        let mut assets = taken(&mut statement, libraries, date, year, None)?;
        let day = |asset: Option<&TimelineAsset>| Some(asset?.capture?.local.date());
        let (Some(first_day), Some(last_day)) = (day(assets.last()), day(assets.first())) else {
            continue;
        };
        let count = u32::try_from(assets.len()).unwrap_or(u32::MAX);
        assets.sort_by_key(|asset| !asset.favourite);
        assets.truncate(COVER);
        memories.push(Memory { year, count, first_day, last_day, cover: assets });
    }
    Ok(memories)
}

/// Up to `limit` assets of the memory of `date` in `year` after skipping `offset`, and whether more follow.
pub fn assets(
    conn: &Connection,
    libraries: Libraries,
    date: Date,
    year: i32,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<MemoryAssets> {
    let mut assets = taken(&mut prepare(conn)?, libraries, date, year, Some((offset, limit)))?;
    let has_more = assets.len() > usize::from(limit);
    assets.truncate(usize::from(limit));
    Ok(MemoryAssets { assets, has_more })
}

/// The year of the earliest asset in `libraries`, whether the timeline shows it or not.
fn earliest_year(conn: &Connection, libraries: Libraries) -> rusqlite::Result<Option<i32>> {
    // SQLite reads one minimum from the end of the index, but not that of several libraries at once.
    let mut statement = conn.prepare(&format!("SELECT min({PLACED}) FROM assets a WHERE a.library_id = ?1"))?;
    let mut earliest: Option<i64> = None;
    for library in libraries.ids() {
        let first: Option<i64> = statement.query_row([library.to_string()], |row| row.get(0))?;
        earliest = earliest.into_iter().chain(first).min();
    }
    earliest
        .map(|time| {
            OffsetDateTime::from_unix_timestamp(time)
                .map(OffsetDateTime::year)
                .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, time))
        })
        .transpose()
}

fn filter() -> Filter {
    Filter::view(TimelineView::Library, None, None, None)
}

/// The statement [`taken`] runs, once for each year.
fn prepare(conn: &Connection) -> rusqlite::Result<Statement<'_>> {
    conn.prepare(&sql())
}

fn sql() -> String {
    format!(
        "SELECT {columns} FROM assets a WHERE {PLACED} >= :from AND {PLACED} < :to AND a.captured_local IS NOT NULL \
         AND {shown} ORDER BY {MONTH_ORDER} LIMIT :limit OFFSET :offset",
        columns = columns(&filter()),
        shown = shown(&filter()),
    )
}

/// The assets taken in `year` on the day of `date`, newest first: all of them, or after skipping an offset one more
/// than a limit.
fn taken(
    statement: &mut Statement<'_>,
    libraries: Libraries,
    date: Date,
    year: i32,
    window: Option<(u32, u16)>,
) -> rusqlite::Result<Vec<TimelineAsset>> {
    let Some((from, to)) = span(date, year) else {
        return Ok(Vec::new());
    };
    let filter = filter();
    // SQLite takes a negative limit for none.
    let (offset, limit) = window.map_or((0, -1), |(offset, limit)| (offset, i64::from(limit) + 1));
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
                ":limit": limit,
                ":offset": offset,
            },
            timeline_asset,
        )?
        .collect()
}

/// From when until before when in `year` assets belong to the memories of `date`, as the timeline places them. That is
/// the same day of the same month. A common year remembers 29 February with the 28th, so its photos come up every year;
/// on a 29 February itself only leap years have a memory.
fn span(date: Date, year: i32) -> Option<(i64, i64)> {
    let first = Date::from_calendar_date(year, date.month(), date.day()).ok()?;
    let last_of_february = (date.month(), date.day()) == (Month::February, 28);
    let days = if last_of_february && !is_leap_year(date.year()) && is_leap_year(year) { 2 } else { 1 };
    let from = first.midnight().assume_utc().unix_timestamp();
    Some((from, from + days * DAY))
}

#[cfg(test)]
mod tests {
    use time::{Date, Month};

    use super::{DAY, span, sql};
    use crate::testing::TestApp;

    fn date(year: i32, month: Month, day: u8) -> Date {
        Date::from_calendar_date(year, month, day).expect("a day")
    }

    /// The first day of the memory of `asked` in `year` and how many days it has.
    fn days(asked: Date, year: i32) -> Option<(Date, i64)> {
        let (from, to) = span(asked, year)?;
        let first = time::OffsetDateTime::from_unix_timestamp(from).expect("a time");
        assert_eq!(first.time(), time::Time::MIDNIGHT);
        Some((first.date(), (to - from) / DAY))
    }

    #[test]
    fn a_memory_is_the_same_day_of_an_earlier_year() {
        assert_eq!(
            days(date(2026, Month::December, 31), 2024),
            Some((date(2024, Month::December, 31), 1)),
            "the last day of the year"
        );
        assert_eq!(days(date(2026, Month::January, 1), 1969), Some((date(1969, Month::January, 1), 1)));
        assert_eq!(days(date(2026, Month::March, 1), 2024), Some((date(2024, Month::March, 1), 1)));
    }

    #[test]
    fn a_common_year_remembers_the_29_february_with_the_28th() {
        let common = date(2026, Month::February, 28);
        assert_eq!(days(common, 2024), Some((date(2024, Month::February, 28), 2)));
        assert_eq!(days(common, 2023), Some((date(2023, Month::February, 28), 1)));
        assert_eq!(days(common, 1900), Some((date(1900, Month::February, 28), 1)), "1900 was no leap year");
        assert_eq!(days(date(2026, Month::January, 28), 2024), Some((date(2024, Month::January, 28), 1)));
    }

    #[test]
    fn a_leap_year_remembers_each_day_on_its_own() {
        assert_eq!(days(date(2028, Month::February, 28), 2024), Some((date(2024, Month::February, 28), 1)));
        assert_eq!(days(date(2028, Month::February, 29), 2024), Some((date(2024, Month::February, 29), 1)));
        assert_eq!(days(date(2028, Month::February, 29), 2023), None);
    }

    #[test]
    fn a_year_beyond_the_calendar_has_no_memory() {
        assert_eq!(days(date(2026, Month::May, 1), i32::MIN), None);
    }

    #[tokio::test]
    async fn reads_only_the_assets_of_the_day_from_the_index_of_the_timeline() {
        let plan = TestApp::new().query_plan(sql()).await;

        let of_assets = plan.iter().filter(|step| step.contains(" a ")).collect::<Vec<_>>();
        let day = "SEARCH a USING INDEX assets_timeline (library_id=? AND <expr>>? AND <expr><?)";
        assert_eq!(of_assets, [day], "{plan:#?}");
    }
}
