use axum::extract::State;
use elea_protocol::{ErrorBody, ImportFolder, ImportFolderUpdate};

use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/import-folder",
    operation_id = "show_import_folder",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether the server has a folder to import from, and who may", body = ImportFolder),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<ImportFolder>, Error> {
    let open = state.store().read(|conn| Ok::<_, Error>(db::settings::import_folder_open(conn)?)).await?;
    Ok(axum::Json(ImportFolder { configured: state.config().import_dir.is_some(), open }))
}

#[utoipa::path(
    patch,
    path = "/api/admin/import-folder",
    operation_id = "update_import_folder",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = ImportFolderUpdate,
    responses(
        (status = OK, description = "The folder as changed", body = ImportFolder),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<ImportFolderUpdate>,
) -> Result<axum::Json<ImportFolder>, Error> {
    state.store().write(move |tx| Ok::<_, Error>(db::settings::set_import_folder_open(tx, body.open)?)).await?;
    Ok(axum::Json(ImportFolder { configured: state.config().import_dir.is_some(), open: body.open }))
}
