//! Whether a directory is the one a library's originals are in.
//!
//! A share that is not mounted leaves an empty directory behind, and a wrong one holds somebody else's files. So the
//! directory has a file with the number of the library, which the database has too, in SQLite's `application_id`. Every
//! snapshot has it with the database. Only a library whose originals are in a directory of their own has one.

use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use rusqlite::Connection;
use uuid::Uuid;

use super::files;
use super::reach::{Pace, Reach};
use crate::config::DATABASE_FILE;
use crate::space::Disk;
use crate::storage::{Sha256, Storage};
use crate::{db, snapshots, store};

/// The file with the number of the library.
pub const MARKER: &str = "elea-library.id";
/// What it is called until the database has the number as well.
const PENDING: &str = "elea-library.id.new";
const EXPLANATION: &str = "This directory holds the originals of an Elea library. By the number above the server knows \
                           it, so without this file it does not start.\n";
const MOVED: &str = "The originals of this library are in the directory of ELEA_ORIGINALS_DIR. This file keeps a server \
                     that does not know the setting from working without them. Delete it only to move them back here.\n";
/// How many files are looked at at once. A share answers each request on its own, so one after the other takes long.
const LOOKS: NonZeroUsize = NonZeroUsize::new(16).unwrap();

/// The number of a library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LibraryId(NonZeroU32);

impl LibraryId {
    fn new() -> io::Result<Self> {
        loop {
            if let Some(id) = NonZeroU32::new(getrandom::u32().map_err(io::Error::other)?) {
                return Ok(Self(id));
            }
        }
    }

    /// The number the database of `conn` has.
    pub fn of(conn: &Connection) -> rusqlite::Result<Option<Self>> {
        let id: i32 = conn.query_row("PRAGMA application_id", [], |row| row.get(0))?;
        Ok(NonZeroU32::new(id.cast_unsigned()).map(Self))
    }

    /// Gives the database of `conn` this number, or none.
    pub fn set(id: Option<Self>, conn: &Connection) -> rusqlite::Result<()> {
        conn.pragma_update(None, "application_id", id.map_or(0, |id| id.0.get().cast_signed()))
    }

    /// The number in the directory of originals at `dir`. Blocks.
    pub fn in_dir(dir: &Path) -> io::Result<Option<Self>> {
        Self::in_file(&dir.join(MARKER))
    }

    fn in_file(path: &Path) -> io::Result<Option<Self>> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        text.lines().next().unwrap_or_default().parse().map(Some)
    }

    /// Gets the marker of the directory at `dir` ready, which has none yet. Blocks.
    fn announce(self, dir: &Path) -> io::Result<()> {
        let mut file = File::create(dir.join(PENDING))?;
        write!(file, "{self}\n\n{EXPLANATION}")?;
        file.sync_all()?;
        files::sync_dir(dir)
    }

    /// Fails unless `dir` has this number. Blocks.
    pub fn check(self, dir: &Path) -> io::Result<()> {
        match Self::in_dir(dir)? {
            Some(found) if found == self => Ok(()),
            Some(_) => Err(io::Error::other(format!("{MARKER} names another library"))),
            None => Err(io::Error::new(io::ErrorKind::NotFound, format!("{MARKER} is missing"))),
        }
    }
}

impl fmt::Display for LibraryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}", self.0)
    }
}

impl FromStr for LibraryId {
    type Err = io::Error;

    fn from_str(text: &str) -> io::Result<Self> {
        let digits = text.len() == 8 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        let id = digits.then(|| u32::from_str_radix(text, 16).ok()).flatten().and_then(NonZeroU32::new);
        id.map(Self).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, format!("{MARKER} does not begin with the number of a library"))
        })
    }
}

