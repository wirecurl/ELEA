//! The SQLite database.
//!
//! SQLite allows one writer at a time, so the store keeps exactly one writing connection behind a mutex and a few
//! read-only connections that WAL mode lets run beside it. All calls block, so async code runs them on Tokio's
//! blocking pool through [`Store::read`] and [`Store::write`].

use std::fmt;
use std::fs::File;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};

use crate::snapshots;
use crate::space::Space;

mod migrate;
#[cfg(test)]
mod update_tests;

const READERS: usize = 4;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// A server with much to write lets go of the lock for less than a millisecond between two transactions. SQLite, which
/// asks ten times a second in the end, may not meet such a moment for as long as that goes on.
const LOCK_PAUSE: Duration = Duration::from_micros(100);
const WAL_PAUSE: Duration = Duration::from_millis(10);
/// A backup copies this many pages (4 MiB at the default page size) and then pauses, so it shares the disk.
const BACKUP_PAGES: i32 = 1024;
const BACKUP_PAUSE: Duration = Duration::from_millis(10);

/// A handle to the database, cheap to clone.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
    /// How long a write waits for another process that writes.
    patience: Duration,
}

struct Inner {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Readers,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store").finish_non_exhaustive()
    }
}

impl Store {
    /// Opens or creates the database at `path` and migrates it to the latest schema. One that holds something already gets a
    /// snapshot in the `snapshots` directory beside it first; without that nothing is migrated. Blocks.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let dir = path.parent().unwrap_or(path);
        Self::open_with(path, migrate::MIGRATIONS, &Space::new(dir.to_owned(), dir.to_owned(), path.to_owned()))
    }

    fn open_with(path: &Path, migrations: &[migrate::Migration], space: &Space) -> Result<Self, Error> {
        let mut writer = Connection::open(path)?;
        let mode = enter_wal(&writer)?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::NoWal(mode));
        }
        // FULL makes a commit survive a power loss: a client may delete its copy once the server confirmed.
        writer.pragma_update(None, "synchronous", "FULL")?;
        configure(&writer)?;
        migrate::migrate_after(&mut writer, migrations, migrations.len(), |version| {
            if version == 0 {
                return Ok(());
            }
            let dir = snapshots::beside(path);
            snapshots::before_update(path, &dir, space, version)
                .map_err(|source| Error::NotUpdated { dir, source: Box::new(source) })
        })?;

        let readers = (0..READERS).map(|_| open_reader(path)).collect::<Result<Vec<_>, Error>>()?;

        Ok(Self {
            inner: Arc::new(Inner {
                path: path.to_owned(),
                writer: Mutex::new(writer),
                readers: Readers { idle: Mutex::new(readers), returned: Condvar::new() },
            }),
            patience: BUSY_TIMEOUT,
        })
    }

    /// Runs `f` on a read-only connection.
    pub async fn read<T, E, F>(&self, f: F) -> Result<T, E>
    where
        F: FnOnce(&Connection) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<Error> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || inner.readers.with(f)).await.map_err(|_| Error::Panicked)?
    }

    /// Runs `f` in an immediate transaction on the writing connection and commits it when `f` succeeds.
    pub async fn write<T, E, F>(&self, f: F) -> Result<T, E>
    where
        F: FnOnce(&Transaction<'_>) -> Result<T, E> + Send + 'static,
        T: Send + 'static,
        E: From<Error> + Send + 'static,
    {
        let (inner, patience) = (Arc::clone(&self.inner), self.patience);
        tokio::task::spawn_blocking(move || {
            // A panic inside `f` drops its transaction, which rolls back, so the connection stays usable.
            let writer = inner.writer.lock().unwrap_or_else(PoisonError::into_inner);
            let tx = begin(&writer, patience)?;
            let value = f(&tx)?;
            tx.commit().map_err(Error::from)?;
            Ok(value)
        })
        .await
        .map_err(|_| Error::Panicked)?
    }

    /// The same store, whose writes wait as long as `patience` for another process that writes, longer than a server may
    /// keep a request waiting.
    #[must_use]
    pub fn with_patience(&self, patience: Duration) -> Self {
        Self { inner: Arc::clone(&self.inner), patience }
    }

    /// Runs `f` on the writing connection outside a transaction, which nobody else writes on meanwhile. Blocks.
    pub fn exclusively<T>(&self, f: impl FnOnce(&mut Connection) -> T) -> T {
        f(&mut self.inner.writer.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// A read-only connection of the caller's own. Blocks.
    pub fn reader(&self) -> Result<Connection, Error> {
        open_reader(&self.inner.path)
    }

    /// The file of the database.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.inner.path
    }
}

/// Copies the database at `source` into a new file at `destination` with SQLite's online backup and `fsync`s it. Blocks.
///
/// The copy reads in one transaction on a connection of its own, so it is one consistent state and, in WAL mode, never
/// holds up writers. The copy is a single file in rollback-journal mode.
pub fn backup(source: &Path, destination: &Path) -> Result<(), Error> {
    let source = open_reader(source)?;
    // One read transaction for all steps: a backup whose source changes between steps would start over.
    source.execute_batch("BEGIN")?;
    source.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
    let mut copy = Connection::open(destination)?;
    {
        let backup = Backup::new(&source, &mut copy)?;
        while backup.step(BACKUP_PAGES)? != StepResult::Done {
            thread::sleep(BACKUP_PAUSE);
        }
    }
    copy.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
    copy.close().map_err(|(_, error)| error)?;
    source.execute_batch("COMMIT")?;
    File::open(destination).and_then(|file| file.sync_all()).map_err(Error::Io)
}

/// Gives the database of `conn` the content of the one of `source`, in one step that a crash undoes or leaves complete:
/// SQLite writes the whole copy in a single transaction. Blocks.
pub fn replace(conn: &mut Connection, source: &Connection) -> Result<(), Error> {
    match Backup::new(source, conn)?.step(-1)? {
        StepResult::Done => Ok(()),
        _ => Err(Error::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        ))),
    }
}

