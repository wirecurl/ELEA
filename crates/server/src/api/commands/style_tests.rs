//! Looks and presets laid on photos: fitted to each, exchanged for others, and their strength.

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use elea_protocol::{AdjustmentMode, Adjustments, EditStyle, PhotosAdjustment};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, scene, set, turned};
use super::tests::{command, command_with, shown};
use crate::api::assets::tests::{asset, move_to};
use crate::api::libraries::tests::shared_with;
use crate::db;
use crate::db::edits::Fitted;
use crate::db::edits::history::Author;
use crate::error::Error;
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

fn exactly(mut change: Value) -> Value {
    change["exact"] = json!(true);
    change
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
async fn a_style_is_fitted_to_each_photo_and_kept_beside_what_it_made() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (dark, bright) = (scene(&app, &anna, 0.3).await, scene(&app, &anna, 0.9).await);

    let laid = applied(&app, &anna, &lay(&[dark, bright], &look("ember"), 60.0)).await;

    let (of_dark, of_bright) = (style(&app, &anna, dark).await, style(&app, &anna, bright).await);
    assert!(of_dark.fitted.exposure > of_bright.fitted.exposure + 0.3, "{of_dark:?} {of_bright:?}");
    for (asset, style) in [(dark, of_dark), (bright, of_bright)] {
        assert_eq!((style.strength, style.exact, style.name.as_deref()), (60.0, false, Some("A name")));
        assert_eq!(serde_json::to_value(&style.adjustments).expect("JSON"), look("ember"));
        assert_eq!(style.own, Adjustments::default());
        assert_eq!(adjustments(&app, &anna, asset).await, style.result());
        let entries = history(&app, &anna, asset).await;
        assert_eq!(
            (entries.len(), &entries[0]["action"], &entries[0]["name"]),
            (1, &json!("styled"), &json!("A name"))
        );
        assert_eq!(entries[0]["style"], edit(&app, &anna, asset).await["style"]);
    }
    assert_eq!(undo(&app, &anna, laid).await.status, StatusCode::OK);
    assert_eq!(edit(&app, &anna, dark).await, Value::Null);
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
async fn a_style_can_be_laid_on_exactly_as_it_is() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.3).await;
    let own = json!({ "exposure": 1.0, "contrast": 30.0 });
    let mut edit = turned(0);
    edit["adjustments"] = own.clone();
    applied(&app, &anna, &set(asset, &edit)).await;

    applied(&app, &anna, &exactly(lay(&[asset], &json!({ "saturation": 40.0 }), 100.0))).await;

    let expected: Adjustments =
        serde_json::from_value(json!({ "exposure": 1.0, "saturation": 40.0 })).expect("settings");
    assert_eq!(adjustments(&app, &anna, asset).await, expected);
    let style = style(&app, &anna, asset).await;
    assert!(style.exact);
    assert_eq!(serde_json::to_value(style.own).expect("JSON"), own);
    applied(&app, &anna, &exactly(lay(&[asset], &look("ember"), 100.0))).await;
    let ember = look("ember");
    let expected = json!({ "exposure": 1.0, "contrast": 30.0, "look": ember["look"] });
    assert_eq!(serde_json::to_value(adjustments(&app, &anna, asset).await).expect("JSON"), expected);
}

#[tokio::test]
async fn a_style_that_sets_nothing_is_the_correction() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.3).await;

    applied(&app, &anna, &lay(&[asset], &json!({}), 100.0)).await;

    let corrected = adjustments(&app, &anna, asset).await;
    assert!(corrected.exposure > 0.3 && corrected.look.is_none(), "{corrected:?}");
    let refused = command(&app, &anna, &exactly(lay(&[asset], &json!({}), 100.0))).await;
    assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()));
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
async fn a_look_from_before_styles_were_kept_gives_way_to_another() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.5).await;
    let mut edit = turned(0);
    edit["adjustments"] = json!({ "contrast": 12.0, "look": { "name": "silver", "strength": 40.0 } });
    applied(&app, &anna, &set(asset, &edit)).await;

    applied(&app, &anna, &lay(&[asset], &look("ember"), 100.0)).await;

    let style = style(&app, &anna, asset).await;
    assert_eq!(serde_json::to_value(style.own).expect("JSON"), json!({ "contrast": 12.0 }));
    assert_eq!(style.fitted.look.map(|look| look.name).as_deref(), Some("ember"));
}

