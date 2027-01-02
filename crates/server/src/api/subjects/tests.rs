//! Finding the subjects of photos: who may, that it is done once, and what everybody hears when it does not work.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use elea_protocol::SubjectKind;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::album;
use crate::api::album_members::tests::share;
use crate::api::assets::tests::move_to;
use crate::api::{command, shared_with};
use crate::derived::Rendition;
use crate::jobs::{Derive, Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

const MAPS: &str = "SELECT count(*) FROM subject_maps";

/// A black photo with a white square, which is a subject to the tiny model, from `left` on.
fn square(dir: &Path, name: &str, left: u32) -> std::path::PathBuf {
    let path = dir.join(name);
    let mut photo = image::RgbImage::new(600, 400);
    for (x, y) in (0..200 * 200).map(|index| (left + index % 200, 100 + index / 200)) {
        photo.put_pixel(x, y, image::Rgb([255; 3]));
    }
    photo.save(&path).expect("saved");
    path
}

/// A photo in the library of `session` with its preview.
async fn photo(app: &TestApp, session: &Session, file: &Path) -> Uuid {
    let asset = app.upload(session, "photo", file).await;
    derive(app, asset).await;
    asset
}

async fn derive(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
}

async fn find(app: &TestApp, session: &Session, asset: Uuid) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/assets/{asset}/subject")).session(session).empty()).await
}

async fn found(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let response = find(app, session, asset).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.json()["map"].clone()
}

async fn find_sky(app: &TestApp, session: &Session, asset: Uuid) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/assets/{asset}/subject?kind=sky")).session(session).empty()).await
}

/// A photo with a white square, which is a subject to the tiny models, below a blue sky.
fn outside(dir: &Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let colour = |x: u32, y: u32| match (x, y) {
        (_, 0..150) => [0, 0, 255],
        (200..400, 180..380) => [255; 3],
        _ => [0; 3],
    };
    image::RgbImage::from_fn(600, 400, |x, y| image::Rgb(colour(x, y))).save(&path).expect("saved");
    path
}

async fn find_persons(app: &TestApp, session: &Session, asset: Uuid) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/assets/{asset}/persons")).session(session).empty()).await
}

async fn persons(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Value> {
    let response = find_persons(app, session, asset).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.json()["persons"].as_array().expect("persons").clone()
}

/// A photo of two persons to the tiny model, the one on the right surer and larger.
fn couple(dir: &Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    let colour = |x: u32, y: u32| match (x, y) {
        (60..180, 100..400) => [255, 0, 255],
        (300..540, 40..400) => [255, 0, 0],
        _ => [0; 3],
    };
    image::RgbImage::from_fn(600, 400, |x, y| image::Rgb(colour(x, y))).save(&path).expect("saved");
    path
}

async fn map(app: &TestApp, session: &Session, asset: Uuid, map: &Value) -> TestResponse {
    let uri = format!("/api/assets/{asset}/subject/{}", map.as_str().expect("a map"));
    app.send(request(Method::GET, &uri).session(session).empty()).await
}

fn outcome(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn expected(status: StatusCode, code: &str) -> (StatusCode, String) {
    (status, code.to_owned())
}

/// Has `elea-ml` stand still, go on or end. It runs once somebody asked it something.
fn signal(app: &TestApp, signal: &str) {
    let pid = app.state().subjects().worker_pid().expect("elea-ml runs").to_string();
    assert!(Command::new("kill").args([signal, &pid]).status().expect("kill").success());
}

/// Waits until `count` photos wait for their subject.
async fn waiting(app: &TestApp, count: usize) {
    let reached = async {
        while app.state().subjects().waiting() != count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), reached).await.expect("so many wait");
}

/// Waits for what was asked until `count` photos wait, and then not any more.
async fn give_up_at(app: &TestApp, count: usize, asked: impl Future<Output = TestResponse>) {
    tokio::select! {
        response = asked => panic!("answered: {:?}", outcome(&response)),
        () = waiting(app, count) => {}
    }
}

/// The same until it is looked at.
async fn give_up_running(app: &TestApp, asked: impl Future<Output = TestResponse>) {
    let begun = async {
        while !app.state().subjects().is_busy() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        response = asked => panic!("answered: {:?}", outcome(&response)),
        () = begun => {}
    }
}

#[tokio::test]
async fn a_subject_is_looked_for_once_and_its_map_never_changes() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let with = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    let without = photo(&app, &anna, &fixtures::colour(dir.path(), "b.jpg", "black")).await;

    let first = found(&app, &anna, with).await;
    assert_eq!(found(&app, &anna, without).await, Value::Null);

    let picture = map(&app, &anna, with, &first).await;
    assert_eq!(
        (picture.status, &picture.headers[header::CONTENT_TYPE]),
        (StatusCode::OK, &"image/png".parse().unwrap())
    );
    assert_eq!(picture.headers[header::CACHE_CONTROL], "private, max-age=31536000, immutable");
    assert_eq!(picture.body[16..26], [0, 0, 2, 0, 0, 0, 1, 85, 8, 0], "512 x 341 in 8-bit grey");
    assert_eq!(first, json!(crate::storage::Sha256::of(&picture.body).to_string()));
    assert_eq!(outcome(&map(&app, &anna, without, &first).await), expected(StatusCode::NOT_FOUND, "map_not_found"));

    // Without the model only what is remembered is left.
    std::fs::remove_dir_all(app.state().derived().models_dir()).expect("removed");
    app.state().subjects().finder(SubjectKind::Subject).check().expect("checked");
    assert_eq!(found(&app, &anna, with).await, first);
    assert_eq!(found(&app, &anna, without).await, Value::Null, "that there is none is remembered as well");
    let new = photo(&app, &anna, &square(dir.path(), "c.jpg", 300)).await;
    assert_eq!(outcome(&find(&app, &anna, new).await), expected(StatusCode::CONFLICT, "model_not_ready"));

    app.sql("UPDATE settings SET subjects_enabled = 0", []).await;
    assert_eq!(outcome(&find(&app, &anna, with).await), expected(StatusCode::CONFLICT, "subjects_disabled"));
    assert_eq!(map(&app, &anna, with, &first).await.status, StatusCode::OK, "edits go on to need it");
}

