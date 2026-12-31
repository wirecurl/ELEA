//! RAWs without a large JPEG in them: an edit stays on the picture it was made on, and those that nobody edited are drawn
//! anew.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, derive, draw, set, turned};
use super::tests::command_with;
use crate::api::copies::tests::{ordered, step};
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::jobs::{BarePhoto, Derive, DrawUnedited, Job, PreviewResource, run_now};
use crate::testing::{Session, TestApp, fixtures, request};

const DERIVED: &str = "SELECT count(*) FROM jobs WHERE kind = 'derive' AND payload LIKE '%' || ?1 || '%'";

/// How a picture of [`fixtures::flat_raw`] was developed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Flat,
    Camera,
}

impl Look {
    fn of(jpeg: &[u8]) -> Self {
        let picture = image::load_from_memory(jpeg).expect("a picture").into_luma8();
        let sum: u32 = picture.pixels().map(|pixel| u32::from(pixel.0[0])).sum();
        match sum / (picture.width() * picture.height()) {
            75..=87 => Self::Flat,
            120..=132 => Self::Camera,
            mean => panic!("neither, but {mean}"),
        }
    }
}

async fn look(app: &TestApp, session: &Session, uri: &str) -> Look {
    let response = app.send(request(Method::GET, uri).session(session).empty()).await;
    assert_eq!(response.status, StatusCode::OK, "{uri}: {:?}", response.error());
    Look::of(&response.body)
}

/// A RAW with its pictures made, as one from before there was another way if it is to be flat.
async fn raw(app: &TestApp, session: &Session, seed: u32, look: Look) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(session, "photo", &fixtures::flat_raw(dir.path(), "a.dng", seed)).await;
    if look == Look::Flat {
        app.sql("UPDATE assets SET raw_process = 1 WHERE id = ?1", [asset.to_string()]).await;
    }
    derive(app, asset).await;
    app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
    asset
}

/// How everything looks that is made of the file of the photo.
async fn unedited(app: &TestApp, session: &Session, asset: Uuid) -> Look {
    let resource: Uuid = app
        .query_text("SELECT group_concat(asset_id || id) FROM resources")
        .await
        .split(',')
        .find_map(|ids| ids.strip_prefix(&asset.to_string()))
        .expect("the photo has a file")
        .parse()
        .expect("an id");
    run_now(app.state(), Job::PreviewResource(PreviewResource { asset, resource })).await.expect("made");
    run_now(app.state(), Job::DrawUnedited(DrawUnedited { asset, resource, preview: false })).await.expect("made");
    let mut looks = Vec::new();
    for path in ["preview?unedited=true", "thumbnail?unedited=true", "unedited"] {
        looks.push(look(app, session, &format!("/api/assets/{asset}/{path}")).await);
    }
    looks.push(look(app, session, &format!("/api/assets/{asset}/resources/{resource}/preview")).await);
    looks.dedup();
    assert_eq!(looks.len(), 1, "{looks:?}");
    looks[0]
}

/// How everything looks that shows the photo as it is.
async fn shown(app: &TestApp, session: &Session, asset: Uuid) -> Look {
    let mut looks = vec![look(app, session, &format!("/api/assets/{asset}/preview")).await];
    let copy = ordered(app, session, &json!({ "assetIds": [asset] })).await;
    step(app, &copy).await;
    looks.push(look(app, session, &format!("/api/copies/{copy}/files/{asset}")).await);
    run_now(app.state(), Job::BarePhoto(BarePhoto { asset })).await.expect("made");
    for file in std::fs::read_dir(app.state().derived().bare_dir()).expect("made") {
        let path = file.expect("readable").path();
        looks.push(Look::of(&std::fs::read(&path).expect("made")));
        std::fs::remove_file(path).expect("removed");
    }
    assert_eq!(looks.len(), 3);
    looks.dedup();
    assert_eq!(looks.len(), 1, "{looks:?}");
    looks[0]
}

