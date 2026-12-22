use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;
use crate::auth::token::TokenHash;

/// A web session ends after this many seconds without a request.
pub const IDLE_LIFETIME: i64 = 30 * 24 * 60 * 60;

/// Stores a new session and returns its id. Sessions that have run out are removed on the way.
pub fn create(
    conn: &Connection,
    token: TokenHash,
    user: Uuid,
    user_agent: Option<&str>,
    now: i64,
) -> rusqlite::Result<Uuid> {
    conn.execute("DELETE FROM sessions WHERE last_used_at <= ?1", [now - IDLE_LIFETIME])?;
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO sessions (id, token_hash, user_id, created_at, last_used_at, user_agent) \
         VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
        (id.to_string(), token, user.to_string(), now, user_agent),
    )?;
    Ok(id)
}

/// A live session and its enabled user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub id: Uuid,
    pub user: Uuid,
    pub is_admin: bool,
    pub last_used_at: i64,
}

/// The session a token belongs to, unless it ran out or its user is disabled.
pub fn find_live(conn: &Connection, token: TokenHash, now: i64) -> rusqlite::Result<Option<Live>> {
    conn.query_row(
        "SELECT s.id, s.user_id, u.is_admin, s.last_used_at FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token_hash = ?1 AND s.last_used_at > ?2 AND u.disabled_at IS NULL",
        (token, now - IDLE_LIFETIME),
        |row| Ok(Live { id: uuid(row, 0)?, user: uuid(row, 1)?, is_admin: row.get(2)?, last_used_at: row.get(3)? }),
    )
    .optional()
}

/// Whether session `id` still exists, has not run out and its user is enabled.
pub fn is_live(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.id = ?1 AND s.last_used_at > ?2 AND u.disabled_at IS NULL)",
        (id.to_string(), now - IDLE_LIFETIME),
        |row| row.get(0),
    )
}

pub fn touch(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE sessions SET last_used_at = ?1 WHERE id = ?2", (now, id.to_string()))?;
    Ok(())
}

/// Ends the session a token belongs to, if any.
pub fn delete(conn: &Connection, token: TokenHash) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token])?;
    Ok(())
}

/// Ends every session of `user` except `keep`.
pub fn delete_others(conn: &Connection, user: Uuid, keep: Option<Uuid>) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND (?2 IS NULL OR id != ?2)",
        (user.to_string(), keep.map(|id| id.to_string())),
    )?;
    Ok(())
}
