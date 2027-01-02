//! Going back to a snapshot on a running server.

use std::collections::BTreeSet;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use elea_protocol::{Restore, RestoreState, SnapshotChanges, SubjectKind};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::{Input, beside, go};
use crate::api::{command, command_with, cut, first, move_to, photos, shared_with, shown, trim, video};
use crate::db;
use crate::error::Error;
use crate::jobs::codes::tests::{poster, read_codes};
use crate::jobs::contents::tests::{sorted, traits_of};
use crate::jobs::faces::tests::recognised;
use crate::jobs::search::tests::indexed;
use crate::jobs::texts::tests::{page, recognised as read, words_of};
use crate::jobs::{Derive, DrawEdit, Job, run_now};
use crate::originals::identity::LibraryId;
use crate::restore::{Copy, RestoreError};
use crate::storage::Sha256;
use crate::store::Store;
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, UNNOTICED, fixtures, request};

const ALBUM: &str = "New since then";

/// Pictures, each with bytes of its own.
struct Camera {
    dir: TempDir,
    taken: u32,
}

impl Camera {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().expect("temporary directory"), taken: 0 }
    }

    fn shoot(&mut self) -> std::path::PathBuf {
        self.taken += 1;
        fixtures::picture(self.dir.path(), &format!("{}.jpg", self.taken), self.taken)
    }
}

fn hash_of(file: &Path) -> Sha256 {
    Sha256::of(&std::fs::read(file).expect("photo"))
}

async fn snapshot(app: &TestApp) -> String {
    crate::snapshots::make(app.state()).await.expect("snapshot").name
}

async fn compare(app: &TestApp, admin: &Session, name: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/admin/snapshots/{name}/changes")).session(admin).empty()).await
}

async fn start(app: &TestApp, admin: &Session, name: &str) -> TestResponse {
    let body = json!({ "albumName": ALBUM });
    app.send(request(Method::POST, &format!("/api/admin/snapshots/{name}/restore")).session(admin).json(&body)).await
}

async fn confirm(app: &TestApp, session: &Session) {
    let body = json!({ "password": PASSWORD });
    let response = app.send(request(Method::POST, "/api/me/confirmation").session(session).json(&body)).await;
    assert!(response.status.is_success(), "{:?}", response.body);
}

async fn finished(app: &TestApp) -> Restore {
    let started = Instant::now();
    loop {
        let restore = app.state().restores().last();
        if matches!(restore.state, RestoreState::Done | RestoreState::Failed) {
            return restore;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "going back does not end: {restore:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Goes back and checks that it changed what the comparison said before.
async fn go_back(app: &TestApp, admin: &Session, name: &str) -> Restore {
    let compared = compare(app, admin, name).await;
    assert_eq!(compared.status, StatusCode::OK, "{:?}", compared.body);
    let compared: SnapshotChanges = serde_json::from_value(compared.json()).expect("changes");
    confirm(app, admin).await;
    let started = start(app, admin, name).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{:?}", started.body);
    let restore = finished(app).await;
    assert_eq!((restore.state, restore.error.as_deref()), (RestoreState::Done, None));
    assert_eq!(restore.changes, Some(compared));
    sound(app).await;
    restore
}

/// The database is whole, and every file it refers to is stored with its bytes.
async fn sound(app: &TestApp) {
    let storage = app.state().storage().clone();
    app.store()
        .read(move |conn| {
            let broken = conn.prepare("PRAGMA foreign_key_check")?.query_map([], |_| Ok(()))?.count();
            assert_eq!(broken, 0, "references that lead nowhere");
            let check: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            assert_eq!(check, "ok");
            for blob in crate::restore::blobs(conn)? {
                storage.check(blob.sha256, blob.size).expect("a whole original");
            }
            Ok::<_, crate::store::Error>(())
        })
        .await
        .expect("read");
}

async fn run(app: &TestApp, session: &Session, body: Value) -> TestResponse {
    let response = command(app, session, &body).await;
    assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
    response
}

/// The names of the user's albums and how many photos each has.
async fn albums(app: &TestApp, session: &Session) -> BTreeSet<(String, i64)> {
    let user = session.id.clone();
    app.store()
        .read(move |conn| {
            let mut statement = conn.prepare(
                "SELECT al.name, (SELECT count(*) FROM album_assets e WHERE e.album_id = al.id) FROM albums al \
                 WHERE al.user_id = ?1",
            )?;
            let found = statement.query_map([user], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
            Ok::<_, crate::store::Error>(found)
        })
        .await
        .expect("albums")
}

/// Deletes assets for good, with their files, as when the day they are kept after that is over.
async fn delete_for_good(app: &TestApp, session: &Session, assets: &[Uuid]) {
    run(app, session, json!({ "type": "trash", "assetIds": assets })).await;
    run(app, session, json!({ "type": "deletePermanently", "assetIds": assets })).await;
    app.sql("UPDATE file_removals SET created_at = 0", []).await;
    run_now(app.state(), Job::RemoveFiles).await.expect("files removed");
}

async fn sees(app: &TestApp, session: &Session, asset: Uuid) -> bool {
    let response = app.send(request(Method::GET, &format!("/api/assets/{asset}")).session(session).empty()).await;
    response.status == StatusCode::OK
}

#[tokio::test]
async fn what_was_deleted_and_changed_comes_back_and_what_arrived_since_stays() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let (deleted, trashed, changed) = (
        app.upload(&anna, "photo", &camera.shoot()).await,
        app.upload(&anna, "photo", &camera.shoot()).await,
        app.upload(&anna, "photo", &camera.shoot()).await,
    );
    let trip = Uuid::now_v7();
    run(&app, &anna, json!({ "type": "createAlbum", "albumId": trip, "name": "Trip" })).await;
    run(&app, &anna, json!({ "type": "addToAlbum", "albumId": trip, "assetIds": [deleted, trashed] })).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": changed, "caption": "The lake" })).await;
    let before = snapshot(&app).await;

    run(&app, &anna, json!({ "type": "trash", "assetIds": [deleted, trashed] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [deleted] })).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": changed, "caption": "Oops" })).await;
    run(&app, &anna, json!({ "type": "deleteAlbum", "albumId": trip })).await;
    let mistake = Uuid::now_v7();
    run(&app, &anna, json!({ "type": "createAlbum", "albumId": mistake, "name": "Mistake" })).await;
    let since = app.upload(&anna, "photo", &camera.shoot()).await;
    run(&app, &anna, json!({ "type": "addToAlbum", "albumId": mistake, "assetIds": [since] })).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(
        restore.changes,
        Some(SnapshotChanges {
            photos_back: 2,
            photos_since: 1,
            photos_changed: 1,
            albums_back: 1,
            albums_undone: 1,
            ..SnapshotChanges::default()
        })
    );
    for asset in [deleted, trashed, changed, since] {
        assert_eq!(shown(&app, &anna, asset).await["trashedAt"], Value::Null, "{asset}");
    }
    assert_eq!(shown(&app, &anna, changed).await["caption"], "The lake");
    assert_eq!(albums(&app, &anna).await, BTreeSet::from([("Trip".to_owned(), 2), (ALBUM.to_owned(), 1)]));
    let saved = restore.saved_as.expect("the present was saved first");
    assert_ne!(saved, before);
    assert!(app.state().config().data_dir.join("snapshots").join(saved).is_file());
}

#[tokio::test]
async fn photos_are_in_the_collections_they_were_in() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let screenshot = |camera: &mut Camera| {
        let file = camera.shoot();
        fixtures::tag(&file, &["-UserComment=Screenshot"]);
        file
    };
    let (gone, kept) = (screenshot(&mut camera), screenshot(&mut camera));
    let gone = app.upload(&anna, "photo", &gone).await;
    let kept = app.upload(&anna, "photo", &kept).await;
    app.sql("INSERT INTO asset_traits_pending (asset_id) VALUES (?1)", [kept.to_string()]).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    run_now(app.state(), Job::FindTraits).await.expect("find traits");
    let since = app.upload(&anna, "photo", &screenshot(&mut camera)).await;

    go_back(&app, &anna, &before).await;

    for asset in [gone, kept, since] {
        assert!(sees(&app, &anna, asset).await, "{asset}");
    }
    let collections = app.send(request(Method::GET, "/api/collections?scope=all").session(&anna).empty()).await.json();
    let screenshots = collections.as_array().expect("a list").iter().find(|one| one["collection"] == "screenshots");
    assert_eq!(screenshots.map(|one| &one["assetCount"]), Some(&json!(3)), "{collections}");
    let pending = "SELECT count(*) FROM asset_traits_pending";
    assert_eq!(app.query_i64(pending, []).await, 1, "looked at again, as the snapshot had not");
}

#[tokio::test]
async fn what_photos_show_is_as_it_was_said_then() {
    let app = TestApp::new();
    app.install_models();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let say = async |asset: Uuid, content: &str, belongs: bool| {
        let said = json!({ "type": "setContent", "assetIds": [asset], "content": content, "belongs": belongs });
        run(&app, &anna, said).await;
    };
    let gone = sorted(&app, &anna, dir.path(), "red").await;
    let (kept, unsorted) = (sorted(&app, &anna, dir.path(), "red").await, sorted(&app, &anna, dir.path(), "red").await);
    let code = poster(&app, &anna, dir.path(), &["https://example.org"]).await;
    say(kept, "receipt", true).await;
    app.sql("DELETE FROM photo_contents WHERE asset_id = ?1", [unsorted.to_string()]).await;
    app.sql("DELETE FROM asset_traits WHERE asset_id = ?1", [unsorted.to_string()]).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    say(kept, "receipt", false).await;
    say(kept, "illustration", true).await;
    say(unsorted, "handwriting", true).await;
    read_codes(&app).await;
    let since = sorted(&app, &anna, dir.path(), "yellow").await;
    say(since, "receipt", true).await;

    go_back(&app, &anna, &before).await;

    let mut shown = Vec::new();
    for asset in [gone, kept, unsorted, code, since] {
        shown.push(traits_of(&app, asset).await);
    }
    assert_eq!(shown, ["document", "receipt", "document", "qr_code", "receipt"], "what was found since stands");
    let queued = "SELECT count(*) FROM jobs WHERE kind IN ('sort_contents', 'read_codes')";
    assert_eq!(app.query_i64(queued, []).await, 2);
}

#[tokio::test]
async fn stars_and_keywords_are_as_they_were() {
    let app = TestApp::new();
    app.install_models();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let mut shoot = async || app.upload(&anna, "photo", &camera.shoot()).await;
    let (gone, kept, unread) = (shoot().await, shoot().await, shoot().await);
    let label = async |assets: &[Uuid], stars: Option<u8>, add: &[&str], remove: &[&str]| {
        run(&app, &anna, json!({ "type": "setRating", "assetIds": assets, "rating": stars })).await;
        let words = json!({ "type": "changeKeywords", "assetIds": assets, "add": add, "remove": remove });
        run(&app, &anna, words).await;
    };
    label(&[gone, kept], Some(4), &["Zoo", "See"], &[]).await;
    label(&[kept], Some(4), &["Berg"], &["See"]).await;
    app.sql("INSERT INTO asset_labels_pending (asset_id) VALUES (?1)", [unread.to_string()]).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    label(&[kept], None, &["Now", "See"], &["Zoo"]).await;
    label(&[unread], Some(1), &["Early"], &[]).await;
    app.sql("DELETE FROM asset_labels_pending", []).await;
    let since = shoot().await;
    label(&[since], Some(2), &["Since"], &[]).await;

    let restore = go_back(&app, &anna, &before).await;

    let mut labels = Vec::new();
    for asset in [gone, kept, since, unread] {
        let shown = shown(&app, &anna, asset).await;
        labels.push(json!([shown["rating"], shown["keywords"]]));
    }
    assert_eq!(json!(labels), json!([[4, ["See", "Zoo"]], [4, ["Berg", "Zoo"]], [2, ["Since"]], [null, []]]));
    let waiting = "SELECT (SELECT count(*) FROM asset_labels_pending) \
                   + 10 * (SELECT count(*) FROM jobs WHERE kind = 'read_labels')";
    assert_eq!(app.query_i64(waiting, []).await, 11, "its file is asked again");
    assert_eq!(restore.changes.map(|changes| (changes.photos_back, changes.photos_since)), Some((1, 1)));
    let removed = "SELECT count(*) FROM asset_keywords WHERE belongs = 0";
    assert_eq!(app.query_i64(removed, []).await, 1, "what was taken away then is still");
    for (text, total) in [("zoo", 2), ("see", 1), ("berg", 1), ("now", 0), ("since", 1)] {
        let body = json!({ "text": text, "scope": "all" });
        let found = app.send(request(Method::POST, "/api/search").session(&anna).json(&body)).await.json();
        assert_eq!(found["total"], total, "{text}");
    }
}

/// What is in the `.xmp` files that came since stands again once they are read, but not above what somebody had decided.
#[tokio::test]
async fn sidecars_say_what_they_did_and_those_since_are_asked_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let mut shoot = async || app.upload(&anna, "photo", &camera.shoot()).await;
    let (gone, kept, decided) = (shoot().await, shoot().await, shoot().await);
    let xmp = |year: u32, word: &str| {
        fixtures::xmp(&format!(
            "<xmp:MetadataDate>{year}-01-01T00:00:00Z</xmp:MetadataDate><xmp:Rating>3</xmp:Rating>\
             <dc:subject><rdf:Bag><rdf:li>{word}</rdf:li></rdf:Bag></dc:subject>\
             <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{word}</rdf:li></rdf:Alt></dc:description>"
        ))
    };
    for photo in [gone, kept, decided] {
        app.sidecar(&anna.id, photo, &xmp(2024, "Then")).await;
    }
    run(&app, &anna, json!({ "type": "setCaption", "assetId": decided, "caption": null })).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": kept, "caption": "Mine" })).await;
    for photo in [kept, decided] {
        app.sidecar(&anna.id, photo, &xmp(2025, "Since")).await;
    }

    go_back(&app, &anna, &before).await;
    let told = async || {
        let mut told = Vec::new();
        for photo in [gone, kept, decided] {
            let shown = shown(&app, &anna, photo).await;
            told.push(json!([shown["keywords"], shown["caption"]]));
        }
        json!(told)
    };
    assert_eq!(told().await, json!([[["Then"], "Then"], [["Then"], "Then"], [["Then"], null]]));

    run_now(app.state(), Job::ReadLabels).await.expect("read");
    assert_eq!(told().await, json!([[["Then"], "Then"], [["Since"], "Since"], [["Since"], null]]));
    app.sidecar(&anna.id, gone, &xmp(2025, "Since")).await;
    assert_eq!(told().await[0], json!([["Since"], "Since"]), "what the file from then gave is still its own");
}

#[tokio::test]
async fn going_back_can_be_undone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let old = app.upload(&anna, "photo", &camera.shoot()).await;
    let gone = app.upload(&anna, "photo", &camera.shoot()).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": old, "caption": "Later" })).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    let since = app.upload(&anna, "photo", &camera.shoot()).await;
    let album = Uuid::now_v7();
    run(&app, &anna, json!({ "type": "createAlbum", "albumId": album, "name": "Later" })).await;
    run(&app, &anna, json!({ "type": "addToAlbum", "albumId": album, "assetIds": [since] })).await;
    app.sql("UPDATE assets SET created_at = created_at - 100", []).await;

    let saved = go_back(&app, &anna, &before).await.saved_as.expect("saved");
    assert!(sees(&app, &anna, gone).await && sees(&app, &anna, since).await);
    let listed = app.send(request(Method::GET, "/api/admin/snapshots").session(&anna).empty()).await.json();
    let marks: Vec<_> =
        listed.as_array().expect("snapshots").iter().map(|s| (&s["name"], &s["beforeRestore"])).collect();
    assert_eq!(marks, [(&json!(saved), &json!(true)), (&json!(before), &json!(false))]);
    let undone = go_back(&app, &anna, &saved).await;

    assert_eq!(shown(&app, &anna, old).await["caption"], "Later");
    assert_eq!(shown(&app, &anna, since).await["trashedAt"], Value::Null);
    assert_eq!(undone.changes.map(|changes| changes.photos_trashed), Some(1));
    assert_ne!(shown(&app, &anna, gone).await["trashedAt"], Value::Null, "it was deleted, and may still be wanted");
    assert_eq!(albums(&app, &anna).await, BTreeSet::from([("Later".to_owned(), 1)]));
}

