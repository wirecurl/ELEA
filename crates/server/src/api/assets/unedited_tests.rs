//! Photos without their edits, in full size for clients that cannot read their files and as previews for editors: who
//! gets them, and that they are made once and go.

use axum::http::{Method, StatusCode, header};
use elea_media::RawProcess;
use serde_json::json;
use uuid::Uuid;

use super::tests::{asset, move_to};
use crate::api::album_links::tests::{album, link};
use crate::api::album_members::tests::share;
use crate::api::{command, shared_with};
use crate::jobs::{DrawUnedited, Job, run_now};
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, fixtures, request};

const JOBS: &str = "SELECT count(*) FROM jobs WHERE kind = 'draw_unedited'";

async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

fn uri(asset: Uuid) -> String {
    format!("/api/assets/{asset}/unedited")
}

fn preview_uri(asset: Uuid) -> String {
    format!("/api/assets/{asset}/unedited/preview")
}

fn outcome(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn not_found(code: &str) -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, code.to_owned())
}

/// A photo that lies on its side and tells where it was taken.
async fn uploaded(app: &TestApp, session: &Session) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let photo = fixtures::picture(dir.path(), "a.jpg", 0);
    fixtures::tag(&photo, &["-Orientation#=6", "-GPSLatitude=47", "-GPSLatitudeRef=N", "-Make=Elea"]);
    app.upload(session, "photo", &photo).await
}

/// The same photo in Display P3.
async fn uploaded_wide(app: &TestApp, session: &Session) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let photo = fixtures::wide(dir.path(), "a.jpg");
    fixtures::tag(&photo, &["-Orientation#=6"]);
    app.upload(session, "photo", &photo).await
}

async fn job(app: &TestApp, session: &Session, asset: Uuid) -> Job {
    Job::DrawUnedited(draw(app, session, asset).await)
}

async fn preview_job(app: &TestApp, session: &Session, asset: Uuid) -> Job {
    Job::DrawUnedited(DrawUnedited { preview: true, ..draw(app, session, asset).await })
}

async fn draw(app: &TestApp, session: &Session, asset: Uuid) -> DrawUnedited {
    let shown = get(app, session, &format!("/api/assets/{asset}")).await.json();
    let resource = shown["resources"][0]["id"].as_str().expect("an id").parse().expect("a UUID");
    DrawUnedited { asset, resource, preview: false }
}

fn made(app: &TestApp) -> usize {
    std::fs::read_dir(app.state().derived().unedited_dir()).map_or(0, Iterator::count)
}

#[tokio::test]
async fn is_made_once_for_all_who_ask_and_tells_nothing_but_its_colours() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = uploaded(&app, &anna).await;
    let turned = json!({ "type": "turnPhotos", "assetIds": [id], "quarterTurns": 1 });
    assert_eq!(command(&app, &anna, &turned).await.status, StatusCode::OK);

    let uri = uri(id);
    let asked = tokio::join!(get(&app, &anna, &uri), get(&app, &anna, &uri), get(&app, &anna, &uri));
    for response in [asked.0, asked.1, asked.2] {
        assert_eq!(outcome(&response), not_found("not_ready"));
    }
    assert_eq!(app.query_i64(JOBS, []).await, 1);
    let draw = job(&app, &anna, id).await;
    run_now(app.state(), draw.clone()).await.expect("made");

    let first = get(&app, &anna, &uri).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(first.headers[header::CACHE_CONTROL], "private, no-cache");
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = dir.path().join("made.jpg");
    std::fs::write(&file, &first.body).expect("written");
    let read = app.state().media().read(&file).await.expect("readable");
    assert_eq!((read.parsed.width, read.parsed.height), (Some(240), Some(320)), "upright, without its edit");
    assert!(!read.raw.keys().any(|key| key.contains("GPS") || key.ends_with(":Make")), "{:?}", read.raw.keys());

    // One who asked just as the run ended.
    run_now(app.state(), draw).await.expect("there already");
    let known = request(Method::GET, &uri)
        .session(&anna)
        .header(header::IF_NONE_MATCH, first.headers[header::ETAG].to_str().expect("ASCII"))
        .empty();
    assert_eq!(app.send(known).await.status, StatusCode::NOT_MODIFIED, "not made again");
}

