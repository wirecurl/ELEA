use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;

/// An applied command as recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub user: Uuid,
    pub payload_sha256: String,
    /// The answer as JSON.
    pub result: String,
}

pub fn find(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Applied>> {
    conn.query_row("SELECT user_id, payload_sha256, result FROM commands WHERE id = ?1", [id.to_string()], |row| {
        Ok(Applied { user: uuid(row, 0)?, payload_sha256: row.get(1)?, result: row.get(2)? })
    })
    .optional()
}

pub fn record(
    conn: &Connection,
    id: Uuid,
    user: Uuid,
    kind: &str,
    payload_sha256: &str,
    result: &str,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO commands (id, user_id, kind, payload_sha256, result, applied_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (id.to_string(), user.to_string(), kind, payload_sha256, result, now),
    )?;
    Ok(())
}

/// Forgets commands applied before `before`; a retry after that would be applied again.
pub fn prune(conn: &Connection, before: i64) -> rusqlite::Result<usize> {
    conn.execute("DELETE FROM commands WHERE applied_at < ?1", [before])
}