#[tokio::test]
async fn photos_deleted_for_good_since_are_left_out_and_their_phones_send_them_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let (phone_id, phone) = app.device("anna").await;
    let (_, tablet) = app.device("anna").await;
    let mut camera = Camera::new();
    let (lost_file, kept_file) = (camera.shoot(), camera.shoot());
    let lost = app.upload_from_app(&phone, "photo", "L1/001", &lost_file).await;
    let kept = app.upload_from_app(&tablet, "photo", "T1/001", &kept_file).await;
    let before = snapshot(&app).await;
    delete_for_good(&app, &anna, &[lost]).await;
    assert!(!app.state().storage().original_path(hash_of(&lost_file)).exists());

    let restore = go_back(&app, &anna, &before).await;

    let changes = restore.changes.expect("changes");
    assert_eq!((changes.photos_lost, changes.photos_back, changes.devices_signed_out), (1, 0, 1));
    assert!(!sees(&app, &anna, lost).await && sees(&app, &anna, kept).await);
    let me = async |token: &str| app.send(request(Method::GET, "/api/me").bearer(token).empty()).await.status;
    assert_eq!((me(&phone).await, me(&tablet).await), (StatusCode::UNAUTHORIZED, StatusCode::OK));
    assert_eq!(app.query_i64("SELECT revoked_at IS NOT NULL FROM devices WHERE id = ?1", [phone_id]).await, 1);
    let (_, phone) = app.device("anna").await;
    let body =
        json!({ "items": [{ "localId": "L1/001", "role": "photo", "sha256": hash_of(&lost_file).to_string() }] });
    let checked = app.send(request(Method::POST, "/api/uploads/check").bearer(&phone).json(&body)).await.json();
    assert_eq!((&checked["items"][0]["found"], &checked["items"][0]["deleted"]), (&Value::Null, &json!(false)));
    let again = app.upload_from_app(&phone, "photo", "L1/001", &lost_file).await;
    assert!(sees(&app, &anna, again).await);
}

#[tokio::test]
async fn an_album_whose_cover_is_lost_goes_without_a_choice_and_others_have_theirs_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let (lost, kept) =
        (app.upload(&anna, "photo", &camera.shoot()).await, app.upload(&anna, "photo", &camera.shoot()).await);
    let trips = [("one", lost), ("other", kept)].map(|(name, cover)| (name, Uuid::now_v7(), cover));
    for (name, trip, cover) in trips {
        run(&app, &anna, json!({ "type": "createAlbum", "albumId": trip, "name": name })).await;
        run(&app, &anna, json!({ "type": "addToAlbum", "albumId": trip, "assetIds": [lost, kept] })).await;
        run(&app, &anna, json!({ "type": "setAlbumCover", "albumId": trip, "assetId": cover })).await;
    }
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "setAlbumCover", "albumId": trips[1].1, "assetId": null })).await;
    delete_for_good(&app, &anna, &[lost]).await;

    go_back(&app, &anna, &before).await;

    let covers = "SELECT group_concat(name || ' ' || ifnull(cover_id, '-'), ', ' ORDER BY name) FROM albums";
    assert_eq!(app.query_text(covers).await, format!("one -, other {kept}"));
}

#[tokio::test]
async fn an_original_damaged_since_is_not_taken_for_whole() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let file = camera.shoot();
    let photo = app.upload(&anna, "photo", &file).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [photo] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [photo] })).await;
    let path = app.state().storage().original_path(hash_of(&file));
    let mut bytes = std::fs::read(&path).expect("original");
    bytes[200] ^= 0xff;
    std::fs::write(&path, bytes).expect("damage");
    confirm(&app, &anna).await;

    start(&app, &anna, &before).await;
    let restore = finished(&app).await;

    assert_eq!(restore.state, RestoreState::Done);
    assert_eq!((restore.checked, restore.to_check), (1, 1));
    assert_eq!(restore.changes.map(|changes| (changes.photos_lost, changes.photos_back)), Some((1, 0)));
    sound(&app).await;
    let again = app.upload(&anna, "photo", &file).await;
    assert!(sees(&app, &anna, again).await);
    sound(&app).await;
}

#[tokio::test]
async fn the_shared_library_and_its_members_are_as_they_were() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let cleo = app.sign_up("cleo", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let mut camera = Camera::new();
    let annas = app.upload(&anna, "photo", &camera.shoot()).await;
    move_to(&app, &anna, &[annas], "shared").await;
    let before = snapshot(&app).await;
    // Cleo joins, and everybody puts something in.
    let library = app.query_text("SELECT id FROM libraries WHERE kind = 'shared'").await;
    let member = cleo.id.clone();
    app.store()
        .write(move |tx| {
            Ok::<_, crate::error::Error>(db::libraries::add_member(
                tx,
                library.parse().expect("id"),
                member.parse().expect("id"),
                0,
            )?)
        })
        .await
        .expect("a member");
    let bens = app.upload(&ben, "photo", &camera.shoot()).await;
    let cleos = app.upload(&cleo, "photo", &camera.shoot()).await;
    move_to(&app, &ben, &[bens], "shared").await;
    move_to(&app, &cleo, &[cleos], "shared").await;
    assert!(sees(&app, &anna, cleos).await && sees(&app, &cleo, annas).await);

    let changes = go_back(&app, &anna, &before).await.changes.expect("changes");

    assert_eq!((changes.members_back, changes.members_out), (vec![], vec!["cleo".to_owned()]));
    assert!(sees(&app, &anna, bens).await && sees(&app, &ben, bens).await, "Ben was a member then and is one now");
    assert!(sees(&app, &cleo, cleos).await, "Cleo's photo goes along with Cleo");
    for (who, asset) in [(&anna, cleos), (&ben, cleos), (&cleo, annas), (&cleo, bens)] {
        assert!(!sees(&app, who, asset).await);
    }
    assert_eq!(albums(&app, &ben).await, BTreeSet::from([(ALBUM.to_owned(), 1)]));
    assert_eq!(albums(&app, &cleo).await, BTreeSet::from([(ALBUM.to_owned(), 1)]));
    assert_eq!(albums(&app, &anna).await, BTreeSet::new());
}

