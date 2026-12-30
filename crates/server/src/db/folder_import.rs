//! The daily import of what is new in a folder on the server.

use std::collections::HashMap;

use elea_protocol::LibraryKind;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::imports::parsed;
use super::{unsigned, uuid};

/// What is imported for whom, and where to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub user: Uuid,
    /// Below the server's import folder.
    pub folder: String,
    pub library: Option<LibraryKind>,
}

/// The size and time of a file, by its path.
pub type Files = HashMap<Vec<u8>, (u64, Option<i64>)>;

/// Whether the import `?1` is for the user and folder chosen now, so that what it dealt with counts for the next.
const IS_CURRENT: &str = "EXISTS (SELECT 1 FROM imports i JOIN folder_import t \
     ON t.user_id = i.user_id AND t.folder = i.folder WHERE i.id = ?1)";

/// `None` until an admin chose a folder.
pub fn target(conn: &Connection) -> rusqlite::Result<Option<Target>> {
    conn.query_row("SELECT user_id, folder, library FROM folder_import WHERE id = 1", [], |row| {
        let library = row.get::<_, Option<String>>(2)?.map(|_| parsed(row, 2)).transpose()?;
        Ok(Target { user: uuid(row, 0)?, folder: row.get(1)?, library })
    })
    .optional()
}

/// Sets the target. For another user or folder everything is new.
pub fn set_target(conn: &Connection, target: &Target) -> rusqlite::Result<()> {
    if self::target(conn)?.is_none_or(|before| (before.user, &before.folder) != (target.user, &target.folder)) {
        conn.execute("DELETE FROM folder_files", [])?;
    }
    conn.execute(
        "INSERT INTO folder_import (id, user_id, folder, library) VALUES (1, ?1, ?2, ?3) \
         ON CONFLICT (id) DO UPDATE SET user_id = excluded.user_id, folder = excluded.folder, library = excluded.library",
        (target.user.to_string(), &target.folder, target.library.map(super::imports::library_name)),
    )?;
    Ok(())
}

/// What the import passes over.
pub fn passed(conn: &Connection, import: Uuid) -> rusqlite::Result<Files> {
    let mut statement =
        conn.prepare(&format!("SELECT path, size, modified_at FROM folder_files WHERE {IS_CURRENT}"))?;
    statement
        .query_map([import.to_string()], |row| Ok((row.get(0)?, (unsigned(1, row.get(1)?)?, row.get(2)?))))?
        .collect()
}

/// Records what the import dealt with, the descriptions of a Takeout among it. What the server failed at comes up again.
pub fn record_passed(conn: &Connection, import: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO folder_files (path, size, modified_at) \
             SELECT coalesce(e.raw_path, CAST(e.path AS BLOB)), e.size, e.modified_at \
             FROM import_entries e JOIN import_files f ON f.id = e.file_id AND f.kind = 'folder' \
             WHERE e.import_id = ?1 AND (e.outcome IS NOT NULL OR e.kind IN ('sidecar', 'album')) \
               AND e.reason IS NOT 'internal' AND {IS_CURRENT} \
             UNION ALL \
             SELECT CAST(f.name AS BLOB), f.length, f.modified_at FROM import_files f \
             WHERE f.import_id = ?1 AND f.kind = 'archive' AND {IS_CURRENT} \
               AND NOT EXISTS (SELECT 1 FROM import_entries e WHERE e.file_id = f.id AND e.reason = 'internal')"
        ),
        [import.to_string()],
    )?;
    Ok(())
}
