//! Photos in full size for clients that cannot read their files, such as HEIC and RAW in a browser.

use uuid::Uuid;

use super::{JobError, edit, trash};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

pub(super) async fn run(state: &AppState, asset: Uuid, resource: Uuid) -> Result<(), JobError> {
    let picture =
        state.store().read(move |conn| Ok::<_, Error>(db::resources::picture(conn, asset, resource)?)).await?;
    let made = state.derived().unedited_path(asset, resource);
    // Whoever asks just as a run ends queues another, which finds the file.
    if let Some(picture) = picture
        && !tokio::fs::try_exists(&made).await?
    {
        let raw = serde_json::from_str(&picture.metadata)?;
        let parsed = elea_media::parse(&raw)?;
        let original = edit::intact(state, picture.sha256).await?;
        tokio::fs::create_dir_all(state.derived().unedited_dir()).await?;
        state.media().render_unedited(&original, &elea_media::Metadata { raw, parsed }, &made).await?;
    }
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}
