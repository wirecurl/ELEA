//! A server whose share with the originals goes away, comes back or stops answering while it works.

use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use elea_protocol::ResourceRole;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::db;
use crate::error::Error;
use crate::jobs::{self, Derive, DrawCopy, Job, Transcode, run_now};
use crate::originals::reach::is_away;
use crate::snapshots;
use crate::storage::Sha256;
use crate::testing::{NOTICED, Nas, Session, TestApp, TestResponse, UNNOTICED, fixtures, request, until};

const DAY: i64 = 24 * 60 * 60;

/// Anna with a photo whose previews are made.
struct House {
    app: TestApp,
    nas: Nas,
    anna: Session,
    photo: Uuid,
    bytes: Vec<u8>,
    dir: tempfile::TempDir,
}

impl House {
    async fn new() -> Self {
        Self::watched(UNNOTICED).await
    }

    async fn watched(pace: super::reach::Pace) -> Self {
        let (app, nas) = TestApp::with_nas(pace);
        let anna = app.sign_up("anna", true).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let file = fixtures::picture(dir.path(), "a.jpg", 1);
        let photo = app.ingest(&anna.id, &file, ResourceRole::Photo, "IMG_0001.JPG").await;
        run_now(app.state(), Job::Derive(Derive { asset: photo })).await.expect("derive");
        let bytes = std::fs::read(file).expect("photo");
        Self { app, nas, anna, photo, bytes, dir }
    }

    fn picture(&self, seed: u32) -> Vec<u8> {
        std::fs::read(fixtures::picture(self.dir.path(), &format!("{seed}.jpg"), seed)).expect("picture")
    }

    async fn get(&self, uri: &str) -> TestResponse {
        self.app.send(request(Method::GET, uri).session(&self.anna).empty()).await
    }

    async fn post(&self, uri: &str, body: &Value) -> TestResponse {
        self.app.send(request(Method::POST, uri).session(&self.anna).json(body)).await
    }

    async fn original(&self) -> String {
        let resource = self.app.query_text("SELECT id FROM resources").await;
        format!("/api/assets/{}/resources/{resource}/original", self.photo)
    }

    async fn upload(&self, bytes: Vec<u8>) -> TestResponse {
        let upload = request(Method::POST, "/api/uploads")
            .session(&self.anna)
            .header("Elea-Resource-Role", "photo")
            .header(header::CONTENT_LENGTH, bytes.len().to_string());
        self.app.send(upload.body("image/jpeg", bytes)).await
    }

    async fn count(&self, table: &'static str) -> i64 {
        self.app
            .store()
            .read(move |conn| {
                Ok::<_, Error>(conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0))?)
            })
            .await
            .expect("count")
    }

    fn nothing_was_written(&self) -> bool {
        std::fs::read_dir(self.nas.dir()).expect("the mount point").next().is_none()
    }

    async fn jobs(&self) -> String {
        self.app
            .query_text("SELECT coalesce(group_concat(kind || ' ' || state || ' ' || attempts), '') FROM jobs")
            .await
    }
}

/// The answer clients try again later.
fn is_unavailable(response: &TestResponse) -> bool {
    response.status == StatusCode::INSUFFICIENT_STORAGE
        && response.error() == "originals_unavailable"
        && response.headers.contains_key(header::RETRY_AFTER)
}

