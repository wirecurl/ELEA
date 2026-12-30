//! What editors get of the sensor data of a RAW: who gets it, that it is made once, and what they hear where it is of no
//! use.

use std::path::Path;

use axum::http::{Method, StatusCode, header};
use elea_media::{RawProcess, Refusal};
use elea_protocol::ResourceRole;
use serde_json::json;
use uuid::Uuid;

use crate::api::album_links::tests::album;
use crate::api::album_members::tests::share;
use crate::api::assets::tests::{asset, move_to};
use crate::api::{command, shared_with};
use crate::db;
use crate::db::lights::Pair;
use crate::error::Error;
use crate::jobs::{DrawLight, Job, run_now};
use crate::storage::Sha256;
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

/// What makes a RAW and a JPEG one photo, beside their names.
const SHOT: [&str; 4] = ["-Make=Canon", "-Model=R5", "-DateTimeOriginal=2024:05:01 12:00:00", "-SubSecTimeOriginal=42"];
/// Where the sun of the scene is in its picture of 1160 x 1560 pixels. It is burnt out there.
pub(in crate::api) const SUN: [u32; 2] = [800, 400];
const JOBS: &str = "SELECT count(*) FROM jobs WHERE kind = 'draw_light'";
const ORIGINS: &str = "SELECT count(*) FROM light_origins";

async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

fn uris(asset: Uuid) -> [String; 2] {
    let uri = format!("/api/assets/{asset}/sensor-light");
    [uri.clone(), format!("{uri}/picture")]
}

fn outcome(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn not_found(code: &str) -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, code.to_owned())
}

/// The photo a camera, or a phone, made of the scene, with its RAW.
pub(in crate::api) async fn scene(app: &TestApp, session: &Session, phone: bool) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let [raw, jpeg] = fixtures::scene(dir.path(), phone, &SHOT);
    let photo = app.ingest(&session.id, &jpeg, ResourceRole::Photo, "IMG_1.jpg").await;
    assert_eq!(app.ingest(&session.id, &raw, ResourceRole::Photo, "IMG_1.dng").await, photo, "one photo");
    photo
}

async fn job(app: &TestApp, session: &Session, asset: Uuid) -> Job {
    let shown = get(app, session, &format!("/api/assets/{asset}")).await.json();
    let resources = shown["resources"].as_array().expect("resources");
    let picture = resources.iter().find(|resource| resource["cameraRaw"] == json!(false)).unwrap_or(&resources[0]);
    let resource = picture["id"].as_str().expect("an id").parse().expect("a UUID");
    Job::DrawLight(DrawLight { asset, resource })
}

fn made(app: &TestApp) -> usize {
    std::fs::read_dir(app.state().derived().unedited_dir()).map_or(0, Iterator::count)
}

fn size(picture: &Path) -> (u32, u32) {
    image::image_dimensions(picture).expect("a picture")
}

#[tokio::test]
async fn is_made_once_and_the_same_when_it_is_made_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    let [uri, picture] = uris(photo);
    let asked = tokio::join!(get(&app, &anna, &uri), get(&app, &anna, &picture), get(&app, &anna, &uri));
    for response in [asked.0, asked.1, asked.2] {
        assert_eq!(outcome(&response), not_found("not_ready"));
    }
    assert_eq!(app.query_i64(JOBS, []).await, 1);

    let job = job(&app, &anna, photo).await;
    run_now(app.state(), job.clone()).await.expect("made");
    let told = get(&app, &anna, &uri).await;
    assert_eq!(told.status, StatusCode::OK, "{:?}", told.body);
    let told = told.json();
    assert_eq!((&told["state"], &told["process"]), (&json!("ready"), &json!(1)));
    let rendering: elea_color::Rendering = serde_json::from_value(told["rendering"].clone()).expect("a rendering");
    let first = get(&app, &anna, &picture).await;
    assert_eq!((first.status, &first.headers[header::CONTENT_TYPE]), (StatusCode::OK, &"image/jpeg".parse().unwrap()));
    assert_eq!(first.headers[header::CACHE_CONTROL], "private, no-cache");
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = dir.path().join("light.jpg");
    std::fs::write(&file, &first.body).expect("written");
    assert_eq!(size(&file), (1160, 1560));
    let known = request(Method::GET, &picture)
        .session(&anna)
        .header(header::IF_NONE_MATCH, first.headers[header::ETAG].to_str().expect("ASCII"))
        .empty();
    run_now(app.state(), job.clone()).await.expect("there already");
    assert_eq!(app.send(known).await.status, StatusCode::NOT_MODIFIED, "not made again");

    // As after a week without anybody who edits the photo.
    let file = app.state().derived().unedited_dir();
    std::fs::remove_dir_all(&file).expect("removed");
    app.sql("DELETE FROM jobs WHERE kind = 'draw_light'", []).await;
    assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("not_ready"));
    run_now(app.state(), job).await.expect("made again");
    assert_eq!(get(&app, &anna, &picture).await.body, first.body);
    let again = serde_json::from_value(get(&app, &anna, &uri).await.json()["rendering"].clone()).expect("a rendering");
    assert!(rendering == again && app.query_i64(ORIGINS, []).await == 1);
}