#[tokio::test]
async fn what_somebody_hid_then_or_hides_now_is_hidden() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let mut camera = Camera::new();
    let picture = camera.shoot();
    let hidden_then = app.upload(&ben, "photo", &camera.shoot()).await;
    let hidden_since = app.upload(&ben, "photo", &camera.shoot()).await;
    let deleted = app.upload(&ben, "photo", &picture).await;
    let shared = app.upload(&anna, "photo", &camera.shoot()).await;
    move_to(&app, &anna, &[shared], "shared").await;
    let hide = async |assets: &[Uuid]| {
        let id = Uuid::now_v7();
        let hiding = json!({ "type": "hide", "assetIds": assets });
        assert_eq!(command_with(&app, &ben, id, &hiding).await.status, StatusCode::OK);
        id
    };
    let hiding = hide(&[hidden_then]).await;
    let before = snapshot(&app).await;
    let undo = json!({ "type": "undoHide", "commandId": hiding });
    assert_eq!(command(&app, &ben, &undo).await.status, StatusCode::OK);
    // Going back leaves out what was sent again, as the photo deleted since is back.
    delete_for_good(&app, &ben, &[deleted]).await;
    let sent_again = app.upload(&ben, "photo", &picture).await;
    let arrived = app.upload(&ben, "photo", &camera.shoot()).await;
    let seen = app.upload(&ben, "photo", &camera.shoot()).await;
    hide(&[hidden_since, sent_again, arrived, shared]).await;

    go_back(&app, &anna, &before).await;

    for asset in [hidden_then, hidden_since, deleted, arrived, shared] {
        assert!(!sees(&app, &ben, asset).await);
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM hidden_assets", []).await, 5);
    assert!(sees(&app, &ben, seen).await && sees(&app, &anna, shared).await);
}

#[tokio::test]
async fn a_shared_library_founded_since_is_gone_and_its_members_are_named_as_they_are_called_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    app.sign_up("cleo", false).await;
    let before = snapshot(&app).await;
    shared_with(&app, &anna, &[&ben]).await;

    let back = go_back(&app, &anna, &before).await;
    let changes = back.changes.expect("changes");
    assert_eq!(
        (changes.members_back, changes.members_out),
        (vec![], vec!["anna".to_owned(), "ben".to_owned()]),
        "Cleo was never in it"
    );

    app.store()
        .write(|tx| {
            Ok::<_, crate::store::Error>(tx.execute("UPDATE users SET name = 'Benjamin' WHERE name = 'ben'", [])?)
        })
        .await
        .expect("renamed");
    let undone = go_back(&app, &anna, &back.saved_as.expect("saved")).await.changes.expect("changes");
    assert_eq!(
        (undone.members_back, undone.members_out),
        (vec!["Benjamin".to_owned(), "anna".to_owned()], vec![]),
        "an account keeps the name it has now"
    );
}

#[tokio::test]
async fn what_arrived_since_is_not_shown_to_somebody_who_left_since() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let mut camera = Camera::new();
    let bens = app.upload(&ben, "photo", &camera.shoot()).await;
    move_to(&app, &ben, &[bens], "shared").await;
    let before = snapshot(&app).await;
    let left = app
        .send(request(Method::POST, "/api/libraries/shared/leave").session(&ben).json(&json!({ "keep": "mine" })))
        .await;
    assert!(left.status.is_success(), "{:?}", left.body);
    let private = app.upload(&anna, "photo", &camera.shoot()).await;
    move_to(&app, &anna, &[private], "shared").await;

    let changes = go_back(&app, &anna, &before).await.changes.expect("changes");

    assert_eq!((changes.members_back, changes.members_out), (vec!["ben".to_owned()], vec![]));
    assert!(sees(&app, &anna, private).await);
    assert!(!sees(&app, &ben, private).await, "Ben is a member again, but was none when this arrived");
    assert!(sees(&app, &ben, bens).await && sees(&app, &anna, bens).await);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 2, "nobody has a photo twice");
}

#[tokio::test]
async fn accounts_sessions_devices_and_settings_stay_as_they_are_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let old_session = app.sign_in("ben", PASSWORD).await.session_cookie().expect("cookie");
    let (_, stolen) = app.device("ben").await;
    let mut camera = Camera::new();
    app.upload(&ben, "photo", &camera.shoot()).await;
    let before = snapshot(&app).await;
    app.sql("UPDATE devices SET revoked_at = unixepoch()", []).await;
    app.sql("DELETE FROM sessions WHERE user_id = ?1", [ben.id.clone()]).await;
    app.sql("UPDATE users SET disabled_at = 1 WHERE username = 'ben'", []).await;
    app.sql("UPDATE settings SET trash_days = 90", []).await;
    let cleo = app.sign_up("cleo", false).await;
    let (cleos_phone, token) = app.device("cleo").await;
    let cleos = app.upload_from_app(&token, "photo", "C1/001", &camera.shoot()).await;
    let invitation = app.invite(false).await;

    go_back(&app, &anna, &before).await;

    let me = async |request: crate::testing::TestRequest| app.send(request.empty()).await.status;
    assert_eq!(me(request(Method::GET, "/api/me").bearer(&stolen)).await, StatusCode::UNAUTHORIZED);
    assert_eq!(me(request(Method::GET, "/api/me").header("cookie", &old_session)).await, StatusCode::UNAUTHORIZED);
    assert_eq!(app.sign_in("ben", PASSWORD).await.status, StatusCode::UNAUTHORIZED, "still disabled");
    assert_eq!(app.query_i64("SELECT trash_days FROM settings", []).await, 90);
    assert_eq!(me(request(Method::GET, "/api/me").session(&anna)).await, StatusCode::OK);
    // Cleo is not in the snapshot at all.
    assert_eq!(me(request(Method::GET, "/api/me").bearer(&token)).await, StatusCode::OK);
    assert!(sees(&app, &cleo, cleos).await);
    assert_eq!(
        app.query_i64(
            "SELECT count(*) FROM asset_keys WHERE scope = ?1 AND asset_id = ?2",
            [cleos_phone, cleos.to_string()]
        )
        .await,
        1,
        "the phone does not send it again"
    );
    assert_eq!(me(request(Method::GET, &format!("/api/invitations/{invitation}"))).await, StatusCode::OK);
}

#[tokio::test]
async fn every_client_syncs_from_the_start() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true })).await;
    let page =
        async |query: &str| app.send(request(Method::GET, &format!("/api/sync{query}")).session(&anna).empty()).await;
    let first = page("").await.json();
    let cursor = first["cursor"].as_str().expect("a cursor");
    assert_eq!(page(&format!("?after={cursor}")).await.status, StatusCode::OK);
    let latest = app.latest(&anna).await;
    let mut changes = app.state().changes();
    changes.mark_unchanged();

    go_back(&app, &anna, &before).await;

    let stale = page(&format!("?after={cursor}")).await;
    assert_eq!((stale.status, stale.error()), (StatusCode::GONE, "resync_required".to_owned()));
    assert_eq!(page("").await.status, StatusCode::OK);
    assert!(app.latest(&anna).await > latest);
    assert!(changes.has_changed().expect("a sender"), "open apps hear of it");
}

#[tokio::test]
async fn a_command_sent_twice_across_going_back_applies_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    let before = snapshot(&app).await;
    let id = Uuid::now_v7();
    let favour = json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true });
    command_with(&app, &anna, id, &favour).await;

    go_back(&app, &anna, &before).await;
    let again = command_with(&app, &anna, id, &favour).await;

    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(shown(&app, &anna, photo).await["favourite"], false, "a repeated command is no new one");
}

#[tokio::test]
async fn the_time_in_the_trash_starts_anew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [photo] })).await;
    app.sql("UPDATE assets SET trashed_at = 1000", []).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "restore", "assetIds": [photo] })).await;

    let restore = go_back(&app, &anna, &before).await;
    run_now(app.state(), Job::PurgeTrash).await.expect("purged");

    assert_eq!(restore.changes.map(|changes| changes.photos_trashed), Some(1));
    assert!(sees(&app, &anna, photo).await, "it is not deleted for good right away");
}

/// Makes the pictures of the assets and draws their edits.
async fn drawn(app: &TestApp, assets: &[Uuid]) {
    for &asset in assets {
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
    }
}

#[tokio::test]
async fn edits_are_as_they_were_and_drawn_anew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut photos = Vec::new();
    for shade in [0, 60, 120, 180] {
        let file = fixtures::picture(dir.path(), &format!("{shade}.jpg"), shade);
        photos.push(app.upload(&anna, "photo", &file).await);
    }
    let [turned_then, turned_since, turned_again, gone] = photos[..] else { panic!("four photos") };
    let turn = async |asset: Uuid| {
        run(&app, &anna, json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    };
    for asset in [turned_then, turned_again, gone] {
        turn(asset).await;
    }
    drawn(&app, &photos).await;
    let before = snapshot(&app).await;
    turn(turned_since).await;
    turn(turned_again).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;
    drawn(&app, &photos[..3]).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| (changes.photos_changed, changes.photos_back)), Some((2, 1)));
    assert_eq!(shown(&app, &anna, turned_then).await["edit"]["state"], "ready", "its picture is still there");
    assert_eq!(shown(&app, &anna, turned_since).await["edit"], Value::Null);
    let waiting =
        "SELECT count(*) FROM jobs WHERE kind = 'draw_edit' AND state = 'queued' AND payload LIKE '%' || ?1 || '%'";
    for asset in [turned_since, turned_again, gone] {
        assert_eq!(app.query_i64(waiting, [asset.to_string()]).await, 1, "{asset}");
    }
    drawn(&app, &photos).await;
    for asset in [turned_then, turned_again, gone] {
        let edit = shown(&app, &anna, asset).await["edit"].take();
        assert_eq!((&edit["state"], &edit["settings"]["quarterTurns"]), (&json!("ready"), &json!(1)), "{asset}");
        let uri = format!("/api/assets/{asset}/thumbnail");
        assert_eq!(app.send(request(Method::GET, &uri).session(&anna).empty()).await.status, StatusCode::OK);
    }
}

/// How the RAW of the photo is developed, whether its own pictures are to be made anew, and whether its edit is to be
/// drawn.
async fn developed(app: &TestApp, asset: Uuid) -> (i64, bool, bool) {
    let process = app.query_i64("SELECT raw_process FROM assets WHERE id = ?1", [asset.to_string()]).await;
    let queued = async |kind: &'static str| {
        let count = "SELECT count(*) FROM jobs WHERE kind = ?1 AND payload LIKE '%' || ?2 || '%'";
        app.query_i64(count, [kind.to_owned(), asset.to_string()]).await > 0
    };
    (process, queued("derive").await, queued("draw_edit").await)
}

