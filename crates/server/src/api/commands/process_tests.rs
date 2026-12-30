//! How exposures change light through the API: edits from before there were two ways keep theirs whatever is done to them,
//! and a new exposure takes the new one.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{adjust, applied, draw, edit, photo, scene, set, turned};
use super::tests::{command, shown};
use crate::testing::{Session, TestApp, request};

fn with(name: &str, value: Value, mut edit: Value) -> Value {
    edit[name] = value;
    edit
}

/// Lays all of a style on photos, fitted to each unless it is `exact`.
fn lay(assets: &[Uuid], style: &Value, exact: bool) -> Value {
    with("exact", json!(exact), adjust(assets, style, "style"))
}

fn exposed_mask(exposure: f64) -> Value {
    json!([{ "gradient": { "from": [0.0, 0.2], "to": [0.0, 0.4] }, "adjustments": { "exposure": exposure } }])
}

async fn settings(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"].clone()
}

async fn adjusted(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    settings(app, session, asset).await["adjustments"].clone()
}

async fn style(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["style"].clone()
}

/// The largest channel anywhere in the picture the photo shows.
async fn brightest(app: &TestApp, session: &Session, asset: Uuid) -> u8 {
    let uri = format!("/api/assets/{asset}/preview");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").into_rgb8();
    picture.into_raw().into_iter().max().expect("pixels")
}

#[tokio::test]
async fn an_edit_from_before_shows_the_same_after_it_was_turned_and_cropped() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [old, new] = [scene(&app, &anna, 1.0).await, scene(&app, &anna, 1.0).await];
    let exposure = json!({ "exposure": -1.5 });
    let newer = json!({ "exposure": -1.5, "process": 2 });
    applied(&app, &anna, &set(old, &with("adjustments", exposure.clone(), turned(0)))).await;
    applied(&app, &anna, &set(new, &with("adjustments", newer.clone(), turned(0)))).await;
    for asset in [old, new] {
        draw(&app, asset).await;
    }
    let before = brightest(&app, &anna, old).await;
    let other = brightest(&app, &anna, new).await;
    assert!(other > before + 20, "{other} should be another than {before}");

    let cropped = edit(0, (0.5, 0.0, 0.5, 1.0));
    applied(&app, &anna, &set(old, &with("adjustments", exposure.clone(), cropped))).await;
    draw(&app, old).await;

    assert_eq!(adjusted(&app, &anna, old).await, exposure);
    let after = brightest(&app, &anna, old).await;
    assert!(after.abs_diff(before) < 3, "{after} was {before}");
    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [old, new], "quarterTurns": 1 })).await;
    assert_eq!((adjusted(&app, &anna, old).await, adjusted(&app, &anna, new).await), (exposure, newer));
}

#[tokio::test]
async fn a_style_brings_a_new_exposure_unless_the_photo_or_a_preset_has_an_old_one() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [plain, old, masked] =
        [scene(&app, &anna, 0.3).await, scene(&app, &anna, 0.3).await, scene(&app, &anna, 0.3).await];
    applied(&app, &anna, &set(old, &with("adjustments", json!({ "exposure": 0.2 }), turned(0)))).await;
    applied(&app, &anna, &set(masked, &with("masks", exposed_mask(1.0), turned(0)))).await;
    let photos = [plain, old, masked];
    let process = async |asset: Uuid| {
        let adjustments = adjusted(&app, &anna, asset).await;
        assert!(adjustments["exposure"].as_f64().is_some_and(|exposure| exposure > 0.0), "{adjustments}");
        assert_eq!(style(&app, &anna, asset).await["fitted"]["process"], adjustments["process"]);
        adjustments["process"].clone()
    };

    // The correction is nothing but fitted.
    applied(&app, &anna, &lay(&photos, &json!({}), false)).await;
    assert_eq!((process(plain).await, process(old).await, process(masked).await), (json!(2), Value::Null, Value::Null));
    let preset = json!({ "exposure": 0.7, "contrast": 5.0 });
    for exact in [true, false] {
        applied(&app, &anna, &lay(&photos, &preset, exact)).await;
        for asset in photos {
            assert_eq!(process(asset).await, Value::Null, "one from before");
        }
    }
    let newer = json!({ "exposure": 0.7, "contrast": 5.0, "process": 2 });
    applied(&app, &anna, &lay(&photos, &newer, true)).await;
    assert_eq!((process(plain).await, process(old).await), (json!(2), json!(2)), "it takes the place of the other");
    assert_eq!(process(masked).await, Value::Null, "to which that of the mask is added");
    applied(&app, &anna, &lay(&photos, &newer, false)).await;
    assert_eq!((process(plain).await, process(old).await), (json!(2), Value::Null), "both are added");
}

