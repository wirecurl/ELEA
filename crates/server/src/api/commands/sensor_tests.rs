//! Edits that start from the sensor data of a RAW, through the API up to the finished file.

use axum::http::{Method, StatusCode};
use elea_color::Base;
use elea_protocol::{Adjustments, EditStyle};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, derive, draw, photo, set, turned};
use super::tests::{command, shown};
use crate::api::duplicates::tests::group;
use crate::api::sensor_light::tests::{SUN, scene};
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

/// What a temperature of 60 from the data is on a picture.
const ACTING_60: f64 = 60.0 + 80.0 * (35.0 / 75.0) * (35.0 / 75.0);

/// Of an edit, or of a mask.
fn temperature(edit: &Value) -> f64 {
    edit["adjustments"]["temperature"].as_f64().expect("a temperature")
}

fn acting(edit: &Value) -> f64 {
    let settings = Adjustments { temperature: temperature(edit), ..Adjustments::default() };
    Base::Light.acting(&settings).temperature
}

async fn synced_to(app: &TestApp, session: &Session) -> String {
    let page = app.send(request(Method::GET, "/api/sync").session(session).empty()).await.json();
    page["cursor"].as_str().expect("a cursor").to_owned()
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
    let warm = lit(&json!({ "temperature": 40.0 }));
    applied(&app, &anna, &set(photo, &from_data(warm.clone()))).await;
    let mut cooler = warm.clone();
    cooler["adjustments"]["temperature"] = json!(30.0);
    let response = command(&app, &anna, &set(photo, &cooler)).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "picture_changed".to_owned()));
    assert_eq!(settings(&app, &anna, photo).await, from_data(warm), "nothing changed");

    // What such an app does without sending the whole edit keeps it. Its numbers are those of a picture.
    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [photo], "quarterTurns": 1 })).await;
    for (mode, exact) in [("replace", false), ("style", true)] {
        let adjust = json!({ "type": "adjustPhotos", "assetIds": [photo], "adjustments": { "temperature": 90.0 },
            "strength": 100.0, "mode": mode, "exact": exact });
        applied(&app, &anna, &adjust).await;
        let now = settings(&app, &anna, photo).await;
        assert_eq!((&now["raw"], &now["quarterTurns"]), (&json!(1), &json!(1)), "{mode}");
        assert!((acting(&now) - 90.0).abs() < 1e-9, "{mode}: {now}");
    }

    let mut without = cooler;
    without["raw"] = json!(0);
    applied(&app, &anna, &set(photo, &without)).await;
    assert_eq!(settings(&app, &anna, photo).await["raw"], Value::Null);
}

#[tokio::test]
async fn only_an_edit_that_asks_for_other_light_starts_from_the_data() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, false).await;
    derive(&app, photo).await;
    for plain in [turned(1), lit(&json!({ "contrast": 20.0, "exposure": 1.0, "process": 2 }))] {
        applied(&app, &anna, &set(photo, &from_data(plain.clone()))).await;
        assert_eq!(settings(&app, &anna, photo).await, plain);
    }
    let warm = from_data(lit(&json!({ "temperature": 5.0 })));
    applied(&app, &anna, &set(photo, &warm)).await;
    assert_eq!(settings(&app, &anna, photo).await, warm);
    // Nothing is lost when an app that does not know of the data takes the last of it back.
    applied(&app, &anna, &set(photo, &turned(1))).await;
    assert_eq!(settings(&app, &anna, photo).await, turned(1));
}

#[tokio::test]
async fn a_start_that_does_not_exist_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let raw = scene(&app, &anna, false).await;
    derive(&app, raw).await;
    let adjusted = |mode: &str, start: &Value| {
        json!({ "type": "adjustPhotos", "assetIds": [raw], "adjustments": { "temperature": 40.0 }, "strength": 100.0,
            "mode": mode, "raw": start })
    };
    for (start, code) in [
        (json!(2), "invalid_edit"),
        (json!(null), "invalid_request"),
        (json!(true), "invalid_request"),
        (json!(-1), "invalid_request"),
    ] {
        let mut edit = turned(1);
        edit["raw"] = start.clone();
        let mut with_step = set(raw, &turned(1));
        with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
        for change in [set(raw, &edit), with_step] {
            let response = command(&app, &anna, &change).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{start}");
        }
    }
    for change in [adjusted("replace", &json!(2)), adjusted("style", &json!(1))] {
        let response = command(&app, &anna, &change).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()));
    }
    assert_eq!(shown(&app, &anna, raw).await["edit"], Value::Null);
}

