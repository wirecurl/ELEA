use rusqlite::Connection;
use uuid::Uuid;

use crate::storage::Sha256;

/// A file to remove once nothing needs it any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removal {
    /// An original, unless its blob was stored again meanwhile.
    Original(Sha256),
    /// The derived files of a deleted asset.
    Derived(Uuid),
}

impl Removal {
    fn columns(self) -> (&'static str, String) {
        match self {
            Self::Original(sha256) => ("original", sha256.to_string()),
            Self::Derived(asset) => ("derived", asset.to_string()),
        }
    }
}

pub fn queue(conn: &Connection, removal: Removal, now: i64) -> rusqlite::Result<()> {
    let (kind, key) = removal.columns();
    conn.execute(
        "INSERT INTO file_removals (kind, key, created_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        (kind, key, now),
    )?;
    Ok(())
}

/// Up to `limit` pending removals, oldest first, with only the originals queued at or before `originals_until`.
pub fn pending(conn: &Connection, limit: u32, originals_until: i64) -> rusqlite::Result<Vec<Removal>> {
    let mut statement = conn.prepare(
        "SELECT kind, key FROM file_removals WHERE kind <> 'original' OR created_at <= ?2 \
         ORDER BY created_at, kind, key LIMIT ?1",
    )?;
    statement
        .query_map((limit, originals_until), |row| {
            let kind: String = row.get(0)?;
            match kind.as_str() {
                "original" => Ok(Removal::Original(super::assets::sha256(row, 1)?)),
                "derived" => Ok(Removal::Derived(super::uuid(row, 1)?)),
                _ => Err(super::unknown(0, &kind)),
            }
        })?
        .collect()
}

pub fn done(conn: &Connection, removal: Removal) -> rusqlite::Result<()> {
    let (kind, key) = removal.columns();
    conn.execute("DELETE FROM file_removals WHERE kind = ?1 AND key = ?2", (kind, key))?;
    Ok(())
}

/// Whether a blob row exists, so its original is in use.
pub fn blob_exists(conn: &Connection, sha256: Sha256) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM blobs WHERE sha256 = ?1)", [sha256.to_string()], |row| row.get(0))
}
