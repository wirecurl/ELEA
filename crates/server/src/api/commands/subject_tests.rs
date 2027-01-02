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
    grey(|column, _| if column < 33 { 255 } else { 0 })
}

fn grey(cell: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut map = Vec::new();
    let mut encoder = png::Encoder::new(&mut map, 64, 48);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let cells: Vec<u8> = (0..48 * 64).map(|index| cell(index % 64, index / 64)).collect();
    encoder.write_header().expect("a header").write_image_data(&cells).expect("a picture");
    map
}

/// The PNG of a map with the sky in the upper half, about.
fn upper() -> Vec<u8> {
    grey(|_, row| if row < 25 { 255 } else { 0 })
}

/// Has a model find a subject in the photo, and returns the name of the map.
pub(in crate::api) async fn find(app: &TestApp, asset: Uuid, map: Vec<u8>) -> String {
    find_kind(app, asset, SubjectKind::Subject, map).await
}

async fn find_kind(app: &TestApp, asset: Uuid, kind: SubjectKind, map: Vec<u8>) -> String {
    let file = Sha256::of(b"file");
    let found =
        app.store().write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, kind, "m", &file, Some(&map))?));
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

/// The subject is dark, and so is all below the sky.
fn dark_subject_and_ground(subject: &str, sky: &str) -> Value {
    let mut edit = turned(0);
    edit["masks"] = json!([
        { "subject": { "map": subject }, "adjustments": { "exposure": -5.0 } },
        { "subject": { "map": sky, "kind": "sky" }, "inverted": true, "adjustments": { "exposure": -5.0 } },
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

#[tokio::test]
async fn the_sky_and_the_subject_of_a_photo_are_each_drawn_where_they_were_found() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let subject = find(&app, asset, left()).await;
    let sky = find_kind(&app, asset, SubjectKind::Sky, upper()).await;

    let edit = dark_subject_and_ground(&subject, &sky);
    applied(&app, &anna, &set(asset, &edit)).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], edit);
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, [true, false, true, true]);

    let mut within = turned(0);
    within["masks"] = json!([
        { "gradient": { "from": [2.0, 0.0], "to": [3.0, 0.0] }, "adjustments": { "exposure": -5.0 },
            "parts": [{ "subtracts": true, "inverted": true, "subject": { "map": sky, "kind": "sky" } }] },
        { "subject": { "map": sky, "kind": "sky" }, "adjustments": { "contrast": 10.0 } },
    ]);
    applied(&app, &anna, &set(asset, &within)).await;
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, [true, true, false, false], "only within the sky");

    let pasted = adjust(&[asset, other], &json!({ "contrast": 5.0 }), "replace");
    applied(&app, &anna, &pasted).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"]["masks"], within["masks"]);
    assert_eq!(shown(&app, &anna, other).await["edit"]["settings"].get("masks"), None, "masks are of their photo");
}

#[tokio::test]
async fn a_map_is_taken_only_as_what_it_shows() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let subject = find(&app, asset, left()).await;
    let sky = find_kind(&app, asset, SubjectKind::Sky, upper()).await;
    for edit in
        [dark_subject_and_ground(&sky, &subject), dark_subject_and_ground(&subject, &subject), dark_around(&sky, 0)]
    {
        let response = command(&app, &anna, &set(asset, &edit)).await;
        let refused = (response.status, response.error());
        assert_eq!(refused, (StatusCode::BAD_REQUEST, "unknown_subject".to_owned()), "{edit}");
    }
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);

    let same = find_kind(&app, asset, SubjectKind::Sky, left()).await;
    assert_eq!(same, subject);
    applied(&app, &anna, &set(asset, &dark_subject_and_ground(&subject, &same))).await;
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, [true; 4], "one map may be both");
}

#[tokio::test]
async fn with_one_of_two_maps_a_photo_shows_what_it_did_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let subject = find(&app, asset, left()).await;
    let sky = find_kind(&app, asset, SubjectKind::Sky, upper()).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    let drawn = shown(&app, &anna, asset).await["edit"]["rendering"].clone();

    let edit = dark_subject_and_ground(&subject, &sky);
    applied(&app, &anna, &set(asset, &edit)).await;
    app.sql("DELETE FROM jobs", []).await;
    for (kind, map) in [("sky", upper()), ("subject", left())] {
        app.sql("DELETE FROM subject_findings", []).await;
        app.sql("DELETE FROM subject_maps WHERE kind = ?1", [kind.to_owned()]).await;
        assert!(run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.is_err(), "without the {kind}");
        let now = shown(&app, &anna, asset).await["edit"].clone();
        assert_eq!((&now["state"], &now["rendering"], &now["settings"]), (&json!("failed"), &drawn, &edit));
        let kind = if kind == "sky" { SubjectKind::Sky } else { SubjectKind::Subject };
        find_kind(&app, asset, kind, map).await;
    }
    run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
    assert_eq!(preview(&app, &anna, asset).await, [true, false, true, true]);
}