#[tokio::test]
async fn an_editor_gets_a_preview_in_the_colours_of_a_wide_photo_that_is_made_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = uploaded_wide(&app, &anna).await;
    let turned = json!({ "type": "turnPhotos", "assetIds": [id], "quarterTurns": 1 });
    assert_eq!(command(&app, &anna, &turned).await.status, StatusCode::OK);

    let uri = preview_uri(id);
    let asked = tokio::join!(get(&app, &anna, &uri), get(&app, &anna, &uri), get(&app, &anna, &uri));
    for response in [asked.0, asked.1, asked.2] {
        assert_eq!(outcome(&response), not_found("not_ready"));
    }
    assert_eq!(app.query_i64(JOBS, []).await, 1);
    let draw = preview_job(&app, &anna, id).await;
    run_now(app.state(), draw.clone()).await.expect("made");

    let first = get(&app, &anna, &uri).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(first.headers[header::CACHE_CONTROL], "private, no-cache");
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = dir.path().join("made.jpg");
    std::fs::write(&file, &first.body).expect("written");
    let read = app.state().media().read(&file).await.expect("readable");
    assert_eq!((read.parsed.width, read.parsed.height), (Some(240), Some(320)), "upright, without its edit");
    assert!(read.raw.keys().any(|key| key.starts_with("ICC_Profile:")), "{:?}", read.raw.keys());

    run_now(app.state(), draw).await.expect("there already");
    let known = request(Method::GET, &uri)
        .session(&anna)
        .header(header::IF_NONE_MATCH, first.headers[header::ETAG].to_str().expect("ASCII"))
        .empty();
    assert_eq!(app.send(known).await.status, StatusCode::NOT_MODIFIED, "not made again");
    assert_eq!(
        outcome(&get(&app, &anna, &self::uri(id)).await),
        not_found("not_ready"),
        "in full size is another file"
    );
}

#[tokio::test]
async fn a_photo_in_srgb_has_no_other_preview_and_is_looked_at_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = uploaded(&app, &anna).await;
    assert_eq!(outcome(&get(&app, &anna, &preview_uri(id)).await), not_found("not_ready"));
    let draw = preview_job(&app, &anna, id).await;
    run_now(app.state(), draw.clone()).await.expect("looked at");
    app.sql("DELETE FROM jobs WHERE kind = 'draw_unedited'", []).await;

    for _ in 0..2 {
        let answer = get(&app, &anna, &preview_uri(id)).await;
        assert_eq!((answer.status, answer.body.len()), (StatusCode::NO_CONTENT, 0));
    }
    assert_eq!(app.query_i64(JOBS, []).await, 0);
}

#[tokio::test]
async fn goes_to_those_who_get_the_original_and_to_nobody_else() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let carl = app.sign_up("carl", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let id = uploaded_wide(&app, &anna).await;
    let summer = album(&app, &anna, &[id]).await;
    share(&app, &anna, summer, &carl, "viewer").await;
    let (_, token) = link(&app, &anna, summer, &json!({ "allowDownloads": true })).await;
    run_now(app.state(), job(&app, &anna, id).await).await.expect("made");
    run_now(app.state(), preview_job(&app, &anna, id).await).await.expect("made");
    let resource = app.query_text("SELECT id FROM resources").await;
    let original = format!("/api/assets/{id}/resources/{resource}/original");
    let check = async |step: &str, expected: [bool; 3]| {
        for (user, seen) in [&anna, &ben, &carl].into_iter().zip(expected) {
            for uri in [&original, &uri(id), &preview_uri(id)] {
                let response = get(&app, user, uri).await;
                if seen {
                    assert_eq!(response.status, StatusCode::OK, "{step}");
                } else {
                    assert_eq!(outcome(&response), not_found("asset_not_found"), "{step}");
                }
            }
        }
    };

    // Carl sees it in the album, which gives no originals of its own under these routes.
    check("in Anna's own library", [true, false, false]).await;
    assert_eq!(move_to(&app, &anna, &[id], "shared").await.status, StatusCode::NO_CONTENT);
    check("in the shared library", [true, true, false]).await;

    let hide = json!({ "type": "hide", "assetIds": [id] });
    assert_eq!(command(&app, &ben, &hide).await.status, StatusCode::OK);
    check("hidden by Ben", [true, false, false]).await;
    let confirmation = json!({ "password": PASSWORD, "purpose": "hidden" });
    let opened = app.send(request(Method::POST, "/api/me/confirmation").session(&ben).json(&confirmation)).await;
    assert_eq!(opened.status, StatusCode::NO_CONTENT);
    check("while Ben's hidden area is open", [true, false, false]).await;

    let trash = json!({ "type": "trash", "assetIds": [id] });
    assert_eq!(command(&app, &anna, &trash).await.status, StatusCode::OK);
    check("in the trash", [true, false, false]).await;

    for (uri, tail) in [(uri as fn(Uuid) -> String, "unedited"), (preview_uri, "unedited/preview")] {
        let anonymous = app.send(request(Method::GET, &uri(id)).empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        for path in [format!("/api/public/links/{token}/assets/{id}/{tail}"), format!("{}?token={token}", uri(id))] {
            let guest = app.send(request(Method::GET, &path).empty()).await;
            assert!([StatusCode::NOT_FOUND, StatusCode::UNAUTHORIZED].contains(&guest.status), "{path}");
        }
        assert_eq!(outcome(&get(&app, &anna, &uri(Uuid::now_v7())).await), not_found("asset_not_found"));
    }
}

#[tokio::test]
async fn there_is_none_of_a_video_nor_a_job_for_what_nobody_sees() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    let photo = asset(&app, &anna).await;

    for uri in [uri, preview_uri] {
        assert_eq!(outcome(&get(&app, &anna, &uri(video)).await), not_found("resource_not_found"));
        assert_eq!(outcome(&get(&app, &ben, &uri(photo)).await), not_found("asset_not_found"));
    }

    assert_eq!(app.query_i64(JOBS, []).await, 0);
}

