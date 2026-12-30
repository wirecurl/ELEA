//! The preview of a photo among an asset's resources that the asset does not show, such as the one a phone edited.

use uuid::Uuid;

use super::{JobError, trash};
use crate::db;
use crate::error::Error;
use crate::state::AppState;

pub(super) async fn run(state: &AppState, asset: Uuid, resource: Uuid) -> Result<(), JobError> {
    let picture =
        state.store().read(move |conn| Ok::<_, Error>(db::resources::picture(conn, asset, resource)?)).await?;
    if let Some(picture) = picture {
        let raw = serde_json::from_str(&picture.metadata)?;
        let parsed = elea_media::parse(&raw)?;
        let preview = state.derived().resource_preview_path(asset, resource, picture.raw);
        tokio::fs::create_dir_all(state.derived().asset_dir(asset)).await?;
        state
            .media()
            .render_preview(
                &state.storage().original_path(picture.sha256),
                &elea_media::Metadata { raw, parsed },
                picture.raw,
                &preview,
            )
            .await?;
    }
    // One that is gone may hold the file of an attempt that failed.
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use elea_media::RawProcess;
    use uuid::Uuid;

    use super::run;
    use crate::jobs::trash::remove_files;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn the_file_of_a_failed_attempt_goes_once_the_asset_is_gone() {
        let app = TestApp::new();
        let (asset, resource) = (Uuid::now_v7(), Uuid::now_v7());
        let preview = app.state().derived().resource_preview_path(asset, resource, RawProcess::Plain);
        std::fs::create_dir_all(app.state().derived().asset_dir(asset)).expect("directory");
        std::fs::write(&preview, b"half a jpeg").expect("preview");

        run(app.state(), asset, resource).await.expect("nothing to render");
        remove_files(app.state()).await.expect("remove");

        assert!(!app.state().derived().asset_dir(asset).exists());
    }
}
