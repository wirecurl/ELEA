//! Edits of photos through the API, drawn with the real media tools.

use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode, header};
use elea_protocol::SubjectKind::{self, Sky, Subject};
use image::GenericImageView;
use serde_json::{Value, json};
use uuid::Uuid;

use super::tests::{command, command_with, shown};
use crate::api::album_links::tests::{album, link};
use crate::api::assets::tests::move_to;
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::{BarePhoto, BareVideo, Derive, DrawEdit, Job, run_now};
use crate::storage::Sha256;
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

/// The colours of a photo's quarters: top left, top right, bottom left, bottom right.
const PHOTO: [&str; 4] = ["red", "green", "blue", "white"];
const PHOTO_SIZE: (u32, u32) = (320, 240);
const TURNED: [&str; 4] = ["blue", "red", "white", "green"];

/// A photo whose quarters are [`PHOTO`]; `seed` makes its file another one.
pub(in crate::api) fn quarters(dir: &Path, seed: u32) -> PathBuf {
    let path = dir.join(format!("quarters-{seed}.jpg"));
    let picture = image::RgbImage::from_fn(PHOTO_SIZE.0, PHOTO_SIZE.1, |x, y| match (x < 160, y < 120) {
        (true, true) => image::Rgb([255, 0, 0]),
        (false, true) => image::Rgb([0, 255, 0]),
        (true, false) => image::Rgb([0, 0, 255]),
        (false, false) => image::Rgb([255, 255, 255]),
    });
    picture.save(&path).expect("a photo");
    if seed > 0 {
        fixtures::tag(&path, &[&format!("-Comment={seed}")]);
    }
    path
}

/// A photo of the user with its renditions made.
pub(in crate::api) async fn photo(app: &TestApp, session: &Session, seed: u32) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(session, "photo", &quarters(dir.path(), seed)).await;
    derive(app, asset).await;
    asset
}

/// A photo with its renditions made whose colours are a usual mix, darker to the left. The brighter, the higher
/// `light`, 0 to 1.
pub(in crate::api) async fn scene(app: &TestApp, session: &Session, light: f32) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("scene.jpg");
    let picture = image::Rgb32FImage::from_fn(PHOTO_SIZE.0, PHOTO_SIZE.1, |x, y| {
        let part = |place: u32, side: u32| f32::from(u16::try_from(place * 100 / side).expect("a percentage")) / 100.0;
        let (across, down) = (part(x, PHOTO_SIZE.0), part(y, PHOTO_SIZE.1));
        let grey = light * (0.15 + 0.85 * across);
        let tint = if (x / 40 + y / 40) % 3 == 0 { [1.0, 0.8, 0.55] } else { [0.75, 0.95, 1.0 - 0.3 * down] };
        image::Rgb(tint.map(|channel| grey * channel))
    });
    image::DynamicImage::from(picture).into_rgb8().save(&path).expect("a photo");
    fixtures::tag(&path, &[&format!("-Comment={}", Uuid::now_v7())]);
    let asset = app.upload(session, "photo", &path).await;
    derive(app, asset).await;
    asset
}

pub(super) async fn derive(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
}

pub(in crate::api) async fn draw(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
}

async fn queued(app: &TestApp) -> i64 {
    app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'draw_edit' AND state = 'queued'", []).await
}

pub(in crate::api) fn edit(quarter_turns: u8, crop: (f64, f64, f64, f64)) -> Value {
    let (left, top, width, height) = crop;
    json!({
        "mirrored": false, "quarterTurns": quarter_turns, "straighten": 0.0,
        "crop": { "left": left, "top": top, "width": width, "height": height },
    })
}

pub(in crate::api) fn turned(quarter_turns: u8) -> Value {
    edit(quarter_turns, (0.0, 0.0, 1.0, 1.0))
}

pub(in crate::api) fn set(asset: Uuid, edit: &Value) -> Value {
    json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit })
}

pub(in crate::api) async fn applied(app: &TestApp, session: &Session, change: &Value) -> Uuid {
    let id = Uuid::now_v7();
    let response = command_with(app, session, id, change).await;
    assert_eq!(response.status, StatusCode::OK, "{change}: {:?}", response.body);
    id
}

async fn undo(app: &TestApp, session: &Session, id: Uuid) -> TestResponse {
    command(app, session, &json!({ "type": "undoPhotoEdit", "commandId": id })).await
}

pub(super) async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

/// The size of a picture and the colours of its quarters.
pub(in crate::api) fn picture(response: &TestResponse) -> ((u32, u32), [&'static str; 4]) {
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let picture = image::load_from_memory(&response.body).expect("a picture");
    let (width, height) = picture.dimensions();
    let colour = |x: u32, y: u32| match picture.get_pixel(x, y).0.map(|level| level > 128) {
        [true, true, true, _] => "white",
        [true, false, false, _] => "red",
        [false, true, false, _] => "green",
        [false, false, true, _] => "blue",
        _ => "other",
    };
    let ((left, right), (top, bottom)) = ((width / 4, width * 3 / 4), (height / 4, height * 3 / 4));
    ((width, height), [colour(left, top), colour(right, top), colour(left, bottom), colour(right, bottom)])
}

async fn thumbnail(app: &TestApp, session: &Session, asset: Uuid) -> ((u32, u32), [&'static str; 4]) {
    picture(&get(app, session, &format!("/api/assets/{asset}/thumbnail")).await)
}

/// What sync says of the asset.
async fn synced(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let page = get(app, session, "/api/sync").await.json();
    let assets = page["assets"].as_array().expect("assets");
    assets.iter().find(|found| found["id"] == json!(asset)).expect("the asset").clone()
}

#[tokio::test]
async fn an_edit_is_shown_once_it_is_drawn_and_a_reset_brings_back_what_was_there() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let (before, before_synced) = (shown(&app, &anna, asset).await, synced(&app, &anna, asset).await);
    let cursor = get(&app, &anna, "/api/sync").await.json()["cursor"].as_str().expect("a cursor").to_owned();
    let settings = edit(1, (0.0, 0.0, 0.5, 1.0));

    applied(&app, &anna, &set(asset, &settings)).await;

    let waiting = shown(&app, &anna, asset).await;
    assert_eq!(waiting["edit"], json!({ "settings": settings, "style": null, "state": "pending", "rendering": null }));
    assert_eq!((&waiting["width"], &waiting["resources"]), (&before["width"], &before["resources"]));
    assert_eq!(thumbnail(&app, &anna, asset).await, (PHOTO_SIZE, PHOTO), "the photo stays until the edit is drawn");
    assert_eq!(queued(&app).await, 1);

    draw(&app, asset).await;

    let edited = shown(&app, &anna, asset).await;
    let rendering = &edited["edit"]["rendering"];
    let id = rendering["id"].as_str().expect("an id");
    assert_eq!(
        (&edited["edit"]["state"], &rendering["width"], &rendering["height"]),
        (&json!("ready"), &json!(120), &json!(320))
    );
    assert_eq!((&edited["width"], &edited["height"]), (&json!(120), &json!(320)));
    assert_eq!(edited["resources"], before["resources"], "the files are the same");
    let changes = get(&app, &anna, &format!("/api/sync?after={cursor}")).await.json();
    let row = &changes["assets"][0];
    assert_eq!((&row["width"], &row["height"], &row["edit"]), (&json!(120), &json!(320), &edited["edit"]));
    assert_ne!(row["thumbhash"], before_synced["thumbhash"]);
    assert_eq!(row["primaryResourceId"], before["primaryResourceId"]);
    let bucket = get(&app, &anna, "/api/timeline/buckets?scope=all").await.json()[0].clone();
    assert_eq!(bucket["aspects"], "J");
    let month = bucket["month"].as_str().expect("a month");
    let listed = get(&app, &anna, &format!("/api/timeline?scope=all&month={month}")).await.json()[0].clone();
    assert_eq!((&listed["aspectRatio"], &listed["thumbhash"]), (&json!(120.0 / 320.0), &row["thumbhash"]));

    let half = ["blue", "blue", "white", "white"];
    assert_eq!(thumbnail(&app, &anna, asset).await, ((120, 320), half));
    assert_eq!(picture(&get(&app, &anna, &format!("/api/assets/{asset}/preview?v=1")).await), ((120, 320), half));
    let unedited = get(&app, &anna, &format!("/api/assets/{asset}/thumbnail?unedited=true")).await;
    assert_eq!(picture(&unedited), (PHOTO_SIZE, PHOTO));
    let full = get(&app, &anna, &format!("/api/assets/{asset}/resources/{id}/original")).await;
    assert_eq!(picture(&full), ((120, 320), half));
    assert_eq!(rendering["size"], json!(full.body.len()));
    assert_eq!(full.headers[header::CONTENT_TYPE], "image/jpeg");
    assert!(full.headers[header::CONTENT_DISPOSITION].to_str().expect("text").contains("-edited.jpg"));
    let original = before["primaryResourceId"].as_str().expect("an id");
    let file = get(&app, &anna, &format!("/api/assets/{asset}/resources/{original}/original")).await;
    assert_eq!(picture(&file), (PHOTO_SIZE, PHOTO));

    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;

    assert_eq!(shown(&app, &anna, asset).await, before, "at once, without any drawing");
    assert_eq!(synced(&app, &anna, asset).await, before_synced);
    assert_eq!(thumbnail(&app, &anna, asset).await, (PHOTO_SIZE, PHOTO));
    draw(&app, asset).await;
    let gone = get(&app, &anna, &format!("/api/assets/{asset}/resources/{id}/original")).await;
    assert_eq!(error(&gone), (StatusCode::NOT_FOUND, "resource_not_found".to_owned()));
    let files = std::fs::read_dir(app.state().derived().asset_dir(asset)).expect("a directory").count();
    assert_eq!(files, 2, "the drawn files went");
}

#[tokio::test]
async fn an_older_picture_is_sent_again_after_a_reset() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let base = app.state().derived().path(asset, Rendition::Thumbnail);
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(base)
        .and_then(|file| file.set_modified(hour_ago))
        .expect("an older file");
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let uri = format!("/api/assets/{asset}/thumbnail");
    let edited = get(&app, &anna, &uri).await.headers[header::LAST_MODIFIED].to_str().expect("a date").to_owned();
    let again = async || {
        let asked = request(Method::GET, &uri).session(&anna).header(header::IF_MODIFIED_SINCE, &edited).empty();
        app.send(asked).await
    };
    assert_eq!(again().await.status, StatusCode::NOT_MODIFIED);

    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;

    assert_eq!(picture(&again().await), (PHOTO_SIZE, PHOTO));
}

