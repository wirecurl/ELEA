//! The nightly jobs: queued once a night at `ELEA_NIGHTLY_AT` in the server's time zone, at backlog priority, with an
//! import run of every Immich source.
//!
//! The database remembers the last night whose jobs were queued. A server that was down at that time queues them once
//! when it is back, not once per missed night. A time that a DST change skips runs at the same wall-clock time after
//! the change; one that occurs twice runs at the first.

use std::future::Future;
use std::time::Duration;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use rusqlite::Connection;

use crate::db;
use crate::error::Error;
use crate::immich;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

/// The jobs that run once a night besides the Immich imports.
const JOBS: &[Job] = &[Job::Snapshot, Job::Scrub];

/// The scheduler looks again at least this often, so a changed clock or a suspended machine is noticed.
const RECHECK: Duration = Duration::from_secs(10 * 60);
/// How long to wait after the database failed.
const RETRY: Duration = Duration::from_secs(60);

/// Queues the nightly jobs every night at `at` until `shutdown` completes.
pub async fn run(state: AppState, tz: TimeZone, at: Time, shutdown: impl Future<Output = ()>) {
    tokio::pin!(shutdown);
    loop {
        let now = Timestamp::now().to_zoned_datetime(tz.clone());
        let wait = match queue_due(&state, latest_night(&now, at)).await {
            Ok(()) => next_slot(&now, at).map_or(RECHECK, |next| until(&now, &next).min(RECHECK)),
            Err(error) => {
                tracing::error!(%error, "cannot queue the nightly jobs");
                RETRY
            }
        };
        tokio::select! {
            () = &mut shutdown => break,
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Queues the jobs of `night` unless they were queued for it or a later night. A database that never queued any
/// only remembers `night`, so a new server does not start with a nightly run.
async fn queue_due(state: &AppState, night: Date) -> Result<(), Error> {
    let last = state.store().read(|conn| Ok::<_, Error>(db::nightly::last(conn)?)).await?;
    if last.is_some_and(|last| last >= night) {
        return Ok(());
    }
    let queued = state
        .store()
        .write(move |tx| {
            let queue = match db::nightly::last(tx)? {
                Some(last) if last >= night => return Ok(false),
                Some(_) => true,
                None => false,
            };
            if queue {
                self::queue(tx)?;
            }
            db::nightly::set_last(tx, night)?;
            Ok::<_, Error>(queue)
        })
        .await?;
    if queued {
        tracing::info!(%night, "queued the nightly jobs");
        state.jobs_queued();
    }
    Ok(())
}

/// Queues the jobs of a night. A job still waiting from an earlier night stays a single job.
fn queue(conn: &Connection) -> Result<(), Error> {
    for job in JOBS {
        jobs::enqueue(conn, job, Priority::Backlog)?;
    }
    for source in db::immich::ids(conn)? {
        immich::request_run(conn, source)?;
    }
    Ok(())
}

/// When the jobs of `date` are due: `at` on that day, or the same wall-clock time after a DST gap.
fn slot(date: Date, at: Time, tz: &TimeZone) -> Option<ZonedDateTime> {
    date.to_datetime(at).to_zoned_datetime(tz.clone()).ok()
}

/// The night whose slot is the latest at or before `now`.
fn latest_night(now: &ZonedDateTime, at: Time) -> Date {
    let today = now.date();
    match slot(today, at, now.time_zone()) {
        Some(slot) if slot <= *now => today,
        _ => today.yesterday().unwrap_or(today),
    }
}

/// The first slot after `now`.
fn next_slot(now: &ZonedDateTime, at: Time) -> Option<ZonedDateTime> {
    let today = now.date();
    match slot(today, at, now.time_zone()) {
        Some(slot) if slot > *now => Some(slot),
        _ => slot(today.tomorrow().ok()?, at, now.time_zone()),
    }
}

fn until(now: &ZonedDateTime, next: &ZonedDateTime) -> Duration {
    Duration::try_from(now.duration_until(next)).unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::ZonedDateTime;
    use jiff::civil::{Date, Time, date, time};
    use jiff::tz::TimeZone;

    use super::{latest_night, next_slot, queue_due, until};
    use crate::testing::TestApp;

    fn berlin() -> TimeZone {
        TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").expect("a POSIX time zone")
    }

    /// A wall-clock time in Berlin; `later` picks the second of two equal times when the clocks go back.
    fn berlin_at(day: Date, at: Time, later: bool) -> ZonedDateTime {
        let ambiguous = berlin().to_ambiguous_zoned_datetime(day.to_datetime(at));
        if later { ambiguous.later() } else { ambiguous.earlier() }.expect("a time in Berlin")
    }

    const THREE: Time = time(3, 0, 0, 0);

    #[test]
    fn the_latest_night_turns_at_the_configured_time() {
        let day = date(2026, 6, 10);

        assert_eq!(latest_night(&berlin_at(day, time(2, 59, 59, 0), false), THREE), date(2026, 6, 9));
        assert_eq!(latest_night(&berlin_at(day, THREE, false), THREE), day);
        assert_eq!(latest_night(&berlin_at(day, time(23, 0, 0, 0), false), THREE), day);
        assert_eq!(latest_night(&berlin_at(day, time(0, 0, 0, 0), false), time(0, 0, 0, 0)), day);
    }

    #[test]
    fn the_next_slot_is_later_today_or_tomorrow() {
        let day = date(2026, 6, 10);

        let before = next_slot(&berlin_at(day, time(1, 0, 0, 0), false), THREE).expect("a slot");
        let after = next_slot(&berlin_at(day, THREE, false), THREE).expect("a slot");

        assert_eq!(before, berlin_at(day, THREE, false));
        assert_eq!(after, berlin_at(date(2026, 6, 11), THREE, false));
    }

    #[test]
    fn a_time_the_clocks_skip_runs_just_after_the_change() {
        // On 29 March 2026 Berlin's clocks go from 02:00 to 03:00.
        let day = date(2026, 3, 29);
        let at = time(2, 30, 0, 0);

        let slot = next_slot(&berlin_at(date(2026, 3, 28), time(23, 0, 0, 0), false), at).expect("a slot");

        assert_eq!(slot, berlin_at(day, time(3, 30, 0, 0), false));
        assert_eq!(latest_night(&berlin_at(day, time(3, 29, 0, 0), false), at), date(2026, 3, 28));
        assert_eq!(latest_night(&berlin_at(day, time(3, 30, 0, 0), false), at), day);
    }

    #[test]
    fn a_time_that_occurs_twice_runs_at_the_first() {
        // On 25 October 2026 Berlin's clocks go from 03:00 back to 02:00, so 02:30 comes twice.
        let day = date(2026, 10, 25);
        let at = time(2, 30, 0, 0);
        let first = berlin_at(day, at, false);
        let second = berlin_at(day, at, true);

        assert_eq!(next_slot(&berlin_at(day, time(1, 0, 0, 0), false), at), Some(first.clone()));
        assert_eq!(latest_night(&first, at), day);
        assert_eq!(latest_night(&second, at), day, "the same night, so it does not run again");
        assert_eq!(next_slot(&second, at), Some(berlin_at(date(2026, 10, 26), at, false)));
    }

    #[test]
    fn the_wait_follows_the_clock_change() {
        let before = berlin_at(date(2026, 3, 28), THREE, false);
        let next = next_slot(&before, THREE).expect("a slot");

        assert_eq!(until(&before, &next), Duration::from_secs(23 * 3600));
        assert_eq!(until(&next, &before), Duration::ZERO);
    }

    /// How many nights were queued, checking that each queued every nightly job at backlog priority.
    async fn queued(app: &TestApp) -> i64 {
        let snapshots = app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'snapshot' AND priority = 10", []).await;
        let scrubs = app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'scrub' AND priority = 10", []).await;
        assert_eq!(snapshots, scrubs);
        snapshots
    }

    #[tokio::test]
    async fn a_new_server_remembers_the_night_without_running_it() {
        let app = TestApp::new();

        queue_due(app.state(), date(2026, 6, 10)).await.expect("queue");

        assert_eq!(queued(&app).await, 0);
        assert_eq!(app.query_text("SELECT last_night FROM nightly").await, "2026-06-10");
    }

    #[tokio::test]
    async fn each_night_is_queued_once_and_missed_nights_only_once() {
        let app = TestApp::new();
        queue_due(app.state(), date(2026, 6, 10)).await.expect("first start");

        queue_due(app.state(), date(2026, 6, 11)).await.expect("the next night");
        queue_due(app.state(), date(2026, 6, 11)).await.expect("the same night again");
        assert_eq!(queued(&app).await, 1);
        assert_eq!(app.query_text("SELECT last_night FROM nightly").await, "2026-06-11");

        app.sql("DELETE FROM jobs", []).await;
        queue_due(app.state(), date(2026, 6, 20)).await.expect("after nine nights down");
        queue_due(app.state(), date(2026, 6, 20)).await.expect("again");
        assert_eq!(queued(&app).await, 1);
        assert_eq!(app.query_text("SELECT last_night FROM nightly").await, "2026-06-20");
    }

    #[tokio::test]
    async fn each_immich_source_gets_one_import_run_a_night() {
        let app = TestApp::new();
        app.sign_up("anna", true).await;
        app.sign_up("ben", false).await;
        app.sql(
            "INSERT INTO immich_sources (id, user_id, base_url, api_key, immich_user_id, immich_user_name, \
             created_at, updated_at) SELECT lower(hex(randomblob(16))), id, 'https://immich.example', x'00', 'u', \
             'U', 0, 0 FROM users",
            [],
        )
        .await;
        let runs = || app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'immich_import' AND priority = 10", []);
        queue_due(app.state(), date(2026, 6, 10)).await.expect("first start");
        assert_eq!(runs().await, 0);

        queue_due(app.state(), date(2026, 6, 11)).await.expect("a night");
        assert_eq!(runs().await, 2);

        app.sql(
            "UPDATE jobs SET state = 'running' WHERE id = (SELECT min(id) FROM jobs WHERE kind = 'immich_import')",
            [],
        )
        .await;
        queue_due(app.state(), date(2026, 6, 12)).await.expect("the next night");
        assert_eq!(runs().await, 2, "neither the running nor the waiting run is queued twice");
    }

    #[tokio::test]
    async fn a_clock_that_went_back_queues_nothing_until_it_passes_the_last_night() {
        let app = TestApp::new();
        queue_due(app.state(), date(2026, 6, 10)).await.expect("first start");

        queue_due(app.state(), date(2026, 6, 9)).await.expect("an earlier night");

        assert_eq!(queued(&app).await, 0);
        assert_eq!(app.query_text("SELECT last_night FROM nightly").await, "2026-06-10");
    }
}
