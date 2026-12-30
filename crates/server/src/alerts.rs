//! Finds out what needs somebody's attention: disks that fill up, snapshots of the database that fail or stay away,
//! damaged originals, and devices that stopped backing up. It looks every minute and stores what changed; see
//! [`db::alerts`] for whom it tells and when again.

use std::future::Future;
use std::time::{Duration, Instant};

use elea_protocol::SpaceLevel;
use rusqlite::Connection;

use crate::db;
use crate::db::alerts::{AWAY, DATA, DATABASE, DERIVED, FAILED, Finding, Kind, OVERDUE, space_level};
use crate::error::Error;
use crate::jobs::Job;
use crate::snapshots;
use crate::space::Volume;
use crate::state::AppState;

const INTERVAL: Duration = Duration::from_secs(60);
/// Snapshots are nightly, so none for two days means that at least one night went without.
const OVERDUE_AFTER: i64 = 48 * 60 * 60;
/// A server that was off for days makes up for the missed night first.
const CATCH_UP: Duration = Duration::from_secs(60 * 60);
/// A NAS that restarts or whose disks slept is back before that, and nobody has to do anything.
const AWAY_AFTER: Duration = Duration::from_secs(5 * 60);

/// What only the disks know.
#[derive(Debug, Clone)]
struct Disks {
    volumes: Vec<Volume>,
    /// The originals have been out of reach for some time.
    is_away: bool,
    /// When the newest snapshot was made.
    snapshot: Option<i64>,
    /// The snapshots are copied to the originals.
    copied: bool,
}

/// Looks for what needs attention until `shutdown` completes.
pub async fn run(state: AppState, shutdown: impl Future<Output = ()>) {
    let started = Instant::now();
    let mut interval = tokio::time::interval(INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            () = &mut shutdown => break,
            _ = interval.tick() => {}
        }
        if let Err(error) = refresh(&state, started.elapsed() >= CATCH_UP, db::now()).await {
            tracing::error!(%error, "cannot look for what needs attention");
        }
    }
}

/// Brings the alerts up to date. Without `caught_up` a snapshot that is due may still be on its way.
pub(crate) async fn refresh(state: &AppState, caught_up: bool, now: i64) -> Result<(), Error> {
    let volumes = state.space().volumes().await;
    let dir = snapshots::dir(&state.config().data_dir);
    let snapshot = tokio::task::spawn_blocking(move || snapshots::list(&dir)).await.map_err(Error::internal)?;
    // Snapshots nobody can read are as good as none.
    let snapshot = snapshot.ok().and_then(|snapshots| snapshots.first().map(|newest| newest.created_at));
    let reach = state.storage().reach();
    let is_away = reach.away_for().is_some_and(|away_for| away_for >= AWAY_AFTER);
    let disks = Disks { volumes, is_away, snapshot, copied: reach.is_watched() };
    let undecided = undecided(&disks.volumes);
    let look = disks.clone();
    let keep = undecided.clone();
    let settled = state
        .store()
        .read(move |conn| Ok::<_, Error>(db::alerts::is_settled(conn, &findings(conn, &look, caught_up, now)?, &keep)?))
        .await?;
    if settled {
        return Ok(());
    }
    // Looks again, since what the first look found may have changed before this transaction.
    state
        .change(move |tx| {
            let findings = findings(tx, &disks, caught_up, now)?;
            Ok(db::alerts::settle(tx, &findings, &undecided, now)?)
        })
        .await
}

/// A volume that does not answer may still be as full as it was.
fn undecided(volumes: &[Volume]) -> Vec<(Kind, &'static str)> {
    let mut undecided = Vec::new();
    if !volumes.iter().any(|volume| volume.originals) {
        undecided.push((Kind::Space, DATA));
    }
    if !volumes.iter().any(|volume| volume.database) {
        undecided.push((Kind::Space, DATABASE));
    }
    if !volumes.iter().any(|volume| volume.derived) {
        undecided.push((Kind::Space, DERIVED));
    }
    undecided
}