#[tokio::test]
async fn a_picture_made_in_the_same_second_is_sent_to_those_who_hold_another() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let uri = format!("/api/assets/{asset}/thumbnail");
    let now = std::time::SystemTime::now();
    let held = async |of: PathBuf| {
        std::fs::File::options().write(true).open(of).and_then(|file| file.set_modified(now)).expect("a file");
        let response = get(&app, &anna, &uri).await;
        [header::ETAG, header::LAST_MODIFIED].map(|name| response.headers[name].to_str().expect("text").to_owned())
    };
    let [tag, modified] = held(app.state().derived().path(asset, Rendition::Thumbnail)).await;
    let asking = async |tag: &str| {
        let asked = request(Method::GET, &uri).session(&anna);
        let asked = asked.header(header::IF_NONE_MATCH, tag).header(header::IF_MODIFIED_SINCE, &modified);
        app.send(asked.empty()).await
    };
    let same = asking(&tag).await;
    assert_eq!((same.status, same.body.len()), (StatusCode::NOT_MODIFIED, 0));

    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let drawn = shown(&app, &anna, asset).await["edit"]["rendering"]["id"].as_str().and_then(|id| id.parse().ok());
    let edited = app.state().derived().edited_path(asset, drawn.expect("an id"), Some(Rendition::Thumbnail));
    let [turned, same_second] = held(edited).await;
    assert_eq!((turned == tag, same_second == modified), (false, true));

    assert_eq!(picture(&asking(&tag).await).1, TURNED);
    assert_eq!(asking(&turned).await.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn apps_from_before_edits_find_the_edited_picture_among_the_files() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let original = synced(&app, &anna, asset).await["resources"][0]["id"].clone();
    applied(&app, &anna, &set(asset, &turned(1))).await;
    assert_eq!(synced(&app, &anna, asset).await["resources"].as_array().map(Vec::len), Some(1));
    draw(&app, asset).await;

    let row = synced(&app, &anna, asset).await;
    let (files, rendering) = (row["resources"].as_array().expect("files"), &row["edit"]["rendering"]);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["id"], original);
    assert_eq!((&files[1]["id"], &files[1]["role"]), (&rendering["id"], &json!("fullSizePhoto")));
    assert_eq!(
        (&files[1]["width"], &files[1]["height"], &files[1]["size"]),
        (&json!(240), &json!(320), &rendering["size"])
    );
    assert_ne!(files[1]["sha256"], files[0]["sha256"], "a phone must not take its own file for it");

    app.sql("UPDATE assets SET display = 'raw'", []).await;
    let file = synced(&app, &anna, asset).await["resources"][1].clone();
    assert_eq!((&file["role"], &file["cameraRaw"]), (&json!("alternatePhoto"), &json!(true)), "in the RAW's place");

    let hashes = json!({ "sha256": [files[0]["sha256"], files[1]["sha256"]] });
    let confirmed = app.send(request(Method::POST, "/api/uploads/confirm").session(&anna).json(&hashes)).await;
    assert_eq!(confirmed.status, StatusCode::OK, "{:?}", confirmed.body);
    let text = String::from_utf8_lossy(&confirmed.body).into_owned();
    assert!(text.contains(files[0]["sha256"].as_str().expect("a hash")), "{text}");
    assert!(!text.contains(files[1]["sha256"].as_str().expect("a hash")), "no phone may delete a file for it: {text}");
}

#[tokio::test]
async fn numbers_that_make_no_sense_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let with = |field: &str, value: Value| {
        let mut edit = turned(0);
        edit[field] = value;
        edit
    };
    for wrong in [
        turned(4),
        with("straighten", json!(45.1)),
        with("straighten", json!(-46)),
        with("perspective", json!({ "vertical": 100.1 })),
        with("perspective", json!({ "vertical": 10 })),
        edit(0, (-0.1, 0.0, 0.5, 0.5)),
        edit(0, (0.6, 0.0, 0.5, 1.0)),
        edit(0, (0.0, 0.0, 1.0, 0.0)),
        edit(0, (0.0, 0.0, 0.1, 0.1)),
        edit(0, (0.0, 0.0, 1.0, -1.0)),
    ] {
        let response = command(&app, &anna, &set(asset, &wrong)).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()), "{wrong}");
    }
    for malformed in [
        with("exposure", json!(1)),
        with("quarterTurns", json!(-1)),
        with("quarterTurns", json!(1.5)),
        with("straighten", json!(null)),
        with("perspective", json!(10)),
        with("perspective", json!({ "vertical": null })),
        with("perspective", json!({ "aspect": 1 })),
        with("crop", json!({ "left": 0, "top": 0, "width": 1 })),
        with("crop", json!({ "left": 0, "top": 0, "width": 1, "height": 1, "right": 1 })),
    ] {
        let response = command(&app, &anna, &set(asset, &malformed)).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()), "{malformed}");
    }
    for quarters in [0, 4] {
        let response =
            command(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": quarters })).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()));
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM edits", []).await, 0);
    assert_eq!(app.query_i64("SELECT count(*) FROM edit_history", []).await, 0);
}

/// The lower half of the photo shrinks away from the sides. All colours stay in its quarters.
fn tilted() -> Value {
    let mut edit = edit(0, (0.07, 0.0, 0.86, 0.86));
    edit["perspective"] = json!({ "vertical": 60.0 });
    edit
}

#[tokio::test]
async fn a_perspective_is_drawn_and_goes_with_the_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let settings = async |asset: Uuid| shown(&app, &anna, asset).await["edit"]["settings"].clone();

    let saved = applied(&app, &anna, &set(asset, &tilted())).await;
    assert_eq!(settings(asset).await, tilted());
    draw(&app, asset).await;
    let full = shown(&app, &anna, asset).await["edit"]["rendering"].clone();
    assert_eq!((&full["width"], &full["height"]), (&json!(275), &json!(206)));
    let response = get(&app, &anna, &format!("/api/assets/{asset}/preview")).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").into_rgb8();
    let is = |x: u32, y: u32, colour: [bool; 3]| picture.get_pixel(x, y).0.map(|level| level > 128) == colour;
    let (right, bottom) = (picture.width() - 3, picture.height() - 3);
    assert!(is(2, 2, [true, false, false]) && is(right, 2, [false, true, false]), "no corner is empty");
    assert!(is(2, bottom, [false, false, true]) && is(right, bottom, [true; 3]));
    // The middle of the photo stays where it was, which is below the middle of the crop.
    let middle = picture.height() * 120 / 206;
    assert!(is(20, middle - 6, [true, false, false]) && is(20, middle + 6, [false, false, true]));

    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    let turned_since = settings(asset).await;
    assert_eq!(
        (&turned_since["perspective"], &turned_since["quarterTurns"]),
        (&json!({ "vertical": 60.0 }), &json!(1)),
        "an app that turns it need not know"
    );
    draw(&app, asset).await;
    assert_eq!(thumbnail(&app, &anna, asset).await.1, TURNED);

    applied(&app, &anna, &adjust(&[asset], &json!({ "exposure": 1.0 }), "replace")).await;
    assert_eq!(settings(asset).await["perspective"], json!({ "vertical": 60.0 }), "light and colour leave it alone");
    let history = history(&app, &anna, asset).await;
    assert_eq!(history[0]["edit"], tilted());
    assert_eq!(settings(other).await, Value::Null);
    let undone = undo(&app, &anna, saved).await;
    assert_eq!(undone.status, StatusCode::OK);
}

