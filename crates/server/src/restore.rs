//! The completeness check of a database's originals, and restoring a snapshot into an empty data directory.
//!
//! A restore copies the snapshot to a hidden temporary file in the data directory, checks and migrates the copy,
//! and checks that every original it refers to is stored with the right size and SHA-256. Only then does the copy
//! become the database; otherwise it is deleted and the data directory stays as it was.
//!
//! The secret key is checked apart from that: without it only the Immich API keys and OIDC client secrets are lost,
//! which an admin can enter again, so it does not stop a restore.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use uuid::Uuid;

use crate::config::DATABASE_FILE;
use crate::db;
use crate::immich::{self, KeyError};
use crate::lock::{self, LockError};
use crate::secrets::{self, Secrets};
use crate::storage::{Problem, Sha256, Storage};
use crate::store::{self, Store};

const TEMP_PREFIX: &str = ".elea-restore-";
const TEMP_SUFFIX: &str = ".tmp";

/// An original the database refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Blob {
    sha256: Sha256,
    size: u64,
}

/// An original that is missing or not what the database says.
#[derive(Debug)]
pub struct Damaged {
    pub sha256: Sha256,
    pub path: PathBuf,
    pub problem: Problem,
}

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.path.display(), self.problem)
    }
}

/// How far a check has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub checked: usize,
    pub total: usize,
    pub checked_bytes: u64,
    pub total_bytes: u64,
}

/// Every original the database refers to.
fn blobs(conn: &Connection) -> rusqlite::Result<Vec<Blob>> {
    let mut statement = conn.prepare("SELECT sha256, size FROM blobs ORDER BY sha256")?;
    statement
        .query_map([], |row| Ok(Blob { sha256: db::assets::sha256(row, 0)?, size: db::unsigned(1, row.get(1)?)? }))?
        .collect()
}

/// Reads every original in `blobs` and returns those that are missing or damaged. Blocks; reports after each file.
fn check_originals(storage: &Storage, blobs: &[Blob], progress: &mut dyn FnMut(Progress)) -> Vec<Damaged> {
    let mut state = Progress {
        checked: 0,
        total: blobs.len(),
        checked_bytes: 0,
        total_bytes: blobs.iter().map(|blob| blob.size).sum(),
    };
    let mut damaged = Vec::new();
    for blob in blobs {
        if let Err(problem) = storage.check(blob.sha256, blob.size) {
            damaged.push(Damaged { sha256: blob.sha256, path: storage.original_path(blob.sha256), problem });
        }
        state.checked += 1;
        state.checked_bytes += blob.size;
        progress(state);
    }
    damaged
}

/// Checks every original the database of `store` refers to. Works beside a running server.
pub async fn verify(
    store: &Store,
    data_dir: &Path,
    mut progress: impl FnMut(Progress) + Send + 'static,
) -> Result<Vec<Damaged>, store::Error> {
    let blobs = store.read(|conn| Ok::<_, store::Error>(blobs(conn)?)).await?;
    let storage = Storage::at(data_dir);
    tokio::task::spawn_blocking(move || check_originals(&storage, &blobs, &mut progress))
        .await
        .map_err(|_| store::Error::Panicked)
}

/// A stored secret that cannot be opened with the secret key: an Immich source's API key or an OIDC provider's
/// client secret.
#[derive(Debug)]
pub enum SealedKey {
    ImmichSource { id: Uuid, error: KeyError },
    OidcProvider { id: Uuid, error: secrets::Error },
}

impl fmt::Display for SealedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ImmichSource { id, error } => write!(f, "Immich source {id}: {error}"),
            Self::OidcProvider { id, error } => write!(f, "OIDC provider {id}: cannot open the client secret: {error}"),
        }
    }
}

/// The stored secrets the key in `secret_key_file` cannot open. Works beside a running server.
pub async fn check_secret_key(store: &Store, secret_key_file: PathBuf) -> Result<Vec<SealedKey>, store::Error> {
    let (sources, providers) = store
        .read(|conn| {
            let mut sources = Vec::new();
            for id in db::immich::ids(conn)? {
                sources.extend(db::immich::get(conn, id)?);
            }
            Ok::<_, store::Error>((sources, db::oidc::all(conn)?))
        })
        .await?;
    let secrets = Secrets::new(secret_key_file);
    let mut sealed = Vec::new();
    for source in sources {
        if let Err(error) = immich::stored_key(&secrets, &source).await {
            sealed.push(SealedKey::ImmichSource { id: source.id, error });
        }
    }
    for provider in providers {
        if let Err(error) = secrets.open(provider.client_secret, provider.id.as_bytes().to_vec()).await {
            sealed.push(SealedKey::OidcProvider { id: provider.id, error });
        }
    }
    Ok(sealed)
}