#[tokio::test]
async fn an_upload_is_refused_and_taken_once_they_are_back() {
    let house = House::new().await;
    let bytes = house.picture(2);
    house.nas.unmount();

    for _ in 0..2 {
        let refused = house.upload(bytes.clone()).await;
        assert!(is_unavailable(&refused), "{} {:?}", refused.status, refused.body);
    }
    assert_eq!((house.count("assets").await, house.count("blobs").await), (1, 1));
    assert!(house.nothing_was_written());

    house.nas.mount().await;
    assert_eq!(house.upload(bytes).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn an_upload_in_parts_goes_on_where_it_was() {
    let house = House::new().await;
    let bytes = house.picture(2);
    let (first, second) = bytes.split_at(bytes.len() / 2);
    let begin = |body: &[u8]| {
        request(Method::POST, "/api/uploads")
            .session(&house.anna)
            .header("Elea-Resource-Role", "photo")
            .header("Upload-Complete", "?0")
            .header("Upload-Length", bytes.len().to_string())
            .body("image/jpeg", body.to_vec())
    };
    let created = house.app.send(begin(first)).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let location = created.headers["location"].to_str().expect("a path").to_owned();
    let go_on = || {
        request(Method::PATCH, &location)
            .session(&house.anna)
            .header("Upload-Offset", first.len().to_string())
            .header("Upload-Complete", "?1")
            .body("application/partial-upload", second.to_vec())
    };
    house.nas.unmount();

    let refused = house.app.send(go_on()).await;
    assert!(is_unavailable(&refused), "{} {:?}", refused.status, refused.body);
    let another = house.app.send(begin(first)).await;
    assert!(is_unavailable(&another), "{} {:?}", another.status, another.body);
    assert_eq!(house.count("uploads").await, 1);
    assert!(house.nothing_was_written());

    house.nas.mount().await;
    let head = house.app.send(request(Method::HEAD, &location).session(&house.anna).empty()).await;
    assert_eq!(head.headers["upload-offset"], first.len().to_string());
    let done = house.app.send(go_on()).await;
    assert_eq!(done.status, StatusCode::CREATED, "{:?}", done.body);
}

#[tokio::test]
async fn nobody_is_told_that_an_original_is_stored_or_missing() {
    let house = House::new().await;
    let sha256 = Sha256::of(&house.bytes).to_string();
    let item = json!({ "localId": "L1", "role": "photo", "sha256": sha256 });
    let ask = async || {
        let check = house.post("/api/uploads/check", &json!({ "items": [item] })).await;
        (check, house.post("/api/uploads/confirm", &json!({ "sha256": [sha256] })).await)
    };
    house.nas.unmount();

    let (check, confirm) = ask().await;
    assert!(is_unavailable(&check), "{} {:?}", check.status, check.body);
    assert!(is_unavailable(&confirm), "{} {:?}", confirm.status, confirm.body);

    house.nas.mount().await;
    let (_, confirm) = ask().await;
    assert_eq!(confirm.json()["stored"], json!([sha256]));
}

#[tokio::test]
async fn previews_stay_and_originals_say_why_they_do_not_come() {
    let house = House::new().await;
    let original = house.original().await;
    let downloads = json!({ "assetIds": [house.photo] });
    let begun = house.post("/api/downloads", &downloads).await;
    let begun = format!("/api/downloads/{}", begun.json()["id"].as_str().expect("an id"));
    house.nas.unmount();

    for refused in [house.get(&original).await, house.post("/api/downloads", &downloads).await, house.get(&begun).await]
    {
        assert!(is_unavailable(&refused), "{} {:?}", refused.status, refused.body);
    }
    let preview = house.get(&format!("/api/assets/{}/preview", house.photo)).await;
    assert_eq!(preview.status, StatusCode::OK);

    house.nas.mount().await;
    assert_eq!(house.get(&original).await.body, house.bytes);
}

#[tokio::test]
async fn a_picture_that_is_not_made_yet_waits_with_its_job() {
    let house = House::new().await;
    let upload = house.upload(house.picture(2)).await;
    let asset = upload.json()["assetId"].as_str().expect("an id").to_owned();
    house.app.sql("DELETE FROM jobs", []).await;
    house.nas.unmount();
    house.app.state().storage().reach().visit().await.expect("nobody noticed");
    assert!(is_unavailable(&house.get(&house.original().await).await));

    let preview = house.get(&format!("/api/assets/{asset}/preview")).await;

    assert!(is_unavailable(&preview), "{} {:?}", preview.status, preview.body);
    assert_eq!(house.jobs().await, "derive queued 0");
}

#[tokio::test]
async fn jobs_wait_without_counting_as_failed_and_go_on_by_themselves() {
    let house = House::new().await;
    let upload = house.upload(house.picture(2)).await;
    let asset = upload.json()["assetId"].as_str().expect("an id").to_owned();
    house
        .app
        .sql("DELETE FROM jobs WHERE kind <> 'derive' OR payload NOT LIKE '%' || ?1 || '%'", [asset.clone()])
        .await;
    house.nas.unmount();
    let state = house.app.state().clone();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let runner = tokio::spawn(jobs::run(state, async move { stopped.await.unwrap_or(()) }));
    let derive = "SELECT coalesce((SELECT state || attempts FROM jobs WHERE kind = 'derive'), 'done')";

    until(|| !house.app.state().storage().reach().is_here()).await;
    let begun = Instant::now();
    // One that began before anybody noticed may still be ending.
    while house.app.query_text(derive).await != "queued0" {
        assert!(begun.elapsed() < Duration::from_secs(30), "{}", house.jobs().await);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(house.app.query_text(derive).await, "queued0");

    house.nas.mount().await;
    let begun = Instant::now();
    while house.app.query_text(derive).await != "done" {
        assert!(begun.elapsed() < Duration::from_secs(30), "{}", house.jobs().await);
        // The runner looks each minute, and a job that failed on the share waits a little.
        house.app.sql("UPDATE jobs SET run_after = 0 WHERE state = 'queued'", []).await;
        house.app.state().jobs_queued();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(house.get(&format!("/api/assets/{asset}/preview")).await.status, StatusCode::OK);
    stop.send(()).expect("stop");
    runner.await.expect("the runner");
}

#[tokio::test]
async fn no_job_takes_what_is_out_of_reach_for_lost() {
    let house = House::new().await;
    house.app.sql("UPDATE resources SET clip_pending = 1, clip_offset = NULL, clip_length = NULL", []).await;
    house.app.sql("INSERT INTO asset_traits_pending (asset_id) SELECT id FROM assets", []).await;
    house.app.sql("UPDATE resources SET camera_raw = 1", []).await;
    house.app.sql("INSERT INTO raw_redraws (asset_id, state) SELECT id, 'unknown' FROM assets", []).await;
    house.nas.unmount();

    for job in [
        Job::Scrub,
        Job::FindClips,
        Job::FindTraits,
        Job::FindRawsToRedraw,
        Job::RemoveFiles,
        Job::TidyImports,
        Job::CopySnapshots,
    ] {
        let waits = run_now(house.app.state(), job.clone()).await;
        // One that finds nothing to do does not need them.
        assert!(waits.as_ref().err().is_none_or(|error| is_away(&**error)), "{job:?}: {waits:?}");
    }
    assert!(run_now(house.app.state(), Job::Scrub).await.is_err());
    assert_eq!(house.count("blob_checks").await, 0);
    assert_eq!(house.count("asset_traits_pending").await, 1);
    assert_eq!(house.app.query_i64("SELECT count(*) FROM raw_redraws WHERE attempts = 0", []).await, 1);
    assert_eq!(house.app.query_i64("SELECT count(*) FROM resources WHERE clip_pending", []).await, 1);
    assert!(house.nothing_was_written());

    house.nas.mount().await;
    run_now(house.app.state(), Job::Scrub).await.expect("scrub");
    assert_eq!(house.app.query_text("SELECT coalesce(max(problem), 'none') FROM blob_checks").await, "none");
}

#[tokio::test]
async fn what_an_older_server_took_for_lost_is_looked_at_first() {
    let house = House::new().await;
    let lost = Sha256::of(&house.bytes);
    house
        .app
        .store()
        .write(move |tx| {
            Ok::<_, Error>(db::blob_checks::record(
                tx,
                lost,
                db::now() + DAY,
                Some(elea_protocol::OriginalProblem::Missing),
            )?)
        })
        .await
        .expect("a finding");

    run_now(house.app.state(), Job::Scrub).await.expect("scrub");

    let problems = house.app.store().read(|conn| Ok::<_, Error>(db::blob_checks::problem_count(conn)?)).await;
    assert_eq!(problems.expect("problems"), 0);
}

#[tokio::test]
async fn originals_are_deleted_only_on_the_right_share() {
    let house = House::new().await;
    let original = house.app.state().storage().original_path(Sha256::of(&house.bytes));
    house.app.sql("UPDATE assets SET trashed_at = 1, trashed_by = (SELECT id FROM users)", []).await;
    run_now(house.app.state(), Job::PurgeTrash).await.expect("purge");
    house.app.sql("UPDATE file_removals SET created_at = created_at - ?1", [DAY + 1]).await;
    house.nas.unmount();
    // A wrong share may hold the same photo.
    std::fs::create_dir_all(original.parent().expect("a directory")).expect("directory");
    std::fs::write(&original, "of somebody else").expect("an original");

    let waits = run_now(house.app.state(), Job::RemoveFiles).await;

    assert!(is_away(&*waits.expect_err("it is another share")));
    assert!(original.is_file());
    assert_eq!(house.count("file_removals").await, 1);

    std::fs::remove_dir_all(house.nas.dir().join("originals")).expect("the wrong share goes");
    house.nas.mount().await;
    run_now(house.app.state(), Job::RemoveFiles).await.expect("remove");
    assert!(!original.exists());
    assert_eq!(house.count("file_removals").await, 0);
}

#[tokio::test]
async fn a_share_that_does_not_answer_holds_up_only_what_needs_it() {
    let house = House::watched(NOTICED).await;
    let (original, preview) = (house.original().await, format!("/api/assets/{}/preview", house.photo));
    house.nas.hang();
    let begun = Instant::now();

    let (originals, previews) =
        tokio::join!(async { until(|| !house.app.state().storage().reach().is_here()).await }, async {
            for _ in 0..20 {
                assert_eq!(house.get(&preview).await.status, StatusCode::OK);
            }
            begun.elapsed()
        });
    let () = originals;
    assert!(previews < Duration::from_secs(5), "{previews:?}");
    let asked = Instant::now();
    assert!(is_unavailable(&house.get(&original).await));
    assert!(asked.elapsed() < NOTICED.patience, "nobody waits for it once it is known");

    house.nas.answer().await;
    assert_eq!(house.get(&original).await.body, house.bytes);
}

#[tokio::test]
async fn a_download_breaks_off_instead_of_waiting_for_ever() {
    let house = House::watched(NOTICED).await;
    let original = house.original().await;
    // More than the connection takes at once.
    let path = house.app.state().storage().original_path(Sha256::of(&house.bytes));
    let file = std::fs::File::options().write(true).open(path).expect("the original");
    file.set_len(64 << 20).expect("a large file");
    let response = house.app.open(request(Method::GET, &original).session(&house.anna).empty()).await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body: Body = response.into_body();
    body.frame().await.expect("bytes").expect("the first of them");
    house.nas.hang();
    until(|| !house.app.state().storage().reach().is_here()).await;

    let broken = async {
        loop {
            match body.frame().await {
                Some(Ok(_)) => {}
                Some(Err(_)) => return true,
                None => return false,
            }
        }
    };

    assert!(tokio::time::timeout(Duration::from_secs(20), broken).await.expect("it ends"), "it looks complete");
}

#[tokio::test]
async fn copies_to_pass_on_end_with_the_reason() {
    let house = House::new().await;
    house.nas.unmount();
    let ordered = house.post("/api/copies", &json!({ "assetIds": [house.photo] })).await;
    let id = ordered.json()["id"].as_str().expect("an id").to_owned();

    run_now(house.app.state(), Job::DrawCopy(DrawCopy { copy: id.parse().expect("an id") })).await.expect("the job");

    let progress = house.get(&format!("/api/copies/{id}")).await;
    assert!(is_unavailable(&progress), "{} {:?}", progress.status, progress.body);
}

#[tokio::test]
async fn an_export_ends_with_the_reason_or_does_not_begin() {
    let house = House::new().await;
    let library = house.app.query_text("SELECT library_id FROM assets").await;
    let order = json!({ "libraryId": library, "partBytes": 100_000_000 });
    let finished = async || {
        assert_eq!(house.post("/api/exports", &order).await.status, StatusCode::ACCEPTED);
        loop {
            let exports = house.get("/api/exports").await.json();
            if exports[0]["state"] != "preparing" {
                break exports;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let earlier = finished().await[0].take();
    assert_eq!((&earlier["state"], &earlier["missing"]), (&json!("ready"), &json!(0)));
    house.nas.unmount();

    // Nobody noticed yet.
    let exports = finished().await;
    assert_eq!((&exports[0]["state"], &exports[0]["error"]), (&json!("failed"), &json!("originals_unavailable")));
    assert_eq!(exports[1], earlier);
    assert_eq!(exports.as_array().map(Vec::len), Some(2));
    let refused = house.post("/api/exports", &order).await;
    assert!(is_unavailable(&refused), "{} {:?}", refused.status, refused.body);
}

#[tokio::test]
async fn a_video_whose_original_went_away_meanwhile_is_made_again() {
    let house = House::new().await;
    let video = house.app.upload(&house.anna, "video", &fixtures::heavy_video(house.dir.path(), "a.mp4")).await;
    let sha256 = house.app.query_text("SELECT blob_sha256 FROM resources WHERE kind = 'video'").await;
    let sha256 = sha256.parse::<Sha256>().expect("a hash");
    let derived = house.app.state().derived().clone();
    let transcode = || run_now(house.app.state(), Job::Transcode(Transcode { asset: video }));
    let unfinished = || std::fs::read_dir(derived.tmp_dir()).expect("a directory").flatten();

    let (waits, ()) = tokio::join!(transcode(), async {
        // ffmpeg has the original open by then, and reads it to its end.
        until(|| unfinished().any(|dir| dir.path().join("transcode.mp4").exists())).await;
        house.nas.unmount();
    });

    assert!(is_away(&*waits.expect_err("it may be only a part")));
    assert!(!derived.is_light_settled(video, sha256).await.expect("a look"));
    assert_eq!(unfinished().count(), 0);

    house.nas.mount().await;
    transcode().await.expect("transcode");
    assert!(derived.is_light_settled(video, sha256).await.expect("a look"));
    assert_eq!(unfinished().count(), 0);
}

#[tokio::test]
async fn admins_see_that_they_are_away() {
    let house = House::new().await;
    let away = async || house.get("/api/admin/storage").await.json()["originalsAway"].clone();
    assert_eq!(away().await, json!(false));
    house.nas.unmount();
    assert!(is_unavailable(&house.get(&house.original().await).await));

    assert_eq!(away().await, json!(true));

    house.nas.mount().await;
    assert_eq!(away().await, json!(false));
}

#[tokio::test]
async fn snapshots_are_copied_to_them_and_only_the_newest_stay() {
    let house = House::new().await;
    let (local, copies) = (snapshots::dir(&house.app.state().config().data_dir), house.nas.dir().join("snapshots"));
    let names = |dir: &std::path::Path| {
        let found = snapshots::list(dir).expect("snapshots");
        found.into_iter().map(|snapshot| snapshot.name).collect::<Vec<_>>()
    };
    // An admin's own copy, and one of those from before the disk was replaced.
    std::fs::create_dir_all(copies.join("@eaDir")).expect("a directory of the NAS");
    std::fs::write(copies.join("notes.txt"), "mine").expect("a file of the admin");
    std::fs::write(copies.join(".elea-half.tmp"), "half").expect("what a crash left");
    for day in 10..24 {
        std::fs::write(copies.join(format!("elea-202001{day}T030000Z.sqlite")), "old").expect("an old copy");
    }
    let made = snapshots::make(house.app.state()).await.expect("snapshot");
    assert_eq!(house.jobs().await.matches("copy_snapshots queued").count(), 1);

    run_now(house.app.state(), Job::CopySnapshots).await.expect("copy");
    run_now(house.app.state(), Job::CopySnapshots).await.expect("nothing to do");

    let found = names(&copies);
    assert_eq!((found.len(), found.first()), (snapshots::KEEP, Some(&made.name)));
    assert!(!copies.join("elea-20200110T030000Z.sqlite").exists());
    assert_eq!(
        std::fs::read(local.join(&made.name)).expect("the snapshot"),
        std::fs::read(copies.join(&made.name)).expect("its copy")
    );
    assert!(copies.join("notes.txt").is_file() && copies.join("@eaDir").is_dir());
    assert!(!copies.join(".elea-half.tmp").exists());

    house.nas.unmount();
    let second = snapshots::make(house.app.state()).await.expect("the snapshot itself needs no share");
    assert!(is_away(&*run_now(house.app.state(), Job::CopySnapshots).await.expect_err("away")));
    assert!(house.nothing_was_written());
    house.nas.mount().await;
    run_now(house.app.state(), Job::CopySnapshots).await.expect("copy");
    assert_eq!(names(&copies).first(), Some(&second.name));
}

#[tokio::test]
async fn admins_hear_of_snapshots_that_do_not_get_there() {
    let house = House::new().await;
    snapshots::make(house.app.state()).await.expect("snapshot");
    std::fs::remove_dir_all(house.nas.dir().join("snapshots")).expect("somebody deleted it");
    let level = async || {
        crate::alerts::refresh(house.app.state(), true, db::now()).await.expect("refresh");
        house.app.query_text("SELECT coalesce(max(kind || ' ' || level), 'none') FROM alerts").await
    };
    assert_eq!(level().await, "none");

    run_now(house.app.state(), Job::CopySnapshots).await.expect_err("nowhere to put it");
    house.app.sql("UPDATE jobs SET state = 'failed' WHERE kind = 'copy_snapshots'", []).await;

    assert_ne!(level().await, "none");
}

#[tokio::test]
async fn three_disks_are_told_apart() {
    // The first in memory, the others wherever the tests put their files.
    let Ok(memory) = tempfile::tempdir_in("/dev/shm") else { return };
    let share = memory.path().to_owned();
    let app = TestApp::with(move |config| config.originals_dir = Some(share));
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = fixtures::picture(dir.path(), "a.jpg", 1);
    app.upload(&anna, "photo", &file).await;

    let volumes = app.state().space().volumes().await;

    assert!(volumes[0].originals && !volumes[0].database && !volumes[0].derived, "{volumes:?}");
    assert!(volumes[1].database && !volumes[1].originals, "{volumes:?}");
    let sha256 = Sha256::of(&std::fs::read(file).expect("photo"));
    assert!(memory.path().join(app.state().storage().original_path(sha256)).is_file());
    run_now(app.state(), Job::Scrub).await.expect("scrub");
    assert_eq!(app.query_i64("SELECT count(*) FROM blob_checks WHERE verified_at IS NOT NULL", []).await, 1);
}
