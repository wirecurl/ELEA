//! The jobs of text recognition: downloading the models, and reading the photos nobody has read.

use std::time::Duration;

use uuid::Uuid;

use super::{Derive, Job, JobError, Priority, enqueue, enqueue_at};
use crate::db;
use crate::db::jobs::Status;
use crate::derived::Rendition;
use crate::error::Error;
use crate::ml::Failure;
use crate::state::AppState;
use crate::text::Line;

/// How many photos one run reads; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 16;
/// How long reading waits for the search index and the faces, in seconds. `elea-ml` holds the models for one of them at
/// a time, and taking turns would load each anew for every batch.
const INDEX_WAIT: i64 = 30;
/// After every so many failures in a row the run asks whether it is the photos.
const FAILURES: usize = 2;
/// Gives `elea-ml` the time to start again after as many crashes.
const PAUSE: Duration = Duration::from_millis(1500);

/// Looks at the model files at start, and downloads them when text recognition is on and they are missing.
pub(super) async fn prepare(state: &AppState) {
    let looking = state.clone();
    match tokio::task::spawn_blocking(move || looking.texts().models().check()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!(%error, "cannot look at the files of the text models"),
        Err(error) => tracing::error!(%error, "cannot look at the files of the text models"),
    }
    match enabled(state).await {
        Ok(true) if !state.texts().models().ready() => {
            if let Err(error) = queue(state, &Job::DownloadTextModels).await {
                tracing::error!(%error, "cannot queue the download of the text models");
            }
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, "cannot read whether text recognition is on"),
    }
}

pub(super) async fn download(state: &AppState) -> Result<(), JobError> {
    if !enabled(state).await? {
        return Ok(());
    }
    state.texts().models().download().await?;
    queue(state, &Job::ReadTexts).await?;
    Ok(())
}

/// What became of a photo.
enum Outcome {
    Read(Vec<Line>),
    Unreadable,
    /// Its preview is missing and has to be rendered again.
    Missing,
}

pub(super) async fn read(state: &AppState) -> Result<(), JobError> {
    let texts = state.texts();
    if !enabled(state).await? || !texts.models().ready() {
        return Ok(());
    }
    let model = texts.set().id;
    let (others, batch) = state
        .store()
        .read(move |conn| {
            let mut others = false;
            for job in [Job::Embed, Job::FindFaces] {
                others |= matches!(super::status(conn, &job)?, Status::Queued { .. } | Status::Running);
            }
            Ok::<_, Error>((others, db::texts::unread(conn, model, BATCH)?))
        })
        .await?;
    if others && !batch.is_empty() {
        state.store().write(|tx| enqueue_at(tx, &Job::ReadTexts, Priority::Backlog, db::now() + INDEX_WAIT)).await?;
        state.jobs_queued();
        return Ok(());
    }
    let full = batch.len() == usize::try_from(BATCH)?;
    let Run { outcomes, failure } = read_batch(state, batch).await?;
    record(state, outcomes, failure.is_none() && full).await?;
    let Some(failure) = failure else {
        return Ok(());
    };
    if matches!(failure, Failure::ModelDamaged(_)) {
        texts.models().damaged().await?;
        queue(state, &Job::DownloadTextModels).await?;
    }
    Err(failure.into())
}

