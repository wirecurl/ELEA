//! Copies through the API, made by the job runner with the real media tools.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use elea_protocol::ResourceRole;
use serde_json::{Value, json};
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::api::commands::edit_tests::{applied, draw, set, turned};
use crate::api::commands::trim_tests::{GREEN, colours, cut, trim, video};
use crate::api::downloads::tests::unzip;
use crate::api::{move_to, shared_with};
use crate::jobs::{self, Derive, DrawCopy, Job, Transcode, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

/// Runs the jobs of a server until dropped.
pub(in crate::api) struct Running {
    _stop: oneshot::Sender<()>,
}

pub(in crate::api) fn run_jobs(app: &TestApp) -> Running {
    let (stop, stopped) = oneshot::channel::<()>();
    let state = app.state().clone();
    tokio::spawn(async move { jobs::run(state, async move { stopped.await.unwrap_or(()) }).await });
    Running { _stop: stop }
}

pub(super) async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

pub(super) async fn delete(app: &TestApp, session: &Session, id: &str) -> TestResponse {
    app.send(request(Method::DELETE, &format!("/api/copies/{id}")).session(session).empty()).await
}

pub(super) async fn order(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
    app.send(request(Method::POST, "/api/copies").session(session).json(body)).await
}

pub(in crate::api) async fn ordered(app: &TestApp, session: &Session, body: &Value) -> String {
    let response = order(app, session, body).await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    response.json()["id"].as_str().expect("an id").to_owned()
}

/// How far the copies are once none is left to make.
pub(super) async fn done(app: &TestApp, session: &Session, id: &str) -> Value {
    for _ in 0..6000 {
        let progress = get(app, session, &format!("/api/copies/{id}")).await;
        assert_eq!(progress.status, StatusCode::OK, "{:?}", progress.body);
        let progress = progress.json();
        let count = |list: &str| progress[list].as_array().map_or(0, Vec::len) as u64;
        let failed = count("failed") + count("failedVersions");
        if progress["made"].as_u64().expect("a number") + failed == progress["total"] {
            return progress;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the copies are never done");
}

/// The next step of the order alone, without a runner.
pub(in crate::api) async fn step(app: &TestApp, id: &str) {
    run_now(app.state(), Job::DrawCopy(DrawCopy { copy: id.parse().expect("an id") })).await.expect("it ran");
}

pub(super) fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

pub(super) fn not_found(code: &str) -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, code.to_owned())
}

/// The size of a copy that is a picture.
fn size(bytes: &[u8]) -> (u32, u32) {
    let picture = image::load_from_memory(bytes).expect("a picture");
    (picture.width(), picture.height())
}

/// What lies in the directory of copies.
pub(super) fn stored(app: &TestApp) -> Vec<PathBuf> {
    let read = |dir: &Path| {
        std::fs::read_dir(dir).expect("a directory").map(|entry| entry.expect("an entry").path()).collect::<Vec<_>>()
    };
    read(&app.state().derived().copies_dir())
}

async fn photo(app: &TestApp, session: &Session, name: &str, seed: u32) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let photo = fixtures::picture(dir.path(), "a.jpg", seed);
    app.ingest(&session.id, &photo, ResourceRole::Photo, name).await
}

