//! Downloads by a link that gives no originals: what is made for them, what that may cost, and that the original never
//! stands in for it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use uuid::Uuid;

use crate::api::album_links::tests::{album, link, update};
use crate::api::album_members::tests::share;
use crate::api::assets::tests::asset;
use crate::api::commands::edit_tests::{applied, draw, set, turned};
use crate::auth::token::Token;
use crate::db;
use crate::db::album_links::Live;
use crate::error::Error;
use crate::jobs::{BarePhoto, BareVideo, Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

const GIB: u64 = 1 << 30;

/// Photos of Anna's in an album with a link that allows downloads.
struct Shared {
    app: TestApp,
    anna: Session,
    photos: Vec<Uuid>,
    album: Uuid,
    link: Uuid,
    token: String,
}

impl Shared {
    async fn with(app: TestApp, photos: u32) -> Self {
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut shown = Vec::new();
        for seed in 0..photos {
            let photo = fixtures::picture(dir.path(), &format!("{seed}.jpg"), seed);
            shown.push(app.upload(&anna, "photo", &photo).await);
        }
        let album = album(&app, &anna, &shown).await;
        let (link, token) = link(&app, &anna, album, &json!({ "allowDownloads": true })).await;
        app.sql("DELETE FROM jobs", []).await;
        Self { app, anna, photos: shown, album, link, token }
    }

    fn uri(&self, photo: Uuid) -> String {
        format!("/api/public/links/{}/assets/{photo}/original", self.token)
    }

    async fn save(&self, photo: Uuid) -> TestResponse {
        self.app.send(request(Method::GET, &self.uri(photo)).empty()).await
    }

    async fn make(&self, photo: Uuid) {
        run_now(self.app.state(), Job::BarePhoto(BarePhoto { asset: photo })).await.expect("made");
    }

    async fn queued(&self) -> i64 {
        self.app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'bare_photo'", []).await
    }

    fn files(&self) -> Vec<PathBuf> {
        let files = std::fs::read_dir(self.app.state().derived().bare_dir());
        files.map_or_else(|_| Vec::new(), |files| files.map(|file| file.expect("a file").path()).collect())
    }
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn not_ready() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "not_ready".to_owned())
}

fn full() -> (StatusCode, String) {
    (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned())
}

fn used(path: &PathBuf, ago: Duration) {
    let file = std::fs::File::options().write(true).open(path).expect("the file");
    file.set_modified(SystemTime::now() - ago).expect("a time");
}