/// As when the server stops before it keeps the answer, or goes back to a snapshot from before.
#[tokio::test]
async fn light_without_an_answer_is_made_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    let draw = job(&app, &anna, photo).await;
    run_now(app.state(), draw.clone()).await.expect("made");
    app.sql("DELETE FROM light_origins", []).await;

    let [uri, picture] = uris(photo);
    for uri in [&uri, &picture] {
        assert_eq!(outcome(&get(&app, &anna, uri).await), not_found("not_ready"));
    }
    run_now(app.state(), draw).await.expect("made again");
    assert_eq!(get(&app, &anna, &uri).await.json()["state"], json!("ready"));
}

#[tokio::test]
async fn the_light_of_another_raw_is_another_one() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    let draw = job(&app, &anna, photo).await;
    run_now(app.state(), draw.clone()).await.expect("made");

    // Another RAW takes the place of the first, and how the picture comes from it is known from elsewhere.
    let other = Sha256::of(b"another RAW").to_string();
    app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 11, 0)", [other.clone()]).await;
    app.sql(
        "INSERT INTO light_origins (raw_sha256, picture_sha256, raw_process, process, origin) \
         SELECT ?1, picture_sha256, raw_process, process, origin FROM light_origins",
        [other.clone()],
    )
    .await;
    app.sql("UPDATE resources SET blob_sha256 = ?1 WHERE camera_raw = 1", [other]).await;
    for uri in uris(photo) {
        assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("not_ready"));
    }
}

/// Two runs find it at the same time.
#[tokio::test]
async fn the_first_answer_stands() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    scene(&app, &anna, false).await;
    app.state()
        .store()
        .write(|tx| {
            let of = |raw: bool| {
                tx.query_row("SELECT blob_sha256 FROM resources WHERE camera_raw = ?1", [raw], |row| {
                    row.get::<_, String>(0)
                })
            };
            let [raw, picture] = [of(true)?, of(false)?].map(|sha256| sha256.parse::<Sha256>().expect("a hash"));
            let pair = Pair { raw, picture, process: RawProcess::Plain };
            let keep = |found| db::lights::keep(tx, pair, 1, found);
            assert_eq!(keep(Err(Refusal::Unlike))?, Err(Refusal::Unlike));
            assert_eq!(keep(Err(Refusal::Damaged))?, Err(Refusal::Unlike));
            assert_eq!(db::lights::origin(tx, pair, 1)?, Some(Err(Refusal::Unlike)));
            Ok::<_, Error>(())
        })
        .await
        .expect("kept");
}

#[tokio::test]
async fn where_the_data_is_of_no_use_the_editor_hears_why_and_nothing_is_tried_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let phone = scene(&app, &anna, true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let without = app.upload(&anna, "photo", &fixtures::raw_with_preview(dir.path(), "a.dng", 1)).await;
    for (photo, reason) in [(phone, "unlike"), (without, "unsupported")] {
        let job = job(&app, &anna, photo).await;
        run_now(app.state(), job).await.expect("looked at");
        app.sql("DELETE FROM jobs WHERE kind = 'draw_light'", []).await;

        let [uri, picture] = uris(photo);
        for _ in 0..2 {
            let told = get(&app, &anna, &uri).await;
            assert_eq!((told.status, told.json()), (StatusCode::OK, json!({ "state": "refused", "reason": reason })));
            assert_eq!(outcome(&get(&app, &anna, &picture).await), not_found("rendition_unavailable"));
        }
        assert_eq!((app.query_i64(JOBS, []).await, made(&app)), (0, 0), "{reason}");
    }
}

/// Another way to develop the RAW makes another picture of it.
#[tokio::test]
async fn how_the_picture_was_developed_counts() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let photo = app.upload(&anna, "photo", &fixtures::flat_raw(dir.path(), "a.dng", 1)).await;
    let [uri, _] = uris(photo);
    for (process, known) in [(2, 1), (1, 2)] {
        app.sql("UPDATE assets SET raw_process = ?1", [process]).await;
        assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("not_ready"), "{process}");
        run_now(app.state(), job(&app, &anna, photo).await).await.expect("looked at");
        assert_eq!(get(&app, &anna, &uri).await.status, StatusCode::OK, "{process}");
        assert_eq!(app.query_i64(ORIGINS, []).await, known);
    }
}

