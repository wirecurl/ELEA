//! The jobs of finding subjects and the sky: downloading the models. A photo is only looked at when somebody asks.

use elea_protocol::SubjectKind;

use super::{Job, JobError, Priority, enqueue};
use crate::db;
use crate::error::Error;
use crate::ml::FilesFailure;
use crate::state::AppState;

/// Looks at the model files at start, and downloads the one for subjects when finding them is on and it is missing. Those for
/// the sky came later, so an admin who turned this on before is asked first.
pub(super) async fn prepare(state: &AppState) {
    for kind in [SubjectKind::Subject, SubjectKind::Sky] {
        let looking = state.clone();
        match tokio::task::spawn_blocking(move || looking.subjects().finder(kind).check()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::error!(%error, ?kind, "cannot look at the files of the subject models"),
            Err(error) => tracing::error!(%error, ?kind, "cannot look at the files of the subject models"),
        }
    }
    match enabled(state).await {
        Ok(true) if !state.subjects().finder(SubjectKind::Subject).ready() => {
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

pub(super) async fn download(state: &AppState, kind: SubjectKind) -> Result<(), JobError> {
    let finder = state.subjects().finder(kind);
    if !enabled(state).await? {
        return Ok(());
    }
    if !finder.ready() && !state.space().fits_derived(finder.room()).await {
        return Err(finder.refuse(FilesFailure::Space { needed: finder.room() }).into());
    }
    finder.download().await?;
    Ok(())
}

async fn enabled(state: &AppState) -> Result<bool, Error> {
    state.store().read(|conn| Ok::<_, Error>(db::settings::subjects_enabled(conn)?)).await
}
