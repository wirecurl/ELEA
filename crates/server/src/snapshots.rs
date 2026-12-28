//! Snapshots of the database in `<data>/snapshots/`, named `elea-<UTC time>.sqlite`; the newest [`KEEP`] are kept. One
//! made before going back to another is named `elea-<UTC time>-before-restore.sqlite` and one made before an update
//! `elea-<UTC time>-before-update.sqlite`, so that whoever wants to undo it finds the right one, also in a copy of the
//! directory.
//!
//! A snapshot is written to a hidden temporary file beside the others, `fsync`ed and renamed into place. Older
//! snapshots are deleted only once the new one is complete, and only files with exactly that name pattern.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::Offset;

use crate::space::Space;
use crate::state::AppState;
use crate::store::{self, Error, Store};

/// How many snapshots are kept.
pub const KEEP: usize = 14;

const DIR: &str = "snapshots";
const PREFIX: &str = "elea-";
const SUFFIX: &str = ".sqlite";
const TIME: &str = "%Y%m%dT%H%M%SZ";
const TEMP_PREFIX: &str = ".elea-";
const TEMP_SUFFIX: &str = ".tmp";
/// SQLite keeps it beside the temporary file while it writes there.
const TEMP_JOURNAL_SUFFIX: &str = ".tmp-journal";
/// Names have whole seconds. How often to look whether the next one began, when a snapshot has the name already.
const NEXT_SECOND: Duration = Duration::from_millis(100);

/// Why a snapshot was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// In the night, or because an admin asked for it.
    Regular,
    /// Before going back to another snapshot.
    BeforeRestore,
    /// Before a newer version of the server migrated the database.
    BeforeUpdate,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Regular, Self::BeforeRestore, Self::BeforeUpdate];

    /// What a file name has behind the time.
    fn mark(self) -> &'static str {
        match self {
            Self::Regular => "",
            Self::BeforeRestore => "-before-restore",
            Self::BeforeUpdate => "-before-update",
        }
    }
}

/// A complete snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    /// When it was started, in Unix seconds.
    pub created_at: i64,
    pub size: u64,
    pub kind: Kind,
}

/// The snapshot directory of a data directory.
#[must_use]
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

/// The snapshot directory that belongs to the database at this path.
#[must_use]
pub fn beside(database: &Path) -> PathBuf {
    database.with_file_name(DIR)
}

/// The file name of a snapshot started at `time`.
fn name(time: Timestamp, kind: Kind) -> String {
    format!("{PREFIX}{}{}{SUFFIX}", time.strftime(TIME), kind.mark())
}

/// When the snapshot with this file name was started, and why; `None` for any other name.
fn parse_name(name: &str) -> Option<(i64, Kind)> {
    let rest = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let (stamp, mark) = rest.find('-').map_or((rest, ""), |mark| rest.split_at(mark));
    let kind = Kind::ALL.into_iter().find(|kind| kind.mark() == mark)?;
    let time = Offset::UTC.to_timestamp(jiff::fmt::strtime::parse(TIME, stamp).ok()?.to_datetime().ok()?).ok()?;
    (self::name(time, kind) == name).then_some((time.as_second(), kind))
}

/// The time for the name of a snapshot started now, unless one has it already.
fn free_second(dir: &Path) -> Option<Timestamp> {
    let time = Timestamp::now();
    (!Kind::ALL.into_iter().any(|kind| dir.join(name(time, kind)).exists())).then_some(time)
}

/// Writes a snapshot of the server's database now, once any snapshot being written is done.
pub async fn make(state: &AppState) -> Result<Snapshot, crate::error::Error> {
    make_one(state, None).await
}

/// Like [`make`], before going back to the snapshot named `chosen`, which is not deleted to make room for the new one.
pub async fn make_before_restore(state: &AppState, chosen: String) -> Result<Snapshot, crate::error::Error> {
    make_one(state, Some(chosen)).await
}

async fn make_one(state: &AppState, chosen: Option<String>) -> Result<Snapshot, crate::error::Error> {
    let _one_at_a_time = state.snapshot_lock().await;
    let dir = dir(&state.config().data_dir);
    let time = loop {
        if let Some(time) = free_second(&dir) {
            break time;
        }
        tokio::time::sleep(NEXT_SECOND).await;
    };
    let (store, space) = (state.store().clone(), state.space().clone());
    let snapshot = tokio::task::spawn_blocking(move || {
        if !space.fits_snapshot() {
            return Err(crate::error::Error::InsufficientStorage);
        }
        Ok(write(&store, &dir, time, chosen.as_deref())?)
    })
    .await
    .map_err(crate::error::Error::internal)??;
    tracing::info!(name = snapshot.name, size = snapshot.size, "wrote a snapshot of the database");
    Ok(snapshot)
}

