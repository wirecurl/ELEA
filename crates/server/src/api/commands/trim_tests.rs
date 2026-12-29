//! Trims of videos through the API, cut with the real media tools.

use std::process::{Command, Stdio};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::applied;
use super::tests::{command, shown};
use crate::api::album_links::tests::{album, link};
use crate::api::album_members::tests::share;
use crate::api::assets::tests::move_to;
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::jobs::{BareVideo, CopyPart, CutVideo, Derive, Job, run_now};
use crate::storage::Sha256;
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

/// The part of [`fixtures::colours`] that is green.
pub(crate) const GREEN: (u64, u64) = (2000, 3900);

/// A video of the user, red, green and blue one after the other, with its pictures made.
pub(crate) async fn video(app: &TestApp, session: &Session, seed: u32) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.upload(session, "video", &fixtures::colours(dir.path(), "a.mp4", seed)).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    asset
}

pub(crate) fn trim(asset: Uuid, (start, end): (u64, u64)) -> Value {
    json!({ "type": "setVideoTrim", "assetId": asset, "trim": { "startMs": start, "endMs": end } })
}

fn reset(assets: &[Uuid]) -> Value {
    json!({ "type": "resetVideoTrim", "assetIds": assets })
}

pub(crate) async fn cut(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::CutVideo(CutVideo { asset })).await.expect("cut");
}

pub(crate) async fn copy(app: &TestApp, asset: Uuid) {
    run_now(app.state(), Job::CopyPart(CopyPart { asset })).await.expect("copied");
}

async fn undo(app: &TestApp, session: &Session, id: Uuid) -> TestResponse {
    command(app, session, &json!({ "type": "undoVideoTrim", "commandId": id })).await
}

async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn not_found(code: &str) -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, code.to_owned())
}

fn colour(pixel: &[u8]) -> &'static str {
    match pixel.iter().map(|level| *level > 90).collect::<Vec<_>>()[..] {
        [true, false, false] => "red",
        [false, true, false] => "green",
        [false, false, true] => "blue",
        _ => "other",
    }
}

/// The colours a video goes through, those an edit list hides included.
pub(crate) fn colours(video: &[u8]) -> Vec<&'static str> {
    let mut file = tempfile::NamedTempFile::new().expect("temporary file");
    std::io::Write::write_all(&mut file, video).expect("the video");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-ignore_editlist", "1", "-f", "mp4", "-i"])
        .arg(file.path())
        .args(["-vf", "scale=1:1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
        .stdin(Stdio::null())
        .output()
        .expect("ffmpeg");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let mut colours: Vec<_> = output.stdout.chunks(3).map(colour).collect();
    colours.dedup();
    colours
}

fn picture(response: &TestResponse) -> &'static str {
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let picture = image::load_from_memory(&response.body).expect("a picture").into_rgb8();
    colour(&picture.get_pixel(picture.width() / 2, picture.height() / 2).0)
}

fn played(response: &TestResponse) -> Vec<&'static str> {
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    colours(&response.body)
}

const ALL: [&str; 3] = ["red", "green", "blue"];

async fn play(app: &TestApp, session: &Session, asset: Uuid, query: &str) -> TestResponse {
    get(app, session, &format!("/api/assets/{asset}/video?codecs=h264,aac{query}")).await
}

async fn queued(app: &TestApp, kind: &'static str) -> i64 {
    app.query_i64("SELECT count(*) FROM jobs WHERE kind = ?1 AND state = 'queued'", [kind]).await
}

/// What sync says of the asset.
async fn synced(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let page = get(app, session, "/api/sync").await.json();
    let assets = page["assets"].as_array().expect("assets");
    assets.iter().find(|found| found["id"] == json!(asset)).expect("the asset").clone()
}

