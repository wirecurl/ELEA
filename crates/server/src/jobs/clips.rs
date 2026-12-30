//! Looks for the video inside photos that were stored before the server did so on arrival, a batch per run. The kept
//! metadata tells which files are worth opening.

use elea_media::Clip;

use super::{Job, JobError, Priority, Transcode};
use crate::db;
use crate::db::assets::ClipPending;
use crate::error::Error;
use crate::state::AppState;

/// How many photos one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 200;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let batch = state.store().read(|conn| Ok::<_, Error>(db::assets::clips_pending(conn, BATCH)?)).await?;
    let full = batch.len() == usize::try_from(BATCH)?;
    let look = async {
        let mut found = Vec::with_capacity(batch.len());
        for pending in batch {
            let clip = find(state, &pending).await;
            found.push((pending, clip));
        }
        Ok::<_, JobError>(found)
    };
    let mut found = Vec::new();
    for (pending, clip) in state.storage().reach().judging(look).await? {
        if let Err(error) = &clip {
            tracing::warn!(%error, sha256 = %pending.sha256, "cannot look for the video inside a photo");
        }
        found.push((pending, clip.ok()));
    }
    // Files that cannot be read wait for the next hour, not for a run that starts at once.
    let more = full && found.iter().any(|(_, clip)| clip.is_some());
    state
        .change(move |tx| {
            for (pending, clip) in &found {
                match clip {
                    Some(clip) => {
                        db::assets::record_clip(tx, pending, *clip)?;
                        if clip.is_some() {
                            let job = Job::Transcode(Transcode { asset: pending.asset });
                            super::enqueue(tx, &job, Priority::Idle)?;
                        }
                    }
                    None => db::assets::postpone_clip(tx, pending)?,
                }
            }
            if more {
                super::enqueue(tx, &Job::FindClips, Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    if more {
        state.jobs_queued();
    }
    Ok(())
}

async fn find(state: &AppState, pending: &ClipPending) -> Result<Option<Clip>, JobError> {
    let metadata = serde_json::from_str(&pending.metadata)?;
    Ok(state.media().find_clip(&state.storage().original_path(pending.sha256), &metadata).await?)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use uuid::Uuid;

    use super::{BATCH, run};
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    /// Leaves every photo as a server from before clips were looked for stored it.
    async fn forget_clips(app: &TestApp) {
        app.sql("UPDATE resources SET clip_offset = NULL, clip_length = NULL, clip_pending = kind = 'image'", []).await;
    }

    async fn get(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
        app.send(request(Method::GET, uri).session(session).empty()).await
    }

    async fn is_live(app: &TestApp, session: &Session, asset: Uuid) -> bool {
        get(app, session, &format!("/api/assets/{asset}")).await.json()["livePhoto"] == true
    }

    async fn pending(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM resources WHERE clip_pending > 0", []).await
    }

    async fn queued(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_clips'", []).await
    }

    async fn seq(app: &TestApp, asset: Uuid) -> i64 {
        app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await
    }

    #[tokio::test]
    async fn photos_stored_before_gain_their_motion_and_reach_sync() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let motion = app.upload(&anna, "photo", &fixtures::motion_photo(dir.path(), "a.jpg", 0).0).await;
        let still = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "b.jpg", 40)).await;
        forget_clips(&app).await;
        assert!(!is_live(&app, &anna, motion).await);
        let before = (seq(&app, motion).await, seq(&app, still).await);

        run(app.state()).await.expect("find clips");

        assert!(is_live(&app, &anna, motion).await && !is_live(&app, &anna, still).await);
        let played = get(&app, &anna, &format!("/api/assets/{motion}/video?codecs=h264")).await;
        assert_eq!(played.status, StatusCode::OK);
        assert!(seq(&app, motion).await > before.0, "clients learn of it");
        assert_eq!(seq(&app, still).await, before.1, "nothing changed for the still");
        assert_eq!(*app.state().changes().borrow(), seq(&app, motion).await, "event streams wake");
        assert_eq!(pending(&app).await, 0);
    }

    #[tokio::test]
    async fn only_files_whose_metadata_speaks_of_a_video_are_opened() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        forget_clips(&app).await;
        let sha256: Sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("hash");
        std::fs::remove_file(app.state().storage().original_path(sha256)).expect("removed");

        run(app.state()).await.expect("find clips");

        assert_eq!(pending(&app).await, 0);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_tried_again_later_behind_the_others() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = app.upload(&anna, "photo", &fixtures::motion_photo(dir.path(), "a.jpg", 0).0).await;
        forget_clips(&app).await;
        let sha256: Sha256 = app.query_text("SELECT blob_sha256 FROM resources").await.parse().expect("hash");
        let original = app.state().storage().original_path(sha256);
        let away = dir.path().join("away");
        std::fs::copy(&original, &away).expect("copied");
        std::fs::remove_file(&original).expect("removed");
        app.sql(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200) \
             INSERT INTO blobs (sha256, size, created_at) SELECT printf('%064x', i), 1, 0 FROM n",
            [],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, clip_pending, \
               created_at) \
             SELECT 'ffffffff-ffff-7fff-bfff-' || substr(b.sha256, 53), r.asset_id, b.sha256, 'photo_proxy', r.metadata, 1, 'image', 1, 0 \
             FROM resources r JOIN blobs b ON b.size = 1",
            [],
        )
        .await;

        run(app.state()).await.expect("find clips");

        assert_eq!(queued(&app).await, 0, "a full batch that achieves nothing does not queue itself over and over");
        assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE clip_pending = 2", []).await, i64::from(BATCH));
        assert_eq!(app.query_i64("SELECT clip_pending FROM resources WHERE role = 'photo'", []).await, 1, "next");
        assert!(!is_live(&app, &anna, asset).await);

        std::fs::copy(&away, &original).expect("back");
        run(app.state()).await.expect("find clips");
        assert!(is_live(&app, &anna, asset).await);
        assert_eq!((queued(&app).await, pending(&app).await), (1, i64::from(BATCH)));
    }
}
