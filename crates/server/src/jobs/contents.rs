//! The job that sorts photos by what their embeddings show.

use super::{Job, JobError, Priority, enqueue};
use crate::db;
use crate::db::contents::Sorted;
use crate::error::Error;
use crate::state::AppState;

/// How many photos one run sorts; a full batch queues the next run, so the database is never held for long.
const BATCH: u32 = 500;

pub(super) async fn sort(state: &AppState) -> Result<(), JobError> {
    let set = state.search().set();
    let batch = state
        .store()
        .read(move |conn| {
            if !db::settings::smart_search_enabled(conn)? {
                return Ok(Vec::new());
            }
            Ok::<_, Error>(db::contents::unsorted(conn, set.contents.id, set.id, BATCH)?)
        })
        .await?;
    if batch.is_empty() {
        return Ok(());
    }
    let full = batch.len() == usize::try_from(BATCH)?;
    let sorted: Vec<Sorted> = batch
        .into_iter()
        .map(|photo| Sorted {
            asset: photo.asset,
            seq: photo.seq,
            contents: photo.vector.map(|vector| set.contents.shown(&vector)).unwrap_or_default(),
        })
        .collect();
    state
        .change(move |tx| {
            db::contents::record(tx, set.contents.id, &sorted)?;
            if full {
                enqueue(tx, &Job::SortContents, Priority::Idle)?;
            }
            Ok(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use elea_protocol::PhotoContent;
    use uuid::Uuid;

    use super::{BATCH, sort};
    use crate::db::contents::{self, Sorted};
    use crate::error::Error;
    use crate::jobs::search::tests::{derived, indexed};
    use crate::jobs::{Derive, Job, run_now};
    use crate::testing::{Session, TestApp, fixtures};

    /// What an asset is and shows, in alphabetical order.
    pub(crate) async fn traits_of(app: &TestApp, asset: Uuid) -> String {
        let traits = app.store().read(move |conn| {
            let sql =
                "SELECT coalesce(group_concat(trait, ' ' ORDER BY trait), '') FROM asset_traits WHERE asset_id = ?1";
            Ok::<_, Error>(conn.query_row(sql, [asset.to_string()], |row| row.get(0))?)
        });
        traits.await.expect("traits")
    }

    /// A photo of one colour that `session` uploaded and the tiny rule sorted by it.
    pub(crate) async fn sorted(app: &TestApp, session: &Session, dir: &Path, colour: &str) -> Uuid {
        let asset = indexed(app, session, dir, colour).await;
        sort(app.state()).await.expect("sorted");
        asset
    }

    async fn seq(app: &TestApp, asset: Uuid) -> i64 {
        app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await
    }

    async fn looked_at(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM photo_contents WHERE model = 'tiny-v1/1'", []).await
    }

    #[tokio::test]
    async fn sorts_photos_by_what_their_embeddings_show_and_tells_only_of_those() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let mut photos = Vec::new();
        for colour in ["red", "lime", "blue", "cyan", "yellow"] {
            photos.push(indexed(&app, &anna, dir.path(), colour).await);
        }
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'sort_contents'";
        assert_eq!(app.query_i64(queued, []).await, 1, "a new embedding queues it");
        let (red, yellow) = (photos[0], photos[4]);
        let before = (seq(&app, red).await, seq(&app, yellow).await);
        app.sql("DELETE FROM jobs", []).await;

        sort(app.state()).await.expect("sorted");

        let mut shown = Vec::new();
        for &photo in &photos {
            shown.push(traits_of(&app, photo).await);
        }
        assert_eq!(shown, ["document", "receipt", "handwriting", "illustration", ""]);
        assert!(seq(&app, red).await > before.0);
        assert_eq!((seq(&app, yellow).await, looked_at(&app).await), (before.1, 5), "looked at without a change");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn a_photo_without_an_embedding_shows_nothing_and_a_video_is_not_looked_at() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (broken, video) =
            (indexed(&app, &anna, dir.path(), "red").await, indexed(&app, &anna, dir.path(), "red").await);
        app.sql("UPDATE embeddings SET vector = NULL WHERE asset_id = ?1", [broken.to_string()]).await;
        app.sql("UPDATE assets SET kind = 'video' WHERE id = ?1", [video.to_string()]).await;

        sort(app.state()).await.expect("sorted");

        assert_eq!((traits_of(&app, broken).await, traits_of(&app, video).await), (String::new(), String::new()));
        assert_eq!(looked_at(&app).await, 1);
    }

    #[tokio::test]
    async fn a_full_batch_queues_the_next_behind_everything_else() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = indexed(&app, &anna, dir.path(), "red").await;
        app.sql(
            "WITH RECURSIVE copies (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM copies WHERE n < ?1) \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
               SELECT printf('00000000-0000-7000-8000-%012x', n), library_id, contributor_id, kind, 0, 0, seq \
               FROM assets, copies",
            [BATCH],
        )
        .await;
        app.sql(
            "INSERT INTO embeddings (asset_id, model, vector, seq, created_at) \
             SELECT a.id, e.model, e.vector, e.seq, 0 FROM assets a, embeddings e WHERE a.id <> e.asset_id",
            [],
        )
        .await;
        app.sql("DELETE FROM jobs", []).await;

        sort(app.state()).await.expect("first batch");

        assert_eq!(looked_at(&app).await, i64::from(BATCH));
        assert_eq!(traits_of(&app, red).await, "document", "the newest come first");
        let queued = app.query_text("SELECT kind || ' ' || (SELECT max(priority) FROM jobs) FROM jobs").await;
        assert_eq!(queued, format!("sort_contents {}", crate::jobs::Priority::Idle.value()));
        app.sql("DELETE FROM jobs", []).await;
        sort(app.state()).await.expect("second batch");
        assert_eq!(looked_at(&app).await, i64::from(BATCH) + 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
    }

    #[tokio::test]
    async fn works_without_the_model_and_stops_with_smart_search_but_keeps_what_was_found() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let found = sorted(&app, &anna, dir.path(), "red").await;
        let later = indexed(&app, &anna, dir.path(), "lime").await;

        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        sort(app.state()).await.expect("nothing to do");
        assert_eq!((traits_of(&app, found).await, traits_of(&app, later).await), ("document".into(), String::new()));

        app.sql("UPDATE settings SET smart_search_enabled = 1", []).await;
        std::fs::remove_dir_all(app.state().derived().models_dir()).expect("removed");
        sort(app.state()).await.expect("sorted");
        assert_eq!(traits_of(&app, later).await, "receipt");
    }

    #[tokio::test]
    async fn another_rule_looks_again_and_what_somebody_chose_stands_above_it() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (corrected, added, wrong) = (
            sorted(&app, &anna, dir.path(), "red").await,
            sorted(&app, &anna, dir.path(), "yellow").await,
            sorted(&app, &anna, dir.path(), "yellow").await,
        );
        app.store()
            .write(move |tx| {
                contents::choose(tx, &[corrected], PhotoContent::Document, false)?;
                contents::choose(tx, &[added], PhotoContent::Receipt, true)?;
                // As an older rule found.
                let illustration = BTreeSet::from([PhotoContent::Illustration]);
                let seq =
                    tx.query_row("SELECT seq FROM embeddings WHERE asset_id = ?1", [wrong.to_string()], |row| {
                        row.get(0)
                    })?;
                Ok::<_, Error>(contents::record(tx, "older", &[Sorted { asset: wrong, seq, contents: illustration }])?)
            })
            .await
            .expect("said");
        assert_eq!(traits_of(&app, wrong).await, "illustration");
        app.sql("UPDATE photo_contents SET model = 'older'", []).await;

        sort(app.state()).await.expect("sorted again");

        assert_eq!(looked_at(&app).await, 3);
        assert_eq!(
            [traits_of(&app, corrected).await, traits_of(&app, added).await, traits_of(&app, wrong).await],
            ["", "receipt", ""]
        );
    }

    #[tokio::test]
    async fn what_was_found_in_a_picture_shown_no_more_is_not_stored() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = indexed(&app, &anna, dir.path(), "yellow").await;
        let seq = app.query_i64("SELECT seq FROM embeddings", []).await;
        let contents = BTreeSet::from([PhotoContent::Document]);

        let stale = [
            Sorted { asset, seq: seq - 1, contents: contents.clone() },
            Sorted { asset: Uuid::now_v7(), seq, contents },
        ];
        app.store()
            .write(move |tx| Ok::<_, Error>(contents::record(tx, "tiny-v1/1", &stale)?))
            .await
            .expect("left out");

        assert_eq!((looked_at(&app).await, traits_of(&app, asset).await), (0, String::new()));
    }

    #[tokio::test]
    async fn a_photo_rendered_again_keeps_what_was_found_until_it_shows_another_picture() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = sorted(&app, &anna, dir.path(), "red").await;
        app.store()
            .write(move |tx| Ok::<_, Error>(contents::choose(tx, &[asset], PhotoContent::Handwriting, true)?))
            .await
            .expect("chosen");

        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
        assert_eq!((traits_of(&app, asset).await, looked_at(&app).await), ("document handwriting".into(), 0));

        app.sql("UPDATE assets SET phash = phash + 1", []).await;
        let before = seq(&app, asset).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered from another file");
        assert_eq!(traits_of(&app, asset).await, "handwriting", "what somebody said stays");
        assert!(seq(&app, asset).await > before);
        run_now(app.state(), Job::Embed).await.expect("embedded");
        sort(app.state()).await.expect("sorted");
        assert_eq!(traits_of(&app, asset).await, "document handwriting");
    }

    #[tokio::test]
    async fn receipts_and_screenshots_are_no_documents_unless_somebody_says_so() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let receipt = indexed(&app, &anna, dir.path(), "yellow").await;
        let both = BTreeSet::from([PhotoContent::Document, PhotoContent::Receipt]);
        app.store()
            .write(move |tx| {
                let seq = tx.query_row("SELECT seq FROM embeddings", [], |row| row.get(0))?;
                Ok::<_, Error>(contents::record(tx, "tiny-v1/1", &[Sorted { asset: receipt, seq, contents: both }])?)
            })
            .await
            .expect("recorded");
        assert_eq!(traits_of(&app, receipt).await, "receipt");
        let choose = |asset: Uuid, content: PhotoContent, belongs: bool| {
            app.store().write(move |tx| Ok::<_, Error>(contents::choose(tx, &[asset], content, belongs)?))
        };
        choose(receipt, PhotoContent::Receipt, false).await.expect("chosen");
        assert_eq!(traits_of(&app, receipt).await, "document", "found as well, and no receipt any more");
        choose(receipt, PhotoContent::Receipt, true).await.expect("chosen");
        choose(receipt, PhotoContent::Document, true).await.expect("chosen");
        assert_eq!(traits_of(&app, receipt).await, "document receipt");

        let file = fixtures::colour(dir.path(), "screenshot.jpg", "red");
        fixtures::tag(&file, &["-UserComment=Screenshot"]);
        let screenshot = app.upload(&anna, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset: screenshot })).await.expect("derived");
        run_now(app.state(), Job::Embed).await.expect("embedded");
        sort(app.state()).await.expect("sorted");
        assert_eq!(traits_of(&app, screenshot).await, "screenshot");

        // One from before traits, which is only told to be a screenshot later.
        app.sql("DELETE FROM asset_traits WHERE asset_id = ?1", [screenshot.to_string()]).await;
        app.store().write(move |tx| Ok::<_, Error>(contents::settle(tx, &[screenshot])?)).await.expect("settled");
        assert_eq!(traits_of(&app, screenshot).await, "document");
        app.sql("INSERT INTO asset_traits_pending (asset_id) VALUES (?1)", [screenshot.to_string()]).await;
        run_now(app.state(), Job::FindTraits).await.expect("looked at");
        assert_eq!(traits_of(&app, screenshot).await, "screenshot");
    }

    #[tokio::test]
    async fn nothing_is_sorted_before_it_is_embedded() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        derived(&app, &anna, dir.path(), "red").await;

        sort(app.state()).await.expect("nothing to do");

        assert_eq!(looked_at(&app).await, 0);
    }
}