#[tokio::test]
async fn a_trim_shows_its_part_everywhere_and_a_reset_the_whole_video_at_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    let before = shown(&app, &anna, asset).await;
    let original = play(&app, &anna, asset, "").await.body;
    assert_eq!((&before["trim"], &before["durationMs"]), (&Value::Null, &json!(6000)));

    applied(&app, &anna, &trim(asset, GREEN)).await;

    let pending = json!({
        "startMs": 2000, "endMs": 3900, "state": "pending", "renderingId": null, "downloadDelayMs": null,
    });
    let month = "/api/timeline?scope=all&month=2024-06";
    for said in [
        shown(&app, &anna, asset).await,
        synced(&app, &anna, asset).await,
        get(&app, &anna, month).await.json()[0].clone(),
    ] {
        assert_eq!(said["durationMs"], 1900, "it is as long as its part right away: {said}");
        if said.get("trim").is_some() {
            assert_eq!(said["trim"], pending);
        }
    }
    assert_eq!(play(&app, &anna, asset, "").await.body, original, "to play the part of it until that is made");
    assert_eq!(error(&get(&app, &anna, &format!("/api/assets/{asset}/trimmed")).await), not_found("not_ready"));

    cut(&app, asset).await;

    let ready = shown(&app, &anna, asset).await;
    assert_eq!((&ready["trim"]["state"], &ready["trim"]["downloadDelayMs"]), (&json!("ready"), &json!(0)));
    assert_ne!(ready["thumbhash"], before["thumbhash"]);
    assert_eq!(synced(&app, &anna, asset).await["trim"], ready["trim"]);
    assert_eq!(get(&app, &anna, month).await.json()[0]["thumbhash"], ready["thumbhash"]);
    let id = ready["trim"]["renderingId"].as_str().expect("an id").to_owned();
    assert_eq!(played(&play(&app, &anna, asset, "").await), ["green"]);
    assert_eq!(played(&play(&app, &anna, asset, &format!("&quality=light&trim={id}")).await), ["green"]);
    assert_eq!(play(&app, &anna, asset, "&whole=true").await.body, original, "to trim it anew");
    for size in ["thumbnail", "preview"] {
        assert_eq!(picture(&get(&app, &anna, &format!("/api/assets/{asset}/{size}")).await), "green", "{size}");
    }

    // Another trim is of the whole video, not of the part before.
    applied(&app, &anna, &trim(asset, (4100, 6000))).await;
    let stale = play(&app, &anna, asset, &format!("&trim={id}")).await;
    assert_eq!(error(&stale), not_found("video_not_found"), "an address never shows another part");
    cut(&app, asset).await;
    assert_eq!(played(&play(&app, &anna, asset, "").await), ["blue"]);
    let files = std::fs::read_dir(app.state().derived().asset_dir(asset)).expect("files");
    let trimmed = files.filter(|file| file.as_ref().expect("a file").file_name().to_string_lossy().contains(&id));
    assert_eq!(trimmed.count(), 0, "what was made of the part before is gone");

    applied(&app, &anna, &reset(&[asset])).await;

    let after = shown(&app, &anna, asset).await;
    let same = ["trim", "durationMs", "thumbhash"];
    assert_eq!(same.map(|field| &after[field]), same.map(|field| &before[field]));
    assert_eq!(play(&app, &anna, asset, "").await.body, original);
    assert_eq!(picture(&get(&app, &anna, &format!("/api/assets/{asset}/thumbnail")).await), "red");
    cut(&app, asset).await;
    let left = std::fs::read_dir(app.state().derived().asset_dir(asset)).expect("files").count();
    assert_eq!(left, 2, "the thumbnail and the preview of the whole");
}

#[tokio::test]
async fn a_download_is_the_recording_of_the_part_and_says_only_when_it_was_made() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    let uri = format!("/api/assets/{asset}/trimmed");
    assert_eq!(error(&get(&app, &anna, &uri).await), not_found("not_trimmed"));
    applied(&app, &anna, &trim(asset, (1700, 3900))).await;
    cut(&app, asset).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"]["downloadDelayMs"], 300, "from the next key frame on");

    assert_eq!(error(&get(&app, &anna, &uri).await), not_found("not_ready"));
    assert_eq!(queued(&app, "copy_part").await, 1, "it is made once somebody asks");
    copy(&app, asset).await;

    let saved = get(&app, &anna, &uri).await;
    assert_eq!(played(&saved), ["green"]);
    assert_eq!(saved.headers[header::CONTENT_TYPE], "video/mp4");
    let name = saved.headers[header::CONTENT_DISPOSITION].to_str().expect("text");
    assert!(name.contains("-trimmed.mp4"), "{name}");
    let text = String::from_utf8_lossy(&saved.body).into_owned();
    assert!(!text.contains("+46.2") && !text.contains("Secret"), "neither the place nor the camera");
    let part = request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=0-9").empty();
    assert_eq!(app.send(part).await.body, saved.body[..10]);

    let time = json!({ "type": "setCaptureTime", "assetIds": [asset], "local": "2023-01-02T03:04:05.000000000" });
    applied(&app, &anna, &time).await;
    app.sql("UPDATE assets SET captured_offset = 19800", []).await;
    assert_eq!(get(&app, &anna, &uri).await.error(), "not_ready", "a file with another time");
    copy(&app, asset).await;
    let text = String::from_utf8_lossy(&get(&app, &anna, &uri).await.body).into_owned();
    assert!(text.contains("2023-01-02T03:04:05"));
    assert!(!["+05:30", "+0530"].iter().any(|offset| text.contains(offset)), "not in which part of the world");
}

