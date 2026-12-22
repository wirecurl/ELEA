use elea_protocol::{ImmichSource, LibraryMember};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{time, uuid};

/// A source as the import uses it.
#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    pub id: Uuid,
    pub user: Uuid,
    pub base_url: String,
    /// Sealed with the server's secret key, the source id as context.
    pub api_key: Vec<u8>,
    pub immich_user_id: String,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source").field("id", &self.id).field("user", &self.user).finish_non_exhaustive()
    }
}

/// A source to create.
#[derive(Debug)]
pub struct NewSource<'a> {
    pub id: Uuid,
    pub user: Uuid,
    pub base_url: &'a str,
    pub api_key: &'a [u8],
    pub immich_user_id: &'a str,
    pub immich_user_name: &'a str,
}

pub fn insert(conn: &Connection, source: &NewSource<'_>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO immich_sources (id, user_id, base_url, api_key, immich_user_id, immich_user_name, created_at, \
         updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        (
            source.id.to_string(),
            source.user.to_string(),
            source.base_url,
            source.api_key,
            source.immich_user_id,
            source.immich_user_name,
            now,
        ),
    )?;
    Ok(())
}

/// The source of `user`, if they have one.
pub fn of_user(conn: &Connection, user: Uuid) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row("SELECT id FROM immich_sources WHERE user_id = ?1", [user.to_string()], |row| uuid(row, 0))
        .optional()
}

pub fn get(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Source>> {
    conn.query_row(
        "SELECT id, user_id, base_url, api_key, immich_user_id FROM immich_sources WHERE id = ?1",
        [id.to_string()],
        |row| {
            Ok(Source {
                id: uuid(row, 0)?,
                user: uuid(row, 1)?,
                base_url: row.get(2)?,
                api_key: row.get(3)?,
                immich_user_id: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Changes the address, the sealed key and the account's name. Returns whether the source exists.
pub fn update(
    conn: &Connection,
    id: Uuid,
    base_url: &str,
    api_key: &[u8],
    immich_user_name: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE immich_sources SET base_url = ?2, api_key = ?3, immich_user_name = ?4, updated_at = ?5 WHERE id = ?1",
        (id.to_string(), base_url, api_key, immich_user_name, now),
    )?;
    Ok(changed > 0)
}

pub fn delete(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    Ok(conn.execute("DELETE FROM immich_sources WHERE id = ?1", [id.to_string()])? > 0)
}

const SUMMARY: &str = "SELECT s.id, s.base_url, s.user_id, u.name, s.immich_user_name, s.created_at \
                       FROM immich_sources s JOIN users u ON u.id = s.user_id";

/// The source as admins see it.
pub fn summary(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<ImmichSource>> {
    conn.query_row(&format!("{SUMMARY} WHERE s.id = ?1"), [id.to_string()], summary_row).optional()
}

/// Every source, oldest first, like [`summary`].
pub fn summaries(conn: &Connection) -> rusqlite::Result<Vec<ImmichSource>> {
    let mut statement = conn.prepare(&format!("{SUMMARY} ORDER BY s.id"))?;
    statement.query_map([], summary_row)?.collect()
}

fn summary_row(row: &Row<'_>) -> rusqlite::Result<ImmichSource> {
    Ok(ImmichSource {
        id: uuid(row, 0)?,
        base_url: row.get(1)?,
        user: LibraryMember { id: uuid(row, 2)?, name: row.get(3)? },
        immich_user_name: row.get(4)?,
        created_at: time(row, 5)?,
    })
}