/// What each app sends that was made before there was a perspective, and what the photo had before.
#[tokio::test]
async fn an_app_that_does_not_know_a_perspective_cannot_take_it_away_by_accident() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &tilted())).await;
    let web = r#"{"type":"setPhotoEdit","assetId":"ASSET","edit":{"mirrored":false,"quarterTurns":0,"straighten":0,
        "crop":{"left":0.07,"top":0,"width":0.86,"height":0.86},"adjustments":{"exposure":0.5}},
        "steps":[{"edit":{"mirrored":false,"quarterTurns":0,"straighten":0,
        "crop":{"left":0.07,"top":0,"width":0.86,"height":0.86},"adjustments":{"exposure":0.5}}}]}"#;
    let desktop = r#"{"type":"setPhotoEdit","assetId":"ASSET","edit":{"mirrored":true,"quarterTurns":0,
        "straighten":0.0,"crop":{"left":0.0,"top":0.0,"width":1.0,"height":1.0}},"style":null,
        "steps":[{"edit":{"mirrored":true,"quarterTurns":0,"straighten":0.0,
        "crop":{"left":0.0,"top":0.0,"width":1.0,"height":1.0}},"style":null,"name":null}]}"#;
    let android = r#"{"type":"setPhotoEdit","assetId":"ASSET","edit":{"mirrored":false,"quarterTurns":0,
        "straighten":2.5,"crop":{"left":0.1,"top":0.1,"width":0.8,"height":0.8}},
        "steps":[{"edit":{"mirrored":false,"quarterTurns":0,"straighten":2.5,
        "crop":{"left":0.1,"top":0.1,"width":0.8,"height":0.8}}}]}"#;
    let sent = |body: &str| -> Value {
        serde_json::from_str(&body.replace("ASSET", &asset.to_string())).expect("a body as an app sends it")
    };
    for body in [web, desktop, android] {
        let response = command(&app, &anna, &sent(body)).await;
        assert_eq!(error(&response), (StatusCode::CONFLICT, "picture_changed".to_owned()), "{body}");
        assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], tilted(), "nothing changed");
    }

    // One that knows of it takes it away with an empty one, which is not kept. The steps need not say so.
    let mut without = edit(0, (0.1, 0.1, 0.8, 0.8));
    let kept = without.clone();
    without["perspective"] = json!({});
    let mut change = set(asset, &without);
    change["steps"] = json!([{ "edit": tilted() }, { "edit": kept }]);
    applied(&app, &anna, &change).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], kept);
    let steps = history(&app, &anna, asset).await[1]["steps"].clone();
    assert_eq!((&steps[0]["edit"], &steps[1]["edit"]), (&tilted(), &kept));
    applied(&app, &anna, &sent(web)).await;

    // To take away all of an edit is what the user asked for, however the app says it.
    for body in [set(asset, &turned(0)), json!({ "type": "resetPhotoEdit", "assetIds": [asset] })] {
        applied(&app, &anna, &set(asset, &tilted())).await;
        applied(&app, &anna, &body).await;
        assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null, "{body}");
    }
    let mut empty = turned(0);
    empty["perspective"] = json!({ "vertical": 0 });
    applied(&app, &anna, &set(asset, &tilted())).await;
    applied(&app, &anna, &set(asset, &empty)).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
}

#[tokio::test]
async fn videos_trashed_photos_and_those_of_others_are_not_edited() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (asset, trashed) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
    let turn = |assets: &[Uuid]| json!({ "type": "turnPhotos", "assetIds": assets, "quarterTurns": 1 });

    for (session, change, status, code) in [
        (&anna, set(video, &turned(1)), StatusCode::CONFLICT, "not_a_photo"),
        (&anna, turn(&[asset, video]), StatusCode::CONFLICT, "not_a_photo"),
        (&anna, set(trashed, &turned(1)), StatusCode::CONFLICT, "asset_trashed"),
        (&anna, turn(&[asset, trashed]), StatusCode::CONFLICT, "asset_trashed"),
        (&anna, json!({ "type": "resetPhotoEdit", "assetIds": [trashed] }), StatusCode::CONFLICT, "asset_trashed"),
        (&ben, set(asset, &turned(1)), StatusCode::NOT_FOUND, "assets_not_found"),
        (&ben, turn(&[asset]), StatusCode::NOT_FOUND, "assets_not_found"),
    ] {
        assert_eq!(error(&command(&app, session, &change).await), (status, code.to_owned()), "{change}");
    }
    let refused = command(&app, &anna, &turn(&[asset, video])).await.json();
    assert_eq!(refused["assetIds"], json!([video]));
    assert_eq!(app.query_i64("SELECT count(*) FROM edits", []).await, 0, "all or none");
}

#[tokio::test]
async fn photos_are_turned_on_top_of_their_edits_and_an_undo_gives_each_its_own_back() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (plain, cropped) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let crop = edit(0, (0.5, 0.0, 0.5, 0.5));
    applied(&app, &anna, &set(cropped, &crop)).await;
    let turn = json!({ "type": "turnPhotos", "assetIds": [plain, cropped], "quarterTurns": 1 });

    let id = applied(&app, &anna, &turn).await;

    for asset in [plain, cropped] {
        draw(&app, asset).await;
    }
    assert_eq!(thumbnail(&app, &anna, plain).await, ((240, 320), TURNED));
    assert_eq!(thumbnail(&app, &anna, cropped).await, ((120, 160), ["green"; 4]), "the part it showed, turned");
    for _ in 0..3 {
        applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [plain], "quarterTurns": 1 })).await;
    }
    assert_eq!(shown(&app, &anna, plain).await["edit"], Value::Null, "four quarters are none");

    let response = undo(&app, &anna, id).await;

    assert_eq!(response.status, StatusCode::OK);
    assert_eq!(shown(&app, &anna, cropped).await["edit"]["settings"], crop);
    assert_eq!(error(&undo(&app, &anna, id).await), (StatusCode::NOT_FOUND, "photo_edit_not_found".to_owned()));
}

#[tokio::test]
async fn an_undo_reaches_the_trash_and_leaves_out_what_is_deleted() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (kept, trashed) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let (deleted, edited_since) = (photo(&app, &anna, 2).await, photo(&app, &anna, 3).await);
    let all = [kept, trashed, deleted, edited_since];
    let id = applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": all, "quarterTurns": 1 })).await;
    for asset in all {
        draw(&app, asset).await;
    }
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed, deleted] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [deleted] })).await;
    applied(&app, &anna, &set(edited_since, &turned(2))).await;

    let response = undo(&app, &anna, id).await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(shown(&app, &anna, kept).await["edit"], Value::Null);
    assert_eq!(shown(&app, &anna, edited_since).await["edit"]["settings"], turned(2));
    draw(&app, trashed).await;
    applied(&app, &anna, &json!({ "type": "restore", "assetIds": [trashed] })).await;
    assert_eq!(shown(&app, &anna, trashed).await["edit"], Value::Null);
    assert_eq!(thumbnail(&app, &anna, trashed).await, (PHOTO_SIZE, PHOTO), "it comes back as it was before the edit");
}