#[tokio::test]
async fn copies_come_as_an_archive_and_one_by_one_in_the_size_that_was_asked_for() {
    let app = TestApp::new();
    let _running = run_jobs(&app);
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let large = dir.path().join("large.jpg");
    image::RgbImage::from_pixel(5000, 2500, image::Rgb([90, 120, 60])).save(&large).expect("saved");
    let large = app.ingest(&anna.id, &large, ResourceRole::Photo, "IMG_1.JPG").await;
    let small = photo(&app, &anna, "img_1.JPG", 1).await;

    for (side, names, large_size) in [
        (json!(2048), ["IMG_1-2048.jpg", "img_1-2048 (2).jpg"], (2048, 1024)),
        (json!(4096), ["IMG_1-4096.jpg", "img_1-4096 (2).jpg"], (4096, 2048)),
        (Value::Null, ["IMG_1.jpg", "img_1 (2).jpg"], (5000, 2500)),
    ] {
        let body = json!({ "assetIds": [large, small, large], "longestSide": side });
        let id = ordered(&app, &anna, &body).await;
        assert_eq!(done(&app, &anna, &id).await, json!({ "total": 2, "made": 2, "failed": [] }));

        let archive = get(&app, &anna, &format!("/api/copies/{id}/archive")).await;
        assert_eq!(archive.headers[header::CONTENT_TYPE], "application/zip");
        assert_eq!(archive.headers[header::CACHE_CONTROL], "no-store");
        let files = unzip(&archive.body);
        assert_eq!(files.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), names);
        assert_eq!((size(&files[0].1), size(&files[1].1)), (large_size, (320, 240)), "a small photo stays small");

        let one = get(&app, &anna, &format!("/api/copies/{id}/files/{small}")).await;
        assert_eq!(one.body, files[1].1);
        assert_eq!(one.headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(one.headers[header::CACHE_CONTROL], "no-store");
        let disposition = one.headers[header::CONTENT_DISPOSITION].to_str().expect("text");
        assert!(disposition.contains(names[1]), "{disposition}");
        assert_eq!(delete(&app, &anna, &id).await.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(stored(&app), [""; 0].map(PathBuf::from));
}

#[tokio::test]
async fn what_cannot_be_made_is_refused() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (own, other) = (photo(&app, &anna, "a.jpg", 0).await, photo(&app, &ben, "b.jpg", 1).await);
    let invalid = (StatusCode::BAD_REQUEST, "invalid_request".to_owned());
    let many: Vec<_> = (0..501).map(|_| Uuid::now_v7()).collect();
    for body in [
        json!({ "assetIds": [] }),
        json!({ "assetIds": many }),
        json!({ "assetIds": [own], "longestSide": 2047 }),
        json!({ "assetIds": [own], "text": " " }),
        json!({ "assetIds": [own], "text": "a".repeat(81) }),
        json!({ "assetIds": [own], "quality": 100 }),
    ] {
        assert_eq!(error(&order(&app, &anna, &body).await), invalid, "{body}");
    }
    for text in ["Anna\u{1f600}", "Anna\nMüller", "Anna\u{7}", "Anna\u{202e}", "安娜"] {
        let refused = order(&app, &anna, &json!({ "assetIds": [own], "text": text })).await;
        assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "text_not_drawable".to_owned()), "{text:?}");
    }
    for keep in [false, true] {
        let body = json!({ "assetIds": [own, other], "keepPlace": keep });
        let refused = order(&app, &anna, &body).await;
        assert_eq!(error(&refused), not_found("asset_not_found"));
        assert_eq!(refused.json()["assetIds"], json!([other]));
    }
    let signed_out = app.send(request(Method::POST, "/api/copies").json(&json!({ "assetIds": [own] }))).await;
    assert_eq!(signed_out.status, StatusCode::UNAUTHORIZED);

    let body = json!({ "assetIds": [own], "text": "a".repeat(80) });
    for _ in 0..4 {
        ordered(&app, &anna, &body).await;
    }
    let refused = order(&app, &anna, &body).await;
    assert_eq!(error(&refused), (StatusCode::TOO_MANY_REQUESTS, "too_many_copies".to_owned()));
    assert_eq!(stored(&app).len(), 4, "one that is refused leaves nothing");
    free.store(1 << 30, Ordering::SeqCst);
    let refused = order(&app, &ben, &json!({ "assetIds": [other] })).await;
    assert_eq!(error(&refused), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()));
}

#[tokio::test]
async fn copies_are_there_for_nobody_but_who_ordered_them() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", true).await);
    let asset = photo(&app, &anna, "a.jpg", 0).await;
    let id = ordered(&app, &anna, &json!({ "assetIds": [asset] })).await;
    let file = format!("{id}/files/{asset}");
    let archive = format!("{id}/archive");
    for path in [&file, &archive] {
        assert_eq!(error(&get(&app, &anna, &format!("/api/copies/{path}")).await), not_found("not_ready"));
    }
    step(&app, &id).await;

    for path in [&id, &file, &archive] {
        let uri = format!("/api/copies/{path}");
        assert_eq!(error(&get(&app, &ben, &uri).await), not_found("copy_not_found"), "{path}");
        assert_eq!(app.send(request(Method::GET, &uri).empty()).await.status, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(get(&app, &anna, &uri).await.status, StatusCode::OK, "{path}");
    }
    assert_eq!(error(&delete(&app, &ben, &id).await), not_found("copy_not_found"));
    assert_eq!(delete(&app, &anna, &id).await.status, StatusCode::NO_CONTENT);
    assert_eq!(error(&get(&app, &anna, &format!("/api/copies/{file}")).await), not_found("copy_not_found"));
    // Nothing goes wrong when its job runs once more.
    step(&app, &id).await;
}