/// Stores what became of photos with a thumbhash, and queues the next run if there is `more`.
async fn record(state: &AppState, outcomes: Vec<(Uuid, Vec<u8>, Outcome)>, more: bool) -> Result<(), JobError> {
    let model = state.texts().set().id;
    state
        .change(move |tx| {
            // Turned off meanwhile, perhaps to delete every text.
            if !db::settings::text_recognition_enabled(tx)? {
                return Ok(());
            }
            for (asset, thumbhash, outcome) in &outcomes {
                let lines = if let Outcome::Read(lines) = outcome { Some(lines.as_slice()) } else { None };
                db::texts::record(tx, model, *asset, thumbhash, lines, db::now())?;
                if matches!(outcome, Outcome::Missing) {
                    // Rendering it again has it read again.
                    enqueue(tx, &Job::Derive(Derive { asset: *asset }), Priority::Backlog)?;
                }
            }
            if more {
                enqueue(tx, &Job::ReadTexts, Priority::Backlog)?;
            }
            Ok(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

struct Run {
    outcomes: Vec<(Uuid, Vec<u8>, Outcome)>,
    /// Why the rest was not read: not for the photos.
    failure: Option<Failure>,
}

/// Reads the photos one by one. One that `elea-ml` fails at twice while it can read another is given up, so no photo
/// keeps those after it from being read.
async fn read_batch(state: &AppState, batch: Vec<(Uuid, Vec<u8>)>) -> Result<Run, JobError> {
    let mut run = Run { outcomes: Vec::with_capacity(batch.len()), failure: None };
    let mut suspects = Vec::new();
    let mut in_a_row = 0;
    for (asset, thumbhash) in batch {
        match read_one(state, asset).await? {
            Ok(outcome) => {
                in_a_row = 0;
                run.outcomes.push((asset, thumbhash, outcome));
            }
            Err(failure) => {
                tracing::warn!(%asset, error = %failure, "a photo could not be read");
                let damaged = matches!(failure, Failure::ModelDamaged(_));
                in_a_row += 1;
                tokio::time::sleep(PAUSE).await;
                if damaged || (in_a_row % FAILURES == 0 && reads_another(state, &run).await? == Some(false)) {
                    run.failure = Some(failure);
                    return Ok(run);
                }
                suspects.push((asset, thumbhash, failure));
            }
        }
    }
    for (asset, thumbhash, failure) in suspects {
        if reads_another(state, &run).await? != Some(true) {
            run.failure = Some(failure);
            return Ok(run);
        }
        let outcome = match read_one(state, asset).await? {
            Ok(outcome) => outcome,
            Err(failure) => {
                tracing::error!(%asset, error = %failure, "a photo cannot be read for text and is left out");
                tokio::time::sleep(PAUSE).await;
                Outcome::Unreadable
            }
        };
        run.outcomes.push((asset, thumbhash, outcome));
    }
    Ok(run)
}

async fn read_one(state: &AppState, asset: Uuid) -> Result<Result<Outcome, Failure>, JobError> {
    let preview = state.derived().path(asset, Rendition::Preview);
    Ok(match state.texts().read(preview.clone()).await {
        Ok(lines) => Ok(Outcome::Read(lines)),
        Err(Failure::ImageUnreadable(message)) => {
            tracing::warn!(%asset, error = message, "the preview cannot be read for text");
            Ok(if tokio::fs::try_exists(&preview).await? { Outcome::Unreadable } else { Outcome::Missing })
        }
        Err(failure) => Err(failure),
    })
}

/// Whether a photo that was read before can be read now, `None` when none was.
async fn reads_another(state: &AppState, run: &Run) -> Result<Option<bool>, JobError> {
    let in_run =
        run.outcomes.iter().find(|(.., outcome)| matches!(outcome, Outcome::Read(_))).map(|(asset, ..)| *asset);
    let known = if in_run.is_some() {
        in_run
    } else {
        let model = state.texts().set().id;
        state.store().read(move |conn| Ok::<_, Error>(db::texts::readable(conn, model)?)).await?
    };
    let Some(known) = known else { return Ok(None) };
    Ok(Some(matches!(read_one(state, known).await?, Ok(Outcome::Read(_)))))
}

pub(super) async fn enabled(state: &AppState) -> Result<bool, Error> {
    state.store().read(|conn| Ok::<_, Error>(db::settings::text_recognition_enabled(conn)?)).await
}

async fn queue(state: &AppState, job: &Job) -> Result<(), Error> {
    let job = job.clone();
    state.store().write(move |tx| enqueue(tx, &job, Priority::Backlog)).await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};

    use axum::http::Method;
    use serde_json::json;
    use uuid::Uuid;

    use super::{BATCH, Outcome, prepare, read, record};
    use crate::api::{command, move_to, shared_with};
    use crate::derived::Rendition;
    use crate::error::Error;
    use crate::jobs::{Derive, Job, Priority, enqueue, run_now};
    use crate::ml::State;
    use crate::testing::{Session, TestApp, fixtures, request};

    /// A photo `session` uploaded with `texts` one below the other, rendered but not read.
    pub(crate) async fn page(app: &TestApp, session: &Session, dir: &Path, texts: &[&str]) -> Uuid {
        static SEED: AtomicU32 = AtomicU32::new(0);
        let seed = SEED.fetch_add(1, Ordering::Relaxed);
        let placed: Vec<((u32, u32), &str)> = (0..).zip(texts).map(|(at, text)| ((40, 40 + 60 * at), *text)).collect();
        let file = fixtures::page(dir, &format!("{}.jpg", Uuid::now_v7()), seed, &placed);
        let asset = app.upload(session, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        asset
    }

    /// Reads the photos nobody has read.
    pub(crate) async fn recognised(app: &TestApp) {
        app.sql("DELETE FROM jobs WHERE kind IN ('embed', 'find_faces')", []).await;
        read(app.state()).await.expect("read");
    }

    /// The words of a photo in the index: `None` when it was not read, empty when it has none.
    pub(crate) async fn words_of(app: &TestApp, asset: Uuid) -> Option<String> {
        app.store()
            .read(move |conn| {
                let mut statement = conn.prepare("SELECT coalesce(words, '') FROM photo_texts WHERE asset_id = ?1")?;
                Ok::<_, Error>(statement.query_map([asset.to_string()], |row| row.get(0))?.next().transpose()?)
            })
            .await
            .expect("words")
    }

    /// How many rows the index finds for a word.
    async fn hits(app: &TestApp, word: &str) -> i64 {
        app.query_i64("SELECT count(*) FROM search_index WHERE search_index MATCH ?1", [word.to_owned()]).await
    }

    async fn unreadable(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM photo_texts WHERE lines IS NULL", []).await
    }

    async fn count(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM photo_texts", []).await
    }

    #[tokio::test]
    async fn reads_new_photos_and_keeps_those_without_text() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let receipt = page(&app, &anna, dir.path(), &["LATTE 2,19", "TÜR"]).await;
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'read_texts'";
        assert_eq!(app.query_i64(queued, []).await, 1, "a new rendering queues reading");
        let empty = page(&app, &anna, dir.path(), &[]).await;

        recognised(&app).await;

        assert_eq!(words_of(&app, receipt).await.as_deref(), Some("latte 2 19 tur"));
        assert_eq!(words_of(&app, empty).await.as_deref(), Some(""));
        assert_eq!((hits(&app, "tur").await, hits(&app, "219").await), (1, 1));
        assert_eq!(unreadable(&app).await, 0);
        let lines = app.query_text("SELECT lines FROM photo_texts WHERE words IS NOT NULL").await;
        let lines: serde_json::Value = serde_json::from_str(&lines).expect("json");
        let middle = |axis: usize| (0..4).filter_map(|at| lines[0]["corners"][at][axis].as_f64()).sum::<f64>() / 4.0;
        assert!((middle(0) - 248.0 / 640.0).abs() < 0.01 && (middle(1) - 50.0 / 480.0).abs() < 0.01, "{lines}");
        app.sql("DELETE FROM jobs", []).await;
        recognised(&app).await;
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn does_nothing_while_it_is_off_or_the_models_are_missing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        page(&app, &anna, dir.path(), &["LATTE"]).await;

        recognised(&app).await;
        app.install_text_models();
        app.sql("UPDATE settings SET text_recognition_enabled = 0", []).await;
        recognised(&app).await;
        assert_eq!(count(&app).await, 0);

        std::fs::remove_file(app.state().derived().models_dir().join("text-detector.onnx")).expect("remove");
        app.sql("DELETE FROM jobs", []).await;
        prepare(app.state()).await;
        run_now(app.state(), Job::DownloadTextModels).await.expect("nothing to do");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "turned off, nothing is fetched");
        app.sql("UPDATE settings SET text_recognition_enabled = 1", []).await;
        prepare(app.state()).await;
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_text_models");
    }

    #[tokio::test]
    async fn waits_for_the_other_models_and_a_full_batch_queues_the_next() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        for _ in 0..=BATCH {
            page(&app, &anna, dir.path(), &[]).await;
        }
        for other in [Job::Embed, Job::FindFaces] {
            app.sql("DELETE FROM jobs", []).await;
            app.store().write(move |tx| enqueue(tx, &other, Priority::Upload)).await.expect("queued");
            read(app.state()).await.expect("waits");
            assert_eq!(count(&app).await, 0);
            let later = "SELECT count(*) FROM jobs WHERE kind = 'read_texts' AND run_after > created_at";
            assert_eq!(app.query_i64(later, []).await, 1);
        }

        app.sql("DELETE FROM jobs", []).await;
        read(app.state()).await.expect("first batch");
        assert_eq!(count(&app).await, i64::from(BATCH));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "read_texts");
        app.sql("DELETE FROM jobs", []).await;
        read(app.state()).await.expect("second batch");
        assert_eq!(count(&app).await, i64::from(BATCH) + 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn an_unreadable_preview_is_passed_over_and_a_missing_one_rendered_again() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (broken, gone) =
            (page(&app, &anna, dir.path(), &["LATTE"]).await, page(&app, &anna, dir.path(), &["TANNE"]).await);
        std::fs::write(app.state().derived().path(broken, Rendition::Preview), b"not a jpeg").expect("break");
        std::fs::remove_file(app.state().derived().path(gone, Rendition::Preview)).expect("remove");
        app.sql("DELETE FROM jobs", []).await;

        read(app.state()).await.expect("read");

        assert_eq!(unreadable(&app).await, 2);
        assert_eq!(
            app.query_text("SELECT kind || ' ' || payload FROM jobs").await,
            format!(r#"derive {{"asset":"{gone}"}}"#)
        );
        run_now(app.state(), Job::Derive(Derive { asset: gone })).await.expect("rendered again");
        recognised(&app).await;
        assert_eq!(words_of(&app, gone).await.as_deref(), Some("tanne"));
    }

    #[tokio::test]
    async fn a_photo_that_cannot_be_read_keeps_no_other_from_being_read() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let latte = page(&app, &anna, dir.path(), &["LATTE"]).await;
        let hostile = page(&app, &anna, dir.path(), &["TANNE"]).await;
        app.state().texts().fail_for_test(&app.state().derived().path(hostile, Rendition::Preview));
        app.sql("DELETE FROM jobs", []).await;

        read(app.state()).await.expect("read");

        assert_eq!(words_of(&app, latte).await.as_deref(), Some("latte"));
        assert_eq!(words_of(&app, hostile).await.as_deref(), Some(""));
        assert_eq!(unreadable(&app).await, 1);
    }

    #[tokio::test]
    async fn no_photo_is_given_up_while_the_process_reads_none() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        for _ in 0..3 {
            let asset = page(&app, &anna, dir.path(), &["TANNE"]).await;
            app.state().texts().fail_for_test(&app.state().derived().path(asset, Rendition::Preview));
        }
        app.sql("DELETE FROM jobs", []).await;

        assert!(read(app.state()).await.is_err());

        assert_eq!(count(&app).await, 0);
    }

    #[tokio::test]
    async fn a_damaged_model_is_removed_and_downloaded_again() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        page(&app, &anna, dir.path(), &["LATTE"]).await;
        let model = app.state().derived().models_dir().join("text-recogniser.onnx");
        let mut bytes = std::fs::read(&model).expect("read");
        bytes[100] ^= 1;
        std::fs::write(&model, bytes).expect("damage");
        app.sql("DELETE FROM jobs", []).await;

        assert!(read(app.state()).await.is_err());

        assert!(!model.exists());
        assert_eq!(app.state().texts().models().state(), State::Missing);
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_text_models");
        assert_eq!(count(&app).await, 0);
    }

    #[tokio::test]
    async fn another_model_and_another_picture_have_a_photo_read_again() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE"]).await;
        recognised(&app).await;

        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
        assert_eq!((words_of(&app, asset).await, hits(&app, "latte").await), (None, 0));
        recognised(&app).await;
        assert_eq!(hits(&app, "latte").await, 1);

        app.store()
            .write(move |tx| {
                crate::db::texts::record(tx, "older", asset, b"before", None, 0)?;
                let thumbhash: Vec<u8> = tx.query_row("SELECT thumbhash FROM assets", [], |row| row.get(0))?;
                Ok::<_, Error>(crate::db::texts::record(tx, "older", asset, &thumbhash, None, 0)?)
            })
            .await
            .expect("recorded");
        assert_eq!((count(&app).await, unreadable(&app).await), (1, 1), "the second one shows what the photo shows");
        recognised(&app).await;
        assert_eq!(words_of(&app, asset).await.as_deref(), Some("latte"));
    }

    #[tokio::test]
    async fn text_goes_with_its_photo_wherever_it_goes() {
        let app = TestApp::new();
        app.install_text_models();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE"]).await;
        recognised(&app).await;

        move_to(&app, &anna, &[asset], "shared").await;
        assert_eq!(words_of(&app, asset).await.as_deref(), Some("latte"));
        let leave = request(Method::POST, "/api/libraries/shared/leave").session(&ben);
        assert!(app.send(leave.json(&json!({ "keep": "everything" }))).await.status.is_success());
        assert_eq!(hits(&app, "latte").await, 2, "the copy of who leaves has it, too");

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
        assert_eq!(hits(&app, "latte").await, 2);
        command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [asset] })).await;
        assert_eq!((words_of(&app, asset).await, hits(&app, "latte").await), (None, 1));
    }

    #[tokio::test]
    async fn turned_off_while_it_reads_it_stores_nothing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = page(&app, &anna, dir.path(), &["LATTE"]).await;
        let thumbhash = app
            .store()
            .read(|conn| Ok::<_, Error>(conn.query_row("SELECT thumbhash FROM assets", [], |row| row.get(0))?));
        let outcomes = vec![(asset, thumbhash.await.expect("thumbhash"), Outcome::Read(Vec::new()))];
        app.sql("DELETE FROM jobs", []).await;
        app.sql("UPDATE settings SET text_recognition_enabled = 0", []).await;

        record(app.state(), outcomes, true).await.expect("ignored");

        assert_eq!((count(&app).await, app.query_i64("SELECT count(*) FROM jobs", []).await), (0, 0));
    }
}
