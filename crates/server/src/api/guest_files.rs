//! What guests sent through links to the user's albums, for the user to look at and decide about. Nobody else gets it.

use std::collections::HashSet;

use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use elea_media::MediaKind;
use elea_protocol::{ErrorBody, GuestFileFilter, GuestFileIds, GuestFilePage, GuestFilesTaken, Paging};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::Window;
use super::admin;
use super::assets::{media_type, serve, serve_derived};
use super::originals::lend;
use crate::auth::Auth;
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::state::AppState;
use crate::{db, guests};

#[cfg(test)]
mod tests;

/// The most files one request decides about.
const MAX_FILES: usize = 500;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(thumbnail))
        .routes(routes!(preview))
        .routes(routes!(video))
        .routes(routes!(accept))
        .routes(routes!(refuse))
        .routes(routes!(restore))
        .routes(routes!(delete))
        .routes(routes!(admin::guest_uploads::show, admin::guest_uploads::update))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query, rename_all = "camelCase")]
pub(super) struct ListQuery {
    /// Those that wait for a decision, unless the refused ones are asked for.
    #[serde(default)]
    show: GuestFileFilter,
    /// How many entries to skip.
    offset: Option<u32>,
    /// At most this many entries, 1 to 500; 100 without it.
    limit: Option<u32>,
}

#[utoipa::path(
    get,
    operation_id = "list_guest_files",
    path = "/api/guest-files",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    params(ListQuery),
    responses(
        (status = OK, description = "The files guests sent the user, by batch, the latest batch first", body = GuestFilePage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ListQuery>,
) -> Result<axum::Json<GuestFilePage>, Error> {
    let ListQuery { show, offset, limit } = query;
    let Window { offset, limit } = Window::of(Paging { offset, limit })?;
    let page =
        state.store().read(move |conn| Ok::<_, Error>(db::guests::list(conn, auth.user, show, offset, limit)?)).await?;
    Ok(axum::Json(page))
}

#[utoipa::path(
    get,
    operation_id = "guest_file_thumbnail",
    path = "/api/guest-files/{id}/thumbnail",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A `ready` file")),
    responses(
        (status = OK, description = "A JPEG that fits 512 x 512 pixels", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found`, also while the server looks into it; `not_ready` when the picture got lost and is made anew", body = ErrorBody),
    )
)]
pub(super) async fn thumbnail(
    State(state): State<AppState>,
    auth: Auth,
    Path(file): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    rendition(&state, auth.user, file, Rendition::Thumbnail, request).await
}

#[utoipa::path(
    get,
    operation_id = "guest_file_preview",
    path = "/api/guest-files/{id}/preview",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A `ready` file")),
    responses(
        (status = OK, description = "A JPEG that fits 2048 x 2048 pixels", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "As for the thumbnail", body = ErrorBody),
    )
)]
pub(super) async fn preview(
    State(state): State<AppState>,
    auth: Auth,
    Path(file): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    rendition(&state, auth.user, file, Rendition::Preview, request).await
}

async fn rendition(
    state: &AppState,
    user: Uuid,
    file: Uuid,
    rendition: Rendition,
    request: Request,
) -> Result<Response, Error> {
    find(state, user, file).await?;
    if let Some(response) = serve_derived(&state.derived().guest_path(file, rendition), request).await {
        return Ok(response);
    }
    guests::look_again(state, file).await?;
    Err(Error::client(StatusCode::NOT_FOUND, "not_ready", "the rendition is not made yet"))
}

#[utoipa::path(
    get,
    operation_id = "guest_file_video",
    path = "/api/guest-files/{id}/video",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A `ready` video")),
    responses(
        (status = OK, description = "The video as the guest sent it, which not every client can play. `Range` is supported", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found`, or `video_not_found` for a photo", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn video(
    State(state): State<AppState>,
    auth: Auth,
    Path(file): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let (kind, mime_type) = find(&state, auth.user, file).await?;
    if kind != MediaKind::Video {
        return Err(Error::not_found("video_not_found"));
    }
    let path = state.storage().guest_path(file);
    let mut response = lend(&state, not_found(), async move { serve(&path, request).await }).await?;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type(Some(&mime_type)));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    Ok(response)
}

#[utoipa::path(
    post,
    operation_id = "accept_guest_files",
    path = "/api/guest-files/accept",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    request_body = GuestFileIds,
    responses(
        (status = OK, description = "The files are in the user's personal library and in the album they were sent to, unless that is gone. One the user had already is not added again, but comes back from the trash", body = GuestFilesTaken),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found` when one is not the user's to decide about, or is refused; nothing changed", body = ErrorBody),
        (status = CONFLICT, description = "`guest_files_not_ready` when one is not checked yet or cannot be read; nothing changed", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn accept(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<GuestFileIds>,
) -> Result<axum::Json<GuestFilesTaken>, Error> {
    let asset_ids = guests::take_in(&state, auth.user, checked(body)?).await?;
    Ok(axum::Json(GuestFilesTaken { asset_ids }))
}

#[utoipa::path(
    post,
    operation_id = "refuse_guest_files",
    path = "/api/guest-files/refuse",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    request_body = GuestFileIds,
    responses(
        (status = NO_CONTENT, description = "The files are refused. They can be restored for 7 days and are then deleted"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found` when one does not wait for the user's decision; nothing changed", body = ErrorBody),
    )
)]
pub(super) async fn refuse(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<GuestFileIds>,
) -> Result<StatusCode, Error> {
    let (files, now) = (checked(body)?, db::now());
    state.change(move |tx| db::guests::refuse(tx, auth.user, &files, now)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    operation_id = "restore_guest_files",
    path = "/api/guest-files/restore",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    request_body = GuestFileIds,
    responses(
        (status = NO_CONTENT, description = "The refused files wait for a decision again"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found` when one is not among the user's refused files; nothing changed", body = ErrorBody),
    )
)]
pub(super) async fn restore(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<GuestFileIds>,
) -> Result<StatusCode, Error> {
    let (files, now) = (checked(body)?, db::now());
    state.change(move |tx| db::guests::reconsider(tx, auth.user, &files, now)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    operation_id = "delete_guest_files",
    path = "/api/guest-files/delete",
    tag = "guests",
    security(("session" = []), ("device" = [])),
    request_body = GuestFileIds,
    responses(
        (status = NO_CONTENT, description = "The refused files are deleted for good"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`guest_file_not_found` when one is not among the user's refused files; nothing changed", body = ErrorBody),
    )
)]
pub(super) async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<GuestFileIds>,
) -> Result<StatusCode, Error> {
    let files = checked(body)?;
    let deleted = files.clone();
    state.change(move |tx| db::guests::delete(tx, auth.user, &files)).await?;
    guests::remove(&state, &deleted).await;
    Ok(StatusCode::NO_CONTENT)
}

fn checked(body: GuestFileIds) -> Result<Vec<Uuid>, Error> {
    let mut files = body.file_ids;
    let mut unique = HashSet::new();
    files.retain(|file| unique.insert(*file));
    if files.is_empty() || files.len() > MAX_FILES {
        return Err(Error::invalid_request("fileIds holds 1 to 500 files"));
    }
    Ok(files)
}

fn not_found() -> Error {
    Error::not_found("guest_file_not_found")
}

/// What `user` may look at of a file.
async fn find(state: &AppState, user: Uuid, file: Uuid) -> Result<(MediaKind, String), Error> {
    state.store().read(move |conn| db::guests::shown(conn, user, file)?.ok_or_else(not_found)).await
}
