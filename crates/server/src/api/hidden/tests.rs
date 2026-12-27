//! The area of what a user hides: closed until its user confirmed who they are for it, and the only place that tells of
//! it.

use std::time::Instant;

use axum::http::{Method, StatusCode, header};
use elea_protocol::ConfirmationPurpose;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::notices::tests::notices;
use crate::api::timeline::tests::{DAY, MAY, add, ids_in, stack};
use crate::api::{command, shared_with};
use crate::auth::confirmation;
use crate::jobs::{Derive, Job, run_now};
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, fixtures, request};

const AREA: &str = "/api/hidden/assets";
const LIBRARY: &str = "/api/timeline?scope=all&month=2024-05";
const UNKNOWN: Uuid = Uuid::max();
const NOTHING: [Uuid; 0] = [];

async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

async fn confirm(app: &TestApp, session: &Session, purpose: &str) {
    let body = json!({ "password": PASSWORD, "purpose": purpose });
    let response = app.send(request(Method::POST, "/api/me/confirmation").session(session).json(&body)).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{:?}", response.body);
}

async fn hide(app: &TestApp, session: &Session, assets: &[Uuid]) {
    let hidden = command(app, session, &json!({ "type": "hide", "assetIds": assets })).await;
    assert_eq!(hidden.status, StatusCode::OK, "{:?}", hidden.body);
}

/// Does `what` of the area to the assets.
async fn act(app: &TestApp, session: &Session, what: &str, assets: &[Uuid]) -> TestResponse {
    let body = json!({ "assetIds": assets });
    app.send(request(Method::POST, &format!("{AREA}/{what}")).session(session).json(&body)).await
}

async fn done(app: &TestApp, session: &Session, what: &str, assets: &[Uuid]) {
    let response = act(app, session, what, assets).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{what}: {:?}", response.body);
}

fn outcome(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn closed() -> (StatusCode, String) {
    (StatusCode::FORBIDDEN, "confirmation_required".to_owned())
}

fn not_found() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "asset_not_found".to_owned())
}

/// The ids the area lists, as `query` asks.
async fn listed(app: &TestApp, session: &Session, query: &str) -> Vec<Value> {
    let page = get(app, session, &format!("{AREA}{query}")).await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.body);
    page.json()["assets"].as_array().expect("assets").iter().map(|item| item["asset"]["id"].clone()).collect()
}

async fn session_id(app: &TestApp) -> Uuid {
    app.query_text("SELECT id FROM sessions ORDER BY id LIMIT 1").await.parse().expect("an id")
}

#[tokio::test]
async fn a_closed_area_answers_alike_whatever_there_is() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let hidden = add(&app, &anna, "personal", 1, Some(MAY)).await;
    hide(&app, &anna, &[hidden]).await;

    for (session, asset) in [(&anna, hidden), (&anna, UNKNOWN), (&ben, hidden)] {
        let mut answers = vec![get(&app, session, AREA).await];
        for picture in ["thumbnail", "preview", "video?codecs=h264", "original"] {
            answers.push(get(&app, session, &format!("{AREA}/{asset}/{picture}")).await);
        }
        for what in ["unhide", "trash", "restore", "delete"] {
            answers.push(act(&app, session, what, &[asset]).await);
        }
        for answer in answers {
            assert_eq!(outcome(&answer), closed());
            assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
        }
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM hidden_assets", []).await, 1);
    let nobody = app.send(request(Method::GET, AREA).empty()).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_area_and_the_account_are_confirmed_for_each_on_its_own() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let session = session_id(&app).await;
    let account = || app.state().confirmations().require(session, Instant::now()).is_ok();

    confirm(&app, &anna, "account").await;
    assert!(account());
    assert_eq!(outcome(&get(&app, &anna, AREA).await), closed());

    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let session = session_id(&app).await;
    confirm(&app, &anna, "hidden").await;
    assert_eq!(get(&app, &anna, AREA).await.status, StatusCode::OK);
    assert!(app.state().confirmations().require(session, Instant::now()).is_err());
    let cookie = app.sign_in("anna", PASSWORD).await.session_cookie().expect("a cookie");
    let other = Session { cookie, ..anna.clone() };
    assert_eq!(outcome(&get(&app, &other, AREA).await), closed(), "another browser");
}