#[tokio::test]
async fn a_photo_hidden_meanwhile_is_not_copied_and_its_copy_not_handed_out() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [early, late, kept] = [
        photo(&app, &anna, "a.jpg", 0).await,
        photo(&app, &anna, "b.jpg", 1).await,
        photo(&app, &anna, "c.jpg", 2).await,
    ];
    let hide = async |asset: Uuid| applied(&app, &anna, &json!({ "type": "hide", "assetIds": [asset] })).await;
    let id = ordered(&app, &anna, &json!({ "assetIds": [early, late, kept], "keepPlace": true })).await;

    hide(early).await;
    for _ in 0..3 {
        step(&app, &id).await;
    }
    hide(late).await;

    assert_eq!(done(&app, &anna, &id).await, json!({ "total": 3, "made": 1, "failed": [early, late] }));
    let files = unzip(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await.body);
    assert_eq!(files.into_iter().map(|(name, _)| name).collect::<Vec<_>>(), ["c.jpg"]);
    for asset in [early, late] {
        let gone = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}")).await;
        assert_eq!(error(&gone), not_found("asset_not_found"));
    }
    hide(kept).await;
    assert_eq!(error(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await), not_found("copy_not_found"));
}

#[tokio::test]
async fn what_the_user_no_longer_sees_is_missing_and_never_named() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let [lost, made, damaged, purged] = [
        photo(&app, &ben, "lost.jpg", 0).await,
        photo(&app, &ben, "made.jpg", 1).await,
        photo(&app, &ben, "damaged.jpg", 2).await,
        photo(&app, &ben, "purged.jpg", 3).await,
    ];
    let own = photo(&app, &anna, "own.jpg", 4).await;
    assert_eq!(move_to(&app, &ben, &[lost, made, damaged, purged], "shared").await.status, StatusCode::NO_CONTENT);
    let id = ordered(&app, &anna, &json!({ "assetIds": [lost, made, damaged, purged, own] })).await;
    app.sql(
        "UPDATE resources SET metadata = 'broken' WHERE original_filename IN ('lost.jpg', 'damaged.jpg', 'purged.jpg')",
        [],
    )
    .await;
    for _ in 0..5 {
        step(&app, &id).await;
    }
    let named = async || {
        let progress = done(&app, &anna, &id).await;
        let there = progress["stillThere"].as_array().into_iter().flatten().map(|asset| asset["name"].clone());
        (progress["made"].clone(), progress["failed"].clone(), there.collect::<Vec<_>>())
    };
    let all = ["lost.jpg", "damaged.jpg", "purged.jpg"].map(|name| json!(name)).to_vec();
    assert_eq!(named().await, (json!(2), json!([lost, damaged, purged]), all));

    assert_eq!(move_to(&app, &ben, &[lost, made], "personal").await.status, StatusCode::NO_CONTENT);
    applied(&app, &ben, &json!({ "type": "trash", "assetIds": [purged] })).await;
    applied(&app, &ben, &json!({ "type": "deletePermanently", "assetIds": [purged] })).await;

    assert_eq!(named().await, (json!(1), json!([lost, damaged, purged, made]), vec![json!("damaged.jpg")]));
}

