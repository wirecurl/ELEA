//! The jobs of face recognition: downloading the models, finding the faces of photos and grouping them into people.

use std::path::PathBuf;

use uuid::Uuid;

use super::{Derive, Job, JobError, Priority, enqueue, enqueue_at};
use crate::db;
use crate::db::jobs::Status;
use crate::derived::Rendition;
use crate::error::Error;
use crate::faces::{Detected, group};
use crate::ml::Failure;
use crate::state::AppState;

/// How many photos one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 16;
/// While this many faces wait, they are grouped before more are found, so people show up early in a first run.
const WAITING: u64 = 512;
/// How many faces one run groups in each library.
const GROUPED: u32 = 1024;
/// How long the search for faces waits for the search index, in seconds. `elea-ml` holds one photo model at a time,
/// and taking turns would load each anew for every batch.
const INDEX_WAIT: i64 = 30;

/// Looks at the model files at start, and downloads them when faces are on and they are missing.
pub(super) async fn prepare(state: &AppState) {
    let looking = state.clone();
    match tokio::task::spawn_blocking(move || looking.faces().models().check()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!(%error, "cannot look at the files of the face models"),
        Err(error) => tracing::error!(%error, "cannot look at the files of the face models"),
    }
    match enabled(state).await {
        Ok(true) => {
            if !state.faces().models().ready()
                && let Err(error) = queue(state, &Job::DownloadFaceModels, Priority::Backlog).await
            {
                tracing::error!(%error, "cannot queue the download of the face models");
            }
            // An update may have left faces to look at again.
            if let Err(error) = queue(state, &Job::GroupFaces, Priority::Backlog).await {
                tracing::error!(%error, "cannot queue the grouping of faces");
            }
        }
        Ok(false) => {}
        Err(error) => tracing::error!(%error, "cannot read whether faces are on"),
    }
}

pub(super) async fn download(state: &AppState) -> Result<(), JobError> {
    if !enabled(state).await? {
        return Ok(());
    }
    state.faces().models().download().await?;
    queue(state, &Job::FindFaces, Priority::Backlog).await?;
    Ok(())
}

/// What became of a photo that was looked at.
enum Looked {
    Found(Vec<Detected>),
    Unreadable,
    /// Its preview is missing and has to be rendered again.
    Missing,
}

pub(super) async fn find(state: &AppState) -> Result<(), JobError> {
    let faces = state.faces();
    if !enabled(state).await? || !faces.models().ready() {
        return Ok(());
    }
    let model = faces.set().id;
    let (indexing, batch) = state
        .store()
        .read(move |conn| {
            let indexing = matches!(super::status(conn, &Job::Embed)?, Status::Queued { .. } | Status::Running);
            Ok::<_, Error>((indexing, db::faces::unscanned(conn, model, BATCH)?))
        })
        .await?;
    if indexing && !batch.is_empty() {
        state.store().write(|tx| enqueue_at(tx, &Job::FindFaces, Priority::Backlog, db::now() + INDEX_WAIT)).await?;
        state.jobs_queued();
        return Ok(());
    }
    let full = batch.len() == usize::try_from(BATCH)?;
    let mut looked: Vec<(Uuid, Vec<u8>, Looked)> = Vec::with_capacity(batch.len());
    let mut failure = None;
    for (asset, thumbhash) in batch {
        let preview = state.derived().path(asset, Rendition::Preview);
        let outcome = match faces.find(preview.clone()).await {
            Ok(found) => Looked::Found(found),
            Err(Failure::ImageUnreadable(message)) => {
                tracing::warn!(%asset, error = message, "the preview cannot be searched for faces");
                if tokio::fs::try_exists(&preview).await? { Looked::Unreadable } else { Looked::Missing }
            }
            Err(error) => {
                failure = Some(error);
                break;
            }
        };
        looked.push((asset, thumbhash, outcome));
    }
    let more = failure.is_none() && full;
    let seen: Vec<Uuid> = looked.iter().map(|(asset, ..)| *asset).collect();
    let now = db::now();
    state
        .change(move |tx| {
            // Turned off meanwhile, perhaps to delete every face.
            if !db::settings::faces_enabled(tx)? {
                return Ok(());
            }
            for (asset, thumbhash, outcome) in &looked {
                match outcome {
                    Looked::Found(found) => db::faces::record(tx, model, *asset, thumbhash, found, now)?,
                    Looked::Unreadable => db::faces::skip(tx, model, *asset, now)?,
                    Looked::Missing => {
                        db::faces::skip(tx, model, *asset, now)?;
                        // Rendering it again has it looked at again.
                        enqueue(tx, &Job::Derive(Derive { asset: *asset }), Priority::Backlog)?;
                    }
                }
            }
            let waiting = db::faces::pending(tx, model)?;
            if waiting >= WAITING || (!more && waiting > 0) {
                enqueue(tx, &Job::GroupFaces, Priority::Backlog)?;
            }
            if more {
                enqueue(tx, &Job::FindFaces, Priority::Backlog)?;
            }
            Ok(())
        })
        .await?;
    state.jobs_queued();
    // They may show the faces of the picture before; clients get new ones as they ask.
    for asset in seen {
        remove_dir(state.derived().faces_dir(asset)).await?;
    }
    let Some(failure) = failure else {
        return Ok(());
    };
    if matches!(failure, Failure::ModelDamaged(_)) {
        faces.models().damaged().await?;
        queue(state, &Job::DownloadFaceModels, Priority::Backlog).await?;
    }
    Err(failure.into())
}

