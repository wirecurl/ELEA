//! Red eyes through the API: they get dark whatever else is done to the photo, no app loses them by accident, and
//! without them everything is as it was.

use std::path::Path;

use axum::http::{Method, StatusCode};
use elea_retouch::{EYE_RADII, Picture, find_eye};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, derive, draw, photo, set, turned};
use super::tests::{command, shown};
use crate::testing::{Session, TestApp, fixtures, request};

/// Where the pupils of [`face`] are, and how large.
const PUPILS: [[f64; 2]; 2] = [[210.0, 220.0], [410.0, 224.0]];
const RADIUS: f64 = 9.0;

/// Skin with two eyes, whose pupils are red but for a glint.
fn face() -> image::RgbImage {
    image::RgbImage::from_fn(640, 480, |x, y| {
        let far = |[left, top]: [f64; 2]| (f64::from(x) + 0.5 - left).hypot(f64::from(y) + 0.5 - top) / RADIUS;
        let far = far(PUPILS[0]).min(far(PUPILS[1]));
        image::Rgb(match far {
            ..0.25 => [250, 250, 250],
            ..1.0 => [200, 40, 44],
            ..1.8 => [84, 60, 44],
            ..2.8 => [226, 214, 208],
            _ => [214, 170, 148],
        })
    })
}

/// The eyes as an app finds them in the file.
fn eyes() -> Value {
    let picture = Picture::of_bytes((640, 480), 3, face().as_raw()).expect("as many pixels as it says");
    let eyes = PUPILS.map(|at| {
        let Ok(eye) = find_eye(&picture, at.map(|at| (at + 3.0) / 640.0), 0.02, EYE_RADII[1]);
        let eye = eye.expect("a red pupil");
        json!({ "at": eye.at, "radius": eye.radius, "least": eye.least })
    });
    json!(eyes)
}

fn with_eyes(mut edit: Value) -> Value {
    edit["eyes"] = eyes();
    edit
}

async fn bytes(app: &TestApp, session: &Session, uri: &str) -> Vec<u8> {
    let response = app.send(request(Method::GET, uri).session(session).empty()).await;
    assert_eq!(response.status, StatusCode::OK, "{uri}");
    response.body.to_vec()
}

/// The photo as every device shows it, and its original.
async fn all(app: &TestApp, session: &Session, asset: Uuid) -> [Vec<u8>; 3] {
    let resource = shown(app, session, asset).await["resources"][0]["id"].as_str().expect("an id").to_owned();
    [
        bytes(app, session, &format!("/api/assets/{asset}/thumbnail")).await,
        bytes(app, session, &format!("/api/assets/{asset}/preview")).await,
        bytes(app, session, &format!("/api/assets/{asset}/resources/{resource}/original")).await,
    ]
}

/// How many pixels of a picture are clearly red, and how many are of the glints.
fn red_and_white(picture: &[u8]) -> (usize, usize) {
    let picture = image::load_from_memory(picture).expect("a picture").into_rgb8();
    let count = |is: fn([u16; 3]) -> bool| picture.pixels().filter(|pixel| is(pixel.0.map(u16::from))).count();
    (
        count(|[red, green, blue]| red > 110 && red > 2 * green.max(blue)),
        count(|[red, green, blue]| red.min(green).min(blue) > 235),
    )
}

async fn uploaded(app: &TestApp, session: &Session, path: &Path) -> Uuid {
    let asset = app.upload(session, "photo", path).await;
    derive(app, asset).await;
    asset
}

