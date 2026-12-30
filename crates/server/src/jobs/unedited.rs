//! Photos without their edits: in full size for clients that cannot read their files, such as HEIC and RAW in a browser,
//! and as previews in the colours of their files for editors.

use super::{DrawUnedited, JobError, edit, trash};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

pub(super) async fn run(
    state: &AppState,
    DrawUnedited { asset, resource, preview }: DrawUnedited,
) -> Result<(), JobError> {
    let picture =
        state.store().read(move |conn| Ok::<_, Error>(db::resources::picture(conn, asset, resource)?)).await?;
    let derived = state.derived();
    let path = |raw| {
        if preview {
            derived.wide_preview_path(asset, resource, raw)
        } else {
            derived.unedited_path(asset, resource, raw)
        }
    };
    // Whoever asks just as a run ends queues another, which finds the file.
    if let Some((made, picture)) = picture.map(|picture| (path(picture.raw), picture))
        && !tokio::fs::try_exists(&made).await?
    {
        let raw = serde_json::from_str(&picture.metadata)?;
        let parsed = elea_media::parse(&raw)?;
        let original = edit::intact(state, picture.sha256).await?;
        let metadata = elea_media::Metadata { raw, parsed };
        tokio::fs::create_dir_all(derived.unedited_dir()).await?;
        if !preview {
            state.media().render_unedited(&original, &metadata, picture.raw, &made).await?;
        } else if !state.media().render_wide_preview(&original, &metadata, picture.raw, &made).await? {
            tokio::fs::write(&made, []).await?;
        }
    }
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}