fn findings(conn: &Connection, disks: &Disks, caught_up: bool, now: i64) -> Result<Vec<Finding>, Error> {
    let mut findings = Vec::new();
    for volume in &disks.volumes {
        let subject = match volume {
            Volume { originals: true, .. } => DATA,
            Volume { database: true, .. } => DATABASE,
            _ => DERIVED,
        };
        let mut level = volume.level();
        // Goes only with some room to spare, so an alert does not come and go with every photo.
        let spare = volume.low_below().saturating_add(volume.low_below() / 10);
        if level == SpaceLevel::Enough && volume.room.free < spare && db::alerts::exists(conn, Kind::Space, subject)? {
            level = SpaceLevel::Low;
        }
        if level != SpaceLevel::Enough {
            findings.push(finding(Kind::Space, subject, space_level(level)));
        }
    }
    if disks.is_away {
        findings.push(finding(Kind::Space, DATA, AWAY));
    }
    if let Some(level) = snapshots_level(conn, disks, caught_up, now)? {
        findings.push(finding(Kind::Snapshot, "", level));
    }
    let damaged = db::blob_checks::problem_count(conn)?;
    if damaged > 0 {
        findings.push(finding(Kind::Damage, "", damaged));
    }
    for (device, owner) in db::device_backups::silent(conn, now)? {
        findings.push(Finding { kind: Kind::SilentDevice, subject: device.to_string(), user: Some(owner), level: 1 });
    }
    Ok(findings)
}

fn finding(kind: Kind, subject: &str, level: u32) -> Finding {
    Finding { kind, subject: subject.to_owned(), user: None, level }
}

