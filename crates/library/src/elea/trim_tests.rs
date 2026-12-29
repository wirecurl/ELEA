//! Trimming videos, against a real server and against one that answers as told.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use elea_protocol::{AlbumMemberRole, Command, TrimAction, VideoTrim, VideoTrimChange};
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::Client;
use super::server_tests::{ASSET, DEVICE, key_of, one_user, signed_in, walk};
use super::testing::{MemorySecrets, PASSWORD, TestServer, User, eventually, open, paths, wait_for, wait_until};
use crate::trims::export_part;
use crate::{
    Error, ErrorKind, Event, ExportControl, ImageSize, Library, Scope, TrimStatus, Trimming, VideoExtent, export,
};

const PART: VideoTrim = VideoTrim { start_ms: 1_000, end_ms: 3_000 };

fn status(library: &Library, key: i64) -> Option<TrimStatus> {
    library.trimming(key).expect("trimming").part.map(|(_, status)| status)
}

fn wait_for_part(library: &Library, events: &Receiver<Event>, key: i64) {
    wait_until(events, || matches!(status(library, key), Some(TrimStatus::Ready { .. })));
}

/// How many bytes a player gets, and what the server made of them.
fn play(server: &TestServer, library: &Library, key: i64, extent: VideoExtent) -> Vec<u8> {
    let url = library.video_url(key, false, extent).expect("url");
    server.runtime.block_on(async {
        let response = reqwest::get(url).await.expect("the proxy answers");
        assert_eq!(response.status().as_u16(), 200);
        response.bytes().await.expect("the video").to_vec()
    })
}

#[test]
fn plays_and_saves_the_part_alone_and_gives_all_of_it_back() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let id = server.upload_clip(&anna, 4);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, id);
    let target = tempfile::tempdir().expect("temp dir");
    wait_until(&events, || library.trims_videos() && library.trimming(key).expect("trimming").whole_ms.is_some());
    server.wait_for_picture(&anna, id);
    let picture = || library.picture_of(key, ImageSize::Regular).expect("picture").image;
    let of_all = picture();

    let done = library.trim(key, PART).expect("trim");
    assert_eq!(done.count, 1);
    // Asked for before the server has heard of it, it is the part still.
    let part = library.export_original(key, target.path(), &ExportControl::default()).expect("saved");
    assert_eq!(part, target.path().join("CLIP-trimmed.mp4"));

    wait_for_part(&library, &events, key);
    let extent = library.video_extent(key).expect("extent");
    assert_eq!((extent.part, extent.made.is_some(), extent.is_whole), (Some(PART), true, false));
    let (played, whole) = (play(&server, &library, key, extent), play(&server, &library, key, VideoExtent::whole()));
    assert_eq!((&played[4..8], &whole[4..8]), (b"ftyp".as_slice(), b"ftyp".as_slice()));
    assert_ne!(played, whole);
    assert_eq!(library.timeline(&Scope::Library).expect("timeline")[0].duration_ms, 2_000);
    assert_ne!(picture(), of_all, "it is a picture of the part");

    library.undo_trim(&done.undo).expect("undo");
    wait_until(&events, || library.trimming(key).expect("trimming") == whole_of(4_000));
    assert_eq!(picture(), of_all);
    assert_eq!(library.video_extent(key).expect("extent"), VideoExtent::default());
    let original = library.export_original(key, target.path(), &ExportControl::default()).expect("saved");
    assert_eq!(original, target.path().join("CLIP.mp4"));
    assert!(std::fs::metadata(&original).expect("the original").len() > std::fs::metadata(&part).expect("part").len());

    let history = library.trim_history(key).expect("history");
    let entries: Vec<_> = history.iter().map(|entry| (entry.action, entry.trim, entry.undone)).collect();
    assert_eq!(entries, [(TrimAction::Trimmed, Some(PART), true), (TrimAction::Undone, None, false)]);
}

fn whole_of(ms: u64) -> Trimming {
    Trimming { whole_ms: Some(ms), part: None, is_queued: false }
}

