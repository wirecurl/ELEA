//! Masks of the subject of a photo through the API: only a map found in the photo is taken, and none is drawn without it.

use axum::http::StatusCode;
use elea_protocol::SubjectKind;
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{adjust, applied, draw, get, photo, set, turned};
use super::tests::{command, shown};
use crate::api::assets::tests::move_to;
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::db;
use crate::error::Error;
use crate::jobs::{DrawEdit, Job, run_now};
use crate::storage::Sha256;
use crate::testing::{Session, TestApp};

/// The PNG of a map with the subject in the left half, about.
pub(in crate::api) fn left() -> Vec<u8> {
    let mut map = Vec::new();
    let mut encoder = png::Encoder::new(&mut map, 64, 48);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let cells: Vec<u8> = (0..48).flat_map(|_| (0..64).map(|column| if column < 33 { 255 } else { 0 })).collect();
    encoder.write_header().expect("a header").write_image_data(&cells).expect("a picture");
    map
}

/// Has a model find a subject in the photo, and returns the name of the map.
pub(in crate::api) async fn find(app: &TestApp, asset: Uuid, map: Vec<u8>) -> String {
    let file = Sha256::of(b"file");
    let found = app
        .store()
        .write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, SubjectKind::Subject, "m", &file, Some(&map))?));
    found.await.expect("kept").expect("a map")
}

/// Everything but the subject is dark.
pub(in crate::api) fn dark_around(map: &str, quarter_turns: u8) -> Value {
    let mut edit = turned(quarter_turns);
    edit["masks"] = json!([
        { "subject": { "map": map }, "inverted": true, "adjustments": { "exposure": -5.0 } },
        { "gradient": { "from": [0.0, 2.0], "to": [0.0, 3.0] }, "parts": [{ "subtracts": true, "subject": { "map": map } }],
            "adjustments": { "exposure": -0.5 } },
    ]);
    edit
}

/// Which quarters of a photo as it shows are dark: top left, top right, bottom left, bottom right.
pub(in crate::api) fn dark(picture: &[u8]) -> [bool; 4] {
    let picture = image::load_from_memory(picture).expect("a picture").into_rgb8();
    let (width, height) = picture.dimensions();
    [(1, 1), (3, 1), (1, 3), (3, 3)]
        .map(|(x, y)| picture.get_pixel(x * width / 4, y * height / 4).0.into_iter().max().expect("channels") < 80)
}

async fn preview(app: &TestApp, session: &Session, asset: Uuid) -> [bool; 4] {
    dark(&get(app, session, &format!("/api/assets/{asset}/preview")).await.body)
}

pub(in crate::api) const RIGHT: [bool; 4] = [false, true, false, true];
const LOWER: [bool; 4] = [false, false, true, true];

#[tokio::test]
async fn a_mask_of_the_subject_is_drawn_where_that_was_found() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let map = find(&app, asset, left()).await;

    let edit = dark_around(&map, 0);
    applied(&app, &anna, &set(asset, &edit)).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], edit);
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, RIGHT);
    applied(&app, &anna, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, LOWER, "it turns with the photo");

    let mut through = set(other, &turned(1));
    through["steps"] = json!([{ "edit": edit }, { "edit": turned(1) }]);
    for change in [set(other, &edit), through] {
        let response = command(&app, &anna, &change).await;
        let refused = (response.status, response.error());
        assert_eq!(refused, (StatusCode::BAD_REQUEST, "unknown_subject".to_owned()), "that of another photo");
    }

    let pasted = adjust(&[asset, other], &json!({ "exposure": 1.0 }), "replace");
    applied(&app, &anna, &pasted).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"]["masks"], edit["masks"]);
    assert_eq!(shown(&app, &anna, other).await["edit"]["settings"].get("masks"), None);
}

#[tokio::test]
async fn without_its_map_or_with_a_damaged_one_a_photo_shows_what_it_did_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let map = find(&app, asset, left()).await;
    let broken = find(&app, asset, left().split_off(20)).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let drawn = shown(&app, &anna, asset).await["edit"]["rendering"].clone();

    for map in [broken.clone(), map.clone()] {
        applied(&app, &anna, &set(asset, &dark_around(&map, 0))).await;
        app.sql("DELETE FROM jobs", []).await;
        if map != broken {
            app.sql("DELETE FROM subject_maps WHERE sha256 = ?1", [map.clone()]).await;
        }
        assert!(run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.is_err());
        let edit = shown(&app, &anna, asset).await["edit"].clone();
        assert_eq!((&edit["state"], &edit["rendering"]), (&json!("failed"), &drawn));
        assert_eq!(edit["settings"], dark_around(&map, 0), "the edit stays");
    }

    assert_eq!(find(&app, asset, left()).await, map);
    applied(&app, &anna, &set(asset, &dark_around(&map, 0))).await;
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, RIGHT);
}

#[tokio::test]
async fn a_subject_is_drawn_in_copies_and_in_the_kept_duplicate() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (kept, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let map = find(&app, other, left()).await;
    let edit = dark_around(&map, 0);
    applied(&app, &anna, &set(other, &edit)).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    draw(&app, kept).await;
    assert_eq!(preview(&app, &anna, kept).await, RIGHT);
    applied(&app, &anna, &set(kept, &dark_around(&map, 1))).await;

    move_to(&app, &anna, &[kept], "shared").await;
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let copy: Uuid = copies[0]["id"].as_str().and_then(|id| id.parse().ok()).expect("a copy");
    assert_ne!(copy, kept);
    draw(&app, copy).await;
    assert_eq!(preview(&app, &ben, copy).await, LOWER);
    applied(&app, &ben, &set(copy, &edit)).await;
}
