//! Masks of photos through the API: every way to edit a photo keeps them, or refuses when it would lose them.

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

/// All of the left half of a photo that is 4 wide and 3 high.
fn left_half(adjustments: &Value) -> Value {
    json!({ "gradient": { "from": [0.499, 0.0], "to": [0.501, 0.0] }, "adjustments": adjustments })
}

fn painted() -> Value {
    json!({
        "strokes": [
            { "radius": 0.05, "softness": 50.0, "points": [[0.6, 0.1], [0.9, 0.12]] },
            { "radius": 0.02, "softness": 0.0, "erases": true, "points": [[0.7, 0.1]] },
        ],
        "parts": [
            { "subtracts": true, "inverted": true, "circle": { "centre": [0.8, 0.2], "radii": [0.3, 0.2], "feather": 40.0 } },
            { "gradient": { "from": [0.9, 0.0], "to": [0.6, 0.0] },
                "strokes": [{ "radius": 0.1, "softness": 0.0, "erases": true, "points": [[0.9, 0.5]] }] },
        ],
        "brightness": { "low": 20.0, "high": 100.0, "inverted": true },
        "color": { "red": 8.6, "yellow": -12.1, "tolerance": 30.0, "inverted": true },
        "adjustments": { "temperature": 30.0 },
    })
}

pub(in crate::api) fn masks() -> Value {
    json!([left_half(&json!({ "exposure": -5.0 })), painted()])
}

/// Turned by quarters, with [`masks`].
fn masked(quarter_turns: u8) -> Value {
    let mut edit = turned(quarter_turns);
    edit["masks"] = masks();
    edit
}

async fn settings(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"].clone()
}

async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let uri = format!("/api/assets/{asset}/edits");
    app.send(request(Method::GET, &uri).session(session).empty()).await.json()["entries"].clone()
}

/// How bright the photo is in the middle of its quarters: top left, top right, bottom left, bottom right.
async fn light(app: &TestApp, session: &Session, asset: Uuid) -> [u8; 4] {
    let uri = format!("/api/assets/{asset}/preview");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    let picture = image::load_from_memory(&response.body).expect("a picture").into_rgb8();
    let (width, height) = picture.dimensions();
    [(1, 1), (3, 1), (1, 3), (3, 3)]
        .map(|(x, y)| picture.get_pixel(x * width / 4, y * height / 4).0.into_iter().max().expect("channels"))
}

#[tokio::test]
async fn masks_are_drawn_where_they_are_in_the_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;

    applied(&app, &anna, &set(asset, &masked(0))).await;
    draw(&app, asset).await;
    let [top_left, top_right, bottom_left, bottom_right] = light(&app, &anna, asset).await;
    assert!(top_left < 80 && bottom_left < 80 && top_right > 200 && bottom_right > 200, "the left half is dark");

    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    assert_eq!(settings(&app, &anna, asset).await, masked(1));
    draw(&app, asset).await;
    let [top_left, top_right, bottom_left, bottom_right] = light(&app, &anna, asset).await;
    assert!(top_left < 80 && top_right < 80 && bottom_left > 200 && bottom_right > 200, "it is the upper one now");
}

#[tokio::test]
async fn parts_of_a_mask_and_inverted_ranges_are_drawn() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let half = |from: [f64; 2], to: [f64; 2]| json!({ "from": from, "to": to });
    let mut mask = left_half(&json!({ "exposure": -5.0 }));
    let drawn = async |mask: &Value| {
        let mut edit = turned(0);
        edit["masks"] = json!([mask]);
        applied(&app, &anna, &set(asset, &edit)).await;
        assert_eq!(settings(&app, &anna, asset).await, edit);
        draw(&app, asset).await;
        light(&app, &anna, asset).await.map(|light| light < 80)
    };

    let upper = half([0.0, 0.374], [0.0, 0.376]);
    for (part, dark) in [
        (json!({ "gradient": upper }), [true, true, true, false]),
        (json!({ "gradient": upper, "subtracts": true }), [false, false, true, false]),
        (json!({ "gradient": upper, "subtracts": true, "inverted": true }), [true, false, false, false]),
        (json!({ "gradient": upper, "inverted": true }), [true, false, true, true]),
    ] {
        mask["parts"] = json!([part]);
        assert_eq!(drawn(&mask).await, dark, "{part}");
    }

    // Of these three the photo is as dark as that only at the lower left, which is blue.
    mask["parts"] = json!([{ "gradient": upper }]);
    mask["brightness"] = json!({ "low": 0.0, "high": 25.0 });
    assert_eq!(drawn(&mask).await, [false, false, true, false]);
    mask["brightness"]["inverted"] = json!(true);
    assert_eq!(drawn(&mask).await, [true, true, false, false]);
}

