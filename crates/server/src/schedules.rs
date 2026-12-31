//! What runs by itself once a day, each at its own time in the server's time zone, or at `ELEA_NIGHTLY_AT` where nobody
//! set one, at backlog priority.
//!
//! The database remembers for each the last day it was looked at for. A server that was down at that time queues it once
//! when it is back, not once per missed day. A time that a DST change skips runs at the same wall-clock time after the
//! change; one that occurs twice runs at the first.

use std::future::Future;
use std::time::Duration;

use elea_protocol::{FolderImport, JobSchedule};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use rusqlite::Connection;
use time::OffsetDateTime;

use crate::db;
use crate::error::Error;
use crate::immich;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

/// The scheduler looks again at least this often, so a changed clock or a suspended machine is noticed.
const RECHECK: Duration = Duration::from_secs(10 * 60);
/// How long to wait after the database failed.
const RETRY: Duration = Duration::from_secs(60);

/// Something that runs once a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheduled {
    Snapshots,
    Integrity,
    /// An import run of every Immich source.
    Immich,
    /// The import of what is new in a folder on the server.
    Folder,
}

const ALL: [Scheduled; 4] = [Scheduled::Snapshots, Scheduled::Integrity, Scheduled::Immich, Scheduled::Folder];

impl Scheduled {
    fn name(self) -> &'static str {
        match self {
            Self::Snapshots => "snapshots",
            Self::Integrity => "integrity",
            Self::Immich => "immich",
            Self::Folder => "folder",
        }
    }

    /// Queues the jobs of a day. A job still waiting from an earlier day stays a single job.
    fn queue(self, conn: &Connection) -> Result<(), Error> {
        match self {
            Self::Snapshots => jobs::enqueue(conn, &Job::Snapshot, Priority::Backlog),
            Self::Integrity => jobs::enqueue(conn, &Job::Scrub, Priority::Backlog),
            Self::Folder => jobs::enqueue(conn, &Job::FolderImport, Priority::Backlog),
            Self::Immich => db::immich::ids(conn)?.into_iter().try_for_each(|source| immich::request_run(conn, source)),
        }
    }

    pub fn is_enabled(self, conn: &Connection) -> rusqlite::Result<bool> {
        Ok(db::schedules::get(conn, self.name())?.enabled)
    }

    /// The schedule as admins see it; `default` is the time where nobody set one.
    pub fn describe(self, conn: &Connection, default: Time) -> Result<JobSchedule, Error> {
        let schedule = db::schedules::get(conn, self.name())?;
        let at = schedule.at.unwrap_or(default);
        let (next, offset_seconds) = next_run(&Timestamp::now().to_zoned_datetime(time_zone()), at, schedule.enabled);
        let next_at = next
            .map(|next| OffsetDateTime::from_unix_timestamp(next.timestamp().as_second()).map_err(Error::internal))
            .transpose()?;
        let target = if self == Self::Folder { db::folder_import::target(conn)? } else { None };
        let folder = target
            .map(|target| {
                let user = db::users::get(conn, target.user)?.ok_or_else(|| Error::internal("a folder of nobody"))?;
                Ok::<_, Error>(FolderImport {
                    folder: target.folder,
                    library: target.library,
                    user_id: user.id,
                    user_name: user.name,
                })
            })
            .transpose()?;
        Ok(JobSchedule {
            enabled: schedule.enabled,
            at: at.strftime("%H:%M").to_string(),
            next_at,
            offset_seconds,
            folder,
        })
    }

    /// Changes when it runs. The import of a folder is turned on only once one was chosen. Call
    /// [`AppState::schedules_changed`] once it is committed.
    pub fn change(self, conn: &Connection, enabled: Option<bool>, at: Option<Time>) -> Result<(), Error> {
        if let Some(enabled) = enabled {
            if enabled && self == Self::Folder && db::folder_import::target(conn)?.is_none() {
                return Err(Error::conflict("import_folder_not_chosen", "no folder was chosen yet"));
            }
            if self == Self::Snapshots {
                let settings = db::settings::get(conn)?;
                let settings = elea_protocol::Settings { snapshots_enabled: enabled, ..settings };
                db::settings::set(conn, &settings, db::now())?;
            } else {
                db::schedules::set_enabled(conn, self.name(), enabled)?;
            }
        }
        if let Some(at) = at {
            db::schedules::set_time(conn, self.name(), at)?;
        }
        Ok(())
    }
}