#[tokio::test]
async fn the_area_closes_a_while_after_its_last_use_and_when_asked_to() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let session = session_id(&app).await;
    let ago = |seconds| Instant::now().checked_sub(confirmation::LIFETIME).expect("an instant") + seconds;
    let confirmations = app.state().confirmations();

    confirmations.confirm(session, ConfirmationPurpose::Hidden, ago(std::time::Duration::from_secs(20)));
    assert_eq!(get(&app, &anna, AREA).await.status, StatusCode::OK);
    let soon = Instant::now() + confirmation::LIFETIME.mul_f64(0.9);
    assert!(confirmations.keep_hidden_open(session, soon).is_ok(), "counts from the last use");
    confirmations.confirm(session, ConfirmationPurpose::Hidden, ago(std::time::Duration::ZERO));
    assert_eq!(outcome(&get(&app, &anna, AREA).await), closed());

    confirm(&app, &anna, "hidden").await;
    let close = || app.send(request(Method::DELETE, "/api/hidden/open").session(&anna).empty());
    assert_eq!(close().await.status, StatusCode::NO_CONTENT);
    assert_eq!(outcome(&get(&app, &anna, AREA).await), closed());
    assert_eq!(close().await.status, StatusCode::NO_CONTENT, "closed already");
}

#[tokio::test]
async fn lists_all_the_user_hides_the_newest_first() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let burst = [add(&app, &anna, "shared", 1, Some(MAY)).await, add(&app, &anna, "shared", 2, Some(MAY + 1)).await];
    stack(&app, &burst, burst[0]).await;
    let copy = add(&app, &ben, "personal", 1, Some(MAY)).await;
    let trashed = add(&app, &ben, "personal", 3, Some(MAY + DAY)).await;
    let annas = add(&app, &anna, "shared", 4, Some(MAY)).await;
    let seen = add(&app, &ben, "personal", 5, Some(MAY)).await;
    hide(&app, &ben, &[burst[0], trashed]).await;
    hide(&app, &anna, &[annas]).await;
    confirm(&app, &ben, "hidden").await;
    done(&app, &ben, "trash", &[trashed]).await;

    assert_eq!(
        listed(&app, &ben, "").await,
        [json!(trashed), json!(burst[1]), json!(burst[0])],
        "without {copy} and {seen}"
    );
    assert_eq!(listed(&app, &ben, "?limit=1&offset=1").await, [json!(burst[1])]);
    let page = get(&app, &ben, &format!("{AREA}?limit=2")).await.json();
    assert_eq!(page["hasMore"], true);
    let trash = &page["assets"][0]["trash"];
    assert_eq!((&trash["trashedBy"]["name"], &trash["daysLeft"]), (&json!("ben"), &json!(30)));
    assert_eq!((&page["assets"][1]["trash"], &page["assets"][1]["asset"]["stack"]), (&Value::Null, &Value::Null));
    assert_eq!(get(&app, &ben, &format!("{AREA}?limit=0")).await.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn pictures_of_what_is_hidden_come_from_the_area_alone_and_are_not_kept() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let photo = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 1)).await;
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "b.mp4")).await;
    let seen = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "c.jpg", 2)).await;
    for asset in [photo, video, seen] {
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("pictures");
    }
    let addresses = [
        (photo, "thumbnail", StatusCode::OK),
        (photo, "preview", StatusCode::OK),
        (photo, "original", StatusCode::OK),
        (video, "video?codecs=h264,aac", StatusCode::OK),
    ];
    hide(&app, &anna, &[photo, video]).await;
    confirm(&app, &anna, "hidden").await;
    confirm(&app, &ben, "hidden").await;

    for (asset, picture, status) in addresses {
        let uri = format!("{AREA}/{asset}/{picture}");
        let shown = get(&app, &anna, &uri).await;
        assert_eq!(
            (shown.status, &shown.headers[header::CACHE_CONTROL]),
            (status, &"no-store".parse().expect("value"))
        );
        assert_eq!(outcome(&get(&app, &ben, &uri).await), not_found());
        assert_eq!(outcome(&get(&app, &anna, &format!("{AREA}/{seen}/{picture}")).await), not_found());
        if picture != "original" {
            let outside = get(&app, &anna, &format!("/api/assets/{asset}/{picture}")).await;
            assert_eq!(outcome(&outside), not_found(), "also while the area is open");
        }
    }
}

