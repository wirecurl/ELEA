//! What an editor needs to start from the sensor data of a RAW instead of the picture its camera made.

use std::path::PathBuf;

use axum::extract::{Request, State};
use axum::response::Response;
use elea_media::Refusal;
use elea_protocol::{ErrorBody, RAW_PROCESS, RawRefusal, SensorLight};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::assets::{render, serve_derived};
use crate::auth::Auth;
use crate::db;
use crate::db::lights::{Known, Pair};
use crate::error::Error;
use crate::extract::Path;
use crate::jobs::{DrawLight, Job, Priority};
use crate::state::AppState;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(show)).routes(routes!(picture))
}

#[utoipa::path(
    get,
    operation_id = "asset_sensor_light",
    path = "/api/assets/{id}/sensor-light",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A photo")),
    responses(
        (status = OK, description = "How the picture of the photo comes from the sensor data of its RAW, or why no edit can start from that. The light itself is there with it", body = SensorLight),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `raw_not_found` when the photo has no RAW; `not_ready` while the RAW is being developed, which takes some seconds, ask again later; `rendition_unavailable` when that failed", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed` or `not_a_photo`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
) -> Result<axum::Json<SensorLight>, Error> {
    let Found { resource, light, known } = find(&state, auth, asset).await?;
    Ok(axum::Json(match known {
        Some(Err(refusal)) => SensorLight::Refused { reason: reason(refusal) },
        Some(Ok(origin)) if tokio::fs::try_exists(light).await.map_err(Error::internal)? => {
            let rendering = serde_json::to_value(origin.rendering()).map_err(Error::internal)?;
            SensorLight::Ready { process: RAW_PROCESS, rendering }
        }
        _ => return Err(ask(&state, asset, resource).await?),
    }))
}

#[utoipa::path(
    get,
    operation_id = "asset_sensor_light_picture",
    path = "/api/assets/{id}/sensor-light/picture",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A photo")),
    responses(
        (status = OK, description = "The light that the sensor saw, as a PNG that lies under `GET /api/assets/{id}/unedited/preview` or, where there is none, `GET /api/assets/{id}/preview?unedited=true`, and is as large. Its numbers are no colours but the light of the three channels, coded as the crate `elea-color` says. It is made when it is asked for and kept for a week. Revalidate with `If-None-Match`, or ask with the id of the file in a parameter of its own, such as `v`, which is ignored", content_type = "image/png"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "As for `GET /api/assets/{id}/sensor-light`, and `rendition_unavailable` when that refuses", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed` or `not_a_photo`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn picture(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let Found { resource, light, known } = find(&state, auth, asset).await?;
    if matches!(known, Some(Err(_))) {
        return Err(Error::not_found("rendition_unavailable"));
    }
    match serve_derived(&light, request).await {
        Some(response) if known.is_some() => Ok(response),
        _ => Err(ask(&state, asset, resource).await?),
    }
}

struct Found {
    /// The file that the photo shows without its edit.
    resource: Uuid,
    /// Where the light of its RAW is once it is made.
    light: PathBuf,
    known: Option<Known>,
}

/// What is known of how the photo comes from its RAW. Only those who may edit it get to know.
async fn find(state: &AppState, auth: Auth, asset: Uuid) -> Result<Found, Error> {
    let derived = state.derived().clone();
    state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            db::assets::check_editable(conn, auth.user, &[asset])?;
            db::edits::check_photos(conn, &[asset])?;
            let shown = db::assets::shown_photo(conn, asset)?;
            let (Some(shown), Some(source), Some(raw)) =
                (shown, db::assets::display_source(conn, asset)?, db::lights::raw(conn, asset)?)
            else {
                return Err(Error::not_found("raw_not_found"));
            };
            let pair = Pair { raw, picture: source.sha256, process: source.raw };
            let light = derived.light_path(asset, shown.resource, source.raw, raw);
            Ok(Found { resource: shown.resource, light, known: db::lights::origin(conn, pair, RAW_PROCESS)? })
        })
        .await
}

async fn ask(state: &AppState, asset: Uuid, resource: Uuid) -> Result<Error, Error> {
    render(state, Job::DrawLight(DrawLight { asset, resource }), Priority::Upload).await
}

fn reason(refusal: Refusal) -> RawRefusal {
    match refusal {
        Refusal::Unsupported => RawRefusal::Unsupported,
        Refusal::Damaged => RawRefusal::Damaged,
        Refusal::TooLarge => RawRefusal::TooLarge,
        Refusal::Unlike => RawRefusal::Unlike,
    }
}

#[cfg(test)]
pub(super) mod tests;
