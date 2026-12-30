//! Purging expired trash, and removing the files of purged assets.
//!
//! Purging deletes the rows first and queues the files; removal runs later, may repeat and checks again that no blob row
//! refers to an original. It waits until nobody adds one and keeps everybody from it meanwhile, so no original that is
//! in use is ever removed.
//!
//! An original stays a day after its last asset went, so a file backup taken within a day of a database snapshot
//! holds every original the snapshot refers to.

use std::io;
use std::path::Path;

use rusqlite::Connection;
use uuid::Uuid;

use super::{JobError, Priority};
use crate::db;
use crate::db::removals::Removal;
use crate::error::Error;
use crate::state::AppState;
use crate::storage::Sha256;

/// Assets purged, or files removed, per transaction, so uploads are not held up for long.
const BATCH: u32 = 100;
/// How long an original that no asset needs stays, in seconds.
const ORIGINAL_GRACE: i64 = 24 * 60 * 60;

pub(super) async fn purge(state: &AppState) -> Result<(), JobError> {
    loop {
        let now = db::now();
        let purged = state
            .change(move |tx| {
                let purged = db::trash::purge_expired(tx, now, BATCH)?;
                if purged > 0 {
                    super::enqueue(tx, &super::Job::RemoveFiles, Priority::Backlog)?;
                }
                Ok(purged)
            })
            .await?;
        if purged == 0 {
            return Ok(());
        }
        state.jobs_queued();
    }
}

pub(super) async fn remove_files(state: &AppState) -> Result<(), JobError> {
    loop {
        let until = db::now() - ORIGINAL_GRACE;
        let pending =
            state.store().read(move |conn| Ok::<_, Error>(db::removals::pending(conn, BATCH, until)?)).await?;
        if pending.is_empty() {
            return Ok(());
        }
        let (mut originals, mut assets) = (Vec::new(), Vec::new());
        for removal in pending {
            match removal {
                Removal::Original(sha256) => originals.push(sha256),
                Removal::Derived(asset) => assets.push(asset),
            }
        }
        remove_derived(state, assets).await?;
        remove_originals(state, originals).await?;
    }
}

async fn remove_derived(state: &AppState, assets: Vec<Uuid>) -> Result<(), Error> {
    let derived = state.derived().clone();
    state
        .store()
        .write(move |tx| {
            for asset in assets {
                for dir in [derived.asset_dir(asset), derived.faces_dir(asset)] {
                    remove(&dir, |path| std::fs::remove_dir_all(path))?;
                }
                derived.remove_unedited(|of, _| of == asset).map_err(Error::internal)?;
                derived.remove_trimmed_copies(|of, _| of == asset).map_err(Error::internal)?;
                derived.remove_bare(|of, _| of == asset).map_err(Error::internal)?;
                db::removals::done(tx, Removal::Derived(asset))?;
            }
            Ok(())
        })
        .await
}

/// Removes those that no asset needs, outside a transaction: a share takes its time.
async fn remove_originals(state: &AppState, originals: Vec<Sha256>) -> Result<(), Error> {
    if originals.is_empty() {
        return Ok(());
    }
    let storage = state.storage().clone();
    let visit = storage.reach().visit().await?;
    let alone = storage.remove_some().await;
    let (originals, unneeded) = state
        .store()
        .read(move |conn| {
            let mut unneeded = Vec::with_capacity(originals.len());
            for &sha256 in &originals {
                if !db::removals::blob_exists(conn, sha256)? {
                    unneeded.push(sha256);
                }
            }
            Ok::<_, Error>((originals, unneeded))
        })
        .await?;
    // Nothing is deleted in a directory that is not known, just now, to be the right one.
    storage.reach().still(visit).await?;
    let paths: Vec<_> = unneeded.into_iter().map(|sha256| storage.original_path(sha256)).collect();
    // The guard goes along, as the removal goes on without anybody who waits for it.
    let removed = tokio::task::spawn_blocking(move || {
        paths.iter().try_for_each(|path| remove(path, |path| std::fs::remove_file(path))).map(|()| alone)
    });
    let _alone = removed.await.map_err(Error::internal)??;
    storage.reach().still(visit).await?;
    state
        .store()
        .write(move |tx| {
            Ok(originals.into_iter().try_for_each(|sha256| db::removals::done(tx, Removal::Original(sha256)))?)
        })
        .await
}

