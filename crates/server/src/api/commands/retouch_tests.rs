//! Retouched photos through the API: every way to edit a photo keeps its spots, or refuses when it would lose them.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::BODY_LIMIT;
use super::edit_tests::{adjust, applied, draw, photo, scene, set, turned};
use super::tests::{command, shown};
use crate::api::assets::tests::move_to;
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::testing::{Session, TestApp, request};

/// A large spot in the red quarter of a photo that shows the blue one, and a stroke of two pieces.
pub(in crate::api) fn spots() -> Value {
    json!([
        { "radius": 0.05, "copies": true, "pieces": [{ "points": [[0.25, 0.1875]], "from": [0.0, 0.375] }] },
        { "radius": 0.01, "pieces": [
            { "points": [[0.6, 0.6], [0.7, 0.62]], "from": [0.0, -0.05] },
            { "points": [[0.7, 0.62], [0.8, 0.6]], "from": [0.05, 0.05] },
        ] },
    ])
}

/// Turned by quarters, with [`spots`].
fn retouched(quarter_turns: u8) -> Value {
    let mut edit = turned(quarter_turns);
    edit["retouch"] = spots();
    edit
}

async fn settings(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"].clone()
}

async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let uri = format!("/api/assets/{asset}/edits");
    app.send(request(Method::GET, &uri).session(session).empty()).await.json()["entries"].clone()
}

/// The colour of the photo at a place, in quarters of its sides.
async fn color(app: &TestApp, session: &Session, asset: Uuid, (x, y): (u32, u32)) -> [u8; 3] {
    let uri = format!("/api/assets/{asset}/preview");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").into_rgb8();
    let (width, height) = picture.dimensions();
    picture.get_pixel(x * width / 4, y * height / 4).0
}

#[tokio::test]
async fn spots_are_drawn_where_they_are_in_the_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let is_blue = |[red, _, blue]: [u8; 3]| blue > 200 && red < 60;
    let is_red = |[red, _, blue]: [u8; 3]| red > 200 && blue < 60;

    applied(&app, &anna, &set(asset, &retouched(0))).await;
    draw(&app, asset).await;
    assert!(is_blue(color(&app, &anna, asset, (1, 1)).await), "the red quarter shows blue in its middle");

    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    assert_eq!(settings(&app, &anna, asset).await, retouched(1));
    draw(&app, asset).await;
    assert!(is_blue(color(&app, &anna, asset, (3, 1)).await), "it is the right one now");

    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
    assert!(is_red(color(&app, &anna, asset, (1, 1)).await), "the file never changed");
}

#[tokio::test]
async fn light_and_colour_of_a_selection_leave_the_spots_of_each_photo_alone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, plain) = (scene(&app, &anna, 0.4).await, scene(&app, &anna, 0.6).await);
    applied(&app, &anna, &set(asset, &retouched(0))).await;
    let look = json!({ "look": { "name": "ember", "strength": 100.0 } });
    let mut fitted = adjust(&[asset, plain], &look, "style");
    fitted["exact"] = json!(false);

    let mut last = Uuid::nil();
    for change in [
        adjust(&[asset, plain], &json!({ "exposure": 1.0 }), "replace"),
        adjust(&[asset, plain], &look, "style"),
        fitted,
        adjust(&[asset, plain], &json!({}), "replace"),
    ] {
        last = applied(&app, &anna, &change).await;
        assert_eq!(settings(&app, &anna, asset).await["retouch"], spots(), "{change}");
        assert_eq!(settings(&app, &anna, plain).await.get("retouch"), None, "{change}");
    }
    assert_eq!(settings(&app, &anna, asset).await, retouched(0));

    let undone = command(&app, &anna, &json!({ "type": "undoPhotoEdit", "commandId": last })).await;
    assert_eq!(undone.status, StatusCode::OK);
    let undone = settings(&app, &anna, asset).await;
    assert_eq!(undone["retouch"], spots());
    assert_ne!(undone, retouched(0));
}

/// What an app sends that was made before photos could be retouched.
#[tokio::test]
async fn an_app_that_does_not_know_spots_cannot_take_them_away_by_accident() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &retouched(0))).await;
    let mut older = turned(1);
    older["perspective"] = json!({});
    older["masks"] = json!([]);
    let mut change = set(asset, &older);
    change["steps"] = json!([{ "edit": older }]);
    let response = command(&app, &anna, &change).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "picture_changed".to_owned()));
    assert_eq!(settings(&app, &anna, asset).await, retouched(0), "nothing changed");
    assert_eq!(history(&app, &anna, asset).await.as_array().map(Vec::len), Some(1));

    // One that knows of them takes them away with an empty list, which is not kept.
    let mut without = turned(1);
    without["retouch"] = json!([]);
    let mut change = set(asset, &without);
    change["steps"] = json!([{ "edit": retouched(1) }, { "edit": turned(1) }]);
    applied(&app, &anna, &change).await;
    assert_eq!(settings(&app, &anna, asset).await, turned(1));
    let steps = history(&app, &anna, asset).await[1]["steps"].clone();
    assert_eq!((&steps[0]["edit"], &steps[1]["edit"]), (&retouched(1), &turned(1)));

    applied(&app, &anna, &set(asset, &retouched(0))).await;
    applied(&app, &anna, &set(asset, &turned(0))).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null, "taking away the whole edit is no accident");
}

