//! The tables of imported looks, by the hash of their bytes. They live as long as a preset or an edit in the history of
//! a photo uses them.

use elea_color::Cube;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::sight::{hidden_by, in_library_of, join_seen_by};
use super::unsigned;
use crate::storage::Sha256;

pub fn insert(conn: &Connection, cube: &Cube) -> rusqlite::Result<String> {
    let bytes = cube.to_bytes();
    let sha256 = Sha256::of(&bytes).to_string();
    conn.execute("INSERT OR IGNORE INTO luts (sha256, content) VALUES (?1, ?2)", (&sha256, bytes))?;
    Ok(sha256)
}

pub fn find(conn: &Connection, sha256: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    conn.query_row("SELECT content FROM luts WHERE sha256 = ?1", [sha256], |row| row.get(0)).optional()
}

/// The hashes of the tables that a photo has or had.
pub fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<String>> {
    conn.prepare(
        "SELECT DISTINCT l.sha256 FROM edit_history_luts l JOIN edit_history h ON h.id = l.entry_id \
         WHERE h.asset_id = ?1 ORDER BY l.sha256",
    )?
    .query_map([asset.to_string()], |row| row.get(0))?
    .collect()
}

/// Whether `user` has a preset with the table or sees a photo that has or had it.
pub fn is_visible(conn: &Connection, user: Uuid, sha256: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM presets WHERE lut_sha256 = ?1 AND user_id = ?2) \
               OR EXISTS (SELECT 1 FROM edit_history_luts l JOIN edit_history h ON h.id = l.entry_id \
                 JOIN assets a ON a.id = h.asset_id ",
            join_seen_by!("a", "?2"),
            " WHERE l.sha256 = ?1)",
        ),
        (sha256, user.to_string()),
        |row| row.get(0),
    )
}

/// Whether a photo that `user` hides has or had the table.
pub fn is_hidden(conn: &Connection, user: Uuid, sha256: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM edit_history_luts l JOIN edit_history h ON h.id = l.entry_id \
               JOIN assets a ON a.id = h.asset_id ",
            in_library_of!("a.library_id", "?2"),
            " WHERE l.sha256 = ?1 AND ",
            hidden_by!("a.id", "?2"),
            ")",
        ),
        (sha256, user.to_string()),
        |row| row.get(0),
    )
}

/// How many bytes the tables of a user's presets take.
pub fn size_of_presets(conn: &Connection, user: Uuid) -> rusqlite::Result<i64> {
    conn.query_row(
        "SELECT ifnull(sum(length(content)), 0) FROM luts \
         WHERE sha256 IN (SELECT lut_sha256 FROM presets WHERE user_id = ?1)",
        [user.to_string()],
        |row| row.get(0),
    )
}

/// How many bytes the tables take that photos of `library` have or had.
pub fn size_in(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT ifnull(sum(length(content)), 0) FROM luts WHERE sha256 IN ( \
           SELECT l.sha256 FROM edit_history_luts l JOIN edit_history h ON h.id = l.entry_id \
             JOIN assets a ON a.id = h.asset_id WHERE a.library_id = ?1)",
        [library.to_string()],
        |row| unsigned(0, row.get(0)?),
    )
}

/// Forgets the tables nothing uses any more.
pub fn prune(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM luts WHERE NOT EXISTS (SELECT 1 FROM presets p WHERE p.lut_sha256 = luts.sha256) \
           AND NOT EXISTS (SELECT 1 FROM edit_history_luts l WHERE l.sha256 = luts.sha256)",
        [],
    )
}