/// Why the server does not work with a directory of originals. Nothing was changed.
#[derive(Debug)]
pub enum Refused {
    /// The originals are in a directory of their own, and it is not known which.
    NotSet { data_dir: PathBuf },
    /// The directory has no number, or cannot be read.
    NotThere { dir: PathBuf, error: io::Error },
    /// The directory belongs to another library.
    Another { dir: PathBuf },
    /// The directory holds originals, but there is no database that knows them.
    NoDatabase { dir: PathBuf, snapshot: Option<PathBuf> },
    /// Files of the library are missing in the directory and still where they were before.
    NotCopied { from: PathBuf, dir: PathBuf, files: Vec<PathBuf> },
    /// The database cannot be read, or another file.
    Failed(store::Error),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSet { data_dir } => write!(
                f,
                "the originals of this library are in a directory of their own, but ELEA_ORIGINALS_DIR is not set. Set \
                 it again; or to move them back to {}, copy everything from there, with {MARKER}",
                data_dir.display()
            ),
            Self::NotThere { dir, error } => write!(
                f,
                "{} is not the directory with the originals of this library: {error}. Is the network share mounted? \
                 Nothing was changed",
                dir.display()
            ),
            Self::Another { dir } => {
                write!(f, "{} holds the originals of another library. Nothing was changed", dir.display())
            }
            Self::NoDatabase { dir, snapshot } => {
                write!(f, "{} holds originals, but the database that knows them is missing. ", dir.display())?;
                match snapshot {
                    Some(snapshot) => write!(f, "Bring it back with: elea-server restore {}", snapshot.display()),
                    None => f.write_str(
                        "Bring it back with elea-server restore and a snapshot from a backup, or choose an empty \
                         directory for a new library",
                    ),
                }
            }
            Self::NotCopied { from, dir, files } => write!(
                f,
                "{} files of this library are in {} but missing or incomplete in {}, such as {}. Copy the directories \
                 originals, uploads, imports and guests there and start again; the server moves nothing by itself",
                files.len(),
                from.display(),
                dir.display(),
                files.first().map_or_else(|| Path::new("").display(), |file| file.display())
            ),
            Self::Failed(error) => write!(f, "cannot tell whether the originals belong to the database: {error}"),
        }
    }
}

impl std::error::Error for Refused {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotThere { error, .. } => Some(error),
            Self::Failed(error) => Some(error),
            _ => None,
        }
    }
}

impl From<store::Error> for Refused {
    fn from(error: store::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<rusqlite::Error> for Refused {
    fn from(error: rusqlite::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Failed(store::Error::Io(error))
    }
}

/// What the database says about the originals.
#[derive(Debug, Default)]
struct Known {
    id: Option<LibraryId>,
    /// It has accounts or originals.
    used: bool,
    /// Where each original lies below the directory, and its size.
    originals: Vec<(PathBuf, u64)>,
    /// The same of the files guests sent.
    guests: Vec<(PathBuf, u64)>,
}

impl Known {
    fn read(database: &Path) -> Result<Self, Refused> {
        if !database.try_exists()? {
            return Ok(Self::default());
        }
        let conn = Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut known = Self { id: LibraryId::of(&conn)?, ..Self::default() };
        let has = |table: &str| conn.table_exists(None, table);
        // A database that never got through its first migration has no tables yet, and an older one lacks some.
        if !has("users")? || !has("blobs")? {
            return Ok(known);
        }
        let relative = Storage::at(Path::new(""));
        known.originals = conn
            .prepare("SELECT sha256, size FROM blobs")?
            .query_map([], |row| {
                let sha256: Sha256 = db::assets::sha256(row, 0)?;
                Ok((relative.original_path(sha256), db::unsigned(1, row.get(1)?)?))
            })?
            .collect::<Result<_, _>>()?;
        if has("guest_files")? {
            known.guests = conn
                .prepare("SELECT id, length FROM guest_files WHERE state NOT IN ('arriving', 'taken', 'deleted')")?
                .query_map([], |row| {
                    let id: Uuid = db::uuid(row, 0)?;
                    Ok((relative.guest_path(id), db::unsigned(1, row.get(1)?)?))
                })?
                .collect::<Result<_, _>>()?;
        }
        known.used = !known.originals.is_empty()
            || conn.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get(0))?;
        Ok(known)
    }
}

/// Checks before the database in `data_dir` is opened that the originals are in the directory the settings name, which
/// is `own` when they have one of their own, and returns the number of that. A new library, or one that moved there,
/// gets one. Whatever does not fit is refused, and nothing is changed then. Blocks.
///
/// The caller holds the lock of the data directory.
pub fn admit(data_dir: &Path, own: Option<&Path>) -> Result<Option<LibraryId>, Refused> {
    let Some(dir) = own else {
        beside(data_dir, &data_dir.join(DATABASE_FILE))?;
        return Ok(None);
    };
    let known = Known::read(&data_dir.join(DATABASE_FILE))?;
    let id = match (known.id, marker(dir)?) {
        (Some(id), Some(found)) if id == found => {
            check_returned(data_dir, dir, &known)?;
            id
        }
        // The last start got this far.
        (Some(id), None) if LibraryId::in_file(&dir.join(PENDING))? == Some(id) => {
            confirm(dir)?;
            id
        }
        (Some(_), None) => return Err(not_marked(dir)),
        (None, found) if !known.used && (found.is_some() || holds_originals(dir)?) => {
            return Err(Refused::NoDatabase { dir: dir.to_owned(), snapshot: newest_snapshot(dir)? });
        }
        (_, Some(_)) => return Err(Refused::Another { dir: dir.to_owned() }),
        (None, None) => {
            if known.used {
                check_moved(data_dir, dir, &known)?;
            }
            let id = LibraryId::new()?;
            id.announce(dir)?;
            LibraryId::set(Some(id), &Connection::open(data_dir.join(DATABASE_FILE))?)?;
            confirm(dir)?;
            tracing::info!(dir = %dir.display(), "the originals of this library are in a directory of their own");
            id
        }
    };
    leave_notice(data_dir)?;
    Ok(Some(id))
}

/// Makes sure that the directory of originals at `dir` has a number, `id` if there is one already. Blocks.
pub fn mark(dir: &Path, id: Option<LibraryId>) -> io::Result<LibraryId> {
    let id = id.map_or_else(LibraryId::new, Ok)?;
    match id.check(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            id.announce(dir)?;
            confirm(dir)?;
        }
        checked => checked?,
    }
    Ok(id)
}