#[tokio::test]
async fn light_and_colour_of_a_selection_leave_the_masks_of_each_photo_alone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, plain) = (scene(&app, &anna, 0.4).await, scene(&app, &anna, 0.6).await);
    applied(&app, &anna, &set(asset, &masked(0))).await;
    let look = json!({ "look": { "name": "ember", "strength": 100.0 } });
    let fitted = |adjustments: &Value| {
        let mut change = adjust(&[asset, plain], adjustments, "style");
        change["exact"] = json!(false);
        change
    };

    let mut last = Uuid::nil();
    for (name, change) in [
        ("pasted", adjust(&[asset, plain], &json!({ "exposure": 1.0 }), "replace")),
        ("a look as it is", adjust(&[asset, plain], &look, "style")),
        ("a look that is fitted", fitted(&look)),
        ("corrected", fitted(&json!({}))),
        ("nothing pasted", adjust(&[asset, plain], &json!({}), "replace")),
    ] {
        last = applied(&app, &anna, &change).await;
        assert_eq!(settings(&app, &anna, asset).await["masks"], masks(), "{name}");
        assert_eq!(settings(&app, &anna, plain).await.get("masks"), None, "{name}");
    }
    assert_eq!(settings(&app, &anna, asset).await, masked(0));

    let undone = command(&app, &anna, &json!({ "type": "undoPhotoEdit", "commandId": last })).await;
    assert_eq!(undone.status, StatusCode::OK);
    let undone = settings(&app, &anna, asset).await;
    assert_eq!(undone["masks"], masks());
    assert_ne!(undone, masked(0));
}

/// What each app sends that was made before there were masks.
#[tokio::test]
async fn an_app_that_does_not_know_masks_cannot_take_them_away_by_accident() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &masked(0))).await;
    let edit = r#"{"mirrored":false,"quarterTurns":0,"straighten":0,
        "crop":{"left":0.1,"top":0,"width":0.8,"height":1},"perspective":{},"adjustments":{"exposure":0.5}}"#;
    let before_perspective = edit.replace(r#""perspective":{},"#, "");
    for edit in [edit, &before_perspective] {
        let body =
            format!(r#"{{"type":"setPhotoEdit","assetId":"{asset}","edit":{edit},"steps":[{{"edit":{edit}}}]}}"#);
        let response = command(&app, &anna, &serde_json::from_str(&body).expect("a body as an app sends it")).await;
        assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "picture_changed".to_owned()), "{body}");
    }
    assert_eq!(settings(&app, &anna, asset).await, masked(0), "nothing changed");
    assert_eq!(history(&app, &anna, asset).await.as_array().map(Vec::len), Some(1));

    // One that knows of them takes them away with an empty list, which is not kept.
    let mut without = turned(1);
    without["masks"] = json!([]);
    let mut change = set(asset, &without);
    change["steps"] = json!([{ "edit": masked(1) }, { "edit": turned(1) }]);
    applied(&app, &anna, &change).await;
    assert_eq!(settings(&app, &anna, asset).await, turned(1));
    let steps = history(&app, &anna, asset).await[1]["steps"].clone();
    assert_eq!((&steps[0]["edit"], &steps[1]["edit"]), (&masked(1), &turned(1)));

    let mut nothing = turned(0);
    nothing["masks"] = json!([]);
    for reset in
        [set(asset, &turned(0)), set(asset, &nothing), json!({ "type": "resetPhotoEdit", "assetIds": [asset] })]
    {
        applied(&app, &anna, &set(asset, &masked(0))).await;
        applied(&app, &anna, &reset).await;
        assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null, "{reset}");
    }
}

#[tokio::test]
async fn masks_go_along_with_merges_moves_and_copies() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (kept, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    applied(&app, &anna, &set(other, &masked(1))).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    assert_eq!(settings(&app, &anna, kept).await, masked(1));

    move_to(&app, &anna, &[kept], "shared").await;
    assert_eq!(settings(&app, &ben, kept).await, masked(1));
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let copies = app.send(request(Method::GET, "/api/sync").session(&ben).empty()).await.json()["assets"].clone();
    assert_ne!(copies[0]["id"], json!(kept));
    assert_eq!(copies[0]["edit"]["settings"], masked(1));
}