pub(super) async fn group(state: &AppState) -> Result<(), JobError> {
    if !enabled(state).await? {
        return Ok(());
    }
    let _alone = state.faces().grouping().await;
    let model = state.faces().set().id;
    let libraries = state.store().read(move |conn| Ok::<_, Error>(db::faces::libraries_to_group(conn, model)?)).await?;
    for library in libraries {
        let (numbers, found) = state
            .store()
            .read(move |conn| {
                // One snapshot, so the rules are those of the faces.
                let tx = conn.unchecked_transaction()?;
                let (faces, numbers) = db::faces::to_group(&tx, model, library, GROUPED)?;
                let rules = db::faces::rules(&tx, library)?;
                drop(tx);
                Ok::<_, Error>((numbers, group::group(faces, rules)))
            })
            .await?;
        state
            .change(move |tx| {
                if !db::settings::faces_enabled(tx)? {
                    return Ok(());
                }
                db::faces::apply(tx, library, &numbers, &found, db::now())?;
                Ok(())
            })
            .await?;
    }
    let more = state.store().read(move |conn| Ok::<_, Error>(db::faces::pending(conn, model)?)).await?;
    if more > 0 {
        queue(state, &Job::GroupFaces, Priority::Backlog).await?;
    }
    Ok(())
}

pub(super) async fn remove_images(state: &AppState) -> Result<(), JobError> {
    remove_dir(state.derived().all_faces_dir()).await
}

async fn remove_dir(dir: PathBuf) -> Result<(), JobError> {
    tokio::task::spawn_blocking(move || super::trash::remove(&dir, |path| std::fs::remove_dir_all(path))).await??;
    Ok(())
}

pub(super) async fn enabled(state: &AppState) -> Result<bool, Error> {
    state.store().read(|conn| Ok::<_, Error>(db::settings::faces_enabled(conn)?)).await
}

