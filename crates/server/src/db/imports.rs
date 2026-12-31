//! Imports of Google Takeouts, folders and archives: what they read, what was found and what became of it.

use elea_protocol::{
    Import, ImportFile, ImportFiles, ImportOptions, ImportPreview, ImportProgress, ImportState, LibraryKind,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::{time, unsigned, uuid};
use crate::error::Error;
use crate::imports::folders::export_of;

/// What becomes of an import nobody touches: it goes after this long, and its uploaded files with it.
pub const LIFETIME: i64 = 14 * DAY;
/// How long a finished import keeps its report and can be undone.
pub const KEPT: i64 = 90 * DAY;
const DAY: i64 = 24 * 60 * 60;

/// What an import reads a file as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    Archive,
    /// A single file.
    File,
    /// The picked folder on the server, with everything in it but the archives.
    Folder,
}

impl FileKind {
    fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::File => "file",
            Self::Folder => "folder",
        }
    }
}

/// A file to upload for an import.
#[derive(Debug)]
pub struct NewFile<'a> {
    pub id: Uuid,
    pub kind: FileKind,
    pub name: &'a str,
    pub length: u64,
    pub modified_at: Option<i64>,
}

/// An archive in the picked folder on the server.
#[derive(Debug)]
pub struct FoundArchive {
    pub name: String,
    pub size: u64,
    pub modified_at: Option<i64>,
}

/// A file to look through.
#[derive(Debug)]
pub struct Source {
    pub id: Uuid,
    pub kind: FileKind,
    pub name: String,
    pub modified_at: Option<i64>,
}

/// A value stored the way the API writes it.
pub(super) fn parsed<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(row.get(index)?))
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}

pub(super) fn size(value: u64) -> rusqlite::Result<i64> {
    i64::try_from(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

pub(super) fn library_name(library: LibraryKind) -> &'static str {
    match library {
        LibraryKind::Personal => "personal",
        LibraryKind::Shared => "shared",
    }
}

/// Whether nothing happens to an import in this state before the user does something, so that it expires.
fn waits_for_user(state: ImportState) -> bool {
    matches!(state, ImportState::Collecting | ImportState::Ready | ImportState::Paused | ImportState::Failed)
}

fn check_none_open(conn: &Connection, user: Uuid) -> Result<(), Error> {
    if open(conn, user)?.is_some() {
        return Err(Error::conflict("import_open", "another import of the user is not over yet"));
    }
    Ok(())
}

/// Creates an import for `user`, who has at most one open. One of a `folder` on the server has all its files and is
/// looked through at once.
pub fn create(conn: &Connection, user: Uuid, id: Uuid, folder: Option<&str>, now: i64) -> Result<(), Error> {
    check_none_open(conn, user)?;
    conn.execute(
        "INSERT INTO imports (id, user_id, folder, state, created_at, changed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        (id.to_string(), user.to_string(), folder, if folder.is_some() { "scanning" } else { "collecting" }, now),
    )?;
    if folder.is_some() {
        add_on_server(conn, id, FileKind::Folder, "", 0, None, now)?;
    }
    Ok(())
}

/// Creates an import of `folder` for `user` that starts by itself and brings only what is new, without albums.
pub fn create_automatic(
    conn: &Connection,
    user: Uuid,
    id: Uuid,
    folder: &str,
    library: Option<LibraryKind>,
    now: i64,
) -> Result<(), Error> {
    create(conn, user, id, Some(folder), now)?;
    conn.execute(
        "UPDATE imports SET automatic = 1, albums = 0, library = ?2 WHERE id = ?1",
        (id.to_string(), library.map(library_name)),
    )?;
    Ok(())
}

/// Whether the server started it by itself.
pub fn is_automatic(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.query_row("SELECT automatic FROM imports WHERE id = ?1", [id.to_string()], |row| row.get(0))
}

/// The user's import that is not over yet.
pub fn open(conn: &Connection, user: Uuid) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row(
        "SELECT id FROM imports WHERE user_id = ?1 AND state NOT IN ('done', 'cancelled', 'undone')",
        [user.to_string()],
        |row| uuid(row, 0),
    )
    .optional()
}

/// Whether the import paused or failed over a problem rather than being paused by its user.
pub fn has_problem(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT state IN ('paused', 'failed') AND problem IS NOT NULL FROM imports WHERE id = ?1",
        [id.to_string()],
        |row| row.get(0),
    )
}

