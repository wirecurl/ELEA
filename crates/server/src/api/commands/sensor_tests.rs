//! Edits that start from the sensor data of a RAW, through the API up to the finished file.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, derive, draw, photo, set, turned};
use super::tests::{command, shown};
use crate::api::duplicates::tests::group;
use crate::api::sensor_light::tests::{SUN, scene};
use crate::jobs::{DrawEdit, Job, run_now};
use crate::testing::{Session, TestApp, fixtures, request};

const ORIGINS: &str = "SELECT count(*) FROM light_origins WHERE origin IS NOT NULL";

fn from_data(mut edit: Value) -> Value {
    edit["raw"] = json!(1);
    edit
}

fn lit(adjustments: &Value) -> Value {
    let mut edit = turned(0);
    edit["adjustments"] = adjustments.clone();
    edit
}

async fn settings(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"].clone()
}

/// The finished file of the edit, which has to be drawn.
async fn finished(app: &TestApp, session: &Session, asset: Uuid, edit: &Value) -> Vec<u8> {
    applied(app, session, &set(asset, edit)).await;
    draw(app, asset).await;
    let shown = shown(app, session, asset).await;
    assert_eq!(shown["edit"]["state"], json!("ready"));
    let rendering = shown["edit"]["rendering"]["id"].as_str().expect("an id");
    let uri = format!("/api/assets/{asset}/resources/{rendering}/original");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    assert_eq!(response.status, StatusCode::OK);
    response.body.to_vec()
}

fn sun(picture: &[u8]) -> [i32; 3] {
    let picture = image::load_from_memory(picture).expect("a picture").into_rgb8();
    assert_eq!(picture.dimensions(), (1160, 1560));
    picture.get_pixel(SUN[0], SUN[1]).0.map(i32::from)
}

#[tokio::test]
async fn light_that_burnt_out_in_the_picture_comes_back_with_its_colour() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    derive(&app, photo).await;
    let raw = app.query_text("SELECT blob_sha256 FROM resources WHERE camera_raw = 1").await;
    let originals = || {
        let path = app.state().storage().original_path(raw.parse().expect("a hash"));
        std::fs::read(path).expect("readable")
    };
    let before = originals();

    let darker = lit(&json!({ "exposure": -2.0, "process": 2 }));
    let [red, green, blue] = sun(&finished(&app, &anna, photo, &darker).await);
    assert!(red - blue < 15 && green - blue < 15, "from the picture it is grey: {red} {green} {blue}");
    assert_eq!(app.query_i64(ORIGINS, []).await, 0);
    for mut plain in [turned(1), lit(&json!({ "contrast": 20.0, "exposure": 0.5, "process": 2 }))] {
        let with = finished(&app, &anna, photo, &from_data(plain.clone())).await;
        plain["raw"] = json!(0);
        assert!(
            finished(&app, &anna, photo, &plain).await == with,
            "only what the data can do better is done otherwise: {plain}"
        );
    }
    assert_eq!(app.query_i64(ORIGINS, []).await, 0, "none of them needed the data");

    // Nobody opened an editor before, so it is found on the way.
    let [red, green, blue] = sun(&finished(&app, &anna, photo, &from_data(darker)).await);
    assert!(red > green + 15 && green > blue + 15, "{red} {green} {blue}");
    assert_eq!(app.query_i64(ORIGINS, []).await, 1);
    assert!(originals() == before, "the RAW stays as it is");
}