#[tokio::test]
async fn a_run_that_fails_leaves_no_file_and_ends_as_unavailable() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = uploaded(&app, &anna).await;
    let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("a hash");
    let original = app.state().storage().original_path(sha256);
    let bytes = std::fs::read(&original).expect("readable");
    std::fs::remove_file(&original).expect("removed");
    std::fs::write(&original, &bytes[..bytes.len() / 2]).expect("damaged");

    for (draw, uri) in [(job(&app, &anna, id).await, uri(id)), (preview_job(&app, &anna, id).await, preview_uri(id))] {
        let failed = run_now(app.state(), draw).await;

        assert!(failed.expect_err("damaged").to_string().contains("damaged"));
        assert_eq!(made(&app), 0);
        assert_eq!(std::fs::read_dir(app.state().derived().tmp_dir()).expect("there").count(), 0);
        assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("not_ready"));
    }
    app.sql("UPDATE jobs SET state = 'failed' WHERE kind = 'draw_unedited'", []).await;
    for uri in [uri(id), preview_uri(id)] {
        assert_eq!(outcome(&get(&app, &anna, &uri).await), not_found("rendition_unavailable"));
    }
}

#[tokio::test]
async fn goes_with_its_photo_and_no_other() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (gone, kept) = (uploaded(&app, &anna).await, asset(&app, &anna).await);
    let draw = job(&app, &anna, gone).await;
    run_now(app.state(), draw.clone()).await.expect("made");
    run_now(app.state(), preview_job(&app, &anna, gone).await).await.expect("made");
    let other = app.state().derived().unedited_path(kept, Uuid::now_v7(), RawProcess::Plain);
    std::fs::write(&other, b"jpeg").expect("written");
    let trash = json!({ "type": "trash", "assetIds": [gone] });
    assert_eq!(command(&app, &anna, &trash).await.status, StatusCode::OK);
    assert_eq!(made(&app), 3, "the trash keeps them");
    app.sql("UPDATE assets SET trashed_at = 1 WHERE id = ?1", [gone.to_string()]).await;

    run_now(app.state(), Job::PurgeTrash).await.expect("purged");
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert!(made(&app) == 1 && other.exists());

    // As a run would that began before the purge.
    std::fs::write(app.state().derived().unedited_path(gone, Uuid::now_v7(), RawProcess::Developed), b"jpeg")
        .expect("written");
    std::fs::write(app.state().derived().wide_preview_path(gone, Uuid::now_v7(), RawProcess::Developed), b"")
        .expect("written");
    run_now(app.state(), draw).await.expect("nothing to make");
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert!(made(&app) == 1 && other.exists());
}