#[tokio::test]
async fn guests_and_members_of_an_album_never_get_what_a_trim_took_away() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let asset = video(&app, &anna, 0).await;
    let album = album(&app, &anna, &[asset]).await;
    let (_, link) = link(&app, &anna, album, &json!({ "allowDownloads": true })).await;
    share(&app, &anna, album, &ben, "viewer").await;
    app.sql("UPDATE albums SET allow_downloads = 1", []).await;
    let roots = [format!("/api/public/links/{link}/assets"), format!("/api/albums/{album}/assets")];
    let visit = async |root: &str, what: &str| get(&app, &ben, &format!("{root}{what}")).await;
    let files = ["thumbnail", "preview", "original", "video?codecs=h264,aac", "video?codecs="]
        .map(|file| format!("/{asset}/{file}"));
    let listed = async |root: &str| {
        let page = visit(root, "").await.json();
        if page.get("items").is_some() {
            page["items"][0]["asset"]["picture"].clone()
        } else {
            page["assets"][0].clone()
        }
    };
    assert_eq!(visit(&roots[0], &files[3]).await.status, StatusCode::ACCEPTED, "a guest gets another file than Ben");
    run_now(app.state(), Job::BareVideo(BareVideo { asset })).await.expect("made");
    for root in &roots {
        assert_eq!(played(&visit(root, &files[2]).await), ALL);
        assert_eq!(played(&visit(root, &files[3]).await), ALL);
    }
    let closed = async |when: &str| {
        for root in &roots {
            let listed = listed(root).await;
            assert_eq!((&listed["durationMs"], &listed["thumbhash"]), (&json!(1900), &Value::Null), "{when}: {root}");
            for file in &files {
                for query in ["&whole=true", "&v=1", ""] {
                    let video = file.contains("video");
                    let response = visit(root, &format!("{file}{}", if video { query } else { "" })).await;
                    let is_closed = match response.status {
                        StatusCode::ACCEPTED => video && response.body.is_empty(),
                        StatusCode::NOT_FOUND => {
                            ["not_ready", "rendition_unavailable", "video_not_found"].contains(&&*response.error())
                        }
                        _ => false,
                    };
                    assert!(is_closed, "{when}: {root}{file}{query}: {:?}", response.body);
                }
            }
        }
    };

    applied(&app, &anna, &trim(asset, GREEN)).await;
    closed("before it is made").await;
    app.sql("UPDATE trims SET state = 'failed'", []).await;
    app.sql("UPDATE jobs SET state = 'failed' WHERE kind = 'cut_video'", []).await;
    closed("after it failed").await;

    cut(&app, asset).await;
    copy(&app, asset).await;

    let names = ["2024-06-05_12-00-00".to_owned(), asset.to_string()];
    for (root, name) in roots.iter().zip(names) {
        let listed = listed(root).await;
        assert_ne!(listed["thumbhash"], Value::Null);
        assert_eq!(listed.get("trim"), None, "nobody is told that there was more");
        for file in &files[..2] {
            assert_eq!(picture(&visit(root, file).await), "green", "{root}{file}");
            assert_eq!(picture(&visit(root, &format!("{file}?unedited=true")).await), "green");
        }
        for file in &files[2..] {
            assert_eq!(played(&visit(root, file).await), ["green"], "{root}{file}");
        }
        assert_eq!(visit(root, &format!("{}&whole=true", files[3])).await.error(), "video_not_found");
        let saved = visit(root, &files[2]).await;
        let name = format!("attachment; filename=\"{name}.mp4\"");
        assert_eq!(
            (&saved.headers[header::CONTENT_DISPOSITION], &saved.headers[header::CONTENT_TYPE]),
            (&name.parse().expect("a header"), &"video/mp4".parse().expect("a header"),)
        );
    }

    applied(&app, &anna, &trim(asset, (4000, 5900))).await;
    closed("not the part from before").await;
    applied(&app, &anna, &reset(&[asset])).await;
    assert_eq!(played(&visit(&roots[0], &files[3]).await), ALL);
}

