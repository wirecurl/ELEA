use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;

/// A job taken from the queue to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claimed {
    pub id: Uuid,
    pub kind: String,
    pub payload: String,
    /// Including this run.
    pub attempts: u32,
}

/// Queues a job to run from `run_after` unless the same one is queued already; then it keeps the more urgent priority
/// and earlier start.
pub fn enqueue(
    conn: &Connection,
    kind: &str,
    payload: &str,
    priority: i64,
    run_after: i64,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO jobs (id, kind, payload, priority, state, run_after, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, 'queued', ?5, ?6, ?6) \
         ON CONFLICT (kind, payload) WHERE state = 'queued' DO UPDATE SET \
         priority = min(priority, excluded.priority), run_after = min(run_after, excluded.run_after), \
         updated_at = excluded.updated_at",
        (Uuid::now_v7().to_string(), kind, payload, priority, run_after, now),
    )?;
    Ok(())
}

/// Whether the work of the queued job `q` is running already. It waits for that run, so no two do the same at once.
const RUNS_ALREADY: &str =
    "EXISTS (SELECT 1 FROM jobs r WHERE (r.kind, r.payload) = (q.kind, q.payload) AND r.state = 'running')";

/// Which queued jobs may start.
#[derive(Debug, Clone)]
pub struct Eligible {
    /// Kinds of which none may.
    pub waiting: Vec<&'static str>,
    /// The priority of the least urgent ones that may.
    pub least: i64,
    /// Kinds with a bound of their own on top, of which none may without one.
    pub least_of_kinds: (&'static [&'static str], Option<i64>),
    /// The priority of the least urgent ones that may although their kind is paused.
    pub least_of_paused: i64,
}

/// Whether the queued job `q` is one of [`Eligible`], whose parameters are `?1` to `?5`, and not paused.
const ELIGIBLE: &str = "q.kind NOT IN (SELECT value FROM json_each(?1)) AND q.priority <= ?2 \
     AND (q.kind NOT IN (SELECT value FROM json_each(?3)) OR q.priority <= ?4) \
     AND (q.priority <= ?5 OR q.kind NOT IN (SELECT kind FROM paused_jobs))";

/// Marks the most urgent of the `eligible` jobs that may run now as running and returns it.
pub fn claim(conn: &Connection, eligible: &Eligible, now: i64) -> rusqlite::Result<Option<Claimed>> {
    let (kinds, least_of_kinds) = eligible.least_of_kinds;
    conn.query_row(
        &format!(
            "UPDATE jobs SET state = 'running', attempts = attempts + 1, updated_at = ?6 WHERE id = ( \
             SELECT id FROM jobs q WHERE state = 'queued' AND run_after <= ?6 AND {ELIGIBLE} AND NOT {RUNS_ALREADY} \
             ORDER BY priority, run_after, id LIMIT 1) \
             RETURNING id, kind, payload, attempts"
        ),
        (json(&eligible.waiting)?, eligible.least, json(kinds)?, least_of_kinds, eligible.least_of_paused, now),
        |row| Ok(Claimed { id: uuid(row, 0)?, kind: row.get(1)?, payload: row.get(2)?, attempts: row.get(3)? }),
    )
    .optional()
}

/// When the next of the `eligible` jobs may run, if any is queued that does not wait for a run of the same work.
pub fn next_run_after(conn: &Connection, eligible: &Eligible) -> rusqlite::Result<Option<i64>> {
    let (kinds, least_of_kinds) = eligible.least_of_kinds;
    conn.query_row(
        &format!("SELECT min(run_after) FROM jobs q WHERE state = 'queued' AND {ELIGIBLE} AND NOT {RUNS_ALREADY}"),
        (json(&eligible.waiting)?, eligible.least, json(kinds)?, least_of_kinds, eligible.least_of_paused),
        |row| row.get(0),
    )
}

