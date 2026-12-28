//! Snapshots of the database in `<data>/snapshots/`, named `elea-<UTC time>.sqlite`; the newest [`KEEP`] are kept. One
//! made before going back to another is named `elea-<UTC time>-before-restore.sqlite`, so that whoever wants to undo it
//! finds the right one, also in a copy of the directory.
//!
//! A snapshot is written to a hidden temporary file beside the others, `fsync`ed and renamed into place. Older
//! snapshots are deleted only once the new one is complete, and only files with exactly that name pattern.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::Offset;

use crate::state::AppState;
use crate::store::{Error, Store};

/// How many snapshots are kept.
pub const KEEP: usize = 14;

const DIR: &str = "snapshots";
const PREFIX: &str = "elea-";
const SUFFIX: &str = ".sqlite";
const BEFORE_RESTORE: &str = "-before-restore";
const TIME: &str = "%Y%m%dT%H%M%SZ";
const TEMP_PREFIX: &str = ".elea-";
const TEMP_SUFFIX: &str = ".tmp";
/// SQLite keeps it beside the temporary file while it writes there.
const TEMP_JOURNAL_SUFFIX: &str = ".tmp-journal";

/// A complete snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub name: String,
    /// When it was started, in Unix seconds.
    pub created_at: i64,
    pub size: u64,
    /// Whether it was made before going back to another snapshot.
    pub before_restore: bool,
}

/// The snapshot directory of a data directory.
#[must_use]
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

/// The file name of a snapshot started at `time`.
fn name(time: Timestamp, before_restore: bool) -> String {
    let kind = if before_restore { BEFORE_RESTORE } else { "" };
    format!("{PREFIX}{}{kind}{SUFFIX}", time.strftime(TIME))
}

/// When the snapshot with this file name was started, and whether that was before going back to another; `None` for any
/// other name.
fn parse_name(name: &str) -> Option<(i64, bool)> {
    let rest = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let (stamp, before_restore) = rest.strip_suffix(BEFORE_RESTORE).map_or((rest, false), |stamp| (stamp, true));
    let time = Offset::UTC.to_timestamp(jiff::fmt::strtime::parse(TIME, stamp).ok()?.to_datetime().ok()?).ok()?;
    (self::name(time, before_restore) == name).then_some((time.as_second(), before_restore))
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
    // Names have whole seconds; a second snapshot within one waits for the next.
    let time = loop {
        let time = Timestamp::from_second(Timestamp::now().as_second()).map_err(crate::error::Error::internal)?;
        if ![false, true].iter().any(|before_restore| dir.join(name(time, *before_restore)).exists()) {
            break time;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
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
    std::fs::create_dir_all(dir).map_err(Error::Io)?;
    remove_leftovers(dir).map_err(Error::Io)?;
    let name = name(time, chosen.is_some());
    let temp = tempfile::Builder::new()
        .prefix(TEMP_PREFIX)
        .suffix(TEMP_SUFFIX)
        .tempfile_in(dir)
        .map_err(Error::Io)?
        .into_temp_path();
    store.backup_to(&temp)?;
    let path = dir.join(&name);
    temp.persist_noclobber(&path).map_err(|error| Error::Io(error.error))?;
    File::open(dir).and_then(|dir| dir.sync_all()).map_err(Error::Io)?;
    let size = std::fs::metadata(&path).map_err(Error::Io)?.len();
    prune(dir, chosen).map_err(Error::Io)?;
    Ok(Snapshot { name, created_at: time.as_second(), size, before_restore: chosen.is_some() })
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
        let Some((created_at, before_restore)) = parse_name(&name) else { continue };
        let metadata = entry.metadata()?;
        if metadata.is_file() {
            snapshots.push(Snapshot { name, created_at, size: metadata.len(), before_restore });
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

    use super::{KEEP, Snapshot, list, name, parse_name, write};
    use crate::store::{Error, Store};

    fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).expect("a valid time")
    }

    fn store(dir: &tempfile::TempDir) -> Store {
        Store::open(&dir.path().join("elea.sqlite")).expect("open the store")
    }

    #[test]
    fn names_carry_the_utc_time_and_nothing_else_parses() {
        for (before_restore, expected) in
            [(false, "elea-20251222T030000Z.sqlite"), (true, "elea-20251222T030000Z-before-restore.sqlite")]
        {
            assert_eq!(name(at(1_766_372_400), before_restore), expected);
            assert_eq!(parse_name(expected), Some((1_766_372_400, before_restore)));
        }
        for other in [
            "elea-20251222T030000Z.sqlite-journal",
            "elea-20251222T030000.sqlite",
            "elea-20251222T030000Z-before.sqlite",
            "elea-20251222T030000Z-before-restore-before-restore.sqlite",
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
        assert!(before.before_restore && !chosen.before_restore);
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
