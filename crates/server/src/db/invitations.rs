use elea_protocol::Invitation;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{time, uuid};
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

/// Invitations that are neither used nor expired, oldest first.
pub fn list_open(conn: &Connection, now: i64) -> rusqlite::Result<Vec<Invitation>> {
    let mut statement = conn.prepare(
        "SELECT id, is_admin, created_by, created_at, expires_at FROM invitations \
         WHERE used_at IS NULL AND expires_at > ?1 ORDER BY id",
    )?;
    statement
        .query_map([now], |row| {
            let created_by: Option<String> = row.get(2)?;
            Ok(Invitation {
                id: uuid(row, 0)?,
                admin: row.get(1)?,
                created_by: created_by.map(|_| uuid(row, 2)).transpose()?,
                created_at: time(row, 3)?,
                expires_at: time(row, 4)?,
            })
        })?
        .collect()
}

/// Deletes an invitation nobody used, expired or not. Returns whether there was one.
pub fn delete_unused(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM invitations WHERE id = ?1 AND used_at IS NULL", [id.to_string()])? > 0)
}
