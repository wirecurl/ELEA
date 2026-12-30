//! Thumbnail, preview, thumbhash and perceptual hash of an asset, from the resource it displays.

use elea_media::{MediaKind, Metadata, RawProcess, Rendered, Renditions};
use rusqlite::Connection;
use uuid::Uuid;

use super::{CutVideo, Derive, DrawEdit, Job, JobError, Priority, trash};
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::state::AppState;

pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    // An asset that still waits for its primary resource has nothing to show yet; its next resource queues this job
    // again. One that is gone may hold files from an attempt that failed.
    let find = move |conn: &Connection| {
        Ok::<_, Error>((db::assets::display_source(conn, asset)?, db::raws::is_due(conn, asset)?))
    };
    let (Some(source), is_due) = state.store().read(find).await? else {
        if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
            state.jobs_queued();
        }
        return Ok(());
    };
    let original = state.storage().original_path(source.sha256);
    tokio::fs::create_dir_all(state.derived().asset_dir(asset)).await?;
    let thumbnail = state.derived().path(asset, Rendition::Thumbnail);
    let preview = state.derived().path(asset, Rendition::Preview);
    let out = Renditions { thumbnail: &thumbnail, preview: &preview };
    let asked = if is_due { RawProcess::Developed } else { source.raw };
    let rendered = match source.kind {
        MediaKind::Image => {
            let raw = serde_json::from_str(&source.metadata)?;
            let parsed = elea_media::parse(&raw)?;
            state.media().render_image(&original, &Metadata { raw, parsed }, asked, out).await?
        }
        MediaKind::Video => {
            let probe = state.media().probe(&original, None).await?;
            state.media().render_video(&original, &probe, out).await?
        }
    };
    record(state, asset, rendered, asked, is_due).await
}

