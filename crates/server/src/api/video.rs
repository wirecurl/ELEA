//! Video playback: the original when the client decodes it, else a transcode made on first request. An asset plays
//! the video it shows, or the motion video of a Live Photo, which may lie inside the photo's own file.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_media::{AudioCodec, Playback, VideoCodec};
use elea_protocol::ErrorBody;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::{media_type, serve};
use super::clip;
use crate::auth::Auth;
use crate::db;
use crate::db::jobs::Status;
use crate::error::Error;
use crate::extract::Path;
use crate::jobs::{self, Job, Priority, Transcode};
use crate::state::AppState;

/// How long a client waits before it asks again for a transcode being made.
const RETRY_AFTER_SECONDS: &str = "5";

#[utoipa::path(
    get,
    operation_id = "asset_video",
    path = "/api/assets/{id}/video",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The asset"),
        ("codecs" = String, Query, description = "The codecs the client decodes, comma-separated, from `h264`, `hevc`, `vp9`, `av1`, `aac`, `mp3` and `opus`; may be empty"),
    ),
    responses(
        (status = OK, description = "The video the asset shows, or the motion video of a Live Photo: the original, when it is MP4 or QuickTime and the client decodes its codecs, else an H.264 and AAC transcode in MP4. `Range` and conditional requests are supported", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = NOT_MODIFIED, description = "The video is the one the client has"),
        (status = ACCEPTED, description = "The transcode is being made; ask again after `Retry-After` seconds. The body is empty"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `video_not_found` when the asset shows a photo without motion; `rendition_unavailable` when the video cannot be read or transcoded", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server for the transcode, which is made once there is", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
pub(super) async fn video(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    play(&state, asset, request, move |conn| {
        if db::assets::is_visible(conn, auth.user, asset)? { Ok(()) } else { Err(Error::not_found("asset_not_found")) }
    })
    .await
}

/// Plays the video of an asset unless `check` refuses.
pub(super) async fn play(
    state: &AppState,
    asset: Uuid,
    request: Request,
    check: impl FnOnce(&Connection) -> Result<(), Error> + Send + 'static,
) -> Result<Response, Error> {
    let playback = playback(request.uri().query())?;
    let source = state
        .store()
        .read(move |conn| {
            check(conn)?;
            db::assets::video_source(conn, asset)?.ok_or_else(|| Error::not_found("video_not_found"))
        })
        .await?;
    let original = state.storage().original_path(source.sha256);
    let probe = state.probes().get(state.media(), source.sha256, &original, source.clip).await.map_err(unreadable)?;
    if !elea_media::needs_transcode(&probe, &playback) {
        let (response, mime_type) = match source.clip {
            Some(clip) => (clip::serve(&original, source.sha256, clip, request.headers()).await, Some("video/mp4")),
            None => (serve(&original, request).await, source.mime_type.as_deref()),
        };
        let Some(mut response) = response else {
            return Err(Error::internal(format!("the original {} is missing", source.sha256)));
        };
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, media_type(mime_type));
        headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
        return Ok(revalidated(response));
    }
    let transcode = state.derived().transcode_path(asset, source.sha256);
    if let Some(response) = serve(&transcode, request).await {
        return Ok(revalidated(response));
    }
    // Status and queueing share one write transaction: a job that finished in between has left its file, so two
    // requests never queue the same transcode twice.
    let job = Job::Transcode(Transcode { asset });
    let queued = state
        .store()
        .write(move |tx| {
            let status = jobs::status(tx, &job)?;
            match status {
                Status::Failed => return Err(Error::not_found("rendition_unavailable")),
                Status::Queued { .. } if jobs::waits_behind(status, Priority::Upload) => {
                    jobs::raise(tx, &job, Priority::Upload)?;
                }
                Status::Queued { .. } | Status::Running => {}
                Status::Absent => {
                    if transcode.try_exists().map_err(Error::internal)? {
                        return Ok(false);
                    }
                    jobs::enqueue(tx, &job, Priority::Upload)?;
                    return Ok(true);
                }
            }
            Ok(false)
        })
        .await?;
    if queued {
        state.jobs_queued();
    }
    if !state.space().fits_derived(0).await {
        // It stays queued, but nobody should wait for it.
        return Err(Error::InsufficientStorage);
    }
    Ok((
        StatusCode::ACCEPTED,
        [(header::RETRY_AFTER, RETRY_AFTER_SECONDS), (header::CACHE_CONTROL, "no-store")],
        Body::empty(),
    )
        .into_response())
}

/// The URL serves whatever the asset shows now, so clients revalidate.
fn revalidated(mut response: Response) -> Response {
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    response
}

/// Reads the only query parameter, `codecs`: a query rather than a header, because `<video src>` sends no headers.
fn playback(query: Option<&str>) -> Result<Playback, Error> {
    let mut codecs = None;
    for pair in query.unwrap_or_default().split('&').filter(|pair| !pair.is_empty()) {
        match pair.split_once('=') {
            Some(("codecs", value)) if codecs.is_none() => codecs = Some(value),
            _ => return Err(Error::invalid_request("the query takes codecs, once, and nothing else")),
        }
    }
    let codecs = codecs.ok_or_else(|| Error::invalid_request("codecs must list the codecs the client decodes"))?;
    let mut playback = Playback::default();
    for name in codecs.replace("%2C", ",").replace("%2c", ",").split(',').filter(|name| !name.is_empty()) {
        match name {
            "h264" => playback.video.push(VideoCodec::H264),
            "hevc" => playback.video.push(VideoCodec::Hevc),
            "vp9" => playback.video.push(VideoCodec::Vp9),
            "av1" => playback.video.push(VideoCodec::Av1),
            "aac" => playback.audio.push(AudioCodec::Aac),
            "mp3" => playback.audio.push(AudioCodec::Mp3),
            "opus" => playback.audio.push(AudioCodec::Opus),
            _ => return Err(Error::invalid_request("codecs are h264, hevc, vp9, av1, aac, mp3 and opus")),
        }
    }
    Ok(playback)
}

/// A video ffprobe cannot read is unavailable; a missing tool or file is the server's fault.
fn unreadable(error: elea_media::Error) -> Error {
    match error {
        elea_media::Error::Failed { .. }
        | elea_media::Error::Output { .. }
        | elea_media::Error::Unreadable { .. }
        | elea_media::Error::Unsupported { .. }
        | elea_media::Error::NoVideoStream => Error::not_found("rendition_unavailable"),
        elea_media::Error::ToolMissing { .. }
        | elea_media::Error::Spawn { .. }
        | elea_media::Error::Timeout { .. }
        | elea_media::Error::NotAFile { .. }
        | elea_media::Error::UnsafePath { .. }
        | elea_media::Error::UnknownLook(_)
        | elea_media::Error::Io(_) => Error::internal(error),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode, header};
    use elea_media::{AudioCodec, VideoCodec};
    use uuid::Uuid;

    use super::playback;
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    /// Uploads the test video, 2 s of H.264 in MP4 without sound, and returns its asset.
    async fn video_asset(app: &TestApp, session: &Session) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(session, "video", &fixtures::video(dir.path(), "a.mp4")).await
    }

    async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
        app.send(request(Method::GET, uri).session(session).empty()).await
    }

    fn error(response: &TestResponse) -> (StatusCode, String) {
        (response.status, response.error())
    }

    #[test]
    fn reads_the_codecs_a_client_decodes() {
        let parsed = playback(Some("codecs=h264,hevc%2Cvp9%2cav1,aac,mp3,opus,")).expect("codecs");
        assert_eq!(parsed.video, [VideoCodec::H264, VideoCodec::Hevc, VideoCodec::Vp9, VideoCodec::Av1]);
        assert_eq!(parsed.audio, [AudioCodec::Aac, AudioCodec::Mp3, AudioCodec::Opus]);
        assert_eq!(playback(Some("codecs=")).expect("none"), elea_media::Playback::default());
        for query in [
            None,
            Some(""),
            Some("codecs=h265"),
            Some("codecs=H264"),
            Some("codecs=h264&codecs=aac"),
            Some("codecs=h264&x=1"),
            Some("codecs"),
        ] {
            assert!(playback(query).is_err(), "{query:?}");
        }
    }

    #[tokio::test]
    async fn plays_the_original_when_the_client_decodes_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let uri = format!("/api/assets/{asset}/video?codecs=h264,aac");

        let whole = get(&app, &anna, &uri).await;
        let part = app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=0-9").empty()).await;

        assert_eq!(whole.status, StatusCode::OK);
        let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await;
        let original =
            std::fs::read(app.state().storage().original_path(sha256.parse().expect("hash"))).expect("original");
        assert_eq!(whole.body, original);
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(whole.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &original[..10]));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 0);
    }

    #[tokio::test]
    async fn a_live_photo_plays_its_motion_video() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let asset = app.live_photo(&token).await;
        let sha256: Sha256 = app
            .query_text("SELECT blob_sha256 FROM resources WHERE role = 'paired_video'")
            .await
            .parse()
            .expect("hash");
        let motion = std::fs::read(app.state().storage().original_path(sha256)).expect("motion video");

        let original = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;
        let queued = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=vp9")).await;
        let path = app.state().derived().transcode_path(asset, sha256);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"transcoded").expect("transcode");
        let transcode = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=vp9")).await;

        assert_eq!((original.status, &original.body[..]), (StatusCode::OK, &motion[..]));
        assert_eq!(queued.status, StatusCode::ACCEPTED);
        assert_eq!((transcode.status, &transcode.body[..]), (StatusCode::OK, &b"transcoded"[..]));
    }

    #[tokio::test]
    async fn a_live_photo_plays_the_edit_of_its_motion_video() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let asset = app.live_photo(&token).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = fixtures::video(dir.path(), "edit.mp4");
        fixtures::tag(&path, &["-Comment=edited"]);
        app.upload_from_app(&token, "fullSizePairedVideo", "L1/001", &path).await;

        let played = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;

        assert_eq!((played.status, &played.body[..]), (StatusCode::OK, &std::fs::read(&path).expect("edit")[..]));
    }

    #[tokio::test]
    async fn a_motion_photo_plays_the_clip_inside_its_file() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, offset) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let clip = std::fs::read(&path).expect("photo")[offset..].to_vec();
        let asset = app.upload(&anna, "photo", &path).await;
        let uri = format!("/api/assets/{asset}/video?codecs=h264");
        let ask = |headers: &[(header::HeaderName, &str)]| {
            let get = request(Method::GET, &uri).session(&anna);
            app.send(headers.iter().fold(get, |get, (name, value)| get.header(name.clone(), value)).empty())
        };

        let whole = ask(&[]).await;
        assert_eq!((whole.status, &whole.body[..]), (StatusCode::OK, &clip[..]));
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CONTENT_LENGTH], clip.len().to_string());
        assert_eq!(whole.headers[header::ACCEPT_RANGES], "bytes");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(whole.headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!(whole.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");

        let size = clip.len();
        for (range, first, last) in [
            ("bytes=0-".to_owned(), 0, size - 1),
            ("bytes=4-7".to_owned(), 4, 7),
            ("bytes=-9".to_owned(), size - 9, size - 1),
            (format!("bytes=100-{}", size + 100), 100, size - 1),
        ] {
            let part = ask(&[(header::RANGE, &range)]).await;
            assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &clip[first..=last]), "{range}");
            assert_eq!(part.headers[header::CONTENT_RANGE], format!("bytes {first}-{last}/{size}"));
            assert_eq!(part.headers[header::CONTENT_LENGTH], (last - first + 1).to_string());
        }
        for range in [format!("bytes={size}-"), "bytes=7-4".to_owned(), "bytes=0-1,3-4".to_owned(), "x".to_owned()] {
            let refused = ask(&[(header::RANGE, &range)]).await;
            assert_eq!((refused.status, refused.body.len()), (StatusCode::RANGE_NOT_SATISFIABLE, 0), "{range}");
            assert_eq!(refused.headers[header::CONTENT_RANGE], format!("bytes */{size}"));
        }

        let etag = whole.headers[header::ETAG].to_str().expect("an ETag").to_owned();
        let same = ask(&[(header::IF_NONE_MATCH, &format!("\"x\", W/{etag}"))]).await;
        assert_eq!((same.status, same.body.len()), (StatusCode::NOT_MODIFIED, 0));
        assert_eq!(ask(&[(header::IF_NONE_MATCH, "\"x\"")]).await.status, StatusCode::OK);
        let part = ask(&[(header::RANGE, "bytes=0-1"), (header::IF_RANGE, &etag)]).await;
        assert_eq!((part.status, part.body.len()), (StatusCode::PARTIAL_CONTENT, 2));
        let other = ask(&[(header::RANGE, "bytes=0-1"), (header::IF_RANGE, "\"x\"")]).await;
        assert_eq!((other.status, other.body.len()), (StatusCode::OK, size));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 0);
        assert_eq!(ask(&[]).await.status, StatusCode::OK);
        let codecs = format!("/api/assets/{asset}/video?codecs=vp9");
        assert_eq!(get(&app, &anna, &codecs).await.status, StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn only_the_photo_an_asset_shows_gives_it_motion() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, _) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let asset = app.upload_from_app(&token, "photo", "L1/001", &path).await;
        let live = async || {
            let detail = get(&app, &anna, &format!("/api/assets/{asset}")).await.json()["livePhoto"].clone();
            let synced = get(&app, &anna, "/api/sync").await.json()["assets"][0]["livePhoto"].clone();
            let plays = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await.status;
            assert_eq!(detail, synced);
            assert_eq!(detail == true, plays == StatusCode::OK);
            detail == true
        };
        assert!(live().await);

        let edit = fixtures::picture(dir.path(), "edit.jpg", 40);
        app.upload_from_app(&token, "fullSizePhoto", "L1/001", &edit).await;
        assert!(!live().await, "the edit lost the clip");

        let (edit, _) = fixtures::motion_photo(dir.path(), "moving.jpg", 80);
        app.upload_from_app(&token, "fullSizePhoto", "L1/001", &edit).await;
        assert!(live().await, "a newer edit kept it");
    }

    #[tokio::test]
    async fn a_photo_that_lies_about_its_clip_has_no_motion() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, offset) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let photo = std::fs::read(&path).expect("photo");
        for (index, bytes) in [&photo[..offset], &photo[..photo.len() - 1], &photo[..offset + 100]].iter().enumerate() {
            let path = dir.path().join(format!("{index}.jpg"));
            std::fs::write(&path, bytes).expect("photo");
            let asset = app.upload(&anna, "photo", &path).await;

            let detail = get(&app, &anna, &format!("/api/assets/{asset}")).await.json();
            let played = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;

            assert_eq!(detail["livePhoto"], false, "{index}");
            assert_eq!(error(&played), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));
        }
    }

    #[tokio::test]
    async fn a_missing_transcode_is_queued_once_and_answered_with_accepted() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;

        for codecs in ["vp9,opus", ""] {
            let response = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs={codecs}")).await;
            assert_eq!(response.status, StatusCode::ACCEPTED);
            assert_eq!(response.headers[header::RETRY_AFTER], "5");
            assert_eq!(response.headers[header::CACHE_CONTROL], "no-store");
            assert!(response.body.is_empty());
        }

        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode' AND priority = 0", []).await, 1);
    }

    #[tokio::test]
    async fn serves_a_transcode_with_ranges_once_it_exists() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await;
        let path = app.state().derived().transcode_path(asset, sha256.parse().expect("hash"));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"transcoded").expect("transcode");
        let uri = format!("/api/assets/{asset}/video?codecs=vp9");

        let whole = get(&app, &anna, &uri).await;
        let part = app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=5-").empty()).await;

        assert_eq!((whole.status, &whole.body[..]), (StatusCode::OK, &b"transcoded"[..]));
        assert_eq!(whole.headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(whole.headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &b"coded"[..]));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 0);
    }

    #[tokio::test]
    async fn a_transcode_that_failed_for_good_is_unavailable() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, attempts, run_after, created_at, updated_at) \
             VALUES ('j', 'transcode', ?1, 0, 'failed', 5, 0, 0, 0)",
            [format!(r#"{{"asset":"{asset}"}}"#)],
        )
        .await;

        let response = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=vp9")).await;

        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 1);
    }

    #[tokio::test]
    async fn only_a_visible_video_asset_plays() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let asset = video_asset(&app, &anna).await;
        let image = crate::api::assets::tests::asset(&app, &anna).await;

        let foreign = get(&app, &ben, &format!("/api/assets/{asset}/video?codecs=h264")).await;
        let unknown = get(&app, &anna, &format!("/api/assets/{}/video?codecs=h264", Uuid::now_v7())).await;
        let picture = get(&app, &anna, &format!("/api/assets/{image}/video?codecs=h264")).await;
        let malformed = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=theora")).await;
        let anonymous = app.send(request(Method::GET, &format!("/api/assets/{asset}/video?codecs=h264")).empty()).await;

        assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        assert_eq!(error(&unknown), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        assert_eq!(error(&picture), (StatusCode::NOT_FOUND, "video_not_found".to_owned()));
        assert_eq!(error(&malformed), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 0);
    }

    #[tokio::test]
    async fn a_video_ffprobe_cannot_read_is_unavailable() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let sha256 = app.query_text("SELECT blob_sha256 FROM resources").await;
        std::fs::write(app.state().storage().original_path(sha256.parse().expect("hash")), b"not a video")
            .expect("damaged");

        let response = get(&app, &anna, &format!("/api/assets/{asset}/video?codecs=h264")).await;

        assert_eq!(error(&response), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()));
    }
}