/// Brings the database of `conn` to the latest schema, as opening a [`Store`] does.
pub fn migrate(conn: &mut Connection) -> Result<(), Error> {
    configure(conn)?;
    migrate::migrate_to(conn, migrate::MIGRATIONS, migrate::MIGRATIONS.len())
}

/// Brings the database of `conn` to schema version `target`, up or down.
#[cfg(test)]
pub fn migrate_to(conn: &mut Connection, target: usize) -> Result<(), Error> {
    configure(conn)?;
    migrate::migrate_to(conn, migrate::MIGRATIONS, target)
}

/// The schema version of the database of `conn`; 0 for a database the server never migrated.
pub fn schema_version(conn: &Connection) -> Result<usize, Error> {
    migrate::version(conn)
}

/// The schema version of the database at `path`, which is only read.
pub fn schema_version_of(path: &Path) -> Result<usize, Error> {
    schema_version(&open_reader(path)?)
}

/// The schema version this server brings databases to.
pub fn latest_version() -> usize {
    migrate::MIGRATIONS.len()
}

/// Returns the journal mode the database is in then. SQLite does not wait for another process that does the same to a new
/// database, whatever the timeout.
fn enter_wal(conn: &Connection) -> rusqlite::Result<String> {
    let start = Instant::now();
    loop {
        match conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0)) {
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) && start.elapsed() < BUSY_TIMEOUT =>
            {
                thread::sleep(WAL_PAUSE);
            }
            result => return result,
        }
    }
}

/// Begins to write as soon as no other process does, or fails after `patience`.
fn begin(conn: &Connection, patience: Duration) -> Result<Transaction<'_>, Error> {
    let start = Instant::now();
    conn.busy_timeout(Duration::ZERO)?;
    let begun = loop {
        // Nobody else has the connection, so no transaction is open on it.
        match Transaction::new_unchecked(conn, TransactionBehavior::Immediate) {
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) && start.elapsed() < patience => {
                thread::sleep(LOCK_PAUSE);
            }
            result => break result,
        }
    };
    conn.busy_timeout(BUSY_TIMEOUT)?;
    Ok(begun?)
}

fn open_reader(path: &Path) -> Result<Connection, Error> {
    let reader = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    configure(&reader)?;
    Ok(reader)
}

fn configure(conn: &Connection) -> Result<(), Error> {
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // The triggers of `asset_words` call it.
    conn.create_scalar_function(
        "words_of",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC | FunctionFlags::SQLITE_INNOCUOUS,
        |context| Ok(context.get::<Option<String>>(0)?.as_deref().and_then(crate::text::words_of)),
    )?;
    Ok(())
}

struct Readers {
    idle: Mutex<Vec<Connection>>,
    returned: Condvar,
}