/// What an app sends that was made before edits could start from the data.
#[tokio::test]
async fn an_app_that_does_not_know_of_the_data_cannot_leave_it_by_accident() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    derive(&app, photo).await;
    applied(&app, &anna, &set(photo, &from_data(turned(0)))).await;
    let response = command(&app, &anna, &set(photo, &turned(1))).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "picture_changed".to_owned()));
    assert_eq!(settings(&app, &anna, photo).await, from_data(turned(0)), "nothing changed");

    // What such an app does without sending the whole edit keeps it.
    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [photo], "quarterTurns": 1 })).await;
    for mode in ["replace", "style"] {
        let adjust = json!({ "type": "adjustPhotos", "assetIds": [photo], "adjustments": { "contrast": 9.0 },
            "strength": 100.0, "mode": mode });
        applied(&app, &anna, &adjust).await;
        assert_eq!(settings(&app, &anna, photo).await["raw"], json!(1), "{mode}");
    }

    let mut without = turned(1);
    without["raw"] = json!(0);
    applied(&app, &anna, &set(photo, &without)).await;
    assert_eq!(settings(&app, &anna, photo).await, turned(1));
}

#[tokio::test]
async fn what_cannot_start_from_the_data_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let raw = scene(&app, &anna, false).await;
    derive(&app, raw).await;
    let jpeg = photo(&app, &anna, 0).await;
    for (photo, start, status, code) in [
        (raw, json!(2), StatusCode::BAD_REQUEST, "invalid_edit"),
        (raw, json!(null), StatusCode::BAD_REQUEST, "invalid_request"),
        (raw, json!(true), StatusCode::BAD_REQUEST, "invalid_request"),
        (raw, json!(-1), StatusCode::BAD_REQUEST, "invalid_request"),
        (jpeg, json!(1), StatusCode::CONFLICT, "raw_unavailable"),
    ] {
        let mut edit = turned(1);
        edit["raw"] = start.clone();
        let mut with_step = set(photo, &turned(1));
        with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
        for change in [set(photo, &edit), with_step] {
            let response = command(&app, &anna, &change).await;
            assert_eq!((response.status, response.error()), (status, code.to_owned()), "{start}");
        }
        assert_eq!(shown(&app, &anna, photo).await["edit"], Value::Null);
    }
}

/// An app that was offline could not know that the data is of no use.
#[tokio::test]
async fn an_edit_that_turns_out_to_have_no_use_for_the_data_leaves_the_photo_as_it_was() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, true).await;
    derive(&app, photo).await;
    let darker = lit(&json!({ "exposure": -1.0, "process": 2 }));
    finished(&app, &anna, photo, &darker).await;
    let before = shown(&app, &anna, photo).await["edit"]["rendering"].clone();

    applied(&app, &anna, &set(photo, &from_data(lit(&json!({ "temperature": 40.0 }))))).await;
    let failed = run_now(app.state(), Job::DrawEdit(DrawEdit { asset: photo })).await;
    assert!(failed.expect_err("no light").to_string().contains("sensor data"));
    let edit = shown(&app, &anna, photo).await["edit"].clone();
    assert_eq!((&edit["state"], &edit["rendering"]), (&json!("failed"), &before));

    let again = command(&app, &anna, &set(photo, &from_data(turned(1)))).await;
    assert_eq!((again.status, again.error()), (StatusCode::CONFLICT, "raw_unavailable".to_owned()));
    let mut without = darker.clone();
    without["raw"] = json!(0);
    applied(&app, &anna, &set(photo, &without)).await;
    assert_eq!(shown(&app, &anna, photo).await["edit"]["state"], json!("ready"), "as it is drawn already");
}

#[tokio::test]
async fn a_duplicate_without_a_raw_takes_the_edit_over_without_the_data() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let raw = scene(&app, &anna, false).await;
    derive(&app, raw).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let [_, jpeg] = fixtures::scene(dir.path(), false, &["-Comment=sent by a friend"]);
    let sent = app.upload(&anna, "photo", &jpeg).await;
    derive(&app, sent).await;
    let edit = lit(&json!({ "contrast": 20.0 }));
    applied(&app, &anna, &set(raw, &from_data(edit.clone()))).await;
    let group = group(&app, "similar", &[raw, sent]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [raw, sent], "keepAssetId": sent });
    applied(&app, &anna, &merge).await;
    assert_eq!(settings(&app, &anna, sent).await, edit);
}
