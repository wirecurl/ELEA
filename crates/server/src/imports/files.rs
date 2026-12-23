//! Where the files of an import are read from: its uploads, or a folder on the server.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};

use uuid::Uuid;

use super::server_folder::ServerFolder;
use crate::db;
use crate::error::Error;
use crate::state::AppState;
use crate::storage::Storage;

#[derive(Debug, Clone)]
pub enum Files {
    Uploaded { storage: Storage, import: Uuid },
    OnServer(Picked),
}

/// A folder below the server's import folder. What is in it goes by paths that begin with its own name.
#[derive(Debug, Clone)]
pub struct Picked {
    pub root: ServerFolder,
    pub folder: PathBuf,
}

impl Picked {
    /// What the paths of its files start from.
    pub fn base(&self) -> &Path {
        self.folder.parent().unwrap_or(Path::new(""))
    }
}

impl Files {
    pub async fn of(state: &AppState, import: Uuid) -> Result<Self, Error> {
        let folder = state.store().read(move |conn| Ok::<_, Error>(db::imports::folder(conn, import)?)).await?;
        Ok(match folder {
            None => Self::Uploaded { storage: state.storage().clone(), import },
            Some(folder) => Self::OnServer(Picked { root: server_folder(state)?, folder: folder.into() }),
        })
    }

    /// Opens an uploaded `file`, or what is at `path` in the picked folder.
    pub fn open(&self, file: Uuid, path: Vec<u8>) -> io::Result<File> {
        match self {
            Self::Uploaded { storage, import } => File::open(storage.import_path(*import, file)),
            Self::OnServer(picked) => picked.root.open(&picked.base().join(PathBuf::from(OsString::from_vec(path)))),
        }
    }

    /// Whether only a single file is missing and not everything.
    pub fn are_there(&self) -> bool {
        matches!(self, Self::OnServer(picked) if picked.root.has(&picked.folder))
    }

    /// The error for its user when something could not be opened.
    pub fn unavailable(&self, error: io::Error) -> Error {
        match self {
            Self::Uploaded { .. } => Error::internal(error),
            Self::OnServer(_) => folder_error(error),
        }
    }
}

/// The folder the operator offers, or `import_folder_not_found` without one.
pub fn server_folder(state: &AppState) -> Result<ServerFolder, Error> {
    let root = state.config().import_dir.clone().ok_or_else(|| Error::not_found("import_folder_not_found"))?;
    Ok(ServerFolder::new(root))
}

/// A folder that is gone, a link or closed to the server is told to the user; other errors are the server's.
pub fn folder_error(error: io::Error) -> Error {
    use io::ErrorKind::{InvalidInput, NotADirectory, NotFound, PermissionDenied};
    match error.kind() {
        NotFound | NotADirectory | PermissionDenied | InvalidInput => Error::not_found("import_folder_not_found"),
        _ => Error::internal(error),
    }
}

/// The path of a folder below the server's import folder with single slashes between its parts, empty for that folder
/// itself; `None` when it leads elsewhere.
pub fn checked_folder(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            Component::RootDir | Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    (!path.contains('\0')).then(|| parts.join("/"))
}
