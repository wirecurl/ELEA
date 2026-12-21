use elea_protocol::Me;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{next_seq, uuid};
use crate::error::Error;

/// Whether any account exists; a server without one still needs its first admin.
pub fn any(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM users)", [], |row| row.get(0))
}

/// An account to create. `username` is already validated and lower case.
#[derive(Debug)]
pub struct NewUser<'a> {
    pub username: &'a str,
    pub name: &'a str,
    pub password_hash: &'a str,
    pub is_admin: bool,
}

/// Creates the account and its personal library.
pub fn create(conn: &Connection, user: &NewUser<'_>, now: i64) -> Result<Uuid, Error> {
    let taken: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)", [user.username], |row| row.get(0))?;
    if taken {
        return Err(Error::conflict("username_taken", "the username is taken"));
    }
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (id.to_string(), user.username, user.name, user.password_hash, user.is_admin, now, next_seq(conn)?),
    )?;
    let library = Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO libraries (id, kind, owner_id, created_at, seq) VALUES (?1, 'personal', ?2, ?3, ?4)",
        (&library, id.to_string(), now, next_seq(conn)?),
    )?;
    conn.execute(
        "INSERT INTO library_members (library_id, user_id, created_at, seq) VALUES (?1, ?2, ?3, ?4)",
        (&library, id.to_string(), now, next_seq(conn)?),
    )?;
    Ok(id)
}

/// What signing in checks.
#[derive(Debug)]
pub struct Credentials {
    pub id: Uuid,
    pub password_hash: String,
    pub disabled: bool,
}

pub fn credentials(conn: &Connection, username: &str) -> rusqlite::Result<Option<Credentials>> {
    conn.query_row(
        "SELECT id, password_hash, disabled_at IS NOT NULL FROM users WHERE username = ?1",
        [username],
        |row| Ok(Credentials { id: uuid(row, 0)?, password_hash: row.get(1)?, disabled: row.get(2)? }),
    )
    .optional()
}

pub fn username(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT username FROM users WHERE id = ?1", [id.to_string()], |row| row.get(0)).optional()
}

pub fn set_password_hash(conn: &Connection, id: Uuid, password_hash: &str) -> rusqlite::Result<()> {
    conn.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", (password_hash, id.to_string()))?;
    Ok(())
}

/// The account as `/api/me` shows it.
pub fn me(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Me>> {
    conn.query_row(
        "SELECT u.id, u.username, u.name, u.is_admin, l.id FROM users u \
         JOIN libraries l ON l.owner_id = u.id AND l.kind = 'personal' WHERE u.id = ?1",
        [id.to_string()],
        |row| {
            Ok(Me {
                id: uuid(row, 0)?,
                username: row.get(1)?,
                name: row.get(2)?,
                is_admin: row.get(3)?,
                personal_library_id: uuid(row, 4)?,
            })
        },
    )
    .optional()
}