/// Forgets a finished import that neither brought nor failed at anything.
pub fn forget_empty(conn: &Connection, id: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM imports WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM import_entries \
           WHERE import_id = ?1 AND outcome IN ('created', 'extended', 'failed'))",
        [id.to_string()],
    )?;
    Ok(())
}

/// Adds something on the server, unless it was added before.
fn add_on_server(
    conn: &Connection,
    import: Uuid,
    kind: FileKind,
    name: &str,
    length: u64,
    modified_at: Option<i64>,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO import_files (id, import_id, kind, name, length, received, modified_at, state, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 'complete', ?7) ON CONFLICT (import_id, name) DO NOTHING",
        (Uuid::now_v7().to_string(), import.to_string(), kind.name(), name, size(length)?, modified_at, now),
    )?;
    Ok(())
}

/// The folder on the server the import reads, if it does.
pub fn folder(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT folder FROM imports WHERE id = ?1", [id.to_string()], |row| row.get(0))
}

/// Refuses with `import_not_found` unless the import is `user`'s, else returns its state.
pub fn state_of(conn: &Connection, user: Uuid, id: Uuid) -> Result<ImportState, Error> {
    conn.query_row(
        "SELECT state FROM imports WHERE id = ?1 AND user_id = ?2",
        (id.to_string(), user.to_string()),
        |row| parsed(row, 0),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("import_not_found"))
}

/// Whether the user started it, so that it may have brought something.
pub fn started(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.query_row("SELECT started_at IS NOT NULL FROM imports WHERE id = ?1", [id.to_string()], |row| row.get(0))
}

/// Opens the import for more files; what was found so far is no longer all.
pub fn collect(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE imports SET state = 'collecting', problem = NULL, preview = NULL, changed_at = ?2 WHERE id = ?1",
        (id.to_string(), now),
    )?;
    Ok(())
}

/// Whether the import is there and in this state.
pub fn is(conn: &Connection, id: Uuid, state: ImportState) -> rusqlite::Result<bool> {
    Ok(current(conn, id)?.is_some_and(|(_, current)| current == state))
}

