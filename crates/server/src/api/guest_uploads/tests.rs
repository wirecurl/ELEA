//! What a stranger with a link can send, and everything they might try beyond that.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::{album, create, link, update};
use crate::api::commands::tests::command;
use crate::api::uploads::resumable_tests::{broken, channel};
use crate::jobs::{Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, captured, fixtures, request};

/// Anna's album with a link through which guests add.
pub(crate) struct Party {
    pub app: TestApp,
    pub anna: Session,
    pub album: Uuid,
    pub link: Uuid,
    pub token: String,
}

impl Party {
    pub async fn new() -> Self {
        Self::on(TestApp::new(), "viewAndAdd").await
    }

    pub async fn on(app: TestApp, access: &str) -> Self {
        let anna = app.sign_up("anna", true).await;
        let_guests(&app, &anna, true).await;
        let album = album(&app, &anna, &[]).await;
        let (link, token) = link(&app, &anna, album, &json!({ "access": access, "label": "Wedding" })).await;
        Self { app, anna, album, link, token }
    }

    /// A batch of `name`; returns its address.
    pub async fn batch(&self, name: &str) -> String {
        batch(&self.app, &self.token, name).await
    }

    /// Sends `bytes` as a whole file.
    pub async fn send(&self, batch: &str, filename: &str, bytes: Vec<u8>) -> TestResponse {
        let request = adding(batch, filename, bytes.len()).header("Upload-Complete", "?1");
        self.app.send(request.body("application/octet-stream", bytes)).await
    }

    /// Has the server look into every file that arrived.
    pub async fn check(&self) {
        while self.waiting("arrived").await > 0 {
            run_now(self.app.state(), Job::CheckGuestFiles).await.expect("checked");
        }
    }

    pub async fn waiting(&self, state: &'static str) -> i64 {
        self.app.query_i64("SELECT count(*) FROM guest_files WHERE state = ?1", [state]).await
    }

    /// The files the owner gets, those that wait or are `refused`.
    pub async fn files(&self, show: &str) -> Value {
        let uri = format!("/api/guest-files?show={show}");
        self.app.send(request(Method::GET, &uri).session(&self.anna).empty()).await.json()
    }

    /// Sends one picture and has it looked into; returns its id.
    pub async fn sent(&self, seed: u32) -> Uuid {
        let batch = self.batch("Ben").await;
        let sent = self.send(&batch, "IMG_1.jpg", picture(seed)).await;
        assert_eq!(sent.status, StatusCode::CREATED, "{:?}", sent.body);
        self.check().await;
        self.app.query_text("SELECT max(id) FROM guest_files").await.parse().expect("an id")
    }

    pub async fn decide(&self, what: &str, files: &[Uuid]) -> TestResponse {
        decide(&self.app, &self.anna, what, files).await
    }

    fn on_disk(&self) -> usize {
        std::fs::read_dir(self.app.state().storage().guests_dir()).expect("guests").count()
    }
}

pub(crate) async fn decide(app: &TestApp, who: &Session, what: &str, files: &[Uuid]) -> TestResponse {
    let request = request(Method::POST, &format!("/api/guest-files/{what}")).session(who);
    app.send(request.json(&json!({ "fileIds": files }))).await
}

pub(crate) async fn let_guests(app: &TestApp, admin: &Session, enabled: bool) {
    let request = request(Method::PATCH, "/api/admin/guest-uploads").session(admin);
    let response = app.send(request.json(&json!({ "enabled": enabled }))).await;
    assert_eq!((response.status, &response.json()["enabled"]), (StatusCode::OK, &json!(enabled)));
}

async fn begin(app: &TestApp, token: &str, name: &str) -> TestResponse {
    let uri = format!("/api/public/links/{token}/batches");
    app.send(request(Method::POST, &uri).json(&json!({ "name": name }))).await
}

async fn batch(app: &TestApp, token: &str, name: &str) -> String {
    let begun = begin(app, token, name).await;
    assert_eq!(begun.status, StatusCode::CREATED, "{:?}", begun.body);
    let id = begun.json()["id"].as_str().expect("an id").to_owned();
    format!("/api/public/links/{token}/batches/{id}")
}