#[tokio::test]
async fn an_edit_comes_back_with_the_picture_of_the_raw_it_was_made_on() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut photos = Vec::new();
    for seed in 0..2 {
        let asset = app.upload(&anna, "photo", &fixtures::flat_raw(dir.path(), &format!("{seed}.dng"), seed)).await;
        run(&app, &anna, json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
        photos.push(asset);
    }
    let [other, same] = photos[..] else { panic!("two photos") };
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    drawn(&app, &photos).await;
    let before = snapshot(&app).await;
    app.sql("UPDATE assets SET raw_process = 2 WHERE id = ?1", [other.to_string()]).await;
    app.sql("DELETE FROM jobs", []).await;

    go_back(&app, &anna, &before).await;

    assert_eq!(developed(&app, same).await, (1, false, false));
    assert_eq!(developed(&app, other).await, (1, true, true));
    let edit = shown(&app, &anna, other).await["edit"].take();
    assert_eq!((&edit["state"], &edit["rendering"]), (&json!("pending"), &Value::Null), "it was of the other picture");
}

#[tokio::test]
async fn raws_drawn_anew_since_stay_so_unless_they_were_edited_then() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut photos = Vec::new();
    for seed in 0..4 {
        photos.push(app.upload(&anna, "photo", &fixtures::flat_raw(dir.path(), &format!("{seed}.dng"), seed)).await);
    }
    let [redrawn, edited_since, brought_back, left] = photos[..] else { panic!("four photos") };
    let list = "INSERT INTO raw_redraws (asset_id, state, redrawn_at) VALUES (?1, ?2, ?3)";
    drawn(&app, &photos).await;
    app.sql("UPDATE assets SET raw_process = 1", []).await;
    for asset in [redrawn, edited_since] {
        app.sql(list, (asset.to_string(), "due", None::<i64>)).await;
    }
    app.sql(list, (left.to_string(), "due", None::<i64>)).await;
    app.sql(list, (brought_back.to_string(), "redrawn", Some(5))).await;
    app.sql("UPDATE assets SET raw_process = 2 WHERE id = ?1", [brought_back.to_string()]).await;
    let before = snapshot(&app).await;
    app.sql("UPDATE assets SET raw_process = 3 - raw_process WHERE id <> ?1", [left.to_string()]).await;
    app.sql("UPDATE raw_redraws SET state = 'redrawn', redrawn_at = 7 WHERE asset_id = ?1", [redrawn.to_string()])
        .await;
    for asset in [edited_since, brought_back] {
        app.sql("DELETE FROM raw_redraws WHERE asset_id = ?1", [asset.to_string()]).await;
        run(&app, &anna, json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    }
    app.sql("DELETE FROM jobs", []).await;

    go_back(&app, &anna, &before).await;

    let listed = async |asset: Uuid| {
        let row =
            "SELECT coalesce(max(iif(state = 'unknown', -1, redrawn_at)), 0) FROM raw_redraws WHERE asset_id = ?1";
        app.query_i64(row, [asset.to_string()]).await
    };
    assert_eq!((developed(&app, redrawn).await, listed(redrawn).await), ((2, false, false), 7));
    assert_eq!((developed(&app, edited_since).await, listed(edited_since).await), ((2, false, true), 0));
    assert_eq!((developed(&app, brought_back).await, listed(brought_back).await), ((2, true, true), 5));
    assert_eq!((developed(&app, left).await, listed(left).await), ((1, false, false), -1));
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_raws_to_redraw'", []).await, 1);
}

#[tokio::test]
async fn versions_have_the_names_they_had() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
    let full = json!({ "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 });
    for (quarters, name) in [(1, "Print"), (2, "Card")] {
        let edit = json!({ "mirrored": false, "quarterTurns": quarters, "straighten": 0.0, "crop": full });
        let save = json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit, "keep": { "name": name } });
        run(&app, &anna, save).await;
    }
    drawn(&app, &[asset]).await;
    let then = shown(&app, &anna, asset).await["versions"].take();
    assert_eq!(then.as_array().map(Vec::len), Some(2));
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "renamePhotoVersion", "assetId": asset, "from": "Print", "to": "Wall" })).await;
    run(&app, &anna, json!({ "type": "dropPhotoVersion", "assetId": asset, "name": "Card" })).await;
    let page = app.send(request(Method::GET, "/api/sync").session(&anna).empty()).await.json();

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| changes.photos_changed), Some(1), "nothing but names changed");
    let now = shown(&app, &anna, asset).await;
    assert_eq!((&now["versions"], &now["edit"]["state"]), (&then, &json!("ready")));
    let cursor = page["cursor"].as_str().expect("a cursor");
    let stale = app.send(request(Method::GET, &format!("/api/sync?after={cursor}")).session(&anna).empty()).await;
    assert_eq!((stale.status, stale.error()), (StatusCode::GONE, "resync_required".to_owned()));
}

#[tokio::test]
async fn trims_are_as_they_were_and_cut_anew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut videos = Vec::new();
    for seed in 0..4 {
        videos.push(video(&app, &anna, seed).await);
    }
    let [then, since, again, gone] = videos[..] else { panic!("four videos") };
    let set = async |asset: Uuid, start: u64| {
        run(&app, &anna, trim(asset, (start, 3900))).await;
        cut(&app, asset).await;
    };
    for asset in [then, again, gone] {
        set(asset, 2000).await;
    }
    let before = snapshot(&app).await;
    let newer = video(&app, &anna, 4).await;
    for (asset, start) in [(since, 2000), (again, 1000), (newer, 1000)] {
        set(asset, start).await;
    }
    run(&app, &anna, json!({ "type": "trash", "assetIds": [gone] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [gone] })).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| (changes.photos_changed, changes.photos_back)), Some((2, 1)));
    let told = async |asset: Uuid| shown(&app, &anna, asset).await["trim"].take();
    assert_eq!(told(then).await["state"], "ready", "its video is still there");
    assert_eq!(told(since).await, Value::Null);
    assert_eq!(told(newer).await["startMs"], 1000, "what arrived since keeps its own");
    let waiting =
        "SELECT count(*) FROM jobs WHERE kind = 'cut_video' AND state = 'queued' AND payload LIKE '%' || ?1 || '%'";
    for asset in [since, again, gone] {
        assert_eq!(app.query_i64(waiting, [asset.to_string()]).await, 1, "{asset}");
    }
    let entries = "SELECT group_concat(start_ms) FROM (SELECT start_ms FROM trim_history ORDER BY asset_id, id)";
    assert_eq!(app.query_text(entries).await, "2000,2000,2000,1000", "one for each");
    for asset in [then, again, gone] {
        cut(&app, asset).await;
        let trim = told(asset).await;
        assert_eq!((&trim["state"], &trim["startMs"]), (&json!("ready"), &json!(2000)), "{asset}");
    }
}

#[tokio::test]
async fn the_history_of_a_photo_is_that_of_the_snapshot_and_a_newer_photo_keeps_its_own() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let picture = async |shade: u32| {
        let file = fixtures::picture(dir.path(), &format!("{shade}.jpg"), shade);
        let asset = app.upload(&anna, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        asset
    };
    let turn = async |asset: Uuid| {
        let id = Uuid::now_v7();
        let body = json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 });
        assert_eq!(command_with(&app, &anna, id, &body).await.status, StatusCode::OK);
        id
    };
    let history = async |asset: Uuid| {
        let uri = format!("/api/assets/{asset}/edits");
        let mut history = app.send(request(Method::GET, &uri).session(&anna).empty()).await.json();
        // The numbers of entries only order them.
        for entry in history["entries"].as_array_mut().expect("entries") {
            entry["id"].take();
        }
        history
    };
    let (kept, gone) = (picture(0).await, picture(60).await);
    turn(kept).await;
    let undoable = turn(kept).await;
    turn(gone).await;
    let then = [history(kept).await, history(gone).await];
    let before = snapshot(&app).await;
    turn(kept).await;
    let newer = picture(120).await;
    for _ in 0..4 {
        turn(newer).await;
    }
    let of_newer = history(newer).await;
    for kind in ["trash", "deletePermanently"] {
        run(&app, &anna, json!({ "type": kind, "assetIds": [gone] })).await;
    }

    go_back(&app, &anna, &before).await;

    assert_eq!([history(kept).await, history(gone).await], then);
    assert_eq!(history(newer).await, of_newer);
    run(&app, &anna, json!({ "type": "undoPhotoEdit", "commandId": undoable })).await;
    let entries = history(kept).await["entries"].as_array().map(Vec::len);
    assert_eq!(entries, then[0]["entries"].as_array().map(|entries| entries.len() + 1), "undone, which is one more");
}

#[tokio::test]
async fn presets_and_the_tables_of_looks_are_those_of_the_snapshot() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let picture = async |shade: u32| {
        let file = fixtures::picture(dir.path(), &format!("{shade}.jpg"), shade);
        app.upload(&anna, "photo", &file).await
    };
    // A 1D table that takes everything to one grey.
    let import = async |name: &str, grey: &str| {
        let asked = request(Method::POST, "/api/presets/import").session(&anna).header("elea-filename", name);
        let cube = format!("LUT_1D_SIZE 2\n{grey} {grey} {grey}\n{grey} {grey} {grey}\n");
        let imported = app.send(asked.body("application/octet-stream", cube.into_bytes())).await.json();
        imported["presets"][0]["adjustments"].clone()
    };
    let adjust = async |asset: Uuid, adjustments: &Value| {
        let body = json!({ "type": "adjustPhotos", "assetIds": [asset], "adjustments": adjustments, "strength": 100,
            "mode": "replace" });
        run(&app, &anna, body).await;
    };
    let get = async |uri: &str| app.send(request(Method::GET, uri).session(&anna).empty()).await;
    let table = |look: &Value| format!("/api/luts/{}", look["look"]["lut"].as_str().expect("a table"));
    let of_photos = "SELECT count(*) FROM edit_history_luts l JOIN edit_history h ON h.id = l.entry_id \
                     JOIN assets a ON a.id = h.asset_id";
    let photo = picture(0).await;
    let kept = import("Kept.cube", "0.5").await;
    adjust(photo, &kept).await;
    let presets = get("/api/presets").await.json();
    let before = snapshot(&app).await;
    let ids = json!({ "presetIds": [presets[0]["id"]] });
    app.send(request(Method::POST, "/api/presets/delete").session(&anna).json(&ids)).await;
    let (used, unused) = (import("Used.cube", "0.25").await, import("Unused.cube", "0.75").await);
    adjust(photo, &unused).await;
    let newer = picture(60).await;
    adjust(newer, &used).await;

    go_back(&app, &anna, &before).await;

    assert_eq!(get("/api/presets").await.json(), presets);
    assert_eq!(get(&table(&kept)).await.status, StatusCode::OK);
    assert_eq!(get(&table(&used)).await.status, StatusCode::OK, "the newer photo has it");
    assert_eq!(get(&table(&unused)).await.status, StatusCode::NOT_FOUND);
    assert_eq!((app.query_i64(of_photos, []).await, app.query_i64("SELECT count(*) FROM luts", []).await), (2, 2));
}

