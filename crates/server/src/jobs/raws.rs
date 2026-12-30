//! Looks for the RAWs that show what is developed of them among the photos stored before there was a better way for it, a
//! batch per run, and has them drawn anew. What is left to look at is in the database, so a restart costs at most the batch.

use elea_media::Metadata;

use super::{Derive, Job, JobError, Priority};
use crate::db;
use crate::db::raws::Pending;
use crate::error::Error;
use crate::state::AppState;

/// How many photos one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 50;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let batch = state.store().read(|conn| Ok::<_, Error>(db::raws::pending(conn, BATCH)?)).await?;
    if batch.is_empty() {
        return Ok(());
    }
    let full = batch.len() == usize::try_from(BATCH)?;
    let look = async {
        let mut found = Vec::with_capacity(batch.len());
        for pending in batch {
            let needs_developing = needs_developing(state, &pending).await;
            found.push((pending.asset, needs_developing));
        }
        Ok::<_, JobError>(found)
    };
    let mut found = Vec::new();
    for (asset, needs_developing) in state.storage().reach().judging(look).await? {
        if let Err(error) = &needs_developing {
            tracing::warn!(%error, %asset, "cannot look for the JPEG in a RAW");
        }
        found.push((asset, needs_developing.ok()));
    }
    // Files that cannot be read wait for the next hour, not for a run that starts at once.
    let more = full && found.iter().any(|(_, needs_developing)| needs_developing.is_some());
    state
        .change(move |tx| {
            for (asset, needs_developing) in found {
                let Some(needs_developing) = needs_developing else {
                    db::raws::postpone(tx, asset)?;
                    continue;
                };
                if db::raws::settle(tx, asset, needs_developing, db::now_ms())? {
                    super::enqueue(tx, &Job::Derive(Derive { asset }), Priority::Idle)?;
                }
            }
            if more {
                super::enqueue(tx, &Job::FindRawsToRedraw, Priority::Idle)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

async fn needs_developing(state: &AppState, pending: &Pending) -> Result<bool, JobError> {
    for (sha256, metadata) in &pending.raws {
        let raw = serde_json::from_str(metadata)?;
        let metadata = Metadata { parsed: elea_media::parse(&raw)?, raw };
        if state.media().needs_developing(&state.storage().original_path(*sha256), &metadata).await? {
            return Ok(true);
        }
    }
    Ok(false)
}