/// The app that sent it was offline, or nobody had looked at the data yet.
#[tokio::test]
async fn an_edit_that_has_no_use_for_the_data_starts_from_the_picture_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, true).await;
    derive(&app, photo).await;
    let mut warm = from_data(lit(&json!({ "temperature": 60.0, "contrast": 5.0 })));
    warm["masks"] = json!([{ "circle": { "centre": [0.5, 0.5], "radii": [0.2, 0.2], "feather": 50.0 },
        "adjustments": { "temperature": -40.0 } }]);
    let mut first = set(photo, &warm);
    first["steps"] = json!([{ "edit": from_data(lit(&json!({ "temperature": 90.0 }))) }, { "edit": warm }]);
    first["keep"] = json!({ "name": "Evening" });
    applied(&app, &anna, &first).await;
    let cold = from_data(lit(&json!({ "temperature": -60.0 })));
    let mut no_mask = cold.clone();
    no_mask["masks"] = json!([]);
    let second = applied(&app, &anna, &set(photo, &no_mask)).await;
    assert_eq!(settings(&app, &anna, photo).await, cold, "nobody knows yet");
    let before = synced_to(&app, &anna).await;

    draw(&app, photo).await;
    let edit = shown(&app, &anna, photo).await["edit"].clone();
    assert_eq!((&edit["state"], &edit["settings"]["raw"]), (&json!("ready"), &Value::Null), "{edit}");
    assert!((temperature(&edit["settings"]) + ACTING_60).abs() < 1e-9, "{edit}");
    let page = app.send(request(Method::GET, &format!("/api/sync?after={before}")).session(&anna).empty()).await.json();
    assert_eq!(page["assets"][0]["edit"]["settings"], edit["settings"], "every app hears of it");

    // So are the states before, whatever a later version of the server makes of the data.
    app.sql("DELETE FROM light_origins", []).await;
    let uri = format!("/api/assets/{photo}/edits");
    let history = app.send(request(Method::GET, &uri).session(&anna).empty()).await.json();
    assert!(!history.to_string().contains("\"raw\""), "{history}");
    assert_eq!(temperature(&history["entries"][0]["steps"][0]["edit"]), 100.0, "a picture has no more");
    applied(&app, &anna, &json!({ "type": "undoPhotoEdit", "commandId": second })).await;
    let edit = shown(&app, &anna, photo).await;
    let settings = &edit["edit"]["settings"];
    assert!((temperature(settings) - ACTING_60).abs() < 1e-9, "{settings}");
    let there = temperature(settings) + temperature(&settings["masks"][0]);
    assert!((there - 20.0).abs() < 1e-9, "the mask had 60 - 40: {settings}");
    assert_eq!((&edit["versions"][0]["name"], &edit["versions"][0]["edit"]), (&json!("Evening"), settings));
}

/// The picture of the one RAW comes from its data in another way than that of the other, so what is found for one says
/// nothing about the other.
#[tokio::test]
async fn an_edit_of_the_same_raw_developed_in_another_way_keeps_the_data() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let dir = tempfile::tempdir().expect("temporary directory");
    let raw = fixtures::four_colored_raw(dir.path(), "a.dng");
    let warm = from_data(lit(&json!({ "temperature": 60.0 })));
    let mut photos = Vec::new();
    for (user, process) in [(&anna, 1), (&ben, 2)] {
        let photo = app.upload(user, "photo", &raw).await;
        derive(&app, photo).await;
        app.sql("UPDATE assets SET raw_process = ?1 WHERE id = ?2", (process, photo.to_string())).await;
        applied(&app, user, &set(photo, &warm)).await;
        photos.push(photo);
    }
    draw(&app, photos[0]).await;
    assert_eq!(settings(&app, &anna, photos[0]).await["raw"], Value::Null);
    assert_eq!(settings(&app, &ben, photos[1]).await, warm);
    draw(&app, photos[1]).await;
    assert_eq!(settings(&app, &ben, photos[1]).await["raw"], Value::Null);
}

