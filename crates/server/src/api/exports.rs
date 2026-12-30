//! Exports: everything of a library, to take along in ZIP archives.

use std::time::Instant;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, Export, ExportCreate};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::clip::{Unsatisfiable, content_range, matches, range};
use crate::auth::Auth;
use crate::downloads;
use crate::error::Error;
use crate::export::parts::{self, PART_SIZES};
use crate::extract::{Json, Path};
use crate::state::AppState;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list, create)).routes(routes!(delete)).routes(routes!(fetch))
}

#[utoipa::path(
    get,
    operation_id = "list_exports",
    path = "/api/exports",
    tag = "exports",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's exports, the newest first", body = [Export]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Export>>, Error> {
    let hidden_open = state.confirmations().is_hidden_open(auth.credential_id(), Instant::now());
    Ok(axum::Json(parts::list(&state, auth.user, hidden_open).await?))
}

#[utoipa::path(
    post,
    operation_id = "create_export",
    path = "/api/exports",
    tag = "exports",
    security(("session" = []), ("device" = [])),
    request_body = ExportCreate,
    responses(
        (status = ACCEPTED, description = "The export is being prepared. It is kept for 30 days and takes the place of the user's earlier one of that library", body = Export),
        (status = BAD_REQUEST, description = "`invalid_request`, or `invalid_part_size`: 100 MB to 100 GB", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `confirmation_required`: hidden photos are to be taken along and their area is closed", body = ErrorBody),
        (status = NOT_FOUND, description = "`library_not_found`: the user is not a member", body = ErrorBody),
        (status = CONFLICT, description = "`export_running`: another export of the user is being prepared", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left for the server's notes; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<ExportCreate>,
) -> Result<(StatusCode, axum::Json<Export>), Error> {
    if !PART_SIZES.contains(&body.part_bytes) {
        return Err(Error::bad_request("invalid_part_size", "a part has 100 MB to 100 GB"));
    }
    if body.include_hidden {
        state.confirmations().keep_hidden_open(auth.credential_id(), Instant::now())?;
    }
    let export = parts::prepare(&state, auth.user, body).await?;
    Ok((StatusCode::ACCEPTED, axum::Json(export)))
}

#[utoipa::path(
    delete,
    operation_id = "delete_export",
    path = "/api/exports/{id}",
    tag = "exports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The export")),
    responses(
        (status = NO_CONTENT, description = "The export is gone; no photo is deleted"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`export_not_found`: unknown, of another user, or still being prepared", body = ErrorBody),
    )
)]
async fn delete(State(state): State<AppState>, auth: Auth, Path(id): Path<Uuid>) -> Result<StatusCode, Error> {
    parts::delete(&state, auth.user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    operation_id = "fetch_export_part",
    path = "/api/exports/{id}/parts/{number}",
    tag = "exports",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The export"),
        ("number" = u32, Path, description = "The part, 1 for the first"),
    ),
    responses(
        (status = OK, description = "A ZIP archive with the unchanged originals in folders by year and month, a JSON file with what is known beside each photo, and a list of SHA-256 checksums that `sha256sum --check` reads. The same part always has the same bytes, for which `ETag` stands, so a download that broke off can go on with `Range` and `If-Range`. Photos the user no longer sees are left out. The response ends early with an error when the session or device is signed out or the server stops", content_type = "application/zip"),
        (status = PARTIAL_CONTENT, description = "The range that was asked for", content_type = "application/zip"),
        (status = NOT_MODIFIED, description = "The archive is the one `If-None-Match` names"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`: it holds hidden photos and their area is closed", body = ErrorBody),
        (status = NOT_FOUND, description = "`export_not_found`: unknown, of another user, run out, or none of its photos is still visible", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the archive"),
        (status = TOO_MANY_REQUESTS, description = "`too_many_downloads`: the user is fetching 4 archives already", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn fetch(
    State(state): State<AppState>,
    auth: Auth,
    Path((id, number)): Path<(Uuid, u32)>,
    request: HeaderMap,
) -> Result<Response, Error> {
    let hidden_open = || state.confirmations().keep_hidden_open(auth.credential_id(), Instant::now());
    let archive = parts::part(&state, auth.user, id, number, hidden_open).await?;
    let mut contents = archive.contents;
    let length = contents.length();
    let stream = |contents| downloads::archive(&state, auth.user, auth.credential, contents);
    let impossible = || Error::internal("a header is not ASCII");
    let mut response = if matches(&request, &header::IF_NONE_MATCH, &archive.etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        match range(&request, length, &archive.etag) {
            Ok(None) => sized(StatusCode::OK, stream(contents).await?, length),
            Ok(Some((first, last))) => {
                contents.range = Some((first, last));
                let part = sized(StatusCode::PARTIAL_CONTENT, stream(contents).await?, last - first + 1);
                content_range(part, &format!("bytes {first}-{last}/{length}")).ok_or_else(impossible)?
            }
            Err(Unsatisfiable) => {
                let refused = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
                content_range(refused, &format!("bytes */{length}")).ok_or_else(impossible)?
            }
        }
    };
    let value = |text: String| HeaderValue::from_str(&text).map_err(Error::internal);
    let headers = response.headers_mut();
    headers.insert(header::ETAG, value(archive.etag)?);
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_DISPOSITION, value(format!("attachment; filename=\"{}\"", archive.name))?);
    // The browser asks again each time, so nobody gets a part after signing out.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

fn sized(status: StatusCode, body: Body, length: u64) -> Response {
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    response
}
