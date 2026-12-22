use elea_protocol::{LibraryMember, Me, User};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{next_seq, time, uuid};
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
    /// Empty for an account that signs in with an OIDC provider.
    pub password_hash: Option<&'a str>,
    pub is_admin: bool,
}

/// Creates the account and its personal library.
pub fn create(conn: &Connection, user: &NewUser<'_>, now: i64) -> Result<Uuid, Error> {
    check_username_free(conn, user.username)?;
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

/// Refuses a username someone has already.
pub fn check_username_free(conn: &Connection, username: &str) -> Result<(), Error> {
    let taken: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)", [username], |row| row.get(0))?;
    if taken { Err(Error::conflict("username_taken", "the username is taken")) } else { Ok(()) }
}

/// What signing in checks.
#[derive(Debug)]
pub struct Credentials {
    pub id: Uuid,
    pub password_hash: Option<String>,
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

/// Whether the account has a password; empty when it does not exist.
pub fn has_password(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<bool>> {
    conn.query_row("SELECT password_hash IS NOT NULL FROM users WHERE id = ?1", [id.to_string()], |row| row.get(0))
        .optional()
}

/// Whether `user` can sign in: with a password, a passkey or an identity at an enabled provider.
pub fn can_sign_in(conn: &Connection, user: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND password_hash IS NOT NULL) \
         OR EXISTS (SELECT 1 FROM passkeys WHERE user_id = ?1) \
         OR EXISTS (SELECT 1 FROM oidc_identities i JOIN oidc_providers p ON p.id = i.provider_id \
           WHERE i.user_id = ?1 AND p.enabled = 1)",
        [user.to_string()],
        |row| row.get(0),
    )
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

const USER_COLUMNS: &str = "id, username, name, is_admin, disabled_at IS NOT NULL, created_at";

fn user(row: &Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: uuid(row, 0)?,
        username: row.get(1)?,
        name: row.get(2)?,
        is_admin: row.get(3)?,
        disabled: row.get(4)?,
        created_at: time(row, 5)?,
    })
}

/// Every enabled account by name, ordered by name.
pub fn names(conn: &Connection) -> rusqlite::Result<Vec<LibraryMember>> {
    let mut statement =
        conn.prepare("SELECT id, name FROM users WHERE disabled_at IS NULL ORDER BY name COLLATE NOCASE, id")?;
    statement.query_map([], |row| Ok(LibraryMember { id: uuid(row, 0)?, name: row.get(1)? }))?.collect()
}

/// Every account, oldest first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<User>> {
    let mut statement = conn.prepare(&format!("SELECT {USER_COLUMNS} FROM users ORDER BY id"))?;
    statement.query_map([], user)?.collect()
}

pub fn get(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<User>> {
    conn.query_row(&format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"), [id.to_string()], user).optional()
}

/// How many enabled admins there are.
pub fn active_admins(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT count(*) FROM users WHERE is_admin = 1 AND disabled_at IS NULL", [], |row| row.get(0))
}

/// Sets the admin flag and the disabled state; a disabled account keeps the time it was first disabled.
pub fn set_access(conn: &Connection, id: Uuid, is_admin: bool, disabled: bool, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET is_admin = ?1, \
         disabled_at = CASE WHEN ?2 THEN coalesce(disabled_at, ?3) END, seq = ?4 WHERE id = ?5",
        (is_admin, disabled, now, next_seq(conn)?, id.to_string()),
    )?;
    Ok(())
}