#[tokio::test]
async fn an_edit_is_saved_from_the_picture_where_the_data_is_known_to_be_missing_or_of_no_use() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let phone = scene(&app, &anna, true).await;
    derive(&app, phone).await;
    let warm = from_data(lit(&json!({ "temperature": 60.0 })));
    applied(&app, &anna, &set(phone, &warm)).await;
    draw(&app, phone).await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [phone] })).await;
    let jpeg = photo(&app, &anna, 0).await;

    for photo in [phone, jpeg] {
        let mut change = set(photo, &warm);
        change["steps"] = json!([{ "edit": from_data(lit(&json!({ "temperature": 40.0 }))) }, { "edit": warm }]);
        applied(&app, &anna, &change).await;
        let saved = settings(&app, &anna, photo).await;
        assert_eq!(saved["raw"], Value::Null);
        assert!((temperature(&saved) - ACTING_60).abs() < 1e-9, "{saved}");
        // The app does not know yet that it was changed.
        let keep = json!({ "type": "keepPhotoVersion", "assetId": photo, "name": "Warm", "edit": warm });
        applied(&app, &anna, &keep).await;
        let shown = shown(&app, &anna, photo).await;
        assert_eq!(shown["versions"][0]["edit"], saved);
        draw(&app, photo).await;
        assert_eq!(self::shown(&app, &anna, photo).await["edit"]["state"], json!("ready"));
    }
}

/// The light and colour of one photo given to others.
#[tokio::test]
async fn what_is_copied_does_the_same_to_photos_with_a_raw_and_without() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let raw = scene(&app, &anna, false).await;
    derive(&app, raw).await;
    let jpeg = photo(&app, &anna, 0).await;
    let paste = |start: u8, adjustments: &Value| {
        json!({ "type": "adjustPhotos", "assetIds": [raw, jpeg], "adjustments": adjustments, "strength": 100.0,
            "mode": "replace", "raw": start })
    };
    let own = json!({ "temperature": 60.0, "contrast": 5.0 });
    // The style that is in it goes along.
    let mut change = paste(1, &own);
    change["style"] = json!({ "adjustments": { "temperature": 80.0, "contrast": 10.0 }, "strength": 50.0,
        "own": { "temperature": 40.0 }, "fitted": { "temperature": 80.0, "contrast": 10.0 } });
    applied(&app, &anna, &change).await;
    assert_eq!(settings(&app, &anna, raw).await, from_data(lit(&own)));
    let plain = shown(&app, &anna, jpeg).await["edit"].clone();
    assert_eq!(plain["settings"]["raw"], Value::Null);
    assert!((temperature(&plain["settings"]) - ACTING_60).abs() < 1e-9, "{plain}");
    let style: EditStyle = serde_json::from_value(plain["style"].clone()).expect("a style");
    assert!((style.result().temperature - ACTING_60).abs() < 1e-9, "{plain}");
    assert_eq!(style.adjustments.temperature, 80.0, "the preset itself stays as it is");

    // The other way round, a photo that starts from its data goes on doing so.
    applied(&app, &anna, &paste(0, &json!({ "temperature": 90.0 }))).await;
    let from_raw = settings(&app, &anna, raw).await;
    assert_eq!(from_raw["raw"], json!(1));
    assert!((acting(&from_raw) - 90.0).abs() < 1e-9, "{from_raw}");
    assert_eq!(settings(&app, &anna, jpeg).await, lit(&json!({ "temperature": 90.0 })));

    // One that has other light on a mask, made of the picture, goes on with that.
    let mut masked = lit(&json!({}));
    masked["raw"] = json!(0);
    masked["masks"] = json!([{ "circle": { "centre": [0.5, 0.5], "radii": [0.2, 0.2], "feather": 50.0 },
        "adjustments": { "temperature": 30.0 } }]);
    applied(&app, &anna, &set(raw, &masked)).await;
    applied(&app, &anna, &paste(1, &own)).await;
    let from_picture = settings(&app, &anna, raw).await;
    assert_eq!(from_picture["raw"], Value::Null);
    assert!((temperature(&from_picture) - ACTING_60).abs() < 1e-9, "{from_picture}");
    assert_eq!(temperature(&from_picture["masks"][0]), 30.0);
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
    applied(&app, &anna, &set(raw, &from_data(lit(&json!({ "temperature": 60.0 }))))).await;
    let group = group(&app, "similar", &[raw, sent]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [raw, sent], "keepAssetId": sent });
    applied(&app, &anna, &merge).await;
    let taken_over = settings(&app, &anna, sent).await;
    assert_eq!(taken_over["raw"], Value::Null);
    assert!((temperature(&taken_over) - ACTING_60).abs() < 1e-9, "{taken_over}");
    let uri = format!("/api/assets/{sent}/edits");
    let history = app.send(request(Method::GET, &uri).session(&anna).empty()).await.json();
    assert!(!history.to_string().contains("\"raw\""), "{history}");
}