async fn queue(state: &AppState, job: &Job, priority: Priority) -> Result<(), Error> {
    let job = job.clone();
    state.store().write(move |tx| enqueue(tx, &job, priority)).await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};

    use uuid::Uuid;

    use super::{BATCH, find, group};
    use crate::api::{command, move_to, shared_with};
    use crate::derived::Rendition;
    use crate::error::Error;
    use crate::jobs::{Derive, Job, Priority, enqueue, run_now};
    use crate::ml::State;
    use crate::testing::{Session, TestApp, fixtures};

    /// A photo `session` uploaded with a face of each of `colours`, rendered but not looked at.
    pub(crate) async fn photo(app: &TestApp, session: &Session, dir: &Path, colours: &[&str]) -> Uuid {
        static SEED: AtomicU32 = AtomicU32::new(0);
        let seed = SEED.fetch_add(1, Ordering::Relaxed) % 80;
        let file = fixtures::faces(dir, &format!("{}.jpg", Uuid::now_v7()), colours, seed);
        let asset = app.upload(session, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        asset
    }

    /// Looks at every new photo and groups the faces.
    pub(crate) async fn recognised(app: &TestApp) {
        app.sql("DELETE FROM jobs WHERE kind = 'embed'", []).await;
        find(app.state()).await.expect("found");
        group(app.state()).await.expect("grouped");
    }

    /// Three photos of one person and one of somebody else, looked at and grouped: the photos of the person.
    async fn person(app: &TestApp, session: &Session, dir: &Path) -> Vec<Uuid> {
        let mut assets = Vec::new();
        for _ in 0..3 {
            assets.push(photo(app, session, dir, &["red"]).await);
        }
        photo(app, session, dir, &["lime"]).await;
        recognised(app).await;
        assets
    }

    /// The person each face of the asset shows, from left to right.
    pub(crate) async fn people_of(app: &TestApp, asset: Uuid) -> Vec<Option<String>> {
        let rows = app
            .store()
            .read(move |conn| {
                let mut statement =
                    conn.prepare("SELECT person_id FROM faces WHERE asset_id = ?1 ORDER BY \"left\"")?;
                Ok::<_, Error>(
                    statement.query_map([asset.to_string()], |row| row.get(0))?.collect::<Result<Vec<_>, _>>()?,
                )
            })
            .await;
        rows.expect("faces")
    }

    async fn count(app: &TestApp, table: &'static str) -> i64 {
        app.query_i64(Box::leak(format!("SELECT count(*) FROM {table}").into_boxed_str()), []).await
    }

    #[tokio::test]
    async fn finds_the_faces_of_new_photos_and_groups_them() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let group_photo = photo(&app, &anna, dir.path(), &["red", "lime", "yellow"]).await;
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'find_faces'";
        assert_eq!(app.query_i64(queued, []).await, 1, "a new rendering queues the search for faces");
        let landscape = photo(&app, &anna, dir.path(), &[]).await;

        let photos = person(&app, &anna, dir.path()).await;

        assert_eq!(count(&app, "face_scans").await, 6);
        assert_eq!(count(&app, "faces").await, 7);
        assert_eq!(count(&app, "people").await, 1);
        let red = people_of(&app, photos[0]).await;
        assert!(red[0].is_some());
        for &photo in &photos {
            assert_eq!(people_of(&app, photo).await, red);
        }
        assert_eq!(people_of(&app, group_photo).await, [red[0].clone(), None, None]);
        assert_eq!(people_of(&app, landscape).await, []);
        assert_eq!(app.query_i64("SELECT cover_face_id IS NOT NULL FROM people", []).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE pending = 1", []).await, 0);
        assert_eq!(app.query_i64("SELECT length(vector) FROM faces LIMIT 1", []).await, 8, "eight int8 values");
        let box_of = "SELECT count(*) FROM faces WHERE \"left\" BETWEEN 0 AND 1 AND width BETWEEN 0.05 AND 0.2";
        assert_eq!(app.query_i64(box_of, []).await, 7);

        let later = photo(&app, &anna, dir.path(), &["red"]).await;
        recognised(&app).await;
        assert_eq!(people_of(&app, later).await, red, "a new photo joins the person");
    }

    #[tokio::test]
    async fn does_nothing_while_faces_are_off_or_the_models_are_missing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        photo(&app, &anna, dir.path(), &["red"]).await;

        recognised(&app).await;
        app.sql("UPDATE settings SET faces_enabled = 1", []).await;
        recognised(&app).await;
        app.turn_faces_on().await;
        app.sql("UPDATE settings SET faces_enabled = 0", []).await;
        recognised(&app).await;
        assert_eq!((count(&app, "faces").await, count(&app, "face_scans").await), (0, 0));

        run_now(app.state(), Job::DownloadFaceModels).await.expect("nothing to do");
        assert_eq!(app.state().faces().models().state(), State::Ready, "turned off, nothing is fetched");
    }

    #[tokio::test]
    async fn waits_for_the_search_index_and_a_full_batch_queues_the_next() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        for _ in 0..=BATCH {
            photo(&app, &anna, dir.path(), &[]).await;
        }
        app.sql("DELETE FROM jobs", []).await;
        app.store().write(|tx| enqueue(tx, &Job::Embed, Priority::Upload)).await.expect("queued");

        find(app.state()).await.expect("waits");
        assert_eq!(count(&app, "face_scans").await, 0);
        let later = "SELECT count(*) FROM jobs WHERE kind = 'find_faces' AND run_after > created_at";
        assert_eq!(app.query_i64(later, []).await, 1);

        app.sql("DELETE FROM jobs", []).await;
        find(app.state()).await.expect("first batch");
        assert_eq!(count(&app, "face_scans").await, i64::from(BATCH));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "find_faces");
        app.sql("DELETE FROM jobs", []).await;
        find(app.state()).await.expect("second batch");
        assert_eq!(count(&app, "face_scans").await, i64::from(BATCH) + 1);
        assert_eq!(count(&app, "jobs").await, 0, "nothing left to do");
    }

    #[tokio::test]
    async fn an_unreadable_preview_is_passed_over_and_a_missing_one_rendered_again() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (broken, gone) =
            (photo(&app, &anna, dir.path(), &["red"]).await, photo(&app, &anna, dir.path(), &["lime"]).await);
        std::fs::write(app.state().derived().path(broken, Rendition::Preview), b"not a jpeg").expect("break");
        std::fs::remove_file(app.state().derived().path(gone, Rendition::Preview)).expect("remove");
        app.sql("DELETE FROM jobs", []).await;

        find(app.state()).await.expect("found");

        assert_eq!((count(&app, "face_scans").await, count(&app, "faces").await), (2, 0));
        assert_eq!(
            app.query_text("SELECT kind || ' ' || payload FROM jobs").await,
            format!(r#"derive {{"asset":"{gone}"}}"#)
        );
        run_now(app.state(), Job::Derive(Derive { asset: gone })).await.expect("rendered again");
        recognised(&app).await;
        assert_eq!(people_of(&app, gone).await, [None]);
    }

    #[tokio::test]
    async fn a_damaged_model_is_removed_and_downloaded_again() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        photo(&app, &anna, dir.path(), &["red"]).await;
        let model = app.state().derived().models_dir().join("detector.onnx");
        let mut bytes = std::fs::read(&model).expect("read");
        bytes[100] ^= 1;
        std::fs::write(&model, bytes).expect("damage");
        app.sql("DELETE FROM jobs", []).await;

        assert!(find(app.state()).await.is_err());

        assert!(!model.exists());
        assert_eq!(app.state().faces().models().state(), State::Missing);
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_face_models");
        assert_eq!(count(&app, "face_scans").await, 0);
    }

    #[tokio::test]
    async fn a_new_rendering_keeps_the_faces_and_what_users_said() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let photos = person(&app, &anna, dir.path()).await;
        let before =
            app.query_text("SELECT group_concat(id || person_id) FROM faces WHERE person_id IS NOT NULL").await;

        for &asset in &photos {
            run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
        }
        assert_eq!(count(&app, "face_scans").await, 1);
        recognised(&app).await;

        let after = app.query_text("SELECT group_concat(id || person_id) FROM faces WHERE person_id IS NOT NULL").await;
        assert_eq!(after, before);

        // The picture shows somebody else now, where nobody and where a user said who it is.
        app.sql("UPDATE faces SET by_hand = 1 WHERE asset_id = ?1", [photos[0].to_string()]).await;
        for &asset in &photos[..2] {
            let preview = fixtures::faces(dir.path(), "edited.jpg", &[], 0);
            std::fs::copy(preview, app.state().derived().path(asset, Rendition::Preview)).expect("edited");
            app.sql("DELETE FROM face_scans WHERE asset_id = ?1", [asset.to_string()]).await;
        }
        recognised(&app).await;
        assert_eq!(people_of(&app, photos[0]).await.len(), 1, "a user said who it is");
        assert_eq!(people_of(&app, photos[1]).await.len(), 0);
        assert_eq!(count(&app, "face_departures").await, 1);
        assert_eq!(count(&app, "people").await, 1);
    }

    #[tokio::test]
    async fn a_picture_that_changed_while_it_was_looked_at_is_looked_at_again() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = photo(&app, &anna, dir.path(), &["red"]).await;

        app.store()
            .write(move |tx| Ok::<_, Error>(crate::db::faces::record(tx, "tiny-faces-v1", asset, b"before", &[], 0)?))
            .await
            .expect("ignored");

        assert_eq!(count(&app, "face_scans").await, 0);
    }

    #[tokio::test]
    async fn trash_hides_a_person_by_their_cover_and_deleting_for_good_forgets_them() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let photos = person(&app, &anna, dir.path()).await;
        let cover = "SELECT count(*) FROM people p JOIN faces f ON f.id = p.cover_face_id WHERE f.asset_id = ?1";
        let mut shown = photos[0];
        for &photo in &photos {
            if app.query_i64(cover, [photo.to_string()]).await == 1 {
                shown = photo;
            }
        }

        command(&app, &anna, &serde_json::json!({ "type": "trash", "assetIds": [shown] })).await;
        assert_eq!(app.query_i64(cover, [shown.to_string()]).await, 0, "shown by a photo that is there");
        command(&app, &anna, &serde_json::json!({ "type": "trash", "assetIds": photos })).await;
        assert_eq!(app.query_i64("SELECT cover_face_id IS NULL FROM people", []).await, 1);
        command(&app, &anna, &serde_json::json!({ "type": "restore", "assetIds": photos })).await;
        assert_eq!(app.query_i64("SELECT cover_face_id IS NULL FROM people", []).await, 0);

        command(&app, &anna, &serde_json::json!({ "type": "trash", "assetIds": photos })).await;
        let gone = command(&app, &anna, &serde_json::json!({ "type": "deletePermanently", "assetIds": photos })).await;
        assert!(gone.status.is_success(), "{:?}", gone.body);
        assert_eq!((count(&app, "people").await, count(&app, "faces").await), (0, 1));
        assert_eq!(count(&app, "person_departures").await, 1);
    }

    #[tokio::test]
    async fn a_photo_that_changes_the_library_leaves_the_person_and_finds_them_when_it_comes_back() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let photos = person(&app, &anna, dir.path()).await;
        app.sql("UPDATE people SET name = 'Grandma'", []).await;
        app.sql("UPDATE faces SET by_hand = 1 WHERE asset_id = ?1", [photos[0].to_string()]).await;
        let grandma = people_of(&app, photos[0]).await;

        move_to(&app, &anna, &photos[..1], "shared").await;
        assert_eq!(people_of(&app, photos[0]).await, [None], "her name is for Anna alone");
        let apart =
            "SELECT count(*) FROM faces f JOIN assets a ON a.id = f.asset_id WHERE a.library_id <> f.library_id";
        assert_eq!(app.query_i64(apart, []).await, 0);
        recognised(&app).await;
        assert_eq!(people_of(&app, photos[0]).await, [None], "one photo is nobody in the shared library");

        move_to(&app, &anna, &photos[1..], "shared").await;
        recognised(&app).await;
        let shared = people_of(&app, photos[0]).await;
        assert!(shared[0].is_some() && shared != grandma);
        assert_eq!(app.query_i64("SELECT count(*) FROM people WHERE name = 'Grandma'", []).await, 1);

        move_to(&app, &anna, &photos, "personal").await;
        for &photo in &photos {
            assert_eq!(people_of(&app, photo).await, grandma);
        }
        assert_eq!(app.query_i64("SELECT by_hand FROM faces WHERE asset_id = ?1", [photos[0].to_string()]).await, 1);
        assert_eq!(count(&app, "people").await, 1, "the group the shared library had is empty");
    }

    #[tokio::test]
    async fn who_leaves_the_shared_library_takes_copies_of_its_people_and_the_last_one_the_people() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let photos = person(&app, &anna, dir.path()).await;
        move_to(&app, &anna, &photos, "shared").await;
        recognised(&app).await;
        app.sql("UPDATE people SET name = 'Grandma'", []).await;
        let person = people_of(&app, photos[0]).await;
        let leave = |session: Session| {
            let request = crate::testing::request(axum::http::Method::POST, "/api/libraries/shared/leave");
            app.send(request.session(&session).json(&serde_json::json!({ "keep": "everything" })))
        };

        assert!(leave(ben.clone()).await.status.is_success());

        let of = "SELECT count(*) FROM faces f JOIN people p ON p.id = f.person_id \
                  JOIN libraries l ON l.id = p.library_id AND l.id = f.library_id \
                  WHERE l.owner_id = ?1 AND p.name = 'Grandma'";
        assert_eq!(app.query_i64(of, [ben.id.clone()]).await, 3);
        assert_eq!(app.query_i64("SELECT count(*) FROM people WHERE cover_face_id IS NULL", []).await, 0);
        assert_eq!(count(&app, "people").await, 2);

        assert!(leave(anna.clone()).await.status.is_success());
        assert_eq!(app.query_i64(of, [anna.id.clone()]).await, 3);
        assert_eq!(people_of(&app, photos[0]).await, person, "the same person, now hers alone");
        assert_eq!(count(&app, "people").await, 2);
    }
}