fn json(kinds: &[&str]) -> rusqlite::Result<String> {
    serde_json::to_string(kinds).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// Deletes a finished job, and earlier failures of the same work, which it supersedes.
pub fn succeed(conn: &Connection, id: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM jobs WHERE id = ?1 OR (state = 'failed' AND (kind, payload) = (SELECT kind, payload FROM jobs WHERE id = ?1))",
        [id.to_string()],
    )?;
    Ok(())
}

/// Where the given work stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Waiting at this priority, perhaps to try again what `failed` before.
    Queued {
        priority: i64,
        failed: bool,
    },
    Running,
    /// Ran out of attempts.
    Failed,
    /// None of these: done, or never queued.
    Absent,
}

pub fn status(conn: &Connection, kind: &str, payload: &str) -> rusqlite::Result<Status> {
    let row: Option<(String, i64, bool)> = conn
        .query_row(
            "SELECT state, priority, attempts > 0 FROM jobs WHERE kind = ?1 AND payload = ?2 \
             ORDER BY state = 'queued' DESC, state = 'running' DESC LIMIT 1",
            (kind, payload),
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((state, priority, failed)) if state == "queued" => Status::Queued { priority, failed },
        Some((state, ..)) if state == "running" => Status::Running,
        Some(_) => Status::Failed,
        None => Status::Absent,
    })
}

/// Whether a job of one of `kinds` waits or runs.
pub fn any_open(conn: &Connection, kinds: &[&str]) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE kind IN (SELECT value FROM json_each(?1)) AND state != 'failed')",
        [json(kinds)?],
        |row| row.get(0),
    )
}

/// When the latest job of `kind` ran out of attempts, unless one succeeded since.
pub fn failed_at(conn: &Connection, kind: &str) -> rusqlite::Result<Option<i64>> {
    conn.query_row("SELECT max(updated_at) FROM jobs WHERE kind = ?1 AND state = 'failed'", [kind], |row| row.get(0))
}

/// Moves a queued job up to `priority` when it waits at a lower one.
pub fn raise(conn: &Connection, kind: &str, payload: &str, priority: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE jobs SET priority = ?3 WHERE kind = ?1 AND payload = ?2 AND state = 'queued' AND priority > ?3",
        (kind, payload, priority),
    )?;
    Ok(())
}

/// Removes the given work from the queue; a running copy finishes.
pub fn delete_queued(conn: &Connection, kind: &str, payload: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM jobs WHERE kind = ?1 AND payload = ?2 AND state = 'queued'", (kind, payload))?;
    Ok(())
}

/// Records a failed run: queued again from `retry_at`, or failed for good without one. When the same job was queued
/// again meanwhile, that one stands for the retry and this run is dropped.
pub fn fail(conn: &Connection, id: Uuid, error: &str, retry_at: Option<i64>, now: i64) -> rusqlite::Result<()> {
    let id = id.to_string();
    let Some(retry_at) = retry_at else {
        conn.execute(
            "UPDATE jobs SET state = 'failed', last_error = ?2, updated_at = ?3 WHERE id = ?1",
            (&id, error, now),
        )?;
        return Ok(());
    };
    let requeued = conn.execute(
        "UPDATE OR IGNORE jobs SET state = 'queued', run_after = ?3, last_error = ?2, updated_at = ?4 WHERE id = ?1",
        (&id, error, retry_at, now),
    )?;
    if requeued == 0 {
        conn.execute("DELETE FROM jobs WHERE id = ?1 AND state = 'running'", [&id])?;
    }
    Ok(())
}

/// How the jobs of one kind stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub kind: String,
    pub running: u64,
    pub queued: u64,
    pub failed: u64,
    /// The latest error a job ran out of attempts with, and when.
    pub last_failure: Option<(String, i64)>,
}