/// The server's time zone, UTC where it is unknown.
fn time_zone() -> TimeZone {
    TimeZone::try_system().unwrap_or(TimeZone::UTC)
}

/// Queues each job at its time every day until `shutdown` completes.
pub async fn run(state: AppState, shutdown: impl Future<Output = ()>) {
    if let Err(error) = TimeZone::try_system() {
        tracing::warn!(%error, "the time zone is unknown, so the daily jobs follow UTC");
    }
    let (tz, default) = (time_zone(), state.config().nightly_at);
    tracing::info!(at = %default, time_zone = tz.iana_name().unwrap_or("fixed"), "daily jobs");
    tokio::pin!(shutdown);
    loop {
        let now = Timestamp::now().to_zoned_datetime(tz.clone());
        let wait = match queue_due(&state, now, default).await {
            Ok(wait) => wait,
            Err(error) => {
                tracing::error!(%error, "cannot queue the daily jobs");
                RETRY
            }
        };
        tokio::select! {
            () = &mut shutdown => break,
            () = state.wait_for_schedules() => {}
            () = tokio::time::sleep(wait) => {}
        }
    }
}

/// Queues what is due and was not queued for its day yet, and returns how long to wait before looking again. What is
/// looked at for the first time, or for the first time after its time changed, only remembers the day.
async fn queue_due(state: &AppState, now: ZonedDateTime, default: Time) -> Result<Duration, Error> {
    let at = now.clone();
    let (is_due, wait) = state
        .store()
        .read(move |conn| {
            let (mut is_due, mut wait) = (false, RECHECK);
            for scheduled in ALL {
                let schedule = db::schedules::get(conn, scheduled.name())?;
                let time = schedule.at.unwrap_or(default);
                is_due |= schedule.last_day.is_none_or(|last| last < latest_day(&at, time));
                if let Some(next) = next_slot(&at, time) {
                    wait = wait.min(until(&at, &next));
                }
            }
            Ok::<_, Error>((is_due, wait))
        })
        .await?;
    if !is_due {
        return Ok(wait);
    }
    let queued = state
        .store()
        .write(move |tx| {
            let mut queued = Vec::new();
            for scheduled in ALL {
                // Read again, since an admin may have changed the time meanwhile.
                let schedule = db::schedules::get(tx, scheduled.name())?;
                let day = latest_day(&now, schedule.at.unwrap_or(default));
                if schedule.last_day.is_some_and(|last| last >= day) {
                    continue;
                }
                if schedule.last_day.is_some() && schedule.enabled {
                    scheduled.queue(tx)?;
                    queued.push(scheduled);
                }
                db::schedules::set_last_day(tx, scheduled.name(), day)?;
            }
            Ok::<_, Error>(queued)
        })
        .await?;
    if !queued.is_empty() {
        tracing::info!(?queued, "queued daily jobs");
        state.jobs_queued();
    }
    Ok(wait)
}

/// When jobs are due on `date`: `at` on that day, or the same wall-clock time after a DST gap.
fn slot(date: Date, at: Time, tz: &TimeZone) -> Option<ZonedDateTime> {
    date.to_datetime(at).to_zoned_datetime(tz.clone()).ok()
}