#[tokio::test]
async fn a_photo_undone_to_an_earlier_edit_in_the_trash_is_drawn_by_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    let id = applied(&app, &anna, &set(asset, &turned(2))).await;
    draw(&app, asset).await;
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;

    assert_eq!(undo(&app, &anna, id).await.status, StatusCode::OK);
    draw(&app, asset).await;

    applied(&app, &anna, &json!({ "type": "restore", "assetIds": [asset] })).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], turned(1));
    assert_eq!(thumbnail(&app, &anna, asset).await, ((240, 320), TURNED));
}

#[tokio::test]
async fn an_undo_leaves_out_what_its_user_no_longer_sees_and_does_not_tell_it_from_deleted() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (stays, leaves, deleted) =
        (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await, photo(&app, &anna, 2).await);
    move_to(&app, &anna, &[stays, leaves, deleted], "shared").await;
    let turn = |assets: &[Uuid]| json!({ "type": "turnPhotos", "assetIds": assets, "quarterTurns": 1 });
    let both = applied(&app, &ben, &turn(&[stays, leaves])).await;
    let taken_back = applied(&app, &ben, &turn(&[leaves])).await;
    let of_deleted = applied(&app, &ben, &turn(&[deleted])).await;
    move_to(&app, &anna, &[leaves], "personal").await;
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [deleted] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [deleted] })).await;

    assert_eq!(undo(&app, &ben, both).await.status, StatusCode::OK);

    assert_eq!(shown(&app, &ben, stays).await["edit"], Value::Null);
    assert_eq!(shown(&app, &anna, leaves).await["edit"]["settings"], turned(2), "nobody else's photo changes");
    for (command, photo) in [(taken_back, "taken back"), (of_deleted, "deleted")] {
        assert_eq!(undo(&app, &ben, command).await.status, StatusCode::OK, "nothing to undo: {photo}");
    }

    move_to(&app, &anna, &[leaves], "shared").await;
    assert_eq!(undo(&app, &ben, taken_back).await.status, StatusCode::OK, "seen again, it can still be undone");
    assert_eq!(undo(&app, &ben, both).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &anna, leaves).await["edit"], Value::Null);
}

#[tokio::test]
async fn an_undo_leaves_the_later_edit_of_another_member_alone() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    move_to(&app, &anna, &[asset], "shared").await;
    let settings = async || shown(&app, &ben, asset).await["edit"]["settings"].clone();
    let annas = applied(&app, &anna, &set(asset, &turned(1))).await;
    let bens = applied(&app, &ben, &set(asset, &turned(2))).await;
    assert_eq!(settings().await, turned(2), "the last writer wins, for everyone");
    assert_eq!(error(&undo(&app, &ben, annas).await), (StatusCode::NOT_FOUND, "photo_edit_not_found".to_owned()));

    assert_eq!(undo(&app, &anna, annas).await.status, StatusCode::OK);
    assert_eq!(settings().await, turned(2), "the later edit stays");

    assert_eq!(undo(&app, &ben, bens).await.status, StatusCode::OK);
    assert_eq!(settings().await, Value::Null, "and its undo leads back to before both");
}

#[tokio::test]
async fn the_picture_drawn_last_is_shown_whole_until_the_next_one_is_drawn() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let of = |shown: &Value| ["width", "height", "thumbhash"].map(|field| shown[field].clone());
    let taken = shown(&app, &anna, asset).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let first = shown(&app, &anna, asset).await;
    assert_ne!(first["thumbhash"], taken["thumbhash"]);

    applied(&app, &anna, &set(asset, &edit(0, (0.0, 0.0, 0.5, 1.0)))).await;

    let waiting = shown(&app, &anna, asset).await;
    assert_eq!(waiting["edit"]["state"], "pending");
    assert_eq!(of(&waiting), of(&first), "size and thumbhash are those of the picture that is served");
    assert_eq!(of(&synced(&app, &anna, asset).await), of(&first));
    assert_eq!(thumbnail(&app, &anna, asset).await, ((240, 320), TURNED));
    let job = "SELECT count(*) FROM jobs WHERE kind = 'draw_edit' AND priority < 0";
    assert_eq!(app.query_i64(job, []).await, 1, "somebody waits for it");

    draw(&app, asset).await;

    let second = shown(&app, &anna, asset).await;
    assert_eq!((&second["width"], &second["height"]), (&json!(160), &json!(240)));
    assert_ne!(second["thumbhash"], first["thumbhash"]);
    assert_eq!(of(&synced(&app, &anna, asset).await), of(&second));
}

#[tokio::test]
async fn an_undo_of_the_same_picture_shows_it_without_drawing_it_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let drawn = shown(&app, &anna, asset).await["edit"].clone();
    let id = applied(&app, &anna, &set(asset, &turned(2))).await;
    let between = shown(&app, &anna, asset).await["edit"].clone();
    assert_eq!((&between["state"], &between["rendering"]), (&json!("pending"), &drawn["rendering"]));

    undo(&app, &anna, id).await;

    assert_eq!(shown(&app, &anna, asset).await["edit"], drawn);
    draw(&app, asset).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"], drawn);
}

#[tokio::test]
async fn an_edit_that_cannot_be_drawn_says_so_keeps_the_picture_and_can_be_tried_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let drawn = shown(&app, &anna, asset).await["edit"]["rendering"].clone();
    let sha256 = app.query_text("SELECT sha256 FROM blobs").await.parse().expect("a hash");
    let original = app.state().storage().original_path(sha256);
    let bytes = std::fs::read(&original).expect("the original");
    std::fs::remove_file(&original).expect("removed");
    applied(&app, &anna, &set(asset, &turned(2))).await;
    app.sql("DELETE FROM jobs", []).await;

    assert!(run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.is_err());

    let edit = shown(&app, &anna, asset).await["edit"].clone();
    assert_eq!((&edit["state"], &edit["rendering"]), (&json!("failed"), &drawn));
    assert_eq!(synced(&app, &anna, asset).await["edit"]["state"], "failed", "every client hears of it");
    assert_eq!(thumbnail(&app, &anna, asset).await, ((240, 320), TURNED));
    let files = std::fs::read_dir(app.state().derived().asset_dir(asset)).expect("a directory").count();
    assert_eq!(files, 5, "nothing is left of the attempt");

    std::fs::write(&original, bytes).expect("the original is back");
    applied(&app, &anna, &set(asset, &turned(2))).await;
    assert_eq!((shown(&app, &anna, asset).await["edit"]["state"].clone(), queued(&app).await), (json!("pending"), 1));
    draw(&app, asset).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["state"], "ready");
}

#[tokio::test]
async fn a_damaged_original_does_not_replace_the_picture() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let sha256 = app.query_text("SELECT sha256 FROM blobs").await.parse().expect("a hash");
    let dir = tempfile::tempdir().expect("temporary directory");
    let readable = fixtures::picture(dir.path(), "other.jpg", 1);
    std::fs::copy(readable, app.state().storage().original_path(sha256)).expect("damaged");
    applied(&app, &anna, &set(asset, &turned(1))).await;
    app.sql("DELETE FROM jobs", []).await;

    assert!(run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.is_err());

    let edit = shown(&app, &anna, asset).await["edit"].clone();
    assert_eq!((&edit["state"], &edit["rendering"]), (&json!("failed"), &Value::Null));
}

#[tokio::test]
async fn lost_pictures_are_drawn_again_when_somebody_asks_for_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    app.sql("DELETE FROM jobs", []).await;
    let first = shown(&app, &anna, asset).await["edit"]["rendering"]["id"].as_str().expect("an id").to_owned();
    std::fs::remove_dir_all(app.state().derived().asset_dir(asset)).expect("lost");

    for uri in [format!("/api/assets/{asset}/thumbnail"), format!("/api/assets/{asset}/resources/{first}/original")] {
        assert_eq!(error(&get(&app, &anna, &uri).await), (StatusCode::NOT_FOUND, "not_ready".to_owned()));
    }

    assert_eq!(queued(&app).await, 1);
    draw(&app, asset).await;
    assert_eq!(thumbnail(&app, &anna, asset).await, ((240, 320), TURNED));
    app.sql("DELETE FROM jobs", []).await;
    derive(&app, asset).await;
    assert_eq!(queued(&app).await, 1, "a photo that shows another file has its edit drawn from that");
}