#[tokio::test]
async fn an_edit_and_all_that_is_made_of_a_photo_stay_on_one_picture() {
    for expected in [Look::Camera, Look::Flat] {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = raw(&app, &anna, 0, expected).await;
        assert_eq!(unedited(&app, &anna, asset).await, expected);
        assert_eq!(shown(&app, &anna, asset).await, expected);

        for quarters in [1, 2] {
            applied(&app, &anna, &set(asset, &turned(quarters))).await;
            draw(&app, asset).await;
            assert_eq!(shown(&app, &anna, asset).await, expected);
        }
        // An editor may still begin with what there was before.
        assert_eq!(unedited(&app, &anna, asset).await, expected);

        applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
        draw(&app, asset).await;
        derive(&app, asset).await;
        app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
        assert_eq!(shown(&app, &anna, asset).await, expected, "without its edit");
    }
}

#[tokio::test]
async fn a_copy_in_another_library_is_developed_as_the_photo() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = raw(&app, &anna, 0, Look::Flat).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    crate::api::assets::tests::move_to(&app, &anna, &[asset], "shared").await;

    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);

    let copies = app.send(request(Method::GET, "/api/sync").session(&ben).empty()).await.json()["assets"].clone();
    let copy: Uuid = copies[0]["id"].as_str().expect("an id").parse().expect("a UUID");
    assert_ne!(copy, asset);
    derive(&app, copy).await;
    draw(&app, copy).await;
    assert_eq!(shown(&app, &ben, copy).await, Look::Flat);
}

#[tokio::test]
async fn the_kept_duplicate_is_developed_as_the_one_whose_edits_it_takes_over() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let merged = async |kept: Uuid, other: Uuid| {
        let group = group(&app, "similar", &[kept, other]).await;
        let merge =
            json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
        applied(&app, &anna, &merge).await;
        app.query_i64(DERIVED, [kept.to_string()]).await
    };
    let other = raw(&app, &anna, 0, Look::Flat).await;
    applied(&app, &anna, &set(other, &turned(1))).await;
    let kept = raw(&app, &anna, 1, Look::Camera).await;

    assert_eq!(merged(kept, other).await, 1, "its own picture has to be made anew");
    derive(&app, kept).await;
    draw(&app, kept).await;
    assert_eq!(unedited(&app, &anna, kept).await, Look::Flat);
    app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
    assert_eq!(shown(&app, &anna, kept).await, Look::Flat);

    // One with edits of its own goes on from the picture these were made on.
    let edited = raw(&app, &anna, 2, Look::Camera).await;
    applied(&app, &anna, &set(edited, &turned(1))).await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [edited] })).await;
    assert_eq!(merged(edited, kept).await, 0);
    draw(&app, edited).await;
    assert_eq!(shown(&app, &anna, edited).await, Look::Camera);
    assert_ne!(super::tests::shown(&app, &anna, edited).await["edit"], Value::Null);
}

/// A later decoder may know the camera, and then an edit would be on another picture than the one it was made on.
#[tokio::test]
async fn a_raw_that_is_not_developed_stays_as_it_is_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let process = async |file: &std::path::Path| {
        let asset = app.upload(&anna, "photo", file).await;
        derive(&app, asset).await;
        app.query_i64("SELECT raw_process FROM assets WHERE id = ?1", [asset.to_string()]).await
    };
    assert_eq!(process(&fixtures::four_colored_raw(dir.path(), "four.dng")).await, 1, "four colours");
    assert_eq!(process(&fixtures::raw_with_preview(dir.path(), "large.dng", 0)).await, 1, "a large JPEG");
    assert_eq!(process(&fixtures::flat_raw(dir.path(), "small.dng", 0)).await, 2, "a small JPEG");
    assert_eq!(process(&fixtures::bare_raw(dir.path(), "bare.dng")).await, 2, "no JPEG");
}

#[tokio::test]
async fn a_photo_that_cannot_be_drawn_anew_stays_as_it_is() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(&anna, "photo", &fixtures::four_colored_raw(dir.path(), "a.dng")).await;
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    derive(&app, asset).await;
    app.sql("DELETE FROM jobs", []).await;
    updated(&app).await;

    derive_waiting(&app, asset).await;

    // Not the picture itself: older versions of LibRaw develop four colours a little differently each time.
    assert_eq!(app.query_i64("SELECT raw_process FROM assets", []).await, 1);
    assert_eq!(app.query_i64("SELECT count(*) FROM raw_redraws", []).await, 0);
}

