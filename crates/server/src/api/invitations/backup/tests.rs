//! Restoring a backup in the web app of a server that has just been set up.

use std::path::Path;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use elea_protocol::{Restore, RestoreState};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use crate::storage::Sha256;
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, fixtures, request};

/// A server that runs, with two of Anna's photos, and its only snapshot.
struct Old {
    app: TestApp,
    anna: Session,
    token: String,
    photos: [Uuid; 2],
    hashes: [Sha256; 2],
    snapshot: String,
    media: TempDir,
}

async fn old() -> Old {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let (_, token) = app.device("anna").await;
    let media = tempfile::tempdir().expect("temporary directory");
    let mut hashes = Vec::new();
    let mut photos = Vec::new();
    for seed in 0..2 {
        let file = fixtures::picture(media.path(), &format!("{seed}.jpg"), seed);
        hashes.push(Sha256::of(&std::fs::read(&file).expect("photo")));
        photos.push(app.upload_from_app(&token, "photo", &format!("L{seed}/001"), &file).await);
    }
    let snapshot = crate::snapshots::make(app.state()).await.expect("snapshot").name;
    let (Ok(photos), Ok(hashes)) = (photos.try_into(), hashes.try_into()) else { unreachable!("two of each") };
    Old { app, anna, token, photos, hashes, snapshot, media }
}

/// A new server into whose data directory the files of `old` were copied.
fn fresh(old: &Old) -> TestApp {
    let app = TestApp::new();
    let (from, to) = (&old.app.state().config().data_dir, &app.state().config().data_dir);
    for dir in ["originals", "snapshots"] {
        copy_dir(&from.join(dir), &to.join(dir));
    }
    app
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("directory");
    for entry in std::fs::read_dir(from).expect("read") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy");
        }
    }
}

async fn show(app: &TestApp, token: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/invitations/{token}/backup")).empty()).await
}

async fn start(app: &TestApp, token: &str, body: &Value) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/invitations/{token}/backup")).json(body)).await
}