#[tokio::test]
async fn a_raw_that_is_drawn_anew_is_looked_at_again_and_keeps_its_first_map() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    // As an older server drew it.
    let asset = app.upload(&anna, "photo", &fixtures::square_raw(dir.path(), "a.dng")).await;
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    derive(&app, asset).await;
    let preview = app.state().derived().path(asset, Rendition::Preview);
    let source = "SELECT source_sha256 FROM subject_findings";
    let hash = || crate::storage::Sha256::of(&std::fs::read(&preview).expect("a preview")).to_string();

    let first = found(&app, &anna, asset).await;
    assert!(first.is_string(), "the square");
    let before = hash();
    assert_eq!(app.query_text(source).await, before);
    derive(&app, asset).await;
    assert_eq!((hash(), found(&app, &anna, asset).await), (before.clone(), first.clone()), "the same picture again");

    // The server learned to develop it better, and the original is the same file.
    app.sql("INSERT INTO raw_redraws (asset_id, state) VALUES (?1, 'due')", [asset.to_string()]).await;
    derive(&app, asset).await;
    assert_ne!(hash(), before, "another picture");
    let second = found(&app, &anna, asset).await;

    assert!(second.is_string() && second != first, "{second}");
    assert_eq!(app.query_text(source).await, hash());
    assert_eq!(map(&app, &anna, asset, &first).await.status, StatusCode::OK, "an edit may name it");
}