#[tokio::test]
async fn masks_spots_and_eyes_are_as_they_were() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 60)).await;
    let masked = json!({
        "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        "masks": [{
            "gradient": { "from": [0.0, 0.2], "to": [0.0, 0.4] }, "brightness": { "low": 50.0, "high": 100.0 },
            "adjustments": { "exposure": -1.0 },
        }],
        "retouch": [{ "radius": 0.01, "copies": true, "pieces": [
            { "points": [[0.5, 0.4], [0.6, 0.4]], "from": [0.1, 0.05] },
            { "points": [[0.6, 0.4], [0.7, 0.45]], "from": [-0.1, 0.05] },
        ] }],
        "eyes": [{ "at": [0.4, 0.3], "radius": 0.01, "least": 1.9 }],
    });
    run(&app, &anna, json!({ "type": "setPhotoEdit", "assetId": asset, "edit": masked })).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;

    go_back(&app, &anna, &before).await;

    assert_eq!(shown(&app, &anna, asset).await["edit"]["settings"], masked);
    let history = request(Method::GET, &format!("/api/assets/{asset}/edits")).session(&anna).empty();
    assert_eq!(app.send(history).await.json()["entries"][0]["edit"], masked);
}

#[tokio::test]
async fn pins_are_those_of_the_snapshot_and_lead_to_the_albums_it_brings_back() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let album = |id: Uuid| json!({ "kind": "album", "albumId": id });
    let create = |id: Uuid, name: &str| json!({ "type": "createAlbum", "albumId": id, "name": name });
    let pin = |pin: &Value| json!({ "type": "pin", "pin": pin });
    let pins =
        async |session: &Session| app.send(request(Method::GET, "/api/pins").session(session).empty()).await.json();
    let (kept, newer, favourites) = (Uuid::now_v7(), Uuid::now_v7(), json!({ "kind": "favourites" }));
    run(&app, &anna, create(kept, "Kept")).await;
    run(&app, &anna, pin(&album(kept))).await;
    run(&app, &anna, pin(&favourites)).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "deleteAlbum", "albumId": kept })).await;
    run(&app, &anna, create(newer, "Newer")).await;
    run(&app, &anna, pin(&album(newer))).await;
    run(&app, &ben, pin(&favourites)).await;
    assert_eq!(pins(&anna).await, json!([favourites, album(newer)]));

    go_back(&app, &anna, &before).await;

    assert_eq!((pins(&anna).await, pins(&ben).await), (json!([album(kept), favourites]), json!([])));
}

#[tokio::test]
async fn an_album_link_does_not_show_again_what_was_cut_off_since() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut links = Vec::new();
    let mut assets = vec![video(&app, &anna, 0).await];
    for shade in [0, 90] {
        let file = fixtures::picture(dir.path(), &format!("{shade}.jpg"), shade);
        assets.push(app.upload(&anna, "photo", &file).await);
    }
    for photo in assets {
        let album = Uuid::now_v7();
        run(&app, &anna, json!({ "type": "createAlbum", "albumId": album, "name": "Party" })).await;
        run(&app, &anna, json!({ "type": "addToAlbum", "albumId": album, "assetIds": [photo] })).await;
        let link = request(Method::POST, &format!("/api/albums/{album}/links")).session(&anna).json(&json!({}));
        assert_eq!(app.send(link).await.status, StatusCode::CREATED);
        links.push((album, photo));
    }
    let before = snapshot(&app).await;
    let edit = json!({
        "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 },
    });
    run(&app, &anna, json!({ "type": "setPhotoEdit", "assetId": links[1].1, "edit": edit })).await;
    run(&app, &anna, trim(links[0].1, (2000, 4000))).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| changes.links_ended), Some(2));
    assert_eq!(app.query_text("SELECT group_concat(album_id) FROM album_links").await, links[2].0.to_string());
}

#[tokio::test]
async fn an_album_link_never_shows_more_than_it_does_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let (shown_photo, hidden) =
        (app.upload(&anna, "photo", &camera.shoot()).await, app.upload(&anna, "photo", &camera.shoot()).await);
    let mut links = Vec::new();
    for assets in [vec![shown_photo], vec![shown_photo, hidden]] {
        let album = Uuid::now_v7();
        run(&app, &anna, json!({ "type": "createAlbum", "albumId": album, "name": "Party" })).await;
        run(&app, &anna, json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
        links.push(album);
    }
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "removeFromAlbum", "albumId": links[1], "assetIds": [hidden] })).await;
    for album in &links {
        let uri = format!("/api/albums/{album}/links");
        let link = app.send(request(Method::POST, &uri).session(&anna).json(&json!({}))).await;
        assert_eq!(link.status, StatusCode::CREATED, "{:?}", link.body);
    }

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| changes.links_ended), Some(1));
    assert_eq!(app.query_text("SELECT group_concat(album_id) FROM album_links").await, links[0].to_string());
}

/// Shares `album` of `owner` with `member`, or takes them out of it without a `role`.
async fn share(app: &TestApp, owner: &Session, album: Uuid, member: &Session, role: Option<&str>) {
    let uri = format!("/api/albums/{album}/members/{}", member.id);
    let response = match role {
        Some(role) => app.send(request(Method::PUT, &uri).session(owner).json(&json!({ "role": role }))).await,
        None => app.send(request(Method::DELETE, &uri).session(owner).empty()).await,
    };
    assert!(response.status.is_success(), "{:?}", response.body);
}

/// The assets the album shows the user, or `None` when they do not reach it.
async fn album_of(app: &TestApp, user: &Session, album: Uuid) -> Option<BTreeSet<String>> {
    let uri = format!("/api/albums/{album}/assets");
    let page = app.send(request(Method::GET, &uri).session(user).empty()).await;
    if page.status == StatusCode::NOT_FOUND {
        return None;
    }
    let id = |item: &Value| {
        let asset = &item["asset"];
        let id = if asset["source"] == "library" { &asset["id"] } else { &asset["picture"]["id"] };
        id.as_str().expect("an id").to_owned()
    };
    Some(page.json()["items"].as_array().expect("items").iter().map(id).collect())
}

fn texts(assets: &[Uuid]) -> BTreeSet<String> {
    assets.iter().map(Uuid::to_string).collect()
}

#[tokio::test]
async fn nobody_gets_back_into_an_album_or_sees_more_of_it_than_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let (ben, cleo) = (app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let mut camera = Camera::new();
    let (kept, hidden) =
        (app.upload(&anna, "photo", &camera.shoot()).await, app.upload(&anna, "photo", &camera.shoot()).await);
    let mut albums = Vec::new();
    for assets in [vec![kept], vec![kept, hidden], vec![kept]] {
        let album = Uuid::now_v7();
        run(&app, &anna, json!({ "type": "createAlbum", "albumId": album, "name": "Party" })).await;
        run(&app, &anna, json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
        share(&app, &anna, album, &ben, Some("viewer")).await;
        share(&app, &anna, album, &cleo, Some("contributor")).await;
        albums.push(album);
    }
    let (plain, taken_out, left) = (albums[0], albums[1], albums[2]);
    let allow = async |allowed: bool| {
        let uri = format!("/api/albums/{plain}/sharing");
        app.send(request(Method::PUT, &uri).session(&anna).json(&json!({ "allowDownloads": allowed }))).await
    };
    assert_eq!(allow(true).await.status, StatusCode::OK);
    let before = snapshot(&app).await;
    assert_eq!(allow(false).await.status, StatusCode::OK);
    run(&app, &anna, json!({ "type": "removeFromAlbum", "albumId": taken_out, "assetIds": [hidden] })).await;
    share(&app, &anna, left, &ben, None).await;
    let made_since = Uuid::now_v7();
    run(&app, &anna, json!({ "type": "createAlbum", "albumId": made_since, "name": "New" })).await;
    share(&app, &anna, made_since, &ben, Some("viewer")).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| changes.shares_ended), Some(3), "both of one album and the new one");
    assert_eq!(album_of(&app, &ben, plain).await, Some(texts(&[kept])));
    assert_eq!(album_of(&app, &anna, taken_out).await, Some(texts(&[kept, hidden])), "the owner has the album back");
    for member in [&ben, &cleo] {
        assert_eq!(album_of(&app, member, taken_out).await, None);
    }
    assert_eq!(album_of(&app, &ben, left).await, None, "who was taken out stays out");
    assert_eq!(album_of(&app, &cleo, left).await, Some(texts(&[kept])));
    assert_eq!(app.query_i64("SELECT sum(allow_downloads) FROM albums", []).await, 0, "downloads stay off");
}

#[tokio::test]
async fn a_smart_album_has_its_former_criteria_and_is_shared_with_nobody() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let photo = app.upload(&anna, "photo", &Camera::new().shoot()).await;
    let (mia, twin) = (Uuid::now_v7(), Uuid::now_v7());
    for person in [mia, twin] {
        app.sql(
            "INSERT INTO people (id, library_id, name, created_at, seq) SELECT ?1, library_id, ?1, 0, 1 FROM assets",
            [person.to_string()],
        )
        .await;
        app.sql(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               person_id, by_hand, created_at, seq) \
             SELECT ?1, id, library_id, 0.1, 0.1, 0.5, 0.5, 90, 1, 20, 'm', ?1, 1, 0, 1 FROM assets",
            [person.to_string()],
        )
        .await;
    }
    let album = Uuid::now_v7();
    let rule = |favourites: bool| json!({ "version": 1, "scope": "all", "people": [twin], "favourites": favourites });
    run(&app, &anna, json!({ "type": "createSmartAlbum", "albumId": album, "name": "Mia", "rule": rule(false) })).await;
    let before = snapshot(&app).await;
    let told = json!({ "role": "viewer", "acceptsFuturePhotos": true });
    let member = request(Method::PUT, &format!("/api/albums/{album}/members/{}", ben.id));
    assert_eq!(app.send(member.session(&anna).json(&told)).await.status, StatusCode::OK);
    let link = request(Method::POST, &format!("/api/albums/{album}/links"));
    let link = app.send(link.session(&anna).json(&json!({ "acceptsFuturePhotos": true }))).await;
    assert_eq!(link.status, StatusCode::CREATED, "{:?}", link.body);
    let narrower = json!({ "type": "setAlbumRule", "albumId": album, "rule": rule(true), "acceptsFuturePhotos": true });
    run(&app, &anna, narrower).await;
    run(&app, &anna, json!({ "type": "mergePeople", "personId": mia, "otherIds": [twin] })).await;
    assert_eq!(album_of(&app, &ben, album).await, Some(texts(&[])));

    let restore = go_back(&app, &anna, &before).await;

    let ended = restore.changes.map(|changes| (changes.shares_ended, changes.links_ended));
    assert_eq!(ended, Some((1, 1)), "the photo would show to Ben, who does not see it now");
    assert_eq!(album_of(&app, &anna, album).await, Some(texts(&[photo])));
    assert_eq!(album_of(&app, &ben, album).await, None);
    assert_eq!(app.query_i64("SELECT count(*) FROM person_successors", []).await, 0, "Twin is somebody again");
}