fn adding(batch: &str, filename: &str, length: usize) -> crate::testing::TestRequest {
    request(Method::POST, &format!("{batch}/files"))
        .header("Elea-Filename", filename)
        .header(header::CONTENT_LENGTH, length.to_string())
}

pub(crate) fn picture(seed: u32) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("temporary directory");
    std::fs::read(fixtures::picture(dir.path(), "a.jpg", seed)).expect("a picture")
}

/// Announces a file of `length` bytes; returns its address.
async fn announce(app: &TestApp, batch: &str, length: usize) -> String {
    let created = app.send(announcement(batch, length)).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    created.headers[header::LOCATION].to_str().expect("ASCII").to_owned()
}

fn announcement(batch: &str, length: usize) -> axum::http::Request<Body> {
    adding(batch, "a.jpg", 0)
        .header("Upload-Complete", "?0")
        .header("Upload-Length", length.to_string())
        .body("application/octet-stream", Body::empty())
}

async fn append(app: &TestApp, file: &str, offset: usize, complete: bool, body: impl Into<Body>) -> TestResponse {
    app.send(appending(file, offset, complete, body)).await
}

fn appending(file: &str, offset: usize, complete: bool, body: impl Into<Body>) -> axum::http::Request<Body> {
    request(Method::PATCH, file)
        .header("Upload-Offset", offset.to_string())
        .header("Upload-Complete", if complete { "?1" } else { "?0" })
        .body("application/partial-upload", body)
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn not_allowed() -> (StatusCode, String) {
    (StatusCode::FORBIDDEN, "adding_not_allowed".to_owned())
}

#[tokio::test]
async fn a_guest_sends_a_photo_in_parts_and_nobody_but_the_owner_sees_it() {
    let party = Party::new().await;
    let app = &party.app;
    let ben = app.sign_up("ben", true).await;
    let shown = app.send(request(Method::GET, &format!("/api/public/links/{}", party.token)).empty()).await.json();
    assert_eq!(
        shown,
        json!({ "title": "Summer", "assetCount": 0, "allowDownloads": false,
            "adding": { "maxFileBytes": 1024 * 1024 * 1024, "keptDays": 60 } })
    );
    let bytes = picture(0);
    let half = bytes.len() / 2;

    let file = announce(app, &party.batch("  Tante\u{202e} Müller ").await, bytes.len()).await;
    let first = append(app, &file, 0, false, broken(&bytes[..half])).await;
    assert_eq!(error(&first), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()), "the connection broke");
    let standing = app.send(request(Method::HEAD, &file).empty()).await;
    assert_eq!(
        (standing.status, standing.headers["upload-offset"].to_str().ok()),
        (StatusCode::NO_CONTENT, Some(&*half.to_string()))
    );
    assert_eq!(standing.headers["upload-limit"], "max-size=1073741824, max-age=86400");
    let last = append(app, &file, half, true, bytes[half..].to_vec()).await;

    assert_eq!((last.status, last.json()), (StatusCode::CREATED, json!({ "bytes": bytes.len() })));
    assert_eq!(last.headers["x-robots-tag"], "noindex");
    let repeated = append(app, &file, bytes.len(), true, Body::empty()).await;
    assert_eq!((repeated.status, repeated.json()), (last.status, last.json()), "the answer can be asked again");
    party.check().await;
    let mine = party.files("waiting").await;
    assert_eq!((&mine["waiting"], &mine["files"][0]["state"]), (&json!(1), &json!("ready")), "{mine}");
    assert_eq!(mine["batches"][0]["guestName"], "Tante Müller");
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
    let bens = app.send(request(Method::GET, "/api/guest-files").session(&ben).empty()).await.json();
    assert_eq!((&bens["waiting"], &bens["files"]), (&json!(0), &json!([])), "not even another admin");
    let id = mine["files"][0]["id"].as_str().expect("an id");
    for media in ["thumbnail", "preview", "video"] {
        let uri = format!("/api/guest-files/{id}/{media}");
        let response = app.send(request(Method::GET, &uri).session(&ben).empty()).await;
        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()), "{media}");
        assert_eq!(app.send(request(Method::GET, &uri).empty()).await.status, StatusCode::UNAUTHORIZED, "{media}");
    }
    for what in ["accept", "refuse", "restore", "delete"] {
        let response = decide(app, &ben, what, &[id.parse().expect("an id")]).await;
        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()), "{what}");
    }
    let public = app.send(request(Method::GET, &format!("/api/public/links/{}/assets", party.token)).empty()).await;
    assert_eq!(public.json()["assets"], json!([]));
}

