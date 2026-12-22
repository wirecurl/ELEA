use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, ImmichSource, ImmichSourceCreate, ImmichSourceUpdate};
use uuid::Uuid;

use crate::auth::Admin;
use crate::db;
use crate::db::immich::NewSource;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::immich;
use crate::state::AppState;

fn source_not_found() -> Error {
    Error::not_found("immich_source_not_found")
}

#[utoipa::path(
    get,
    path = "/api/admin/immich-sources",
    operation_id = "list_immich_sources",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Every import source, oldest first", body = [ImmichSource]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<Vec<ImmichSource>>, Error> {
    Ok(axum::Json(state.store().read(immich::describe_all).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/immich-sources",
    operation_id = "create_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = ImmichSourceCreate,
    responses(
        (status = CREATED, description = "The new source. The server checked the address and the key by reading the \
          account from Immich", body = ImmichSource),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_immich_address`, `invalid_immich_key`, \
          `immich_address_blocked`, `immich_key_rejected` or `immich_unsupported`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`user_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`immich_source_exists`: the user has a source already", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`immich_unreachable`: no Immich answered at the address", body = ErrorBody),
    )
)]
pub(in crate::api) async fn create(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<ImmichSourceCreate>,
) -> Result<(StatusCode, axum::Json<ImmichSource>), Error> {
    let base = immich::address(&body.base_url)?;
    let key = immich::api_key(&body.api_key)?;
    let user = body.user_id;
    state.store().read(move |conn| may_add(conn, user)).await?;
    let account = immich::account(base.clone(), key.clone()).await?;
    let id = Uuid::now_v7();
    let sealed = state
        .secrets()
        .seal(key.expose().as_bytes().to_vec(), id.as_bytes().to_vec())
        .await
        .map_err(Error::internal)?;
    let now = db::now();
    let source = state
        .store()
        .write(move |tx| {
            may_add(tx, user)?;
            let source = NewSource {
                id,
                user,
                base_url: base.as_str(),
                api_key: &sealed,
                immich_user_id: &account.id,
                immich_user_name: &account.name,
            };
            db::immich::insert(tx, &source, now)?;
            immich::describe(tx, id)?.ok_or_else(|| Error::internal("the new source disappeared"))
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(source)))
}

/// Whether `user` exists and has no source yet.
fn may_add(conn: &rusqlite::Connection, user: Uuid) -> Result<(), Error> {
    if db::users::get(conn, user)?.is_none() {
        return Err(Error::not_found("user_not_found"));
    }
    if db::immich::of_user(conn, user)?.is_some() {
        return Err(Error::conflict("immich_source_exists", "the user has an import source already"));
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/admin/immich-sources/{id}",
    operation_id = "show_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The source")),
    responses(
        (status = OK, description = "The source with the state of its import", body = ImmichSource),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
        (status = NOT_FOUND, description = "`immich_source_not_found`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<ImmichSource>, Error> {
    let source = state.store().read(move |conn| immich::describe(conn, id)).await?;
    Ok(axum::Json(source.ok_or_else(source_not_found)?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/immich-sources/{id}",
    operation_id = "update_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The source")),
    request_body = ImmichSourceUpdate,
    responses(
        (status = OK, description = "The changed source, checked as on creation", body = ImmichSource),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_immich_address`, `invalid_immich_key`, \
          `immich_address_blocked`, `immich_key_rejected` or `immich_unsupported`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`immich_source_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`immich_account_changed`: the key belongs to another Immich account; \
          delete the source and add a new one instead", body = ErrorBody),
        (status = BAD_GATEWAY, description = "`immich_unreachable`: no Immich answered at the address", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<ImmichSourceUpdate>,
) -> Result<axum::Json<ImmichSource>, Error> {
    let base = body.base_url.as_deref().map(immich::address).transpose()?;
    let key = body.api_key.as_deref().map(immich::api_key).transpose()?;
    if base.is_none() && key.is_none() {
        let source = state.store().read(move |conn| immich::describe(conn, id)).await?;
        return Ok(axum::Json(source.ok_or_else(source_not_found)?));
    }
    let source = state.store().read(move |conn| Ok::<_, Error>(db::immich::get(conn, id)?)).await?;
    let source = source.ok_or_else(source_not_found)?;
    let base = match base {
        Some(base) => base,
        None => url::Url::parse(&source.base_url).map_err(Error::internal)?,
    };
    let (key, sealed) = if let Some(key) = key {
        (key, None)
    } else {
        let stored = immich::stored_key(state.secrets(), &source).await.map_err(Error::internal)?;
        (stored, Some(source.api_key))
    };
    let account = immich::account(base.clone(), key.clone()).await?;
    if account.id != source.immich_user_id {
        return Err(Error::conflict("immich_account_changed", "the API key belongs to another Immich account"));
    }
    let sealed = if let Some(sealed) = sealed {
        sealed
    } else {
        let key = key.expose().as_bytes().to_vec();
        state.secrets().seal(key, id.as_bytes().to_vec()).await.map_err(Error::internal)?
    };
    let now = db::now();
    let source = state
        .store()
        .write(move |tx| {
            if !db::immich::update(tx, id, base.as_str(), &sealed, &account.name, now)? {
                return Err(source_not_found());
            }
            immich::describe(tx, id)?.ok_or_else(source_not_found)
        })
        .await?;
    Ok(axum::Json(source))
}

#[utoipa::path(
    delete,
    path = "/api/admin/immich-sources/{id}",
    operation_id = "delete_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The source")),
    responses(
        (status = NO_CONTENT, description = "The source is gone, with what its import recorded. Imported assets stay; \
          a run in progress stops"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`immich_source_not_found`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    state
        .store()
        .write(move |tx| {
            if !db::immich::delete(tx, id)? {
                return Err(source_not_found());
            }
            crate::jobs::cancel(tx, &immich::job(id))
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/admin/immich-sources/{id}/run",
    operation_id = "run_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The source")),
    responses(
        (status = ACCEPTED, description = "A run is queued, unless one was queued or running already", body = ImmichSource),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`immich_source_not_found`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn run(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<(StatusCode, axum::Json<ImmichSource>), Error> {
    let source = state
        .store()
        .write(move |tx| {
            if db::immich::get(tx, id)?.is_none() {
                return Err(source_not_found());
            }
            immich::request_run(tx, id)?;
            immich::describe(tx, id)?.ok_or_else(source_not_found)
        })
        .await?;
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(source)))
}

#[utoipa::path(
    post,
    path = "/api/admin/immich-sources/{id}/stop",
    operation_id = "stop_immich_source",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The source")),
    responses(
        (status = OK, description = "A queued run is taken out of the queue; a running one is `stopping` and ends after \
          the asset it is on. Stopping a source that is idle changes nothing", body = ImmichSource),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`immich_source_not_found`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn stop(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<ImmichSource>, Error> {
    let source = state
        .store()
        .write(move |tx| {
            if !immich::stop(tx, id)? {
                return Err(source_not_found());
            }
            immich::describe(tx, id)?.ok_or_else(source_not_found)
        })
        .await?;
    Ok(axum::Json(source))
}

#[cfg(test)]
mod tests;
