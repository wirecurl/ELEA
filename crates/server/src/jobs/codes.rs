//! The job that looks for QR codes in the photos nobody has looked at.

use uuid::Uuid;

use super::reading::{Batch, Outcome, Run, read_batch};
use super::{Derive, Job, JobError, Priority, enqueue};
use crate::codes::{Code, READER};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// How many photos one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 32;

pub(super) async fn read(state: &AppState) -> Result<(), JobError> {
    let batch = state
        .store()
        .read(|conn| {
            Ok::<_, Error>(Batch {
                photos: db::codes::unread(conn, READER, BATCH)?,
                readable: db::codes::readable(conn, READER)?,
            })
        })
        .await?;
    if batch.photos.is_empty() {
        return Ok(());
    }
    let full = batch.photos.len() == usize::try_from(BATCH)?;
    let Run { outcomes, failure } = read_batch(state, batch, |preview| state.codes().read(preview)).await?;
    record(state, outcomes, failure.is_none() && full).await?;
    failure.map_or(Ok(()), |failure| Err(failure.into()))
}

/// Stores what became of photos with a thumbhash, and queues the next run if there is `more`.
async fn record(
    state: &AppState,
    outcomes: Vec<(Uuid, Vec<u8>, Outcome<Vec<Code>>)>,
    more: bool,
) -> Result<(), JobError> {
    state
        .change(move |tx| {
            for (asset, thumbhash, outcome) in &outcomes {
                db::codes::record(tx, READER, *asset, thumbhash, outcome.read().map(Vec::as_slice))?;
                if matches!(outcome, Outcome::Missing) {
                    // Rendering it again has it looked at again.
                    enqueue(tx, &Job::Derive(Derive { asset: *asset }), Priority::Backlog)?;
                }
            }
            if more {
                enqueue(tx, &Job::ReadCodes, Priority::Idle)?;
            }
            Ok(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use uuid::Uuid;

    use super::{BATCH, read};
    use crate::codes::READER;
    use crate::db;
    use crate::derived::Rendition;
    use crate::error::Error;
    use crate::jobs::contents::tests::traits_of;
    use crate::jobs::{Derive, Job, run_now};
    use crate::testing::{Session, TestApp, fixtures};

    /// A photo `session` uploaded with a code of each of `texts`, rendered but not looked at.
    pub(crate) async fn poster(app: &TestApp, session: &Session, dir: &Path, texts: &[&str]) -> Uuid {
        let file = fixtures::codes(dir, &format!("{}.jpg", Uuid::now_v7()), texts);
        let asset = app.upload(session, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        asset
    }

    /// Looks for codes in the photos nobody has looked at.
    pub(crate) async fn read_codes(app: &TestApp) {
        read(app.state()).await.expect("read");
    }

    /// What the codes of a photo say: `None` when nobody could look at it or did.
    pub(crate) async fn texts_of(app: &TestApp, asset: Uuid) -> Option<Vec<String>> {
        let known = "SELECT count(*) FROM photo_codes WHERE codes IS NOT NULL AND asset_id = ?1";
        if app.query_i64(known, [asset.to_string()]).await == 0 {
            return None;
        }
        let codes = app.store().read(move |conn| Ok::<_, Error>(db::codes::of(conn, asset)?)).await.expect("codes");
        let mut texts: Vec<String> = codes.into_iter().map(|code| code.text).collect();
        texts.sort();
        Some(texts)
    }

    #[tokio::test]
    async fn reads_the_codes_of_new_photos_without_any_model() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let two = poster(&app, &anna, dir.path(), &["https://example.org/a", "WIFI:S:Café;;"]).await;
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'read_codes'";
        assert_eq!(app.query_i64(queued, []).await, 1, "a new rendering queues it");
        let none = poster(&app, &anna, dir.path(), &[]).await;
        app.sql("DELETE FROM jobs", []).await;

        read_codes(&app).await;

        assert_eq!(
            texts_of(&app, two).await,
            Some(vec!["WIFI:S:Café;;".to_owned(), "https://example.org/a".to_owned()])
        );
        assert_eq!(texts_of(&app, none).await, Some(Vec::new()));
        assert_eq!((traits_of(&app, two).await, traits_of(&app, none).await), ("qr_code".into(), String::new()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn an_unreadable_preview_is_passed_over_and_a_missing_one_rendered_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (broken, gone) =
            (poster(&app, &anna, dir.path(), &["a"]).await, poster(&app, &anna, dir.path(), &["b"]).await);
        std::fs::write(app.state().derived().path(broken, Rendition::Preview), b"not a jpeg").expect("break");
        std::fs::remove_file(app.state().derived().path(gone, Rendition::Preview)).expect("remove");
        app.sql("DELETE FROM jobs", []).await;

        read_codes(&app).await;

        assert_eq!((texts_of(&app, broken).await, texts_of(&app, gone).await), (None, None));
        assert_eq!(app.query_i64("SELECT count(*) FROM photo_codes", []).await, 2, "neither is tried forever");
        assert_eq!(
            app.query_text("SELECT kind || ' ' || payload FROM jobs").await,
            format!(r#"derive {{"asset":"{gone}"}}"#)
        );
        run_now(app.state(), Job::Derive(Derive { asset: gone })).await.expect("rendered again");
        read_codes(&app).await;
        assert_eq!(texts_of(&app, gone).await, Some(vec!["b".to_owned()]));
    }

    #[tokio::test]
    async fn a_full_batch_queues_the_next() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        for index in 0..=BATCH {
            poster(&app, &anna, dir.path(), &[&index.to_string()]).await;
        }
        let count = "SELECT count(*) FROM photo_codes";
        app.sql("DELETE FROM jobs", []).await;

        read_codes(&app).await;
        assert_eq!(app.query_i64(count, []).await, i64::from(BATCH));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "read_codes");
        app.sql("DELETE FROM jobs", []).await;
        read_codes(&app).await;
        assert_eq!(app.query_i64(count, []).await, i64::from(BATCH) + 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn without_elea_ml_nothing_is_given_up_and_the_job_ends() {
        let app = TestApp::without_code_reader();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        poster(&app, &anna, dir.path(), &["a"]).await;
        app.sql("DELETE FROM jobs", []).await;

        let failed = read(app.state()).await.expect_err("it cannot run");

        assert!(failed.to_string().contains("cannot start"), "{failed}");
        assert_eq!(app.query_i64("SELECT count(*) FROM photo_codes", []).await, 0, "looked at once it runs");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "the hourly maintenance tries again");
        assert!(app.state().codes().runtime_error().is_some());
    }

    #[tokio::test]
    async fn another_picture_loses_its_code_and_a_stale_answer_is_not_stored() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = poster(&app, &anna, dir.path(), &["a"]).await;
        read_codes(&app).await;

        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
        assert_eq!((texts_of(&app, asset).await, traits_of(&app, asset).await), (None, "qr_code".into()));
        app.sql("UPDATE assets SET phash = phash + 1", []).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered from another file");
        assert_eq!(traits_of(&app, asset).await, "");

        app.store()
            .write(move |tx| Ok::<_, Error>(db::codes::record(tx, READER, asset, b"before", Some(&[]))?))
            .await
            .expect("ignored");
        assert_eq!(texts_of(&app, asset).await, None);
        read_codes(&app).await;
        assert_eq!(traits_of(&app, asset).await, "qr_code");

        app.sql("UPDATE photo_codes SET model = 'older', codes = '[]'", []).await;
        read_codes(&app).await;
        assert_eq!(texts_of(&app, asset).await, Some(vec!["a".to_owned()]), "another reader looks again");
    }
}
