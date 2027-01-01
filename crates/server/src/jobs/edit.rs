//! Drawing edited photos, always from the file as it arrived.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use elea_color::{Cube, Relight, Subject};
use elea_media::{EditedFiles, EditedPicture, Metadata, Named, Renditions, SensorData, Start, read_subject};
use elea_protocol::{Mask, PhotoEdit};
use uuid::Uuid;

use super::{JobError, light, trash};
use crate::db;
use crate::db::assets::DisplaySource;
use crate::db::edits::{Order, Rendering};
use crate::derived::Rendition;
use crate::error::Error;
use crate::state::AppState;
use crate::storage::{Sha256, Storage};

/// Draws the edit of `asset` unless what it shows is that already. Until then, and when that fails, the asset shows
/// what it did before.
pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    // Ids grow with time, so this one is above those of all pictures drawn before what is read next.
    let id = Uuid::now_v7();
    loop {
        let order = state.store().read(move |conn| Ok::<_, Error>(db::edits::order(conn, asset)?)).await?;
        let Some(order) = order else {
            state.derived().remove_edited(asset, |drawn| drawn < id).await?;
            return Ok(());
        };
        if let Some(last) = &order.last
            && last.settings == order.settings
            && last.source == order.source.sha256
            && state.derived().has_edited(asset, last.id).await?
        {
            return Ok(());
        }
        let visit = state.storage().reach().visit().await?;
        match draw(state, asset, id, &order).await {
            Ok(Some(rendering)) => return record(state, asset, order, rendering).await,
            Ok(None) => {
                tracing::info!(%asset, "the edit starts from the picture, as the sensor data is of no use");
                state.change(move |tx| Ok(db::edits::leave_data(tx, asset)?)).await?;
            }
            Err(error) => {
                state.derived().remove_edited(asset, |drawn| drawn == id).await?;
                // A file that went away with its share is no reason to give the edit up.
                state.storage().reach().still(visit).await?;
                state.change(move |tx| Ok(db::edits::fail(tx, asset, &order.settings)?)).await?;
                return Err(error);
            }
        }
    }
}

/// `None` as from [`render`].
async fn draw(state: &AppState, asset: Uuid, id: Uuid, order: &Order) -> Result<Option<Rendering>, JobError> {
    let Order { settings, source, raw, .. } = order;
    let derived = state.derived();
    tokio::fs::create_dir_all(derived.asset_dir(asset)).await?;
    let full = derived.edited_path(asset, id, None);
    let (thumbnail, preview) = (
        derived.edited_path(asset, id, Some(Rendition::Thumbnail)),
        derived.edited_path(asset, id, Some(Rendition::Preview)),
    );
    let files = EditedFiles { full: &full, renditions: Renditions { thumbnail: &thumbnail, preview: &preview } };
    let Some(drawn) = render(state, asset, source, *raw, settings, files).await? else { return Ok(None) };
    let size = tokio::fs::metadata(&full).await?.len();
    let sha256 = tokio::task::spawn_blocking(move || Storage::hash_file(&full)).await??;
    Ok(Some(Rendering {
        id,
        geometry: order.geometry(id),
        settings: settings.clone(),
        source: source.sha256,
        source_width: drawn.source_width,
        source_height: drawn.source_height,
        sha256,
        size,
        width: drawn.width,
        height: drawn.height,
        thumbhash: versioned(drawn.thumbhash, id),
    }))
}

/// Draws the photo `asset` in the file `source` with `settings`, which start from the data in `raw` if they say so; `None`
/// when that is missing or of no use.
pub(super) async fn render(
    state: &AppState,
    asset: Uuid,
    source: &DisplaySource,
    raw: Option<Sha256>,
    settings: &PhotoEdit,
    files: EditedFiles<'_>,
) -> Result<Option<EditedPicture>, JobError> {
    let metadata = serde_json::from_str(&source.metadata)?;
    let metadata = Metadata { parsed: elea_media::parse(&metadata)?, raw: metadata };
    let original = intact(state, source.sha256).await?;
    let named = Named { look: look(state, settings).await?, subjects: subjects(state, asset, settings).await? };
    let light = if settings.raw.is_some() && Relight::is_asked_for(&settings.adjustments, settings.masks()) {
        let light = light::behind(state, source, raw).await?;
        if light.is_none() {
            return Ok(None);
        }
        light
    } else {
        None
    };
    let data = light.as_ref().map(|(raw, origin)| SensorData { raw, origin });
    let start = Start { process: source.raw, data };
    Ok(Some(state.media().render_edit(&original, &metadata, start, settings, &named, files).await?))
}

