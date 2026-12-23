//! Imports of Google Takeouts, folders and archives: what they read, what was found and what became of it.

use elea_protocol::{Import, ImportFile, ImportFiles, ImportOptions, ImportProgress, ImportState, LibraryKind};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::{time, unsigned, uuid};
use crate::error::Error;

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
}

impl FileKind {
    fn name(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::File => "file",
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

/// A value stored the way the API writes it.
fn parsed<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(row.get(index)?))
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}

fn size(value: u64) -> rusqlite::Result<i64> {
    i64::try_from(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Whether nothing happens to an import in this state before the user does something, so that it expires.
fn waits_for_user(state: ImportState) -> bool {
    matches!(state, ImportState::Collecting | ImportState::Ready | ImportState::Paused | ImportState::Failed)
}

/// Creates an import for `user`, who has at most one open.
pub fn create(conn: &Connection, user: Uuid, id: Uuid, now: i64) -> Result<(), Error> {
    let open: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM imports WHERE user_id = ?1 AND state NOT IN ('done', 'cancelled', 'undone'))",
        [user.to_string()],
        |row| row.get(0),
    )?;
    if open {
        return Err(Error::conflict("import_open", "another import of the user is not over yet"));
    }
    conn.execute(
        "INSERT INTO imports (id, user_id, state, created_at, changed_at) VALUES (?1, ?2, 'collecting', ?3, ?3)",
        (id.to_string(), user.to_string(), now),
    )?;
    Ok(())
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
    conn.query_row(
        "SELECT folder, state, problem, created_at, started_at, finished_at, changed_at, albums, archived, others, \
           library, preview, freed FROM imports WHERE id = ?1",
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
                waiting: false,
                problem: row.get(2)?,
                created_at: time(row, 3)?,
                started_at: optional_time(4)?,
                finished_at: optional_time(5)?,
                expires_at,
                files,
                options: ImportOptions {
                    albums: row.get(7)?,
                    archived: row.get(8)?,
                    others: row.get(9)?,
                    library: row.get::<_, Option<String>>(10)?.map(|_| parsed::<LibraryKind>(row, 10)).transpose()?,
                },
                preview: preview
                    .map(|preview| serde_json::from_str(&preview))
                    .transpose()
                    .map_err(|error| rusqlite::Error::FromSqlConversionFailure(11, Type::Text, error.into()))?,
                progress,
                freed_bytes: unsigned(12, row.get(12)?)?,
                undoable: false,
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
        "SELECT outcome, count(*) FROM import_entries WHERE import_id = ?1 AND kind IN ('photo', 'video') \
         GROUP BY outcome",
    )?;
    let mut rows = statement.query([id.to_string()])?;
    while let Some(row) = rows.next()? {
        let count = unsigned(1, row.get(1)?)?;
        progress.total += count;
        match row.get::<_, Option<String>>(0)?.as_deref() {
            Some("created") => progress.created = count,
            Some("extended") => progress.extended = count,
            Some("present") => progress.present = count,
            Some("skipped") => progress.skipped = count,
            Some("failed") => progress.failed = count,
            Some("undone") => progress.undone = count,
            _ => {}
        }
    }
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