impl Readers {
    fn with<T>(&self, f: impl FnOnce(&Connection) -> T) -> T {
        let conn = {
            let mut idle = self.idle.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(conn) = idle.pop() {
                    break conn;
                }
                idle = self.returned.wait(idle).unwrap_or_else(PoisonError::into_inner);
            }
        };
        // The connection goes back to the pool even when `f` panics, or the pool would shrink for good.
        let result = panic::catch_unwind(AssertUnwindSafe(|| f(&conn)));
        self.idle.lock().unwrap_or_else(PoisonError::into_inner).push(conn);
        self.returned.notify_one();
        result.unwrap_or_else(|payload| panic::resume_unwind(payload))
    }
}

/// A failure of the database.
#[derive(Debug)]
pub enum Error {
    Sqlite(rusqlite::Error),
    /// The file system does not support WAL mode; the value is the journal mode SQLite fell back to.
    NoWal(String),
    /// A migration failed, and all of them were rolled back.
    Migration {
        name: &'static str,
        source: rusqlite::Error,
    },
    /// The snapshot from before an update cannot be written to `dir`, so nothing was migrated.
    NotUpdated {
        dir: PathBuf,
        source: Box<Error>,
    },
    /// Too little space is left for a copy of the database, which needs this many bytes free.
    NoRoomForSnapshot(u64),
    /// The database was migrated by a newer version of the server.
    SchemaTooNew {
        found: usize,
        latest: usize,
    },
    /// `PRAGMA user_version` holds a value no version of the server writes.
    UnknownVersion(i64),
    /// Reading or writing a file beside the database failed.
    Io(std::io::Error),
    /// A database call panicked.
    Panicked,
}

impl Error {
    /// Whether another process wrote to the database for longer than this one waits.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Sqlite(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(f, "database error: {error}"),
            Self::Migration { name, source } => {
                write!(f, "migration {name} failed, and the database stays as it was: {source}")
            }
            Self::NotUpdated { dir, source } => write!(
                f,
                "the database was not updated, because no snapshot of it could be written to {} first: {source}. \
                 Solve that and start again; until then the previous version of Elea still works with this database",
                dir.display()
            ),
            Self::NoRoomForSnapshot(needed) => {
                write!(f, "too little space is left, {} MiB must be free", needed.div_ceil(1 << 20))
            }
            Self::NoWal(mode) => write!(f, "the database cannot use WAL mode (journal mode is {mode})"),
            Self::SchemaTooNew { found, latest } => write!(
                f,
                "the database has schema version {found}, but this server knows only up to {latest}; \
                 it was used by a newer server"
            ),
            Self::UnknownVersion(version) => write!(f, "the database has an unknown schema version {version}"),
            Self::Io(error) => write!(f, "file error: {error}"),
            Self::Panicked => f.write_str("a database call panicked"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(source) | Self::Migration { source, .. } => Some(source),
            Self::Io(source) => Some(source),
            Self::NotUpdated { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::{Error, READERS, Store};

    fn open() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let store = Store::open(&dir.path().join("elea.sqlite")).expect("open the store");
        (dir, store)
    }

    async fn count(store: &Store) -> i64 {
        store
            .read(|conn| Ok::<_, Error>(conn.query_row("SELECT count(*) FROM invitations", [], |row| row.get(0))?))
            .await
            .expect("count")
    }

    const INSERT_INVITATION: &str = "INSERT INTO invitations (id, token_hash, is_admin, created_at, expires_at) \
                                     VALUES (?1, CAST(?1 AS BLOB), 0, 0, 0)";

    #[tokio::test]
    async fn uses_wal_and_enforces_foreign_keys() {
        let (_dir, store) = open();

        let mode: String = store
            .read(|conn| Ok::<_, Error>(conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?))
            .await
            .expect("journal mode");
        assert_eq!(mode, "wal");

        let result = store
            .write(|tx| {
                tx.execute(
                    "INSERT INTO sessions (id, token_hash, user_id, created_at, last_used_at) \
                     VALUES ('s', x'00', 'nobody', 0, 0)",
                    [],
                )?;
                Ok::<_, Error>(())
            })
            .await;
        assert!(matches!(result, Err(Error::Sqlite(_))));
    }

    #[tokio::test]
    async fn commits_a_successful_write_and_rolls_back_a_failed_one() {
        let (_dir, store) = open();

        store.write(|tx| Ok::<_, Error>(tx.execute(INSERT_INVITATION, ["a"])?)).await.expect("insert");
        let failed = store
            .write(|tx| {
                tx.execute(INSERT_INVITATION, ["b"])?;
                Err::<(), _>(Error::Panicked)
            })
            .await;

        assert!(failed.is_err());
        assert_eq!(count(&store).await, 1);
    }

    #[tokio::test]
    async fn readers_cannot_write() {
        let (_dir, store) = open();

        let result = store.read(|conn| Ok::<_, Error>(conn.execute(INSERT_INVITATION, ["a"])?)).await;

        assert!(matches!(result, Err(Error::Sqlite(_))));
    }

    #[tokio::test]
    async fn more_reads_than_readers_wait_for_a_free_connection() {
        let (_dir, store) = open();
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));

