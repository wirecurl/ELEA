//! The jobs of smart search: downloading the model, and embedding the thumbnails of the assets that have none.

use uuid::Uuid;

use super::{Derive, Job, JobError, Priority};
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::ml::Failure;
use crate::state::AppState;

/// How many assets one run embeds; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 32;

/// Looks at the model files at start, and downloads them when smart search is on and they are missing.
pub(super) async fn prepare(state: &AppState) {
    let looking = state.clone();
    match tokio::task::spawn_blocking(move || looking.search().models().check()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!(%error, "cannot look at the files of the search model"),
        Err(error) => tracing::error!(%error, "cannot look at the files of the search model"),
    }
    let models = state.search().models();
    match enabled(state).await {
        Ok(true) if !models.ready() => {
            if let Err(error) = queue(state, &Job::DownloadModels, Priority::Backlog).await {
                tracing::error!(%error, "cannot queue the download of the search model");
            }
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, "cannot read whether smart search is on"),
    }
    if let Err(error) = refresh(state).await {
        tracing::error!(%error, "cannot load the search index");
    }
}

pub(super) async fn download(state: &AppState) -> Result<(), JobError> {
    if !enabled(state).await? {
        return Ok(());
    }
    state.search().models().download().await?;
    queue(state, &Job::Embed, Priority::Backlog).await?;
    Ok(())
}

