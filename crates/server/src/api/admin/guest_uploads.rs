//! Whether links to albums may let guests add photos and videos.

use axum::extract::State;
use elea_protocol::{ErrorBody, GuestAccess, GuestAccessUpdate};

use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/guest-uploads",
    operation_id = "show_guest_access",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether links may let guests add photos and videos", body = GuestAccess),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<GuestAccess>, Error> {
    let enabled = state.store().read(|conn| Ok::<_, Error>(db::settings::guests_may_add(conn)?)).await?;
    Ok(axum::Json(access(&state, enabled)))
}

#[utoipa::path(
    patch,
    path = "/api/admin/guest-uploads",
    operation_id = "update_guest_access",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = GuestAccessUpdate,
    responses(
        (status = OK, description = "As changed. Turning it off stops uploads of guests under way; what arrived stays", body = GuestAccess),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(update): Json<GuestAccessUpdate>,
) -> Result<axum::Json<GuestAccess>, Error> {
    state.change(move |tx| Ok(db::settings::set_guests_may_add(tx, update.enabled)?)).await?;
    Ok(axum::Json(access(&state, update.enabled)))
}

fn access(state: &AppState, enabled: bool) -> GuestAccess {
    GuestAccess { enabled, tools_confined: state.strangers_media().confine().gap().is_none() }
}