#[tokio::test]
async fn a_photo_edited_meanwhile_is_copied_as_edited() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg", 0).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    let ids = [
        ordered(&app, &anna, &json!({ "assetIds": [asset], "longestSide": 2048 })).await,
        ordered(&app, &anna, &json!({ "assetIds": [asset] })).await,
    ];
    applied(&app, &anna, &set(asset, &turned(1))).await;

    for id in &ids {
        // The edit is not drawn yet, so there is nothing to copy but what must not go out.
        step(&app, id).await;
        let waits = get(&app, &anna, &format!("/api/copies/{id}")).await.json();
        assert_eq!(waits, json!({ "total": 1, "made": 0, "failed": [] }));
    }
    draw(&app, asset).await;
    for id in &ids {
        step(&app, id).await;
        let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}")).await;
        assert_eq!(size(&copy.body), (240, 320));
    }

    let id = ordered(&app, &anna, &json!({ "assetIds": [asset] })).await;
    applied(&app, &anna, &set(asset, &turned(2))).await;
    app.sql("UPDATE edits SET state = 'failed'", []).await;
    step(&app, &id).await;
    assert_eq!(done(&app, &anna, &id).await["failed"], json!([asset]), "nor when it cannot be drawn");
}

#[tokio::test]
async fn a_damaged_photo_holds_up_no_other_and_never_goes_out_as_it_is() {
    let app = TestApp::new();
    let _running = run_jobs(&app);
    let anna = app.sign_up("anna", false).await;
    let (damaged, good) = (photo(&app, &anna, "a.jpg", 0).await, photo(&app, &anna, "b.jpg", 1).await);
    let sha256 = app.query_text("SELECT blob_sha256 FROM resources WHERE original_filename = 'a.jpg'").await;
    let path = app.state().storage().original_path(sha256.parse().expect("a hash"));
    let bytes = std::fs::read(&path).expect("the original");
    #[expect(clippy::permissions_set_readonly_false, reason = "a file of the test")]
    {
        let mut permissions = path.metadata().expect("there").permissions();
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).expect("changed");
    }
    std::fs::write(&path, &bytes[..bytes.len() / 2]).expect("damaged");

    let id = ordered(&app, &anna, &json!({ "assetIds": [damaged, good] })).await;

    let progress = |trashed: bool| {
        let named = json!({ "id": damaged, "name": "a.jpg", "trashed": trashed });
        json!({ "total": 2, "made": 1, "failed": [damaged], "stillThere": [named] })
    };
    assert_eq!(done(&app, &anna, &id).await, progress(false));
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [damaged, good] })).await;
    assert_eq!(done(&app, &anna, &id).await, progress(true), "the trash holds up no copy, and is told");
    let gone = get(&app, &anna, &format!("/api/copies/{id}/files/{damaged}")).await;
    assert_eq!(error(&gone), not_found("asset_not_found"));
    assert_eq!(unzip(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await.body).len(), 1);
}

#[tokio::test]
async fn light_and_recorded_videos_stand_in_for_each_other() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let heavy = fixtures::heavy_video(dir.path(), "a.mp4");
    let odd = dir.path().join("b.mp4");
    let args = ["-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25", "-t", "2", "-c:v", "mpeg4"];
    assert!(Command::new("ffmpeg").args(args).arg(&odd).status().expect("ffmpeg runs").success());
    let heavy = app.ingest(&anna.id, &heavy, ResourceRole::Video, "a.mp4").await;
    let odd = app.ingest(&anna.id, &odd, ResourceRole::Video, "b.mp4").await;
    let names = async |body: Value| {
        let id = ordered(&app, &anna, &body).await;
        for _ in 0..4 {
            step(&app, &id).await;
        }
        let progress = get(&app, &anna, &format!("/api/copies/{id}")).await.json();
        let archive = get(&app, &anna, &format!("/api/copies/{id}/archive")).await;
        delete(&app, &anna, &id).await;
        if archive.status != StatusCode::OK {
            return (progress["failed"].clone(), vec![archive.error()]);
        }
        (progress["failed"].clone(), unzip(&archive.body).into_iter().map(|(name, _)| name).collect::<Vec<_>>())
    };
    let small = json!({ "assetIds": [heavy, odd], "longestSide": 2048 });
    let full = json!({ "assetIds": [heavy, odd] });
    assert_eq!(names(small.clone()).await, (json!([]), vec!["not_ready".to_owned()]), "none is made yet");

    app.sql("UPDATE jobs SET attempts = 1 WHERE kind = 'transcode'", []).await;
    assert_eq!(names(small.clone()).await, (json!([odd]), vec!["a.mp4".to_owned()]), "nor can be");
    assert_eq!(names(full.clone()).await, (json!([odd]), vec!["a.mp4".to_owned()]));

    for asset in [heavy, odd] {
        run_now(app.state(), Job::Transcode(Transcode { asset })).await.expect("made");
    }
    assert_eq!(names(small).await, (json!([]), vec!["a-light.mp4".to_owned(), "b-light.mp4".to_owned()]));
    assert_eq!(names(full).await, (json!([]), vec!["a.mp4".to_owned(), "b-light.mp4".to_owned()]));
}

