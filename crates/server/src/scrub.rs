//! The scrub: reads stored originals again in the background, a slice each night, and records per original when it
//! was read, when its bytes last matched and what is wrong. It reports and never repairs.
//!
//! Each run takes the originals read longest ago, never read ones first, up to a thirtieth of all bytes and at least
//! 1 GiB, so every original is read about once a month without the disk being busy for long.

use elea_protocol::OriginalProblem;

use crate::db;
use crate::db::blob_checks::Due;
use crate::error::Error;
use crate::state::AppState;
use crate::storage::{Problem, Sha256};

/// Every original is read about once in this many runs.
const RUNS_PER_CYCLE: u64 = 30;
/// A run reads at least this many bytes, so a small library is read through quickly.
const MIN_BYTES: u64 = 1 << 30;
/// Findings are saved this many at a time; a run stopped in between reads the rest again next time.
const BATCH: usize = 64;

/// Reads the next slice of originals and records what it finds.
pub async fn run(state: &AppState) -> Result<(), Error> {
    let (missing, bytes) = state
        .store()
        .read(|conn| {
            let bytes = (db::blob_checks::total_size(conn)? / RUNS_PER_CYCLE).max(MIN_BYTES);
            Ok::<_, Error>((db::blob_checks::missing(conn)?, bytes))
        })
        .await?;
    // Those that are back come first, or they would be told as missing for a month.
    let missing = missing.into_iter().map(|blob| (blob, blob.sha256, blob.size)).collect();
    let mut due = state.storage().held(missing).await.map_err(Error::internal)?;
    due.extend(state.store().read(move |conn| Ok::<_, Error>(db::blob_checks::due(conn, bytes)?)).await?);
    for blobs in due.chunks(BATCH) {
        // They count only if the originals were within reach all along.
        let found = state.storage().reach().judging(read(state, blobs)).await?;
        for (sha256, problem) in &found {
            if let Some(problem) = problem {
                tracing::warn!(%sha256, %problem, "an original is missing or damaged");
            }
        }
        save(state, found.into_iter().map(|(sha256, problem)| (sha256, problem.as_ref().map(kind))).collect()).await?;
    }
    Ok(())
}

async fn read(state: &AppState, blobs: &[Due]) -> Result<Vec<(Sha256, Option<Problem>)>, Error> {
    let mut found = Vec::with_capacity(blobs.len());
    for &Due { sha256, size } in blobs {
        let storage = state.storage().clone();
        let check = tokio::task::spawn_blocking(move || storage.check(sha256, size).err());
        found.push((sha256, check.await.map_err(Error::internal)?));
    }
    Ok(found)
}

async fn save(state: &AppState, found: Vec<(Sha256, Option<OriginalProblem>)>) -> Result<(), Error> {
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            for (sha256, problem) in found {
                db::blob_checks::record(tx, sha256, now, problem)?;
            }
            Ok::<_, Error>(())
        })
        .await
}

pub(crate) fn kind(problem: &Problem) -> OriginalProblem {
    match problem {
        Problem::Missing => OriginalProblem::Missing,
        Problem::Size { .. } => OriginalProblem::WrongSize,
        Problem::Hash => OriginalProblem::WrongHash,
        Problem::Unreadable(_) => OriginalProblem::Unreadable,
    }
}

#[cfg(test)]
mod tests {
    use super::run;
    use crate::db;
    use crate::error::Error;
    use crate::storage::Sha256;
    use crate::testing::TestApp;

    /// Stores `bytes` as an original with its blob row.
    async fn blob(app: &TestApp, bytes: &'static [u8]) -> Sha256 {
        let staged = app.state().storage().stage(bytes, u64::MAX).await.expect("stage");
        let placed = app.state().storage().place(staged).await.expect("place");
        app.store()
            .write(move |tx| Ok::<_, Error>(db::assets::insert_blob(tx, placed.sha256, placed.size, 0)?))
            .await
            .expect("blob");
        placed.sha256
    }

