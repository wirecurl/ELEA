//! The area of what a user hides from themselves, the only place that tells of it. It opens for a session or device
//! once its user confirmed who they are for this purpose, and closes a few minutes after the last request. While it is
//! closed, all its routes answer alike, whatever there is. Nothing they answer may stay in a cache.

use std::time::Instant;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use elea_protocol::{AssetSelection, ErrorBody, HiddenPage, Paging};
use rusqlite::{Connection, Transaction};
use tower_http::set_header::SetResponseHeaderLayer;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::Window;
use super::assets::{Picture, rendition};
use super::commands::asset_ids_of;
use super::{shown, video};
use crate::auth::Auth;
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(thumbnail))
        .routes(routes!(preview))
        .routes(routes!(play))
        .routes(routes!(original))
        .routes(routes!(unhide))
        .routes(routes!(trash))
        .routes(routes!(restore))
        .routes(routes!(delete))
        .routes(routes!(close))
        .layer(SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, HeaderValue::from_static("no-store")))
}

/// The user in whose area a request is, which it keeps open.
pub(super) struct Inside(Uuid);

impl FromRequestParts<AppState> for Inside {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Error> {
        let auth = Auth::from_request_parts(parts, state).await?;
        state.confirmations().keep_hidden_open(auth.credential_id(), Instant::now())?;
        Ok(Self(auth.user))
    }
}

#[utoipa::path(
    get,
    operation_id = "list_hidden",
    path = "/api/hidden/assets",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    params(Paging),
    responses(
        (status = OK, description = "What the user hides, also what is in the trash, the newest photos first. Of a photo in both libraries only the shared one is listed", body = HiddenPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`: the area is closed. It opens with a confirmation of that purpose and stays open until five minutes after the last request", body = ErrorBody),
    )
)]
async fn list(
    State(state): State<AppState>,
    Inside(user): Inside,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<HiddenPage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let now = db::now();
    let (assets, has_more) =
        state.store().read(move |conn| Ok::<_, Error>(db::hidden::list(conn, user, offset, limit, now)?)).await?;
    Ok(axum::Json(HiddenPage { assets, has_more }))
}

#[utoipa::path(
    get,
    operation_id = "hidden_thumbnail",
    path = "/api/hidden/assets/{id}/thumbnail",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The hidden asset")),
    responses(
        (status = OK, description = "As `/api/assets/{id}/thumbnail`", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, `not_ready` or `rendition_unavailable`", body = ErrorBody),
    )
)]
async fn thumbnail(
    State(state): State<AppState>,
    Inside(user): Inside,
    Path(id): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let hidden = move |conn: &Connection| db::hidden::is_hidden(conn, user, id);
    rendition(&state, id, Rendition::Thumbnail, Picture::Shown, request, hidden).await
}

#[utoipa::path(
    get,
    operation_id = "hidden_preview",
    path = "/api/hidden/assets/{id}/preview",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The hidden asset")),
    responses(
        (status = OK, description = "As `/api/assets/{id}/preview`", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, `not_ready` or `rendition_unavailable`", body = ErrorBody),
    )
)]
async fn preview(
    State(state): State<AppState>,
    Inside(user): Inside,
    Path(id): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let hidden = move |conn: &Connection| db::hidden::is_hidden(conn, user, id);
    rendition(&state, id, Rendition::Preview, Picture::Shown, request, hidden).await
}

#[utoipa::path(
    get,
    operation_id = "hidden_video",
    path = "/api/hidden/assets/{id}/video",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The hidden asset"),
        ("codecs" = String, Query, description = "As for `/api/assets/{id}/video`"),
        ("quality" = Option<String>, Query, description = "As for `/api/assets/{id}/video`"),
    ),
    responses(
        (status = OK, description = "As `/api/assets/{id}/video`", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = ACCEPTED, description = "The light version is being made; ask again after `Retry-After` seconds"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, `video_not_found` or `rendition_unavailable`", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`", body = ErrorBody),
    )
)]
async fn play(
    State(state): State<AppState>,
    Inside(user): Inside,
    Path(id): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    video::play(&state, id, request, move |conn| check(conn, user, id)).await
}