pub(super) async fn embed(state: &AppState) -> Result<(), JobError> {
    refresh(state).await?;
    let search = state.search();
    if !enabled(state).await? || !search.models().ready() {
        return Ok(());
    }
    let model = search.set().id;
    let batch = state.store().read(move |conn| Ok::<_, Error>(db::embeddings::unembedded(conn, model, BATCH)?)).await?;
    let mut embedded: Vec<(Uuid, Option<Vec<f32>>)> = Vec::with_capacity(batch.len());
    let mut failure = None;
    for &asset in &batch {
        let thumbnail = state.derived().path(asset, Rendition::Thumbnail);
        match search.embed_image(thumbnail.clone()).await {
            Ok(vector) => embedded.push((asset, Some(vector))),
            Err(Failure::ImageUnreadable(message)) => {
                tracing::warn!(%asset, error = message, "the thumbnail cannot be embedded");
                embedded.push((asset, None));
                if !tokio::fs::try_exists(&thumbnail).await? {
                    // Rendering it again replaces the empty embedding.
                    queue(state, &Job::Derive(Derive { asset }), Priority::Backlog).await?;
                }
            }
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    let more = failure.is_none() && batch.len() == usize::try_from(BATCH)?;
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            let seq = db::next_seq(tx)?;
            for (asset, vector) in &embedded {
                db::embeddings::record(tx, model, *asset, vector.as_deref(), seq, now)?;
            }
            if more {
                super::enqueue(tx, &Job::Embed, Priority::Backlog)?;
            }
            if !embedded.is_empty() {
                super::enqueue(tx, &Job::SortContents, Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    refresh(state).await?;
    match failure {
        None => Ok(()),
        Some(failure) => {
            if matches!(failure, Failure::ModelDamaged(_)) {
                repair(state).await?;
            }
            Err(failure.into())
        }
    }
}

/// After `elea-ml` found a model file damaged: removes the damaged files and downloads them again.
pub async fn repair(state: &AppState) -> Result<(), Error> {
    state.search().models().damaged().await.map_err(Error::internal)?;
    queue(state, &Job::DownloadModels, Priority::Backlog).await
}

/// Takes what changed in the database into the search index.
pub async fn refresh(state: &AppState) -> Result<(), Error> {
    let index = std::sync::Arc::clone(state.search().index());
    state.store().read(move |conn| Ok::<_, Error>(index.refresh(conn)?)).await
}

async fn enabled(state: &AppState) -> Result<bool, Error> {
    state.store().read(|conn| Ok::<_, Error>(db::settings::smart_search_enabled(conn)?)).await
}

async fn queue(state: &AppState, job: &Job, priority: Priority) -> Result<(), Error> {
    let job = job.clone();
    state.store().write(move |tx| super::enqueue(tx, &job, priority)).await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use uuid::Uuid;

    use super::{BATCH, embed};
    use crate::derived::Rendition;
    use crate::error::Error;
    use crate::jobs::{Derive, Job, run_now};
    use crate::ml::State;
    use crate::testing::{Session, TestApp, fixtures};

    /// A photo of one colour that `session` uploaded, with its thumbnail rendered but not yet embedded.
    pub(crate) async fn derived(app: &TestApp, session: &Session, dir: &Path, colour: &str) -> Uuid {
        let id = Uuid::now_v7();
        let photo = fixtures::colour(dir, &format!("{colour}-{id}.jpg"), colour);
        fixtures::tag(&photo, &[&format!("-ImageUniqueID={}", id.simple())]);
        let asset = app.upload(session, "photo", &photo).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        asset
    }

    /// Like [`derived`], and embedded.
    pub(crate) async fn indexed(app: &TestApp, session: &Session, dir: &Path, colour: &str) -> Uuid {
        let asset = derived(app, session, dir, colour).await;
        embed(app.state()).await.expect("embedded");
        asset
    }

    async fn embedded(app: &TestApp) -> Vec<(String, bool)> {
        let rows = app
            .store()
            .read(|conn| {
                let mut statement =
                    conn.prepare("SELECT asset_id, vector IS NOT NULL FROM embeddings ORDER BY asset_id")?;
                Ok::<_, Error>(
                    statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<Vec<_>, _>>()?,
                )
            })
            .await;
        rows.expect("embeddings")
    }

    #[tokio::test]
    async fn embeds_the_thumbnails_of_new_photos_into_the_index() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = derived(&app, &anna, dir.path(), "red").await;
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'embed' AND priority = 0";
        assert_eq!(app.query_i64(queued, []).await, 1, "a new thumbnail queues its embedding");

        embed(app.state()).await.expect("embedded");

        assert_eq!(embedded(&app).await, [(red.to_string(), true)]);
        assert_eq!(app.query_text("SELECT model FROM embeddings").await, "tiny-v1");
        assert_eq!(app.query_i64("SELECT length(vector) FROM embeddings", []).await, 16, "eight f16 values");
        assert_eq!(app.state().search().index().len(), 1);
    }

    #[tokio::test]
    async fn an_unreadable_thumbnail_gets_an_empty_embedding_and_a_missing_one_is_rendered_again() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (broken, gone) =
            (derived(&app, &anna, dir.path(), "red").await, derived(&app, &anna, dir.path(), "blue").await);
        std::fs::write(app.state().derived().path(broken, Rendition::Thumbnail), b"not a jpeg").expect("break");
        std::fs::remove_file(app.state().derived().path(gone, Rendition::Thumbnail)).expect("remove");
        app.sql("DELETE FROM jobs", []).await;

        embed(app.state()).await.expect("embedded");

        let mut expected = vec![(broken.to_string(), false), (gone.to_string(), false)];
        expected.sort();
        assert_eq!(embedded(&app).await, expected);
        assert_eq!(app.state().search().index().len(), 0);
        assert_eq!(
            app.query_text("SELECT kind || ' ' || payload FROM jobs").await,
            format!(r#"derive {{"asset":"{gone}"}}"#)
        );
        run_now(app.state(), Job::Derive(Derive { asset: gone })).await.expect("rendered again");
        embed(app.state()).await.expect("embedded again");
        assert!(embedded(&app).await.contains(&(gone.to_string(), true)));
    }

    #[tokio::test]
    async fn waits_while_search_is_off_or_the_model_is_missing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        derived(&app, &anna, dir.path(), "red").await;

        embed(app.state()).await.expect("no model yet");
        app.install_models();
        app.sql("UPDATE settings SET smart_search_enabled = 0", []).await;
        embed(app.state()).await.expect("turned off");

        assert_eq!(embedded(&app).await, []);
    }

    #[tokio::test]
    async fn a_full_batch_queues_the_next() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = derived(&app, &anna, dir.path(), "red").await;
        let thumbhash = app.query_text("SELECT hex(thumbhash) FROM assets").await;
        let thumbnail = app.state().derived().path(asset, Rendition::Thumbnail);
        for seed in 0..BATCH {
            let photo = fixtures::picture(dir.path(), &format!("{seed}.jpg"), seed);
            let copy = app.upload(&anna, "photo", &photo).await;
            app.sql("UPDATE assets SET thumbhash = unhex(?1) WHERE id = ?2", (thumbhash.clone(), copy.to_string()))
                .await;
            std::fs::create_dir_all(app.state().derived().asset_dir(copy)).expect("directory");
            std::fs::copy(&thumbnail, app.state().derived().path(copy, Rendition::Thumbnail)).expect("copy");
        }
        app.sql("DELETE FROM jobs", []).await;

        embed(app.state()).await.expect("first batch");
        assert_eq!(app.query_i64("SELECT count(*) FROM embeddings", []).await, i64::from(BATCH));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "embed");
        embed(app.state()).await.expect("second batch");
        assert_eq!(app.query_i64("SELECT count(*) FROM embeddings", []).await, i64::from(BATCH) + 1);
    }

    #[tokio::test]
    async fn a_damaged_model_is_removed_and_downloaded_again() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        derived(&app, &anna, dir.path(), "red").await;
        let visual = app.state().derived().models_dir().join("visual.onnx");
        let mut bytes = std::fs::read(&visual).expect("read");
        bytes[100] ^= 1;
        std::fs::write(&visual, bytes).expect("damage");
        app.sql("DELETE FROM jobs", []).await;

        assert!(embed(app.state()).await.is_err());

        assert!(!visual.exists());
        assert_eq!(app.state().search().models().state(), State::Missing);
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_models");
        assert_eq!(embedded(&app).await, []);
    }

    #[tokio::test]
    async fn purging_an_asset_forgets_its_embedding_and_takes_it_out_of_the_index() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = indexed(&app, &anna, dir.path(), "red").await;
        assert_eq!(app.state().search().index().len(), 1);

        app.store()
            .write(move |tx| Ok::<_, Error>(crate::db::trash::purge(tx, asset, crate::db::now())?))
            .await
            .expect("purged");
        super::refresh(app.state()).await.expect("refreshed");

        assert_eq!(embedded(&app).await, []);
        assert_eq!(app.state().search().index().len(), 0);
    }

    #[tokio::test]
    async fn a_new_rendering_replaces_the_embedding() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = indexed(&app, &anna, dir.path(), "red").await;

        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
        assert_eq!(embedded(&app).await, []);
        super::refresh(app.state()).await.expect("refreshed");
        assert_eq!(app.state().search().index().len(), 0);
        embed(app.state()).await.expect("embedded again");
        assert_eq!(embedded(&app).await, [(asset.to_string(), true)]);
    }
}
