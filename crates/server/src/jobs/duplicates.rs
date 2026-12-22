//! Finds suggested duplicates for the assets whose perceptual hash or library changed since they were last checked,
//! a batch per run: a library's hashes are compared in memory, the matches checked and grouped in one transaction.

use std::collections::BTreeSet;

use super::{Job, JobError, Priority};
use crate::db;
use crate::db::duplicates::Unchecked;
use crate::duplicates::TIMED_DISTANCE;
use crate::error::Error;
use crate::state::AppState;

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod tests;

/// How many assets one run checks; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 200;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let batch: Vec<Unchecked> =
        state.store().read(|conn| Ok::<_, Error>(db::duplicates::unchecked(conn, BATCH)?)).await?;
    let libraries: BTreeSet<_> = batch.iter().map(|unchecked| unchecked.library).collect();
    let mut nearby = vec![Vec::new(); batch.len()];
    for library in libraries {
        let hashes = state.store().read(move |conn| Ok::<_, Error>(db::duplicates::hashes(conn, library)?)).await?;
        for (unchecked, nearby) in batch.iter().zip(&mut nearby).filter(|(unchecked, _)| unchecked.library == library) {
            *nearby = hashes
                .iter()
                .filter(|(id, kind, phash)| {
                    *id != unchecked.asset
                        && *kind == unchecked.kind
                        && phash.distance(unchecked.phash) <= TIMED_DISTANCE
                })
                .map(|(id, ..)| *id)
                .collect();
        }
    }
    let more = batch.len() == usize::try_from(BATCH)?;
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            for (unchecked, nearby) in batch.iter().zip(&nearby) {
                db::duplicates::check(tx, unchecked, nearby, now)?;
            }
            if more {
                super::enqueue(tx, &Job::FindDuplicates, Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    if more {
        state.jobs_queued();
    }
    Ok(())
}