/// Makes the marker that was got ready the one of the directory.
fn confirm(dir: &Path) -> io::Result<()> {
    let pending = dir.join(PENDING);
    files::put_new(&pending, &dir.join(MARKER))?;
    match std::fs::remove_file(pending) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    files::sync_dir(dir)
}

/// Watches the directory at `dir`, which has the number `id` now. Blocks.
pub fn watch(dir: &Path, id: LibraryId, pace: Pace) -> io::Result<Reach> {
    let dir = dir.to_owned();
    let look = move || id.check(&dir).and_then(|()| Disk::of(&dir));
    Reach::watch(look()?, look, pace)
}

/// Checks the same for a command that only reads, beside a running server or before the first start with the setting.
/// Blocks.
pub fn check(data_dir: &Path, own: Option<&Path>) -> Result<(), Refused> {
    let database = data_dir.join(DATABASE_FILE);
    let Some(dir) = own else { return beside(data_dir, &database) };
    let known = if database.try_exists()? {
        LibraryId::of(&Connection::open_with_flags(&database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?)?
    } else {
        None
    };
    match (known, marker(dir)?) {
        (Some(id), Some(found)) if id == found => Ok(()),
        (_, Some(_)) => Err(Refused::Another { dir: dir.to_owned() }),
        (Some(_), None) => Err(not_marked(dir)),
        (None, None) => Ok(()),
    }
}

/// Checks that the originals are beside the database.
fn beside(data_dir: &Path, database: &Path) -> Result<(), Refused> {
    if !database.try_exists()? {
        return Ok(());
    }
    let conn = Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    match LibraryId::of(&conn)? {
        // They were moved back.
        Some(id) if id.check(data_dir).is_ok() => Ok(()),
        Some(_) => Err(Refused::NotSet { data_dir: data_dir.to_owned() }),
        None => Ok(()),
    }
}

fn marker(dir: &Path) -> Result<Option<LibraryId>, Refused> {
    // Of a directory that is not there no file would be missing.
    let read = std::fs::read_dir(dir).and_then(|_| LibraryId::in_dir(dir));
    read.map_err(|error| Refused::NotThere { dir: dir.to_owned(), error })
}

fn not_marked(dir: &Path) -> Refused {
    let error = io::Error::new(io::ErrorKind::NotFound, format!("{MARKER} is missing"));
    Refused::NotThere { dir: dir.to_owned(), error }
}

/// Before the first start with a directory of its own: everything the library has must be there.
fn check_moved(data_dir: &Path, dir: &Path, known: &Known) -> Result<(), Refused> {
    tracing::info!(dir = %dir.display(), "checking that the originals were copied");
    let mut before = Vec::new();
    let old = Storage::at(Path::new(""));
    for part in std::iter::once(old.originals_dir()).chain(old.kept_dirs()) {
        walk(&data_dir.join(part), part, &mut before)?;
    }
    refuse_missing(data_dir, dir, &before.iter().collect::<Vec<_>>())?;
    let missing = missing(dir, &known.originals.iter().collect::<Vec<_>>())?;
    if missing.len() < known.originals.len() {
        for (file, _) in &missing {
            tracing::warn!(file = %file.display(), "an original is missing, as it was before the move");
        }
        return Ok(());
    }
    // None of its originals is there. That is right for a library without any, in a directory nobody uses.
    if holds_originals(dir)? {
        return Err(Refused::Another { dir: dir.to_owned() });
    }
    if known.originals.is_empty() { Ok(()) } else { Err(not_copied(data_dir, dir, &missing)) }
}

/// A server that did not know the setting may have worked in between and stored new files beside the database.
fn check_returned(data_dir: &Path, dir: &Path, known: &Known) -> Result<(), Refused> {
    let mut before = Vec::new();
    for file in known.originals.iter().chain(&known.guests) {
        if has(data_dir, file)? {
            before.push(file);
        }
    }
    if before.is_empty() {
        return Ok(());
    }
    tracing::info!(
        files = before.len(),
        dir = %data_dir.display(),
        "files of the library are still where they were before it moved, and can be deleted there"
    );
    refuse_missing(data_dir, dir, &before)
}

fn refuse_missing(from: &Path, dir: &Path, files: &[&(PathBuf, u64)]) -> Result<(), Refused> {
    let missing = missing(dir, files)?;
    if missing.is_empty() { Ok(()) } else { Err(not_copied(from, dir, &missing)) }
}

fn not_copied(from: &Path, dir: &Path, files: &[&(PathBuf, u64)]) -> Refused {
    Refused::NotCopied {
        from: from.to_owned(),
        dir: dir.to_owned(),
        files: files.iter().map(|(file, _)| file.clone()).collect(),
    }
}

/// Those of `files` that are not below `dir` in their full size.
fn missing<'a>(dir: &Path, files: &[&'a (PathBuf, u64)]) -> io::Result<Vec<&'a (PathBuf, u64)>> {
    let share = files.len().div_ceil(LOOKS.get()).max(1);
    std::thread::scope(|scope| {
        let looks: Vec<_> = files
            .chunks(share)
            .map(|files| {
                scope.spawn(move || {
                    let mut missing = Vec::new();
                    for file in files {
                        if !has(dir, file)? {
                            missing.push(*file);
                        }
                    }
                    Ok::<_, io::Error>(missing)
                })
            })
            .collect();
        let mut missing = Vec::new();
        for look in looks {
            missing.extend(look.join().map_err(|_| io::Error::other("looking for a file panicked"))??);
        }
        Ok(missing)
    })
}