#[tokio::test]
async fn what_members_added_to_an_album_is_as_it_is_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let cleo = app.sign_up("cleo", false).await;
    let mut camera = Camera::new();
    let mut photos = Vec::new();
    for _ in 0..5 {
        photos.push(app.upload(&ben, "photo", &camera.shoot()).await);
    }
    let cleos = app.upload(&cleo, "photo", &camera.shoot()).await;
    let (stays, taken_back, trashed, cropped, later) = (photos[0], photos[1], photos[2], photos[3], photos[4]);
    let trimmed = video(&app, &ben, 0).await;
    let album = Uuid::now_v7();
    run(&app, &anna, json!({ "type": "createAlbum", "albumId": album, "name": "Party" })).await;
    share(&app, &anna, album, &ben, Some("contributor")).await;
    share(&app, &anna, album, &cleo, Some("contributor")).await;
    let assets = [stays, taken_back, trashed, cropped, trimmed];
    run(&app, &ben, json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
    run(&app, &cleo, json!({ "type": "addToAlbum", "albumId": album, "assetIds": [cleos] })).await;
    let before = snapshot(&app).await;
    run(&app, &ben, json!({ "type": "removeFromAlbum", "albumId": album, "assetIds": [taken_back] })).await;
    run(&app, &ben, json!({ "type": "trash", "assetIds": [trashed] })).await;
    let edit = json!({
        "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 },
    });
    run(&app, &ben, json!({ "type": "setPhotoEdit", "assetId": cropped, "edit": edit })).await;
    run(&app, &ben, trim(trimmed, (2000, 4000))).await;
    run(&app, &ben, json!({ "type": "addToAlbum", "albumId": album, "assetIds": [later] })).await;
    share(&app, &anna, album, &cleo, None).await;

    let restore = go_back(&app, &anna, &before).await;

    assert_eq!(restore.changes.map(|changes| changes.shares_ended), Some(0));
    assert_eq!(album_of(&app, &anna, album).await, Some(texts(&[stays, later])));
    assert_eq!(album_of(&app, &cleo, album).await, None);
    assert!(sees(&app, &ben, trashed).await, "back in Ben's library alone");
}

#[tokio::test]
async fn a_confirmation_an_admin_and_a_known_snapshot_are_required() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    let name = snapshot(&app).await;

    let unconfirmed = start(&app, &anna, &name).await;
    let not_admin = (start(&app, &ben, &name).await, compare(&app, &ben, &name).await);
    confirm(&app, &anna).await;
    let unknown = start(&app, &anna, "elea-20200101T000000Z.sqlite").await;
    let outside = compare(&app, &anna, "..%2Felea.sqlite").await;
    let body = json!({ "albumName": " " });
    let nameless = app
        .send(request(Method::POST, &format!("/api/admin/snapshots/{name}/restore")).session(&anna).json(&body))
        .await;

    assert_eq!((unconfirmed.status, unconfirmed.error()), (StatusCode::FORBIDDEN, "confirmation_required".to_owned()));
    assert_eq!((not_admin.0.error(), not_admin.1.error()), ("forbidden".to_owned(), "forbidden".to_owned()));
    for missing in [unknown, outside] {
        assert_eq!((missing.status, missing.error()), (StatusCode::NOT_FOUND, "snapshot_not_found".to_owned()));
    }
    assert_eq!(nameless.error(), "invalid_album_name");
    let state = app.send(request(Method::GET, "/api/admin/restore").session(&ben).empty()).await;
    assert_eq!(state.status, StatusCode::FORBIDDEN);
    assert_eq!(app.state().restores().last().state, RestoreState::Idle);
}

#[tokio::test]
async fn of_two_admins_at_once_one_is_told_to_wait() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", true).await;
    let name = snapshot(&app).await;
    confirm(&app, &anna).await;
    confirm(&app, &ben).await;

    let (first, second) = tokio::join!(start(&app, &anna, &name), start(&app, &ben, &name));

    let mut answers = [(first.status, first), (second.status, second)];
    answers.sort_by_key(|(status, _)| *status);
    assert_eq!((answers[0].0, answers[1].0), (StatusCode::ACCEPTED, StatusCode::CONFLICT));
    assert_eq!(answers[1].1.error(), "restore_running");
    assert_eq!(finished(&app).await.state, RestoreState::Done);
}

#[tokio::test]
async fn a_disk_without_room_changes_nothing() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    let name = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true })).await;
    free.store(1 << 20, Ordering::SeqCst);
    confirm(&app, &anna).await;

    let compared = compare(&app, &anna, &name).await;
    start(&app, &anna, &name).await;
    let restore = finished(&app).await;

    assert_eq!(compared.error(), "insufficient_storage");
    assert_eq!((restore.state, restore.error.as_deref()), (RestoreState::Failed, Some("insufficient_storage")));
    assert_eq!(shown(&app, &anna, photo).await["favourite"], true);
}

#[tokio::test]
async fn a_disk_that_fills_up_while_it_switches_changes_nothing() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    // Enough text that bringing it back needs pages the database does not have.
    app.sql("UPDATE assets SET caption = hex(randomblob(400000))", []).await;
    let name = snapshot(&app).await;
    app.sql("UPDATE assets SET caption = 'short'", []).await;
    app.store().exclusively(|conn| {
        conn.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").expect("small");
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0)).expect("pages");
        conn.query_row(&format!("PRAGMA max_page_count = {}", pages + 4), [], |_| Ok(())).expect("a limit");
    });
    confirm(&app, &anna).await;

    start(&app, &anna, &name).await;
    let restore = finished(&app).await;

    assert_eq!((restore.state, restore.error.as_deref()), (RestoreState::Failed, Some("insufficient_storage")));
    assert_eq!(shown(&app, &anna, photo).await["caption"], "short");
    app.store().exclusively(|conn| {
        conn.query_row("PRAGMA max_page_count = 1000000", [], |_| Ok(())).expect("room again");
    });
    go_back(&app, &anna, &name).await;
}

#[tokio::test]
async fn snapshots_that_do_not_fit_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let name = snapshot(&app).await;
    let dir = app.state().config().data_dir.join("snapshots");
    let copy = |second: u32| {
        let name = format!("elea-20260101T0000{second:02}Z.sqlite");
        std::fs::copy(dir.join(name_of(&dir)), dir.join(&name)).expect("copy");
        name
    };
    let newer = copy(1);
    let conn = Connection::open(dir.join(&newer)).expect("open");
    let version = crate::store::latest_version() + 1;
    conn.execute_batch(&format!("PRAGMA user_version = {version}")).expect("newer");
    let foreign = copy(2);
    let conn = Connection::open(dir.join(&foreign)).expect("open");
    conn.execute_batch("PRAGMA foreign_keys = OFF; UPDATE users SET id = '01900000-0000-7000-8000-000000000000'")
        .expect("somebody else");
    let broken = copy(3);
    std::fs::write(dir.join(&broken), b"SQLite format 3\0 and then nothing").expect("broken");
    confirm(&app, &anna).await;

    for (name, code) in
        [(newer, "snapshot_too_new"), (foreign, "snapshot_of_other_library"), (broken, "snapshot_unreadable")]
    {
        let compared = compare(&app, &anna, &name).await;
        assert_eq!((compared.status, compared.error()), (StatusCode::CONFLICT, code.to_owned()));
        assert_eq!(start(&app, &anna, &name).await.status, StatusCode::ACCEPTED);
        let restore = finished(&app).await;
        assert_eq!((restore.state, restore.error.as_deref()), (RestoreState::Failed, Some(code)));
    }
    let listed = app.send(request(Method::GET, "/api/admin/snapshots").session(&anna).empty()).await.json();
    let contents = |name: &str| {
        let listed = listed.as_array().expect("snapshots").iter().find(|snapshot| snapshot["name"] == name);
        listed.expect("listed")["contents"].clone()
    };
    assert_eq!(contents(&name), json!({ "photos": 0, "albums": 0, "users": 1 }));
    assert_eq!(contents("elea-20260101T000001Z.sqlite"), Value::Null);
    assert_eq!(contents("elea-20260101T000003Z.sqlite"), Value::Null);
}

/// The snapshot the server itself made.
fn name_of(dir: &Path) -> String {
    let newest = crate::snapshots::list(dir).expect("list").into_iter().next();
    newest.expect("a snapshot").name
}

#[tokio::test]
async fn a_snapshot_of_an_older_version_is_brought_up_to_date_first() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    let name = snapshot(&app).await;
    let path = app.state().config().data_dir.join("snapshots").join(&name);
    let mut conn = Connection::open(&path).expect("open");
    crate::store::migrate_to(&mut conn, crate::store::latest_version() - 1).expect("an older version");
    drop(conn);
    let before_update = name.replace(".sqlite", "-before-update.sqlite");
    std::fs::rename(&path, path.with_file_name(&before_update)).expect("as an update names it");
    run(&app, &anna, json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true })).await;
    let listed = app.send(request(Method::GET, "/api/admin/snapshots").session(&anna).empty()).await.json();
    assert_eq!((&listed[0]["name"], &listed[0]["beforeUpdate"]), (&json!(before_update), &json!(true)));
    assert_eq!((&listed[0]["beforeRestore"], &listed[0]["contents"]["photos"]), (&json!(false), &json!(1)));

    go_back(&app, &anna, &before_update).await;

    assert_eq!(shown(&app, &anna, photo).await["favourite"], false);
}

#[tokio::test]
async fn an_upload_that_runs_meanwhile_is_kept() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    app.upload(&anna, "photo", &camera.shoot()).await;
    let name = snapshot(&app).await;
    let files: Vec<_> = (0..8).map(|_| camera.shoot()).collect();
    confirm(&app, &anna).await;

    let uploads = async {
        let mut assets = Vec::new();
        for file in &files {
            assets.push(app.upload(&anna, "photo", file).await);
        }
        assets
    };
    let (_, assets) = tokio::join!(start(&app, &anna, &name), uploads);
    assert_eq!(finished(&app).await.state, RestoreState::Done);

    for asset in assets {
        assert!(sees(&app, &anna, asset).await);
    }
    sound(&app).await;
}

#[tokio::test]
async fn people_are_who_they_were_and_deleted_faces_stay_deleted() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let red = photos(&app, &anna, dir.path(), &["red"], 4).await;
    let person = first(&app, red[0]).await.expect("a person");
    run(&app, &anna, json!({ "type": "renamePerson", "personId": person, "name": "Zoé" })).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "renamePerson", "personId": person, "name": "Somebody" })).await;
    let blue = photos(&app, &anna, dir.path(), &["blue"], 4).await;
    let since = first(&app, blue[0]).await.expect("a person");
    run(&app, &anna, json!({ "type": "renamePerson", "personId": since, "name": "New" })).await;

    go_back(&app, &anna, &before).await;

    let names = "SELECT coalesce(group_concat(name), '') FROM people WHERE name IS NOT NULL";
    assert_eq!(app.query_text(names).await, "Zoé");
    assert_eq!(first(&app, red[0]).await, Some(person));
    recognised(&app).await;
    assert!(first(&app, blue[0]).await.is_some(), "faces of what arrived since are looked for again");

    let deleted = app.send(request(Method::DELETE, "/api/admin/faces").session(&anna).empty()).await;
    assert!(deleted.status.is_success(), "{:?}", deleted.body);
    go_back(&app, &anna, &before).await;

    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE vector IS NOT NULL", []).await, 0);
    assert_eq!(app.query_i64("SELECT count(*) FROM face_scans", []).await, 0);
}