/// Queues the removal of `asset`'s derived files when the asset is gone, and returns whether it is. Jobs that write
/// derived files call this in a write transaction after writing them: a purge committed before is seen here, a later
/// one queues the removal itself, so no file outlives its asset.
pub(super) fn remove_derived_if_gone(tx: &Connection, asset: Uuid) -> Result<bool, Error> {
    if db::assets::exists(tx, asset)? {
        return Ok(false);
    }
    db::removals::queue(tx, Removal::Derived(asset), db::now())?;
    super::enqueue(tx, &super::Job::RemoveFiles, Priority::Backlog)?;
    Ok(true)
}

/// Removes a file or directory; one that is gone already counts as removed.
pub(super) fn remove(path: &Path, remove: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), Error> {
    match remove(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::internal(error)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{purge, remove_files};
    use crate::api::asset;
    use crate::db;
    use crate::derived::Rendition;
    use crate::storage::Sha256;
    use crate::testing::{Session, TestApp};

    const DAY: i64 = 24 * 60 * 60;

    fn blob() -> Sha256 {
        "a".repeat(64).parse().expect("hash")
    }

    /// Writes the original of the test assets' blob and a thumbnail and transcode for `assets`.
    fn files(app: &TestApp, assets: &[Uuid]) {
        let original = app.state().storage().original_path(blob());
        std::fs::create_dir_all(original.parent().expect("parent")).expect("directory");
        std::fs::write(&original, b"bytes").expect("original");
        for &asset in assets {
            let thumbnail = app.state().derived().path(asset, Rendition::Thumbnail);
            std::fs::create_dir_all(thumbnail.parent().expect("parent")).expect("directory");
            std::fs::write(thumbnail, b"jpeg").expect("thumbnail");
            std::fs::write(app.state().derived().transcode_path(asset, blob()), b"mp4").expect("transcode");
        }
    }

    async fn trash_since(app: &TestApp, session: &Session, asset: Uuid, seconds_ago: i64) {
        app.sql(
            "UPDATE assets SET trashed_at = ?1, trashed_by = ?2 WHERE id = ?3",
            (db::now() - seconds_ago, session.id.clone(), asset.to_string()),
        )
        .await;
    }

    /// Lets the queued removals of originals outlast their grace.
    async fn a_day_passes(app: &TestApp) {
        app.sql("UPDATE file_removals SET created_at = created_at - ?1", [DAY]).await;
    }

    async fn exists(app: &TestApp, asset: Uuid) -> bool {
        app.query_i64("SELECT count(*) FROM assets WHERE id = ?1", [asset.to_string()]).await == 1
    }

    #[tokio::test]
    async fn purges_what_stayed_in_the_trash_long_enough_with_files_no_other_asset_needs() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (expired, recent, kept) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        files(&app, &[expired, recent, kept]);
        trash_since(&app, &anna, expired, 30 * DAY + 1).await;
        trash_since(&app, &anna, recent, 30 * DAY - 60).await;
        app.sql(
            "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES ('cloud', ?1, 'k', ?2, 0)",
            [anna.id.clone(), expired.to_string()],
        )
        .await;

        purge(app.state()).await.expect("purge");

        assert!(!exists(&app, expired).await && exists(&app, recent).await && exists(&app, kept).await);
        assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE asset_id = ?1", [expired.to_string()]).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM asset_keys", []).await, 0);
        let departed =
            "SELECT count(*) FROM asset_departures WHERE asset_id = ?1 AND seq = (SELECT value FROM sequence)";
        assert_eq!(app.query_i64(departed, [expired.to_string()]).await, 1, "sync learns that it is gone");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'remove_files'", []).await, 1);

        remove_files(app.state()).await.expect("remove");

        let derived = app.state().derived();
        assert!(!derived.transcode_path(expired, blob()).exists());
        assert!(!derived.asset_dir(expired).exists());
        assert!(derived.path(recent, Rendition::Thumbnail).exists());
        assert!(app.state().storage().original_path(blob()).exists(), "the other assets still use the original");
        assert_eq!(app.query_i64("SELECT count(*) FROM blobs", []).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals", []).await, 0);
    }

    #[tokio::test]
    async fn the_last_asset_of_an_original_takes_it_along() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        app.sql("UPDATE settings SET trash_days = 1", []).await;
        let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
        files(&app, &[first, second]);
        trash_since(&app, &anna, first, DAY + 1).await;
        trash_since(&app, &anna, second, DAY + 1).await;

        purge(app.state()).await.expect("purge");
        assert_eq!(app.query_i64("SELECT count(*) FROM blobs", []).await, 0);
        assert!(app.state().storage().original_path(blob()).exists(), "removed only by the removal job");
        remove_files(app.state()).await.expect("remove");
        assert!(app.state().storage().original_path(blob()).exists(), "kept for a day, for the file backup");
        assert!(!app.state().derived().asset_dir(first).exists(), "derived files go at once");
        a_day_passes(&app).await;
        remove_files(app.state()).await.expect("remove");

        assert!(!app.state().storage().original_path(blob()).exists());
        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals", []).await, 0);
        remove_files(app.state()).await.expect("nothing left to remove");
    }

    #[tokio::test]
    async fn an_original_stored_again_before_its_removal_is_kept() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let gone = asset(&app, &anna).await;
        files(&app, &[gone]);
        trash_since(&app, &anna, gone, 31 * DAY).await;
        purge(app.state()).await.expect("purge");

        let again = asset(&app, &anna).await;
        a_day_passes(&app).await;
        remove_files(app.state()).await.expect("remove");

        assert!(exists(&app, again).await);
        assert!(app.state().storage().original_path(blob()).exists());
        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals", []).await, 0);
    }

    #[tokio::test]
    async fn files_that_are_gone_already_count_as_removed() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let gone = asset(&app, &anna).await;
        trash_since(&app, &anna, gone, 31 * DAY).await;
        purge(app.state()).await.expect("purge");
        a_day_passes(&app).await;

        remove_files(app.state()).await.expect("remove");

        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals", []).await, 0);
    }

    #[tokio::test]
    async fn a_removal_that_fails_stays_queued() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let gone = asset(&app, &anna).await;
        trash_since(&app, &anna, gone, 31 * DAY).await;
        purge(app.state()).await.expect("purge");
        let original = app.state().storage().original_path(blob());
        std::fs::create_dir_all(original.join("not a file")).expect("a directory where the file was");
        a_day_passes(&app).await;

        assert!(remove_files(app.state()).await.is_err());

        assert_eq!(app.query_i64("SELECT count(*) FROM file_removals WHERE kind = 'original'", []).await, 1);
    }

    #[tokio::test]
    async fn purging_a_burst_photo_restacks_the_rest() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let burst = [asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await];
        for (index, id) in burst.iter().enumerate() {
            app.sql(
                "UPDATE assets SET burst_id = 'b', captured_local = ?1, captured_nanos = 0, capture_source = 'local' \
                 WHERE id = ?2",
                (i64::try_from(index).expect("small"), id.to_string()),
            )
            .await;
        }
        let library = app.query_text("SELECT library_id FROM assets LIMIT 1").await;
        app.store()
            .write(move |tx| {
                db::stacks::restack_burst(tx, library.parse().expect("id"), "b", 0)?;
                Ok::<_, crate::error::Error>(())
            })
            .await
            .expect("stacked");
        trash_since(&app, &anna, burst[0], 31 * DAY).await;

        purge(app.state()).await.expect("purge");

        assert_eq!(app.query_text("SELECT key_asset_id FROM stacks").await, burst[1].to_string());
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE stack_id IS NOT NULL", []).await, 2);

        trash_since(&app, &anna, burst[1], 31 * DAY).await;
        purge(app.state()).await.expect("purge");
        assert_eq!(app.query_i64("SELECT count(*) FROM stacks", []).await, 0, "one photo is no stack");
        assert_eq!(app.query_i64("SELECT count(*) FROM stack_deletions", []).await, 1);
    }

    #[tokio::test]
    async fn an_imported_asset_is_purged_with_what_its_import_applied_but_the_import_remembers_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        app.sql(
            "INSERT INTO immich_sources (id, user_id, base_url, api_key, immich_user_id, immich_user_name, created_at, \
             updated_at) VALUES ('s', ?1, 'http://nas:2283', x'00', 'i', 'Anna', 0, 0)",
            [anna.id.clone()],
        )
        .await;
        app.sql("INSERT INTO immich_assets (source_id, immich_id, favourite, archived) VALUES ('s', 'i1', 0, 0)", [])
            .await;
        app.sql(
            "INSERT INTO immich_applied (source_id, asset_id, favourite, archived) VALUES ('s', ?1, 0, 0)",
            [id.to_string()],
        )
        .await;
        trash_since(&app, &anna, id, 31 * DAY).await;

        purge(app.state()).await.expect("purge");

        assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM immich_applied", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM immich_assets", []).await, 1);
    }
}