#[tokio::test]
async fn only_who_may_edit_a_photo_has_its_subject_looked_for() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let carl = app.sign_up("carl", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    let summer = album(&app, &anna, &[asset]).await;
    share(&app, &anna, summer, &carl, "viewer").await;
    let known = found(&app, &anna, asset).await;
    let check = async |step: &str, seen: [bool; 3]| {
        for (user, seen) in [&anna, &ben, &carl].into_iter().zip(seen) {
            for response in [find(&app, user, asset).await, map(&app, user, asset, &known).await] {
                if seen {
                    assert_eq!(response.status, StatusCode::OK, "{step}");
                } else {
                    assert_eq!(outcome(&response), expected(StatusCode::NOT_FOUND, "asset_not_found"), "{step}");
                }
            }
        }
    };
    check("in Anna's own library", [true, false, false]).await;
    assert_eq!(move_to(&app, &anna, &[asset], "shared").await.status, StatusCode::NO_CONTENT);
    check("in the shared library", [true, true, false]).await;
    assert_eq!(command(&app, &ben, &json!({ "type": "hide", "assetIds": [asset] })).await.status, StatusCode::OK);
    check("hidden by Ben", [true, false, false]).await;

    assert_eq!(command(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await.status, StatusCode::OK);
    assert_eq!(outcome(&find(&app, &anna, asset).await), expected(StatusCode::CONFLICT, "asset_trashed"));
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    assert_eq!(outcome(&find(&app, &anna, video).await), expected(StatusCode::CONFLICT, "not_a_photo"));
    let nobody = request(Method::POST, &format!("/api/assets/{asset}/subject")).empty();
    assert_eq!(app.send(nobody).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_photo_without_a_preview_gets_one_first() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    std::fs::remove_file(app.state().derived().path(asset, Rendition::Preview)).expect("removed");
    app.sql("DELETE FROM jobs", []).await;

    assert_eq!(outcome(&find(&app, &anna, asset).await), expected(StatusCode::NOT_FOUND, "not_ready"));
    assert_eq!(app.query_text("SELECT kind FROM jobs").await, "derive");
    derive(&app, asset).await;
    assert!(found(&app, &anna, asset).await.is_string());
}

#[tokio::test]
async fn who_asks_again_hangs_on_and_who_gives_up_has_it_found_all_the_same() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut photos = Vec::new();
    for (at, name) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"].into_iter().enumerate() {
        photos.push(photo(&app, &anna, &square(dir.path(), name, 20 + 80 * u32::try_from(at).expect("few"))).await);
    }
    assert_eq!(move_to(&app, &anna, &photos, "shared").await.status, StatusCode::NO_CONTENT);
    found(&app, &anna, photos[4]).await;
    signal(&app, "-STOP");

    // Gives up while it runs, as a proxy does after a minute.
    give_up_running(&app, find(&app, &anna, photos[0])).await;
    assert_eq!(app.state().subjects().waiting(), 1);
    let others = async {
        waiting(&app, 3).await;
        assert_eq!(app.query_i64(MAPS, []).await, 1, "nothing is found while it stands still");
        let too_many = expected(StatusCode::TOO_MANY_REQUESTS, "too_many_subjects");
        assert_eq!(outcome(&find(&app, &anna, photos[3]).await), too_many);
        let again = tokio::time::timeout(Duration::from_millis(100), find(&app, &anna, photos[0])).await;
        assert!(again.is_err(), "one that waits already is not one more");
        // What Anna asks for is not Ben's.
        give_up_at(&app, 4, find(&app, &ben, photos[3])).await;
        signal(&app, "-CONT");
    };
    let (again, joined, second, third, ()) = tokio::join!(
        found(&app, &anna, photos[0]),
        found(&app, &ben, photos[0]),
        found(&app, &anna, photos[1]),
        found(&app, &anna, photos[2]),
        others,
    );
    assert!(again.is_string() && again == joined && second.is_string() && third.is_string());
    waiting(&app, 0).await;
    assert_eq!(app.query_i64(MAPS, []).await, 4, "but what Ben gave up before its turn");
}

#[tokio::test]
async fn a_photo_that_nobody_waits_for_any_more_before_its_turn_gives_its_place_to_others() {
    let app = TestApp::new();
    app.turn_sky_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut photos = Vec::new();
    for (at, name) in ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].into_iter().enumerate() {
        photos.push(photo(&app, &anna, &square(dir.path(), name, 20 + 80 * u32::try_from(at).expect("few"))).await);
    }
    found(&app, &anna, photos[3]).await;
    signal(&app, "-STOP");

    give_up_running(&app, find(&app, &anna, photos[0])).await;
    // More than a user may have wait, one after the other.
    for asset in [photos[1], photos[2], photos[1], photos[2]] {
        give_up_at(&app, 2, find(&app, &anna, asset)).await;
        waiting(&app, 1).await;
        give_up_at(&app, 2, find_sky(&app, &anna, asset)).await;
        waiting(&app, 1).await;
        give_up_at(&app, 2, find_persons(&app, &anna, asset)).await;
        waiting(&app, 1).await;
    }

    // What runs goes on, and who asks again for what was given up has it looked for.
    let again = async {
        waiting(&app, 2).await;
        signal(&app, "-CONT");
    };
    let (second, ()) = tokio::join!(found(&app, &anna, photos[1]), again);
    assert!(second.is_string());
    waiting(&app, 0).await;
    assert_eq!(app.query_i64(MAPS, []).await, 3, "of the first as well, and nothing of the third");
}

