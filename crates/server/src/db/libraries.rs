use std::collections::HashMap;

use elea_protocol::{Library, LibraryKind, LibraryMember};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{next_seq, uuid};
use crate::error::Error;

/// The libraries `user` is a member of, personal first, with their members.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Library>> {
    let mut statement = conn.prepare(
        "SELECT l.id, l.kind, l.name FROM libraries l JOIN library_members m ON m.library_id = l.id \
         WHERE m.user_id = ?1 ORDER BY l.kind = 'shared', l.id",
    )?;
    let mut libraries = statement
        .query_map([user.to_string()], |row| {
            let kind = if row.get::<_, String>(1)? == "shared" { LibraryKind::Shared } else { LibraryKind::Personal };
            Ok(Library { id: uuid(row, 0)?, kind, name: row.get(2)?, members: Vec::new() })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut members = conn.prepare(
        "SELECT m.library_id, u.id, u.name FROM library_members m JOIN users u ON u.id = m.user_id \
         WHERE m.library_id IN (SELECT library_id FROM library_members WHERE user_id = ?1) \
         ORDER BY m.created_at, m.seq",
    )?;
    let mut by_library: HashMap<Uuid, Vec<LibraryMember>> = HashMap::new();
    for row in members.query_map([user.to_string()], |row| {
        Ok((uuid(row, 0)?, LibraryMember { id: uuid(row, 1)?, name: row.get(2)? }))
    })? {
        let (library, member) = row?;
        by_library.entry(library).or_default().push(member);
    }
    for library in &mut libraries {
        library.members = by_library.remove(&library.id).unwrap_or_default();
    }
    Ok(libraries)
}

/// The shared library, if one exists.
pub fn shared(conn: &Connection) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row("SELECT id FROM libraries WHERE kind = 'shared'", [], |row| uuid(row, 0)).optional()
}

/// The shared library, when `user` is a member: `shared_library_not_found` without one, `not_a_member` otherwise.
pub fn shared_of_member(conn: &Connection, user: Uuid) -> Result<Uuid, Error> {
    let library = shared(conn)?.ok_or_else(|| Error::not_found("shared_library_not_found"))?;
    if is_member(conn, library, user)? {
        Ok(library)
    } else {
        Err(Error::client(axum::http::StatusCode::FORBIDDEN, "not_a_member", "only members may do this"))
    }
}

pub fn is_member(conn: &Connection, library: Uuid, user: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM library_members WHERE library_id = ?1 AND user_id = ?2)",
        (library.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Creates the shared library with `user` as its first member.
pub fn create_shared(conn: &Connection, user: Uuid, name: &str, now: i64) -> Result<Uuid, Error> {
    if shared(conn)?.is_some() {
        return Err(Error::conflict("shared_library_exists", "the server has a shared library already"));
    }
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO libraries (id, kind, name, created_at, seq) VALUES (?1, 'shared', ?2, ?3, ?4)",
        (id.to_string(), name, now, next_seq(conn)?),
    )?;
    add_member(conn, id, user, now)?;
    Ok(id)
}

pub fn add_member(conn: &Connection, library: Uuid, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO library_members (library_id, user_id, created_at, seq) VALUES (?1, ?2, ?3, ?4)",
        (library.to_string(), user.to_string(), now, next_seq(conn)?),
    )?;
    touch(conn, library)
}

pub fn rename(conn: &Connection, library: Uuid, name: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE libraries SET name = ?1, seq = ?2 WHERE id = ?3",
        (name, next_seq(conn)?, library.to_string()),
    )?;
    Ok(())
}

/// Marks the library as changed, as when its members change.
pub fn touch(conn: &Connection, library: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE libraries SET seq = ?1 WHERE id = ?2", (next_seq(conn)?, library.to_string()))?;
    Ok(())
}

/// The library as `user` sees it.
pub fn get(conn: &Connection, user: Uuid, library: Uuid) -> Result<Library, Error> {
    list(conn, user)?
        .into_iter()
        .find(|found| found.id == library)
        .ok_or_else(|| Error::internal("the library vanished"))
}