/// Writes a snapshot of `store` named after `time` into `dir`, before going back to the one named `chosen` if any, then
/// deletes all but the newest [`KEEP`] and `chosen`. Blocks.
///
/// The caller makes sure only one snapshot is written at a time.
pub fn write(store: &Store, dir: &Path, time: Timestamp, chosen: Option<&str>) -> Result<Snapshot, Error> {
    let kind = if chosen.is_some() { Kind::BeforeRestore } else { Kind::Regular };
    prepare(dir).map_err(Error::Io)?;
    let snapshot = copy(store.path(), dir, time, kind)?;
    prune(dir, chosen).map_err(Error::Io)?;
    Ok(snapshot)
}

/// Writes a snapshot of the `database` at schema `version` into `dir`, before an update migrates it. Blocks.
///
/// The caller keeps everybody from writing to the database until it is migrated. An update that does not get through is
/// tried again by every restart, so the copy of the last attempt makes way for the new one: the database is still what that
/// copy was made of. However often that happens, there is one copy, and the snapshots of the nights stay.
pub fn before_update(database: &Path, dir: &Path, space: &Space, version: usize) -> Result<(), Error> {
    prepare(dir).map_err(Error::Io)?;
    let of_last_attempt = list(dir).map_err(Error::Io)?.into_iter().take_while(|snapshot| {
        snapshot.kind == Kind::BeforeUpdate
            && store::schema_version_of(&dir.join(&snapshot.name)).is_ok_and(|copied| copied == version)
    });
    for snapshot in of_last_attempt {
        std::fs::remove_file(dir.join(snapshot.name)).map_err(Error::Io)?;
    }
    if !space.fits_snapshot() {
        return Err(Error::NoRoomForSnapshot(space.snapshot_needs()));
    }
    let time = loop {
        if let Some(time) = free_second(dir) {
            break time;
        }
        thread::sleep(NEXT_SECOND);
    };
    tracing::info!(version, "writing a snapshot of the database before updating it");
    let snapshot = copy(database, dir, time, Kind::BeforeUpdate)?;
    // It is not among the newest when the clock was set back.
    prune(dir, Some(&snapshot.name)).map_err(Error::Io)?;
    tracing::info!(name = snapshot.name, size = snapshot.size, "wrote a snapshot of the database, updating it now");
    Ok(())
}

fn prepare(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    remove_leftovers(dir)
}

fn copy(database: &Path, dir: &Path, time: Timestamp, kind: Kind) -> Result<Snapshot, Error> {
    let name = name(time, kind);
    let temp = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(dir)
        .map_err(Error::Io)?
        .into_temp_path();
    store::backup(database, &temp)?;
    let path = dir.join(&name);
    temp.persist_noclobber(&path).map_err(|error| Error::Io(error.error))?;
    File::open(dir).and_then(|dir| dir.sync_all()).map_err(Error::Io)?;
    let size = std::fs::metadata(&path).map_err(Error::Io)?.len();
    Ok(Snapshot { name, created_at: time.as_second(), size, kind })
}

/// The snapshot called `name` in `dir` and its file. Blocks.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<(Snapshot, PathBuf)>> {
    Ok(list(dir)?.into_iter().find(|snapshot| snapshot.name == name).map(|found| (found, dir.join(name))))
}

/// The snapshots in `dir`, newest first; none when the directory does not exist.
pub fn list(dir: &Path) -> io::Result<Vec<Snapshot>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut snapshots = Vec::new();
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        let Some((created_at, kind)) = parse_name(&name) else { continue };
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            snapshots.push(Snapshot { name, created_at, size: metadata.len(), kind });
        }
    }
    snapshots.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.created_at));
    Ok(snapshots)
}

fn prune(dir: &Path, kept: Option<&str>) -> io::Result<()> {
    for old in list(dir)?.iter().skip(KEEP).filter(|old| Some(old.name.as_str()) != kept) {
        std::fs::remove_file(dir.join(&old.name))?;
    }
    Ok(())
}