#[tokio::test]
async fn memory_that_runs_out_is_told_and_costs_the_photos_being_indexed_no_attempt() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    app.install_models();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let known = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    let asset = photo(&app, &anna, &square(dir.path(), "b.jpg", 300)).await;
    found(&app, &anna, known).await;
    signal(&app, "-STOP");

    let kill = async {
        waiting(&app, 1).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        signal(&app, "-KILL");
    };
    let thumbnail = app.state().derived().path(known, Rendition::Thumbnail);
    let (response, text, embedded, ()) = tokio::join!(
        find(&app, &anna, asset),
        app.state().search().embed_text("red"),
        app.state().search().embed_image(thumbnail),
        kill,
    );

    assert_eq!(outcome(&response), expected(StatusCode::SERVICE_UNAVAILABLE, "not_enough_memory"));
    assert_eq!(text.expect("asked once more").len(), 8, "a search does not notice");
    assert!(matches!(embedded, Err(crate::ml::Failure::Interrupted(_))), "{embedded:?}");
    assert!(found(&app, &anna, asset).await.is_string(), "at once, without a pause");
}

#[tokio::test]
async fn a_damaged_model_is_downloaded_again() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    app.sql("DELETE FROM jobs", []).await;
    let file = app.state().derived().models_dir().join("subject.onnx");
    let mut model = std::fs::read(&file).expect("the model");
    model[10] ^= 1;
    std::fs::write(&file, model).expect("damaged");

    assert_eq!(outcome(&find(&app, &anna, asset).await), expected(StatusCode::CONFLICT, "model_not_ready"));
    assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_subject_model");
    assert!(!app.state().subjects().finder(SubjectKind::Subject).ready());
    app.turn_subjects_on().await;
    assert!(found(&app, &anna, asset).await.is_string());
}

#[tokio::test]
async fn an_unreadable_preview_and_a_photo_that_goes_meanwhile_fail_only_their_request() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let broken = photo(&app, &anna, &square(dir.path(), "a.jpg", 100)).await;
    let gone = photo(&app, &anna, &square(dir.path(), "b.jpg", 300)).await;
    std::fs::write(app.state().derived().path(broken, Rendition::Preview), b"no JPEG").expect("written");
    let failed = expected(StatusCode::SERVICE_UNAVAILABLE, "subject_failed");
    assert_eq!(outcome(&find(&app, &anna, broken).await), failed);

    signal(&app, "-STOP");
    let purge = async {
        waiting(&app, 1).await;
        let trash = json!({ "type": "trash", "assetIds": [gone] });
        assert_eq!(command(&app, &anna, &trash).await.status, StatusCode::OK);
        app.sql("UPDATE assets SET trashed_at = 1 WHERE id = ?1", [gone.to_string()]).await;
        run_now(app.state(), Job::PurgeTrash).await.expect("purged");
        signal(&app, "-CONT");
    };
    let (response, ()) = tokio::join!(find(&app, &anna, gone), purge);
    assert_eq!(outcome(&response), expected(StatusCode::NOT_FOUND, "asset_not_found"));
    assert_eq!(app.query_i64(MAPS, []).await, 0);
}