#[tokio::test]
async fn goes_to_those_who_may_edit_the_photo_and_to_nobody_else() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let carl = app.sign_up("carl", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let photo = scene(&app, &anna, false).await;
    let summer = album(&app, &anna, &[photo]).await;
    share(&app, &anna, summer, &carl, "viewer").await;
    let draw = job(&app, &anna, photo).await;
    run_now(app.state(), draw).await.expect("made");
    let check = async |step: &str, expected: [bool; 3]| {
        for (user, seen) in [&anna, &ben, &carl].into_iter().zip(expected) {
            for uri in uris(photo) {
                let response = get(&app, user, &uri).await;
                if seen {
                    assert_eq!(response.status, StatusCode::OK, "{step}");
                } else {
                    assert_eq!(outcome(&response), not_found("asset_not_found"), "{step}");
                }
            }
        }
    };
    check("in Anna's own library", [true, false, false]).await;
    assert_eq!(move_to(&app, &anna, &[photo], "shared").await.status, StatusCode::NO_CONTENT);
    check("in the shared library", [true, true, false]).await;
    let hide = json!({ "type": "hide", "assetIds": [photo] });
    assert_eq!(command(&app, &ben, &hide).await.status, StatusCode::OK);
    check("hidden by Ben", [true, false, false]).await;

    let trash = json!({ "type": "trash", "assetIds": [photo] });
    assert_eq!(command(&app, &anna, &trash).await.status, StatusCode::OK);
    for uri in uris(photo) {
        assert_eq!(outcome(&get(&app, &anna, &uri).await), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
        assert_eq!(app.send(request(Method::GET, &uri).empty()).await.status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn there_is_none_without_a_raw_and_no_job_for_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    let photo = asset(&app, &anna).await;
    for uri in uris(photo) {
        assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("raw_not_found"));
    }
    for uri in uris(video) {
        assert_eq!(outcome(&get(&app, &anna, &uri).await), (StatusCode::CONFLICT, "not_a_photo".to_owned()));
    }
    assert_eq!(app.query_i64(JOBS, []).await, 0);
}

#[tokio::test]
async fn a_damaged_file_is_no_answer_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    let raw = app.query_text("SELECT blob_sha256 FROM resources WHERE camera_raw = 1").await;
    let original = app.state().storage().original_path(raw.parse().expect("a hash"));
    let bytes = std::fs::read(&original).expect("readable");
    std::fs::remove_file(&original).expect("removed");
    std::fs::write(&original, &bytes[..bytes.len() / 2]).expect("damaged");

    let failed = run_now(app.state(), job(&app, &anna, photo).await).await;
    assert!(failed.expect_err("damaged").to_string().contains("damaged"));
    assert_eq!((app.query_i64(ORIGINS, []).await, made(&app)), (0, 0));
    std::fs::remove_file(&original).expect("removed");
    std::fs::write(&original, &bytes).expect("whole again");
    run_now(app.state(), job(&app, &anna, photo).await).await.expect("made");
    assert_eq!(get(&app, &anna, &uris(photo)[0]).await.json()["state"], json!("ready"));
}

#[tokio::test]
async fn goes_with_its_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    let draw = job(&app, &anna, photo).await;
    run_now(app.state(), draw.clone()).await.expect("made");
    assert_eq!((app.query_i64(ORIGINS, []).await, made(&app)), (1, 1));
    let trash = json!({ "type": "trash", "assetIds": [photo] });
    assert_eq!(command(&app, &anna, &trash).await.status, StatusCode::OK);
    app.sql("UPDATE assets SET trashed_at = 1", []).await;
    run_now(app.state(), Job::PurgeTrash).await.expect("purged");
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert_eq!((app.query_i64(ORIGINS, []).await, made(&app)), (0, 0));

    // As a run would that began before the purge.
    std::fs::create_dir_all(app.state().derived().unedited_dir()).expect("a directory");
    let Job::DrawLight(DrawLight { resource, .. }) = draw else { panic!("another job") };
    let light = app.state().derived().light_path(photo, resource, RawProcess::Plain, Sha256::of(b"raw"));
    std::fs::write(light, b"jpeg").expect("written");
    run_now(app.state(), draw).await.expect("nothing to make");
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert_eq!(made(&app), 0);
}

#[test]
fn an_answer_reads_the_same_on_both_sides() {
    use elea_protocol::{RawRefusal, SensorLight};
    let ready = SensorLight::Ready { process: 1, rendering: json!({ "curves": [] }) };
    for (answer, text) in [
        (ready, json!({ "state": "ready", "process": 1, "rendering": { "curves": [] } })),
        (SensorLight::Refused { reason: RawRefusal::TooLarge }, json!({ "state": "refused", "reason": "tooLarge" })),
    ] {
        assert_eq!(serde_json::to_value(&answer).expect("JSON"), text);
        assert_eq!(serde_json::from_value::<SensorLight>(text).expect("an answer"), answer);
    }
}