async fn finished(app: &TestApp, token: &str) -> Restore {
    for _ in 0..600 {
        let shown = show(app, token).await;
        assert_eq!(shown.status, StatusCode::OK, "{:?}", shown.body);
        let restore: Restore = serde_json::from_value(shown.json()["restore"].clone()).expect("a restore");
        if matches!(restore.state, RestoreState::Done | RestoreState::Failed) {
            return restore;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the restore does not end");
}

#[tokio::test]
async fn the_first_admins_invitation_restores_what_lies_in_the_data_directory() {
    let old = old().await;
    let app = fresh(&old);
    let token = app.invite(true).await;

    let offered = show(&app, &token).await;
    let started = start(&app, &token, &json!({ "snapshot": old.snapshot })).await;
    let restore = finished(&app, &token).await;

    assert_eq!(offered.status, StatusCode::OK);
    let offered = offered.json();
    assert_eq!(offered["restore"]["state"], "idle");
    assert_eq!(offered["snapshots"].as_array().map(Vec::len), Some(1));
    assert_eq!(offered["snapshots"][0]["name"], old.snapshot.as_str());
    assert_eq!(offered["snapshots"][0]["contents"], json!({ "photos": 2, "albums": 0, "users": 1 }));
    assert_eq!(started.status, StatusCode::ACCEPTED, "{:?}", started.body);
    assert_eq!((restore.state, restore.error.as_deref(), restore.missing), (RestoreState::Done, None, 0));
    assert_eq!((restore.checked, restore.to_check), (2, 2));
    assert!(!restore.secrets_sealed);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 2);
    assert_eq!(app.sign_in("anna", PASSWORD).await.status, StatusCode::NO_CONTENT);
    // What let somebody in before the disaster does not any more.
    let me = |request: crate::testing::TestRequest| app.send(request.empty());
    assert_eq!(me(request(Method::GET, "/api/me").session(&old.anna)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(me(request(Method::GET, "/api/me").bearer(&old.token)).await.status, StatusCode::UNAUTHORIZED);
    // And neither does what let this restore happen.
    let again = start(&app, &token, &json!({ "snapshot": old.snapshot })).await;
    assert_eq!((again.status, again.error()), (StatusCode::NOT_FOUND, "invitation_not_found".to_owned()));
    let stranger = app.invite(true).await;
    assert_eq!(show(&app, &stranger).await.error(), "server_in_use");
}

#[tokio::test]
async fn only_an_open_admin_invitation_on_a_server_without_accounts_restores() {
    let old = old().await;
    let app = fresh(&old);
    let (admin, member) = (app.invite(true).await, app.invite(false).await);
    let body = json!({ "snapshot": old.snapshot });

    for (token, status, code) in [
        (member.as_str(), StatusCode::FORBIDDEN, "forbidden"),
        ("garbage", StatusCode::NOT_FOUND, "invitation_not_found"),
    ] {
        let (shown, started) = (show(&app, token).await, start(&app, token, &body).await);
        assert_eq!((shown.status, shown.error()), (status, code.to_owned()));
        assert_eq!((started.status, started.error()), (status, code.to_owned()));
    }
    let foreign = app
        .send(
            request(Method::POST, &format!("/api/invitations/{admin}/backup"))
                .header("origin", "https://evil.example")
                .header("host", "localhost")
                .json(&body),
        )
        .await;
    assert_eq!((foreign.status, foreign.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));
    let unknown = start(&app, &admin, &json!({ "snapshot": "../elea.sqlite" })).await;
    assert_eq!((unknown.status, unknown.error()), (StatusCode::NOT_FOUND, "snapshot_not_found".to_owned()));

    app.sign_up("ben", true).await;

    let (shown, started) = (show(&app, &admin).await, start(&app, &admin, &body).await);
    assert_eq!((shown.status, shown.error()), (StatusCode::CONFLICT, "server_in_use".to_owned()));
    assert_eq!((started.status, started.error()), (StatusCode::CONFLICT, "server_in_use".to_owned()));
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
}

#[tokio::test]
async fn an_account_made_while_the_originals_are_read_stops_the_restore() {
    let old = old().await;
    let app = fresh(&old);
    let token = app.invite(true).await;
    // The restore waits for its turn to write while the account is created.
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (holding, holds) = tokio::sync::oneshot::channel();
    let store = app.store().clone();
    let writer = std::thread::spawn(move || {
        store.exclusively(|conn| {
            holding.send(()).expect("the test waits");
            held.recv().expect("released");
            crate::db::users::create(
                conn,
                &crate::db::users::NewUser { username: "ben", name: "Ben", password_hash: None, is_admin: true },
                0,
            )
            .expect("an account");
        });
    });
    holds.await.expect("held");

    start(&app, &token, &json!({ "snapshot": old.snapshot })).await;
    for _ in 0..600 {
        if app.state().restores().last().state == RestoreState::Switching {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    release.send(()).expect("the writer waits");
    writer.join().expect("written");
    while app.state().restores().last().state == RestoreState::Switching {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let restore = app.state().restores().last();
    assert_eq!((restore.state, restore.error.as_deref()), (RestoreState::Failed, Some("server_in_use")));
    assert_eq!(app.query_text("SELECT group_concat(username) FROM users").await, "ben");
    assert_eq!(show(&app, &token).await.error(), "server_in_use");
}

#[tokio::test]
async fn a_backup_with_missing_originals_is_restored_only_when_asked_and_phones_send_them_again() {
    let old = old().await;
    let app = fresh(&old);
    let token = app.invite(true).await;
    let missing = app.state().storage().original_path(old.hashes[0]);
    std::fs::remove_file(&missing).expect("remove");
    let damaged = app.state().storage().original_path(old.hashes[1]);
    let mut bytes = std::fs::read(&damaged).expect("read");
    bytes[100] ^= 0xff;
    std::fs::write(&damaged, bytes).expect("damage");

    start(&app, &token, &json!({ "snapshot": old.snapshot })).await;
    let refused = finished(&app, &token).await;
    let nothing = app.query_i64("SELECT count(*) FROM users", []).await;
    start(&app, &token, &json!({ "snapshot": old.snapshot, "withoutMissing": true })).await;
    let restored = finished(&app, &token).await;

    assert_eq!((refused.state, refused.error.as_deref()), (RestoreState::Failed, Some("originals_incomplete")));
    assert_eq!((refused.missing, nothing), (2, 0));
    assert_eq!((restored.state, restored.missing), (RestoreState::Done, 2));
    assert_eq!(app.query_i64("SELECT count(*) FROM blob_checks WHERE problem IS NOT NULL", []).await, 2);

    let (_, phone) = app.device("anna").await;
    let ask = |uri: &'static str, body: Value| app.send(request(Method::POST, uri).bearer(&phone).json(&body));
    let items: Vec<_> = (0..2)
        .map(|n| json!({ "localId": format!("L{n}/001"), "role": "photo", "sha256": old.hashes[n].to_string() }))
        .collect();
    let hashes = json!({ "sha256": old.hashes.map(|hash| hash.to_string()) });
    let checked = ask("/api/uploads/check", json!({ "items": items })).await.json();
    let unsafe_yet = ask("/api/uploads/confirm", hashes.clone()).await.json();
    assert_eq!((&checked["items"][0]["found"], &checked["items"][1]["found"]), (&Value::Null, &Value::Null));
    assert_eq!(unsafe_yet["stored"], json!([]), "neither may be removed from the phone");

    for (n, photo) in old.photos.iter().enumerate() {
        let file = old.media.path().join(format!("{n}.jpg"));
        assert_eq!(app.upload_from_app(&phone, "photo", &format!("L{n}/001"), &file).await, *photo);
    }
    assert_eq!(ask("/api/uploads/confirm", hashes).await.json()["stored"].as_array().map(Vec::len), Some(2));
    for hash in old.hashes {
        let bytes = std::fs::read(app.state().storage().original_path(hash)).expect("original");
        assert_eq!(Sha256::of(&bytes), hash);
    }
}