#[tokio::test]
async fn files_of_one_name_are_two_files() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;

    for seed in [0, 90] {
        assert_eq!(party.send(&batch, "image.jpg", picture(seed)).await.status, StatusCode::CREATED);
    }
    party.check().await;

    let files = party.files("waiting").await;
    assert_eq!(files["files"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        (&files["files"][0]["filename"], &files["files"][1]["filename"]),
        (&json!("image.jpg"), &json!("image.jpg"))
    );
    assert_eq!(files["batches"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn a_size_announced_wrongly_leaves_nothing_behind() {
    let party = Party::new().await;
    let (app, bytes) = (&party.app, picture(0));
    let batch = party.batch("Ben").await;
    let mismatch = (StatusCode::BAD_REQUEST, "upload_length_mismatch".to_owned());

    let short = announce(app, &batch, bytes.len() - 1).await;
    assert_eq!(error(&append(app, &short, 0, true, bytes.clone()).await), mismatch, "more came");
    assert_eq!(app.send(request(Method::HEAD, &short).empty()).await.status, StatusCode::NOT_FOUND, "it is gone");
    let long = announce(app, &batch, bytes.len() + 1).await;
    assert_eq!(error(&append(app, &long, 0, true, bytes.clone()).await), mismatch, "less came");
    let whole = adding(&batch, "a.jpg", bytes.len()).header("Upload-Complete", "?1");
    let whole = whole.header("Upload-Length", "5").body("application/octet-stream", bytes.clone());
    assert_eq!(error(&app.send(whole).await), mismatch);

    // What came too short can still be completed, but not with other bytes than announced.
    assert_eq!(party.waiting("arrived").await, 0);
    assert_eq!(app.send(request(Method::DELETE, &long).empty()).await.status, StatusCode::NO_CONTENT);
    assert_eq!((party.on_disk(), app.query_i64("SELECT count(*) FROM guest_files", []).await), (0, 0));
}

#[tokio::test]
async fn only_photos_and_videos_are_taken_whatever_they_are_called() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    let refused = (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media".to_owned());

    for (name, bytes) in [
        ("a.jpg", b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec()),
        ("a.jpg", b"push graphic-context".to_vec()),
        ("a.mp4", b"#EXTM3U\nfile:///etc/passwd".to_vec()),
        ("a.jpg", b"II*\0RAW".to_vec()),
        ("a.jpg", Vec::new()),
    ] {
        assert_eq!(error(&party.send(&batch, name, bytes).await), refused, "{name}");
    }
    let file = announce(&party.app, &batch, 5).await;
    assert_eq!(error(&append(&party.app, &file, 0, true, "hello").await), refused);
    assert_eq!((party.on_disk(), party.waiting("arrived").await), (0, 0));

    let named = party.send(&batch, "evil.svg", picture(0)).await;
    assert_eq!(named.status, StatusCode::CREATED, "the bytes decide");
}

#[tokio::test]
async fn files_that_only_begin_like_photos_are_kept_as_unreadable_and_harm_nothing() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    let mut cut = picture(0);
    cut.truncate(200);
    let dir = tempfile::tempdir().expect("temporary directory");
    let raw = std::fs::read(fixtures::raw(dir.path(), "a.dng", 0, &[])).expect("a RAW");
    let disguised = [&b"\xff\xd8\xff"[..], &raw].concat();
    let playlist = [&b"\0\0\0\x18ftypisom\0\0\0\0isomiso2"[..], b"#EXTM3U\nfile:///etc/passwd"].concat();
    for bytes in [cut, disguised, playlist, picture(0)] {
        assert_eq!(party.send(&batch, "a.jpg", bytes).await.status, StatusCode::CREATED);
    }

    party.check().await;

    let files = party.files("waiting").await;
    let states: Vec<&Value> = files["files"].as_array().expect("files").iter().map(|file| &file["state"]).collect();
    assert_eq!(states, ["unreadable", "unreadable", "unreadable", "ready"]);
    let unreadable: Uuid = files["files"][0]["id"].as_str().expect("an id").parse().expect("an id");
    let taken = party.decide("accept", &[unreadable]).await;
    assert_eq!(error(&taken), (StatusCode::CONFLICT, "guest_files_not_ready".to_owned()));
    assert_eq!(party.decide("refuse", &[unreadable]).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn names_must_show_something_and_are_kept_as_text() {
    let party = Party::new().await;
    let (app, token) = (&party.app, &party.token);

    for name in ["", "   ", "\u{202e}\u{200b}", &"x".repeat(101)] {
        assert_eq!(error(&begin(app, token, name).await), (StatusCode::BAD_REQUEST, "invalid_guest_name".to_owned()));
    }
    let batch = party.batch("<img src=x onerror=alert(1)>").await;
    let sent = party.send(&batch, "..%2F..%2Fetc%2F%E2%80%AEpasswd%00.jpg", picture(0)).await;
    assert_eq!(sent.status, StatusCode::CREATED);
    let nameless = party.send(&batch, "%E2%80%AE", picture(0)).await;
    assert_eq!(error(&nameless), (StatusCode::BAD_REQUEST, "invalid_upload_header".to_owned()));
    party.check().await;

    let files = party.files("waiting").await;
    assert_eq!(files["files"][0]["filename"], "passwd.jpg");
    assert_eq!(files["batches"][0]["guestName"], "<img src=x onerror=alert(1)>");
}

#[tokio::test]
async fn a_link_takes_files_only_while_it_and_the_admin_let_it() {
    let party = Party::new().await;
    let (app, anna) = (&party.app, &party.anna);
    let (batch, bytes) = (party.batch("Ben").await, picture(0));
    let waiting = announce(app, &batch, bytes.len()).await;

    let look = update(app, anna, party.album, party.link, &json!({ "access": "view" })).await;
    assert_eq!((look.status, &look.json()["access"]), (StatusCode::OK, &json!("view")));
    for response in [
        begin(app, &party.token, "Ben").await,
        party.send(&batch, "a.jpg", bytes.clone()).await,
        append(app, &waiting, 0, true, bytes.clone()).await,
        app.send(request(Method::DELETE, &waiting).empty()).await,
    ] {
        assert_eq!(error(&response), not_allowed());
    }
    assert_eq!(app.send(request(Method::HEAD, &waiting).empty()).await.status, StatusCode::FORBIDDEN);
    assert_eq!(update(app, anna, party.album, party.link, &json!({ "access": "add" })).await.status, StatusCode::OK);
    let_guests(app, anna, false).await;
    assert_eq!(error(&begin(app, &party.token, "Ben").await), not_allowed());
    let shown = app.send(request(Method::GET, &format!("/api/public/links/{}", party.token)).empty()).await;
    assert_eq!((&shown.json()["adding"], &shown.json()["assetCount"]), (&Value::Null, &Value::Null));
    let kept = update(app, anna, party.album, party.link, &json!({ "access": "add", "label": "Party" })).await;
    assert_eq!(kept.status, StatusCode::OK, "the right it has stays with it");
    for response in [
        update(app, anna, party.album, party.link, &json!({ "access": "viewAndAdd" })).await,
        create(app, anna, party.album, &json!({ "access": "add" })).await,
    ] {
        assert_eq!(error(&response), (StatusCode::CONFLICT, "guest_uploads_disabled".to_owned()));
    }

    let_guests(app, anna, true).await;
    assert_eq!(append(app, &waiting, 0, true, bytes).await.status, StatusCode::CREATED);
}

/// Ends the way through the link in one of the ways an owner or admin has.
async fn end(party: &Party, how: &str) {
    let (app, anna, album, link) = (&party.app, &party.anna, party.album, party.link);
    match how {
        "look" => drop(update(app, anna, album, link, &json!({ "access": "view" })).await),
        "revoke" => {
            let uri = format!("/api/albums/{album}/links/{link}");
            app.send(request(Method::DELETE, &uri).session(anna).empty()).await;
        }
        "expire" => app.sql("UPDATE album_links SET expires_at = 1", []).await,
        "album" => drop(command(app, anna, &json!({ "type": "deleteAlbum", "albumId": album })).await),
        "disable" => app.sql("UPDATE users SET disabled_at = 1", []).await,
        "admin" => let_guests(app, anna, false).await,
        _ => panic!("no such way: {how}"),
    }
}

#[tokio::test]
async fn an_upload_under_way_stops_when_its_link_ends() {
    for how in ["look", "revoke", "expire", "album", "disable", "admin"] {
        let party = Party::new().await;
        let bytes = picture(0);
        let file = announce(&party.app, &party.batch("Ben").await, bytes.len()).await;
        let (sender, body) = channel();
        sender.send(Ok(bytes[..100].to_vec().into())).expect("send");

        let (stopped, ()) = tokio::join!(
            tokio::time::timeout(Duration::from_secs(20), append(&party.app, &file, 0, true, body)),
            async {
                // The request is through the door by then and waits for more.
                tokio::time::sleep(Duration::from_millis(500)).await;
                end(&party, how).await;
            }
        );

        assert_eq!(error(&stopped.expect("stopped, although the guest goes on")), not_allowed(), "{how}");
        assert_eq!(party.on_disk(), 0, "{how}");
        assert_eq!(party.app.query_i64("SELECT count(*) FROM guest_files", []).await, 0, "{how}");
        drop(sender);
    }
}

#[tokio::test]
async fn a_link_that_ends_between_the_last_byte_and_the_end_keeps_nothing() {
    let party = Party::new().await;
    let bytes = picture(0);
    let file = announce(&party.app, &party.batch("Ben").await, bytes.len()).await;
    assert_eq!(append(&party.app, &file, 0, false, bytes).await.status, StatusCode::NO_CONTENT);
    let id: Uuid = file.rsplit('/').next().expect("an id").parse().expect("an id");
    end(&party, "look").await;

    let finished = crate::guests::finish(party.app.state(), id).await;

    assert!(matches!(finished, Err(crate::error::Error::Client { code: "adding_not_allowed", .. })), "{finished:?}");
    assert_eq!((party.on_disk(), party.waiting("arrived").await), (0, 0));
}

#[tokio::test]
async fn a_password_guards_every_step() {
    let party = Party::new().await;
    let app = &party.app;
    let batch = party.batch("Ben").await;
    let file = announce(app, &batch, 10).await;
    let set = update(app, &party.anna, party.album, party.link, &json!({ "password": "a long secret" })).await;
    assert_eq!(set.status, StatusCode::OK);
    let required = (StatusCode::UNAUTHORIZED, "link_password_required".to_owned());

    assert_eq!(error(&begin(app, &party.token, "Ben").await), required);
    assert_eq!(error(&party.send(&batch, "a.jpg", picture(0)).await), required);
    assert_eq!(error(&append(app, &file, 0, false, "x").await), required);
    assert_eq!(app.send(request(Method::HEAD, &file).empty()).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(error(&app.send(request(Method::DELETE, &file).empty()).await), required);

    let unlock = request(Method::POST, &format!("/api/public/links/{}/unlock", party.token));
    let unlocked = app.send(unlock.json(&json!({ "password": "a long secret" }))).await;
    let cookie = unlocked.headers[header::SET_COOKIE].to_str().expect("ASCII").split(';').next().expect("a cookie");
    let standing = app.send(request(Method::HEAD, &file).header(header::COOKIE, cookie).empty()).await;
    assert_eq!(standing.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn no_answer_tells_what_the_owner_has_or_decided() {
    let party = Party::new().await;
    let (app, dir) = (&party.app, tempfile::tempdir().expect("temporary directory"));
    app.upload(&party.anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
    let batch = party.batch("Ben").await;
    let answers = async |seed: u32| {
        let bytes = picture(seed);
        let file = announce(app, &batch, bytes.len()).await;
        let sent = append(app, &file, 0, true, bytes.clone()).await;
        (file, bytes.len(), (sent.status, sent.json().as_object().map(serde_json::Map::len), sent.headers.len()))
    };

    let (known, length, first) = answers(0).await;
    let (_, _, second) = answers(120).await;
    assert_eq!(first, second, "one she has is answered like any other");

    party.check().await;
    let id: Uuid = known.rsplit('/').next().expect("an id").parse().expect("an id");
    let ask = async || {
        let standing = app.send(request(Method::HEAD, &known).empty()).await;
        let repeated = append(app, &known, length, true, Body::empty()).await;
        let cancelled = app.send(request(Method::DELETE, &known).empty()).await;
        (standing.status, standing.headers, repeated.status, repeated.body, cancelled.status, cancelled.body)
    };
    let before = ask().await;
    assert_eq!(before.4, StatusCode::CONFLICT, "what arrived is not the guest's to delete");
    assert_eq!(party.decide("refuse", &[id]).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ask().await, before, "refused");
    assert_eq!(party.decide("delete", &[id]).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ask().await, before, "deleted");
    app.sql("UPDATE guest_files SET completed_at = completed_at - 86401", []).await;
    assert_eq!(ask().await.0, StatusCode::NOT_FOUND, "a day later nobody is told anything");
}

#[tokio::test]
async fn a_batch_belongs_to_its_link_and_a_file_to_its_batch() {
    let party = Party::new().await;
    let app = &party.app;
    let (_, other) = link(app, &party.anna, party.album, &json!({ "access": "add" })).await;
    let (own, bytes) = (party.batch("Ben").await, picture(0));
    let file = announce(app, &own, bytes.len()).await;
    let id = file.rsplit('/').next().expect("an id");
    let batch_id = own.rsplit('/').next().expect("an id");

    let through_other = format!("/api/public/links/{other}/batches/{batch_id}");
    let foreign = party.send(&through_other, "a.jpg", bytes.clone()).await;
    assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "guest_batch_not_found".to_owned()));
    let guessed =
        party.send(&format!("/api/public/links/{}/batches/{}", party.token, Uuid::new_v4()), "a", bytes).await;
    assert_eq!(foreign.body, guessed.body);
    let second = party.batch("Carla").await;
    for method in [Method::PATCH, Method::DELETE] {
        let request = request(method, &format!("{second}/files/{id}"))
            .header("Upload-Offset", "0")
            .header("Upload-Complete", "?0")
            .body("application/partial-upload", "x");
        assert_eq!(error(&app.send(request).await), (StatusCode::NOT_FOUND, "guest_file_not_found".to_owned()));
    }
}

#[tokio::test]
async fn requests_of_other_pages_are_refused() {
    let party = Party::new().await;
    let batch = party.batch("Ben").await;
    let file = announce(&party.app, &batch, 10).await;
    let foreign = |method, uri: &str| request(method, uri).header(header::ORIGIN, "https://evil.example");

    for request in [
        foreign(Method::POST, &format!("/api/public/links/{}/batches", party.token)).json(&json!({ "name": "Ben" })),
        foreign(Method::POST, &format!("{batch}/files")).body("application/octet-stream", "x"),
        foreign(Method::PATCH, &file).body("application/partial-upload", "x"),
        foreign(Method::DELETE, &file).empty(),
    ] {
        let response = party.app.send(request).await;
        assert_eq!(error(&response), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));
    }
}

#[tokio::test]
async fn limits_hold_for_a_file_a_link_and_the_whole_server() {
    let app = TestApp::with(|config| config.max_upload_bytes = 200_000);
    let party = Party::on(app, "viewAndAdd").await;
    let app = &party.app;
    let batch = party.batch("Ben").await;
    let full = (StatusCode::CONFLICT, "link_full".to_owned());

    let large = app.send(announcement(&batch, 200_001)).await;
    assert_eq!(error(&large), (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned()));
    let file = announce(app, &batch, 1000).await;
    // As if this one had announced all a link takes but 1000 bytes.
    app.sql("UPDATE guest_files SET length = 107374181400", []).await;
    announce(app, &batch, 1000).await;
    assert_eq!(error(&app.send(announcement(&batch, 1)).await), full, "bytes of a link");
    let (_, second) = link(app, &party.anna, party.album, &json!({ "access": "add" })).await;
    let elsewhere = self::batch(app, &second, "Ben").await;
    announce(app, &elsewhere, 1000).await;
    app.sql("UPDATE guest_files SET length = 107374182400 * 3 - 1500 WHERE length > 1000", []).await;
    assert_eq!(error(&app.send(announcement(&elsewhere, 1)).await), full, "bytes of all");
    assert_eq!(app.send(request(Method::DELETE, &file).empty()).await.status, StatusCode::NO_CONTENT);
    announce(app, &batch, 1000).await;

    app.sql(
        "WITH RECURSIVE n (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 5000) \
         INSERT INTO guest_files (id, batch_id, state, filename, length, created_at, changed_at) \
         SELECT 'x' || n, (SELECT min(batch_id) FROM guest_files), 'arriving', 'a', 1, 0, 0 FROM n",
        [],
    )
    .await;
    let through = |batch: &str| announcement(batch, 1);
    let counts = [app.send(through(&batch)).await, app.send(through(&elsewhere)).await].map(|answer| answer.status);
    assert!(counts.contains(&StatusCode::CONFLICT) && counts.contains(&StatusCode::CREATED), "{counts:?}");
    app.sql(
        "WITH RECURSIVE n (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM n WHERE n < 2000) \
         INSERT INTO guest_batches (id, user_id, link_id, guest_name, created_at, counted_from) \
         SELECT 'y' || n, user_id, link_id, 'x', 0, 0 FROM n, (SELECT * FROM guest_batches LIMIT 1)",
        [],
    )
    .await;
    let begun = [begin(app, &party.token, "Ben").await, begin(app, &second, "Ben").await].map(|answer| answer.status);
    assert!(begun.contains(&StatusCode::CONFLICT) && begun.contains(&StatusCode::CREATED), "{begun:?}");
    let on_disk = app.query_i64("SELECT count(*) FROM guest_files WHERE id NOT LIKE 'x%'", []).await;
    assert_eq!(i64::try_from(party.on_disk()).expect("few"), on_disk, "refused files leave nothing");
}

#[tokio::test]
async fn an_address_begins_only_so_much_an_hour() {
    let party = Party::new().await;
    for _ in 0..60 {
        party.batch("Ben").await;
    }

    let refused = begin(&party.app, &party.token, "Ben").await;

    assert_eq!(error(&refused), (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts".to_owned()));
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    let uri = format!("/api/public/links/{}/batches", party.token);
    let other = request(Method::POST, &uri).from([10, 0, 0, 9]).json(&json!({ "name": "Carla" }));
    assert_eq!(party.app.send(other).await.status, StatusCode::CREATED, "another address");
}

#[tokio::test]
async fn guests_stop_long_before_the_disk_is_short_and_go_on_later() {
    let free = Arc::new(AtomicU64::new(500 << 30));
    let party = Party::on(TestApp::with_free_space(Arc::clone(&free)), "add").await;
    let (app, bytes) = (&party.app, picture(0));
    let batch = party.batch("Ben").await;
    let file = announce(app, &batch, bytes.len()).await;

    free.store(45 << 30, Ordering::SeqCst);
    let full = append(app, &file, 0, true, bytes.clone()).await;
    assert_eq!(error(&full), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()));
    assert!(full.headers.contains_key(header::RETRY_AFTER));
    assert_eq!(app.send(announcement(&batch, 10)).await.status, StatusCode::INSUFFICIENT_STORAGE);
    let dir = tempfile::tempdir().expect("temporary directory");
    app.upload(&party.anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 40)).await;

    free.store(500 << 30, Ordering::SeqCst);
    assert_eq!(append(app, &file, 0, true, bytes).await.status, StatusCode::CREATED);
}

#[tokio::test(start_paused = true)]
async fn a_guest_who_sends_nothing_does_not_hold_the_connection() {
    let party = Party::new().await;
    let file = announce(&party.app, &party.batch("Ben").await, 1000).await;
    let (sender, body) = channel();
    sender.send(Ok(b"\xff\xd8\xff".to_vec().into())).expect("send");

    let silent = append(&party.app, &file, 0, true, body).await;

    assert_eq!(error(&silent), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    let standing = party.app.send(request(Method::HEAD, &file).empty()).await;
    assert_eq!(standing.headers["upload-offset"], "3", "what came is kept");
}

#[tokio::test]
async fn a_smart_album_takes_nothing_from_guests() {
    let party = Party::new().await;
    let album = Uuid::now_v7();
    let rule = json!({ "version": 1, "scope": "all", "favourites": true });
    let smart = json!({ "type": "createSmartAlbum", "albumId": album, "name": "Best", "rule": rule });
    assert_eq!(command(&party.app, &party.anna, &smart).await.status, StatusCode::OK);
    let refused = (StatusCode::CONFLICT, "smart_album".to_owned());

    let body = json!({ "access": "add", "acceptsFuturePhotos": true });
    assert_eq!(error(&create(&party.app, &party.anna, album, &body).await), refused);
    let (link, _) = link(&party.app, &party.anna, album, &json!({ "acceptsFuturePhotos": true })).await;
    assert_eq!(error(&update(&party.app, &party.anna, album, link, &json!({ "access": "viewAndAdd" })).await), refused);
}

#[tokio::test]
async fn only_an_admin_lets_guests_add_and_it_is_off_at_first() {
    let app = TestApp::new();
    let (admin, ben) = (app.sign_up("root", true).await, app.sign_up("ben", false).await);
    let show = |session: &Session| request(Method::GET, "/api/admin/guest-uploads").session(session).empty();

    assert_eq!(app.send(show(&admin)).await.json()["enabled"], false);
    assert_eq!(app.send(show(&ben)).await.status, StatusCode::FORBIDDEN);
    let change = request(Method::PATCH, "/api/admin/guest-uploads").session(&ben).json(&json!({ "enabled": true }));
    assert_eq!(app.send(change).await.status, StatusCode::FORBIDDEN);
    let page = app.send(request(Method::GET, "/api/guest-files").session(&ben).empty()).await.json();
    assert_eq!(page["enabled"], false);
    let_guests(&app, &admin, true).await;
    let page = app.send(request(Method::GET, "/api/guest-files").session(&ben).empty()).await.json();
    assert_eq!(page["enabled"], true);
}

#[tokio::test]
async fn an_admin_is_told_whether_the_media_tools_are_confined() {
    for confined in [true, false] {
        let app = TestApp::with_confined_tools(confined);
        let admin = app.sign_up("root", true).await;
        let guests = |method| request(method, "/api/admin/guest-uploads").session(&admin);
        let shown = app.send(guests(Method::GET).empty()).await.json();
        assert_eq!(shown, json!({ "enabled": false, "toolsConfined": confined }));
        let changed = app.send(guests(Method::PATCH).json(&json!({ "enabled": true }))).await.json();
        assert_eq!(changed, json!({ "enabled": true, "toolsConfined": confined }));
        // It is found out, not set.
        let set = json!({ "enabled": true, "toolsConfined": true });
        assert_eq!(app.send(guests(Method::PATCH).json(&set)).await.status, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn neither_tokens_nor_names_get_into_the_log() {
    let log = captured();
    let party = Party::new().await;
    let batch = party.batch("Zebulon Quince").await;
    party.send(&batch, "Xylophone.jpg", picture(0)).await;
    party.send(&batch, "Xylophone.jpg", [&b"\xff\xd8\xff"[..], b"garbage"].concat()).await;
    party.check().await;

    let text = log.text();
    for secret in [&*party.token, batch.rsplit('/').next().expect("an id"), "Zebulon", "Xylophone"] {
        assert!(!text.contains(secret), "{secret}");
    }
}
