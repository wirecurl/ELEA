use axum::extract::State;
use elea_protocol::{ErrorBody, TimelineScope, Trip};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Query;
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct TripsQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    operation_id = "list_trips",
    path = "/api/trips",
    tag = "collections",
    security(("session" = []), ("device" = [])),
    params(TripsQuery),
    responses(
        (status = OK, description = "The user's trips with something in the scope, hidden ones too, the latest first. The server looks for trips once an hour. The commands `renameTrip` and `setTripHidden` change what the user says of one", body = [Trip]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<TripsQuery>,
) -> Result<axum::Json<Vec<Trip>>, Error> {
    let store = state.store().clone();
    let list = move |conn: &Connection| Ok::<_, Error>(db::trips::list(conn, auth.user, query.scope, state.trips())?);
    Ok(axum::Json(store.read(list).await?))
}

#[cfg(test)]
mod tests;
