//! Looks and presets laid on photos: exchanged for others, and their strength.

use axum::http::{Method, StatusCode};
use elea_protocol::{Adjustments, EditStyle};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, scene, set, turned};
use super::tests::{command, shown};
use crate::api::assets::tests::move_to;
use crate::api::libraries::tests::shared_with;
use crate::testing::{Session, TestApp, TestResponse, request};

fn look(name: &str) -> Value {
    json!({ "look": { "name": name, "strength": 100.0 } })
}

/// Lays a style on photos.
fn lay(assets: &[Uuid], style: &Value, strength: f64) -> Value {
    json!({
        "type": "adjustPhotos", "assetIds": assets, "adjustments": style, "strength": strength, "mode": "style",
        "name": "A name",
    })
}

async fn edit(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"].clone()
}

async fn style(app: &TestApp, session: &Session, asset: Uuid) -> EditStyle {
    let style = edit(app, session, asset).await["style"].clone();
    serde_json::from_value(style).expect("a style")
}

async fn adjustments(app: &TestApp, session: &Session, asset: Uuid) -> Adjustments {
    let settings = edit(app, session, asset).await["settings"]["adjustments"].clone();
    if settings.is_null() { Adjustments::default() } else { serde_json::from_value(settings).expect("adjustments") }
}

async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Value> {
    let uri = format!("/api/assets/{asset}/edits");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    response.json()["entries"].as_array().expect("entries").clone()
}

async fn undo(app: &TestApp, session: &Session, edited: Uuid) -> TestResponse {
    command(app, session, &json!({ "type": "undoPhotoEdit", "commandId": edited })).await
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

#[tokio::test]
async fn another_style_takes_the_place_of_the_first_and_leaves_what_the_user_made() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (one, two) = (scene(&app, &anna, 0.5).await, scene(&app, &anna, 0.5).await);
    let own = json!({ "exposure": 0.3, "contrast": 12.0 });
    for asset in [one, two] {
        let mut edit = turned(1);
        edit["adjustments"] = own.clone();
        applied(&app, &anna, &set(asset, &edit)).await;
    }
    let first = applied(&app, &anna, &lay(&[one], &look("ember"), 100.0)).await;
    let before = edit(&app, &anna, one).await;

    let second = applied(&app, &anna, &lay(&[one, two], &look("dusk"), 100.0)).await;

    let after = edit(&app, &anna, one).await;
    assert_eq!(after["style"]["own"], own);
    assert_eq!(after, edit(&app, &anna, two).await, "as if the first had never been there");
    let entries = history(&app, &anna, one).await.len();
    applied(&app, &anna, &lay(&[one], &look("dusk"), 100.0)).await;
    assert_eq!(history(&app, &anna, one).await.len(), entries, "nothing adds up");

    applied(&app, &anna, &lay(&[one], &look("dusk"), 0.0)).await;
    assert_eq!(serde_json::to_value(adjustments(&app, &anna, one).await).expect("JSON"), own);
    assert_eq!(undo(&app, &anna, first).await.status, StatusCode::OK);
    assert_eq!(style(&app, &anna, one).await.strength, 0.0, "a later edit stays");
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [one, two] })).await;
    applied(&app, &anna, &lay(&[two], &look("ember"), 100.0)).await;
    let third = applied(&app, &anna, &lay(&[two], &look("dusk"), 50.0)).await;
    assert_eq!(undo(&app, &anna, third).await.status, StatusCode::OK);
    let again = style(&app, &anna, two).await;
    assert_eq!(serde_json::to_value(&again.adjustments).expect("JSON"), look("ember"), "an undo brings back the style");
    assert_eq!(before["style"]["adjustments"], look("ember"));
    assert_eq!(undo(&app, &anna, second).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_style_leaves_what_the_user_made_beside_what_it_became() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.3).await;
    let own = json!({ "exposure": 1.0, "contrast": 30.0 });
    let mut edit = turned(0);
    edit["adjustments"] = own.clone();
    applied(&app, &anna, &set(asset, &edit)).await;

    applied(&app, &anna, &lay(&[asset], &json!({ "saturation": 40.0 }), 100.0)).await;

    let expected: Adjustments =
        serde_json::from_value(json!({ "exposure": 1.0, "saturation": 40.0 })).expect("settings");
    assert_eq!(adjustments(&app, &anna, asset).await, expected);
    let style = style(&app, &anna, asset).await;
    assert!(style.exact);
    assert_eq!(serde_json::to_value(style.own).expect("JSON"), own);
    applied(&app, &anna, &lay(&[asset], &look("ember"), 100.0)).await;
    let ember = look("ember");
    let expected = json!({ "exposure": 1.0, "contrast": 30.0, "look": ember["look"] });
    assert_eq!(serde_json::to_value(adjustments(&app, &anna, asset).await).expect("JSON"), expected);
}

#[tokio::test]
async fn turning_and_cropping_keep_a_style_and_other_light_and_colour_end_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.5).await;
    applied(&app, &anna, &lay(&[asset], &look("ember"), 80.0)).await;
    let laid = edit(&app, &anna, asset).await["style"].clone();

    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    assert_eq!(edit(&app, &anna, asset).await["style"], laid);

    let mut whole = edit(&app, &anna, asset).await["settings"].clone();
    whole["mirrored"] = json!(true);
    applied(&app, &anna, &set(asset, &whole)).await;
    assert_eq!(edit(&app, &anna, asset).await["style"], laid, "from an app that knows of no styles");

    let mut weaker = laid.clone();
    weaker["strength"] = json!(40.0);
    let result = serde_json::from_value::<EditStyle>(weaker.clone()).expect("a style").result();
    whole["adjustments"] = serde_json::to_value(result).expect("JSON");
    let mut change = set(asset, &whole);
    change["style"] = weaker.clone();
    applied(&app, &anna, &change).await;
    assert_eq!(edit(&app, &anna, asset).await["style"], weaker);

    change["style"]["strength"] = json!(90.0);
    let refused = command(&app, &anna, &change).await;
    assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()), "it leads elsewhere");
    let mut unknown = weaker.clone();
    unknown["adjustments"] = look("none");
    change["style"] = unknown;
    let refused = command(&app, &anna, &change).await;
    assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "unknown_look".to_owned()));

    whole["adjustments"] = json!({ "contrast": 5.0 });
    applied(&app, &anna, &set(asset, &whole)).await;
    assert_eq!(edit(&app, &anna, asset).await["style"], Value::Null);
    applied(&app, &anna, &lay(&[asset], &look("ember"), 80.0)).await;
    let copied = json!({
        "type": "adjustPhotos", "assetIds": [asset], "adjustments": { "contrast": 7.0 }, "strength": 100,
        "mode": "replace",
    });
    applied(&app, &anna, &copied).await;
    let pasted = edit(&app, &anna, asset).await;
    assert_eq!((&pasted["settings"]["adjustments"], &pasted["style"]), (&json!({ "contrast": 7.0 }), &Value::Null));
}

#[tokio::test]
async fn a_photo_takes_its_style_along() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = scene(&app, &anna, 0.5).await;
    applied(&app, &anna, &lay(&[asset], &look("ember"), 80.0)).await;
    let before = edit(&app, &anna, asset).await["style"].clone();

    move_to(&app, &anna, &[asset], "shared").await;

    assert_eq!(edit(&app, &ben, asset).await["style"], before);
    applied(&app, &ben, &lay(&[asset], &look("dusk"), 80.0)).await;
    assert_eq!(style(&app, &anna, asset).await.own, Adjustments::default(), "whoever laid the first");
}