#[tokio::test]
async fn pupils_get_dark_in_any_edit_and_without_it_every_byte_is_as_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let jpeg = dir.path().join("face.jpg");
    let mut file = std::fs::File::create(&jpeg).expect("writable");
    face().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95)).expect("written");
    let raw = fixtures::raw_around(dir.path(), "face.dng", &jpeg);
    let mut bent = turned(3);
    bent["mirrored"] = json!(true);
    bent["straighten"] = json!(3.0);
    bent["crop"] = json!({ "left": 0.1, "top": 0.1, "width": 0.8, "height": 0.8 });
    bent["perspective"] = json!({ "vertical": 10.0 });
    let mut lit = turned(0);
    lit["adjustments"] =
        json!({ "exposure": 0.3, "temperature": 15.0, "clarity": 20.0, "sharpness": { "amount": 30.0 } });
    for path in [&jpeg, &raw] {
        let asset = uploaded(&app, &anna, path).await;
        let before = all(&app, &anna, asset).await;
        assert!(red_and_white(&before[1]).0 > 200, "{} red pixels", red_and_white(&before[1]).0);
        for edit in [turned(0), turned(1), lit.clone(), bent.clone()] {
            applied(&app, &anna, &set(asset, &with_eyes(edit.clone()))).await;
            draw(&app, asset).await;
            let (red, white) = red_and_white(&all(&app, &anna, asset).await[1]);
            assert!(red < 10 && white >= 4, "{red} red and {white} white pixels with {edit}");
        }

        applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
        assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
        assert!(all(&app, &anna, asset).await == before, "{}", path.display());
    }
}

/// What an app sends that was made before eyes could be darkened.
#[tokio::test]
async fn an_app_that_does_not_know_red_eyes_cannot_bring_them_back_by_accident() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &with_eyes(turned(0)))).await;
    let mut older = turned(1);
    older["retouch"] = json!([]);
    let response = command(&app, &anna, &set(asset, &older)).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "picture_changed".to_owned()));
    let settings = async || shown(&app, &anna, asset).await["edit"]["settings"].clone();
    assert_eq!(settings().await, with_eyes(turned(0)), "nothing changed");

    // What such an app does without sending the whole edit leaves them alone.
    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    let adjust = json!({ "type": "adjustPhotos", "assetIds": [asset], "adjustments": { "exposure": 1.0 },
        "strength": 100.0, "mode": "replace" });
    applied(&app, &anna, &adjust).await;
    assert_eq!(settings().await["eyes"], eyes());

    let mut without = turned(1);
    without["eyes"] = json!([]);
    applied(&app, &anna, &set(asset, &without)).await;
    assert_eq!(settings().await, turned(1));
}

/// The photo is 1 wide and 0.75 high.
#[tokio::test]
async fn eyes_that_may_not_be_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let eye = |x: f64, y: f64, radius: f64, least: f64| json!({ "at": [x, y], "radius": radius, "least": least });
    let good = eye(0.5, 0.5, 0.01, 2.0);
    let invalid = [
        json!(vec![&good; 101]),
        json!([eye(1.1, 0.5, 0.01, 2.0)]),
        json!([eye(0.5, 0.9, 0.01, 2.0)]),
        json!([eye(0.5, 0.5, 0.0, 2.0)]),
        json!([eye(0.5, 0.5, 0.06, 2.0)]),
        json!([eye(0.5, 0.5, 0.01, 0.0)]),
        json!([eye(0.5, 0.5, 0.01, 21.0)]),
    ];
    let malformed = [
        json!(null),
        json!({}),
        json!([null]),
        json!([{ "at": [0.5, 0.5], "radius": 0.01 }]),
        json!([{ "at": [0.5], "radius": 0.01, "least": 2.0 }]),
        json!([{ "at": [0.5, 0.5], "radius": 0.01, "least": 2.0, "animal": true }]),
    ];
    for (code, all) in [("invalid_edit", invalid.as_slice()), ("invalid_request", &malformed)] {
        for wrong in all {
            let mut edit = turned(0);
            edit["eyes"] = wrong.clone();
            let mut with_step = set(asset, &turned(1));
            with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
            for change in [set(asset, &edit), with_step] {
                let response = command(&app, &anna, &change).await;
                assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{wrong}");
            }
        }
    }
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
    let mut edit = turned(0);
    edit["eyes"] = json!([good]);
    applied(&app, &anna, &set(asset, &edit)).await;
}