/// The day whose slot is the latest at or before `now`.
fn latest_day(now: &ZonedDateTime, at: Time) -> Date {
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

/// When something runs next, and the server's offset from UTC then; that of now where it does not run.
fn next_run(now: &ZonedDateTime, at: Time, enabled: bool) -> (Option<ZonedDateTime>, i32) {
    let next = enabled.then(|| next_slot(now, at)).flatten();
    let offset = next.as_ref().unwrap_or(now).offset().seconds();
    (next, offset)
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

    use super::{ALL, Scheduled, latest_day, next_run, next_slot, queue_due, until};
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
    fn the_latest_day_turns_at_the_configured_time() {
        let day = date(2026, 6, 10);

        assert_eq!(latest_day(&berlin_at(day, time(2, 59, 59, 0), false), THREE), date(2026, 6, 9));
        assert_eq!(latest_day(&berlin_at(day, THREE, false), THREE), day);
        assert_eq!(latest_day(&berlin_at(day, time(23, 0, 0, 0), false), THREE), day);
        assert_eq!(latest_day(&berlin_at(day, time(0, 0, 0, 0), false), time(0, 0, 0, 0)), day);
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
        assert_eq!(latest_day(&berlin_at(day, time(3, 29, 0, 0), false), at), date(2026, 3, 28));
        assert_eq!(latest_day(&berlin_at(day, time(3, 30, 0, 0), false), at), day);
    }

    #[test]
    fn the_offset_is_that_of_the_next_run() {
        let evening_before = berlin_at(date(2026, 3, 28), time(23, 0, 0, 0), false);
        let slot = berlin_at(date(2026, 3, 29), THREE, false);

        assert_eq!(next_run(&evening_before, THREE, true), (Some(slot), 2 * 3600));
        assert_eq!(next_run(&evening_before, THREE, false), (None, 3600));
    }

    #[test]
    fn a_time_that_occurs_twice_runs_at_the_first() {
        // On 25 October 2026 Berlin's clocks go from 03:00 back to 02:00, so 02:30 comes twice.
        let day = date(2026, 10, 25);
        let at = time(2, 30, 0, 0);
        let first = berlin_at(day, at, false);
        let second = berlin_at(day, at, true);

        assert_eq!(next_slot(&berlin_at(day, time(1, 0, 0, 0), false), at), Some(first.clone()));
        assert_eq!(latest_day(&first, at), day);
        assert_eq!(latest_day(&second, at), day, "the same day, so it does not run again");
        assert_eq!(next_slot(&second, at), Some(berlin_at(date(2026, 10, 26), at, false)));
    }

    #[test]
    fn the_wait_follows_the_clock_change() {
        let before = berlin_at(date(2026, 3, 28), THREE, false);
        let next = next_slot(&before, THREE).expect("a slot");

        assert_eq!(until(&before, &next), Duration::from_secs(23 * 3600));
        assert_eq!(until(&next, &before), Duration::ZERO);
    }

    /// Has the scheduler look at a moment in Berlin, where three o'clock is the time nobody set.
    async fn look(app: &TestApp, day: Date, at: Time) -> Duration {
        queue_due(app.state(), berlin_at(day, at, false), THREE).await.expect("looked")
    }

    /// How many days were queued, checking that each queued snapshots and the scrub at backlog priority.
    async fn queued(app: &TestApp) -> i64 {
        let snapshots = app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'snapshot' AND priority = 10", []).await;
        let scrubs = app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'scrub' AND priority = 10", []).await;
        assert_eq!(snapshots, scrubs);
        snapshots
    }

    async fn last_day(app: &TestApp) -> String {
        app.query_text("SELECT group_concat(DISTINCT last_day) FROM schedules").await
    }

    async fn change(app: &TestApp, scheduled: Scheduled, enabled: Option<bool>, at: Option<Time>) {
        app.store().write(move |tx| scheduled.change(tx, enabled, at)).await.expect("changed");
    }

    const FOUR: Time = time(4, 0, 0, 0);

    #[tokio::test]
    async fn a_new_server_remembers_the_day_without_running_anything() {
        let app = TestApp::new();

        look(&app, date(2026, 6, 10), FOUR).await;

        assert_eq!((queued(&app).await, last_day(&app).await), (0, "2026-06-10".to_owned()));
    }

    #[tokio::test]
    async fn each_day_is_queued_once_and_missed_days_only_once() {
        let app = TestApp::new();
        look(&app, date(2026, 6, 10), FOUR).await;

        look(&app, date(2026, 6, 11), time(2, 59, 0, 0)).await;
        assert_eq!(queued(&app).await, 0);
        look(&app, date(2026, 6, 11), THREE).await;
        look(&app, date(2026, 6, 11), FOUR).await;
        assert_eq!((queued(&app).await, last_day(&app).await), (1, "2026-06-11".to_owned()));

        app.sql("DELETE FROM jobs", []).await;
        look(&app, date(2026, 6, 20), FOUR).await;
        look(&app, date(2026, 6, 20), FOUR).await;
        assert_eq!((queued(&app).await, last_day(&app).await), (1, "2026-06-20".to_owned()));
    }

    #[tokio::test]
    async fn each_runs_at_its_own_time() {
        let app = TestApp::new();
        let kinds = || app.query_text("SELECT coalesce(group_concat(kind, ',' ORDER BY kind), '') FROM jobs");
        look(&app, date(2026, 6, 10), FOUR).await;
        change(&app, Scheduled::Integrity, None, Some(time(13, 5, 0, 0))).await;

        look(&app, date(2026, 6, 10), time(12, 0, 0, 0)).await;
        assert_eq!(kinds().await, "", "a new time counts from its next slot on");
        let wait = look(&app, date(2026, 6, 10), time(13, 4, 0, 0)).await;
        assert_eq!(wait, Duration::from_secs(60));
        look(&app, date(2026, 6, 10), time(13, 5, 0, 0)).await;
        assert_eq!(kinds().await, "scrub", "on the day it ran at the old time already");

        look(&app, date(2026, 6, 11), THREE).await;
        assert_eq!(kinds().await, "scrub,snapshot");
    }

    #[tokio::test]
    async fn what_is_turned_off_does_not_run_and_makes_up_for_nothing() {
        let app = TestApp::new();
        look(&app, date(2026, 6, 10), FOUR).await;
        for scheduled in ALL {
            change(&app, scheduled, Some(false), None).await;
        }

        look(&app, date(2026, 6, 11), FOUR).await;
        for scheduled in [Scheduled::Snapshots, Scheduled::Integrity] {
            change(&app, scheduled, Some(true), None).await;
        }
        look(&app, date(2026, 6, 11), time(5, 0, 0, 0)).await;
        assert_eq!(queued(&app).await, 0);

        look(&app, date(2026, 6, 12), FOUR).await;
        assert_eq!(queued(&app).await, 1);
    }

    #[tokio::test]
    async fn each_immich_source_gets_one_import_run_a_day() {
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
        look(&app, date(2026, 6, 10), FOUR).await;
        assert_eq!(runs().await, 0);

        look(&app, date(2026, 6, 11), FOUR).await;
        assert_eq!(runs().await, 2);

        app.sql(
            "UPDATE jobs SET state = 'running' WHERE id = (SELECT min(id) FROM jobs WHERE kind = 'immich_import')",
            [],
        )
        .await;
        look(&app, date(2026, 6, 12), FOUR).await;
        assert_eq!(runs().await, 2, "neither the running nor the waiting run is queued twice");
    }

    #[tokio::test]
    async fn a_clock_that_went_back_queues_nothing_until_it_passes_the_last_day() {
        let app = TestApp::new();
        look(&app, date(2026, 6, 10), FOUR).await;

        look(&app, date(2026, 6, 9), FOUR).await;

        assert_eq!(queued(&app).await, 0);
        assert_eq!(last_day(&app).await, "2026-06-10");
    }
}
