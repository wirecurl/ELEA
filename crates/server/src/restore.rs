//! The completeness check of a database's originals, going back to a snapshot on a running server, and restoring one
//! into an empty data directory.
//!
//! Both work on a copy of the snapshot, a hidden temporary file in the data directory, which is checked and migrated
//! first. A restore also checks that every original the snapshot refers to is stored with the right size and SHA-256.
//! Only then does the database change, in one transaction; otherwise it stays as it was.
//!
//! The secret key is checked apart from that: without it only the Immich API keys and OIDC client secrets are lost,
//! which an admin can enter again, so it does not stop a restore.

use std::fmt;
use std::fs::File;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use tempfile::TempPath;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::DATABASE_FILE;
use crate::db;
use crate::immich::{self, KeyError};
use crate::lock::{self, LockError};
use crate::originals::identity::{self, LibraryId, Refused};
use crate::originals::reach::{self, Away};
use crate::secrets::{self, Secrets};
use crate::storage::{Problem, Sha256, Storage};
use crate::store::{self, Store};
use crate::{scrub, space};

mod back;
pub(crate) mod runs;

pub use runs::Restores;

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

/// Reads every original in `blobs` and returns those that are missing or damaged. Blocks; reports after each file, and
/// stops with [`RestoreError::Stopped`] when `progress` breaks.
fn check_originals(
    storage: &Storage,
    blobs: &[Blob],
    progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
) -> Result<Vec<Damaged>, RestoreError> {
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
        if progress(state).is_break() {
            return Err(RestoreError::Stopped);
        }
    }
    Ok(damaged)
}

/// Checks every original the database of `store` refers to. Works beside a running server.
pub async fn verify(
    store: &Store,
    storage: Storage,
    mut progress: impl FnMut(Progress) + Send + 'static,
) -> Result<Vec<Damaged>, RestoreError> {
    let blobs = store.read(|conn| Ok::<_, store::Error>(blobs(conn)?)).await?;
    let reach = storage.reach().clone();
    let mut progress = move |at| {
        progress(at);
        ControlFlow::Continue(())
    };
    reach.judging(blocking(move || check_originals(&storage, &blobs, &mut progress))).await
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, RestoreError> + Send + 'static,
) -> Result<T, RestoreError> {
    tokio::task::spawn_blocking(f).await.map_err(|_| store::Error::Panicked)?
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

/// Why a snapshot was not restored. The library is unchanged in every case.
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
    /// The snapshot holds the library of other people.
    OtherLibrary,
    /// Originals the snapshot refers to are missing or damaged.
    Incomplete(Vec<Damaged>),
    /// The directory of the originals belongs to another library, or cannot be read.
    Refused(Refused),
    /// The share with the originals is out of reach.
    Away,
    /// Too little space is left on the disk for the copies this takes.
    Full,
    /// The server is shutting down.
    Stopped,
    Io(io::Error),
    Database(store::Error),
    Other(Box<dyn std::error::Error + Send + Sync>),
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
            Self::OtherLibrary => f.write_str("the snapshot holds another library, with other accounts"),
            Self::Incomplete(damaged) => write!(f, "missing or damaged originals: {}", damaged.len()),
            Self::Refused(refused) => refused.fmt(f),
            Self::Away => Away.fmt(f),
            Self::Full => f.write_str("too little space is left on the disk"),
            Self::Stopped => f.write_str("the server is shutting down"),
            Self::Io(error) => write!(f, "file error: {error}"),
            Self::Database(error) => error.fmt(f),
            Self::Other(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Database(error) => Some(error),
            Self::Other(error) => Some(&**error),
            _ => None,
        }
    }
}

