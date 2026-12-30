//! The light version of the video an asset plays, which starts at once on every client, and the search for videos that
//! have none yet.

use std::time::Duration;

use uuid::Uuid;

use super::{Job, JobError, Postponed, Priority, Transcode, make_of_original, trash};
use crate::db;
use crate::db::jobs::Status;
use crate::error::Error;
use crate::state::AppState;

/// How often a transcode that runs looks at the free space.
const RECHECK: Duration = Duration::from_secs(5);
/// How many videos the search looks at before it writes down which of them lack a light version.
const BATCH: usize = 200;

pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let Some(source) = state.store().read(move |conn| Ok::<_, Error>(db::assets::video_source(conn, asset)?)).await?
    else {
        // One that is gone may hold a transcode of an attempt that failed.
        if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
            state.jobs_queued();
        }
        return Ok(());
    };
    // The same work queued again while it ran, or a transcode kept from before, finds the file made.
    if state.derived().is_light_settled(asset, source.sha256).await? {
        return Ok(());
    }
    let original = state.storage().original_path(source.sha256);
    let probe = state.probes().get(state.media(), source.sha256, &original, source.clip).await?;
    let settled = if probe.is_light() {
        let mark = state.derived().light_original_path(asset, source.sha256);
        tokio::fs::create_dir_all(state.derived().asset_dir(asset)).await?;
        tokio::fs::write(&mark, []).await?;
        mark
    } else {
        // A transcode is rarely larger than its original.
        if !state.space().fits_derived(tokio::fs::metadata(&original).await?.len()).await {
            return Err(Postponed.into());
        }
        let destination = state.derived().transcode_path(asset, source.sha256);
        tokio::fs::create_dir_all(state.derived().asset_dir(asset)).await?;
        make_of_original(state, &destination, async |file| {
            tokio::select! {
                done = state.media().transcode(&original, source.clip, &probe, file) => Ok(done.map(|()| true)?),
                // Dropping the transcode ends ffmpeg and removes what it wrote.
                () = space_runs_short(state) => Err(Postponed.into()),
            }
        })
        .await?;
        destination
    };
    state.derived().remove_other_transcodes(asset, &settled).await?;
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

/// Queues the light versions that are missing: of videos that were there before the server made any, or whose derived
/// files are gone. One that failed for good is left to who opens it.
pub(super) async fn find(state: &AppState) -> Result<(), JobError> {
    let assets = state.store().read(|conn| Ok::<_, Error>(db::assets::all_that_play(conn)?)).await?;
    for batch in assets.chunks(BATCH) {
        let batch = batch.to_vec();
        let sources = state
            .store()
            .read(move |conn| {
                let source = |asset| Ok::<_, Error>(db::assets::video_source(conn, asset)?.map(|video| (asset, video)));
                batch.into_iter().filter_map(|asset| source(asset).transpose()).collect::<Result<Vec<_>, _>>()
            })
            .await?;
        let mut missing = Vec::new();
        for (asset, source) in sources {
            if !state.derived().is_light_settled(asset, source.sha256).await? {
                missing.push(Job::Transcode(Transcode { asset }));
            }
        }
        state
            .store()
            .write(move |tx| {
                for job in &missing {
                    if super::status(tx, job)? == Status::Absent {
                        super::enqueue(tx, job, Priority::Idle)?;
                    }
                }
                Ok::<_, Error>(())
            })
            .await?;
    }
    state.jobs_queued();
    Ok(())
}