#[tokio::test]
async fn a_photo_cropped_on_a_phone_has_that_size_everywhere_and_can_be_cropped_further() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let original = quarters(dir.path(), 0);
    let cropped = dir.path().join("cropped.jpg");
    image::open(&original).expect("the photo").crop_imm(60, 20, 200, 100).save(&cropped).expect("a crop");
    let asset = app.upload_from_app(&token, "photo", "L1/001", &original).await;
    derive(&app, asset).await;
    let album = album(&app, &anna, &[asset]).await;
    let (_, link) = link(&app, &anna, album, &json!({})).await;
    let everywhere = async || {
        let bucket = get(&app, &anna, "/api/timeline/buckets?scope=all").await.json()[0].clone();
        let month = format!("/api/timeline?scope=all&month={}", bucket["month"].as_str().expect("a month"));
        let visited = app.send(request(Method::GET, &format!("/api/public/links/{link}/assets")).empty()).await.json();
        let rows = [shown(&app, &anna, asset).await, synced(&app, &anna, asset).await, visited["assets"][0].clone()];
        let sizes = rows.map(|row| (row["width"].clone(), row["height"].clone()));
        assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
        let [(width, height), ..] = sizes;
        let ratio = get(&app, &anna, &month).await.json()[0]["aspectRatio"].clone();
        (width, height, ratio)
    };
    let size = |width: u32, height: u32| (json!(width), json!(height), json!(f64::from(width) / f64::from(height)));
    assert_eq!(everywhere().await, size(320, 240));
    let cursor = get(&app, &anna, "/api/sync").await.json()["cursor"].as_str().expect("a cursor").to_owned();

    app.upload_from_app(&token, "fullSizePhoto", "L1/001", &cropped).await;

    assert_eq!(everywhere().await, size(200, 100));
    let changes = get(&app, &anna, &format!("/api/sync?after={cursor}")).await.json();
    assert_eq!(changes["assets"][0]["width"], 200, "clients that were up to date hear of it");
    derive(&app, asset).await;
    assert_eq!(thumbnail(&app, &anna, asset).await.0, (200, 100));

    applied(&app, &anna, &set(asset, &edit(0, (0.0, 0.0, 0.5, 1.0)))).await;
    assert_eq!(everywhere().await, size(200, 100), "until the edit is drawn");
    draw(&app, asset).await;
    assert_eq!(everywhere().await, size(100, 100));
    assert_eq!(thumbnail(&app, &anna, asset).await.0, (100, 100));

    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert_eq!(everywhere().await, size(200, 100), "back to the crop of the phone");
}

#[tokio::test]
async fn a_visitor_of_a_link_never_gets_what_an_edit_took_away() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let asset = app.live_photo(&token).await;
    derive(&app, asset).await;
    let album = album(&app, &anna, &[asset]).await;
    let (_, link) = link(&app, &anna, album, &json!({ "allowDownloads": true })).await;
    let visit = async |what: &str| {
        let uri = format!("/api/public/links/{link}/assets{what}");
        app.send(request(Method::GET, &uri).empty()).await
    };
    let of_asset = |what: &str| format!("/{asset}/{what}");
    let files = ["thumbnail", "preview", "original"];
    assert_eq!(visit("").await.json()["assets"][0]["livePhoto"], true);
    run_now(app.state(), Job::BareVideo(BareVideo { asset })).await.expect("made");
    assert_eq!(visit(&of_asset("video?codecs=h264")).await.status, StatusCode::OK);

    let crop = edit(0, (0.0, 0.0, 0.5, 1.0));
    applied(&app, &anna, &set(asset, &crop)).await;

    let listed = visit("").await.json()["assets"][0].clone();
    assert_eq!((&listed["livePhoto"], &listed["thumbhash"]), (&json!(false), &Value::Null));
    for file in files {
        assert_eq!(error(&visit(&of_asset(file)).await), (StatusCode::NOT_FOUND, "not_ready".to_owned()), "{file}");
    }
    assert_eq!(visit(&of_asset("video?codecs=")).await.error(), "video_not_found");

    draw(&app, asset).await;
    assert_eq!(visit(&of_asset("original")).await.error(), "not_ready");
    run_now(app.state(), Job::BarePhoto(BarePhoto { asset })).await.expect("made");

    let listed = visit("").await.json()["assets"][0].clone();
    assert_eq!((&listed["width"], &listed["livePhoto"]), (&json!(160), &json!(false)));
    assert_ne!(listed["thumbhash"], Value::Null);
    for file in files {
        for query in ["", "?unedited=true"] {
            assert_eq!(picture(&visit(&of_asset(&format!("{file}{query}"))).await).0, (160, 240), "{file}{query}");
        }
    }
    let saved = visit(&of_asset("original")).await;
    assert_eq!(saved.headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(saved.headers[header::CONTENT_DISPOSITION], "attachment; filename=\"photo.jpg\"");
    assert_eq!(visit(&of_asset("video?codecs=")).await.error(), "video_not_found");

    applied(&app, &anna, &set(asset, &edit(0, (0.0, 0.0, 0.3, 1.0)))).await;
    assert_eq!(visit("").await.json()["assets"][0]["thumbhash"], Value::Null);
    for file in files {
        assert_eq!(visit(&of_asset(file)).await.error(), "not_ready", "not the wider picture from before: {file}");
    }
}

#[tokio::test]
async fn an_edited_live_photo_stands_still_until_it_is_reset() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let asset = app.live_photo(&token).await;
    derive(&app, asset).await;
    let moves = async || {
        let (detail, row) = (shown(&app, &anna, asset).await, synced(&app, &anna, asset).await);
        assert_eq!(detail["livePhoto"], row["livePhoto"]);
        detail["livePhoto"] == true
    };
    assert!(moves().await);
    applied(&app, &anna, &set(asset, &turned(1))).await;
    assert!(moves().await, "until the edit is drawn");
    draw(&app, asset).await;
    assert!(!moves().await);
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert!(moves().await);
}