/// Has the photos that are there looked at as an update does, those with an edit left out.
async fn updated(app: &TestApp) {
    app.sql(
        "INSERT INTO raw_redraws (asset_id, state) SELECT id, 'unknown' FROM assets \
         WHERE raw_process = 1 AND id NOT IN (SELECT asset_id FROM edit_history)",
        [],
    )
    .await;
    run_now(app.state(), Job::FindRawsToRedraw).await.expect("looked at");
}

async fn waiting(app: &TestApp, asset: Uuid) -> bool {
    app.query_i64(DERIVED, [asset.to_string()]).await > 0
}

/// Runs what waits to be made of the photo's file.
async fn derive_waiting(app: &TestApp, asset: Uuid) {
    assert!(waiting(app, asset).await);
    app.sql("DELETE FROM jobs WHERE kind = 'derive' AND payload LIKE '%' || ?1 || '%'", [asset.to_string()]).await;
    derive(app, asset).await;
}

/// The id of a command that was made this many milliseconds from now.
fn made(offset: i64) -> Uuid {
    let at = u64::try_from(crate::db::now_ms() + offset).expect("after 1970");
    let time =
        uuid::Timestamp::from_unix(uuid::NoContext, at / 1000, u32::try_from(at % 1000).expect("small") * 1_000_000);
    Uuid::new_v7(time)
}

#[tokio::test]
async fn photos_nobody_edited_are_drawn_anew_and_edited_ones_never() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let edited = raw(&app, &anna, 0, Look::Flat).await;
    applied(&app, &anna, &set(edited, &turned(1))).await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [edited] })).await;
    let untouched = raw(&app, &anna, 1, Look::Flat).await;
    assert_eq!(unedited(&app, &anna, untouched).await, Look::Flat);
    let before = super::tests::shown(&app, &anna, untouched).await["thumbhash"].clone();

    updated(&app).await;

    assert!(!waiting(&app, edited).await);
    derive_waiting(&app, untouched).await;
    assert_eq!(unedited(&app, &anna, untouched).await, Look::Camera, "nothing made before is left in the way");
    assert_eq!(shown(&app, &anna, untouched).await, Look::Camera);
    assert_ne!(super::tests::shown(&app, &anna, untouched).await["thumbhash"], before);

    run_now(app.state(), Job::FindRawsToRedraw).await.expect("nothing left");
    assert!(!waiting(&app, untouched).await && !waiting(&app, edited).await);
    derive(&app, edited).await;
    app.sql("DELETE FROM jobs", []).await;
    assert_eq!(shown(&app, &anna, edited).await, Look::Flat);
    applied(&app, &anna, &set(untouched, &turned(1))).await;
    draw(&app, untouched).await;
    assert_eq!(shown(&app, &anna, untouched).await, Look::Camera, "a later edit is of the new picture");
}

#[tokio::test]
async fn a_photo_without_any_jpeg_is_drawn_anew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(&anna, "photo", &fixtures::bare_raw(dir.path(), "a.dng")).await;
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    derive(&app, asset).await;
    app.sql("DELETE FROM jobs", []).await;

    updated(&app).await;
    derive_waiting(&app, asset).await;

    assert_eq!(app.query_i64("SELECT raw_process FROM assets", []).await, 2);
    assert_eq!(app.query_i64("SELECT count(*) FROM raw_redraws WHERE state = 'redrawn'", []).await, 1);
}

