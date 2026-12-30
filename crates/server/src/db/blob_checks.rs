use elea_protocol::{IntegrityProblem, OriginalProblem};
use rusqlite::Connection;

use super::{time, unsigned};
use crate::storage::Sha256;

/// An original due for the scrub.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Due {
    pub sha256: Sha256,
    pub size: u64,
}

/// The originals read longest ago, never read ones first, until their sizes reach `bytes`; at least one.
pub fn due(conn: &Connection, bytes: u64) -> rusqlite::Result<Vec<Due>> {
    let mut statement = conn.prepare(
        "SELECT b.sha256, b.size FROM blobs b LEFT JOIN blob_checks c ON c.sha256 = b.sha256 \
         ORDER BY c.checked_at IS NOT NULL, c.checked_at, b.sha256",
    )?;
    let mut rows = statement.query([])?;
    let (mut due, mut total) = (Vec::new(), 0_u64);
    while total < bytes
        && let Some(row) = rows.next()?
    {
        let size = unsigned(1, row.get(1)?)?;
        due.push(Due { sha256: super::assets::sha256(row, 0)?, size });
        total = total.saturating_add(size);
    }
    Ok(due)
}

/// The originals that were missing when they were looked for last.
pub fn missing(conn: &Connection) -> rusqlite::Result<Vec<Due>> {
    let mut statement = conn.prepare(
        "SELECT b.sha256, b.size FROM blobs b JOIN blob_checks c ON c.sha256 = b.sha256 \
         WHERE c.problem = 'missing' ORDER BY b.sha256",
    )?;
    let missing = statement
        .query_map([], |row| Ok(Due { sha256: super::assets::sha256(row, 0)?, size: unsigned(1, row.get(1)?)? }))?;
    missing.collect()
}

/// The size of all originals together.
pub fn total_size(conn: &Connection) -> rusqlite::Result<u64> {
    unsigned(0, conn.query_row("SELECT coalesce(sum(size), 0) FROM blobs", [], |row| row.get(0))?)
}

/// Forgets a problem with an original whose bytes arrived again.
pub fn repaired(conn: &Connection, sha256: Sha256, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE blob_checks SET problem = NULL, checked_at = ?2, verified_at = ?2 \
         WHERE sha256 = ?1 AND problem IS NOT NULL",
        (sha256.to_string(), now),
    )?;
    Ok(())
}

/// Records a check; `problem` is `None` when the bytes matched.
pub fn record(conn: &Connection, sha256: Sha256, now: i64, problem: Option<OriginalProblem>) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO blob_checks (sha256, checked_at, verified_at, problem) \
         VALUES (?1, ?2, CASE WHEN ?3 IS NULL THEN ?2 END, ?3) \
         ON CONFLICT (sha256) DO UPDATE SET checked_at = excluded.checked_at, \
           verified_at = coalesce(excluded.verified_at, blob_checks.verified_at), problem = excluded.problem",
        (sha256.to_string(), now, problem.map(problem_name)),
    )?;
    Ok(())
}

/// How many originals there are, how many the scrub has read, and when it last read one.
pub fn counts(conn: &Connection) -> rusqlite::Result<(u64, u64, Option<i64>)> {
    let (originals, checked, last): (i64, i64, Option<i64>) = conn.query_row(
        "SELECT (SELECT count(*) FROM blobs), (SELECT count(*) FROM blob_checks), (SELECT max(checked_at) FROM blob_checks)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok((unsigned(0, originals)?, unsigned(1, checked)?, last))
}

pub fn problem_count(conn: &Connection) -> rusqlite::Result<u32> {
    conn.query_row(
        "SELECT count(*) FROM blob_checks c JOIN blobs b ON b.sha256 = c.sha256 WHERE c.problem IS NOT NULL",
        [],
        |row| row.get(0),
    )
}

/// The originals with a problem, in the order they were found.
pub fn problems(conn: &Connection) -> rusqlite::Result<Vec<IntegrityProblem>> {
    let mut statement = conn.prepare(
        "SELECT c.sha256, b.size, c.problem, c.checked_at, c.verified_at FROM blob_checks c \
         JOIN blobs b ON b.sha256 = c.sha256 WHERE c.problem IS NOT NULL ORDER BY c.checked_at, c.sha256",
    )?;
    statement
        .query_map([], |row| {
            let problem: String = row.get(2)?;
            Ok(IntegrityProblem {
                sha256: row.get(0)?,
                size: unsigned(1, row.get(1)?)?,
                problem: match problem.as_str() {
                    "missing" => OriginalProblem::Missing,
                    "wrong_size" => OriginalProblem::WrongSize,
                    "wrong_hash" => OriginalProblem::WrongHash,
                    "unreadable" => OriginalProblem::Unreadable,
                    _ => return Err(super::unknown(2, &problem)),
                },
                checked_at: time(row, 3)?,
                verified_at: row.get::<_, Option<i64>>(4)?.map(|_| time(row, 4)).transpose()?,
            })
        })?
        .collect()
}

/// The problem the scrub last found with the original, `ok` when it was intact, `unread` before it read it.
#[cfg(test)]
pub fn problem_of(conn: &Connection, sha256: Sha256) -> rusqlite::Result<String> {
    conn.query_row(
        "SELECT coalesce((SELECT coalesce(problem, 'ok') FROM blob_checks WHERE sha256 = ?1), 'unread')",
        [sha256.to_string()],
        |row| row.get(0),
    )
}

fn problem_name(problem: OriginalProblem) -> &'static str {
    match problem {
        OriginalProblem::Missing => "missing",
        OriginalProblem::WrongSize => "wrong_size",
        OriginalProblem::WrongHash => "wrong_hash",
        OriginalProblem::Unreadable => "unreadable",
    }
}