#[tokio::test]
async fn what_users_said_is_no_face_is_not_found_again() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let red = photos(&app, &anna, dir.path(), &["red"], 4).await;
    let dismiss = async |asset: Uuid| {
        let face = shown(&app, &anna, asset).await["faces"][0]["id"].take();
        run(&app, &anna, json!({ "type": "dismissFace", "faceId": face })).await;
    };
    let add = async |face: Uuid, asset: Uuid| {
        let drawn = json!({ "left": 0.7, "top": 0.7, "width": 0.1, "height": 0.2 });
        run(&app, &anna, json!({ "type": "addFace", "faceId": face, "assetId": asset, "place": drawn })).await;
    };
    let (kept, dropped) = (Uuid::now_v7(), Uuid::now_v7());
    dismiss(red[0]).await;
    add(kept, red[3]).await;
    let before = snapshot(&app).await;
    dismiss(red[1]).await;
    add(dropped, red[1]).await;
    run(&app, &anna, json!({ "type": "dismissFace", "faceId": dropped })).await;
    let blue = photos(&app, &anna, dir.path(), &["blue"], 4).await;
    dismiss(blue[0]).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [red[2]] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [red[2]] })).await;

    go_back(&app, &anna, &before).await;
    app.sql("DELETE FROM face_scans", []).await;
    recognised(&app).await;

    let found = async |asset: Uuid| {
        app.query_i64("SELECT count(*) FROM faces WHERE asset_id = ?1 AND NOT drawn", [asset.to_string()]).await
    };
    for (asset, faces) in [(red[0], 0), (red[1], 1), (red[2], 1), (blue[0], 0), (blue[1], 1)] {
        assert_eq!(found(asset).await, faces, "{asset}");
    }
    assert_eq!(app.query_text("SELECT group_concat(id) FROM faces WHERE drawn").await, kept.to_string());
    assert_eq!(app.query_i64("SELECT count(*) FROM dismissed_faces WHERE edit_id IS NOT NULL", []).await, 0);
}

#[tokio::test]
async fn search_finds_what_came_back_and_nothing_that_went() {
    let app = TestApp::new();
    app.install_models();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let back = indexed(&app, &anna, dir.path(), "red").await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [back] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [back] })).await;
    let found = async || {
        let body = json!({ "text": "red", "scope": "all" });
        let response = app.send(request(Method::POST, "/api/search").session(&anna).json(&body)).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|asset| asset["id"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(found().await, Vec::<Value>::new());

    let saved = go_back(&app, &anna, &before).await.saved_as.expect("saved");
    assert_eq!(found().await, [json!(back)]);
    go_back(&app, &anna, &saved).await;

    assert_eq!(found().await, Vec::<Value>::new());
}

#[tokio::test]
async fn text_comes_back_with_its_photo_and_deleted_text_stays_deleted() {
    let app = TestApp::new();
    app.install_text_models();
    let anna = app.sign_up("anna", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let back = page(&app, &anna, dir.path(), &["LATTE"]).await;
    read(&app).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [back] })).await;
    run(&app, &anna, json!({ "type": "deletePermanently", "assetIds": [back] })).await;
    // Its text takes the place the other one had.
    let since = page(&app, &anna, dir.path(), &["TANNE"]).await;
    read(&app).await;
    let hits = "SELECT count(*) FROM search_index WHERE search_index MATCH 'latte OR tanne'";
    assert_eq!(app.query_i64(hits, []).await, 1);

    go_back(&app, &anna, &before).await;

    assert_eq!(words_of(&app, back).await.as_deref(), Some("latte"));
    assert_eq!(words_of(&app, since).await.as_deref(), Some("tanne"));
    assert_eq!(app.query_i64(hits, []).await, 2);

    let deleted = app.send(request(Method::DELETE, "/api/admin/text-recognition").session(&anna).empty()).await;
    assert!(deleted.status.is_success(), "{:?}", deleted.body);
    go_back(&app, &anna, &before).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM photo_texts", []).await, 0);
    assert_eq!(app.query_i64(hits, []).await, 0);
}

#[tokio::test]
async fn bursts_lose_what_is_lost_and_take_in_what_arrived() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let mut burst = Vec::new();
    for _ in 0..3 {
        burst.push(app.upload(&anna, "photo", &camera.shoot()).await);
    }
    let stacked = async |frames: &[Uuid]| {
        for frame in frames {
            app.sql("UPDATE assets SET burst_id = 'b' WHERE id = ?1", [frame.to_string()]).await;
        }
        app.store()
            .write(|tx| {
                let library = tx.query_row("SELECT id FROM libraries", [], |row| db::uuid(row, 0))?;
                Ok::<_, crate::error::Error>(db::stacks::restack_burst(tx, library, "b", 0)?)
            })
            .await
            .expect("stacked");
    };
    stacked(&burst).await;
    let before = snapshot(&app).await;
    delete_for_good(&app, &anna, &burst[..1]).await;
    let fourth = app.upload(&anna, "photo", &camera.shoot()).await;
    stacked(&[fourth]).await;

    go_back(&app, &anna, &before).await;

    assert_eq!(app.query_i64("SELECT count(*) FROM stacks", []).await, 1);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE stack_id IS NOT NULL", []).await, 3);
    assert_ne!(app.query_text("SELECT key_asset_id FROM stacks").await, burst[0].to_string());
}

#[tokio::test]
async fn an_import_from_immich_fetches_lost_photos_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let (lost, kept) =
        (app.upload(&anna, "photo", &camera.shoot()).await, app.upload(&anna, "photo", &camera.shoot()).await);
    app.sql(
        "INSERT INTO immich_sources (id, user_id, base_url, api_key, immich_user_id, immich_user_name, created_at, \
         updated_at) VALUES ('s', ?1, 'http://nas:2283', x'00', 'i', 'Anna', 0, 0)",
        [anna.id.clone()],
    )
    .await;
    for (immich, asset) in [("i1", lost), ("i2", kept)] {
        app.sql(
            "INSERT INTO immich_assets (source_id, immich_id, favourite, archived) VALUES ('s', ?1, 0, 0)",
            [immich],
        )
        .await;
        app.sql(
            "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES ('immich', 's', ?1, ?2, 0)",
            [immich.to_owned(), asset.to_string()],
        )
        .await;
        app.sql(
            "INSERT INTO immich_applied (source_id, asset_id, favourite, archived) VALUES ('s', ?1, 0, 0)",
            [asset.to_string()],
        )
        .await;
    }
    let before = snapshot(&app).await;
    delete_for_good(&app, &anna, &[lost]).await;

    go_back(&app, &anna, &before).await;

    assert_eq!(app.query_text("SELECT group_concat(immich_id) FROM immich_assets").await, "i2");
    assert_eq!(app.query_text("SELECT group_concat(asset_id) FROM immich_applied").await, kept.to_string());
}

#[tokio::test]
async fn an_import_goes_on_with_the_albums_there_are() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let then = app.upload(&anna, "photo", &camera.shoot()).await;
    let album = |id: &'static str, asset: Uuid| {
        let (app, anna) = (&app, anna.id.clone());
        async move {
            app.sql(
                "INSERT INTO albums (id, user_id, name, created_at, seq) VALUES (?1, ?2, ?1, 0, 1)",
                [id.to_owned(), anna.clone()],
            )
            .await;
            app.sql(
                "INSERT INTO imported_albums (user_id, directory, title, album_id) VALUES (?1, ?2, ?2, ?2)",
                [anna, id.to_owned()],
            )
            .await;
            for sql in [
                "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
                 SELECT id, ?2, 0, user_id, 1, 1 FROM albums WHERE id = ?1",
                "INSERT INTO imported_album_assets (album_id, asset_id) VALUES (?1, ?2)",
            ] {
                app.sql(sql, [id.to_owned(), asset.to_string()]).await;
            }
        }
    };
    album("before", then).await;
    app.sql("INSERT INTO imported_fields (asset_id, field) VALUES (?1, 'caption')", [then.to_string()]).await;
    let before = snapshot(&app).await;
    let since = app.upload(&anna, "photo", &camera.shoot()).await;
    album("since", since).await;
    app.sql("INSERT INTO imported_album_assets (album_id, asset_id) VALUES ('before', ?1)", [since.to_string()]).await;
    for asset in [then, since] {
        app.sql("INSERT INTO imported_fields (asset_id, field) VALUES (?1, 'location')", [asset.to_string()]).await;
    }
    app.sql(
        "INSERT INTO imports (id, user_id, state, created_at, changed_at, started_at) VALUES ('i', ?1, 'paused', 0, 0, 0)",
        [anna.id.clone()],
    )
    .await;
    app.sql(
        "INSERT INTO import_albums (import_id, directory, title, album_id, created) \
         VALUES ('i', 'a', 'before', 'before', 0), ('i', 'b', 'since', 'since', 1), ('i', 'c', 'gone', 'gone', 1)",
        [],
    )
    .await;

    go_back(&app, &anna, &before).await;

    let albums =
        "SELECT group_concat(title || ' ' || coalesce(album_id, '-') || ' ' || created, ', ') FROM import_albums";
    // One the user had deleted themselves is not made again.
    assert_eq!(app.query_text(albums).await, "before before 0, since - 0, gone gone 1");
    assert_eq!(app.query_text("SELECT state FROM imports").await, "paused");
    assert_eq!(app.query_text("SELECT group_concat(album_id) FROM imported_albums").await, "before");
    let taken = "SELECT count(*) FROM imported_album_assets WHERE album_id = 'before'";
    assert_eq!(app.query_i64(taken, []).await, 2);
    let filled = "SELECT group_concat(field, ' ') FROM imported_fields WHERE asset_id = ?1";
    let filled = |asset: Uuid| {
        app.store().exclusively(|conn| {
            conn.query_row(filled, [asset.to_string()], |row| row.get::<_, String>(0)).expect("fields")
        })
    };
    assert_eq!((filled(then), filled(since)), ("caption".to_owned(), "location".to_owned()));
}

/// The files of the database as a power cut leaves them.
fn power_cut(database: &Path) -> (TempDir, Store) {
    let dir = tempfile::tempdir().expect("temporary directory");
    for end in ["", "-wal"] {
        let from = format!("{}{end}", database.display());
        if Path::new(&from).exists() {
            std::fs::copy(from, dir.path().join(format!("elea.sqlite{end}"))).expect("copy");
        }
    }
    let store = Store::open(&dir.path().join("elea.sqlite")).expect("the database opens");
    (dir, store)
}

