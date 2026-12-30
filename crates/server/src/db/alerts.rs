//! What needs somebody's attention. An alert lasts as long as its state: people are told once when it begins and again
//! when it gets worse, and it goes when it is solved. A change stores its sequence number on the users it is for.

use elea_protocol::{Alert, AlertSubject, SpaceLevel};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::{optional_time, optional_uuid};
use super::devices::platform;
use super::{next_seq, time, uuid};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Space,
    Snapshot,
    Damage,
    SilentDevice,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Snapshot => "snapshot",
            Self::Damage => "damage",
            Self::SilentDevice => "silent_device",
        }
    }
}

/// The volume with the originals, as the subject of [`Kind::Space`].
pub const DATA: &str = "data";
/// The volume with the database when the originals are on another, as the subject of [`Kind::Space`].
pub const DATABASE: &str = "database";
/// A volume with derived files only, as the subject of [`Kind::Space`].
pub const DERIVED: &str = "derived";
/// The levels of [`Kind::Snapshot`].
pub const OVERDUE: u32 = 1;
pub const FAILED: u32 = 2;

/// Something that needs attention now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: Kind,
    pub subject: String,
    /// Whom it is for; every admin without one.
    pub user: Option<Uuid>,
    /// How bad it is; more is worse.
    pub level: u32,
}

/// The level of [`Kind::Space`] when the volume with the originals is out of reach.
pub const AWAY: u32 = 4;

/// The level of [`Kind::Space`].
pub fn space_level(level: SpaceLevel) -> u32 {
    match level {
        SpaceLevel::Enough => 0,
        SpaceLevel::Low => 1,
        SpaceLevel::DerivedWaits => 2,
        SpaceLevel::Full => 3,
    }
}

struct Stored {
    id: String,
    kind: String,
    subject: String,
    user: Option<Uuid>,
    level: u32,
    told_level: u32,
}

enum Change {
    Begin(Finding),
    Worse(Stored, Finding),
    /// The same alert at another level nobody needs to be told of.
    Shift(Stored, u32),
    Solved(Stored),
}

/// What has to change for the alerts to be those of `findings`. Nothing is known now about the `undecided`, which stay.
fn changes(conn: &Connection, findings: &[Finding], undecided: &[(Kind, &str)]) -> rusqlite::Result<Vec<Change>> {
    let mut statement = conn.prepare("SELECT id, kind, subject, user_id, level, told_level FROM alerts")?;
    let stored: Vec<Stored> = statement
        .query_map([], |row| {
            Ok(Stored {
                id: row.get(0)?,
                kind: row.get(1)?,
                subject: row.get(2)?,
                user: optional_uuid(row, 3)?,
                level: row.get(4)?,
                told_level: row.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut changes = Vec::new();
    let mut findings: Vec<Option<&Finding>> = findings.iter().map(Some).collect();
    for alert in stored {
        let is = |kind: Kind, subject: &str| kind.name() == alert.kind && subject == alert.subject;
        let found =
            findings.iter_mut().find_map(|finding| finding.take_if(|finding| is(finding.kind, &finding.subject)));
        match found {
            Some(finding) if finding.level > alert.told_level => changes.push(Change::Worse(alert, finding.clone())),
            Some(finding) if finding.level != alert.level => changes.push(Change::Shift(alert, finding.level)),
            Some(_) => {}
            None if undecided.iter().any(|&(kind, subject)| is(kind, subject)) => {}
            None => changes.push(Change::Solved(alert)),
        }
    }
    changes.extend(findings.into_iter().flatten().cloned().map(Change::Begin));
    Ok(changes)
}

/// Whether [`settle`] would change anything.
pub fn is_settled(conn: &Connection, findings: &[Finding], undecided: &[(Kind, &str)]) -> rusqlite::Result<bool> {
    Ok(changes(conn, findings, undecided)?.is_empty())
}

/// Makes the alerts those of `findings`; the `undecided` stay as they are.
pub fn settle(conn: &Connection, findings: &[Finding], undecided: &[(Kind, &str)], now: i64) -> rusqlite::Result<()> {
    for change in changes(conn, findings, undecided)? {
        match change {
            Change::Begin(finding) => begin(conn, &finding, now)?,
            Change::Worse(alert, finding) => {
                delete(conn, &alert.id)?;
                begin(conn, &finding, now)?;
            }
            Change::Shift(alert, level) => {
                // Once damaged originals are dealt with, further damage is news again. Space that comes and goes is not.
                let told = if alert.kind == Kind::Damage.name() { level } else { alert.told_level };
                conn.execute("UPDATE alerts SET level = ?2, told_level = ?3 WHERE id = ?1", (&alert.id, level, told))?;
                tell(conn, alert.user)?;
            }
            Change::Solved(alert) => {
                delete(conn, &alert.id)?;
                tell(conn, alert.user)?;
            }
        }
    }
    Ok(())
}

fn begin(conn: &Connection, finding: &Finding, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO alerts (id, kind, subject, user_id, level, told_level, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
        (
            Uuid::now_v7().to_string(),
            finding.kind.name(),
            &finding.subject,
            finding.user.map(|user| user.to_string()),
            finding.level,
            now,
        ),
    )?;
    tell(conn, finding.user)
}

fn delete(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM alerts WHERE id = ?1", [id])?;
    Ok(())
}

/// Has the clients of `user`, or of every admin, look at their notices again.
fn tell(conn: &Connection, user: Option<Uuid>) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET notices_seq = ?1 WHERE CASE WHEN ?2 IS NULL THEN is_admin ELSE id = ?2 END",
        (next_seq(conn)?, user.map(|user| user.to_string())),
    )?;
    Ok(())
}

pub fn exists(conn: &Connection, kind: Kind, subject: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM alerts WHERE kind = ?1 AND subject = ?2)",
        (kind.name(), subject),
        |row| row.get(0),
    )
}