/// How the jobs of each kind stand of which there are any. Those that `timed` kinds queued for later do not count yet.
pub fn standings(conn: &Connection, timed: &[&str], now: i64) -> rusqlite::Result<Vec<Standing>> {
    // With a single max() SQLite takes the other columns from the row that has it.
    let mut failures = conn.prepare(
        "SELECT kind, max(updated_at), coalesce(last_error, '') FROM jobs WHERE state = 'failed' GROUP BY kind",
    )?;
    let mut last: HashMap<String, (String, i64)> =
        failures.query_map([], |row| Ok((row.get(0)?, (row.get(2)?, row.get(1)?))))?.collect::<Result<_, _>>()?;
    let mut counts = conn.prepare(
        "SELECT kind, count(*) FILTER (WHERE state = 'running'), count(*) FILTER (WHERE state = 'queued'), \
           count(*) FILTER (WHERE state = 'failed') \
         FROM jobs WHERE state != 'queued' OR kind NOT IN (SELECT value FROM json_each(?1)) OR run_after <= ?2 \
         GROUP BY kind",
    )?;
    counts
        .query_map((json(timed)?, now), |row| {
            let kind: String = row.get(0)?;
            let last_failure = last.remove(&kind);
            let count = |column| Ok::<_, rusqlite::Error>(row.get::<_, i64>(column)?.cast_unsigned());
            Ok(Standing { kind, running: count(1)?, queued: count(2)?, failed: count(3)?, last_failure })
        })?
        .collect()
}

/// Queues the jobs of `kinds` that ran out of attempts as if they were new. Of the same work only one is queued.
pub fn retry_failed(conn: &Connection, kinds: &[&str], now: i64) -> rusqlite::Result<()> {
    let kinds = json(kinds)?;
    conn.execute(
        "UPDATE OR IGNORE jobs SET state = 'queued', attempts = 0, last_error = NULL, run_after = ?2, updated_at = ?2 \
         WHERE state = 'failed' AND kind IN (SELECT value FROM json_each(?1))",
        (&kinds, now),
    )?;
    conn.execute("DELETE FROM jobs WHERE state = 'failed' AND kind IN (SELECT value FROM json_each(?1))", [&kinds])?;
    Ok(())
}

/// Lets no more jobs of `kinds` start but those somebody waits for.
pub fn pause(conn: &Connection, kinds: &[&str]) -> rusqlite::Result<()> {
    conn.execute("INSERT OR IGNORE INTO paused_jobs (kind) SELECT value FROM json_each(?1)", [json(kinds)?])?;
    Ok(())
}

pub fn resume(conn: &Connection, kinds: &[&str]) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM paused_jobs WHERE kind IN (SELECT value FROM json_each(?1))", [json(kinds)?])?;
    Ok(())
}

pub fn paused(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    conn.prepare("SELECT kind FROM paused_jobs")?.query_map([], |row| row.get(0))?.collect()
}

/// Puts a run that was stopped from outside back in the queue from `run_after`, without counting it as an attempt.
/// When the same job was queued again meanwhile, the stopped run is dropped instead.
pub fn release(conn: &Connection, id: Uuid, run_after: i64, now: i64) -> rusqlite::Result<()> {
    let id = id.to_string();
    let requeued = conn.execute(
        "UPDATE OR IGNORE jobs SET state = 'queued', attempts = attempts - 1, run_after = ?2, updated_at = ?3 WHERE id = ?1",
        (&id, run_after, now),
    )?;
    if requeued == 0 {
        conn.execute("DELETE FROM jobs WHERE id = ?1 AND state = 'running'", [&id])?;
    }
    Ok(())
}

/// Puts jobs that were running when the server stopped back in the queue; for jobs queued again meanwhile the
/// running copy is dropped. Their attempt counts, so a job that keeps crashing the server eventually fails.
pub fn requeue_running(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE OR IGNORE jobs SET state = 'queued', updated_at = ?1 WHERE state = 'running'", [now])?;
    conn.execute("DELETE FROM jobs WHERE state = 'running'", [])?;
    Ok(())
}