/// Removes the temporary files of snapshots that a crash interrupted.
fn remove_leftovers(dir: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let temporary = name.ends_with(TEMP_SUFFIX) || name.ends_with(TEMP_JOURNAL_SUFFIX);
        if name.starts_with(TEMP_PREFIX) && temporary && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::{KEEP, Kind, Snapshot, list, name, parse_name, write};
    use crate::store::{Error, Store};

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid time")
    }

    fn store(dir: &tempfile::TempDir) -> Store {
        Store::open(&dir.path().join("elea.sqlite")).expect("open the store")
    }

    #[test]
    fn names_carry_the_utc_time_and_nothing_else_parses() {
        for (kind, expected) in [
            (Kind::Regular, "elea-20251222T030000Z.sqlite"),
            (Kind::BeforeRestore, "elea-20251222T030000Z-before-restore.sqlite"),
            (Kind::BeforeUpdate, "elea-20251222T030000Z-before-update.sqlite"),
        ] {
            assert_eq!(name(at(1_766_372_400), kind), expected);
            assert_eq!(parse_name(expected), Some((1_766_372_400, kind)));
        }
        for other in [
            "elea-20251222T030000Z.sqlite-journal",
            "elea-20251222T030000.sqlite",
            "elea-20251222T030000Z-before.sqlite",
            "elea-20251222T030000Z-.sqlite",
            "elea-20251222T030000Z-before-restore-before-restore.sqlite",
            "elea-20251222T030000Z-before-restore-before-update.sqlite",
            "elea-20251322T030000Z.sqlite",
            "elea-2025122T030000Z.sqlite",
            "Elea-20251222T030000Z.sqlite",
            ".elea-abc.tmp",
            "notes.txt",
        ] {
            assert_eq!(parse_name(other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn writes_a_complete_copy_and_lists_it() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = store(&root);
        store.write(|tx| Ok::<_, Error>(tx.execute("UPDATE settings SET trash_days = 7", [])?)).await.expect("change");
        let dir = root.path().join("snapshots");

        let snapshot = write(&store, &dir, at(1_766_372_400), None).expect("snapshot");

        assert_eq!(snapshot.name, "elea-20251222T030000Z.sqlite");
        assert_eq!(list(&dir).expect("list"), std::slice::from_ref(&snapshot));
        let copy = rusqlite::Connection::open(dir.join(&snapshot.name)).expect("open the copy");
        let days: i64 = copy.query_row("SELECT trash_days FROM settings", [], |row| row.get(0)).expect("query");
        assert_eq!(days, 7);
        assert_eq!(std::fs::metadata(dir.join(&snapshot.name)).expect("metadata").len(), snapshot.size);
    }

    #[test]
    fn keeps_the_newest_fourteen_and_leaves_other_files_alone() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = store(&root);
        let dir = root.path().join("snapshots");
        std::fs::create_dir(&dir).expect("directory");
        std::fs::write(dir.join("notes.txt"), "mine").expect("a file of the admin's");
        std::fs::write(dir.join(".elea-crashed.tmp"), "half a snapshot").expect("a leftover");
        std::fs::write(dir.join(".elea-crashed.tmp-journal"), "its journal").expect("a leftover");

        let written: Vec<Snapshot> =
            (0..16).map(|day| write(&store, &dir, at(1_766_372_400 + day * 86_400), None).expect("snapshot")).collect();

        let kept = list(&dir).expect("list");
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept, written.iter().rev().take(KEEP).cloned().collect::<Vec<_>>());
        assert!(dir.join("notes.txt").exists());
        assert!(!dir.join(".elea-crashed.tmp").exists());
        let files = std::fs::read_dir(&dir).expect("read").count();
        assert_eq!(files, KEEP + 1, "no temporary file is left");
    }

    #[test]
    fn one_made_before_going_back_says_so_and_spares_the_one_gone_back_to() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = store(&root);
        let dir = root.path().join("snapshots");
        let day = |day: i64| at(1_766_372_400 + day * 86_400);
        let chosen = write(&store, &dir, day(0), None).expect("snapshot");
        for later in 1..14 {
            write(&store, &dir, day(later), None).expect("snapshot");
        }

        let before = write(&store, &dir, day(14), Some(&chosen.name)).expect("snapshot");

        let kept = list(&dir).expect("list");
        assert_eq!((kept.len(), kept.first(), kept.last()), (KEEP + 1, Some(&before), Some(&chosen)));
        assert_eq!((before.kind, chosen.kind), (Kind::BeforeRestore, Kind::Regular));
        assert_eq!(before.name, "elea-20260105T030000Z-before-restore.sqlite");
    }

    #[test]
    fn fewer_than_fourteen_are_all_kept() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = store(&root);
        let dir = root.path().join("snapshots");

        for day in 0..3 {
            write(&store, &dir, at(1_766_372_400 + day * 86_400), None).expect("snapshot");
        }

        assert_eq!(list(&dir).expect("list").len(), 3);
    }

    #[test]
    fn a_missing_directory_lists_nothing_and_is_created_for_a_snapshot() {
        let root = tempfile::tempdir().expect("temporary directory");
        let dir = root.path().join("snapshots");

        assert_eq!(list(&dir).expect("list"), []);
        write(&store(&root), &dir, at(0), None).expect("snapshot");
        assert_eq!(list(&dir).expect("list").len(), 1);
    }

    #[test]
    fn reports_a_directory_it_cannot_create_or_read() {
        let root = tempfile::tempdir().expect("temporary directory");
        let dir = root.path().join("snapshots");
        std::fs::write(&dir, "a file in the way").expect("file");

        assert!(matches!(write(&store(&root), &dir, at(0), None), Err(Error::Io(_))));
        assert!(list(&dir).is_err());
    }

    #[test]
    fn never_replaces_a_snapshot_of_the_same_second() {
        let root = tempfile::tempdir().expect("temporary directory");
        let store = store(&root);
        let dir = root.path().join("snapshots");
        let first = write(&store, &dir, at(0), None).expect("snapshot");

        let second = write(&store, &dir, at(0), None);

        assert!(matches!(second, Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::AlreadyExists));
        assert_eq!(list(&dir).expect("list"), [first]);
        assert_eq!(std::fs::read_dir(&dir).expect("read").count(), 1, "no temporary file is left");
    }
}
