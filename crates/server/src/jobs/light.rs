//! The light behind photos with a RAW, for editors.

use std::path::Path;

use elea_media::{Error as MediaError, Metadata, Origin};
use elea_protocol::RAW_PROCESS;

use super::{DrawLight, JobError, edit, trash};
use crate::db;
use crate::db::lights::{Known, Pair};
use crate::error::Error;
use crate::state::AppState;

/// Makes the light under the preview of what `asset` shows, and with it finds how that comes from the light. That it
/// cannot be done is an answer, too.
pub(super) async fn run(state: &AppState, DrawLight { asset, resource }: DrawLight) -> Result<(), JobError> {
    let found = state
        .store()
        .read(move |conn| {
            let (Some(picture), Some(raw)) =
                (db::resources::picture(conn, asset, resource)?, db::lights::raw(conn, asset)?)
            else {
                return Ok(None);
            };
            let pair = Pair { raw, picture: picture.sha256, process: picture.raw };
            let known = db::lights::origin(conn, pair, RAW_PROCESS)?;
            Ok::<_, Error>(Some((pair, picture.metadata, known)))
        })
        .await?;
    // Whoever asks just as a run ends queues another, which finds the file.
    if let Some((pair, metadata, known)) = found
        && let Ok(known) = known.transpose()
    {
        let light = state.derived().light_path(asset, resource, pair.process);
        if !tokio::fs::try_exists(&light).await? {
            tokio::fs::create_dir_all(state.derived().unedited_dir()).await?;
            if let Err(refusal) = make(state, pair, &metadata, known, &light).await? {
                tracing::info!(%asset, %refusal, "no edit can start from the sensor data of this RAW");
            }
        }
    }
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

async fn make(
    state: &AppState,
    pair: Pair,
    metadata: &str,
    known: Option<Origin>,
    out: &Path,
) -> Result<Known, JobError> {
    let parsed = serde_json::from_str(metadata)?;
    let metadata = Metadata { parsed: elea_media::parse(&parsed)?, raw: parsed };
    let shown = edit::intact(state, pair.picture).await?;
    let camera = if pair.raw == pair.picture { shown.clone() } else { edit::intact(state, pair.raw).await? };
    let found = match state.media().render_light(&shown, &metadata, pair.process, &camera, known, out).await {
        Ok(origin) => Ok(origin),
        Err(MediaError::Undeveloped(refusal)) => Err(refusal),
        Err(error) => return Err(error.into()),
    };
    let kept = found.clone();
    state.store().write(move |tx| Ok::<_, Error>(db::lights::keep(tx, pair, RAW_PROCESS, &kept)?)).await?;
    Ok(found)
}
