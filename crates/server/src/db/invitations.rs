use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;
use crate::auth::token::TokenHash;

/// Stores a new invitation and returns its id.
pub fn create(
    conn: &Connection,
    token: TokenHash,
    is_admin: bool,
    created_by: Option<Uuid>,
    now: i64,
    expires_at: i64,
) -> rusqlite::Result<Uuid> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO invitations (id, token_hash, is_admin, created_by, created_at, expires_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (id.to_string(), token, is_admin, created_by.map(|id| id.to_string()), now, expires_at),
    )?;
    Ok(id)
}

/// The state of an invitation at a point in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Open { id: Uuid, is_admin: bool },
    Expired,
    Used,
}

/// Finds the invitation a token belongs to.
pub fn find(conn: &Connection, token: TokenHash, now: i64) -> rusqlite::Result<Option<State>> {
    conn.query_row(
        "SELECT id, is_admin, expires_at, used_at IS NOT NULL FROM invitations WHERE token_hash = ?1",
        [token],
        |row| {
            let (expires_at, used): (i64, bool) = (row.get(2)?, row.get(3)?);
            Ok(if used {
                State::Used
            } else if expires_at <= now {
                State::Expired
            } else {
                State::Open { id: uuid(row, 0)?, is_admin: row.get(1)? }
            })
        },
    )
    .optional()
}

/// Marks an open invitation as used by `user`.
pub fn consume(conn: &Connection, id: Uuid, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE invitations SET used_at = ?1, used_by = ?2 WHERE id = ?3 AND used_at IS NULL",
        (now, user.to_string(), id.to_string()),
    )?;
    Ok(())
}