/// Records the hashes of renditions written to disk, unless the asset was purged meanwhile, and which picture a RAW that
/// was to be developed as `asked` became, also for one that was due to be drawn anew.
async fn record(
    state: &AppState,
    asset: Uuid,
    rendered: Rendered,
    asked: RawProcess,
    is_due: bool,
) -> Result<(), JobError> {
    let phash = rendered.perceptual_hash.0;
    state
        .change(move |tx| {
            if !trash::remove_derived_if_gone(tx, asset)? {
                if asked == RawProcess::Developed && rendered.raw == RawProcess::Plain {
                    db::raws::stays_plain(tx, asset)?;
                } else if is_due && !db::raws::redrawn(tx, asset, db::now_ms())? {
                    super::enqueue(tx, &Job::Derive(Derive { asset }), Priority::Upload)?;
                }
                let another = db::assets::set_hashes(tx, asset, &rendered.thumbhash, phash)?;
                db::embeddings::forget(tx, asset)?;
                super::enqueue(tx, &Job::FindDuplicates, Priority::Backlog)?;
                super::enqueue(tx, &Job::Embed, Priority::Upload)?;
                db::faces::rescan(tx, asset)?;
                super::enqueue(tx, &Job::FindFaces, Priority::Backlog)?;
                db::texts::forget(tx, asset)?;
                super::enqueue(tx, &Job::ReadTexts, Priority::Backlog)?;
                db::contents::rescan(tx, asset, another)?;
                db::codes::rescan(tx, asset, another)?;
                super::enqueue(tx, &Job::ReadCodes, Priority::Backlog)?;
                if db::edits::settings(tx, asset)?.is_some() {
                    super::enqueue(tx, &Job::DrawEdit(DrawEdit { asset }), Priority::Upload)?;
                }
                if db::trims::current(tx, asset)?.is_some() {
                    super::enqueue(tx, &Job::CutVideo(CutVideo { asset }), Priority::Upload)?;
                }
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use uuid::Uuid;

    use elea_media::{RawProcess, Rendered};

    use super::{record, run};
    use crate::derived::Rendition;
    use crate::jobs::trash::remove_files;
    use crate::testing::{Session, TestApp, fixtures};

    /// Stores `file` as the only resource of a new asset in the user's personal library.
    async fn stored(app: &TestApp, session: &Session, file: &Path, visible: bool) -> Uuid {
        let state = app.state();
        let metadata = state.media().read(file).await.expect("metadata");
        let bytes = std::fs::read(file).expect("fixture");
        let staged = state.storage().stage(bytes.as_slice(), u64::MAX).await.expect("stage");
        let sha256 = state.storage().place(staged).await.expect("place").sha256.to_string();
        let kind = match metadata.parsed.kind {
            elea_media::MediaKind::Image => "image",
            elea_media::MediaKind::Video => "video",
        };
        let raw = serde_json::Value::Object(metadata.raw).to_string();
        let (asset, resource) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [sha256.clone()]).await;
        app.sql(
            "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
             SELECT ?1, l.id, ?2, ?3, 0, 0, 1 FROM libraries l WHERE l.owner_id = ?2",
            [asset.clone(), session.id.clone(), kind.to_owned()],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
             VALUES (?1, ?2, ?3, CASE ?4 WHEN 'image' THEN 'photo' ELSE 'video' END, ?5, 1, ?4, 0)",
            [resource.clone(), asset.clone(), sha256, kind.to_owned(), raw],
        )
        .await;
        if visible {
            app.sql("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", [resource, asset.clone()]).await;
        }
        asset.parse().expect("id")
    }

    async fn assert_derived(app: &TestApp, asset: Uuid) {
        for rendition in [Rendition::Thumbnail, Rendition::Preview] {
            let bytes = std::fs::read(app.state().derived().path(asset, rendition)).expect("rendition");
            assert_eq!(&bytes[..2], &[0xff, 0xd8], "a JPEG");
        }
        assert_eq!(
            app.query_i64(
                "SELECT count(*) FROM assets WHERE id = ?1 AND thumbhash IS NOT NULL AND phash IS NOT NULL",
                [asset.to_string()]
            )
            .await,
            1
        );
        let seq = app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await;
        assert_eq!(*app.state().changes().borrow(), seq, "the change is announced");
    }

    #[tokio::test]
    async fn derives_an_images_renditions_and_hashes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = stored(&app, &anna, &fixtures::picture(dir.path(), "a.jpg", 0), true).await;

        run(app.state(), asset).await.expect("derive");

        assert_derived(&app, asset).await;
    }

    #[tokio::test]
    async fn derives_a_videos_poster() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = stored(&app, &anna, &fixtures::video(dir.path(), "a.mp4"), true).await;

        run(app.state(), asset).await.expect("derive");

        assert_derived(&app, asset).await;
    }

    #[tokio::test]
    async fn an_asset_without_its_primary_resource_is_left_alone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = stored(&app, &anna, &fixtures::picture(dir.path(), "a.jpg", 0), false).await;

        run(app.state(), asset).await.expect("nothing to do");
        run(app.state(), Uuid::now_v7()).await.expect("an unknown asset");

        assert!(!app.state().derived().path(asset, Rendition::Thumbnail).exists());
    }

    #[tokio::test]
    async fn renditions_finished_after_their_asset_was_purged_are_removed() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = stored(&app, &anna, &fixtures::picture(dir.path(), "a.jpg", 0), true).await;
        run(app.state(), asset).await.expect("derive");
        app.sql("UPDATE assets SET primary_resource_id = NULL", []).await;
        app.sql("DELETE FROM resources", []).await;
        app.sql("DELETE FROM assets", []).await;

        let rendered =
            Rendered { thumbhash: vec![1], perceptual_hash: elea_media::PerceptualHash(1), raw: RawProcess::Plain };
        record(app.state(), asset, rendered, RawProcess::Plain, false).await.expect("record");
        assert!(app.state().derived().path(asset, Rendition::Thumbnail).exists(), "removed by the removal job");
        remove_files(app.state()).await.expect("remove");

        assert!(!app.state().derived().asset_dir(asset).exists());
        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals", []).await, 0);
    }

    #[tokio::test]
    async fn files_of_a_failed_attempt_go_once_the_asset_is_gone() {
        let app = TestApp::new();
        let asset = Uuid::now_v7();
        let thumbnail = app.state().derived().path(asset, Rendition::Thumbnail);
        std::fs::create_dir_all(app.state().derived().asset_dir(asset)).expect("directory");
        std::fs::write(&thumbnail, b"half a jpeg").expect("thumbnail");

        run(app.state(), asset).await.expect("nothing to derive");
        remove_files(app.state()).await.expect("remove");

        assert!(!app.state().derived().asset_dir(asset).exists());
    }

    #[tokio::test]
    async fn a_missing_original_fails_the_job() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = stored(&app, &anna, &fixtures::picture(dir.path(), "a.jpg", 0), true).await;
        let sha256 = app.query_text("SELECT sha256 FROM blobs").await;
        std::fs::remove_file(app.state().storage().original_path(sha256.parse().expect("hash"))).expect("remove");

        assert!(run(app.state(), asset).await.is_err());
    }
}
