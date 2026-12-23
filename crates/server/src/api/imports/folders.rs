//! The folder on the server its operator offers for imports, such as the disk of an old computer on a NAS.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, ImportFolders};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Query;
use crate::imports::{ItemKind, checked_folder, folder_error, is_litter, server_folder};
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(in crate::api) struct FolderQuery {
    /// The folder to look into, `/` between its parts; the server's import folder itself without it.
    #[serde(default)]
    path: String,
}

#[utoipa::path(
    get,
    operation_id = "list_import_folders",
    path = "/api/imports/folders",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(FolderQuery),
    responses(
        (status = OK, description = "The folders in it, without hidden ones and links", body = ImportFolders),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`import_folder_not_allowed`: only admins import from the server's folder", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_folder_not_found`: the server offers none, or the folder is gone or closed to it", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<FolderQuery>,
) -> Result<axum::Json<ImportFolders>, Error> {
    state.store().read(move |conn| check_allowed(conn, auth)).await?;
    let root = server_folder(&state)?;
    let path = checked(&query.path)?;
    let items = tokio::task::spawn_blocking(move || root.list(path.as_ref()))
        .await
        .map_err(Error::internal)?
        .map_err(folder_error)?;
    let mut found = ImportFolders { folders: Vec::new(), files: 0 };
    for item in items {
        // A name that is not UTF-8 cannot be asked for; what is in it comes along with the folder around it.
        let Some(name) = item.name.to_str().filter(|name| !is_litter(name)) else { continue };
        match item.kind {
            ItemKind::Folder => found.folders.push(name.to_owned()),
            ItemKind::File { .. } => found.files += 1,
            ItemKind::Link | ItemKind::Special => {}
        }
    }
    Ok(axum::Json(found))
}

pub(super) fn checked(path: &str) -> Result<String, Error> {
    checked_folder(path).ok_or_else(|| Error::invalid_request("the folder is not a path below the import folder"))
}

/// Whether the user may import from the server's folder, and so see what is in it.
pub(super) fn is_allowed(conn: &Connection, auth: Auth) -> rusqlite::Result<bool> {
    Ok(auth.is_admin || db::settings::import_folder_open(conn)?)
}

pub(super) fn check_allowed(conn: &Connection, auth: Auth) -> Result<(), Error> {
    if is_allowed(conn, auth)? {
        Ok(())
    } else {
        Err(Error::client(
            StatusCode::FORBIDDEN,
            "import_folder_not_allowed",
            "only admins import from the server's folder",
        ))
    }
}