/// The path of an original that is what arrived. Decoders read something into nearly any bytes, which would take the
/// place of a good picture.
pub(super) async fn intact(state: &AppState, sha256: Sha256) -> Result<PathBuf, JobError> {
    let original = state.storage().original_path(sha256);
    let stored = original.clone();
    if tokio::task::spawn_blocking(move || Storage::hash_file(&stored)).await?? != sha256 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the stored original is damaged").into());
    }
    Ok(original)
}

/// The table of an imported look.
async fn look(state: &AppState, settings: &PhotoEdit) -> Result<Option<Arc<Cube>>, JobError> {
    let Some(sha256) = settings.adjustments.look.as_ref().and_then(|look| look.lut.clone()) else { return Ok(None) };
    let stored = state.store().read(move |conn| Ok::<_, Error>(db::luts::find(conn, &sha256)?)).await?;
    Ok(stored.as_deref().and_then(Cube::from_bytes).map(Arc::new))
}

/// Where the subjects are that masks are of, by the names of their maps. Without one of them nothing is drawn, so the photo
/// shows what it did before.
async fn subjects(state: &AppState, asset: Uuid, settings: &PhotoEdit) -> Result<HashMap<String, Subject>, JobError> {
    let named: Vec<String> =
        settings.masks().iter().filter_map(Mask::subject).map(|subject| subject.map.clone()).collect();
    let mut found = HashMap::with_capacity(named.len());
    for map in named {
        if found.contains_key(&map) {
            continue;
        }
        let name = map.clone();
        let stored = state.store().read(move |conn| Ok::<_, Error>(db::subjects::map(conn, asset, &name)?)).await?;
        if let Some(subject) = stored.as_deref().and_then(read_subject) {
            found.insert(map, subject);
        }
    }
    Ok(found)
}

/// Apps keep the pictures of an asset for as long as its thumbhash stays the same, which it may when little was cut
/// off. Decoders ignore what follows the hash, so a few bytes of the rendering's id make it another one.
pub(super) fn versioned(mut thumbhash: Vec<u8>, id: Uuid) -> Vec<u8> {
    thumbhash.extend_from_slice(&id.as_bytes()[12..]);
    thumbhash
}

/// Shows the picture drawn and removes those before it. One that is out of date goes itself: a later job draws or drew
/// the asset anew.
async fn record(state: &AppState, asset: Uuid, order: Order, rendering: Rendering) -> Result<(), JobError> {
    let id = rendering.id;
    let shown = state
        .change(move |tx| {
            trash::remove_derived_if_gone(tx, asset)?;
            Ok::<_, Error>(db::edits::record(tx, asset, &order, &rendering, db::now())?)
        })
        .await?;
    state.derived().remove_edited(asset, |drawn| if shown { drawn < id } else { drawn == id }).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use elea_protocol::PhotoEdit;
    use uuid::Uuid;

    use super::{draw, record};
    use crate::api::command;
    use crate::db;
    use crate::error::Error;
    use crate::testing::{TestApp, fixtures};

    #[tokio::test]
    async fn a_picture_drawn_too_late_is_not_shown_and_one_drawn_meanwhile_stays() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let asset = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "a.jpg", 0)).await;
        let state = app.state();
        let turn = async || {
            let turn = serde_json::json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 });
            assert!(command(&app, &anna, &turn).await.status.is_success());
        };
        let order = async || {
            state
                .store()
                .read(move |conn| Ok::<_, Error>(db::edits::order(conn, asset)?))
                .await
                .expect("read")
                .expect("an order")
        };
        let shown = async || {
            let shown = state.store().read(move |conn| Ok::<_, Error>(db::edits::rendering(conn, asset)?)).await;
            shown.expect("read").map(|shown| (shown.id, shown.settings))
        };
        let (first, second, third) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        turn().await;
        let early = order().await;
        let early_picture = draw(state, asset, first, &early).await.expect("drawn").expect("a picture");
        turn().await;
        let late = order().await;
        let late_picture = draw(state, asset, second, &late).await.expect("drawn").expect("a picture");
        let again_picture = draw(state, asset, third, &late).await.expect("drawn").expect("a picture");

        record(state, asset, early, early_picture).await.expect("recorded");
        assert_eq!(shown().await, None);
        assert!(!state.derived().has_edited(asset, first).await.expect("read"), "its files go");
        assert!(state.derived().has_edited(asset, second).await.expect("read"), "those of others stay");

        record(state, asset, late.clone(), again_picture).await.expect("recorded");
        assert_eq!(shown().await, Some((third, PhotoEdit::none().turned_by(2))));
        record(state, asset, late, late_picture).await.expect("recorded");
        assert_eq!(shown().await.map(|(id, _)| id), Some(third));
        assert!(state.derived().has_edited(asset, third).await.expect("read"));
        assert!(!state.derived().has_edited(asset, second).await.expect("read"));
    }
}