#[utoipa::path(
    get,
    operation_id = "hidden_original",
    path = "/api/hidden/assets/{id}/original",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The hidden asset")),
    responses(
        (status = OK, description = "The file the asset shows as a download, of an edited photo the edited picture in full size as a JPEG", content_type = "application/octet-stream"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, `not_ready` or `rendition_unavailable`", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
async fn original(
    State(state): State<AppState>,
    Inside(user): Inside,
    Path(id): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    shown::original(&state, id, request, move |conn| check(conn, user, id)).await
}

fn check(conn: &Connection, user: Uuid, asset: Uuid) -> Result<(), Error> {
    if db::hidden::is_hidden(conn, user, asset)? { Ok(()) } else { Err(Error::not_found("asset_not_found")) }
}

#[utoipa::path(
    post,
    operation_id = "unhide",
    path = "/api/hidden/assets/unhide",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    request_body = AssetSelection,
    responses(
        (status = NO_CONTENT, description = "The assets are where they were before, with the rest of their stacks and what has the same file"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "Nothing changed. `assets_not_found` lists in `assetIds` the assets the user does not hide", body = ErrorBody),
    )
)]
async fn unhide(
    State(state): State<AppState>,
    Inside(user): Inside,
    Json(body): Json<AssetSelection>,
) -> Result<StatusCode, Error> {
    change(&state, user, body, db::hidden::unhide, &[Job::FindDuplicates]).await
}

#[utoipa::path(
    post,
    operation_id = "trash_hidden",
    path = "/api/hidden/assets/trash",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    request_body = AssetSelection,
    responses(
        (status = NO_CONTENT, description = "The assets are in the trash, in the shared library for everybody, and stay hidden"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "Nothing changed. `assets_not_found` lists in `assetIds` the assets the user does not hide", body = ErrorBody),
    )
)]
async fn trash(
    State(state): State<AppState>,
    Inside(user): Inside,
    Json(body): Json<AssetSelection>,
) -> Result<StatusCode, Error> {
    change(&state, user, body, db::trash::trash_hidden, &[]).await
}

#[utoipa::path(
    post,
    operation_id = "restore_hidden",
    path = "/api/hidden/assets/restore",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    request_body = AssetSelection,
    responses(
        (status = NO_CONTENT, description = "The assets are out of the trash and stay hidden"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "Nothing changed. `assets_not_found` lists in `assetIds` the assets the user does not hide", body = ErrorBody),
    )
)]
async fn restore(
    State(state): State<AppState>,
    Inside(user): Inside,
    Json(body): Json<AssetSelection>,
) -> Result<StatusCode, Error> {
    change(&state, user, body, db::trash::restore_hidden, &super::commands::AFTER_RESTORING).await
}

#[utoipa::path(
    post,
    operation_id = "delete_hidden",
    path = "/api/hidden/assets/delete",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    request_body = AssetSelection,
    responses(
        (status = NO_CONTENT, description = "The assets are deleted for good, with their files unless another asset shares them"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`confirmation_required` or `origin_not_allowed`. Nothing changed with `delete_forbidden`, which lists in `assetIds` the assets of the shared library somebody else contributed", body = ErrorBody),
        (status = NOT_FOUND, description = "Nothing changed. `assets_not_found` lists in `assetIds` the assets the user does not hide", body = ErrorBody),
        (status = CONFLICT, description = "Nothing changed. `asset_not_trashed` lists in `assetIds` the assets that are not in the trash", body = ErrorBody),
    )
)]
async fn delete(
    State(state): State<AppState>,
    Inside(user): Inside,
    Json(body): Json<AssetSelection>,
) -> Result<StatusCode, Error> {
    change(&state, user, body, db::trash::delete_hidden, &[Job::RemoveFiles]).await
}

/// Lets `change` change the assets `user` hides at the time of the change, and queues what follows from it.
async fn change(
    state: &AppState,
    user: Uuid,
    AssetSelection { asset_ids }: AssetSelection,
    change: fn(&Connection, Uuid, &[Uuid], i64) -> Result<(), Error>,
    follow: &'static [Job],
) -> Result<StatusCode, Error> {
    let assets = asset_ids_of(asset_ids)?;
    let now = db::now();
    state
        .change(move |tx: &Transaction<'_>| {
            change(tx, user, &assets, now)?;
            for job in follow {
                jobs::enqueue(tx, job, Priority::Backlog)?;
            }
            Ok(())
        })
        .await?;
    state.jobs_queued();
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    operation_id = "close_hidden",
    path = "/api/hidden/open",
    tag = "hidden",
    security(("session" = []), ("device" = [])),
    responses(
        (status = NO_CONTENT, description = "The area is closed for this session or device"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
async fn close(State(state): State<AppState>, auth: Auth) -> StatusCode {
    state.confirmations().close_hidden(auth.credential_id());
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests;