#[tokio::test]
async fn the_sky_is_found_beside_the_subject_and_each_is_remembered() {
    let app = TestApp::new();
    app.turn_sky_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &outside(dir.path(), "a.jpg")).await;
    let inside = photo(&app, &anna, &square(dir.path(), "b.jpg", 100)).await;

    let (subject, sky) = tokio::join!(find(&app, &anna, asset), find_sky(&app, &anna, asset));
    assert_eq!((subject.status, sky.status), (StatusCode::OK, StatusCode::OK));
    let (subject, sky) = (subject.json()["map"].clone(), sky.json()["map"].clone());
    assert!(subject.is_string() && sky.is_string() && subject != sky, "{subject} {sky}");
    let picture = map(&app, &anna, asset, &sky).await;
    assert_eq!(picture.body[16..26], [0, 0, 2, 0, 0, 0, 1, 85, 8, 0], "512 x 341 in 8-bit grey");
    assert_eq!(find_sky(&app, &anna, inside).await.json()["map"], Value::Null);
    let kinds =
        "SELECT group_concat(kind || ifnull(map_sha256 > '', 0), ' ' ORDER BY kind, map_sha256) FROM subject_findings";
    assert_eq!(app.query_text(kinds).await, "sky0 sky1 subject1");

    std::fs::remove_dir_all(app.state().derived().models_dir()).expect("removed");
    for kind in [SubjectKind::Subject, SubjectKind::Sky] {
        app.state().subjects().finder(kind).check().expect("checked");
    }
    assert_eq!(find_sky(&app, &anna, asset).await.json()["map"], sky);
    assert_eq!(found(&app, &anna, asset).await, subject);
    assert_eq!(find_sky(&app, &anna, inside).await.json()["map"], Value::Null, "that there is none as well");
    let unknown = request(Method::POST, &format!("/api/assets/{asset}/subject?kind=moon")).session(&anna).empty();
    assert_eq!(outcome(&app.send(unknown).await), expected(StatusCode::BAD_REQUEST, "invalid_request"));
}

#[tokio::test]
async fn without_the_models_for_the_sky_the_subject_is_found_as_before() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &outside(dir.path(), "a.jpg")).await;
    app.sql("DELETE FROM jobs", []).await;
    let offered = async || app.send(request(Method::GET, "/api/server").empty()).await.json()["sky"].clone();

    let not_ready = expected(StatusCode::CONFLICT, "model_not_ready");
    assert_eq!(outcome(&find_sky(&app, &anna, asset).await), not_ready);
    assert_eq!(offered().await, false);
    assert!(found(&app, &anna, asset).await.is_string());
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing is downloaded unasked");

    app.turn_sky_on().await;
    assert_eq!(offered().await, true);
    std::fs::write(app.state().derived().models_dir().join("sky-drawer.onnx"), vec![0; 218]).expect("damaged");
    assert_eq!(outcome(&find_sky(&app, &anna, asset).await), not_ready);
    assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_sky_models");
    assert!(!app.state().subjects().finder(SubjectKind::Sky).ready());
    app.turn_sky_on().await;
    assert!(find_sky(&app, &anna, asset).await.json()["map"].is_string());

    app.sql("UPDATE settings SET subjects_enabled = 0", []).await;
    assert_eq!(outcome(&find_sky(&app, &anna, asset).await), expected(StatusCode::CONFLICT, "subjects_disabled"));
    assert_eq!(offered().await, false);
}

#[tokio::test]
async fn the_persons_of_a_photo_are_found_together_once_and_from_left_to_right() {
    let app = TestApp::new();
    app.turn_sky_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &couple(dir.path(), "a.jpg")).await;
    let empty = photo(&app, &anna, &square(dir.path(), "b.jpg", 100)).await;

    let (found, sky) = tokio::join!(persons(&app, &anna, asset), find_sky(&app, &anna, asset));
    assert_eq!(sky.json()["map"], Value::Null, "looked for beside them");
    let frames = [[0.1, 0.25, 0.2, 0.75], [0.5, 0.1, 0.4, 0.9]];
    assert_eq!(found.len(), frames.len(), "{found:?}");
    for (person, frame) in found.iter().zip(frames) {
        for (side, expected) in ["left", "top", "width", "height"].into_iter().zip(frame) {
            let side = person[side].as_f64().expect("a number");
            assert!((side - expected).abs() < 0.015, "{person} {expected}");
        }
        let picture = map(&app, &anna, asset, &person["map"]).await;
        assert_eq!(picture.body[16..26], [0, 0, 2, 0, 0, 0, 1, 85, 8, 0], "512 x 341 in 8-bit grey");
        let keys: Vec<_> = person.as_object().expect("an object").keys().collect();
        assert_eq!(keys, ["height", "left", "map", "top", "width"], "nothing says who it is");
    }
    assert_ne!(found[0]["map"], found[1]["map"]);
    assert_eq!(persons(&app, &anna, empty).await, Vec::<Value>::new());

    // Without the model only what is remembered is left.
    std::fs::remove_dir_all(app.state().derived().models_dir()).expect("removed");
    app.state().subjects().finder(SubjectKind::Person).check().expect("checked");
    assert_eq!(persons(&app, &anna, asset).await, found);
    assert_eq!(persons(&app, &anna, empty).await, Vec::<Value>::new(), "that there is nobody as well");
    for kind in ["person", "everyone"] {
        let alone = request(Method::POST, &format!("/api/assets/{asset}/subject?kind={kind}")).session(&anna).empty();
        assert_eq!(outcome(&app.send(alone).await), expected(StatusCode::BAD_REQUEST, "invalid_request"));
    }
}