#[tokio::test]
async fn spots_go_along_with_merges_moves_and_copies() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (kept, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    applied(&app, &anna, &set(other, &retouched(1))).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    assert_eq!(settings(&app, &anna, kept).await, retouched(1));

    move_to(&app, &anna, &[kept], "shared").await;
    assert_eq!(settings(&app, &ben, kept).await, retouched(1));
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let copies = app.send(request(Method::GET, "/api/sync").session(&ben).empty()).await.json()["assets"].clone();
    assert_ne!(copies[0]["id"], json!(kept));
    assert_eq!(copies[0]["edit"]["settings"], retouched(1));
}

/// The photo is 1 wide and 0.75 high.
#[tokio::test]
async fn spots_that_may_not_be_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let piece = |points: Value, from: Value| json!({ "points": points, "from": from });
    let spot = |radius: f64, pieces: Value| json!({ "radius": radius, "pieces": pieces });
    let one = |x: f64, y: f64, from: [f64; 2]| json!([spot(0.01, json!([piece(json!([[x, y]]), json!(from))]))]);
    let good = one(0.5, 0.5, [0.1, 0.0]);
    let many = |count: usize| json!(vec![piece(json!([[0.5, 0.5]]), json!([0.1, 0.0])); count]);
    let across: Vec<_> = (0..30).map(|index| [f64::from(index % 2), 0.5]).collect();
    let invalid = [
        json!(vec![&good[0]; 101]),
        json!(vec![spot(0.01, many(10)); 21]),
        json!([spot(0.01, many(13))]),
        json!([spot(0.01, json!([]))]),
        json!([spot(0.0, many(1))]),
        json!([spot(0.06, many(1))]),
        json!([spot(0.01, json!([piece(json!([]), json!([0.1, 0.0]))]))]),
        json!([spot(0.01, json!([piece(json!(vec![[0.5, 0.5]; 3001]), json!([0.1, 0.0]))]))]),
        json!([spot(0.01, json!([piece(json!(across), json!([0.0, 0.1]))]))]),
        json!([spot(
            0.01,
            json!([
                piece(json!([[0.5, 0.5], [0.6, 0.5]]), json!([0.1, 0.0])),
                piece(json!([[0.7, 0.5]]), json!([0.1, 0.0])),
            ])
        )]),
        one(0.5, 0.5, [0.0, 0.0]),
        one(0.5, 0.5, [0.01, 0.01]),
        one(0.5, 0.5, [0.6, 0.0]),
        one(0.5, 0.5, [0.0, -0.6]),
        one(0.5, 0.8, [0.0, -0.1]),
        one(-0.5, 0.5, [0.6, 0.0]),
    ];
    let malformed = [
        json!(null),
        json!({}),
        json!([null]),
        json!([{ "pieces": many(1) }]),
        json!([{ "radius": 0.01 }]),
        json!([{ "radius": 0.01, "pieces": [{ "points": [[0.5, 0.5]] }] }]),
        json!([{ "radius": 0.01, "pieces": many(1), "softness": 50 }]),
        json!([spot(0.01, json!([piece(json!([[0.5]]), json!([0.1, 0.0]))]))]),
        json!([spot(0.01, json!([piece(json!([[0.5, null]]), json!([0.1, 0.0]))]))]),
        json!([spot(0.01, json!([piece(json!([[0.5, 0.5]]), json!([0.1, 0.0, 0.0]))]))]),
    ];
    for (code, all) in [("invalid_edit", invalid.as_slice()), ("invalid_request", &malformed)] {
        for wrong in all {
            let mut edit = turned(0);
            edit["retouch"] = wrong.clone();
            let response = command(&app, &anna, &set(asset, &edit)).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{wrong}");
            let mut with_step = set(asset, &turned(1));
            with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
            let response = command(&app, &anna, &with_step).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "step {wrong}");
        }
    }
    // Written by hand, as `json!` holds no number that is none.
    for number in ["1e999", "NaN", "Infinity"] {
        let mut edit = turned(0);
        edit["retouch"] = json!([spot(0.01, json!([piece(json!([[0.5, 0.5]]), json!(["number", 0.0]))]))]);
        let command = set(asset, &edit).to_string().replace("\"number\"", number);
        let body = format!(r#"{{"id":"{}","command":{command}}}"#, Uuid::now_v7());
        let request = request(Method::POST, "/api/commands").session(&anna).body("application/json", body);
        let response = app.send(request).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
    let mut edit = turned(0);
    edit["retouch"] = good;
    applied(&app, &anna, &set(asset, &edit)).await;
}

/// Many spots, set one after the other, and one step for each.
#[tokio::test]
async fn a_long_session_fits_into_a_request_and_into_the_history() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let spot = |index: u32| {
        let at = [0.012_345 + 0.09 * f64::from(index % 10), 0.012_345 + 0.07 * f64::from(index / 10)];
        json!({ "radius": 0.007_512, "pieces": [{ "points": [at], "from": [0.031_415, 0.027_182] }] })
    };
    let steps: Vec<Value> = (1..=100)
        .map(|count| {
            let mut edit = turned(0);
            edit["retouch"] = json!((0..count).map(spot).collect::<Vec<_>>());
            json!({ "edit": edit })
        })
        .collect();
    let mut change = set(asset, &steps[99]["edit"]);
    change["steps"] = json!(steps);
    assert!(change.to_string().len() < BODY_LIMIT, "{}", change.to_string().len());

    applied(&app, &anna, &change).await;

    let kept = history(&app, &anna, asset).await[0]["steps"].clone();
    assert_eq!(kept, change["steps"]);
    let stored = app.query_i64("SELECT length(steps) FROM edit_history", []).await;
    assert!(stored < 32 * 1024, "{stored}");
}