/// What a restore found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restored {
    pub originals: usize,
    pub bytes: u64,
}

/// Why a restore did not happen. The data directory is unchanged in every case.
#[derive(Debug)]
pub enum RestoreError {
    /// A server or another restore uses the data directory.
    Locked(LockError),
    /// The data directory holds a library with accounts or originals.
    NotEmpty,
    /// The snapshot cannot be read as an Elea database.
    Unreadable(String),
    /// The snapshot was written by a newer server.
    TooNew {
        found: usize,
        latest: usize,
    },
    /// Originals the snapshot refers to are missing or damaged.
    Incomplete(Vec<Damaged>),
    Io(io::Error),
    Database(store::Error),
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked(error) => error.fmt(f),
            Self::NotEmpty => f.write_str(
                "the data directory already holds a library with accounts or originals; \
                 restore into a new data directory, or move its database away first",
            ),
            Self::Unreadable(reason) => write!(f, "the snapshot cannot be restored: {reason}"),
            Self::TooNew { found, latest } => write!(
                f,
                "the snapshot has schema version {found}, but this server knows only up to {latest}; \
                 restore it with a newer server"
            ),
            Self::Incomplete(damaged) => write!(f, "missing or damaged originals: {}", damaged.len()),
            Self::Io(error) => write!(f, "file error: {error}"),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RestoreError {}

impl From<io::Error> for RestoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<store::Error> for RestoreError {
    fn from(error: store::Error) -> Self {
        Self::Database(error)
    }
}

impl From<rusqlite::Error> for RestoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(store::Error::from(error))
    }
}

/// Restores `snapshot` as the database of `data_dir` once every original it refers to is complete. Blocks.
///
/// The data directory may hold the originals (from a file backup) and a database without accounts or originals, as a
/// fresh server leaves it, but no server may run on it.
pub fn restore(snapshot: &Path, data_dir: &Path, progress: &mut dyn FnMut(Progress)) -> Result<Restored, RestoreError> {
    let _lock = lock::lock(data_dir).map_err(RestoreError::Locked)?;
    let database = data_dir.join(DATABASE_FILE);
    if !is_unused(&database)? {
        return Err(RestoreError::NotEmpty);
    }
    remove_leftovers(data_dir)?;
    let temp = tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX).tempfile_in(data_dir)?.into_temp_path();
    std::fs::copy(snapshot, &temp).map_err(|error| RestoreError::Unreadable(error.to_string()))?;
    let blobs = prepare(&temp)?;

    let damaged = check_originals(&Storage::at(data_dir), &blobs, progress);
    if !damaged.is_empty() {
        return Err(RestoreError::Incomplete(damaged));
    }
    for suffix in ["", "-wal", "-shm", "-journal"] {
        match std::fs::remove_file(data_dir.join(format!("{DATABASE_FILE}{suffix}"))) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    temp.persist_noclobber(&database).map_err(|error| RestoreError::Io(error.error))?;
    File::open(data_dir)?.sync_all()?;
    Ok(Restored { originals: blobs.len(), bytes: blobs.iter().map(|blob| blob.size).sum() })
}

/// Checks and migrates the copied snapshot, leaves it as one `fsync`ed file and returns its originals.
fn prepare(path: &Path) -> Result<Vec<Blob>, RestoreError> {
    let unreadable = |error: rusqlite::Error| RestoreError::Unreadable(error.to_string());
    let mut conn = Connection::open(path).map_err(unreadable)?;
    let check: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(unreadable)?;
    if check != "ok" {
        return Err(RestoreError::Unreadable(format!("the database is damaged: {check}")));
    }
    if store::schema_version(&conn)? == 0 {
        return Err(RestoreError::Unreadable("it is not an Elea database".to_owned()));
    }
    store::migrate(&mut conn).map_err(|error| match error {
        store::Error::SchemaTooNew { found, latest } => RestoreError::TooNew { found, latest },
        error => RestoreError::Database(error),
    })?;
    conn.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
    let blobs = blobs(&conn)?;
    conn.close().map_err(|(_, error)| error)?;
    File::open(path)?.sync_all()?;
    Ok(blobs)
}

/// Whether the database at `path` is absent or holds neither accounts nor originals.
fn is_unused(path: &Path) -> Result<bool, RestoreError> {
    if !path.try_exists()? {
        return Ok(true);
    }
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut tables =
        conn.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name IN ('users', 'blobs')")?;
    let tables: Vec<String> = tables.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
    for table in tables {
        let rows: i64 = conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0))?;
        if rows > 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Removes the temporary copies of restores that a crash interrupted.
fn remove_leftovers(data_dir: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(data_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(TEMP_PREFIX) && name.ends_with(TEMP_SUFFIX) && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
