//! RAWs with a small JPEG in them: an edit stays on the picture it was made on.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{applied, derive, draw, set, turned};
use crate::api::copies::tests::{ordered, step};
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::jobs::{BarePhoto, DrawUnedited, Job, PreviewResource, run_now};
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
        .query_text("SELECT id FROM resources ORDER BY id DESC LIMIT 1")
        .await
        .parse()
        .expect("the only file of the newest photo");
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
async fn what_does_not_get_the_light_of_a_small_jpeg_stays_as_it_is_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let process = async |file: &std::path::Path| {
        let asset = app.upload(&anna, "photo", file).await;
        derive(&app, asset).await;
        app.query_i64("SELECT raw_process FROM assets WHERE id = ?1", [asset.to_string()]).await
    };
    assert_eq!(process(&fixtures::bare_raw(dir.path(), "bare.dng")).await, 1, "no JPEG");
    assert_eq!(process(&fixtures::raw_with_preview(dir.path(), "large.dng", 0)).await, 1, "a large JPEG");
    assert_eq!(process(&fixtures::flat_raw(dir.path(), "small.dng", 0)).await, 2);
}