fn snapshots_level(conn: &Connection, disks: &Disks, caught_up: bool, now: i64) -> Result<Option<u32>, Error> {
    let Some(since) = db::settings::snapshots_since(conn)? else {
        return Ok(None);
    };
    let last = disks.snapshot.map_or(since, |newest| newest.max(since));
    let failed = db::jobs::failed_at(conn, Job::Snapshot.kind())?;
    let not_copied = disks.copied && db::jobs::failed_at(conn, Job::CopySnapshots.kind())?.is_some();
    if not_copied || failed.is_some_and(|failed| failed > last) {
        return Ok(Some(FAILED));
    }
    Ok((caught_up && now - last > OVERDUE_AFTER).then_some(OVERDUE))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use super::{Finding, Kind, refresh, undecided};
    use crate::api::notices;
    use crate::db;
    use crate::db::alerts::DATA;
    use crate::error::Error;
    use crate::snapshots;
    use crate::space::{Room, Volume};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const GIB: u64 = 1 << 30;
    const DAY: i64 = 24 * 60 * 60;

    async fn look(app: &TestApp) {
        refresh(app.state(), true, db::now()).await.expect("refresh");
    }

    async fn alerts(app: &TestApp, session: &Session) -> Vec<Value> {
        notices(app, session).await["alerts"].as_array().expect("alerts").clone()
    }

    /// The only alert of `session`.
    async fn alert(app: &TestApp, session: &Session) -> Value {
        let alerts = alerts(app, session).await;
        let [alert] = &alerts[..] else { panic!("one alert: {alerts:?}") };
        alert.clone()
    }

    async fn mark_seen(app: &TestApp, session: &Session, alert: &Value) -> TestResponse {
        let body = json!({ "noticeIds": [alert["id"]] });
        app.send(request(Method::POST, "/api/me/notices/seen").session(session).json(&body)).await
    }

    #[tokio::test]
    async fn admins_hear_of_little_space_once_and_again_when_it_gets_worse() {
        let free = Arc::new(AtomicU64::new(500 * GIB));
        let app = TestApp::with_free_space(Arc::clone(&free));
        let admin = app.sign_up("admin", true).await;
        let other = app.sign_up("other", true).await;
        let anna = app.sign_up("anna", false).await;
        let at = |left: u64| free.store(left, Ordering::SeqCst);
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new());

        at(40 * GIB);
        let before = (app.latest(&admin).await, app.latest(&anna).await);
        look(&app).await;
        let low = alert(&app, &admin).await;
        assert_eq!(low["about"], json!({ "type": "space", "level": "low", "originals": true }));
        assert_eq!(low["seenAt"], Value::Null);
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        assert!(app.latest(&admin).await > before.0, "open pages learn of it");
        assert_eq!(app.latest(&anna).await, before.1);

        assert_eq!(mark_seen(&app, &admin, &low).await.status, StatusCode::NO_CONTENT);
        let told = app.latest(&admin).await;
        look(&app).await;
        assert_eq!(app.latest(&admin).await, told, "nothing new");
        let seen = alert(&app, &admin).await;
        assert_eq!((&seen["id"], seen["seenAt"].is_string()), (&low["id"], true));
        assert_eq!(alert(&app, &other).await["seenAt"], Value::Null, "each admin for themselves");

        at(GIB);
        look(&app).await;
        let full = alert(&app, &admin).await;
        assert_eq!((&full["about"]["level"], &full["seenAt"]), (&json!("full"), &Value::Null));
        assert_ne!(full["id"], low["id"]);

        mark_seen(&app, &admin, &full).await;
        for (left, level) in [(40, "low"), (4, "derivedWaits"), (1, "full"), (56, "low")] {
            at(left * GIB);
            look(&app).await;
            let now = alert(&app, &admin).await;
            assert_eq!((&now["id"], &now["about"]["level"]), (&full["id"], &json!(level)), "no news");
        }
        at(60 * GIB);
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new());
        at(56 * GIB);
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "still enough");
    }

    #[tokio::test]
    async fn a_volume_that_does_not_answer_keeps_its_alert() {
        let app = TestApp::new();
        let volume = |data, derived| Volume {
            database: data,
            originals: data,
            derived,
            room: Room { total: 1, free: 0 },
            reserve: 0,
        };
        assert_eq!(undecided(&[volume(true, true)]), []);
        assert_eq!(undecided(&[volume(false, true)]), [(Kind::Space, "data"), (Kind::Space, "database")]);
        let database = Volume { originals: false, ..volume(true, true) };
        assert_eq!(undecided(&[database]), [(Kind::Space, "data")]);
        assert_eq!(undecided(&[volume(true, false)]), [(Kind::Space, "derived")]);
        let count = || app.query_i64("SELECT count(*) FROM alerts", []);
        let settle = |findings: Vec<Finding>, volumes: Vec<Volume>| {
            app.state().change(move |tx| Ok(db::alerts::settle(tx, &findings, &undecided(&volumes), 1)?))
        };

        let full = Finding { kind: Kind::Space, subject: DATA.to_owned(), user: None, level: 3 };
        settle(vec![full], vec![volume(true, true)]).await.expect("begins");
        settle(Vec::new(), Vec::new()).await.expect("no answer");
        assert_eq!(count().await, 1);
        settle(Vec::new(), vec![volume(true, true)]).await.expect("solved");
        assert_eq!(count().await, 0);
    }

    #[tokio::test]
    async fn a_failed_or_missing_snapshot_is_told_until_there_is_one() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let hours_ago = |hours: i64| app.sql("UPDATE settings SET snapshots_since = unixepoch() - ?1 * 3600", [hours]);
        hours_ago(47).await;
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "not due yet");
        hours_ago(49).await;
        refresh(app.state(), false, db::now()).await.expect("refresh");
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "a server just started catches up first");
        look(&app).await;
        let overdue = alert(&app, &admin).await;
        assert_eq!(overdue["about"], json!({ "type": "snapshotOverdue" }));

        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, run_after, created_at, updated_at) \
             VALUES ('j', 'snapshot', '{}', 1, 'failed', 0, 0, unixepoch() - 5)",
            [],
        )
        .await;
        look(&app).await;
        let failed = alert(&app, &admin).await;
        assert_eq!(failed["about"], json!({ "type": "snapshotFailed" }));
        assert_ne!(failed["id"], overdue["id"], "worse, so told again");

        snapshots::make(app.state()).await.expect("snapshot");
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "the failure is older than the snapshot");
    }

    #[tokio::test]
    async fn snapshots_that_are_off_are_not_missed() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let set = async |on: bool| {
            let change = json!({ "snapshotsEnabled": on });
            let response = app.send(request(Method::PATCH, "/api/admin/settings").session(&admin).json(&change)).await;
            assert_eq!(response.status, StatusCode::OK);
        };
        app.sql("UPDATE settings SET snapshots_since = 0", []).await;
        set(true).await;
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await.len(), 1, "saving what is on already changes nothing");

        set(false).await;
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new());
        set(true).await;
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "due from the day they were turned on");
    }

    #[tokio::test]
    async fn further_damage_is_news_also_after_some_was_repaired() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        for digit in ["a", "b"] {
            let sha256 = digit.repeat(64);
            app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [sha256.clone()]).await;
            app.sql("INSERT INTO blob_checks (sha256, checked_at, problem) VALUES (?1, 0, 'missing')", [sha256]).await;
        }
        look(&app).await;
        let two = alert(&app, &admin).await;
        assert_eq!(two["about"], json!({ "type": "damage", "originals": 2 }));

        app.sql("UPDATE blob_checks SET problem = NULL WHERE sha256 LIKE 'a%'", []).await;
        look(&app).await;
        let one = alert(&app, &admin).await;
        assert_eq!((&one["id"], &one["about"]["originals"]), (&two["id"], &json!(1)));
        app.sql("UPDATE blob_checks SET problem = 'wrong_hash'", []).await;
        look(&app).await;
        assert_ne!(alert(&app, &admin).await["id"], two["id"]);
        app.sql("UPDATE blob_checks SET problem = NULL", []).await;
        look(&app).await;
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new());
    }

    /// Has `device` backed up on `days` days over `over` days, the last time `ago` days ago.
    async fn backed_up(app: &TestApp, device: &str, days: i64, over: i64, ago: i64) {
        let last = db::now() - ago * DAY;
        app.sql(
            "INSERT OR REPLACE INTO device_backups (device_id, first_at, last_at, active_days) VALUES (?1, ?2, ?3, ?4)",
            (device.to_owned(), last - over * DAY, last, days),
        )
        .await;
        app.sql(
            "UPDATE devices SET created_at = ?2, last_seen_at = ?3 WHERE id = ?1",
            (device.to_owned(), last - over * DAY, last),
        )
        .await;
    }

    #[tokio::test]
    async fn only_a_device_that_backed_up_regularly_falls_silent() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (device, _) = app.device("anna").await;
        // Backed up on so many days, over so many days, so many days ago.
        for (days, over, ago, silent, why) in [
            (60, 90, 20, false, "three weeks of holidays"),
            (60, 90, 21, true, "a phone in daily use"),
            (4, 90, 300, false, "tried a few times"),
            (30, 13, 300, false, "tried for less than two weeks"),
            (7, 180, 80, false, "a tablet used once a month"),
            (7, 180, 91, true, "a tablet used once a month, gone for three"),
        ] {
            backed_up(&app, &device, days, over, ago).await;
            look(&app).await;
            assert_eq!(!alerts(&app, &anna).await.is_empty(), silent, "{why}");
        }
        app.sql("UPDATE devices SET last_seen_at = unixepoch()", []).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new(), "heard from without a backup");
    }

    #[tokio::test]
    async fn a_replaced_phone_is_not_missed() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        app.sign_up("ben", false).await;
        let (old, _) = app.device("anna").await;
        let (new, _) = app.device("anna").await;
        let (bens, _) = app.device("ben").await;
        backed_up(&app, &old, 60, 90, 30).await;
        backed_up(&app, &bens, 1, 0, 0).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await.len(), 1, "the new device does not back up, and ben's is not hers");

        backed_up(&app, &new, 2, 30, 0).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        backed_up(&app, &new, 60, 60, 0).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await.len(), 1, "both were in use for a month");
        app.sql("UPDATE devices SET platform = 'android' WHERE created_at < unixepoch() - 100 * 86400", []).await;
        backed_up(&app, &new, 2, 30, 0).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await.len(), 1, "a tablet does not replace a phone of another platform");
    }

    #[tokio::test]
    async fn the_owner_hears_of_a_silent_device_until_it_is_back_or_no_longer_used() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let admin = app.sign_up("admin", true).await;
        let (device, token) = app.device("anna").await;
        let set_use = async |session: &Session, unused: bool| {
            let uri = format!("/api/devices/{device}/use");
            app.send(request(Method::PUT, &uri).session(session).json(&json!({ "unused": unused }))).await
        };
        let backup = async || {
            app.send(request(Method::GET, "/api/devices").session(&anna).empty()).await.json()[0]["backup"].clone()
        };
        assert_eq!(set_use(&anna, true).await.error(), "device_not_found", "it never backed up");
        assert_eq!(backup().await, Value::Null);

        backed_up(&app, &device, 60, 90, 30).await;
        look(&app).await;
        let silent = alert(&app, &anna).await;
        assert_eq!(
            (&silent["about"]["type"], &silent["about"]["name"]),
            (&json!("silentDevice"), &json!("Anna's iPhone"))
        );
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new(), "nobody else's business");
        assert_eq!(mark_seen(&app, &admin, &silent).await.error(), "notice_not_found");
        assert_eq!((&backup().await["silent"], &backup().await["report"]), (&json!(true), &Value::Null));

        assert_eq!(set_use(&admin, true).await.error(), "device_not_found");
        let before = app.latest(&anna).await;
        assert_eq!(set_use(&anna, true).await.status, StatusCode::NO_CONTENT);
        assert!(app.latest(&anna).await > before);
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        assert_eq!((&backup().await["silent"], &backup().await["unused"]), (&json!(false), &json!(true)));

        set_use(&anna, false).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await.len(), 1);
        let report = json!({ "waiting": 3, "failed": 0, "leftOut": 2 });
        let answer = app.send(request(Method::PUT, "/api/devices/current/backup").bearer(&token).json(&report)).await;
        assert_eq!((answer.status, answer.json()), (StatusCode::OK, json!({ "deletedFilesForgottenAt": null })));
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        assert_eq!((&backup().await["report"], &backup().await["silent"]), (&report, &json!(false)));
    }

    #[tokio::test]
    async fn a_revoked_device_is_not_missed() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (device, _) = app.device("anna").await;
        backed_up(&app, &device, 60, 90, 30).await;
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await.len(), 1);

        app.send(request(Method::DELETE, &format!("/api/devices/{device}")).session(&anna).empty()).await;

        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
        look(&app).await;
        assert_eq!(alerts(&app, &anna).await, Vec::<Value>::new());
    }

    #[tokio::test]
    async fn two_looks_at_once_tell_once() {
        let free = Arc::new(AtomicU64::new(GIB));
        let app = TestApp::with_free_space(free);
        let admin = app.sign_up("admin", true).await;

        tokio::join!(look(&app), look(&app));

        alert(&app, &admin).await;
        app.store()
            .write(|tx| Ok::<_, Error>(tx.execute("UPDATE users SET is_admin = 0", [])?))
            .await
            .expect("no longer an admin");
        assert_eq!(alerts(&app, &admin).await, Vec::<Value>::new());
    }
}
