//! The parts that trimmed videos show: a video of the part alone to play, always from the whole one, and a copy of it as
//! it was recorded for a download.

use std::path::Path;

use elea_media::{Error as MediaError, Renditions};
use uuid::Uuid;

use super::transcode::space_runs_short;
use super::{CutVideo, Job, JobError, Postponed, Priority, edit, make_of_original, trash};
use crate::db;
use crate::db::trims::{Download, Order, PartCopy, Rendering, cut};
use crate::derived::Rendition;
use crate::error::Error;
use crate::state::AppState;

/// The most bytes a second of a light version, sound included.
const LIGHT_BYTES: u64 = 1_100_000;

/// Makes the video of the part that `asset` shows unless it is there already. Until then, and when that fails, guests
/// see nothing of the asset, and its members the part of the whole video.
pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    // Ids grow with time, so this one is above those of all videos made before what is read next.
    let id = Uuid::now_v7();
    let order = state.store().read(move |conn| Ok::<_, Error>(db::trims::order(conn, asset)?)).await?;
    let Some(order) = order else {
        state.derived().remove_trimmed(asset, |made| made < id).await?;
        return Ok(());
    };
    if let Some(last) = &order.last
        && last.trim == order.trim
        && last.source == order.source.sha256
        && state.derived().has_trimmed(asset, last.id).await?
    {
        return Ok(());
    }
    let visit = state.storage().reach().visit().await?;
    match make(state, asset, id, &order).await {
        Ok(rendering) => {
            // Of a file that went away the video may be only a part, and whether it can be copied is not known.
            if let Err(away) = state.storage().reach().still(visit).await {
                state.derived().remove_trimmed(asset, |made| made == id).await?;
                return Err(away.into());
            }
            record(state, asset, order, rendering).await
        }
        Err(error) => {
            state.derived().remove_trimmed(asset, |made| made == id).await?;
            if !error.is::<Postponed>() {
                // A file that went away with its share is no reason to give the trim up.
                state.storage().reach().still(visit).await?;
                state.change(move |tx| Ok(db::trims::fail(tx, asset, order.trim)?)).await?;
            }
            Err(error)
        }
    }
}

async fn make(state: &AppState, asset: Uuid, id: Uuid, order: &Order) -> Result<Rendering, JobError> {
    let (derived, media) = (state.derived(), state.media());
    let sha256 = order.source.sha256;
    let cut = cut(order.trim);
    if !state.space().fits_derived(cut.length().as_secs().saturating_add(1).saturating_mul(LIGHT_BYTES)).await {
        return Err(Postponed.into());
    }
    let original = state.storage().original_path(sha256);
    let probe = state.probes().get(media, sha256, &original, order.source.clip).await?;
    // The light version has a quarter of the pixels to decode, and nobody sees the difference.
    let light = derived.transcode_path(asset, sha256);
    let source = if tokio::fs::try_exists(&light).await? {
        (light.as_path(), &media.probe(&light, None).await?)
    } else {
        (original.as_path(), &*probe)
    };
    tokio::fs::create_dir_all(derived.asset_dir(asset)).await?;
    let video = derived.trimmed_path(asset, id, None);
    tokio::select! {
        done = media.trim(source.0, source.1, cut, &video) => done?,
        () = space_runs_short(state) => return Err(Postponed.into()),
    }
    let (thumbnail, preview) = (
        derived.trimmed_path(asset, id, Some(Rendition::Thumbnail)),
        derived.trimmed_path(asset, id, Some(Rendition::Preview)),
    );
    let made = media.probe(&video, None).await?;
    let rendered = media.render_video(&video, &made, Renditions { thumbnail: &thumbnail, preview: &preview }).await?;
    let copy = match media.copy_delay(&original, &probe, cut).await {
        Ok(delay) => delay.map(|delay| PartCopy {
            delay_ms: u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
            format: probe.copy_format(),
        }),
        Err(error) => {
            uncopied(asset, error)?;
            None
        }
    };
    Ok(Rendering { id, trim: order.trim, source: sha256, thumbhash: edit::versioned(rendered.thumbhash, id), copy })
}

/// Shows the video made and removes those before it. One that is out of date goes itself: a later job makes or made the
/// one that is wanted.
async fn record(state: &AppState, asset: Uuid, order: Order, rendering: Rendering) -> Result<(), JobError> {
    let id = rendering.id;
    let shown = state
        .change(move |tx| {
            trash::remove_derived_if_gone(tx, asset)?;
            Ok::<_, Error>(db::trims::record(tx, asset, &order, &rendering)?)
        })
        .await?;
    state.derived().remove_trimmed(asset, |made| if shown { made < id } else { made == id }).await?;
    Ok(())
}

/// Makes what a download of a trimmed video holds, unless it is there. Where the part cannot be copied from the
/// original, that is the video made of it.
pub(super) async fn copy(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let find = async || state.store().read(move |conn| Ok::<_, Error>(db::trims::download(conn, asset)?)).await;
    let derived = state.derived();
    // Whoever asks just as a run ends queues another, which finds the file.
    if let Some(download) = find().await?
        && !tokio::fs::try_exists(download.path(derived, asset)).await?
    {
        if !state.space().fits_derived(download.size).await {
            return Err(Postponed.into());
        }
        tokio::fs::create_dir_all(derived.trimmed_dir()).await?;
        let id = download.rendering.id;
        let path = download.path(derived, asset);
        if !make_of_original(state, &path, async |file| copy_original(state, asset, &download, file).await).await? {
            if download.rendering.copy.is_some() {
                state.change(move |tx| Ok::<_, Error>(db::trims::give_up_copy(tx, asset, id)?)).await?;
            }
            let video = derived.trimmed_path(asset, id, None);
            if !tokio::fs::try_exists(&video).await? {
                // It is made again first, and whoever waits asks once more.
                let job = Job::CutVideo(CutVideo { asset });
                state.store().write(move |tx| super::enqueue(tx, &job, Priority::Edit)).await?;
                state.jobs_queued();
                return Ok(());
            }
            let mut download = download;
            download.rendering.copy = None;
            state.media().copy_light_video(&video, download.facts(), &download.path(derived, asset)).await?;
        }
    }
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

async fn copy_original(state: &AppState, asset: Uuid, download: &Download, to: &Path) -> Result<bool, JobError> {
    let Rendering { trim, source, copy: Some(_), .. } = download.rendering else { return Ok(false) };
    let original = state.storage().original_path(source);
    let probe = state.probes().get(state.media(), source, &original, None).await?;
    let copied = state.media().copy_video(&original, &probe, Some(cut(trim)), download.facts(), to).await;
    Ok(match copied {
        Ok(copied) => copied.is_some(),
        Err(error) => {
            uncopied(asset, error)?;
            false
        }
    })
}

/// A part that cannot be copied is no failure, unless the tools are to blame.
pub(super) fn uncopied(asset: Uuid, error: MediaError) -> Result<(), MediaError> {
    match error {
        MediaError::Failed { .. } | MediaError::Output { .. } => {
            tracing::warn!(%asset, %error, "the part of a video cannot be copied");
            Ok(())
        }
        error => Err(error),
    }
}