#[tokio::test]
async fn faces_move_with_the_photo_and_none_is_lost() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    for (id, left) in [("left", 0.125), ("right", 0.75)] {
        app.sql(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               created_at, seq) \
             SELECT ?1, id, library_id, ?2, 0.25, 0.125, 0.25, 40, 1, 1, 'm', 0, seq FROM assets",
            (if id == "left" { Uuid::from_u128(1) } else { Uuid::from_u128(2) }.to_string(), left),
        )
        .await;
    }
    let boxes = async || {
        let faces = shown(&app, &anna, asset).await["faces"].clone();
        let number = |face: &Value, field: &str| face[field].as_f64().expect("a number");
        let faces = faces.as_array().expect("faces").iter().map(|face| {
            let box_of =
                ["left", "top", "width", "height"].map(|field| (number(face, field) * 1000.0).round() / 1000.0);
            (face["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()).expect("an id").as_u128(), box_of)
        });
        faces.collect::<Vec<_>>()
    };
    let before = boxes().await;
    assert_eq!(before, [(1, [0.125, 0.25, 0.125, 0.25]), (2, [0.75, 0.25, 0.125, 0.25])]);
    let cursor = get(&app, &anna, "/api/sync").await.json()["cursor"].as_str().expect("a cursor").to_owned();

    let mut mirrored = edit(0, (0.0, 0.0, 0.5, 1.0));
    mirrored["mirrored"] = json!(true);
    applied(&app, &anna, &set(asset, &mirrored)).await;
    assert_eq!(boxes().await, before);
    draw(&app, asset).await;

    assert_eq!(boxes().await, [(2, [0.25, 0.25, 0.25, 0.25]), (1, [1.0, 0.25, 0.0, 0.25])], "one is cut away");
    let page = get(&app, &anna, &format!("/api/sync?after={cursor}")).await.json();
    let synced: Vec<_> = page["faces"].as_array().expect("faces").iter().map(|face| face["left"].clone()).collect();
    assert_eq!(synced.len(), 2, "every client hears of the new places");
    assert!(synced.contains(&json!(1.0)) && synced.contains(&json!(0.25)), "{synced:?}");

    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert_eq!(boxes().await, before);
}

#[tokio::test]
async fn a_merge_takes_an_edit_over_that_fits_the_kept_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let merge = async |kept: Uuid, other: Uuid| {
        let group = group(&app, "similar", &[kept, other]).await;
        applied(
            &app,
            &anna,
            &json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept }),
        )
        .await;
    };
    let (kept, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    // Not drawn yet: the merge comes in between.
    applied(&app, &anna, &set(other, &turned(1))).await;
    app.sql("DELETE FROM jobs", []).await;

    merge(kept, other).await;

    assert_eq!(shown(&app, &anna, kept).await["edit"]["settings"], turned(1));
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'draw_edit'", []).await, 1);
    draw(&app, kept).await;
    draw(&app, other).await;
    assert_eq!(thumbnail(&app, &anna, kept).await, ((240, 320), TURNED));
    let late = command(&app, &anna, &set(other, &turned(2))).await;
    assert_eq!(error(&late), (StatusCode::CONFLICT, "asset_trashed".to_owned()), "the edit came too late");

    let (own, other) = (photo(&app, &anna, 2).await, photo(&app, &anna, 3).await);
    applied(&app, &anna, &set(own, &turned(3))).await;
    applied(&app, &anna, &set(other, &turned(1))).await;
    merge(own, other).await;
    assert_eq!(shown(&app, &anna, own).await["edit"]["settings"], turned(3), "the kept photo's own edit stays");

    let (wide, other) = (photo(&app, &anna, 4).await, photo(&app, &anna, 5).await);
    app.sql("UPDATE assets SET width = 400 WHERE id = ?1", [wide.to_string()]).await;
    applied(&app, &anna, &set(other, &turned(1))).await;
    merge(wide, other).await;
    assert_eq!(shown(&app, &anna, wide).await["edit"], Value::Null, "one of another shape was cut differently");
}

#[tokio::test]
async fn moves_keep_the_edit_and_copies_get_it_drawn_from_their_own_file() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    move_to(&app, &anna, &[asset], "shared").await;
    assert_eq!(thumbnail(&app, &ben, asset).await, ((240, 320), TURNED));

    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);

    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let copy = copies[0]["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()).expect("a copy");
    assert_ne!(copy, asset);
    assert_eq!((&copies[0]["edit"]["settings"], &copies[0]["edit"]["state"]), (&turned(1), &json!("pending")));
    app.sql("DELETE FROM jobs", []).await;
    derive(&app, copy).await;
    assert_eq!(queued(&app).await, 1);
    draw(&app, copy).await;
    assert_eq!(thumbnail(&app, &ben, copy).await, ((240, 320), TURNED));
    applied(&app, &ben, &json!({ "type": "resetPhotoEdit", "assetIds": [copy] })).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["state"], "ready", "the two are edited apart");
}

/// The entries of a photo's history as action, author, turn of its quarters and whether it was undone.
async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Value> {
    let response = get(app, session, &format!("/api/assets/{asset}/edits")).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.json()["entries"].as_array().expect("entries").clone()
}

fn brief(entries: &[Value]) -> Vec<Value> {
    let brief = |entry: &Value| {
        json!([entry["action"], entry["author"]["name"], entry["edit"]["quarterTurns"], entry["undone"]])
    };
    entries.iter().map(brief).collect()
}

#[tokio::test]
async fn everything_done_to_a_photo_stays_in_its_history() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let carla = app.sign_up("carla", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    assert_eq!(history(&app, &anna, asset).await, [] as [Value; 0]);
    applied(&app, &anna, &set(asset, &turned(1))).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    move_to(&app, &anna, &[asset], "shared").await;
    applied(&app, &ben, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    let mut warm = adjust(&[asset], &json!({ "temperature": 20.0 }), "style");
    warm["name"] = json!("  Warm ");
    let styled = applied(&app, &anna, &warm).await;
    applied(&app, &ben, &adjust(&[asset], &json!({ "tint": 5.0 }), "replace")).await;
    applied(&app, &ben, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    // Going back is a new edit.
    let back = applied(&app, &anna, &set(asset, &turned(1))).await;
    undo(&app, &anna, back).await;
    app.sql("DELETE FROM commands", []).await;
    assert_eq!(undo(&app, &anna, styled).await.status, StatusCode::OK, "however long ago");

    let entries = history(&app, &ben, asset).await;

    assert_eq!(
        brief(&entries),
        [
            json!(["edited", "anna", 1, false]),
            json!(["turned", "ben", 2, false]),
            json!(["styled", "anna", 2, true]),
            json!(["copied", "ben", 2, false]),
            json!(["reset", "ben", null, false]),
            json!(["edited", "anna", 1, true]),
            json!(["undone", "anna", null, false]),
        ],
        "the same edit again is none, and the later edits of others stay"
    );
    assert_eq!((&entries[2]["name"], &entries[3]["name"]), (&json!("Warm"), &Value::Null));
    assert_eq!(entries[2]["edit"]["adjustments"], json!({ "temperature": 20.0 }));
    assert_eq!(entries[0]["steps"], json!([]));
    assert!(entries[0]["createdAt"].as_str().is_some_and(|at| at.ends_with('Z')));
    for (session, uri) in
        [(&carla, format!("/api/assets/{asset}/edits")), (&anna, format!("/api/assets/{}/edits", Uuid::now_v7()))]
    {
        let response = get(&app, session, &uri).await;
        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }
    let nobody = app.send(request(Method::GET, &format!("/api/assets/{asset}/edits")).empty()).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn undoing_edits_one_after_the_other_leads_back_to_the_photo_as_taken() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let mut edits = Vec::new();
    for quarters in 1..=3 {
        edits.push(applied(&app, &anna, &set(asset, &turned(quarters))).await);
    }
    let settings = async || shown(&app, &anna, asset).await["edit"]["settings"]["quarterTurns"].clone();
    for (edit, before) in edits.iter().zip([json!(3), json!(3), json!(null)]) {
        assert_eq!(undo(&app, &anna, *edit).await.status, StatusCode::OK);
        assert_eq!(settings().await, before);
        let again = undo(&app, &anna, *edit).await;
        assert_eq!(error(&again), (StatusCode::NOT_FOUND, "photo_edit_not_found".to_owned()));
    }
    let same = applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert_eq!(undo(&app, &anna, same).await.status, StatusCode::OK, "it changed nothing, and neither does its undo");
    assert_eq!(history(&app, &anna, asset).await.len(), 4);
}

fn stepped(asset: Uuid, count: u32, first: f64) -> Value {
    let steps: Vec<Value> = (0..count)
        .map(|step| {
            let mut edit = turned(0);
            edit["adjustments"] = json!({ "contrast": first + f64::from(step) * 0.25 });
            json!({ "edit": edit })
        })
        .collect();
    let mut change = set(asset, &steps[steps.len() - 1]["edit"]);
    change["steps"] = json!(steps);
    change
}

#[tokio::test]
async fn the_steps_in_the_editor_are_kept_with_the_edit() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let mut change = stepped(asset, 3, 10.0);
    change["steps"][1]["name"] = json!("Warm");
    applied(&app, &anna, &change).await;
    let mut single = stepped(asset, 1, 50.0);
    single["steps"][0]["name"] = json!("Cold");
    applied(&app, &anna, &single).await;

    let entries = history(&app, &anna, asset).await;
    let steps = entries[0]["steps"].as_array().expect("steps");
    let contrast = |step: &Value| step["edit"]["adjustments"]["contrast"].clone();
    assert_eq!(steps.iter().map(contrast).collect::<Vec<_>>(), [json!(10.0), json!(10.25), json!(10.5)]);
    assert_eq!((&steps[1]["name"], steps[0].get("name")), (&json!("Warm"), None));
    assert_eq!(
        (&entries[1]["steps"], &entries[1]["name"]),
        (&json!([]), &json!("Cold")),
        "one step is the edit itself"
    );

    let refused = async |change: &Value| error(&command(&app, &anna, change).await);
    let bad = |code: &str| (StatusCode::BAD_REQUEST, code.to_owned());
    let mut other = stepped(asset, 2, 0.0);
    other["edit"]["quarterTurns"] = json!(1);
    assert_eq!(refused(&other).await, bad("invalid_request"), "the last step is what is saved");
    assert_eq!(refused(&stepped(asset, 201, 0.0)).await, bad("invalid_request"));
    let mut wrong = stepped(asset, 2, 0.0);
    wrong["steps"][0]["edit"]["adjustments"]["contrast"] = json!(101);
    assert_eq!(refused(&wrong).await, bad("invalid_edit"));
    wrong["steps"][0]["edit"]["adjustments"] = json!({ "look": { "name": "none", "strength": 1 } });
    assert_eq!(refused(&wrong).await, bad("unknown_look"));
    wrong["steps"][0]["edit"]["adjustments"] = json!({ "later": 1 });
    assert_eq!(refused(&wrong).await, bad("invalid_request"));
    let mut named = stepped(asset, 2, 0.0);
    named["steps"][0]["name"] = json!(" ");
    assert_eq!(refused(&named).await, bad("invalid_preset_name"));
    assert_eq!(history(&app, &anna, asset).await.len(), 2);
}

#[tokio::test]
async fn too_many_steps_are_thinned_in_earlier_edits_and_nothing_saved_is_lost() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    for save in 0..7 {
        applied(&app, &anna, &stepped(asset, 200, if save % 2 == 0 { 0.0 } else { -50.0 })).await;
    }

    let entries = history(&app, &anna, asset).await;

    let counts: Vec<usize> = entries.iter().map(|entry| entry["steps"].as_array().map_or(0, Vec::len)).collect();
    assert_eq!(counts, [100, 100, 100, 100, 200, 200, 200]);
    for (index, entry) in entries.iter().enumerate() {
        let contrast = if index % 2 == 0 { 49.75 } else { -0.25 };
        assert_eq!(entry["edit"]["adjustments"]["contrast"], json!(contrast));
        if let Some(last) = entry["steps"].as_array().and_then(|steps| steps.last()) {
            assert_eq!(last["edit"], entry["edit"]);
        }
    }
}

