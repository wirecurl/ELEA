//! The H.264 transcode of the video an asset plays, for clients that cannot play the original.

use uuid::Uuid;

use super::{JobError, trash};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let Some(source) = state.store().read(move |conn| Ok::<_, Error>(db::assets::video_source(conn, asset)?)).await?
    else {
        // One that is gone may hold a transcode of an attempt that failed.
        if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
            state.jobs_queued();
        }
        return Ok(());
    };
    let destination = state.derived().transcode_path(asset, source.sha256);
    // The same work queued again while it ran, or a transcode kept from before, finds the file made.
    if tokio::fs::try_exists(&destination).await? {
        return Ok(());
    }
    let original = state.storage().original_path(source.sha256);
    let probe = state.probes().get(state.media(), source.sha256, &original, source.clip).await?;
    tokio::fs::create_dir_all(state.derived().asset_dir(asset)).await?;
    state.media().transcode(&original, source.clip, &probe, &destination).await?;
    state.derived().remove_other_transcodes(asset, &destination).await?;
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderValue, Method, StatusCode, header};
    use uuid::Uuid;

    use super::run;
    use crate::jobs::trash::remove_files;
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, fixtures, request};

    async fn video_asset(app: &TestApp, session: &Session) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(session, "video", &fixtures::video(dir.path(), "a.mp4")).await
    }

    #[tokio::test]
    async fn transcodes_to_h264_in_mp4_and_drops_older_transcodes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let older = app.state().derived().transcode_path(asset, Sha256::of(b"an earlier edit"));
        std::fs::create_dir_all(older.parent().expect("parent")).expect("directory");
        std::fs::write(&older, b"old").expect("older transcode");

        run(app.state(), asset).await.expect("transcode");

        let sha256: Sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("hash");
        let path = app.state().derived().transcode_path(asset, sha256);
        let probe = app.state().media().probe(&path, None).await.expect("probe");
        assert_eq!((probe.video_codec, probe.container), (elea_media::VideoCodec::H264, elea_media::Container::Mp4));
        assert!(!older.exists());
        let response = app
            .send(request(Method::GET, &format!("/api/assets/{asset}/video?codecs=vp9")).session(&anna).empty())
            .await;
        assert_eq!(
            (response.status, &response.headers[header::CONTENT_TYPE]),
            (StatusCode::OK, &HeaderValue::from_static("video/mp4"))
        );
        assert_eq!(response.body, std::fs::read(&path).expect("transcode"));
    }

    #[tokio::test]
    async fn a_transcode_made_before_is_kept() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let sha256: Sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("hash");
        let path = app.state().derived().transcode_path(asset, sha256);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"made before").expect("transcode");

        run(app.state(), asset).await.expect("transcode");

        assert_eq!(std::fs::read(&path).expect("transcode"), b"made before");
    }

    #[tokio::test]
    async fn transcodes_the_motion_video_of_a_live_photo() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let asset = app.live_photo(&token).await;

        run(app.state(), asset).await.expect("transcode");

        let sha256: Sha256 = app
            .query_text("SELECT blob_sha256 FROM resources WHERE role = 'paired_video'")
            .await
            .parse()
            .expect("hash");
        let probe = app.state().media().probe(&app.state().derived().transcode_path(asset, sha256), None).await;
        assert_eq!(probe.expect("transcode").video_codec, elea_media::VideoCodec::H264);
    }

    #[tokio::test]
    async fn transcodes_the_clip_inside_a_motion_photo() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let (path, _) = fixtures::motion_photo(dir.path(), "a.jpg", 0);
        let asset = app.upload(&anna, "photo", &path).await;

        run(app.state(), asset).await.expect("transcode");

        let response = app
            .send(request(Method::GET, &format!("/api/assets/{asset}/video?codecs=vp9")).session(&anna).empty())
            .await;
        assert_eq!(response.status, StatusCode::OK);
        let played = dir.path().join("played.mp4");
        std::fs::write(&played, &response.body).expect("played");
        let probe = app.state().media().probe(&played, None).await.expect("a video");
        assert_eq!((probe.width, probe.height), (320, 240));
        assert_eq!(probe.duration.expect("a duration").as_secs(), 2);
    }

    #[tokio::test]
    async fn a_transcode_left_by_a_failed_attempt_goes_once_the_asset_is_gone() {
        let app = TestApp::new();
        let asset = Uuid::now_v7();
        let transcode = app.state().derived().transcode_path(asset, Sha256::of(b"video"));
        std::fs::create_dir_all(app.state().derived().asset_dir(asset)).expect("directory");
        std::fs::write(&transcode, b"half an mp4").expect("transcode");

        run(app.state(), asset).await.expect("nothing to transcode");
        remove_files(app.state()).await.expect("remove");

        assert!(!app.state().derived().asset_dir(asset).exists());
    }

    #[tokio::test]
    async fn photos_and_gone_assets_have_nothing_to_transcode() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let photo = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;

        for asset in [photo, Uuid::now_v7()] {
            run(app.state(), asset).await.expect("nothing to do");
            assert!(!app.state().derived().asset_dir(asset).exists());
        }
    }
}
