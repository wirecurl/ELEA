//! The files each user deleted for good, by hash, so that no backup brings them back by itself. Uploading a file
//! forgets it.
//!
//! The record belongs to who decided: who deleted the asset for good, or who put it in the trash until its time was
//! up. Nobody's decision keeps the files of another member of the shared library from being backed up.

use rusqlite::Connection;
use time::OffsetDateTime;
use uuid::Uuid;

use super::assets::optional_time;
use crate::storage::Sha256;

/// Records every file of `asset`, which `user` deletes for good. One that went with an import they took back was not
/// their decision against the photo.
pub fn record(conn: &Connection, user: Uuid, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    if super::import_entries::is_taken_back(conn, user, asset)? {
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO deleted_files (user_id, sha256, deleted_at) \
         SELECT DISTINCT ?1, blob_sha256, ?3 FROM resources WHERE asset_id = ?2",
        (user.to_string(), asset.to_string(), now),
    )?;
    Ok(())
}

pub fn contains(conn: &Connection, user: Uuid, sha256: Sha256) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM deleted_files WHERE user_id = ?1 AND sha256 = ?2)",
        (user.to_string(), sha256.to_string()),
        |row| row.get(0),
    )
}

pub fn count(conn: &Connection, user: Uuid) -> rusqlite::Result<u32> {
    conn.query_row("SELECT count(*) FROM deleted_files WHERE user_id = ?1", [user.to_string()], |row| row.get(0))
}

pub fn forget(conn: &Connection, user: Uuid, sha256: Sha256) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM deleted_files WHERE user_id = ?1 AND sha256 = ?2",
        (user.to_string(), sha256.to_string()),
    )?;
    Ok(())
}

/// Forgets all of them, so the user's devices back them up again.
pub fn forget_all(conn: &Connection, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM deleted_files WHERE user_id = ?1", [user.to_string()])?;
    conn.execute("UPDATE users SET deleted_files_forgotten_at = ?2 WHERE id = ?1", (user.to_string(), now))?;
    Ok(())
}

/// When the user last had [`forget_all`] done.
pub fn forgotten_at(conn: &Connection, user: Uuid) -> rusqlite::Result<Option<OffsetDateTime>> {
    conn.query_row("SELECT deleted_files_forgotten_at FROM users WHERE id = ?1", [user.to_string()], |row| {
        optional_time(row, 0)
    })
}
