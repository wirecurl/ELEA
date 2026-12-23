//! The files each user deleted for good, by hash, so that no backup brings them back by itself. Uploading a file
//! forgets it.
//!
//! The record belongs to who decided: who deleted the asset for good, or who put it in the trash until its time was
//! up. Nobody's decision keeps the files of another member of the shared library from being backed up.

use rusqlite::Connection;
use uuid::Uuid;

use crate::storage::Sha256;

/// Records every file of `asset`, which `user` deletes for good.
pub fn record(conn: &Connection, user: Uuid, asset: Uuid, now: i64) -> rusqlite::Result<()> {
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

pub fn forget_all(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM deleted_files WHERE user_id = ?1", [user.to_string()])?;
    Ok(())
}