#[tokio::test]
async fn a_subject_the_server_does_not_have_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let circle = json!({ "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 0 });
    let subject = json!({ "map": "0a".repeat(32) });
    let of = |map: &str, kind: &str| json!({ "subject": { "map": map.repeat(32), "kind": kind } });
    for (code, masks) in [
        ("unknown_subject", json!([{ "subject": subject }])),
        ("unknown_subject", json!([{ "circle": circle, "parts": [{ "subject": subject }] }])),
        ("invalid_edit", json!([{ "subject": { "map": "0a" } }])),
        ("invalid_edit", json!([{ "subject": { "map": "0A".repeat(32) } }])),
        ("invalid_edit", json!([{ "subject": subject, "circle": circle }])),
        ("unknown_subject", json!([{ "subject": subject }, { "subject": { "map": "0b".repeat(32) } }])),
        ("invalid_edit", json!([of("0a", "sky"), { "subject": subject }, of("0b", "sky")])),
        ("invalid_edit", json!([{ "subject": subject, "parts": [of("0b", "sky")] }])),
        ("invalid_request", json!([{ "subject": null }])),
        ("invalid_request", json!([{ "subject": {} }])),
        ("invalid_request", json!([of("0a", "moon")])),
        ("invalid_request", json!([{ "subject": { "map": "0a".repeat(32), "kind": null } }])),
        ("invalid_request", json!([{ "subject": { "map": "0a".repeat(32), "of": "sky" } }])),
    ] {
        let mut edit = turned(0);
        edit["masks"] = masks.clone();
        let mut with_step = set(asset, &turned(1));
        with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
        for change in [set(asset, &edit), with_step] {
            let response = command(&app, &anna, &change).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{masks}");
        }
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM edits", []).await, 0);
}

#[tokio::test]
async fn masks_out_of_range_or_of_no_shape_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let circle = json!({ "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 0 });
    let stroke = json!({ "radius": 0.1, "softness": 0, "points": [[0.1, 0.1]] });
    let long = json!({ "radius": 0.1, "softness": 0, "points": vec![[0.1, 0.1]; 1501] });
    let gradient = |from: Value, to: Value| json!([{ "gradient": { "from": from, "to": to } }]);
    let bent = |of: &Value, field: &str, value: Value| {
        let mut changed = of.clone();
        changed[field] = value;
        changed
    };
    let invalid = [
        json!([{}]),
        json!([{ "adjustments": { "exposure": 1 } }]),
        json!([{ "gradient": { "from": [0, 0], "to": [1, 0] }, "circle": circle }]),
        gradient(json!([0.5, 0.5]), json!([0.5, 0.5005])),
        gradient(json!([3.1, 0]), json!([0, 0])),
        json!([{ "circle": bent(&circle, "radii", json!([0.1, 0])) }]),
        json!([{ "circle": bent(&circle, "radii", json!([2.1, 0.1])) }]),
        json!([{ "circle": bent(&circle, "angle", json!(181)) }]),
        json!([{ "circle": bent(&circle, "feather", json!(101)) }]),
        json!([{ "strokes": [bent(&stroke, "radius", json!(0.3))] }]),
        json!([{ "strokes": [bent(&stroke, "softness", json!(-1))] }]),
        json!([{ "strokes": [bent(&stroke, "points", json!([]))] }]),
        json!([{ "strokes": [bent(&stroke, "points", json!([[0, -3.5]]))] }]),
        json!([{ "strokes": vec![&stroke; 101] }]),
        json!([{ "strokes": [long] }, { "strokes": [long] }]),
        json!([{ "circle": circle, "brightness": { "low": 60, "high": 50 } }]),
        json!([{ "circle": circle, "brightness": { "low": 0, "high": 101 } }]),
        json!([{ "circle": circle, "color": { "red": 100.5, "yellow": 0, "tolerance": 30 } }]),
        json!([{ "circle": circle, "color": { "red": 0, "yellow": -100.5, "tolerance": 30 } }]),
        json!([{ "circle": circle, "color": { "red": 0, "yellow": 0, "tolerance": 101 } }]),
        json!([{ "circle": circle, "color": { "red": 0, "yellow": 0, "tolerance": -1 } }]),
        json!([{ "circle": circle, "adjustments": { "exposure": 5.5 } }]),
        json!([{ "circle": circle, "adjustments": { "tint": -101 } }]),
        json!(vec![json!({ "circle": circle }); 9]),
        json!([{ "parts": [{ "circle": circle }] }]),
        json!([{ "circle": circle, "parts": [{ "subtracts": true }] }]),
        json!([{ "circle": circle, "parts": [{ "circle": bent(&circle, "angle", json!(181)) }] }]),
        json!([{ "circle": circle, "parts": vec![json!({ "circle": circle }); 8] }]),
        json!(vec![json!({ "circle": circle, "parts": vec![json!({ "circle": circle }); 6] }); 4]),
        json!([{ "strokes": [long], "parts": [{ "strokes": [long] }] }]),
    ];
    let malformed = [
        json!(null),
        json!({}),
        json!([null]),
        gradient(json!([0]), json!([1, 0])),
        gradient(json!([0, 0, 0]), json!([1, 0])),
        gradient(json!([null, 0]), json!([1, 0])),
        json!([{ "circle": null }]),
        json!([{ "circle": circle, "opacity": 1 }]),
        json!([{ "circle": circle, "parts": null }]),
        json!([{ "circle": circle, "parts": [{ "circle": circle, "brightness": { "low": 0, "high": 50 } }] }]),
        json!([{ "circle": circle, "parts": [{ "circle": circle, "parts": [] }] }]),
        json!([{ "circle": circle, "brightness": { "low": 0, "high": 50, "inverted": 1 } }]),
        json!([{ "circle": bent(&circle, "colour", json!(1)) }]),
        json!([{ "circle": circle, "color": null }]),
        json!([{ "circle": circle, "color": { "red": 0, "yellow": 0 } }]),
        json!([{ "circle": circle, "color": { "red": 0, "yellow": 0, "tolerance": 30, "blue": 0 } }]),
        json!([{ "circle": circle, "adjustments": { "vibrance": 5 } }]),
        json!([{ "circle": circle, "adjustments": { "exposure": null } }]),
    ];
    for (code, all) in [("invalid_edit", invalid.as_slice()), ("invalid_request", &malformed)] {
        for wrong in all {
            let mut edit = turned(0);
            edit["masks"] = wrong.clone();
            let response = command(&app, &anna, &set(asset, &edit)).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{wrong}");
            let mut with_step = set(asset, &turned(1));
            with_step["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
            let response = command(&app, &anna, &with_step).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "step {wrong}");
        }
    }
    // Written by hand, as `json!` holds no number that is none.
    let place = gradient(json!(["number", 0]), json!([1, 0]));
    let color = json!([{ "circle": circle, "color": { "red": "number", "yellow": 0, "tolerance": 30 } }]);
    for (masks, number) in [&place, &color]
        .into_iter()
        .flat_map(|masks| ["1e999", "-1e999", "NaN", "Infinity"].map(|number| (masks, number)))
    {
        let mut edit = turned(0);
        edit["masks"] = masks.clone();
        let command = set(asset, &edit).to_string().replace("\"number\"", number);
        let body = format!(r#"{{"id":"{}","command":{command}}}"#, Uuid::now_v7());
        let request = request(Method::POST, "/api/commands").session(&anna).body("application/json", body);
        let response = app.send(request).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
}

/// As much as an app can say of one session: every mask there may be, and as many steps.
#[tokio::test]
async fn the_longest_session_with_shapes_fits_into_a_request_and_into_the_history() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let full: serde_json::Map<String, Value> = [
        "contrast",
        "highlights",
        "shadows",
        "whites",
        "blacks",
        "temperature",
        "tint",
        "saturation",
        "texture",
        "clarity",
        "dehaze",
        "exposure",
    ]
    .into_iter()
    .map(|name| (name.to_owned(), json!(-1.25)))
    .collect();
    let mask = json!({
        "circle": { "centre": [0.512_345, 0.312_345], "radii": [0.123_456, 0.234_567], "angle": -12.5, "feather": 50.5 },
        "brightness": { "low": 12.5, "high": 87.5 }, "color": { "red": -12.5, "yellow": -12.5, "tolerance": 12.5 },
        "inverted": true, "adjustments": full,
    });
    let steps: Vec<Value> = (0..200)
        .map(|step| {
            let mut edit = turned(0);
            edit["masks"] = json!(vec![&mask; 8]);
            edit["masks"][7]["adjustments"]["exposure"] = json!(f64::from(step + 1) * 0.01);
            json!({ "edit": edit })
        })
        .collect();
    let mut change = set(asset, &steps[199]["edit"]);
    change["steps"] = json!(steps);
    assert!(change.to_string().len() < BODY_LIMIT, "{}", change.to_string().len());

    applied(&app, &anna, &change).await;

    let kept = history(&app, &anna, asset).await[0]["steps"].clone();
    assert_eq!(kept.as_array().map(Vec::len), Some(200));
    assert_eq!((&kept[0]["edit"], &kept[199]["edit"]), (&steps[0]["edit"], &steps[199]["edit"]));
    let stored = app.query_i64("SELECT length(steps) FROM edit_history", []).await;
    assert!(stored < 32 * 1024, "{stored}");
}