impl RestoreError {
    /// What clients translate.
    fn code(&self) -> &'static str {
        match self {
            Self::Unreadable(_) => "snapshot_unreadable",
            Self::TooNew { .. } => "snapshot_too_new",
            Self::OtherLibrary => "snapshot_of_other_library",
            Self::Incomplete(_) => "originals_incomplete",
            Self::NotEmpty => "server_in_use",
            Self::Stopped => "server_stopping",
            Self::Full => "insufficient_storage",
            Self::Away => "originals_unavailable",
            error if space::ran_out(error) => "insufficient_storage",
            error if reach::is_away(error) => "originals_unavailable",
            _ => "internal",
        }
    }
}

impl From<io::Error> for RestoreError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Away> for RestoreError {
    fn from(_: Away) -> Self {
        Self::Away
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
/// fresh server leaves it, but no server may run on it. With a directory of their own, `originals`, that holds them, and
/// afterwards the server takes it for the one of this library.
pub fn restore(
    snapshot: &Path,
    data_dir: &Path,
    originals: Option<&Path>,
    progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
) -> Result<Restored, RestoreError> {
    let _lock = lock::lock(data_dir).map_err(RestoreError::Locked)?;
    let database = data_dir.join(DATABASE_FILE);
    if database.try_exists()? && !is_unused(&open_read_only(&database)?)? {
        return Err(RestoreError::NotEmpty);
    }
    remove_leftovers(data_dir)?;
    let copy = Copy::of(snapshot, data_dir)?;
    let root = originals.unwrap_or(data_dir);
    let marked = LibraryId::in_dir(root)?;
    if originals.is_some()
        && let (Some(expected), Some(found)) = (copy.library()?, marked)
        && expected != found
    {
        return Err(RestoreError::Refused(Refused::Another { dir: root.to_owned() }));
    }
    let restored = copy.check(&Storage::at(root), false, progress)?;
    copy.start_over(&restored.damaged)?;
    let id = match originals {
        Some(_) => Some(identity::mark(root, marked.or(copy.library()?))?),
        None => marked,
    };
    copy.belong_to(id)?;
    let mut database = Connection::open(database)?;
    store::replace(&mut database, &open_read_only(&copy.path)?)?;
    database.close().map_err(|(_, error)| error)?;
    File::open(data_dir)?.sync_all()?;
    Ok(Restored { originals: restored.originals, bytes: restored.bytes })
}

/// A copy of a snapshot that was checked and brought to this server's schema. It is deleted when dropped.
#[derive(Debug)]
struct Copy {
    path: TempPath,
}

/// What a check of all originals of a snapshot found.
struct Checked {
    originals: usize,
    bytes: u64,
    damaged: Vec<Damaged>,
}

impl Copy {
    /// Copies the snapshot into the data directory. Blocks.
    fn of(snapshot: &Path, data_dir: &Path) -> Result<Self, RestoreError> {
        let path =
            tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(TEMP_SUFFIX).tempfile_in(data_dir)?.into_temp_path();
        std::fs::copy(snapshot, &path).map_err(|error| match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => RestoreError::Io(error),
            _ => RestoreError::Unreadable(error.to_string()),
        })?;
        prepare(&path)?;
        Ok(Self { path })
    }

    /// The number of the library the snapshot is of, if its originals were in a directory of their own.
    fn library(&self) -> rusqlite::Result<Option<LibraryId>> {
        LibraryId::of(&open_read_only(&self.path)?)
    }

    /// Has the database restored from the copy belong to the directory of originals with the number `id`.
    fn belong_to(&self, id: Option<LibraryId>) -> Result<(), RestoreError> {
        LibraryId::set(id, &Connection::open(&self.path)?)?;
        Ok(File::open(&self.path)?.sync_all()?)
    }

    /// Reads every original the copy refers to. Fails with [`RestoreError::Incomplete`] when some are missing or
    /// damaged, unless `without_missing`. Blocks.
    fn check(
        &self,
        storage: &Storage,
        without_missing: bool,
        progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
    ) -> Result<Checked, RestoreError> {
        let blobs = blobs(&open_read_only(&self.path)?)?;
        let damaged = check_originals(storage, &blobs, progress)?;
        if !damaged.is_empty() && !without_missing {
            return Err(RestoreError::Incomplete(damaged));
        }
        Ok(Checked { originals: blobs.len(), bytes: blobs.iter().map(|blob| blob.size).sum(), damaged })
    }

    /// Ends what a backup of unknown age must not bring back to life, since it may have ended after it: sessions,
    /// devices, invitations and album links. Imports of uploaded files end too, as a backup leaves those out. Everybody signs in again with what the backup knows; a phone that does
    /// so asks about each of its photos anew, so it sends those that arrived after the backup. Every cursor of a sync
    /// ends too, and the time in the trash starts anew, as does that of refused files of guests. Records what the check
    /// of the originals found. Blocks.
    fn start_over(&self, damaged: &[Damaged]) -> Result<(), RestoreError> {
        let mut conn = Connection::open(&self.path)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let tx = conn.transaction()?;
        let now = OffsetDateTime::now_utc();
        let seconds = now.unix_timestamp();
        tx.execute_batch(
            "DELETE FROM sessions; DELETE FROM invitations WHERE used_at IS NULL; DELETE FROM library_invitations; \
             DELETE FROM album_links; \
             DELETE FROM imports WHERE folder IS NULL AND state IN ('collecting', 'scanning', 'ready', 'failed') \
               AND started_at IS NULL;",
        )?;
        tx.execute(
            "UPDATE imports SET state = 'cancelled', problem = NULL, changed_at = ?1, finished_at = ?1 \
             WHERE folder IS NULL AND state IN ('running', 'paused', 'failed')",
            [seconds],
        )?;
        tx.execute("UPDATE devices SET revoked_at = ?1 WHERE revoked_at IS NULL", [seconds])?;
        tx.execute("UPDATE assets SET trashed_at = ?1 WHERE trashed_at IS NOT NULL", [seconds])?;
        tx.execute("UPDATE guest_files SET refused_at = ?1 WHERE refused_at IS NOT NULL", [seconds])?;
        tx.execute("UPDATE file_removals SET created_at = ?1", [seconds])?;
        tx.execute(
            "INSERT INTO blob_checks (sha256, checked_at, verified_at) SELECT sha256, ?1, ?1 FROM blobs WHERE true \
             ON CONFLICT (sha256) DO UPDATE SET checked_at = ?1, verified_at = ?1, problem = NULL",
            [seconds],
        )?;
        for damaged in damaged {
            tx.execute("DELETE FROM blob_checks WHERE sha256 = ?1", [damaged.sha256.to_string()])?;
            db::blob_checks::record(&tx, damaged.sha256, seconds, Some(scrub::kind(&damaged.problem)))?;
        }
        db::jobs::requeue_running(&tx, seconds)?;
        // Nobody knows how far the numbers went after the backup; none was ever as high as the time in milliseconds.
        let milliseconds = i64::try_from(now.unix_timestamp_nanos() / 1_000_000).unwrap_or(i64::MAX / 2);
        db::sync::start_over(&tx, milliseconds)?;
        tx.commit()?;
        conn.close().map_err(|(_, error)| error)?;
        Ok(())
    }
}

/// Checks and migrates the copied snapshot and leaves it as one `fsync`ed file.
fn prepare(path: &Path) -> Result<(), RestoreError> {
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
    conn.close().map_err(|(_, error)| error)?;
    File::open(path)?.sync_all()?;
    Ok(())
}

fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// Whether the database of `conn` holds neither accounts nor originals.
fn is_unused(conn: &Connection) -> Result<bool, RestoreError> {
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

/// Removes the temporary copies of restores that a crash interrupted. Nothing may be restoring.
pub fn remove_leftovers(data_dir: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(data_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // SQLite names the files beside a database it works on after it.
        let copy = ["-journal", "-wal", "-shm"].iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name);
        if copy.starts_with(TEMP_PREFIX) && copy.ends_with(TEMP_SUFFIX) && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