#[tokio::test]
async fn what_is_unhidden_is_where_it_was_with_all_that_went_with_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photos =
        [add(&app, &anna, "personal", 1, Some(MAY)).await, add(&app, &anna, "personal", 2, Some(MAY + 1)).await];
    stack(&app, &photos, photos[0]).await;
    let other = add(&app, &anna, "personal", 3, Some(MAY + DAY)).await;
    let seen = add(&app, &anna, "personal", 4, Some(MAY + 2 * DAY)).await;
    hide(&app, &anna, &[photos[0], other]).await;
    confirm(&app, &anna, "hidden").await;

    let refused = act(&app, &anna, "unhide", &[photos[1], seen, UNKNOWN]).await;
    assert_eq!(outcome(&refused), (StatusCode::NOT_FOUND, "assets_not_found".to_owned()));
    assert_eq!(refused.json()["assetIds"], json!([seen, UNKNOWN]));
    assert_eq!(listed(&app, &anna, "").await.len(), 3, "all or nothing");
    assert_eq!(act(&app, &anna, "unhide", &[]).await.status, StatusCode::BAD_REQUEST);

    done(&app, &anna, "unhide", &[photos[1]]).await;

    assert_eq!(listed(&app, &anna, "").await, [json!(other)]);
    assert_eq!(ids_in(&app, &anna, LIBRARY).await, [seen, photos[0]], "the stack with its key photo");
}

#[tokio::test]
async fn what_is_hidden_stays_so_in_the_trash_until_it_is_deleted_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let annas = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let own = add(&app, &ben, "shared", 2, Some(MAY + DAY)).await;
    hide(&app, &ben, &[annas, own]).await;
    confirm(&app, &ben, "hidden").await;
    let ordinary = async |kind: &str| command(&app, &ben, &json!({ "type": kind, "assetIds": [own] })).await.error();
    for kind in ["trash", "restore", "deletePermanently"] {
        assert_eq!(ordinary(kind).await, "assets_not_found", "outside the area there is no such photo");
    }
    assert_eq!(
        outcome(&act(&app, &ben, "delete", &[own]).await),
        (StatusCode::CONFLICT, "asset_not_trashed".to_owned())
    );

    done(&app, &ben, "trash", &[annas, own]).await;

    assert_eq!(ids_in(&app, &anna, LIBRARY).await, NOTHING, "gone for everybody");
    assert_eq!(notices(&app, &anna).await["notices"][0]["count"], 1, "who contributed it is told as ever");
    let trash =
        async |session| get(&app, session, "/api/trash").await.json()["assets"].as_array().expect("a list").len();
    assert_eq!((trash(&anna).await, trash(&ben).await), (2, 0));
    assert_eq!(listed(&app, &ben, "").await.len(), 2);
    done(&app, &ben, "restore", &[annas]).await;
    assert_eq!(ids_in(&app, &anna, LIBRARY).await, [annas]);
    assert_eq!(ids_in(&app, &ben, LIBRARY).await, NOTHING);

    done(&app, &ben, "trash", &[annas]).await;
    let refused = act(&app, &ben, "delete", &[annas, own]).await;
    assert_eq!(outcome(&refused), (StatusCode::FORBIDDEN, "delete_forbidden".to_owned()));
    assert_eq!(refused.json()["assetIds"], json!([annas]));
    done(&app, &ben, "delete", &[own]).await;
    assert_eq!(listed(&app, &ben, "").await, [json!(annas)]);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 1);
}
