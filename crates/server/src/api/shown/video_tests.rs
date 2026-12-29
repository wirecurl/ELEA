//! How a video plays for somebody who sees it through an album: what is made for it, how urgent that is, and that
//! nothing else ever stands in for it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use axum::http::{Method, StatusCode, header};
use serde_json::json;
use uuid::Uuid;

use crate::api::album_links::tests::{album, link};
use crate::api::album_members::tests::share;
use crate::api::commands::edit_tests::{applied, set, turned};
use crate::api::commands::trim_tests::{GREEN, cut, trim, video};
use crate::jobs::{BareVideo, Job, Transcode, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

const ALL_CODECS: &str = "codecs=h264,hevc,vp9,av1,aac,mp3,opus";

/// Anna shares an album with Ben and by a link.
struct Shared {
    app: TestApp,
    anna: Session,
    ben: Session,
    link: String,
    album: String,
}

impl Shared {
    async fn on(app: TestApp, assets: impl AsyncFnOnce(&TestApp, &Session) -> Vec<Uuid>) -> Self {
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        let assets = assets(&app, &anna).await;
        let id = album(&app, &anna, &assets).await;
        share(&app, &anna, id, &ben, "viewer").await;
        let (_, token) = link(&app, &anna, id, &json!({ "allowDownloads": true })).await;
        app.sql("UPDATE albums SET allow_downloads = 0", []).await;
        let (link, album) = (format!("/api/public/links/{token}/assets"), format!("/api/albums/{id}/assets"));
        Self { app, anna, ben, link, album }
    }

    async fn guest(&self, what: &str) -> TestResponse {
        self.app.send(request(Method::GET, &format!("{}/{what}", self.link)).empty()).await
    }

    async fn member(&self, session: &Session, what: &str) -> TestResponse {
        self.app.send(request(Method::GET, &format!("{}/{what}", self.album)).session(session).empty()).await
    }

    async fn queued(&self) -> i64 {
        self.app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'bare_video'", []).await
    }

    fn bare_files(&self) -> usize {
        std::fs::read_dir(self.app.state().derived().bare_dir()).map_or(0, Iterator::count)
    }
}

async fn light(app: &TestApp, session: &Session) -> Vec<Uuid> {
    vec![video(app, session, 0).await]
}

async fn heavy(app: &TestApp, session: &Session) -> Vec<Uuid> {
    let dir = tempfile::tempdir().expect("temporary directory");
    vec![app.upload(session, "video", &fixtures::heavy_video(dir.path(), "a.mp4")).await]
}

async fn asset(app: &TestApp) -> Uuid {
    app.query_text("SELECT id FROM assets").await.parse().expect("an id")
}

async fn make(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::BareVideo(BareVideo { asset })).await.expect("made");
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

#[tokio::test]
async fn nothing_a_guest_asks_for_goes_before_the_household_and_a_member_moves_it_up() {
    let shared = Shared::on(TestApp::new(), async |app, anna| {
        let dir = tempfile::tempdir().expect("temporary directory");
        let light = app.upload(anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
        let heavy = app.upload(anna, "video", &fixtures::heavy_video(dir.path(), "b.mp4")).await;
        let (trimmed, whole) = (video(app, anna, 1).await, video(app, anna, 2).await);
        applied(app, anna, &trim(trimmed, GREEN)).await;
        cut(app, trimmed).await;
        applied(app, anna, &trim(whole, GREEN)).await;
        let edited = app.upload(anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        applied(app, anna, &set(edited, &turned(1))).await;
        let plain = app.upload(anna, "photo", &fixtures::picture(dir.path(), "b.jpg", 1)).await;
        vec![light, heavy, trimmed, whole, edited, plain]
    })
    .await;
    let app = &shared.app;
    let assets = app.query_text("SELECT group_concat(id) FROM assets").await;
    // As if all of it were lost and had to be made for whoever asks first.
    app.sql("DELETE FROM jobs", []).await;
    let files = ["thumbnail", "preview", "original", "video?codecs=", "video?codecs=h264,aac&quality=light"];
    let kinds = "SELECT group_concat(kind) FROM (SELECT DISTINCT kind FROM jobs ORDER BY kind)";
    let most_urgent = "SELECT min(priority) FROM jobs";
    let least_urgent = "SELECT max(priority) FROM jobs";

    for asset in assets.split(',') {
        for file in files {
            shared.guest(&format!("{asset}/{file}")).await;
        }
    }
    assert_eq!(app.query_text(kinds).await, "bare_photo,bare_video,cut_video,derive,draw_edit,transcode");
    app.sql("UPDATE album_links SET originals = 1", []).await;
    for asset in assets.split(',') {
        shared.guest(&format!("{asset}/original")).await;
    }
    assert_eq!(app.query_text(kinds).await, "bare_photo,bare_video,copy_part,cut_video,derive,draw_edit,transcode");
    app.sql("DELETE FROM jobs WHERE kind = 'bare_photo'", []).await;
    assert_eq!((app.query_i64(most_urgent, []).await, app.query_i64(least_urgent, []).await), (5, 5));

    app.sql("UPDATE albums SET allow_downloads = 1", []).await;
    let downloads = async |allowed: bool| app.sql("UPDATE albums SET allow_downloads = ?1", [allowed]).await;
    for asset in assets.split(',') {
        for file in files {
            downloads(file == "original").await;
            shared.member(&shared.ben, &format!("{asset}/{file}")).await;
        }
    }
    assert_eq!((app.query_i64(most_urgent, []).await, app.query_i64(least_urgent, []).await), (0, 0));

    for asset in assets.split(',') {
        shared.guest(&format!("{asset}/{}", files[3])).await;
    }
    assert_eq!(app.query_i64(least_urgent, []).await, 0, "a guest does not put it back");
}

#[tokio::test]
async fn a_video_is_made_once_and_stays_for_as_long_as_it_is_played() {
    let shared = Shared::on(TestApp::new(), light).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    let uri = format!("{asset}/video?{ALL_CODECS}");

    for _ in 0..2 {
        let waits = shared.guest(&uri).await;
        assert_eq!(
            (waits.status, &waits.headers[header::RETRY_AFTER]),
            (StatusCode::ACCEPTED, &"1".parse().expect("1"))
        );
        assert!(waits.body.is_empty());
    }
    assert_eq!(shared.queued().await, 1);
    app.sql("DELETE FROM jobs", []).await;
    make(app, asset).await;

    let first = shared.guest(&uri).await;
    assert_eq!(first.status, StatusCode::OK);
    let bens = shared.member(&shared.ben, &format!("{asset}/video?codecs=&quality=light")).await;
    assert_eq!(bens.body, first.body, "a member plays the same file");
    let hash = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("a hash");
    let path = app.state().derived().bare_path(asset, hash);
    let (minute, day) = (60, 24 * 3600);
    let used = |ago: u64| {
        let file = std::fs::File::options().write(true).open(&path).expect("the file");
        file.set_modified(SystemTime::now() - Duration::from_secs(ago)).expect("a time");
    };
    let unused = || path.metadata().expect("there").modified().expect("a time").elapsed().expect("ago").as_secs();
    for (ago, left) in [(5 * minute, 5), (30 * minute, 0), (6 * day, 0)] {
        used(ago);
        let again = shared.guest(&uri).await;
        assert_eq!(again.body, first.body);
        assert_eq!(again.headers[header::ETAG], first.headers[header::ETAG], "the same to whoever plays it");
        assert_eq!(unused() / minute, left, "{ago} seconds after its last use");
    }
    let known = first.headers[header::ETAG].to_str().expect("text");
    let known = request(Method::GET, &format!("{}/{uri}", shared.link)).header(header::IF_NONE_MATCH, known);
    assert_eq!(app.send(known.empty()).await.status, StatusCode::NOT_MODIFIED);

    used(8 * day);
    run_now(app.state(), Job::Prune).await.expect("pruned");
    assert_eq!(shared.bare_files(), 0);
    assert_eq!(shared.guest(&uri).await.status, StatusCode::ACCEPTED, "it is made again");
}

#[tokio::test]
async fn a_light_version_made_anew_needs_no_other_file() {
    let shared = Shared::on(TestApp::new(), heavy).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    let uri = format!("{asset}/video?{ALL_CODECS}");

    assert_eq!(shared.guest(&uri).await.status, StatusCode::ACCEPTED, "never the original, which the client decodes");
    run_now(app.state(), Job::Transcode(Transcode { asset })).await.expect("made");

    let played = shared.guest(&uri).await;
    assert_eq!(played.status, StatusCode::OK);
    let annas = request(Method::GET, &format!("/api/assets/{asset}/video?codecs=&quality=light")).session(&shared.anna);
    assert_eq!(app.send(annas.empty()).await.body, played.body);
    assert_eq!((shared.queued().await, shared.bare_files()), (0, 0));
}

#[tokio::test]
async fn whoever_may_have_the_original_plays_it() {
    let shared = Shared::on(TestApp::new(), heavy).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    let uri = format!("{asset}/video?{ALL_CODECS}");
    let hash = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("a hash");
    let original = std::fs::read(app.state().storage().original_path(hash)).expect("the original");

    let annas = shared.member(&shared.anna, &uri).await;
    assert_eq!(annas.body, original, "her own, whatever the album allows");
    assert_eq!(shared.member(&shared.ben, &uri).await.status, StatusCode::ACCEPTED);
    app.sql("UPDATE albums SET allow_downloads = 1", []).await;
    let bens = shared.member(&shared.ben, &uri).await;
    assert_eq!(bens.body, original);
    assert_eq!(bens.headers["elea-has-light-version"], "?1");
    assert_eq!(shared.guest(&uri).await.status, StatusCode::ACCEPTED, "a link that allows it plays the same as others");
}

#[tokio::test]
async fn without_room_a_guest_is_told_and_never_gets_the_original_instead() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let shared = Shared::on(TestApp::with_free_space(Arc::clone(&free)), light).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    free.store(4 << 30, Ordering::SeqCst);

    for query in ["codecs=", ALL_CODECS, "codecs=h264,aac&quality=light", "codecs=h264,aac&whole=true"] {
        let refused = error(&shared.guest(&format!("{asset}/video?{query}")).await);
        assert_eq!(refused, (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()), "{query}");
    }
    run_now(app.state(), Job::BareVideo(BareVideo { asset })).await.expect_err("no room");
    assert_eq!((shared.queued().await, shared.bare_files()), (1, 0), "it waits for room");

    free.store(1 << 40, Ordering::SeqCst);
    make(app, asset).await;
    assert_eq!(shared.guest(&format!("{asset}/video?codecs=")).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_video_that_cannot_be_made_is_unavailable_and_not_replaced_by_the_original() {
    let shared = Shared::on(TestApp::new(), light).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    let uri = format!("{asset}/video?{ALL_CODECS}");
    assert_eq!(shared.guest(&uri).await.status, StatusCode::ACCEPTED);
    app.sql("UPDATE jobs SET state = 'failed' WHERE kind = 'bare_video'", []).await;

    for query in [ALL_CODECS, "codecs=&quality=light"] {
        for response in [shared.guest(&format!("{asset}/video?{query}")).await, shared.member(&shared.ben, &uri).await]
        {
            assert_eq!(error(&response), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()), "{query}");
        }
    }
}

#[tokio::test]
async fn nothing_is_left_of_it_once_the_video_is_deleted_for_good() {
    let shared = Shared::on(TestApp::new(), light).await;
    let (app, asset) = (&shared.app, asset(&shared.app).await);
    make(app, asset).await;
    assert_eq!(shared.bare_files(), 1);

    applied(app, &shared.anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
    assert_eq!(error(&shared.guest(&format!("{asset}/video?codecs=")).await).1, "asset_not_found");
    applied(app, &shared.anna, &json!({ "type": "deletePermanently", "assetIds": [asset] })).await;
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert_eq!(shared.bare_files(), 0);
    make(app, asset).await;
    assert_eq!(shared.bare_files(), 0, "a job that was still queued finds nothing to do");
}
