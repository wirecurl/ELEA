//! The job of finding subjects: downloading the model. A photo is only looked at when somebody asks for its subject.

use super::{Job, JobError, Priority, enqueue};
use crate::db;
use crate::error::Error;
use crate::ml::FilesFailure;
use crate::state::AppState;

/// Looks at the model file at start, and downloads it when finding subjects is on and it is missing.
pub(super) async fn prepare(state: &AppState) {
    let looking = state.clone();
    match tokio::task::spawn_blocking(move || looking.subjects().models().check()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!(%error, "cannot look at the file of the subject model"),
        Err(error) => tracing::error!(%error, "cannot look at the file of the subject model"),
    }
    match enabled(state).await {
        Ok(true) if !state.subjects().models().ready() => {
            let queued = state.store().write(|tx| enqueue(tx, &Job::DownloadSubjectModel, Priority::Backlog)).await;
            if let Err(error) = queued {
                tracing::error!(%error, "cannot queue the download of the subject model");
            }
            state.jobs_queued();
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, "cannot read whether finding subjects is on"),
    }
}

pub(super) async fn download(state: &AppState) -> Result<(), JobError> {
    let models = state.subjects().models();
    if !enabled(state).await? {
        return Ok(());
    }
    if !models.ready() && !state.space().fits_derived(models.room()).await {
        return Err(models.refuse(FilesFailure::Space { needed: models.room() }).into());
    }
    models.download().await?;
    Ok(())
}

async fn enabled(state: &AppState) -> Result<bool, Error> {
    state.store().read(|conn| Ok::<_, Error>(db::settings::subjects_enabled(conn)?)).await
}
