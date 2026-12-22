use elea_protocol::Passkey;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::optional_time;
use super::{time, uuid};

const COLUMNS: &str = "id, name, created_at, last_used_at";

fn passkey(row: &Row<'_>) -> rusqlite::Result<Passkey> {
    Ok(Passkey {
        id: uuid(row, 0)?,
        name: row.get(1)?,
        created_at: time(row, 2)?,
        last_used_at: optional_time(row, 3)?,
    })
}

/// A passkey to store: its credential id and the relying party's record of it.
#[derive(Debug)]
pub struct NewPasskey<'a> {
    pub credential_id: &'a [u8],
    pub credential: &'a str,
    pub name: &'a str,
}

/// Stores a passkey of `user`.
pub fn create(conn: &Connection, user: Uuid, new: &NewPasskey<'_>, now: i64) -> rusqlite::Result<Passkey> {
    conn.query_row(
        &format!(
            "INSERT INTO passkeys (id, user_id, credential_id, credential, name, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING {COLUMNS}"
        ),
        (Uuid::now_v7().to_string(), user.to_string(), new.credential_id, new.credential, new.name, now),
        passkey,
    )
}

pub fn count(conn: &Connection, user: Uuid) -> rusqlite::Result<i64> {
    conn.query_row("SELECT count(*) FROM passkeys WHERE user_id = ?1", [user.to_string()], |row| row.get(0))
}

/// Whether any user has a passkey with this credential id.
pub fn exists(conn: &Connection, credential_id: &[u8]) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM passkeys WHERE credential_id = ?1)", [credential_id], |row| row.get(0))
}

/// The credential ids of `user`'s passkeys.
pub fn credential_ids(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Vec<u8>>> {
    let mut statement = conn.prepare("SELECT credential_id FROM passkeys WHERE user_id = ?1 ORDER BY id")?;
    statement.query_map([user.to_string()], |row| row.get(0))?.collect()
}

/// The relying party's records of `user`'s passkeys.
pub fn credentials(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare("SELECT credential FROM passkeys WHERE user_id = ?1 ORDER BY id")?;
    statement.query_map([user.to_string()], |row| row.get(0))?.collect()
}

/// `user`'s passkeys, oldest first.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Passkey>> {
    let mut statement = conn.prepare(&format!("SELECT {COLUMNS} FROM passkeys WHERE user_id = ?1 ORDER BY id"))?;
    statement.query_map([user.to_string()], passkey)?.collect()
}

/// Renames passkey `id` of `user` and returns it, or `None` when `user` has no such passkey.
pub fn rename(conn: &Connection, id: Uuid, user: Uuid, name: &str) -> rusqlite::Result<Option<Passkey>> {
    conn.query_row(
        &format!("UPDATE passkeys SET name = ?1 WHERE id = ?2 AND user_id = ?3 RETURNING {COLUMNS}"),
        (name, id.to_string(), user.to_string()),
        passkey,
    )
    .optional()
}

/// Deletes passkey `id` of `user`; whether there was one.
pub fn delete(conn: &Connection, id: Uuid, user: Uuid) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM passkeys WHERE id = ?1 AND user_id = ?2", (id.to_string(), user.to_string()))? > 0)
}

/// A passkey found by its credential id, with what signing in checks about its user.
#[derive(Debug)]
pub struct Found {
    pub id: Uuid,
    pub user: Uuid,
    pub username: String,
    pub disabled: bool,
    pub credential: String,
}

pub fn find(conn: &Connection, credential_id: &[u8]) -> rusqlite::Result<Option<Found>> {
    conn.query_row(
        "SELECT p.id, p.user_id, u.username, u.disabled_at IS NOT NULL, p.credential \
         FROM passkeys p JOIN users u ON u.id = p.user_id WHERE p.credential_id = ?1",
        [credential_id],
        |row| {
            Ok(Found {
                id: uuid(row, 0)?,
                user: uuid(row, 1)?,
                username: row.get(2)?,
                disabled: row.get(3)?,
                credential: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Records a sign-in or confirmation with passkey `id`, and the relying party's updated record of it when it changed.
pub fn record_use(conn: &Connection, id: Uuid, credential: Option<&str>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE passkeys SET last_used_at = ?1, credential = coalesce(?2, credential) WHERE id = ?3",
        (now, credential, id.to_string()),
    )?;
    Ok(())
}