#[tokio::test]
async fn the_history_goes_with_copies_and_merges_and_ends_with_the_photo() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    let first = applied(&app, &anna, &set(asset, &turned(1))).await;
    applied(&app, &anna, &stepped(asset, 3, 1.0)).await;
    move_to(&app, &anna, &[asset], "shared").await;
    let whole = history(&app, &ben, asset).await;
    leave(&app, &ben, "everything").await;
    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let copy = copies[0]["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()).expect("a copy");
    let told = |entries: &[Value]| -> Vec<Value> {
        let without_id = |entry: &Value| {
            let mut entry = entry.clone();
            entry["id"] = Value::Null;
            entry
        };
        entries.iter().map(without_id).collect()
    };
    assert_eq!(told(&history(&app, &ben, copy).await), told(&whole));
    undo(&app, &anna, first).await;
    assert_eq!(told(&history(&app, &ben, copy).await), told(&whole), "an undo is of the photo it was made for");

    let (kept, other) = (photo(&app, &anna, 1).await, photo(&app, &anna, 2).await);
    applied(&app, &anna, &set(other, &turned(3))).await;
    let merge = async |kept: Uuid, other: Uuid| {
        let group = group(&app, "similar", &[kept, other]).await;
        let merge =
            json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
        applied(&app, &anna, &merge).await;
    };
    merge(kept, other).await;
    let took = [json!(["edited", "anna", 3, false]), json!(["takenOver", "anna", 3, false])];
    assert_eq!(brief(&history(&app, &anna, kept).await), took);
    let (own, other) = (photo(&app, &anna, 3).await, photo(&app, &anna, 4).await);
    applied(&app, &anna, &set(own, &turned(1))).await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [own] })).await;
    applied(&app, &anna, &set(other, &turned(2))).await;
    merge(own, other).await;
    assert_eq!(
        brief(&history(&app, &anna, own).await),
        [
            json!(["edited", "anna", 1, false]),
            json!(["reset", "anna", null, false]),
            json!(["takenOver", "anna", 2, false])
        ]
    );

    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [kept] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [kept] })).await;
    let left = app.query_i64("SELECT count(*) FROM edit_history WHERE asset_id = ?1", [kept.to_string()]).await;
    assert_eq!(left, 0);
}

pub(in crate::api) fn adjust(assets: &[Uuid], adjustments: &Value, mode: &str) -> Value {
    json!({
        "type": "adjustPhotos", "assetIds": assets, "adjustments": adjustments, "strength": 100, "mode": mode,
        "exact": true,
    })
}

/// The light and colour of a photo's edit.
async fn adjusted(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"]["adjustments"].clone()
}

#[tokio::test]
async fn light_and_colour_are_drawn_and_kept_apart_from_turning_and_cropping() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (one, two) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    applied(&app, &anna, &set(one, &edit(0, (0.0, 0.0, 0.5, 1.0)))).await;
    let grey = json!({ "saturation": -100.0, "exposure": -1.0 });

    let id = applied(&app, &anna, &adjust(&[one, two], &grey, "replace")).await;

    assert_eq!(shown(&app, &anna, one).await["edit"]["settings"]["crop"]["width"], json!(0.5));
    assert_eq!((adjusted(&app, &anna, one).await, adjusted(&app, &anna, two).await), (grey.clone(), grey.clone()));
    draw(&app, two).await;
    let response = get(&app, &anna, &format!("/api/assets/{two}/thumbnail")).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").to_rgb8();
    let [red, green, blue] = picture.get_pixel(40, 30).0.map(i16::from);
    assert!((red - green).abs() < 4 && (green - blue).abs() < 4 && red < 150, "{red} {green} {blue}");

    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [one, two], "quarterTurns": 1 })).await;
    assert_eq!(adjusted(&app, &anna, one).await, grey);
    assert_eq!(undo(&app, &anna, id).await.status, StatusCode::OK);
    assert_eq!(adjusted(&app, &anna, one).await, grey, "turned since, which a later undo leads back from");
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [one] })).await;
    assert_eq!(shown(&app, &anna, one).await["edit"], Value::Null);
}