        let reads = (0..READERS * 3).map(|_| {
            let (store, running, most) = (store.clone(), Arc::clone(&running), Arc::clone(&most));
            tokio::spawn(async move {
                store
                    .read(move |conn| {
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        running.fetch_sub(1, Ordering::SeqCst);
                        Ok::<i64, Error>(conn.query_row("SELECT 1", [], |row| row.get(0))?)
                    })
                    .await
            })
        });
        for read in reads.collect::<Vec<_>>() {
            assert_eq!(read.await.expect("task").expect("read"), 1);
        }

        assert!(most.load(Ordering::SeqCst) <= READERS);
    }

    #[tokio::test]
    async fn a_panicking_call_keeps_the_connections_usable() {
        let (_dir, store) = open();

        for _ in 0..=READERS {
            let read = store.read(|_| -> Result<(), Error> { panic!("boom") }).await;
            assert!(matches!(read, Err(Error::Panicked)));
        }
        let write = store
            .write(|tx| -> Result<(), Error> {
                tx.execute(INSERT_INVITATION, ["a"])?;
                panic!("boom")
            })
            .await;
        assert!(matches!(write, Err(Error::Panicked)));

        assert_eq!(count(&store).await, 0);
        store.write(|tx| Ok::<_, Error>(tx.execute(INSERT_INVITATION, ["a"])?)).await.expect("insert");
        assert_eq!(count(&store).await, 1);
    }

    #[tokio::test]
    async fn backs_up_a_consistent_copy_while_writes_go_on() {
        let (dir, store) = open();
        // Big rows, so the copy takes several steps.
        let big = "INSERT INTO invitations (id, token_hash, is_admin, created_at, expires_at) \
                   VALUES (?1, randomblob(1000000), 0, 0, 0)";
        for id in 0..6 {
            store.write(move |tx| Ok::<_, Error>(tx.execute(big, [id.to_string()])?)).await.expect("insert");
        }
        let copy = dir.path().join("copy.sqlite");

        let backup = {
            let (store, copy) = (store.clone(), copy.clone());
            tokio::task::spawn_blocking(move || super::backup(store.path(), &copy))
        };
        for id in 6..26 {
            store
                .write(move |tx| Ok::<_, Error>(tx.execute(INSERT_INVITATION, [id.to_string()])?))
                .await
                .expect("insert");
        }
        backup.await.expect("task").expect("backup");

        let copy = rusqlite::Connection::open(&copy).expect("open the copy");
        let rows: i64 = copy.query_row("SELECT count(*) FROM invitations", [], |row| row.get(0)).expect("count");
        assert!((6..=26).contains(&rows), "{rows} rows");
        let check: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0)).expect("check");
        assert_eq!(check, "ok");
        let mode: String = copy.query_row("PRAGMA journal_mode", [], |row| row.get(0)).expect("mode");
        assert_eq!(mode, "delete");
        assert_eq!(count(&store).await, 26);
    }

    #[tokio::test]
    async fn a_backup_into_a_missing_directory_fails() {
        let (dir, store) = open();

        let result = super::backup(store.path(), &dir.path().join("missing/copy.sqlite"));

        assert!(matches!(result, Err(Error::Sqlite(_))));
    }

    #[tokio::test]
    async fn reopening_keeps_the_data() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("elea.sqlite");
        let store = Store::open(&path).expect("open");
        store.write(|tx| Ok::<_, Error>(tx.execute(INSERT_INVITATION, ["a"])?)).await.expect("insert");
        drop(store);

        assert_eq!(count(&Store::open(&path).expect("reopen")).await, 1);
    }
}