#[tokio::test]
async fn a_video_trimmed_just_before_comes_as_it_was_recorded() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    let id = ordered(&app, &anna, &json!({ "assetIds": [asset] })).await;
    step(&app, &id).await;
    assert_eq!(get(&app, &anna, &format!("/api/copies/{id}")).await.json()["made"], 0, "its part is not made yet");
    cut(&app, asset).await;
    step(&app, &id).await;

    let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}")).await;
    assert_eq!(colours(&copy.body), ["green"], "not even an edit list hides the rest");
    let name = copy.headers[header::CONTENT_DISPOSITION].to_str().expect("text");
    assert!(!name.contains("-light"), "{name}");
}

#[tokio::test]
async fn copies_end_and_their_files_go_when_the_space_runs_short() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let assets = [photo(&app, &anna, "a.jpg", 0).await, photo(&app, &anna, "b.jpg", 1).await];
    let id = ordered(&app, &anna, &json!({ "assetIds": assets })).await;
    step(&app, &id).await;
    assert_eq!(stored(&app).len(), 1);

    free.store(4 << 30, Ordering::SeqCst);
    step(&app, &id).await;

    for path in [id.clone(), format!("{id}/archive"), format!("{id}/files/{}", assets[0])] {
        let ended = get(&app, &anna, &format!("/api/copies/{path}")).await;
        assert_eq!(error(&ended), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()));
    }
    assert_eq!(stored(&app).len(), 0);
    assert_eq!(delete(&app, &anna, &id).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn copies_that_are_cancelled_stop_the_work_on_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    // It takes long enough to draw to be cancelled on the way.
    let large = dir.path().join("large.jpg");
    image::RgbImage::from_fn(6000, 4000, |x, y| image::Rgb([x, y, x * y].map(|value| value.to_le_bytes()[0])))
        .save(&large)
        .expect("saved");
    let asset = app.ingest(&anna.id, &large, ResourceRole::Photo, "a.jpg").await;
    let id = ordered(&app, &anna, &json!({ "assetIds": [asset] })).await;
    let job = {
        let (state, copy) = (app.state().clone(), id.parse().expect("an id"));
        tokio::spawn(async move { run_now(&state, Job::DrawCopy(DrawCopy { copy })).await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!job.is_finished(), "it is at work");

    assert_eq!(delete(&app, &anna, &id).await.status, StatusCode::NO_CONTENT);

    let ended = tokio::time::timeout(Duration::from_millis(500), job).await.expect("at once");
    ended.expect("no panic").expect("and that is no failure");
    assert_eq!(stored(&app).len(), 0);
}

#[tokio::test]
async fn two_people_get_their_own_copies_at_once() {
    let app = TestApp::new();
    let _running = run_jobs(&app);
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let mut orders = Vec::new();
    for (session, seed) in [(&anna, 0), (&ben, 10)] {
        let mut assets = Vec::new();
        for index in 0..4 {
            assets.push(photo(&app, session, &format!("{seed}-{index}.jpg"), seed + index).await);
        }
        let body = json!({ "assetIds": assets, "longestSide": 2048, "text": session.id });
        orders.push((session, seed, ordered(&app, session, &body).await));
    }
    for (session, seed, id) in orders {
        assert_eq!(done(&app, session, &id).await["made"], 4);
        let files = unzip(&get(&app, session, &format!("/api/copies/{id}/archive")).await.body);
        let expected: Vec<_> = (0..4).map(|index| format!("{seed}-{index}-2048.jpg")).collect();
        let mut names: Vec<_> = files.into_iter().map(|(name, _)| name).collect();
        names.sort();
        assert_eq!(names, expected);
    }
}