/// Completes when others filled the disk while a long transcode runs.
pub(super) async fn space_runs_short(state: &AppState) {
    while state.space().fits_derived(0).await {
        tokio::time::sleep(RECHECK).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use axum::http::{HeaderValue, Method, StatusCode, header};
    use tokio::sync::oneshot;
    use uuid::Uuid;

    use super::{Postponed, find, run};
    use crate::jobs::trash::remove_files;
    use crate::jobs::{Job, Priority, Transcode, enqueue, enqueue_derived};
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, fixtures, request};

    async fn video_asset(app: &TestApp, session: &Session) -> Uuid {
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(session, "video", &fixtures::heavy_video(dir.path(), "a.mp4")).await
    }

    fn job(asset: Uuid) -> Job {
        Job::Transcode(Transcode { asset })
    }

    async fn sha256(app: &TestApp) -> Sha256 {
        app.query_text("SELECT blob_sha256 FROM resources WHERE kind = 'video'").await.parse().expect("hash")
    }

    /// The transcodes that wait, urgent first, with their priorities.
    async fn queued(app: &TestApp) -> Vec<(Uuid, i64)> {
        let rows = app
            .query_text(
                "SELECT coalesce(json_group_array(json_array(payload ->> 'asset', priority)), '[]') FROM ( \
                 SELECT payload, priority FROM jobs WHERE kind = 'transcode' AND state = 'queued' \
                 ORDER BY priority, run_after, id)",
            )
            .await;
        serde_json::from_str(&rows).expect("rows")
    }

    #[tokio::test]
    async fn transcodes_to_h264_in_mp4_and_drops_older_transcodes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        let derived = app.state().derived();
        let older = derived.transcode_path(asset, Sha256::of(b"an earlier edit"));
        // As a release made it that bounded nothing.
        let first = derived.first_transcode_path(asset, sha256(&app).await);
        std::fs::create_dir_all(derived.asset_dir(asset)).expect("directory");
        for path in [&older, &first] {
            std::fs::write(path, b"old").expect("older transcode");
        }

        run(app.state(), asset).await.expect("transcode");

        let path = app.state().derived().transcode_path(asset, sha256(&app).await);
        let probe = app.state().media().probe(&path, None).await.expect("probe");
        assert_eq!((probe.video_codec, probe.container), (elea_media::VideoCodec::H264, elea_media::Container::Mp4));
        assert!(!older.exists() && !first.exists());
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
        let path = app.state().derived().transcode_path(asset, sha256(&app).await);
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
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = app.live_photo_with(&token, &fixtures::heavy_video(dir.path(), "a.mov")).await;

        run(app.state(), asset).await.expect("transcode");

        let path = app.state().derived().transcode_path(asset, sha256(&app).await);
        let probe = app.state().media().probe(&path, None).await;
        assert_eq!(probe.expect("transcode").video_codec, elea_media::VideoCodec::H264);
    }

    #[tokio::test]
    async fn transcodes_the_clip_inside_a_motion_photo() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let clip = fixtures::heavy_video(dir.path(), "clip.mp4");
        let (path, _) = fixtures::motion_photo_with(dir.path(), "a.jpg", 0, &clip);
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
    async fn without_room_a_transcode_waits_and_a_viewer_is_told() {
        let free = Arc::new(AtomicU64::new(1 << 40));
        let app = TestApp::with_free_space(Arc::clone(&free));
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;
        free.store(4 << 30, Ordering::SeqCst);

        let postponed = run(app.state(), asset).await.expect_err("no room");
        let watched = app
            .send(request(Method::GET, &format!("/api/assets/{asset}/video?codecs=vp9")).session(&anna).empty())
            .await;

        assert!(postponed.is::<Postponed>());
        assert!(!app.state().derived().asset_dir(asset).exists());
        assert_eq!(
            (watched.status, watched.error()),
            (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into())
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'transcode'", []).await, 1);
    }

    #[tokio::test]
    async fn a_light_video_is_marked_and_keeps_no_transcode() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let video = fixtures::video(dir.path(), "a.mp4");
        let asset = app.upload(&anna, "video", &video).await;
        let derived = app.state().derived();
        let first = derived.first_transcode_path(asset, sha256(&app).await);
        std::fs::create_dir_all(derived.asset_dir(asset)).expect("directory");
        std::fs::write(&first, b"for a client without H.264").expect("transcode");

        run(app.state(), asset).await.expect("nothing to make");

        assert!(derived.light_original_path(asset, sha256(&app).await).exists());
        assert!(!first.exists() && !derived.transcode_path(asset, sha256(&app).await).exists());
        let uri = format!("/api/assets/{asset}/video?codecs=&quality=light");
        let response = app.send(request(Method::GET, &uri).session(&anna).empty()).await;
        assert_eq!((response.status, &response.body[..]), (StatusCode::OK, &std::fs::read(&video).expect("video")[..]));
    }

    #[tokio::test]
    async fn an_upload_queues_the_light_version_behind_its_pictures_and_before_the_backlog() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        assert_eq!(queued(&app).await, [], "a photo has none");
        let (_, token) = app.device("anna").await;
        let live = app.live_photo(&token).await;
        let video = video_asset(&app, &anna).await;

        assert_eq!(queued(&app).await, [(live, 5), (video, 5)]);
        assert_eq!(app.query_i64("SELECT max(priority) FROM jobs WHERE kind = 'derive'", []).await, 0);
        app.store().write(move |tx| enqueue_derived(tx, video, Priority::Backlog)).await.expect("queued");
        assert_eq!(queued(&app).await, [(live, 5), (video, 5)], "an import does not hold back what waits already");
    }

    #[tokio::test]
    async fn videos_from_before_are_queued_last_newest_first_and_once() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut videos = Vec::new();
        for (name, seconds) in [("a.mp4", "1"), ("b.mp4", "2"), ("c.mp4", "3"), ("d.mp4", "4"), ("e.mp4", "5")] {
            let path = fixtures::heavy_video(dir.path(), name);
            fixtures::tag(&path, &[&format!("-Comment={seconds}")]);
            videos.push(app.upload(&anna, "video", &path).await);
        }
        app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        let [made, failed, trashed, older, newer] = videos[..] else { panic!("five videos") };
        app.sql("DELETE FROM jobs", []).await;
        run(app.state(), made).await.expect("transcode");
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = (SELECT id FROM users) WHERE id = ?1",
            [trashed.to_string()],
        )
        .await;
        app.store().write(move |tx| enqueue(tx, &job(failed), Priority::Idle)).await.expect("queued");
        app.sql("UPDATE jobs SET state = 'failed'", []).await;

        find(app.state()).await.expect("found");
        find(app.state()).await.expect("found again");

        assert_eq!(queued(&app).await, [(newer, 20), (older, 20)]);
    }

    #[tokio::test]
    async fn a_video_replaced_while_its_light_version_is_made_gets_another() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = app.upload_from_app(&token, "video", "V1/001", &fixtures::heavy_video(dir.path(), "a.mov")).await;
        let old = app.state().derived().transcode_path(asset, sha256(&app).await);
        app.sql("DELETE FROM jobs WHERE kind = 'derive'", []).await;
        app.sql("UPDATE jobs SET state = 'running' WHERE kind = 'transcode'", []).await;

        let making = tokio::spawn({
            let state = app.state().clone();
            async move { run(&state, asset).await.map_err(|error| error.to_string()) }
        });
        let edit = fixtures::heavy_video(dir.path(), "edit.mov");
        fixtures::tag(&edit, &["-Comment=edited"]);
        app.upload_from_app(&token, "fullSizeVideo", "V1/001", &edit).await;
        making.await.expect("joined").expect("made");
        assert_eq!(queued(&app).await, [(asset, 5)], "its turn comes after the run for the old file");
        run(app.state(), asset).await.expect("made again");

        let files: Vec<_> = std::fs::read_dir(app.state().derived().asset_dir(asset))
            .expect("directory")
            .map(|entry| entry.expect("file").path())
            .collect();
        assert!(files.len() == 1 && files[0] != old, "only that of the edit is left: {files:?}");
    }

    #[tokio::test]
    async fn a_video_deleted_while_its_light_version_is_made_leaves_nothing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = video_asset(&app, &anna).await;

        let dir = app.state().derived().asset_dir(asset);
        // The job has to write at its end, so it cannot end before the asset is gone.
        let (holding, holds) = oneshot::channel();
        let deleting = thread::spawn({
            let (store, dir) = (app.store().clone(), dir.clone());
            move || {
                store.exclusively(|conn| {
                    holding.send(()).expect("the test waits");
                    let start = Instant::now();
                    while !dir.exists() && start.elapsed() < Duration::from_secs(60) {
                        thread::sleep(Duration::from_millis(1));
                    }
                    conn.execute_batch(
                        "UPDATE assets SET primary_resource_id = NULL; DELETE FROM resources; DELETE FROM assets;",
                    )
                    .expect("deleted");
                });
            }
        });
        holds.await.expect("held");
        run(app.state(), asset).await.expect("made in vain");
        deleting.join().expect("deleted");
        assert!(dir.exists());
        remove_files(app.state()).await.expect("remove");

        assert!(!dir.exists());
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