#[tokio::test]
async fn what_makes_no_sense_or_is_no_video_is_refused() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (_, token) = app.device("anna").await;
    let asset = video(&app, &anna, 0).await;
    let refused = async |session: &Session, change: &Value| error(&command(&app, session, change).await);
    for (start, end) in [(0, 999), (3000, 3000), (4000, 3000), (0, 6001), (7000, 9000), (0, u64::MAX)] {
        let code = refused(&anna, &trim(asset, (start, end))).await;
        assert_eq!(code, (StatusCode::BAD_REQUEST, "invalid_trim".to_owned()), "{start} to {end}");
    }
    let negative = json!({ "type": "setVideoTrim", "assetId": asset, "trim": { "startMs": -1, "endMs": 3000 } });
    assert_eq!(refused(&anna, &negative).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(refused(&ben, &trim(asset, GREEN)).await, not_found("assets_not_found"));
    assert_eq!(refused(&anna, &trim(Uuid::now_v7(), GREEN)).await, not_found("assets_not_found"));

    let live = app.live_photo(&token).await;
    let response = command(&app, &anna, &trim(live, (0, 1000))).await;
    assert_eq!(error(&response), (StatusCode::CONFLICT, "not_a_video".to_owned()));
    assert_eq!(response.json()["assetIds"], json!([live]));

    applied(&app, &anna, &trim(asset, (0, 6000))).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"], Value::Null, "all of it is no trim");
    assert_eq!(queued(&app, "cut_video").await, 0);

    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
    assert_eq!(refused(&anna, &trim(asset, GREEN)).await, (StatusCode::CONFLICT, "asset_trashed".to_owned()));
}

/// The history of a video as action, author, start and whether it was undone.
async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Value> {
    let told = get(app, session, &format!("/api/assets/{asset}/trims")).await.json();
    let entries = told["entries"].as_array().expect("entries").iter();
    let brief =
        |entry: &Value| json!([entry["action"], entry["author"]["name"], entry["trim"]["startMs"], entry["undone"]]);
    entries.map(brief).collect()
}

#[tokio::test]
async fn everything_done_to_a_video_is_undone_step_by_step_and_stays_in_its_history() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let asset = video(&app, &anna, 0).await;
    let first = applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    let made = shown(&app, &anna, asset).await["trim"].clone();
    let second = applied(&app, &anna, &trim(asset, (4000, 6000))).await;
    let third = applied(&app, &anna, &reset(&[asset])).await;
    applied(&app, &anna, &reset(&[asset])).await;
    let start = async || shown(&app, &anna, asset).await["trim"]["startMs"].clone();

    assert_eq!(error(&undo(&app, &ben, third).await), not_found("video_trim_not_found"));
    assert_eq!(undo(&app, &anna, third).await.status, StatusCode::OK);
    assert_eq!(start().await, 4000);
    assert_eq!(undo(&app, &anna, second).await.status, StatusCode::OK);
    assert_eq!(start().await, 2000);
    cut(&app, asset).await;
    assert_eq!(played(&play(&app, &anna, asset, "").await), ["green"]);
    let again = shown(&app, &anna, asset).await["trim"].clone();
    assert_eq!((&again["startMs"], &again["state"]), (&made["startMs"], &json!("ready")));
    assert_eq!(undo(&app, &anna, first).await.status, StatusCode::OK);
    assert_eq!(start().await, Value::Null);
    assert_eq!(error(&undo(&app, &anna, first).await), not_found("video_trim_not_found"), "only once");
    assert_eq!(error(&undo(&app, &anna, Uuid::now_v7()).await), not_found("video_trim_not_found"));

    assert_eq!(
        history(&app, &anna, asset).await,
        [
            json!(["trimmed", "anna", 2000, true]),
            json!(["trimmed", "anna", 4000, true]),
            json!(["reset", "anna", null, true]),
            json!(["undone", "anna", 4000, false]),
            json!(["undone", "anna", 2000, false]),
            json!(["undone", "anna", null, false]),
        ]
    );
    assert_eq!(get(&app, &ben, &format!("/api/assets/{asset}/trims")).await.error(), "asset_not_found");
}

