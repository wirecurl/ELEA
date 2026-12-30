//! What looks and presets become on a photo, for an editor.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::State;
use elea_color::{Picture, built_in_looks};
use elea_protocol::{Adjustments, EDITING, ErrorBody, Exposing, FittedStyles, Look, StylesToFit, newest_process};
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::fitting::{self, Subject};
use crate::jobs::{Derive, Job, Priority};
use crate::state::AppState;
use crate::{api, db};

/// The most presets one request names.
const MAX_PRESETS: usize = 50;

#[utoipa::path(
    post,
    operation_id = "fit_styles",
    path = "/api/assets/{id}/fitted",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A photo")),
    request_body = StylesToFit,
    responses(
        (status = OK, description = "Light and colour of the photo with all of each style. Nothing is saved", body = FittedStyles),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_edit` when a number is out of range or the crop does not fit the photo, or `unknown_look`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`assets_not_found`, `preset_not_found` when one is not the user's; `not_ready` while the photo has no thumbnail, ask again later; `rendition_unavailable` when there will be none", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed`, `not_a_photo`, or `raw_unavailable` when the edit is to start from sensor data that is of no use", body = ErrorBody),
    )
)]
pub(super) async fn fit(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    Json(StylesToFit { edit, looks, preset_ids }): Json<StylesToFit>,
) -> Result<axum::Json<FittedStyles>, Error> {
    if preset_ids.len() > MAX_PRESETS {
        return Err(Error::invalid_request("presetIds holds at most 50 presets"));
    }
    let own = Arc::new(edit.adjustments.clone());
    let exposing = Exposing::of(&own, edit.masks(), newest_process(EDITING));
    let derived = state.derived().clone();
    let found = state
        .store()
        .read(move |conn| {
            db::assets::check_editable(conn, auth.user, &[asset])?;
            db::edits::check_photos(conn, &[asset])?;
            if db::edits::size(conn, asset)?.is_none() {
                // It was not looked at yet.
                return Ok(None);
            }
            db::edits::check_edits(conn, auth.user, asset, [&edit])?;
            let presets = preset_ids
                .into_iter()
                .map(|id| Ok((id, db::presets::adjustments(conn, auth.user, id)?)))
                .collect::<Result<BTreeMap<_, _>, Error>>()?;
            Ok::<_, Error>(Some((Subject::new(conn, &derived, asset, &edit)?, presets)))
        })
        .await?;
    let not_ready = async || api::assets::render(&state, Job::Derive(Derive { asset }), Priority::Upload).await;
    let Some((subject, presets)) = found else { return Err(not_ready().await?) };

    let own_table = fitting::table(&state, &own).await?;
    let _turn = fitting::turn().await?;
    let settings = Arc::clone(&own);
    let measured = blocking(move || {
        let Some(picture) = subject.picture()? else { return Ok(None) };
        let correction = fitting::fit(&picture, &settings, &Adjustments::default(), own_table.as_ref(), exposing)?;
        let looks = if looks { fitted_looks(&picture, &settings, exposing)? } else { BTreeMap::new() };
        Ok(Some((picture, correction, looks)))
    })
    .await?;
    let Some((picture, correction, looks)) = measured else {
        return Err(not_ready().await?);
    };
    let picture = Arc::new(picture);
    let mut fitted = BTreeMap::new();
    // One after the other, as each may bring a table of a few megabytes.
    for (id, style) in presets {
        let table = fitting::table(&state, &style).await?;
        let (picture, own) = (Arc::clone(&picture), Arc::clone(&own));
        fitted.insert(id, blocking(move || fitting::fit(&picture, &own, &style, table.as_ref(), exposing)).await?);
    }
    Ok(axum::Json(FittedStyles { correction, looks, presets: fitted }))
}

fn fitted_looks(
    picture: &Picture,
    own: &Adjustments,
    exposing: Exposing,
) -> Result<BTreeMap<String, Adjustments>, Error> {
    let looks = built_in_looks().keys().map(|name| {
        let look = Look { name: name.clone(), lut: None, strength: 100.0 };
        let style = Adjustments { look: Some(look), ..Adjustments::default() };
        Ok((name.clone(), fitting::fit(picture, own, &style, None, exposing)?))
    });
    looks.collect()
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T, Error> + Send + 'static) -> Result<T, Error> {
    tokio::task::spawn_blocking(work).await.map_err(Error::internal)?
}

#[cfg(test)]
mod tests;