#[test]
fn a_part_the_server_cannot_hear_of_is_not_saved() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let id = server.upload_clip(&anna, 4);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, id);
    wait_until(&events, || library.trims_videos() && library.trimming(key).expect("trimming").whole_ms.is_some());
    server.stop();
    library.trim(key, PART).expect("trim");
    let target = tempfile::tempdir().expect("temp dir");
    let refused =
        library.export_original(key, target.path(), &ExportControl::default()).expect_err("nobody has made it");
    assert_eq!(refused.kind(), ErrorKind::Offline);
    assert_eq!(walk(target.path()), Vec::<PathBuf>::new());

    // It is all of it again, and what is there of that offline is nothing.
    assert_eq!(library.untrim(key).expect("untrim").count, 1);
    assert_eq!(library.untrim(key).expect("untrim").count, 0);
    server.restart();
    eventually(|| library.trimming(key).expect("trimming") == whole_of(4_000));
}

/// A server where `ben` shares an album with a trimmed video with `anna`, the admin.
fn sharing() -> (TestServer, User, Uuid) {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let clip = server.upload_clip(&ben, 4);
    server.wait_for_picture(&ben, clip);
    let trim = Command::SetVideoTrim(VideoTrimChange { asset_id: clip, trim: PART });
    assert_eq!(server.command(&ben, trim), 200);
    let album = server.album(&ben, "Lake", &[clip]);
    server.share_album(&ben, album, &anna, AlbumMemberRole::Viewer);
    server.allow_downloads(&ben, album, true);
    (server, anna, album)
}

#[test]
fn others_get_the_part_alone() {
    let (server, anna, album) = sharing();
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 0);
    let scope = Scope::Album(album.to_string());
    wait_until(&events, || !library.albums().expect("albums").is_empty());
    library.open_album(&album.to_string());
    wait_until(&events, || !library.timeline(&scope).expect("album").is_empty());
    let key = library.timeline(&scope).expect("album")[0].key;

    let extent = library.video_extent(key).expect("extent");
    assert_eq!(extent, VideoExtent::default(), "what is asked for is the server's to say");
    let played = play(&server, &library, key, extent);
    assert_eq!(&played[4..8], b"ftyp");
    let target = tempfile::tempdir().expect("temp dir");
    let saved = library.export_original(key, target.path(), &ExportControl::default()).expect("saved");
    assert_eq!(saved.extension().and_then(|extension| extension.to_str()), Some("mp4"));
    let asked = library.video_url(key, false, VideoExtent::whole()).expect("url");
    let answer = server.runtime.block_on(reqwest::get(asked)).expect("the proxy answers");
    assert_eq!(answer.status().as_u16(), 404, "all of it is not theirs to see");
}

fn refusal(code: &str) -> ResponseTemplate {
    ResponseTemplate::new(404).set_body_json(json!({ "error": code, "message": "" }))
}

fn client(server: &MockServer) -> Client {
    Client::new(elea_immich::parse_server_address(&server.uri()).expect("address"), "token").expect("client")
}