#[tokio::test]
async fn a_trim_undone_in_time_shows_the_part_before_without_making_it_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    let made = shown(&app, &anna, asset).await["trim"].clone();
    let late = applied(&app, &anna, &trim(asset, (4000, 6000))).await;
    undo(&app, &anna, late).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"], made);
}

#[tokio::test]
async fn a_video_that_cannot_be_cut_says_so_and_can_be_tried_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    let sha256: Sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("a hash");
    let path = app.state().storage().original_path(sha256);
    let (whole, light) = (std::fs::read(&path).expect("original"), app.state().derived().transcode_path(asset, sha256));
    assert!(!light.exists());
    std::fs::rename(&path, path.with_extension("away")).expect("moved");
    std::fs::write(&path, b"no video").expect("damaged");

    run_now(app.state(), Job::CutVideo(CutVideo { asset })).await.expect_err("nothing to cut");

    let failed = shown(&app, &anna, asset).await;
    assert_eq!((&failed["trim"]["state"], &failed["durationMs"]), (&json!("failed"), &json!(1900)));
    std::fs::write(&path, &whole).expect("repaired");
    assert_eq!(play(&app, &anna, asset, "").await.body, whole, "its owner still gets the whole");

    app.sql("DELETE FROM jobs", []).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"]["state"], "pending");
    assert_eq!(queued(&app, "cut_video").await, 1);
    cut(&app, asset).await;
    assert_eq!(played(&play(&app, &anna, asset, "").await), ["green"]);
}

#[tokio::test]
async fn lost_videos_are_made_again_when_somebody_asks_for_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    copy(&app, asset).await;
    let trimmed = format!("/api/assets/{asset}/trimmed");
    assert_eq!(get(&app, &anna, &trimmed).await.status, StatusCode::OK);
    app.sql("DELETE FROM jobs", []).await;
    std::fs::remove_dir_all(app.state().derived().asset_dir(asset)).expect("lost");
    std::fs::remove_dir_all(app.state().derived().trimmed_dir()).expect("lost");

    assert_eq!(play(&app, &anna, asset, "").await.status, StatusCode::ACCEPTED);
    let thumbnail = format!("/api/assets/{asset}/thumbnail");
    assert_eq!(get(&app, &anna, &thumbnail).await.error(), "not_ready");
    assert_eq!(get(&app, &anna, &trimmed).await.error(), "not_ready");
    assert_eq!((queued(&app, "cut_video").await, queued(&app, "copy_part").await), (1, 1));
    cut(&app, asset).await;
    copy(&app, asset).await;

    assert_eq!(played(&play(&app, &anna, asset, "").await), ["green"]);
    assert_eq!(picture(&get(&app, &anna, &thumbnail).await), "green");
    assert_eq!(played(&get(&app, &anna, &trimmed).await), ["green"]);
}

#[tokio::test]
async fn a_part_that_cannot_be_copied_after_all_is_saved_as_it_plays() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    // Too little is left from the next key frame on.
    applied(&app, &anna, &trim(asset, (2300, 3500))).await;
    cut(&app, asset).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"]["downloadDelayMs"], Value::Null);
    copy(&app, asset).await;
    let trimmed = format!("/api/assets/{asset}/trimmed");
    assert_eq!(played(&get(&app, &anna, &trimmed).await), ["green"]);

    applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    // As if the copy had been possible when it was looked at.
    app.sql("UPDATE trims SET start_ms = 2300, end_ms = 3500, rendered_start_ms = 2300, rendered_end_ms = 3500", [])
        .await;
    copy(&app, asset).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"]["downloadDelayMs"], Value::Null);
    assert_eq!(played(&get(&app, &anna, &trimmed).await), ["green"]);
}