#[tokio::test]
async fn a_power_cut_leaves_the_old_state_or_the_new_one() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let photo = app.upload(&anna, "photo", &camera.shoot()).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": photo, "caption": "then" })).await;
    let name = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "setCaption", "assetId": photo, "caption": "now" })).await;
    let data = app.state().config().data_dir.clone();
    let database = app.state().config().database_path();
    let copy = Copy::of(&data.join("snapshots").join(&name), &data).expect("a copy");
    let caption = |store: &Store| {
        store.exclusively(|conn| {
            conn.query_row("SELECT caption FROM assets", [], |row| row.get::<_, String>(0)).expect("caption")
        })
    };

    let (before, after) = app.store().exclusively(|conn| {
        beside(conn, &copy.path, |conn| {
            // Pages go to the disk before the commit, as in a large library.
            conn.execute_batch("PRAGMA cache_size = 1; PRAGMA cache_spill = 1")?;
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let input = Input { made_at: db::now(), damaged: HashSet::new(), now: db::now() };
            go(&tx, &input, ALBUM)?;
            let before = power_cut(&database);
            tx.commit()?;
            Ok::<_, RestoreError>((before, power_cut(&database)))
        })
        .expect("went back")
    });

    assert_eq!((caption(&before.1), caption(&after.1)), ("now".to_owned(), "then".to_owned()));
}

/// Edits that start from sensor data would be drawn by what a later version finds otherwise.
#[tokio::test]
async fn how_pictures_come_from_their_sensor_data_comes_back_with_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    for _ in 0..2 {
        app.upload(&anna, "photo", &camera.shoot()).await;
    }
    app.sql(
        "INSERT INTO light_origins (raw_sha256, picture_sha256, raw_process, process, origin) \
         SELECT sha256, sha256, 2, 1, '1' FROM blobs",
        [],
    )
    .await;
    let name = snapshot(&app).await;
    app.sql("DELETE FROM light_origins WHERE raw_sha256 = (SELECT min(sha256) FROM blobs)", []).await;
    app.sql("UPDATE light_origins SET origin = '2'", []).await;

    go_back(&app, &anna, &name).await;

    let origins =
        app.query_text("SELECT group_concat(origin, '') FROM (SELECT origin FROM light_origins ORDER BY 1)").await;
    assert_eq!(origins, "12", "what is known now stays");
}

/// The edits of the snapshot name maps, and somebody may have opened the editor with one found since.
#[tokio::test]
async fn the_maps_of_subjects_are_those_of_then_and_those_found_since() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let (photo, gone) =
        (app.upload(&anna, "photo", &camera.shoot()).await, app.upload(&anna, "photo", &camera.shoot()).await);
    let keep = async |asset: Uuid, kind: SubjectKind, model: &'static str, map: Option<&'static [u8]>| {
        let kept = app
            .store()
            .write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, kind, model, &Sha256::of(b"file"), map)?));
        kept.await.expect("kept")
    };
    keep(photo, SubjectKind::Subject, "then", Some(b"then")).await;
    keep(photo, SubjectKind::Sky, "above", Some(b"above")).await;
    keep(gone, SubjectKind::Subject, "then", Some(b"then")).await;
    let name = snapshot(&app).await;
    app.sql("DELETE FROM subject_findings", []).await;
    app.sql("DELETE FROM subject_maps", []).await;
    keep(photo, SubjectKind::Subject, "now", Some(b"now")).await;

    go_back(&app, &anna, &name).await;

    let maps = "SELECT group_concat(kind || ' ' || CAST(content AS TEXT), ', ' ORDER BY content) FROM subject_maps WHERE asset_id = \
        (SELECT min(id) FROM assets)";
    assert_eq!(app.query_text(maps).await, "sky above, subject now, subject then");
    let findings = "SELECT group_concat(model, ' ' ORDER BY asset_id, kind DESC) FROM subject_findings";
    assert_eq!(app.query_text(findings).await, "now above then", "what was found last stays");
}

#[tokio::test]
async fn the_persons_of_a_photo_are_those_of_one_finding() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let mut camera = Camera::new();
    let mut photos = Vec::new();
    for _ in 0..3 {
        photos.push(app.upload(&anna, "photo", &camera.shoot()).await);
    }
    let keep = async |asset: Uuid, file: &'static [u8], maps: &'static [&'static [u8]]| {
        let persons: Vec<_> = maps.iter().map(|map| (map.to_vec(), [0.0, 0.0, 0.5, 1.0])).collect();
        let file = Sha256::of(file);
        let all = maps.concat();
        let everyone = (maps.len() > 1).then_some(all);
        let kept = app.store().write(move |tx| {
            Ok::<_, Error>(db::subjects::keep_persons(tx, asset, "m", &file, &persons, everyone.as_deref())?)
        });
        kept.await.expect("kept");
    };
    for &asset in &photos {
        keep(asset, b"then", &[b"left", b"right"]).await;
    }
    let name = snapshot(&app).await;
    keep(photos[0], b"since", &[b"alone"]).await;
    keep(photos[1], b"since", &[]).await;
    app.sql("DELETE FROM subject_findings WHERE asset_id = ?1", [photos[2].to_string()]).await;
    app.sql("DELETE FROM subject_maps WHERE asset_id = ?1", [photos[2].to_string()]).await;

    go_back(&app, &anna, &name).await;

    let found = "SELECT group_concat(ifnull((SELECT group_concat(CAST(content AS TEXT), ' ' ORDER BY place) \
           FROM found_persons p JOIN subject_maps m ON (m.asset_id, m.kind, m.sha256) = (p.asset_id, p.kind, p.map_sha256) \
           WHERE p.asset_id = a.id), 'nobody'), ', ' ORDER BY a.id) FROM assets a";
    assert_eq!(app.query_text(found).await, "alone, nobody, left right");
    let everyone = "SELECT group_concat(ifnull((SELECT CAST(content AS TEXT) FROM subject_findings f \
           JOIN subject_maps m ON (m.asset_id, m.kind, m.sha256) = (f.asset_id, f.kind, f.map_sha256) \
           WHERE f.asset_id = a.id AND f.kind = 'everyone'), 'none'), ', ' ORDER BY a.id) FROM assets a";
    assert_eq!(app.query_text(everyone).await, "none, none, leftright");
}

/// Going back has to say for every table whose word counts. Whoever adds one decides that here and in the module.
#[tokio::test]
#[expect(clippy::too_many_lines, reason = "one line for each table")]
async fn every_table_is_decided_about() {
    /// Rows come from the snapshot, some with exceptions the module explains.
    const FROM_THE_SNAPSHOT: &[&str] = &[
        "album_assets",
        "albums",
        "asset_keys",
        "asset_keywords",
        "asset_labels_pending",
        "asset_ratings",
        "asset_traits",
        "asset_traits_pending",
        "asset_words",
        "assets",
        "blobs",
        "caption_origins",
        "content_choices",
        "dismissed_faces",
        "duplicate_checks",
        "duplicate_groups",
        "duplicate_members",
        "edit_history",
        "edit_history_luts",
        "edits",
        "embeddings",
        "face_former_people",
        "face_rejections",
        "face_scans",
        "faces",
        "found_persons",
        "hidden_assets",
        "immich_album_assets",
        "immich_albums",
        "immich_applied",
        "immich_assets",
        "imported_album_assets",
        "imported_albums",
        "imported_fields",
        "libraries",
        "library_members",
        "light_origins",
        "luts",
        "people",
        "people_alike",
        "people_apart",
        "person_successors",
        "photo_codes",
        "photo_contents",
        "photo_texts",
        "pins",
        "presets",
        "raw_redraws",
        "replaced_corrections",
        "resources",
        "sidecars",
        "stacks",
        "subject_findings",
        "subject_maps",
        "trash_notice_assets",
        "trash_notices",
        "trim_history",
        "trims",
        "trips",
    ];
    /// Rows stay as they are, except those that lead nowhere afterwards.
    const FROM_THE_PRESENT: &[&str] = &[
        "album_link_grants",
        "album_links",
        "album_members",
        "alerts",
        "alerts_seen",
        "blob_checks",
        "commands",
        "contribution_rules",
        "deleted_files",
        "device_backups",
        "devices",
        "file_removals",
        "folder_files",
        "folder_import",
        "guest_batches",
        "guest_files",
        "guest_notices",
        "hidden_keys",
        "immich_sources",
        "import_albums",
        "import_entries",
        "import_files",
        "imports",
        "invitations",
        "jobs",
        "library_invitations",
        "navigation_hidden",
        "notices_off",
        "oidc_identities",
        "oidc_providers",
        "passkeys",
        "paused_jobs",
        "place_dataset",
        "places",
        "schedules",
        "sequence",
        "sessions",
        "settings",
        "sync_horizon",
        "uploads",
        "users",
    ];
    /// Emptied: they tell what became of rows since, to clients that now start over and to people who undo.
    const EMPTIED: &[&str] = &[
        "album_deletions",
        "album_departures",
        "asset_departures",
        "face_departures",
        "member_departures",
        "people_edit_apart",
        "people_edit_faces",
        "people_edit_former_people",
        "people_edit_people",
        "people_edit_places",
        "people_edit_rejections",
        "people_edits",
        "person_departures",
        "replaced_album_entries",
        "stack_deletions",
        "unhidden_assets",
    ];
    let app = TestApp::new();
    let tables: Vec<String> = app
        .store()
        .read(|conn| {
            let mut statement = conn.prepare(
                "SELECT name FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND name NOT LIKE 'sqlite_%' \
                 ORDER BY name",
            )?;
            let names = statement.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
            Ok::<_, crate::store::Error>(names)
        })
        .await
        .expect("tables");

    let mut decided = [FROM_THE_SNAPSHOT, FROM_THE_PRESENT, EMPTIED].concat();
    decided.sort_unstable();
    assert_eq!(decided, tables);
}

#[tokio::test]
async fn nothing_changes_while_the_originals_are_out_of_reach() {
    let (app, nas) = TestApp::with_nas(UNNOTICED);
    let anna = app.sign_up("anna", true).await;
    let photo = app.upload(&anna, "photo", &Camera::new().shoot()).await;
    let before = snapshot(&app).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": [photo] })).await;
    confirm(&app, &anna).await;
    nas.unmount();

    let compared = compare(&app, &anna, &before).await;
    assert_eq!((compared.status, compared.error()), (StatusCode::INSUFFICIENT_STORAGE, "originals_unavailable".into()));
    start(&app, &anna, &before).await;
    let failed = finished(&app).await;

    assert_eq!((failed.state, failed.error.as_deref()), (RestoreState::Failed, Some("originals_unavailable")));
    assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE trashed_at IS NOT NULL", []).await, 1);
    nas.mount().await;
    go_back(&app, &anna, &before).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE trashed_at IS NULL", []).await, 1);
    let id = app.store().read(|conn| Ok::<_, crate::store::Error>(LibraryId::of(conn)?)).await.expect("its number");
    assert_eq!(LibraryId::in_dir(nas.dir()).expect("the marker"), id);
}
