//! What members say photos show or do not, through the API.

use axum::http::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::libraries::tests::leave;
use crate::api::timeline::tests::get;
use crate::api::{command, move_to, shared_with, shown};
use crate::jobs::contents::tests::{sorted, traits_of};
use crate::testing::{Session, TestApp};

fn said(assets: &[Uuid], content: &str, belongs: bool) -> Value {
    json!({ "type": "setContent", "assetIds": assets, "content": content, "belongs": belongs })
}

async fn say(app: &TestApp, session: &Session, assets: &[Uuid], content: &str, belongs: bool) {
    let response = command(app, session, &said(assets, content, belongs)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn holds(app: &TestApp, session: &Session, collection: &str) -> u64 {
    let listed = get(app, session, "/api/collections?scope=all").await;
    let of = |entry: &&Value| entry["collection"] == collection;
    listed.as_array().expect("a list").iter().find(of).map_or(0, |entry| entry["assetCount"].as_u64().expect("a count"))
}

#[tokio::test]
async fn a_correction_counts_for_every_member_and_can_be_taken_back() {
    let app = TestApp::new();
    app.install_models();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let (first, second) = (sorted(&app, &anna, dir.path(), "red").await, sorted(&app, &anna, dir.path(), "red").await);
    move_to(&app, &anna, &[first, second], "shared").await;
    assert_eq!((holds(&app, &anna, "documents").await, holds(&app, &ben, "documents").await), (2, 2));
    let before = app.latest(&anna).await;

    say(&app, &ben, &[first, first], "document", false).await;

    assert!(app.latest(&anna).await > before, "her devices hear of it");
    assert_eq!((holds(&app, &anna, "documents").await, holds(&app, &ben, "documents").await), (1, 1));
    assert_eq!(shown(&app, &anna, first).await["traits"]["document"], false);
    assert_eq!(shown(&app, &anna, second).await["traits"]["document"], true);
    say(&app, &anna, &[first], "document", true).await;
    assert_eq!(holds(&app, &ben, "documents").await, 2);
    say(&app, &anna, &[first], "handwriting", true).await;
    assert_eq!(holds(&app, &ben, "handwriting").await, 1);
    let after = app.latest(&anna).await;
    say(&app, &anna, &[first], "handwriting", true).await;
    assert_eq!(app.latest(&anna).await, after, "said already");
}

#[tokio::test]
async fn only_members_correct_and_only_photos_outside_the_trash() {
    let app = TestApp::new();
    app.install_models();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let dir = tempfile::tempdir().expect("directory");
    let (photo, video, trashed) = (
        sorted(&app, &anna, dir.path(), "red").await,
        sorted(&app, &anna, dir.path(), "red").await,
        sorted(&app, &anna, dir.path(), "red").await,
    );
    app.sql("UPDATE assets SET kind = 'video' WHERE id = ?1", [video.to_string()]).await;
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
    let bens = sorted(&app, &ben, dir.path(), "red").await;

    for (session, assets, refusal) in [
        (&ben, vec![bens, photo], (StatusCode::NOT_FOUND, "assets_not_found", photo)),
        (&anna, vec![photo, bens], (StatusCode::NOT_FOUND, "assets_not_found", bens)),
        (&anna, vec![photo, trashed], (StatusCode::CONFLICT, "asset_trashed", trashed)),
        (&anna, vec![photo, video], (StatusCode::CONFLICT, "not_a_photo", video)),
    ] {
        let refused = command(&app, session, &said(&assets, "document", false)).await;
        let named = (refused.status, &*refused.error(), refused.json()["assetIds"].clone());
        assert_eq!(named, (refusal.0, refusal.1, json!([refusal.2])));
    }
    for (assets, content) in [(vec![], "document"), (vec![photo], "qrCode"), (vec![photo], "selfie")] {
        let refused = command(&app, &anna, &said(&assets, content, false)).await;
        assert_eq!((refused.status, &*refused.error()), (StatusCode::BAD_REQUEST, "invalid_request"), "{content}");
    }

    assert_eq!((traits_of(&app, photo).await, traits_of(&app, bens).await), ("document".into(), "document".into()));
    assert_eq!(app.query_i64("SELECT count(*) FROM content_choices", []).await, 0, "all of a command or nothing");
}

#[tokio::test]
async fn corrections_go_with_the_copies_of_a_member_who_leaves() {
    let app = TestApp::new();
    app.install_models();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let photo = sorted(&app, &anna, dir.path(), "red").await;
    move_to(&app, &anna, &[photo], "shared").await;
    say(&app, &ben, &[photo], "document", false).await;
    say(&app, &ben, &[photo], "illustration", true).await;

    assert!(leave(&app, &ben, "everything").await.status.is_success());

    assert_eq!((holds(&app, &ben, "documents").await, holds(&app, &ben, "illustrations").await), (0, 1));
    let kept = "SELECT count(*) FROM content_choices c JOIN photo_contents f ON f.asset_id = c.asset_id";
    assert_eq!(app.query_i64(kept, []).await, 4, "two for the photo and two for the copy");
}
