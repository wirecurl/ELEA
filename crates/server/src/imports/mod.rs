//! Imports of Google Takeouts, folders and archives, apart from HTTP.
//!
//! Uploaded files wait in a directory of their import, which only the server reads. It goes once the import is over
//! or was left alone for too long.

use std::io;

use uuid::Uuid;

use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// Removes an uploaded file and its bytes; the caller holds it.
pub async fn discard_file(state: &AppState, import: Uuid, file: Uuid) -> Result<(), Error> {
    // The bytes go first: a row without its file is noticed and removed, a file without its row only by `tidy`.
    gone(tokio::fs::remove_file(state.storage().import_path(import, file)).await)?;
    let now = db::now();
    state.store().write(move |tx| Ok::<_, Error>(db::imports::delete_file(tx, import, file, now)?)).await
}

/// Removes every uploaded file of an import.
pub async fn remove_files(state: &AppState, import: Uuid) -> Result<(), Error> {
    gone(tokio::fs::remove_dir_all(state.storage().imports_dir().join(import.to_string())).await)
}

fn gone(removed: io::Result<()>) -> Result<(), Error> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::internal(error)),
        _ => Ok(()),
    }
}

/// Forgets imports that expired and removes files no import needs any more.
pub async fn tidy(state: &AppState) -> Result<(), Error> {
    let now = db::now();
    state.store().write(move |tx| Ok::<_, Error>(db::imports::expire(tx, now)?)).await?;
    let mut entries = tokio::fs::read_dir(state.storage().imports_dir()).await.map_err(Error::internal)?;
    while let Some(entry) = entries.next_entry().await.map_err(Error::internal)? {
        let Some(import) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else {
            continue;
        };
        if !state.store().read(move |conn| Ok::<_, Error>(db::imports::needs_files(conn, import)?)).await? {
            remove_files(state, import).await?;
        }
    }
    Ok(())
}