/// Ends the alert that `device` is silent, if there is one.
pub fn end_silent(conn: &Connection, device: Uuid) -> rusqlite::Result<()> {
    let ended = conn
        .query_row(
            "DELETE FROM alerts WHERE kind = ?1 AND subject = ?2 RETURNING user_id",
            (Kind::SilentDevice.name(), device.to_string()),
            |row| optional_uuid(row, 0),
        )
        .optional()?;
    ended.map_or(Ok(()), |user| tell(conn, user))
}

/// The alerts of the user `?1`.
const OWN: &str =
    "(a.user_id = ?1 OR a.user_id IS NULL AND EXISTS (SELECT 1 FROM users u WHERE u.id = ?1 AND u.is_admin))";

/// What needs `user`'s attention, newest first.
pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Alert>> {
    let mut statement = conn.prepare(&format!(
        "SELECT a.id, a.created_at, s.seen_at, a.kind, a.subject, a.level, d.id, d.name, d.platform, d.last_seen_at \
         FROM alerts a LEFT JOIN alerts_seen s ON s.alert_id = a.id AND s.user_id = ?1 \
         LEFT JOIN devices d ON a.kind = 'silent_device' AND d.id = a.subject \
         WHERE {OWN} ORDER BY a.created_at DESC, a.id DESC"
    ))?;
    statement
        .query_map([user.to_string()], |row| {
            Ok(Alert {
                id: uuid(row, 0)?,
                created_at: time(row, 1)?,
                seen_at: optional_time(row, 2)?,
                about: subject(row)?,
            })
        })?
        .collect()
}

fn subject(row: &Row<'_>) -> rusqlite::Result<AlertSubject> {
    let kind: String = row.get(3)?;
    let level: u32 = row.get(5)?;
    Ok(match kind.as_str() {
        "space" => AlertSubject::Space {
            level: match level {
                1 => SpaceLevel::Low,
                2 => SpaceLevel::DerivedWaits,
                _ => SpaceLevel::Full,
            },
            originals: row.get::<_, String>(4)? == DATA,
            database: row.get::<_, String>(4)? == DATABASE,
            away: level == AWAY,
        },
        "snapshot" if level == OVERDUE => AlertSubject::SnapshotOverdue,
        "snapshot" => AlertSubject::SnapshotFailed,
        "damage" => AlertSubject::Damage { originals: level },
        "silent_device" => AlertSubject::SilentDevice {
            device_id: uuid(row, 6)?,
            name: row.get(7)?,
            platform: platform(row, 8)?,
            last_seen_at: time(row, 9)?,
        },
        _ => return Err(super::unknown(3, &kind)),
    })
}

/// Whether `alert` is one of `user`'s.
pub fn is_own(conn: &Connection, user: Uuid, alert: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM alerts a WHERE a.id = ?2 AND {OWN})"),
        (user.to_string(), alert.to_string()),
        |row| row.get(0),
    )
}

/// Marks `alert` as seen by `user`; returns whether it was not before.
pub fn mark_seen(conn: &Connection, user: Uuid, alert: Uuid, now: i64) -> rusqlite::Result<bool> {
    let marked = conn.execute(
        "INSERT OR IGNORE INTO alerts_seen (alert_id, user_id, seen_at) VALUES (?1, ?2, ?3)",
        (alert.to_string(), user.to_string(), now),
    )?;
    Ok(marked > 0)
}