/// Whose the import is and its state; `None` once it is gone.
pub fn current(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<(Uuid, ImportState)>> {
    conn.prepare("SELECT user_id, state FROM imports WHERE id = ?1")?
        .query_row([id.to_string()], |row| Ok((uuid(row, 0)?, parsed(row, 1)?)))
        .optional()
}

/// Has the import looked through, once it has files and all of them arrived.
pub fn scan(conn: &Connection, id: Uuid, now: i64) -> Result<(), Error> {
    let ready: bool = conn.query_row(
        "SELECT count(*) > 0 AND coalesce(sum(state = 'arriving'), 0) = 0 FROM import_files WHERE import_id = ?1",
        [id.to_string()],
        |row| row.get(0),
    )?;
    if !ready {
        return Err(Error::conflict("import_files_missing", "the import has no files, or some are still arriving"));
    }
    conn.execute(
        "UPDATE imports SET state = 'scanning', problem = NULL, preview = NULL, changed_at = ?2 WHERE id = ?1",
        (id.to_string(), now),
    )?;
    Ok(())
}

/// Up to `limit` single files that were not looked through yet, or the folder, or one archive once there are none.
pub fn unscanned(conn: &Connection, import: Uuid, limit: u32) -> rusqlite::Result<Vec<Source>> {
    let mut statement = conn.prepare(
        "SELECT id, kind, name, modified_at FROM import_files WHERE import_id = ?1 AND state = 'complete' \
         ORDER BY kind = 'archive', id LIMIT ?2",
    )?;
    let mut sources = statement
        .query_map((import.to_string(), limit), |row| {
            let kind = match row.get_ref(1)?.as_str()? {
                "archive" => FileKind::Archive,
                "folder" => FileKind::Folder,
                _ => FileKind::File,
            };
            Ok(Source { id: uuid(row, 0)?, kind, name: row.get(2)?, modified_at: row.get(3)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let singles = sources.iter().take_while(|source| source.kind == FileKind::File).count();
    sources.truncate(singles.max(1));
    Ok(sources)
}

/// Marks files as looked through, each with what kept it from being read to its end, and adds the archives that were
/// found on the server.
pub fn record_scanned(
    conn: &Connection,
    import: Uuid,
    files: &[(Uuid, Option<&'static str>)],
    archives: &[FoundArchive],
    now: i64,
) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("UPDATE import_files SET state = 'scanned', problem = ?2 WHERE id = ?1")?;
    for (file, problem) in files {
        statement.execute((file.to_string(), problem))?;
    }
    for archive in archives {
        let FoundArchive { name, size, modified_at } = archive;
        add_on_server(conn, import, FileKind::Archive, name, *size, *modified_at, now)?;
    }
    touch(conn, import, now)
}

/// The names of all archives, and of those that cannot be read to their end.
pub fn archives(conn: &Connection, import: Uuid) -> rusqlite::Result<(Vec<String>, Vec<String>)> {
    let mut statement = conn.prepare(
        "SELECT name, problem IS NOT NULL FROM import_files WHERE import_id = ?1 AND kind = 'archive' ORDER BY name",
    )?;
    let (mut names, mut broken) = (Vec::new(), Vec::new());
    let mut rows = statement.query([import.to_string()])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        if row.get(1)? {
            broken.push(name.clone());
        }
        names.push(name);
    }
    Ok((names, broken))
}

/// The archives, with their names, that earlier imports of `user` read and that are parts of the same Takeout as those of `import`; the
/// names tell. None when these are parts of several, whose files may have the same names, or an import was taken back.
pub fn earlier_parts(conn: &Connection, import: Uuid, user: Uuid) -> rusqlite::Result<(Vec<Uuid>, Vec<String>)> {
    let (names, _) = archives(conn, import)?;
    let mut exports = names.iter().filter_map(|name| export_of(name));
    let Some(export) = exports.next().filter(|&export| exports.all(|other| other == export)) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut statement = conn.prepare(
        "SELECT f.id, f.name FROM import_files f JOIN imports i ON i.id = f.import_id \
         WHERE i.user_id = ?1 AND i.id <> ?2 AND i.state IN ('done', 'cancelled') AND f.kind = 'archive' ORDER BY f.id",
    )?;
    let parts = statement
        .query_map((user.to_string(), import.to_string()), |row| Ok((uuid(row, 0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(parts.into_iter().filter(|(_, name)| export_of(name) == Some(export)).unzip())
}

/// Shows the user what was found, unless they stopped the import meanwhile.
pub fn preview(conn: &Connection, id: Uuid, preview: &ImportPreview, now: i64) -> Result<(), Error> {
    conn.execute(
        "UPDATE imports SET state = 'ready', preview = ?2, changed_at = ?3 WHERE id = ?1 AND state = 'scanning'",
        (id.to_string(), serde_json::to_string(preview).map_err(Error::internal)?, now),
    )?;
    Ok(())
}

/// Ends the work on the import with an error code; the user may have it tried again. One that was being taken back is
/// over as before.
pub fn fail(conn: &Connection, id: Uuid, problem: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE imports SET state = iif(state = 'undoing', 'cancelled', 'failed'), problem = ?2, changed_at = ?3 \
         WHERE id = ?1 AND state IN ('scanning', 'running', 'undoing')",
        (id.to_string(), problem, now),
    )?;
    Ok(())
}

/// Starts bringing in what the preview showed.
pub fn start(conn: &Connection, id: Uuid, options: ImportOptions, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE imports SET state = 'running', albums = ?2, archived = ?3, others = ?4, library = ?5, \
           started_at = ?6, changed_at = ?6 WHERE id = ?1",
        (id.to_string(), options.albums, options.archived, options.others, options.library.map(library_name), now),
    )?;
    Ok(())
}

pub fn options(conn: &Connection, id: Uuid) -> rusqlite::Result<ImportOptions> {
    conn.query_row("SELECT albums, archived, others, library FROM imports WHERE id = ?1", [id.to_string()], |row| {
        options_of(row, 0)
    })
}

fn options_of(row: &Row<'_>, index: usize) -> rusqlite::Result<ImportOptions> {
    Ok(ImportOptions {
        albums: row.get(index)?,
        archived: row.get(index + 1)?,
        others: row.get(index + 2)?,
        library: row.get::<_, Option<String>>(index + 3)?.map(|_| parsed(row, index + 3)).transpose()?,
    })
}

/// Pauses the run, by the user or for a problem that somebody has to solve first.
pub fn pause(conn: &Connection, id: Uuid, problem: Option<&str>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE imports SET state = 'paused', problem = ?2, changed_at = ?3 WHERE id = ?1 AND state = 'running'",
        (id.to_string(), problem, now),
    )?;
    Ok(())
}

pub fn resume(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE imports SET state = 'running', problem = NULL, changed_at = ?2 WHERE id = ?1",
        (id.to_string(), now),
    )?;
    Ok(())
}

/// Whether an import that is over made something that can be taken back.
fn is_undoable(conn: &Connection, id: Uuid, state: ImportState) -> rusqlite::Result<bool> {
    if !matches!(state, ImportState::Done | ImportState::Cancelled) {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM import_entries WHERE import_id = ?1 AND outcome = 'created')",
        [id.to_string()],
        |row| row.get(0),
    )
}

/// Starts taking back what the import brought.
pub fn undo(conn: &Connection, user: Uuid, id: Uuid, now: i64) -> Result<(), Error> {
    check_none_open(conn, user)?;
    conn.execute(
        "UPDATE imports SET state = 'undoing', problem = NULL, changed_at = ?2 WHERE id = ?1",
        (id.to_string(), now),
    )?;
    Ok(())
}

/// Ends the import and counts its uploaded files as removed.
pub fn finish(conn: &Connection, id: Uuid, state: Over, now: i64) -> rusqlite::Result<()> {
    let state = match state {
        Over::Done => "done",
        Over::Cancelled => "cancelled",
        Over::Undone => "undone",
    };
    conn.execute(
        "UPDATE imports SET state = ?2, problem = NULL, changed_at = ?3, finished_at = coalesce(finished_at, ?3), \
           freed = freed + (SELECT coalesce(sum(received), 0) FROM import_files \
             WHERE import_id = imports.id AND kind <> 'folder' AND state <> 'removed') WHERE id = ?1",
        (id.to_string(), state, now),
    )?;
    conn.execute(
        "UPDATE import_files SET state = 'removed' WHERE import_id = ?1 AND kind <> 'folder'",
        [id.to_string()],
    )?;
    Ok(())
}

/// How an import ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    Done,
    Cancelled,
    Undone,
}

/// The archives that have something left to bring in, with their names.
pub fn archives_left(conn: &Connection, import: Uuid) -> rusqlite::Result<Vec<(Uuid, String)>> {
    let mut statement = conn.prepare(
        "SELECT id, name FROM import_files f WHERE import_id = ?1 AND kind = 'archive' AND state = 'scanned' \
           AND EXISTS (SELECT 1 FROM import_entries e WHERE e.file_id = f.id AND e.outcome IS NULL \
             AND e.kind IN ('photo', 'video', 'xmp')) ORDER BY name",
    )?;
    statement.query_map([import.to_string()], |row| Ok((uuid(row, 0)?, row.get(1)?)))?.collect()
}

/// Up to `limit` uploaded files that are not needed any more: everything in them is through, and nothing is to be
/// tried again.
pub fn finished_files(conn: &Connection, import: Uuid, limit: u32) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(
        "SELECT id FROM import_files f WHERE import_id = ?1 AND kind <> 'folder' AND state = 'scanned' \
           AND NOT EXISTS (SELECT 1 FROM import_entries e WHERE e.file_id = f.id AND e.kind IN ('photo', 'video', 'xmp') \
             AND (e.outcome IS NULL OR e.reason = 'internal')) LIMIT ?2",
    )?;
    statement.query_map((import.to_string(), limit), |row| uuid(row, 0))?.collect()
}

pub fn record_removed(conn: &Connection, import: Uuid, files: &[Uuid]) -> rusqlite::Result<()> {
    let mut free = conn.prepare(
        "UPDATE imports SET freed = freed + (SELECT received FROM import_files WHERE id = ?2) WHERE id = ?1",
    )?;
    let mut remove = conn.prepare("UPDATE import_files SET state = 'removed' WHERE id = ?1")?;
    for file in files {
        free.execute((import.to_string(), file.to_string()))?;
        remove.execute([file.to_string()])?;
    }
    Ok(())
}

/// The imports at work according to their state.
pub fn working(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare("SELECT id FROM imports WHERE state IN ('scanning', 'running', 'undoing')")?;
    statement.query_map([], |row| uuid(row, 0))?.collect()
}

/// Deletes the import unless the user started it.
pub fn delete_unstarted(conn: &Connection, id: Uuid) -> Result<(), Error> {
    if started(conn, id)? {
        return Err(Error::conflict("import_started", "a started import is cancelled, not deleted"));
    }
    conn.execute("DELETE FROM imports WHERE id = ?1", [id.to_string()])?;
    Ok(())
}

/// The user's imports, newest first.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Import>> {
    let mut statement = conn.prepare("SELECT id FROM imports WHERE user_id = ?1 ORDER BY id DESC")?;
    let ids: Vec<Uuid> = statement.query_map([user.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| get(conn, id)).collect()
}

/// The import as the API shows it, all but whether it waits for another.
pub fn get(conn: &Connection, id: Uuid) -> rusqlite::Result<Import> {
    let files = files(conn, id)?;
    let progress = progress(conn, id)?;
    let state = current(conn, id)?.map(|(_, state)| state);
    let undoable = state.map_or(Ok(false), |state| is_undoable(conn, id, state))?;
    let shared_albums = if state == Some(ImportState::Ready) {
        super::imported::shared_albums(conn, id, super::now())?
    } else {
        Vec::new()
    };
    conn.query_row(
        "SELECT folder, state, problem, created_at, started_at, finished_at, changed_at, albums, archived, others, \
           library, preview, freed, automatic FROM imports WHERE id = ?1",
        [id.to_string()],
        |row| {
            let state = parsed(row, 1)?;
            let optional_time = |index| super::assets::optional_time(row, index);
            let expires_at = if waits_for_user(state) { Some(time_after(row, 6, LIFETIME)?) } else { None };
            let preview: Option<String> = row.get(11)?;
            Ok(Import {
                id,
                folder: row.get(0)?,
                state,
                automatic: row.get(13)?,
                waiting: false,
                problem: row.get(2)?,
                created_at: time(row, 3)?,
                started_at: optional_time(4)?,
                finished_at: optional_time(5)?,
                expires_at,
                files,
                options: options_of(row, 7)?,
                preview: preview
                    .map(|preview| serde_json::from_str(&preview))
                    .transpose()
                    .map_err(|error| rusqlite::Error::FromSqlConversionFailure(11, Type::Text, error.into()))?,
                shared_albums,
                progress,
                freed_bytes: unsigned(12, row.get(12)?)?,
                undoable,
            })
        },
    )
}

/// The time `seconds` after the one in the column.
fn time_after(row: &Row<'_>, index: usize, seconds: i64) -> rusqlite::Result<time::OffsetDateTime> {
    Ok(time(row, index)? + time::Duration::seconds(seconds))
}

fn files(conn: &Connection, id: Uuid) -> rusqlite::Result<ImportFiles> {
    conn.query_row(
        "SELECT count(*), coalesce(sum(state <> 'arriving'), 0), coalesce(sum(state IN ('scanned', 'removed')), 0), \
           coalesce(sum(length), 0), coalesce(sum(received), 0) FROM import_files WHERE import_id = ?1",
        [id.to_string()],
        |row| {
            Ok(ImportFiles {
                count: unsigned(0, row.get(0)?)?,
                complete: unsigned(1, row.get(1)?)?,
                scanned: unsigned(2, row.get(2)?)?,
                bytes: unsigned(3, row.get(3)?)?,
                received_bytes: unsigned(4, row.get(4)?)?,
            })
        },
    )
}

fn progress(conn: &Connection, id: Uuid) -> rusqlite::Result<ImportProgress> {
    let mut progress = ImportProgress::default();
    let mut statement = conn.prepare(
        "SELECT iif(outcome IN ('present', 'undone') AND same_as IS NOT NULL, 'repeated', outcome) AS came, count(*) \
         FROM import_entries WHERE import_id = ?1 AND kind IN ('photo', 'video') GROUP BY came",
    )?;
    let mut rows = statement.query([id.to_string()])?;
    while let Some(row) = rows.next()? {
        let count = unsigned(1, row.get(1)?)?;
        progress.total += count;
        match row.get::<_, Option<String>>(0)?.as_deref() {
            Some("created") => progress.created = count,
            Some("extended") => progress.extended = count,
            Some("present") => progress.present = count,
            Some("repeated") => progress.repeated = count,
            Some("skipped") => progress.skipped = count,
            Some("failed") => progress.failed = count,
            Some("undone") => progress.undone = count,
            _ => {}
        }
    }
    progress.updated = conn.query_row(
        "SELECT count(DISTINCT asset_id) FROM import_entries WHERE import_id = ?1 AND told = 1",
        [id.to_string()],
        |row| unsigned(0, row.get(0)?),
    )?;
    Ok(progress)
}

/// Adds a file to upload. One with the name of a file that is there already is refused.
pub fn add_file(conn: &Connection, import: Uuid, file: &NewFile<'_>, now: i64) -> Result<(), Error> {
    let added = conn.execute(
        "INSERT INTO import_files (id, import_id, kind, name, length, received, modified_at, state, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 'arriving', ?7) ON CONFLICT (import_id, name) DO NOTHING",
        (
            file.id.to_string(),
            import.to_string(),
            file.kind.name(),
            file.name,
            size(file.length)?,
            file.modified_at,
            now,
        ),
    )?;
    if added == 0 {
        return Err(Error::conflict("import_file_exists", "the import has a file with this name"));
    }
    Ok(())
}

/// A file of the import and whether it arrived whole.
pub fn file(conn: &Connection, import: Uuid, file: Uuid) -> rusqlite::Result<Option<(ImportFile, bool)>> {
    conn.query_row(
        "SELECT id, name, length, received, state <> 'arriving' FROM import_files WHERE import_id = ?1 AND id = ?2",
        (import.to_string(), file.to_string()),
        |row| Ok((import_file(row)?, row.get(4)?)),
    )
    .optional()
}

fn import_file(row: &Row<'_>) -> rusqlite::Result<ImportFile> {
    Ok(ImportFile {
        id: uuid(row, 0)?,
        name: row.get(1)?,
        bytes: unsigned(2, row.get(2)?)?,
        received_bytes: unsigned(3, row.get(3)?)?,
    })
}

/// Up to `limit` of the import's uploaded files after skipping `offset`, in the order they were added, and whether
/// more follow.
pub fn list_files(
    conn: &Connection,
    import: Uuid,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<(Vec<ImportFile>, bool)> {
    let mut statement = conn.prepare(
        "SELECT id, name, length, received FROM import_files WHERE import_id = ?1 ORDER BY id LIMIT ?2 OFFSET ?3",
    )?;
    let mut files = statement
        .query_map((import.to_string(), i64::from(limit) + 1, offset), import_file)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = files.len() > usize::from(limit);
    files.truncate(usize::from(limit));
    Ok((files, has_more))
}

pub fn file_count(conn: &Connection, import: Uuid) -> rusqlite::Result<u64> {
    conn.query_row("SELECT count(*) FROM import_files WHERE import_id = ?1", [import.to_string()], |row| {
        unsigned(0, row.get(0)?)
    })
}

pub fn record_received(conn: &Connection, import: Uuid, file: Uuid, received: u64, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE import_files SET received = ?2 WHERE id = ?1", (file.to_string(), size(received)?))?;
    touch(conn, import, now)
}

/// Marks an uploaded file as whole.
pub fn complete_file(conn: &Connection, import: Uuid, file: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_files SET state = 'complete' WHERE id = ?1 AND received = length AND state = 'arriving'",
        [file.to_string()],
    )?;
    touch(conn, import, now)
}

pub fn delete_file(conn: &Connection, import: Uuid, file: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM import_files WHERE import_id = ?1 AND id = ?2", (import.to_string(), file.to_string()))?;
    touch(conn, import, now)
}

/// Moves the expiry of the import.
fn touch(conn: &Connection, import: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE imports SET changed_at = ?2 WHERE id = ?1", (import.to_string(), now))?;
    Ok(())
}

/// Ends the imports nobody touched for [`LIFETIME`]: one that never started is forgotten, one that did counts as
/// cancelled. Forgets those that were over for [`KEPT`].
pub fn expire(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM imports WHERE state IN ('collecting', 'ready', 'failed') AND started_at IS NULL \
         AND changed_at <= ?1",
        [now - LIFETIME],
    )?;
    conn.execute(
        "UPDATE imports SET state = 'cancelled', problem = 'import_expired', changed_at = ?1, finished_at = ?1 \
         WHERE state IN ('paused', 'failed') AND changed_at <= ?2",
        (now, now - LIFETIME),
    )?;
    conn.execute(
        "DELETE FROM imports WHERE state IN ('done', 'cancelled', 'undone') AND changed_at <= ?1",
        [now - KEPT],
    )?;
    Ok(())
}

/// Whether uploaded files of the import may still be needed.
pub fn needs_files(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM imports WHERE id = ?1 AND state NOT IN ('done', 'cancelled', 'undoing', 'undone'))",
        [id.to_string()],
        |row| row.get(0),
    )
}
