//! Reads the stars and keywords of the assets stored before the server did so on arrival, a batch per run. They are in
//! what exiftool said then, so no file is opened.

use elea_media::Labels;

use super::{Job, JobError, Priority};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// How many assets one run looks at; a full batch queues the next run, so other jobs get their turn in between.
const BATCH: u32 = 200;

pub(super) async fn run(state: &AppState) -> Result<(), JobError> {
    let batch = state.store().read(|conn| Ok::<_, Error>(db::labels::pending(conn, BATCH)?)).await?;
    if batch.is_empty() {
        return Ok(());
    }
    let more = batch.len() == usize::try_from(BATCH)?;
    let mut found = Vec::with_capacity(batch.len());
    for pending in batch {
        let mut labels = Vec::with_capacity(pending.metadata.len());
        for metadata in &pending.metadata {
            labels.push(Labels::of(&serde_json::from_str(metadata)?));
        }
        found.push((pending.asset, labels));
    }
    state
        .change(move |tx| {
            for (asset, labels) in &found {
                db::labels::record(tx, *asset, labels)?;
            }
            if more {
                super::enqueue(tx, &Job::ReadLabels, Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    if more {
        state.jobs_queued();
    }
    Ok(())
}