    async fn problem(app: &TestApp, sha256: Sha256) -> String {
        app.store().read(move |conn| Ok::<_, Error>(db::blob_checks::problem_of(conn, sha256)?)).await.expect("read")
    }

    #[tokio::test]
    async fn an_original_not_yet_read_has_no_finding() {
        let app = TestApp::new();
        let sha256 = blob(&app, b"bytes").await;

        assert_eq!(problem(&app, sha256).await, "unread");
    }

    #[tokio::test]
    async fn records_what_is_intact_missing_or_damaged_and_repairs_nothing() {
        let app = TestApp::new();
        let intact = blob(&app, b"intact").await;
        let missing = blob(&app, b"missing").await;
        let damaged = blob(&app, b"damaged").await;
        let short = blob(&app, b"short").await;
        let storage = app.state().storage();
        std::fs::remove_file(storage.original_path(missing)).expect("remove");
        std::fs::write(storage.original_path(damaged), b"DAMAGED").expect("damage");
        std::fs::write(storage.original_path(short), b"s").expect("truncate");

        run(app.state()).await.expect("scrub");

        assert_eq!(problem(&app, intact).await, "ok");
        assert_eq!(problem(&app, missing).await, "missing");
        assert_eq!(problem(&app, damaged).await, "wrong_hash");
        assert_eq!(problem(&app, short).await, "wrong_size");
        assert!(!storage.original_path(missing).exists());
        assert_eq!(std::fs::read(storage.original_path(damaged)).expect("left as it is"), b"DAMAGED");
        assert_eq!(app.query_i64("SELECT count(*) FROM blob_checks WHERE verified_at = checked_at", []).await, 1);
    }

    #[tokio::test]
    async fn a_problem_clears_once_the_original_is_back_and_keeps_its_last_good_time() {
        let app = TestApp::new();
        let sha256 = blob(&app, b"bytes").await;
        let path = app.state().storage().original_path(sha256);
        run(app.state()).await.expect("first");
        app.sql("UPDATE blob_checks SET checked_at = 100, verified_at = 100", []).await;

        std::fs::rename(&path, path.with_extension("away")).expect("away");
        run(app.state()).await.expect("second");
        assert_eq!(problem(&app, sha256).await, "missing");
        assert_eq!(app.query_i64("SELECT verified_at FROM blob_checks", []).await, 100);

        std::fs::rename(path.with_extension("away"), &path).expect("back");
        run(app.state()).await.expect("third");
        assert_eq!(problem(&app, sha256).await, "ok");
        assert!(app.query_i64("SELECT verified_at FROM blob_checks", []).await > 100);
    }

    #[tokio::test]
    async fn reads_unread_originals_first_then_those_read_longest_ago_up_to_the_slice() {
        let app = TestApp::new();
        let old = blob(&app, b"old").await;
        let recent = blob(&app, b"recent").await;
        let new = blob(&app, b"new").await;
        app.store()
            .write(move |tx| {
                db::blob_checks::record(tx, old, 10, None)?;
                db::blob_checks::record(tx, recent, 20, None)?;
                Ok::<_, Error>(())
            })
            .await
            .expect("earlier checks");

        let due = |bytes| app.store().read(move |conn| Ok::<_, Error>(db::blob_checks::due(conn, bytes)?));
        let order: Vec<Sha256> = due(u64::MAX).await.expect("due").into_iter().map(|due| due.sha256).collect();
        let one = due(1).await.expect("due");
        let none_needed = due(0).await.expect("due");

        assert_eq!(order, [new, old, recent]);
        assert_eq!(one.iter().map(|due| due.sha256).collect::<Vec<_>>(), [new]);
        assert_eq!(none_needed, []);
    }

    #[tokio::test]
    async fn a_server_without_originals_has_nothing_to_read() {
        let app = TestApp::new();

        run(app.state()).await.expect("scrub");

        assert_eq!(app.query_i64("SELECT count(*) FROM blob_checks", []).await, 0);
    }
}