#[tokio::test]
async fn everyone_in_a_photo_has_a_map_if_there_are_several() {
    let app = TestApp::new();
    app.turn_sky_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &couple(dir.path(), "a.jpg")).await;
    let everyone = async |asset| {
        let found = find_persons(&app, &anna, asset).await.json();
        found.as_object().expect("an object").get("everyone").expect("told").clone()
    };
    let found = everyone(asset).await;
    assert_eq!(map(&app, &anna, asset, &found).await.body[16..26], [0, 0, 2, 0, 0, 0, 1, 85, 8, 0]);

    let alone = dir.path().join("alone.jpg");
    image::RgbImage::from_pixel(600, 400, image::Rgb([255, 0, 0])).save(&alone).expect("saved");
    let (alone, empty) =
        (photo(&app, &anna, &alone).await, photo(&app, &anna, &square(dir.path(), "b.jpg", 100)).await);
    assert_eq!(persons(&app, &anna, alone).await.len(), 1);
    for asset in [alone, empty] {
        assert_eq!(everyone(asset).await, Value::Null);
    }
    assert_eq!(app.query_text("SELECT count(*) || '' FROM subject_maps WHERE kind = 'everyone'").await, "1");

    // As on a server that knew only persons, and where the map is lost with what was found: the same one comes back.
    for lost in ["DELETE FROM subject_findings WHERE kind = 'everyone'", "DELETE FROM subject_findings"] {
        app.sql(lost, []).await;
        app.sql("DELETE FROM subject_maps WHERE kind = 'everyone'", []).await;
        assert_eq!(everyone(asset).await, found, "{lost}");
        assert_eq!(map(&app, &anna, asset, &found).await.status, StatusCode::OK);
    }
}

#[tokio::test]
async fn who_may_not_edit_a_photo_learns_nothing_of_the_persons_in_it() {
    let app = TestApp::new();
    app.turn_sky_on().await;
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &couple(dir.path(), "a.jpg")).await;
    persons(&app, &anna, asset).await;

    assert_eq!(outcome(&find_persons(&app, &ben, asset).await), expected(StatusCode::NOT_FOUND, "asset_not_found"));
    let nobody = request(Method::POST, &format!("/api/assets/{asset}/persons")).empty();
    assert_eq!(app.send(nobody).await.status, StatusCode::UNAUTHORIZED);
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    assert_eq!(outcome(&find_persons(&app, &anna, video).await), expected(StatusCode::CONFLICT, "not_a_photo"));
}

#[tokio::test]
async fn persons_are_offered_with_the_sky_and_need_one_of_its_models() {
    let app = TestApp::new();
    app.turn_subjects_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = photo(&app, &anna, &couple(dir.path(), "a.jpg")).await;
    app.sql("DELETE FROM jobs", []).await;
    let offered = async || app.send(request(Method::GET, "/api/server").empty()).await.json()["persons"].clone();

    let not_ready = expected(StatusCode::CONFLICT, "model_not_ready");
    assert_eq!(outcome(&find_persons(&app, &anna, asset).await), not_ready);
    assert_eq!(offered().await, false);
    app.turn_sky_on().await;
    assert_eq!(offered().await, true);
    std::fs::write(app.state().derived().models_dir().join("sky-finder.onnx"), vec![0; 3229]).expect("damaged");
    assert_eq!(outcome(&find_persons(&app, &anna, asset).await), not_ready);
    assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_sky_models");
    app.turn_sky_on().await;
    assert_eq!(persons(&app, &anna, asset).await.len(), 2);

    app.sql("UPDATE settings SET subjects_enabled = 0", []).await;
    assert_eq!(outcome(&find_persons(&app, &anna, asset).await), expected(StatusCode::CONFLICT, "subjects_disabled"));
    assert_eq!(offered().await, false);
}