#[tokio::test]
async fn light_and_colour_that_are_pasted_bring_their_way_along_but_follow_the_masks() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [plain, masked] = [photo(&app, &anna, 0).await, photo(&app, &anna, 1).await];
    let new_masks = with("adjustments", json!({ "process": 2 }), with("masks", exposed_mask(1.0), turned(0)));
    applied(&app, &anna, &set(masked, &new_masks)).await;
    assert_eq!(settings(&app, &anna, masked).await["adjustments"], json!({ "process": 2 }));

    applied(&app, &anna, &adjust(&[plain, masked], &json!({ "exposure": -1.0 }), "replace")).await;
    assert_eq!(adjusted(&app, &anna, plain).await, json!({ "exposure": -1.0 }));
    assert_eq!(adjusted(&app, &anna, masked).await, json!({ "exposure": -1.0, "process": 2 }));
    applied(&app, &anna, &adjust(&[plain, masked], &json!({}), "replace")).await;
    assert_eq!(shown(&app, &anna, plain).await["edit"], Value::Null);
    assert_eq!(settings(&app, &anna, masked).await, new_masks, "the mask is as it was");
}

/// What an app from before 12 sends: it draws old exposures as they are and leaves words it does not know where they are.
#[tokio::test]
async fn an_app_that_knows_one_way_only_goes_on_with_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let adjust = async |adjustments: Value| {
        applied(&app, &anna, &set(asset, &with("adjustments", adjustments, turned(1)))).await;
        settings(&app, &anna, asset).await
    };
    assert_eq!(adjust(json!({ "exposure": 1.0 })).await["adjustments"], json!({ "exposure": 1.0 }));
    let both = json!({ "exposure": 1.0, "process": 2 });
    assert_eq!(adjust(both.clone()).await["adjustments"], both);
    assert_eq!(adjust(json!({ "process": 2 })).await, turned(1), "the last exposure is gone");

    // Of a style it only changes the strength.
    let laid = |strength: f64, adjustments: Value| {
        let style = json!({ "strength": strength, "fitted": { "exposure": 1.0, "process": 2 } });
        with("style", style, set(asset, &with("adjustments", adjustments, turned(1))))
    };
    applied(&app, &anna, &laid(50.0, json!({ "exposure": 0.5, "process": 2 }))).await;
    applied(&app, &anna, &laid(0.0, json!({ "process": 2 }))).await;
    assert_eq!(settings(&app, &anna, asset).await, turned(1));
    assert_eq!(style(&app, &anna, asset).await["fitted"], both);
    let refused = command(&app, &anna, &laid(50.0, json!({ "exposure": 0.5 }))).await;
    assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()));
}

#[tokio::test]
async fn a_way_nobody_knows_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    for process in [json!(0), json!(1), json!(3), json!(2.5), json!("2"), Value::Null] {
        let adjustments = json!({ "exposure": 1.0, "process": process });
        let refused = command(&app, &anna, &set(asset, &with("adjustments", adjustments, turned(0)))).await;
        assert_eq!(
            (refused.status, refused.error()),
            (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
            "{process}"
        );
    }
}
