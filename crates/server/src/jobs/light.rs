//! The light behind photos with a RAW, for editors and for edits that start from the sensor data.

use std::path::{Path, PathBuf};

use elea_media::{Error as MediaError, Metadata, Origin};
use elea_protocol::RAW_PROCESS;

use super::{DrawEdit, DrawLight, Job, JobError, Priority, edit, enqueue, trash};
use crate::db;
use crate::db::assets::DisplaySource;
use crate::db::lights::{Known, Pair};
use crate::error::Error;
use crate::state::AppState;
use crate::storage::Sha256;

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
    if let Some((pair, metadata, known)) = found
        && let Ok(known) = known.transpose()
    {
        let light = state.derived().light_path(asset, resource, pair.process, pair.raw);
        // Whoever asks just as a run ends queues another, which finds both. A run that broke off left the light alone.
        if known.is_none() || !tokio::fs::try_exists(&light).await? {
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

/// The camera file `raw` and how the picture in the file `source` comes from its data. What was found before stands.
/// `None` when there is no such file or its data is of no use.
pub(super) async fn behind(
    state: &AppState,
    source: &DisplaySource,
    raw: Option<Sha256>,
) -> Result<Option<(PathBuf, Origin)>, JobError> {
    let Some(raw) = raw else { return Ok(None) };
    let pair = Pair { raw, picture: source.sha256, process: source.raw };
    let known = move |conn: &rusqlite::Connection| Ok::<_, Error>(db::lights::origin(conn, pair, RAW_PROCESS)?);
    let known = if let Some(known) = state.store().read(known).await? {
        known
    } else {
        let unused = tempfile::tempdir_in(state.derived().tmp_dir())?;
        make(state, pair, &source.metadata, None, &unused.path().join("light.jpg")).await?
    };
    let Ok(origin) = known else { return Ok(None) };
    Ok(Some((edit::intact(state, raw).await?, origin)))
}

/// Makes the light and keeps how the picture comes from it, unless another run was faster: then that stands, for the
/// light as well. Where the data is of no use, all states of photos that would start from it start from the picture from
/// then on.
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
    let keep = move |tx: &rusqlite::Transaction<'_>| {
        let stands = db::lights::keep(tx, pair, RAW_PROCESS, kept)?;
        if stands.is_err() {
            for asset in db::lights::photos(tx, pair)? {
                if db::edits::leave_data(tx, asset)? {
                    enqueue(tx, &Job::DrawEdit(DrawEdit { asset }), Priority::Edit)?;
                }
            }
        }
        Ok::<_, Error>(stands)
    };
    let stands = state.change(keep).await?;
    state.jobs_queued();
    if let Ok(origin) = &stands
        && stands != found
    {
        state.media().render_light(&shown, &metadata, pair.process, &camera, Some(origin.clone()), out).await?;
    }
    Ok(stands)
}
