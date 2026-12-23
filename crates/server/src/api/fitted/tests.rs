use axum::http::{Method, StatusCode};
use elea_color::built_in_looks;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::commands::edit_tests::{applied, scene, turned};
use crate::api::{asset, command, shown};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

async fn fit(app: &TestApp, session: &Session, asset: Uuid, body: &Value) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/assets/{asset}/fitted")).session(session).json(body)).await
}

async fn preset(app: &TestApp, session: &Session, adjustments: &Value) -> Value {
    let body = json!({ "name": "Mine", "adjustments": adjustments });
    let response = app.send(request(Method::POST, "/api/presets").session(session).json(&body)).await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    response.json()["id"].clone()
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

#[tokio::test]
async fn an_editor_gets_what_a_selection_would() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, 0.3).await;
    let faded = json!({ "contrast": -20.0, "saturation": -15.0 });
    let preset = preset(&app, &anna, &faded).await;
    let mut edit = turned(1);
    edit["adjustments"] = json!({ "highlights": -10.0 });
    let body = json!({ "edit": edit, "looks": true, "presetIds": [preset] });

    let response = fit(&app, &anna, photo, &body).await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let found = response.json();
    let looks: Vec<&String> = found["looks"].as_object().expect("looks").keys().collect();
    assert_eq!(looks, built_in_looks().keys().collect::<Vec<_>>());
    assert_eq!(shown(&app, &anna, photo).await["edit"], Value::Null, "nothing is saved");
    applied(&app, &anna, &json!({ "type": "setPhotoEdit", "assetId": photo, "edit": edit })).await;
    let ember = json!({ "look": { "name": "ember", "strength": 100.0 } });
    let id = preset.as_str().expect("an id");
    for (style, expected) in
        [(&json!({}), &found["correction"]), (&ember, &found["looks"]["ember"]), (&faded, &found["presets"][id])]
    {
        let laid = json!({
            "type": "adjustPhotos", "assetIds": [photo], "adjustments": style, "strength": 100, "mode": "style",
        });
        applied(&app, &anna, &laid).await;
        assert_eq!(&shown(&app, &anna, photo).await["edit"]["style"]["fitted"], expected, "{style}");
    }

    let only = fit(&app, &anna, photo, &json!({ "edit": edit })).await.json();
    assert_eq!((&only["looks"], &only["presets"]), (&json!({}), &json!({})));
    assert_eq!(only["correction"], found["correction"]);
}

#[tokio::test]
async fn only_what_a_crop_shows_counts() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = scene(&app, &anna, 0.5).await;
    let exposure = async |left: f64, turns: u8| {
        let mut edit = turned(turns);
        edit["crop"] = json!({ "left": left, "top": 0.0, "width": 0.4, "height": 1.0 });
        let found = fit(&app, &anna, photo, &json!({ "edit": edit })).await.json();
        found["correction"]["exposure"].as_f64().unwrap_or_default()
    };
    // The scene is darkest at its left.
    assert!(exposure(0.0, 0).await > exposure(0.6, 0).await + 0.2);
    assert!(exposure(0.0, 2).await + 0.2 < exposure(0.6, 2).await, "turned about");
}

#[tokio::test]
async fn a_request_that_cannot_be_answered_says_why() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (photo, new) = (scene(&app, &anna, 0.5).await, asset(&app, &anna).await);
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "video.mp4")).await;
    let foreign = preset(&app, &ben, &json!({ "contrast": 5.0 })).await;
    let whole = json!({ "edit": turned(0) });
    let mut wrong = turned(0);
    wrong["adjustments"] = json!({ "contrast": 101 });
    let mut outside = turned(0);
    outside["crop"]["left"] = json!(0.5);
    let mut unknown = turned(0);
    unknown["adjustments"] = json!({ "look": { "name": "none", "strength": 5 } });
    let too_many: Vec<Uuid> = (0..51).map(|_| Uuid::now_v7()).collect();
    for (session, asset, body, status, code) in [
        (&ben, photo, whole.clone(), StatusCode::NOT_FOUND, "assets_not_found"),
        (&anna, new, whole.clone(), StatusCode::NOT_FOUND, "not_ready"),
        (&anna, video, whole.clone(), StatusCode::CONFLICT, "not_a_photo"),
        (&anna, photo, json!({ "edit": wrong }), StatusCode::BAD_REQUEST, "invalid_edit"),
        (&anna, photo, json!({ "edit": outside }), StatusCode::BAD_REQUEST, "invalid_edit"),
        (&anna, photo, json!({ "edit": unknown }), StatusCode::BAD_REQUEST, "unknown_look"),
        (&anna, photo, json!({ "edit": turned(0), "a": 1 }), StatusCode::BAD_REQUEST, "invalid_request"),
        (&anna, photo, json!({ "edit": turned(0), "presetIds": too_many }), StatusCode::BAD_REQUEST, "invalid_request"),
        (&anna, photo, json!({ "edit": turned(0), "presetIds": [foreign] }), StatusCode::NOT_FOUND, "preset_not_found"),
    ] {
        assert_eq!(error(&fit(&app, session, asset, &body).await), (status, code.to_owned()), "{body}");
    }
    let unknown = app.send(request(Method::POST, &format!("/api/assets/{photo}/fitted")).json(&whole)).await;
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [photo] })).await;
    assert_eq!(error(&fit(&app, &anna, photo, &whole).await), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
}
