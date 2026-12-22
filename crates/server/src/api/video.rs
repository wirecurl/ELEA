//! Video playback: the original when the client decodes it, else a transcode made on first request. An asset plays
//! the video it shows, or the motion video of a Live Photo.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_media::{AudioCodec, Playback, VideoCodec};
use elea_protocol::ErrorBody;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::{media_type, serve};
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
        (status = ACCEPTED, description = "The transcode is being made; ask again after `Retry-After` seconds. The body is empty"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `video_not_found` when the asset shows a photo that is no Live Photo; `rendition_unavailable` when the video cannot be read or transcoded", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
pub(super) async fn video(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    play(&state, asset, request, move |conn| db::assets::is_visible(conn, auth.user, asset)).await
}

/// Plays the video of an asset the requester may see by `visible`.
pub(super) async fn play(
    state: &AppState,
    asset: Uuid,
    request: Request,
    visible: impl FnOnce(&Connection) -> rusqlite::Result<bool> + Send + 'static,
) -> Result<Response, Error> {
    let playback = playback(request.uri().query())?;
    let source = state
        .store()
        .read(move |conn| {
            if !visible(conn)? {
                return Err(Error::not_found("asset_not_found"));
            }
            db::assets::video_source(conn, asset)?.ok_or_else(|| Error::not_found("video_not_found"))
        })
        .await?;
    let original = state.storage().original_path(source.sha256);
    let probe = state.probes().get(state.media(), source.sha256, &original).await.map_err(unreadable)?;
    if !elea_media::needs_transcode(&probe, &playback) {
        let Some(mut response) = serve(&original, request).await else {
            return Err(Error::internal(format!("the original {} is missing", source.sha256)));
        };
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_TYPE, media_type(source.mime_type.as_deref()));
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