#[tokio::test]
async fn light_and_colour_are_copied_with_the_style_in_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (from, to) = (scene(&app, &anna, 0.3).await, scene(&app, &anna, 0.9).await);
    applied(&app, &anna, &lay(&[from], &look("ember"), 60.0)).await;
    let source = edit(&app, &anna, from).await;
    let copy = |mode: &str| {
        json!({
            "type": "adjustPhotos", "assetIds": [to], "adjustments": source["settings"]["adjustments"],
            "strength": 100, "mode": mode, "style": source["style"],
        })
    };

    applied(&app, &anna, &copy("replace")).await;

    let copied = edit(&app, &anna, to).await;
    assert_eq!(copied["settings"]["adjustments"], source["settings"]["adjustments"], "not fitted again");
    assert_eq!(copied["style"], source["style"]);
    let entry = &history(&app, &anna, to).await[0];
    assert_eq!((&entry["action"], &entry["style"]), (&json!("copied"), &source["style"]));

    let mut elsewhere = copy("replace");
    elsewhere["style"]["strength"] = json!(90.0);
    let mut unknown = copy("replace");
    unknown["style"]["adjustments"] = look("none");
    for (change, code) in [(copy("style"), "invalid_edit"), (elsewhere, "invalid_edit"), (unknown, "unknown_look")] {
        let refused = command(&app, &anna, &change).await;
        assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, code.to_owned()));
    }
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

#[tokio::test]
async fn photos_that_cannot_be_judged_yet_change_none_of_the_selection() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (ready, new) = (scene(&app, &anna, 0.5).await, asset(&app, &anna).await);

    let refused = command(&app, &anna, &lay(&[ready, new], &look("ember"), 100.0)).await;

    assert_eq!(error(&refused), (StatusCode::CONFLICT, "photos_not_ready".to_owned()));
    assert_eq!(refused.json()["assetIds"], json!([new]));
    assert_eq!(edit(&app, &anna, ready).await, Value::Null);
    applied(&app, &anna, &exactly(lay(&[ready, new], &look("ember"), 100.0))).await;
}

#[tokio::test]
async fn a_retry_finds_its_result_whatever_became_of_the_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.5).await;
    let change = lay(&[asset], &look("ember"), 100.0);
    let id = applied(&app, &anna, &change).await;
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;

    assert_eq!(command_with(&app, &anna, id, &change).await.status, StatusCode::OK);
    let refused = command(&app, &anna, &change).await;
    assert_eq!(error(&refused), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
}

#[tokio::test]
async fn a_photo_edited_while_a_style_was_fitted_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.5).await;
    let by = Author { user: anna.id.parse().expect("an id"), command: Uuid::now_v7(), now: 0 };
    let wanted = PhotosAdjustment {
        asset_ids: vec![asset],
        adjustments: serde_json::from_value(look("ember")).expect("a look"),
        strength: 100.0,
        mode: AdjustmentMode::Style,
        exact: false,
        style: None,
        name: None,
        raw: None,
    };
    let found = move |exposure: f64| {
        let own = Adjustments { exposure, ..Adjustments::default() };
        let fitted = Adjustments { contrast: 9.0, ..own.clone() };
        HashMap::from([(asset, Fitted { own, fitted })])
    };
    for fitted in [HashMap::new(), found(1.0)] {
        let wanted = wanted.clone();
        let refused = app.state().change(move |tx| db::edits::adjust(tx, &by, &wanted, &fitted)).await;
        assert!(matches!(refused, Err(Error::Assets { code: "photos_changed", .. })), "{refused:?}");
    }
    let changed = app.state().change(move |tx| db::edits::adjust(tx, &by, &wanted, &found(0.0))).await;
    assert_eq!(changed.expect("changed"), [asset]);
}