fn has(dir: &Path, (file, size): &(PathBuf, u64)) -> io::Result<bool> {
    match std::fs::metadata(dir.join(file)) {
        Ok(found) => Ok(found.is_file() && found.len() == *size),
        // The notice stands where the directory was.
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(false),
        Err(error) => Err(error),
    }
}

/// Adds the files in `dir`, which are called `name` below the directory they are looked for in.
fn walk(dir: &Path, name: &Path, found: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        if files::is_foreign(&entry.file_name()) {
            continue;
        }
        let name = name.join(entry.file_name());
        let metadata = entry.metadata()?;
        if metadata.is_dir() {
            walk(&entry.path(), &name, found)?;
        } else {
            found.push((name, metadata.len()));
        }
    }
    Ok(())
}

/// Whether there is any original below `dir`.
fn holds_originals(dir: &Path) -> io::Result<bool> {
    let mut found = Vec::new();
    let originals = Storage::at(dir).originals_dir().to_owned();
    let entries = match std::fs::read_dir(&originals) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    // The first directory that holds one is enough.
    for entry in entries {
        let entry = entry?;
        if !files::is_foreign(&entry.file_name()) {
            walk(&entry.path(), Path::new(""), &mut found)?;
            if !found.is_empty() || !entry.file_type()?.is_dir() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn newest_snapshot(dir: &Path) -> io::Result<Option<PathBuf>> {
    let dir = snapshots::dir(dir);
    Ok(snapshots::list(&dir)?.first().map(|newest| dir.join(&newest.name)))
}

/// Puts a file where the originals were, once nothing is left there. A server from before the setting would find none
/// of them, ask the phones for every photo again and store them beside the database; so it does not start.
fn leave_notice(data_dir: &Path) -> io::Result<()> {
    let before = Storage::at(data_dir).originals_dir().to_owned();
    match std::fs::remove_dir(&before) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Ok(()),
        _ => {}
    }
    let mut notice = File::create_new(before)?;
    notice.write_all(MOVED.as_bytes())?;
    notice.sync_all()
}

#[cfg(test)]
mod tests;