#[tokio::test]
async fn a_merge_takes_over_the_trim_of_a_video_as_long_as_the_kept_one() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let merge = async |kept: Uuid, other: Uuid| {
        let group = group(&app, "similar", &[kept, other]).await;
        let merge =
            json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
        applied(&app, &anna, &merge).await;
    };
    let mut videos = Vec::new();
    for seed in 0..6 {
        videos.push(video(&app, &anna, seed).await);
    }
    let [kept, other, own, theirs, longer, short] = videos[..] else { panic!("six videos") };
    for (asset, part) in [(other, GREEN), (own, (4000, 6000)), (theirs, GREEN), (short, GREEN)] {
        applied(&app, &anna, &trim(asset, part)).await;
    }
    app.sql("UPDATE assets SET duration_ms = 7000 WHERE id = ?1", [longer.to_string()]).await;
    app.sql("DELETE FROM jobs", []).await;
    for (kept, other) in [(kept, other), (own, theirs), (longer, short)] {
        merge(kept, other).await;
    }

    let start = async |asset: Uuid| shown(&app, &anna, asset).await["trim"]["startMs"].clone();
    assert_eq!(start(kept).await, 2000);
    assert_eq!(start(own).await, 4000, "the kept video's own trim stays");
    assert_eq!(start(longer).await, Value::Null, "in one of another length the times mean something else");
    assert_eq!(queued(&app, "cut_video").await, 1);
    cut(&app, kept).await;
    assert_eq!(played(&play(&app, &anna, kept, "").await), ["green"]);
    let told = [json!(["trimmed", "anna", 2000, false]), json!(["takenOver", "anna", 2000, false])];
    assert_eq!(history(&app, &anna, kept).await, told);
}

#[tokio::test]
async fn copies_are_cut_from_their_own_file_and_trimmed_apart() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = video(&app, &anna, 0).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    move_to(&app, &anna, &[asset], "shared").await;
    assert_eq!(played(&play(&app, &ben, asset, "").await), ["green"], "it moves with the video");

    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);

    let copies = get(&app, &ben, "/api/sync").await.json()["assets"].clone();
    let own = copies[0]["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()).expect("a copy");
    assert_ne!(own, asset);
    assert_eq!((&copies[0]["trim"]["startMs"], &copies[0]["trim"]["state"]), (&json!(2000), &json!("pending")));
    app.sql("DELETE FROM jobs", []).await;
    run_now(app.state(), Job::Derive(Derive { asset: own })).await.expect("derived");
    assert_eq!(queued(&app, "cut_video").await, 1);
    cut(&app, own).await;
    assert_eq!(played(&play(&app, &ben, own, "").await), ["green"]);
    assert_eq!(history(&app, &ben, own).await, [json!(["trimmed", "anna", 2000, false])]);
    applied(&app, &ben, &reset(&[own])).await;
    assert_eq!(shown(&app, &anna, asset).await["trim"]["state"], "ready");
}

#[tokio::test]
async fn nothing_is_left_of_a_trimmed_video_that_is_deleted_for_good() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = video(&app, &anna, 0).await;
    let step = applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    copy(&app, asset).await;
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
    let trashed = undo(&app, &anna, step).await;
    assert_eq!(trashed.status, StatusCode::OK, "an undo reaches the trash");
    cut(&app, asset).await;
    assert_eq!(std::fs::read_dir(app.state().derived().trimmed_dir()).expect("copies").count(), 0);
    applied(&app, &anna, &json!({ "type": "restore", "assetIds": [asset] })).await;
    applied(&app, &anna, &trim(asset, GREEN)).await;
    cut(&app, asset).await;
    copy(&app, asset).await;

    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [asset] })).await;
    for sql in ["SELECT count(*) FROM trims", "SELECT count(*) FROM trim_history"] {
        assert_eq!(app.query_i64(sql, []).await, 0);
    }
    run_now(app.state(), Job::RemoveFiles).await.expect("removed");
    assert_eq!(std::fs::read_dir(app.state().derived().trimmed_dir()).expect("copies").count(), 0);
    assert!(!app.state().derived().asset_dir(asset).exists());
    assert_eq!(undo(&app, &anna, step).await.status, StatusCode::OK, "done before");
}