#[tokio::test]
async fn waits_until_the_part_is_made() {
    let server = MockServer::start().await;
    let asked = AtomicU32::new(0);
    let answer = move |_: &wiremock::Request| {
        if asked.fetch_add(1, Ordering::SeqCst) == 0 {
            return refusal("not_ready");
        }
        ResponseTemplate::new(200).set_body_raw("part", "video/quicktime")
    };
    Mock::given(path(format!("/api/assets/{ASSET}/trimmed"))).respond_with(answer).mount(&server).await;
    let target = tempfile::tempdir().expect("temp dir");
    let asset = Uuid::parse_str(ASSET).expect("an id");
    let client = client(&server);
    let control = ExportControl::default();
    let export = export_part(&client, asset, "Lake.am.See.MP4", target.path(), &control);
    let saw_it_wait = async {
        while !control.waits() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let (saved, ()) = tokio::join!(export, saw_it_wait);
    let saved = saved.expect("saved").expect("a part");
    assert!(!control.waits());
    assert_eq!(saved, target.path().join("Lake.am.See-trimmed.mov"));
    assert_eq!(std::fs::read(saved).expect("the part"), b"part");
}

#[tokio::test]
async fn an_export_that_may_not_wait_ends_unless_the_part_is_there() {
    let asset = Uuid::parse_str(ASSET).expect("an id");
    let target = tempfile::tempdir().expect("temp dir");
    let control = ExportControl::default();
    control.stop_waiting();
    let made = ResponseTemplate::new(200).set_body_raw("part", "video/mp4");
    for (answer, kind) in [(refusal("not_ready"), Some(ErrorKind::Cancelled)), (made, None)] {
        let server = MockServer::start().await;
        Mock::given(path(format!("/api/assets/{ASSET}/trimmed"))).respond_with(answer).mount(&server).await;
        let saved = export_part(&client(&server), asset, "Lake.mov", target.path(), &control).await;
        assert_eq!(saved.err().map(|error| error.kind()), kind);
    }
    assert_eq!(walk(target.path()), [target.path().join("Lake-trimmed.mp4")]);
}

#[tokio::test]
async fn says_why_there_is_no_part() {
    let asset = Uuid::parse_str(ASSET).expect("an id");
    let target = tempfile::tempdir().expect("temp dir");
    for (answer, kind) in [
        (refusal("not_trimmed"), None),
        (refusal("rendition_unavailable"), Some(ErrorKind::RenditionUnavailable)),
        (refusal("asset_not_found"), Some(ErrorKind::AssetsGone)),
        (ResponseTemplate::new(503), Some(ErrorKind::Offline)),
        (ResponseTemplate::new(200).set_body_string("please sign in"), Some(ErrorKind::Other)),
    ] {
        let server = MockServer::start().await;
        Mock::given(path(format!("/api/assets/{ASSET}/trimmed"))).respond_with(answer).mount(&server).await;
        let saved = export_part(&client(&server), asset, "Lake", target.path(), &ExportControl::default()).await;
        assert_eq!(saved.as_ref().err().map(Error::kind), kind);
        assert_eq!(saved.unwrap_or_default(), None);
    }
    assert_eq!(walk(target.path()), Vec::<PathBuf>::new());
}

#[test]
fn a_cancelled_export_leaves_nothing() {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
    let target = tempfile::tempdir().expect("temp dir");
    let stop = ExportControl::default();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            eventually(|| !walk(target.path()).is_empty());
            stop.stop();
        });
        let endless = std::future::pending();
        let cancelled =
            library.exporting(&stop, export::save(target.path(), "clip.mp4", endless)).expect_err("cancelled");
        assert_eq!(cancelled.kind(), ErrorKind::Cancelled);
    });
    assert_eq!(walk(target.path()), Vec::<PathBuf>::new());
    // One that has yet to begin is stopped as well.
    stop.stop();
    let cancelled = library.exporting(&stop, std::future::pending::<Result<(), Error>>()).expect_err("cancelled");
    assert_eq!(cancelled.kind(), ErrorKind::Cancelled);
}

/// What a player is to get is said in the way a server that trims videos reads it, to the end of the video.
#[test]
fn asks_the_server_for_what_is_to_be_shown() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(async {
        let server = one_user().await;
        for (name, value) in [("trim", "made"), ("whole", "true")] {
            let answer = ResponseTemplate::new(200)
                .insert_header("etag", "\"it\"")
                .insert_header("elea-has-light-version", "?1");
            Mock::given(path(format!("/api/assets/{ASSET}/video")))
                .and(query_param(name, value))
                .respond_with(answer.set_body_string(name))
                .mount(&server)
                .await;
        }
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    assert!(!library.trims_videos(), "an older server");
    assert!(matches!(library.trim(key, PART), Err(Error::Unsupported)));
    assert_eq!(library.video_extent(key).expect("extent"), VideoExtent::default());

    let made = VideoExtent { part: Some(PART), made: Some("made".to_owned()), is_whole: false };
    let cases = [(made, 200), (VideoExtent::whole(), 200), (VideoExtent::default(), 404)];
    for (extent, status) in cases {
        let url = library.video_url(key, false, extent.clone()).expect("url");
        for _ in 0..2 {
            let answer = runtime.block_on(reqwest::get(&url)).expect("the proxy answers");
            assert_eq!(answer.status().as_u16(), status, "{extent:?}");
        }
        assert_eq!(library.stands_in_for_original(&url).expect("an answer"), status == 200, "{extent:?}");
    }
    runtime.shutdown_timeout(Duration::from_secs(1));
}
