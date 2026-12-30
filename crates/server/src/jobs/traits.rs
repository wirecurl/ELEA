//! Finds out what the photos stored before the server did so on arrival are, a batch per run. What is left to look at
//! is in the database, so a run that was cut short or a restart costs at most the batch.

use elea_media::Trait;

use super::{Job, JobError, Priority};
use crate::db;
use crate::db::traits::Pending;
use crate::error::Error;
use crate::state::AppState;

/// How many assets one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 200;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let batch = state.store().read(|conn| Ok::<_, Error>(db::traits::pending(conn, BATCH)?)).await?;
    if batch.is_empty() {
        return Ok(());
    }
    let full = batch.len() == usize::try_from(BATCH)?;
    let look = async {
        let mut found = Vec::with_capacity(batch.len());
        for pending in batch {
            let traits = traits(state, &pending).await;
            found.push((pending.asset, traits));
        }
        Ok::<_, JobError>(found)
    };
    let mut found = Vec::new();
    for (asset, traits) in state.storage().reach().judging(look).await? {
        if let Err(error) = &traits {
            tracing::warn!(%error, %asset, "cannot look at what kind of photo an asset is");
        }
        found.push((asset, traits.ok()));
    }
    // Files that cannot be read wait for the next hour, not for a run that starts at once.
    let more = full && found.iter().any(|(_, traits)| traits.is_some());
    state
        .change(move |tx| {
            for (asset, traits) in &found {
                match traits {
                    Some(traits) => db::traits::record(tx, *asset, traits)?,
                    None => db::traits::postpone(tx, *asset)?,
                }
            }
            if more {
                super::enqueue(tx, &Job::FindTraits, Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    if more {
        state.jobs_queued();
    }
    Ok(())
}

async fn traits(state: &AppState, pending: &Pending) -> Result<Vec<Trait>, JobError> {
    let mut traits = Vec::new();
    for photo in &pending.photos {
        let metadata = serde_json::from_str(&photo.metadata)?;
        let path = state.storage().original_path(photo.sha256);
        traits.extend(state.media().traits(&path, &metadata, photo.filename.as_deref()).await?);
    }
    Ok(traits)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use axum::http::Method;
    use elea_protocol::ResourceRole::{self, Photo, Video};
    use serde_json::json;
    use uuid::Uuid;

    use super::{BATCH, run};
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp, fixtures, request};

    /// A photo whose trailer says that a phone by Samsung took it with the front camera.
    fn samsung_selfie(dir: &Path) -> PathBuf {
        let file = fixtures::picture(dir, "samsung.jpg", 0);
        fixtures::tag(&file, &["-IFD0:Make=samsung"]);
        let kind = [0, 0, 0x10, 0x09];
        let number = |number: u32| number.to_le_bytes();
        let block = [kind.as_slice(), &number(0)].concat();
        let directory = [b"SEFH".as_slice(), &number(107), &number(1), &kind, &number(8), &number(8)].concat();
        let photo = std::fs::read(&file).expect("photo");
        std::fs::write(&file, [photo, block, directory, number(24).to_vec(), b"SEFT".to_vec()].concat())
            .expect("written");
        file
    }

    async fn add(app: &TestApp, user: &Session, role: ResourceRole, file: &Path) -> Uuid {
        let name = file.file_name().and_then(|name| name.to_str()).expect("a name");
        app.ingest(&user.id, file, role, name).await
    }

    /// Leaves every asset as a server from before traits stored it.
    async fn forget_traits(app: &TestApp) {
        app.sql("DELETE FROM asset_traits", []).await;
        app.sql("INSERT INTO asset_traits_pending (asset_id) SELECT id FROM assets", []).await;
    }

    async fn traits_of(app: &TestApp, asset: Uuid) -> String {
        let sql = "SELECT coalesce(group_concat(trait, ' ' ORDER BY trait), '') FROM asset_traits WHERE asset_id = ?1";
        app.store()
            .read(move |conn| Ok::<_, crate::error::Error>(conn.query_row(sql, [asset.to_string()], |row| row.get(0))?))
            .await
            .expect("traits")
    }

    async fn pending(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM asset_traits_pending", []).await
    }

    async fn queued(app: &TestApp) -> i64 {
        app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_traits'", []).await
    }

    async fn seq(app: &TestApp, asset: Uuid) -> i64 {
        app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await
    }

    #[tokio::test]
    async fn photos_from_before_are_as_if_they_arrived_now_and_only_finds_reach_sync() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let panorama = fixtures::picture(dir.path(), "sphere.jpg", 1);
        fixtures::tag(&panorama, &["-XMP-GPano:ProjectionType=equirectangular"]);
        let assets = [
            add(&app, &anna, Photo, &samsung_selfie(dir.path())).await,
            add(&app, &anna, Photo, &panorama).await,
            add(&app, &anna, Photo, &fixtures::picture(dir.path(), "Screenshot (3).png", 2)).await,
            add(&app, &anna, Photo, &fixtures::raw(dir.path(), "a.dng", 3, &["-Make=Canon", "-Model=R5"])).await,
            add(&app, &anna, Photo, &fixtures::motion_photo(dir.path(), "motion.jpg", 4).0).await,
            app.live_photo(&token).await,
            add(&app, &anna, Photo, &fixtures::picture(dir.path(), "plain.jpg", 5)).await,
            add(&app, &anna, Video, &fixtures::video(dir.path(), "Screenshot_2024.mp4")).await,
        ];
        let expected = ["selfie", "panorama", "screenshot", "raw", "live", "live", "", ""];
        for (asset, traits) in assets.iter().zip(expected) {
            assert_eq!(traits_of(&app, *asset).await, traits, "on arrival");
        }
        assert_eq!(pending(&app).await, 0);
        forget_traits(&app).await;
        let mut before = Vec::new();
        for asset in assets {
            before.push(seq(&app, asset).await);
        }

        run(app.state()).await.expect("find traits");

        for (index, asset) in assets.into_iter().enumerate() {
            assert_eq!(traits_of(&app, asset).await, expected[index], "found later");
            // Whether a photo moves or has a RAW is what clients were told before.
            assert_eq!(seq(&app, asset).await > before[index], index < 3, "{}", expected[index]);
        }
        let synced = app.send(request(Method::GET, "/api/sync").session(&anna).empty()).await.json();
        let synced = synced["assets"].as_array().expect("assets").iter().find(|asset| asset["id"] == json!(assets[0]));
        let traits = synced.expect("the selfie")["traits"].as_object().expect("traits").iter();
        assert_eq!(
            traits.filter(|(_, is)| **is == json!(true)).map(|(name, _)| &**name).collect::<Vec<_>>(),
            ["selfie"]
        );
        assert!(*app.state().changes().borrow() >= app.latest(&anna).await, "event streams wake");
        assert_eq!((pending(&app).await, queued(&app).await), (0, 0));
        run(app.state()).await.expect("nothing left to do");
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_read_is_tried_again_later_behind_the_others() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let plain = add(&app, &anna, Photo, &fixtures::picture(dir.path(), "Screenshot (1).png", 1)).await;
        let selfie = add(&app, &anna, Photo, &samsung_selfie(dir.path())).await;
        forget_traits(&app).await;
        let hash = "SELECT blob_sha256 FROM resources ORDER BY id DESC LIMIT 1";
        let sha256: Sha256 = app.query_text(hash).await.parse().expect("hash");
        let original = app.state().storage().original_path(sha256);
        let away = dir.path().join("away");
        std::fs::copy(&original, &away).expect("copied");
        std::fs::remove_file(&original).expect("removed");
        // Newer copies of the photo that is gone fill the batch.
        app.sql(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 199) \
             INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
             SELECT 'ffffffff-ffff-7fff-bfff-' || printf('%012x', i), library_id, contributor_id, kind, 1, 0, 1 \
             FROM n, assets a WHERE a.id = ?1",
            [selfie.to_string()],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
             SELECT a.id, a.id, r.blob_sha256, 'photo', r.metadata, 1, 'image', 0 \
             FROM resources r, assets a WHERE r.asset_id = ?1 AND a.id LIKE 'ffffffff-%'",
            [selfie.to_string()],
        )
        .await;
        app.sql("INSERT INTO asset_traits_pending (asset_id) SELECT id FROM assets WHERE id LIKE 'ffffffff-%'", [])
            .await;

        run(app.state()).await.expect("find traits");

        assert_eq!(queued(&app).await, 0, "a full batch that achieves nothing does not queue itself over and over");
        let tried = "SELECT count(*) FROM asset_traits_pending WHERE attempts = 1";
        assert_eq!(app.query_i64(tried, []).await, i64::from(BATCH));
        assert_eq!(traits_of(&app, plain).await, "", "its turn comes next");

        std::fs::copy(&away, &original).expect("back");
        run(app.state()).await.expect("find traits");
        assert_eq!(traits_of(&app, plain).await, "screenshot");
        assert_eq!((queued(&app).await, pending(&app).await), (1, 1), "the rest follows at once");
        run(app.state()).await.expect("find traits");
        assert_eq!((traits_of(&app, selfie).await.as_str(), pending(&app).await), ("selfie", 0));
    }

    #[tokio::test]
    async fn the_next_batch_is_found_without_sorting_what_is_left() {
        let app = TestApp::new();
        let sql = "SELECT asset_id FROM asset_traits_pending ORDER BY attempts, asset_id DESC LIMIT 200";
        let plan = app.query_plan(sql.to_owned()).await;
        assert!(plan.iter().all(|step| !step.contains("TEMP B-TREE")), "{plan:?}");
    }
}