#[tokio::test]
async fn a_photo_is_drawn_once_for_all_links_and_kept_for_as_long_as_it_is_used() {
    let shared = Shared::with(TestApp::new(), 1).await;
    let (app, photo) = (&shared.app, shared.photos[0]);

    for _ in 0..2 {
        assert_eq!(error(&shared.save(photo).await), not_ready());
    }
    assert_eq!(shared.queued().await, 1);
    assert_eq!(app.query_i64("SELECT priority FROM jobs WHERE kind = 'bare_photo'", []).await, 5);
    app.sql("DELETE FROM jobs", []).await;
    shared.make(photo).await;

    let saved = shared.save(photo).await;
    assert_eq!(saved.status, StatusCode::OK);
    assert!(saved.body.starts_with(&[0xff, 0xd8]), "a JPEG");
    assert_eq!(saved.headers[header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(saved.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
    assert_eq!(saved.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    let etag = saved.headers[header::ETAG].to_str().expect("text").to_owned();
    let rest =
        request(Method::GET, &shared.uri(photo)).header(header::RANGE, "bytes=9-").header(header::IF_RANGE, &etag);
    let rest = app.send(rest.empty()).await;
    assert_eq!((rest.status, &rest.body[..]), (StatusCode::PARTIAL_CONTENT, &saved.body[9..]));

    let (_, other) = link(app, &shared.anna, shared.album, &json!({ "allowDownloads": true })).await;
    let other = request(Method::GET, &shared.uri(photo).replace(&shared.token, &other));
    assert_eq!(app.send(other.empty()).await.body, saved.body, "another link gives the same file");
    assert_eq!(shared.queued().await, 0);

    let [path] = &shared.files()[..] else { panic!("one file") };
    let day = Duration::from_hours(24);
    used(path, 6 * day);
    assert_eq!(shared.save(photo).await.status, StatusCode::OK);
    run_now(app.state(), Job::Prune).await.expect("pruned");
    assert_eq!(shared.files().len(), 1, "it was just used");
    used(path, 8 * day);
    run_now(app.state(), Job::Prune).await.expect("pruned");
    assert_eq!(shared.files().len(), 0);
    assert_eq!(error(&shared.save(photo).await), not_ready(), "it is made again");
}

#[tokio::test]
async fn only_the_version_that_shows_is_saved_and_no_name_reaches_who_saves_it() {
    let shared = Shared::with(TestApp::new(), 1).await;
    let (app, photo) = (&shared.app, shared.photos[0]);
    let choose = async |quarters: u8, version: &str| {
        let mut edit = set(photo, &turned(quarters));
        edit["keep"] = json!({ "name": version });
        applied(app, &shared.anna, &edit).await;
    };
    let size = |saved: &TestResponse| {
        let picture = image::load_from_memory(&saved.body).expect("a picture");
        (picture.width(), picture.height())
    };
    choose(2, "Secret draft").await;
    choose(1, "Secret print").await;
    assert_eq!(error(&shared.save(photo).await), not_ready());
    draw(app, photo).await;
    shared.make(photo).await;
    let print = shared.save(photo).await;
    assert_eq!((print.status, size(&print)), (StatusCode::OK, (240, 320)));

    let draft = json!({ "type": "keepPhotoVersion", "assetId": photo, "name": "Secret other", "edit": turned(2) });
    let renamed =
        json!({ "type": "renamePhotoVersion", "assetId": photo, "from": "Secret print", "to": "Secret wall" });
    let dropped = json!({ "type": "dropPhotoVersion", "assetId": photo, "name": "Secret wall" });
    for change in [draft, renamed, dropped] {
        applied(app, &shared.anna, &change).await;
        let saved = shared.save(photo).await;
        assert_eq!((saved.status, &saved.headers, &saved.body), (StatusCode::OK, &print.headers, &print.body));
    }
    assert_eq!(shared.queued().await, 0, "a name makes no file anew");
    let told = format!("{:?} {}", print.headers, String::from_utf8_lossy(&print.body));
    assert!(!told.contains("Secret"));

    choose(2, "Secret draft").await;
    assert_eq!(error(&shared.save(photo).await), not_ready(), "what it showed before does not stand in");
    draw(app, photo).await;
    shared.make(photo).await;
    assert_eq!(size(&shared.save(photo).await), (320, 240));
}

#[tokio::test]
async fn a_corrected_time_and_another_choice_of_the_owner_show_at_once() {
    let shared = Shared::with(TestApp::new(), 1).await;
    let (app, photo) = (&shared.app, shared.photos[0]);
    let taken = async |seconds: i64| {
        app.sql(
            "UPDATE assets SET captured_local = ?1, captured_nanos = 0, captured_offset = 19800, capture_source = 'gps'",
            [seconds],
        )
        .await;
    };
    let name = |saved: &TestResponse| saved.headers[header::CONTENT_DISPOSITION].to_str().expect("text").to_owned();
    taken(1_700_000_000).await;
    shared.make(photo).await;
    let before = shared.save(photo).await;
    assert_eq!(name(&before), "attachment; filename=\"2023-11-14_22-13-20.jpg\"", "by the clock there");
    assert!(before.body.windows(19).any(|bytes| bytes == b"2023:11:14 22:13:20"));

    taken(1_700_086_400).await;
    assert_eq!(error(&shared.save(photo).await), not_ready(), "the file from before tells another time");
    shared.make(photo).await;
    let after = shared.save(photo).await;
    assert_eq!(name(&after), "attachment; filename=\"2023-11-15_22-13-20.jpg\"");
    assert!(after.body.windows(19).any(|bytes| bytes == b"2023:11:15 22:13:20"));

    let hash = app.query_text("SELECT blob_sha256 FROM resources").await;
    app.sql("UPDATE resources SET original_filename = 'IMG_0001.JPG'", []).await;
    let original = app.state().storage().original_path(hash.parse().expect("a hash"));
    update(app, &shared.anna, shared.album, shared.link, &json!({ "originals": true })).await;
    let given = shared.save(photo).await;
    assert_eq!(given.body, std::fs::read(original).expect("the original"));
    assert_eq!(given.headers[header::ETAG], format!("\"{hash}\""));
    assert_eq!(name(&given), name(&after));
    update(app, &shared.anna, shared.album, shared.link, &json!({ "originals": false })).await;
    assert_eq!(shared.save(photo).await.body, after.body);
}

#[tokio::test]
async fn only_so_many_files_wait_for_the_guests_of_a_link() {
    let shared = Shared::with(TestApp::new(), 9).await;
    let app = &shared.app;
    let (last, first) = shared.photos.split_last().expect("nine");
    for &photo in first {
        assert_eq!(error(&shared.save(photo).await), not_ready());
    }

    let refused = shared.save(*last).await;
    assert_eq!(error(&refused), (StatusCode::TOO_MANY_REQUESTS, "too_many_files".to_owned()));
    assert_eq!(refused.headers[header::RETRY_AFTER], "5");
    assert_eq!(shared.queued().await, 8);
    assert_eq!(error(&shared.save(first[0]).await), not_ready(), "what waits already is not asked for anew");

    let (_, other) = link(app, &shared.anna, shared.album, &json!({ "allowDownloads": true })).await;
    let by_other = request(Method::GET, &shared.uri(*last).replace(&shared.token, &other));
    assert_eq!(error(&app.send(by_other.empty()).await), not_ready(), "another link has its own");
    app.sql("DELETE FROM jobs WHERE id IN (SELECT id FROM jobs LIMIT 2)", []).await;
    shared.make(first[0]).await;
    assert_eq!(shared.save(first[0]).await.status, StatusCode::OK);
}

#[tokio::test]
async fn guests_play_no_more_new_videos_than_they_may_have_made() {
    let shared = Shared::with(TestApp::new(), 8).await;
    let app = &shared.app;
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&shared.anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    applied(app, &shared.anna, &json!({ "type": "addToAlbum", "albumId": shared.album, "assetIds": [video] })).await;
    let play = async || {
        let uri = format!("/api/public/links/{}/assets/{video}/video?codecs=h264", shared.token);
        app.send(request(Method::GET, &uri).empty()).await
    };
    for &photo in &shared.photos {
        shared.save(photo).await;
    }

    assert_eq!(error(&play().await), (StatusCode::TOO_MANY_REQUESTS, "too_many_files".to_owned()));
    let ben = app.sign_up("ben", false).await;
    share(app, &shared.anna, shared.album, &ben, "viewer").await;
    let bens = request(Method::GET, &format!("/api/albums/{}/assets/{video}/video?codecs=", shared.album));
    assert_eq!(app.send(bens.session(&ben).empty()).await.status, StatusCode::ACCEPTED, "a member has no such limit");
    assert_eq!(play().await.status, StatusCode::ACCEPTED, "it is being made anyway");
    run_now(app.state(), Job::BareVideo(BareVideo { asset: video })).await.expect("made");
    assert_eq!(play().await.status, StatusCode::OK);
    assert_eq!(shared.save(video).await.body, play().await.body, "a video is saved as it plays");
}

#[tokio::test]
async fn guests_have_nothing_made_to_save_once_space_runs_low() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let shared = Shared::with(TestApp::with_free_space(Arc::clone(&free)), 2).await;
    let (made, new) = (shared.photos[0], shared.photos[1]);
    shared.make(made).await;
    free.store(10 * GIB, Ordering::SeqCst);

    assert_eq!(shared.save(made).await.status, StatusCode::OK, "what is there stays to be had");
    assert_eq!(error(&shared.save(new).await), full(), "long before the household has to stop");
    assert_eq!(shared.queued().await, 0);
    free.store(1 << 40, Ordering::SeqCst);
    assert_eq!(error(&shared.save(new).await), not_ready());
}

/// Fills the share of what is made for others with a file that was just used. It takes no space, as nothing is written
/// in it.
fn fill(app: &TestApp) -> PathBuf {
    let dir = app.state().derived().bare_dir();
    let huge = dir.join(format!("{}_{}.mp4", Uuid::now_v7(), "a".repeat(64)));
    std::fs::create_dir_all(&dir).expect("directory");
    std::fs::File::create(&huge).and_then(|file| file.set_len(20 * GIB)).expect("a file");
    huge
}

#[tokio::test]
async fn what_guests_have_made_takes_no_more_than_its_share() {
    let shared = Shared::with(TestApp::new(), 2).await;
    let (photo, waiting) = (shared.photos[0], shared.photos[1]);
    assert_eq!(error(&shared.save(waiting).await), not_ready());
    let huge = fill(&shared.app);

    assert_eq!(error(&shared.save(photo).await), full(), "somebody may still be loading the other file");
    assert_eq!(shared.queued().await, 1, "it is not made either");
    assert_eq!(error(&shared.save(waiting).await), not_ready(), "what waits already is not refused");
    shared.make(waiting).await;
    assert_eq!(shared.save(waiting).await.status, StatusCode::OK);
    assert!(huge.exists());

    used(&huge, Duration::from_hours(2));
    assert_eq!(error(&shared.save(photo).await), not_ready());
    shared.make(photo).await;
    assert_eq!(shared.save(photo).await.status, StatusCode::OK);
    assert!(!huge.exists(), "what was not used for longest made room");
}

#[tokio::test]
async fn the_share_of_guests_keeps_nothing_from_a_member() {
    let shared = Shared::with(TestApp::new(), 0).await;
    let app = &shared.app;
    let dir = tempfile::tempdir().expect("temporary directory");
    let video = app.upload(&shared.anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    applied(app, &shared.anna, &json!({ "type": "addToAlbum", "albumId": shared.album, "assetIds": [video] })).await;
    let ben = app.sign_up("ben", false).await;
    share(app, &shared.anna, shared.album, &ben, "viewer").await;
    let play = |root: &str| request(Method::GET, &format!("{root}/assets/{video}/video?codecs=h264"));
    let guests = || play(&format!("/api/public/links/{}", shared.token));
    let bens = || play(&format!("/api/albums/{}", shared.album)).session(&ben);
    let queued = "SELECT count(*) FROM jobs WHERE kind = 'bare_video'";
    let huge = fill(app);

    assert_eq!(error(&app.send(guests().empty()).await), full());
    assert_eq!(error(&shared.save(video).await), full());
    assert_eq!(app.query_i64(queued, []).await, 0);

    assert_eq!(app.send(bens().empty()).await.status, StatusCode::ACCEPTED);
    assert_eq!(app.query_i64(queued, []).await, 1);
    assert_eq!(app.send(guests().empty()).await.status, StatusCode::ACCEPTED, "it is being made anyway");
    run_now(app.state(), Job::BareVideo(BareVideo { asset: video })).await.expect("made");
    assert_eq!(app.send(bens().empty()).await.status, StatusCode::OK);
    assert!(huge.exists(), "somebody may still be loading it");
}

#[tokio::test]
async fn a_photo_that_cannot_be_drawn_is_unavailable_and_not_replaced_by_the_original() {
    let shared = Shared::with(TestApp::new(), 1).await;
    let photo = shared.photos[0];
    shared.save(photo).await;
    shared.app.sql("UPDATE jobs SET state = 'failed' WHERE kind = 'bare_photo'", []).await;
    for _ in 0..2 {
        assert_eq!(error(&shared.save(photo).await), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()));
    }
}

#[tokio::test]
async fn what_is_no_longer_shown_does_not_come_although_it_was_being_made() {
    let shared = Shared::with(TestApp::new(), 2).await;
    let (app, anna) = (&shared.app, &shared.anna);
    let (removed, deleted) = (shared.photos[0], shared.photos[1]);
    for photo in [removed, deleted] {
        assert_eq!(error(&shared.save(photo).await), not_ready());
    }
    applied(app, anna, &json!({ "type": "removeFromAlbum", "albumId": shared.album, "assetIds": [removed] })).await;
    applied(app, anna, &json!({ "type": "trash", "assetIds": [deleted] })).await;
    for photo in [removed, deleted] {
        shared.make(photo).await;
        assert_eq!(error(&shared.save(photo).await), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }
    assert_eq!(shared.files().len(), 2);

    applied(app, anna, &json!({ "type": "deletePermanently", "assetIds": [deleted] })).await;
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert_eq!(shared.files().len(), 1, "nothing is left of the one that was deleted for good");
    shared.make(deleted).await;
    assert_eq!(shared.files().len(), 1, "a job that was still queued finds nothing to do");

    let revoke = request(Method::DELETE, &format!("/api/albums/{}/links/{}", shared.album, shared.link));
    assert_eq!(app.send(revoke.session(anna).empty()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(error(&shared.save(removed).await), (StatusCode::NOT_FOUND, "link_not_found".to_owned()));
}

#[tokio::test]
async fn names_tell_of_no_photo_that_the_link_does_not_show() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let second = 1_700_000_000;
    let mut assets = Vec::new();
    for (taken, nanos, kind) in [
        (Some(second), Some(300), "image"),
        (Some(second), Some(100), "image"),
        (Some(second), Some(200), "image"),
        (Some(second), Some(400), "video"),
        (Some(second + 1), Some(0), "image"),
        (None, None, "image"),
        (None, None, "video"),
    ] {
        let id = asset(&app, &anna).await;
        app.sql(
            "UPDATE assets SET captured_local = ?1, captured_nanos = ?2, capture_source = iif(?1 IS NULL, NULL, 'gps'), \
             captured_offset = iif(?1 IS NULL, NULL, 19800), kind = ?3 WHERE id = ?4",
            (taken, nanos, kind, id.to_string()),
        )
        .await;
        assets.push(id);
    }
    // The first of that second is not in the album.
    let shown: Vec<_> = assets.iter().copied().filter(|&id| id != assets[1]).collect();
    let id = album(&app, &anna, &shown).await;
    let (_, token) = link(&app, &anna, id, &json!({ "allowDownloads": true })).await;
    let hash = Token::parse(&token).expect("a token").hash();
    let named = async |live: Live, assets: Vec<Uuid>| {
        app.store()
            .read(move |conn| {
                let names = assets.iter().map(|&asset| db::album_links::download_name(conn, &live, asset));
                Ok::<_, Error>(names.collect::<Result<Vec<_>, _>>()?)
            })
            .await
            .expect("names")
    };
    let live = app.store().read(move |conn| Ok::<_, Error>(db::album_links::find_live(conn, hash, db::now())?)).await;
    let live = live.expect("read").expect("a link");

    let name = |name: &str| Some(name.to_owned());
    assert_eq!(
        named(live.clone(), assets.clone()).await,
        [
            name("2023-11-14_22-13-20_2"),
            None,
            name("2023-11-14_22-13-20"),
            name("2023-11-14_22-13-20_3"),
            name("2023-11-14_22-13-21"),
            name("photo"),
            name("video_2"),
        ]
    );
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [assets[2]] })).await;
    assert_eq!(named(live, vec![assets[0]]).await, [name("2023-11-14_22-13-20")]);
}