#[tokio::test]
async fn versions_copies_and_the_kept_duplicate_keep_the_sky() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (kept, other) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await);
    let subject = find(&app, other, left()).await;
    let sky = find_kind(&app, other, SubjectKind::Sky, upper()).await;
    let edit = dark_subject_and_ground(&subject, &sky);
    applied(&app, &anna, &set(other, &edit)).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    draw(&app, kept).await;
    assert_eq!(preview(&app, &anna, kept).await, [true, false, true, true]);

    let mut plain = turned(1);
    plain["masks"] = json!([]);
    let mut saved = set(kept, &plain);
    saved["keep"] = json!({ "name": "Turned", "earlier": "With sky" });
    applied(&app, &anna, &saved).await;

    move_to(&app, &anna, &[kept], "shared").await;
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let copy: Uuid = copies[0]["id"].as_str().and_then(|id| id.parse().ok()).expect("a copy");
    let versions = copies[0]["versions"].as_array().expect("versions").clone();
    let with_sky = versions.iter().find(|version| version["name"] == "With sky").expect("the version");
    assert_eq!(with_sky["edit"], edit);
    applied(&app, &ben, &set(copy, &with_sky["edit"])).await;
    draw(&app, copy).await;
    assert_eq!(preview(&app, &ben, copy).await, [true, false, true, true]);
}

#[tokio::test]
async fn two_persons_of_a_photo_are_drawn_alone_and_together_and_a_third_map_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 0).await;
    let quarter =
        |left: u32, top: u32| grey(move |column, row| if column / 32 == left && row / 24 == top { 255 } else { 0 });
    let persons = [quarter(0, 0), quarter(1, 1)].map(|map| (map, [0.0, 0.0, 0.5, 0.5]));
    let both = grey(|column, row| if column / 32 == row / 24 { 255 } else { 0 });
    let found = app.store().write(move |tx| {
        Ok::<_, Error>(db::subjects::keep_persons(tx, asset, "m", &Sha256::of(b"file"), &persons, Some(&both))?)
    });
    let found = found.await.expect("kept");
    let [first, second] = [&found.persons[0].map, &found.persons[1].map];
    let everyone = found.everyone.expect("a map");
    let sky = find_kind(&app, asset, SubjectKind::Sky, upper()).await;
    let of = |maps: &[(&str, &str)]| {
        let mut edit = turned(0);
        let mask = |&(map, kind): &(&str, &str)| json!({ "subject": { "map": map, "kind": kind }, "adjustments": { "exposure": -5.0 } });
        edit["masks"] = maps.iter().map(mask).collect();
        edit
    };

    let edit = of(&[(first, "person"), (second, "person")]);
    applied(&app, &anna, &set(asset, &edit)).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], edit);
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, [true, false, false, true]);

    // Together they are one of the two maps, beside that of one of them as well.
    let edit = of(&[(&everyone, "everyone"), (second, "person")]);
    applied(&app, &anna, &set(asset, &edit)).await;
    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], edit);
    draw(&app, asset).await;
    assert_eq!(preview(&app, &anna, asset).await, [true, false, false, true]);

    for (maps, error) in [
        (vec![(first.as_str(), "person"), (second.as_str(), "person"), (sky.as_str(), "sky")], "invalid_edit"),
        (vec![(first.as_str(), "sky")], "unknown_subject"),
        (vec![(sky.as_str(), "person")], "unknown_subject"),
        (vec![(everyone.as_str(), "person")], "unknown_subject"),
        (vec![(first.as_str(), "everyone")], "unknown_subject"),
        (vec![(first.as_str(), "face")], "invalid_request"),
    ] {
        let response = command(&app, &anna, &set(asset, &of(&maps))).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, error.to_owned()), "{maps:?}");
    }
}
