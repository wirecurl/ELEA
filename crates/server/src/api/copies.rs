//! Copies to pass on: ordered, made one by one in the background, and fetched as an archive or one by one.

use std::collections::HashSet;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_media::{NoTextLine, TextLine};
use elea_protocol::{COPY_ASSETS, COPY_SIDES, COPY_TEXT_LENGTH, Copies, CopyProgress, CopyRequest, ErrorBody};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::assets::{content_disposition, serve};
use super::downloads::zip_response;
use crate::auth::Auth;
use crate::copies::{self, Made, Order};
use crate::db;
use crate::downloads::Contents;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::jobs::{self, DrawCopy, Job, Priority};
use crate::state::AppState;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create))
        .routes(routes!(progress, delete))
        .routes(routes!(archive))
        .routes(routes!(file))
}

#[utoipa::path(
    post,
    operation_id = "create_copies",
    path = "/api/copies",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    request_body = CopyRequest,
    responses(
        (status = CREATED, description = "The copies are being made. They are given up once nobody asked for them for 2 minutes, and removed 10 minutes after the last request once all are made", body = Copies),
        (status = BAD_REQUEST, description = "`invalid_request`, or `text_not_drawable` when the text has characters that cannot be drawn, such as emoji", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found` lists in `assetIds` the assets the user does not see", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_copies`: the user has 4 orders already", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<CopyRequest>,
) -> Result<Response, Error> {
    let CopyRequest { asset_ids: mut assets, longest_side, keep_place, text } = body;
    let mut seen = HashSet::new();
    assets.retain(|id| seen.insert(*id));
    if assets.is_empty() || assets.len() > COPY_ASSETS {
        return Err(Error::invalid_request("assetIds holds 1 to 500 assets"));
    }
    if longest_side.is_some_and(|side| !COPY_SIDES.contains(&side)) {
        return Err(Error::invalid_request("longestSide is 2048 or 4096"));
    }
    let text = text.as_deref().map(line).transpose()?;
    let user = auth.user;
    let assets = state
        .store()
        .read(move |conn| {
            let mut hidden = Vec::new();
            for &asset in &assets {
                if !db::assets::is_visible(conn, user, asset)? {
                    hidden.push(asset);
                }
            }
            if hidden.is_empty() {
                return Ok(assets);
            }
            Err(Error::Assets {
                status: StatusCode::NOT_FOUND,
                code: "asset_not_found",
                message: "some assets are not visible",
                asset_ids: hidden,
            })
        })
        .await?;
    if !state.space().fits_derived(0).await {
        return Err(Error::InsufficientStorage);
    }
    let dir = state.derived().copies_dir();
    let files = tokio::task::spawn_blocking(move || tempfile::tempdir_in(dir)).await.map_err(Error::internal)?;
    let order = Order { user, longest_side, keep_place, text };
    let id = state.copies().create(order, assets, files.map_err(Error::internal)?).ok_or_else(|| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_copies", "too many copies are being made")
    })?;
    tokio::spawn(copies::expire(state.clone(), id));
    let job = Job::DrawCopy(DrawCopy { copy: id });
    state.store().write(move |tx| jobs::enqueue(tx, &job, Priority::Edit)).await?;
    state.jobs_queued();
    Ok((StatusCode::CREATED, axum::Json(Copies { id })).into_response())
}

fn line(text: &str) -> Result<TextLine, Error> {
    const LENGTH: &str = "text has 1 to 80 characters";
    if text.trim().chars().count() > COPY_TEXT_LENGTH {
        return Err(Error::invalid_request(LENGTH));
    }
    TextLine::new(text).map_err(|error| match error {
        NoTextLine::Empty | NoTextLine::TooLong => Error::invalid_request(LENGTH),
        NoTextLine::NotDrawn => Error::bad_request("text_not_drawable", "the text has characters that are not drawn"),
    })
}

#[utoipa::path(
    get,
    operation_id = "copies_progress",
    path = "/api/copies/{id}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The copies")),
    responses(
        (status = OK, description = "How far they are. Who asks at least every 2 minutes keeps them", body = CopyProgress),
        (status = BAD_REQUEST, description = "`invalid_request`, or `copy_too_large` when the user's copies grew past 4 GiB; those made are gone", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`copy_not_found`: unknown, of another user, or run out", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: the server's space ran short; those made are gone; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn progress(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<CopyProgress>, Error> {
    state.copies().progress(auth.user, id).map(axum::Json)
}

#[utoipa::path(
    get,
    operation_id = "fetch_copies",
    path = "/api/copies/{id}/archive",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The copies")),
    responses(
        (status = OK, description = "A ZIP archive of all copies. Photos are JPEG, videos MP4 or QuickTime. They have the names the assets arrived with, ending in the longest side or `-light` unless they have their full size; names that would clash get a number. Those of assets the user no longer sees are left out. The response ends early with an error when the session or device is signed out or the server stops", content_type = "application/zip"),
        (status = BAD_REQUEST, description = "`invalid_request` or `copy_too_large`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`not_ready` while some are being made; `copy_not_found`: unknown, of another user, run out, or none of them can be fetched", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_downloads`: the user is fetching 4 archives already", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn archive(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<Response, Error> {
    let user = auth.user;
    let (made, held) = state.copies().all(user, id)?;
    let visible = state
        .store()
        .read(move |conn| {
            let mut visible = Vec::new();
            for made in made {
                if db::assets::is_visible(conn, user, made.asset)? {
                    visible.push(made);
                }
            }
            Ok::<_, Error>(visible)
        })
        .await?;
    if visible.is_empty() {
        return Err(Error::not_found("copy_not_found"));
    }
    let files = visible.into_iter().map(Made::file).collect();
    zip_response(&state, &auth, Contents { files, held: Some(held), ..Contents::default() }).await
}

#[utoipa::path(
    get,
    operation_id = "fetch_copy",
    path = "/api/copies/{id}/files/{assetId}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The copies"),
        ("assetId" = Uuid, Path, description = "One of the assets"),
    ),
    responses(
        (status = OK, description = "The copy of this asset, as soon as it is made, whatever becomes of the others. `Range` requests are supported", content_type = "application/octet-stream"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request` or `copy_too_large`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`not_ready` while it is being made; `asset_not_found` when no copy of it could be made or the user no longer sees it; `copy_not_found`: unknown, of another user, or run out", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn file(
    State(state): State<AppState>,
    auth: Auth,
    Path((id, asset)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let user = auth.user;
    let made = state.copies().one(user, id, asset)?;
    if !state.store().read(move |conn| Ok::<_, Error>(db::assets::is_visible(conn, user, asset)?)).await? {
        return Err(Error::not_found("asset_not_found"));
    }
    // It may have run out since.
    let mut response = serve(&made.path, request).await.ok_or_else(|| Error::not_found("copy_not_found"))?;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(made.mime_type));
    headers.insert(header::CONTENT_DISPOSITION, content_disposition(Some(&made.name))?);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

#[utoipa::path(
    delete,
    operation_id = "delete_copies",
    path = "/api/copies/{id}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The copies")),
    responses(
        (status = NO_CONTENT, description = "No more copies are made, and those made are gone. An archive that is being fetched goes on to its end"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`copy_not_found`: unknown, of another user, or run out", body = ErrorBody),
    )
)]
pub(super) async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    let removed = tokio::task::spawn_blocking(move || state.copies().remove(auth.user, id)).await;
    removed.map_err(Error::internal)??;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(super) mod secrecy_tests;
#[cfg(test)]
pub(super) mod tests;