#[tokio::test]
async fn a_photo_that_shows_a_jpeg_is_not_drawn_anew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let large = app.upload(&anna, "photo", &fixtures::raw_with_preview(dir.path(), "large.dng", 0)).await;
    let pair = raw(&app, &anna, 1, Look::Flat).await;
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    app.sql(
        "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, camera_raw, created_at) \
         SELECT 'processed', ?1, blob_sha256, 'full_size_photo', metadata, metadata_version, 'image', 0, 0 \
         FROM resources WHERE asset_id = ?2",
        [pair.to_string(), large.to_string()],
    )
    .await;
    app.sql("DELETE FROM jobs", []).await;

    updated(&app).await;

    assert!(!waiting(&app, large).await && !waiting(&app, pair).await);
    let process = "SELECT raw_process FROM assets WHERE id = ?1";
    assert_eq!(app.query_i64(process, [large.to_string()]).await, 1);
    assert_eq!(app.query_i64("SELECT count(*) FROM raw_redraws WHERE asset_id = ?1", [large.to_string()]).await, 0);
    assert_eq!(app.query_i64(process, [pair.to_string()]).await, 2, "its RAW is, once somebody looks at that");
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_tried_again_after_the_others() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (good, broken) = (raw(&app, &anna, 0, Look::Flat).await, raw(&app, &anna, 1, Look::Flat).await);
    app.sql("UPDATE resources SET metadata = '[]' WHERE asset_id = ?1", [broken.to_string()]).await;

    updated(&app).await;

    assert!(waiting(&app, good).await && !waiting(&app, broken).await);
    let tried = "SELECT attempts FROM raw_redraws WHERE asset_id = ?1 AND state = 'unknown'";
    assert_eq!(app.query_i64(tried, [broken.to_string()]).await, 1);
}

#[tokio::test]
async fn an_edit_that_waited_on_a_device_brings_back_the_picture_it_was_made_on() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (first, second) = (raw(&app, &anna, 0, Look::Flat).await, raw(&app, &anna, 1, Look::Flat).await);
    updated(&app).await;
    for asset in [first, second] {
        derive_waiting(&app, asset).await;
    }
    let edit = async |asset: Uuid, offset: i64, quarters: u8| {
        let sent = command_with(&app, &anna, made(offset), &set(asset, &turned(quarters))).await;
        assert_eq!(sent.status, StatusCode::OK, "{:?}", sent.body);
    };

    edit(first, -60_000, 1).await;
    derive_waiting(&app, first).await;
    draw(&app, first).await;
    assert_eq!(shown(&app, &anna, first).await, Look::Flat);
    assert_eq!(unedited(&app, &anna, second).await, Look::Camera);
    app.sql("DELETE FROM jobs", []).await;

    // What counts is the first edit there is: a later one that is older does not change its picture.
    edit(second, 60_000, 1).await;
    edit(second, -60_000, 2).await;
    draw(&app, second).await;
    assert!(!waiting(&app, second).await);
    assert_eq!(shown(&app, &anna, second).await, Look::Camera);
}

#[tokio::test]
async fn an_edit_that_arrives_before_a_photo_is_drawn_anew_keeps_its_picture() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (early, late) = (raw(&app, &anna, 0, Look::Flat).await, raw(&app, &anna, 1, Look::Flat).await);
    updated(&app).await;
    applied(&app, &anna, &set(early, &turned(1))).await;
    derive_waiting(&app, early).await;
    app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
    draw(&app, early).await;
    assert_eq!(shown(&app, &anna, early).await, Look::Flat);

    // One that arrives while it is being drawn.
    let state = app.state().clone();
    let drawing = tokio::spawn(async move { run_now(&state, Job::Derive(Derive { asset: late })).await });
    app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
    applied(&app, &anna, &set(late, &turned(1))).await;
    drawing.await.expect("ran").expect("drawn");
    if waiting(&app, late).await {
        derive_waiting(&app, late).await;
    }
    draw(&app, late).await;
    let process = app.query_i64("SELECT raw_process FROM assets WHERE id = ?1", [late.to_string()]).await;
    assert_eq!(shown(&app, &anna, late).await, if process == 1 { Look::Flat } else { Look::Camera });
}