#[tokio::test]
async fn detail_a_vignette_and_grain_are_kept_drawn_and_checked() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let settings = json!({
        "texture": 20.0, "clarity": -35.0, "dehaze": 100.0, "vignette": { "amount": 100.0 },
        "grain": { "amount": 10.0, "size": 0.0 },
    });

    applied(&app, &anna, &adjust(&[asset], &settings, "replace")).await;

    assert_eq!(adjusted(&app, &anna, asset).await, settings, "what is as it always is stays out");
    draw(&app, asset).await;
    let response = get(&app, &anna, &format!("/api/assets/{asset}/thumbnail")).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").to_luma8();
    let (corner, middle) = (picture.get_pixel(1, 1).0[0], picture.get_pixel(40, 30).0[0]);
    assert!(corner > middle.saturating_add(40), "{corner} {middle}");

    for (settings, code) in [
        (r#"{"texture":101}"#, "invalid_edit"),
        (r#"{"clarity":-100.5}"#, "invalid_edit"),
        (r#"{"dehaze":1e300}"#, "invalid_edit"),
        (r#"{"dehaze":1e999}"#, "invalid_request"),
        (r#"{"dehaze":NaN}"#, "invalid_request"),
        (r#"{"texture":null}"#, "invalid_request"),
        (r#"{"vignette":{"amount":-101}}"#, "invalid_edit"),
        (r#"{"vignette":{"amount":-10,"midpoint":-1}}"#, "invalid_edit"),
        (r#"{"vignette":{"amount":-10,"feather":101}}"#, "invalid_edit"),
        (r#"{"vignette":{"amount":-10,"roundness":-101}}"#, "invalid_edit"),
        (r#"{"vignette":{"amount":-10,"style":1}}"#, "invalid_request"),
        (r#"{"grain":{"amount":-1}}"#, "invalid_edit"),
        (r#"{"grain":{"amount":10,"size":101}}"#, "invalid_edit"),
        (r#"{"grain":{"amount":10,"roughness":-1}}"#, "invalid_edit"),
        (r#"{"grain":{"amount":10,"seed":1}}"#, "invalid_request"),
        (r#"{"grain":10}"#, "invalid_request"),
    ] {
        // Written by hand, as `json!` holds no number that is none.
        let command = adjust(&[asset], &json!("settings"), "replace").to_string().replace("\"settings\"", settings);
        let body = format!(r#"{{"id":"{}","command":{command}}}"#, Uuid::now_v7());
        let request = request(Method::POST, "/api/commands").session(&anna);
        let response = app.send(request.body("application/json", body)).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, code.to_owned()), "{settings}");
    }
    assert_eq!(adjusted(&app, &anna, asset).await, settings);
}

#[tokio::test]
async fn sharpness_and_noise_are_kept_drawn_and_checked() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let kept = json!({ "sharpness": { "amount": 60.0, "radius": 1.5 }, "noise": 40.0, "colorNoise": 25.0 });
    let mut sent = kept.clone();
    sent["sharpness"]["protection"] = json!(30);

    applied(&app, &anna, &adjust(&[asset], &sent, "replace")).await;

    assert_eq!(adjusted(&app, &anna, asset).await, kept, "what is as it always is stays out");
    draw(&app, asset).await;
    assert_eq!(get(&app, &anna, &format!("/api/assets/{asset}/thumbnail")).await.status, StatusCode::OK);
    applied(&app, &anna, &adjust(&[asset], &json!({ "contrast": 10.0 }), "style")).await;
    let mut styled = kept.clone();
    styled["contrast"] = json!(10.0);
    assert_eq!(adjusted(&app, &anna, asset).await, styled);

    for (settings, code) in [
        (r#"{"sharpness":{"amount":101}}"#, "invalid_edit"),
        (r#"{"sharpness":{"amount":-1}}"#, "invalid_edit"),
        (r#"{"sharpness":{"amount":10,"radius":0}}"#, "invalid_edit"),
        (r#"{"sharpness":{"amount":10,"radius":3.5}}"#, "invalid_edit"),
        (r#"{"sharpness":{"amount":10,"protection":-1}}"#, "invalid_edit"),
        (r#"{"sharpness":{"amount":10,"detail":5}}"#, "invalid_request"),
        (r#"{"sharpness":10}"#, "invalid_request"),
        (r#"{"noise":-1}"#, "invalid_edit"),
        (r#"{"noise":1e300}"#, "invalid_edit"),
        (r#"{"noise":1e999}"#, "invalid_request"),
        (r#"{"colorNoise":100.5}"#, "invalid_edit"),
        (r#"{"colorNoise":null}"#, "invalid_request"),
        (r#"{"colourNoise":10}"#, "invalid_request"),
    ] {
        let command = adjust(&[asset], &json!("settings"), "replace").to_string().replace("\"settings\"", settings);
        let body = format!(r#"{{"id":"{}","command":{command}}}"#, Uuid::now_v7());
        let request = request(Method::POST, "/api/commands").session(&anna);
        let response = app.send(request.body("application/json", body)).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, code.to_owned()), "{settings}");
    }
    assert_eq!(adjusted(&app, &anna, asset).await, styled);
}

#[tokio::test]
async fn a_style_keeps_the_exposure_and_a_copy_does_not() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &adjust(&[asset], &json!({ "exposure": 1.0, "contrast": 30.0 }), "replace")).await;

    let mut style = adjust(&[asset], &json!({ "saturation": 40.0 }), "style");
    style["strength"] = json!(50);
    let styled = applied(&app, &anna, &style).await;
    assert_eq!(adjusted(&app, &anna, asset).await, json!({ "exposure": 1.0, "contrast": 15.0, "saturation": 20.0 }));
    let look = json!({ "look": { "name": "ember", "strength": 60.0 } });
    applied(&app, &anna, &adjust(&[asset], &look, "style")).await;
    assert_eq!(adjusted(&app, &anna, asset).await["exposure"], json!(1.0));
    applied(&app, &anna, &adjust(&[asset], &json!({ "tint": 5.0 }), "replace")).await;
    assert_eq!(adjusted(&app, &anna, asset).await, json!({ "tint": 5.0 }));

    assert_eq!(undo(&app, &anna, styled).await.status, StatusCode::OK);
    assert_eq!(adjusted(&app, &anna, asset).await, json!({ "tint": 5.0 }), "a later change stays");
    applied(&app, &anna, &adjust(&[asset], &json!({}), "replace")).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null, "an edit that changes nothing is none");
}

#[tokio::test]
async fn light_and_colour_out_of_range_or_unknown_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let asset = photo(&app, &anna, 0).await;
    let refused = async |change: Value| error(&command(&app, &anna, &change).await);
    let bad = |code: &str| (StatusCode::BAD_REQUEST, code.to_owned());

    assert_eq!(refused(adjust(&[asset], &json!({ "exposure": 6 }), "replace")).await, bad("invalid_edit"));
    let mut strength = adjust(&[asset], &json!({ "exposure": 1 }), "replace");
    strength["strength"] = json!(101);
    assert_eq!(refused(strength).await, bad("invalid_edit"));
    let mut whole = turned(1);
    whole["adjustments"] = json!({ "contrast": -101 });
    assert_eq!(refused(set(asset, &whole)).await, bad("invalid_edit"));
    whole["adjustments"] = json!({ "later": 10 });
    assert_eq!(refused(set(asset, &whole)).await, bad("invalid_request"));
    assert_eq!(refused(adjust(&[asset], &json!({ "later": 10 }), "style")).await, bad("invalid_request"));
    assert_eq!(refused(adjust(&[], &json!({ "contrast": 10 }), "style")).await, bad("invalid_request"));
    for look in
        [json!({ "name": "none", "strength": 50 }), json!({ "name": "x", "lut": "0".repeat(64), "strength": 50 })]
    {
        assert_eq!(refused(adjust(&[asset], &json!({ "look": look }), "style")).await, bad("unknown_look"));
        whole["adjustments"] = json!({ "look": look });
        assert_eq!(refused(set(asset, &whole)).await, bad("unknown_look"));
    }
    let foreign = command(&app, &ben, &adjust(&[asset], &json!({ "contrast": 10 }), "style")).await;
    assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "assets_not_found".to_owned()));
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
}

#[tokio::test]
async fn the_maps_of_subjects_go_with_copies_and_merges_and_end_with_the_photo() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let file = Sha256::of(b"file");
    let keep = async |asset: Uuid, kind: SubjectKind, map: &'static [u8]| {
        let kept =
            app.store().write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, kind, "m", &file, Some(map))?));
        kept.await.expect("kept").expect("a map")
    };
    let has = async |asset: Uuid, kind: SubjectKind, map: &str| {
        let map = map.to_owned();
        app.store().read(move |conn| Ok::<_, Error>(db::subjects::has(conn, asset, kind, &map)?)).await.expect("read")
    };

    let asset = photo(&app, &anna, 0).await;
    let (first, second) = (keep(asset, Subject, b"first").await, keep(asset, Subject, b"second").await);
    let above = keep(asset, Sky, b"above").await;
    move_to(&app, &anna, &[asset], "shared").await;
    leave(&app, &ben, "everything").await;
    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let copy = copies[0]["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()).expect("a copy");
    assert!(has(copy, Subject, &first).await && has(copy, Subject, &second).await, "its history may name either");
    assert!(has(copy, Sky, &above).await && !has(copy, Subject, &above).await, "a sky stays one");
    for (kind, map) in [(Subject, second), (Sky, above)] {
        let found =
            app.store().read(move |conn| Ok::<_, Error>(db::subjects::found(conn, copy, kind, "m", &file)?)).await;
        assert_eq!(found.expect("read"), Some(Some(map)));
    }

    let (kept, other) = (photo(&app, &anna, 1).await, photo(&app, &anna, 2).await);
    let (own, taken) = (keep(kept, Subject, b"own").await, keep(other, Subject, b"taken").await);
    let above = keep(other, Sky, b"above").await;
    applied(&app, &anna, &set(other, &turned(3))).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    assert!(has(kept, Subject, &own).await && has(kept, Subject, &taken).await, "the edit it took over may name it");
    assert!(has(kept, Sky, &above).await);

    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [kept] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [kept] })).await;
    let left = "SELECT (SELECT count(*) FROM subject_maps WHERE asset_id = ?1) \
        + (SELECT count(*) FROM subject_findings WHERE asset_id = ?1)";
    assert_eq!(app.query_i64(left, [kept.to_string()]).await, 0);
}