#[tokio::test]
async fn a_copy_and_a_merge_go_on_with_what_is_left_to_draw_anew() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = raw(&app, &anna, 0, Look::Flat).await;
    updated(&app).await;
    crate::api::assets::tests::move_to(&app, &anna, &[asset], "shared").await;
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let left = "SELECT count(*) FROM raw_redraws r JOIN assets a ON a.id = r.asset_id \
        WHERE r.state = 'unknown' AND a.raw_process = 1";
    assert_eq!(app.query_i64(left, []).await, 1, "the copy is looked at, too");

    // The kept photo has the edits of another one now, whose picture is that from before.
    let (kept, other) = (raw(&app, &anna, 1, Look::Flat).await, raw(&app, &anna, 2, Look::Flat).await);
    applied(&app, &anna, &set(other, &turned(1))).await;
    app.sql("INSERT INTO raw_redraws (asset_id, state) VALUES (?1, 'due')", [kept.to_string()]).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    applied(&app, &anna, &merge).await;
    derive(&app, kept).await;
    draw(&app, kept).await;
    assert_eq!(unedited(&app, &anna, kept).await, Look::Flat);
}

/// Brings the database to a version of its schema.
fn migrate(app: &TestApp, version: usize) {
    let mut conn = rusqlite::Connection::open(app.state().config().database_path()).expect("the database");
    crate::store::migrate_to(&mut conn, version).expect("migrated");
}

/// The sensor data of many cameras have a margin around the photo that their JPEG shows.
#[tokio::test]
async fn edits_from_when_a_raw_had_the_size_of_its_sensor_stay_and_are_drawn_the_same() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let jpeg = dir.path().join("photo.jpg");
    let picture = image::RgbImage::from_fn(300, 200, |x, y| {
        let part = |place: u32, side: u32| u8::try_from(place * 255 / side).expect("a part of 255");
        image::Rgb([part(x, 300), part(y, 200), if (x / 20 + y / 20) % 2 == 0 { 40 } else { 200 }])
    });
    picture.save(&jpeg).expect("a photo");
    let mut photos = Vec::new();
    for (name, geometry) in [
        ("straightened.dng", json!({ "straighten": 3.0 })),
        ("tilted.dng", json!({ "straighten": -1.5, "perspective": { "vertical": 20.0, "horizontal": -10.0 } })),
    ] {
        let raw = fixtures::raw_around(dir.path(), name, &jpeg);
        fixtures::tag(&raw, &["-IFD0:DefaultCropSize=300 200", &format!("-IFD0:ImageDescription={name}")]);
        let asset = app.upload(&anna, "photo", &raw).await;
        derive(&app, asset).await;
        let mut edit = json!({
            "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
            "crop": { "left": 0.15, "top": 0.15, "width": 0.7, "height": 0.7 },
        });
        for (field, value) in geometry.as_object().expect("fields") {
            edit[field] = value.clone();
        }
        photos.push((asset, edit));
    }
    let sizes = async || {
        app.query_text(
            "SELECT group_concat(concat_ws(' ', a.width, a.height, r.width, r.height), ', ') \
             FROM assets a JOIN resources r ON r.asset_id = a.id",
        )
        .await
    };
    let kept = async || {
        app.query_text(
            "SELECT json_group_array(json_array(asset_id, settings, state, rendering_id, rendered_settings, \
               source_width, source_height, sha256, width, height) ORDER BY asset_id) FROM edits",
        )
        .await
    };
    let drawn = async || app.query_text("SELECT group_concat(sha256, ' ' ORDER BY asset_id) FROM edits").await;
    let before_sizes = 57;
    migrate(&app, before_sizes);
    assert_eq!(sizes().await, "320 240 320 240, 320 240 320 240");
    for (asset, edit) in &photos {
        applied(&app, &anna, &set(*asset, edit)).await;
        draw(&app, *asset).await;
    }
    let (before, pictures) = (kept().await, drawn().await);

    migrate(&app, before_sizes + 1);

    assert_eq!(sizes().await, "300 200 300 200, 300 200 300 200");
    assert_eq!(kept().await, before);
    for (asset, edit) in &photos {
        draw(&app, *asset).await;
        applied(&app, &anna, &set(*asset, edit)).await;
    }
    assert_eq!(kept().await, before, "nothing to draw");
    for (asset, _) in &photos {
        app.state().derived().remove_edited(*asset, |_| true).await.expect("removed");
        draw(&app, *asset).await;
    }
    assert_ne!(kept().await, before, "drawn anew");
    assert_eq!(drawn().await, pictures);
}
