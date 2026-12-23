//! What the server knows about the backups of its users' devices. A device backs up when it asks what to upload or
//! reports how far it is.

use elea_protocol::BackupReport;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::uuid;

const DAY: i64 = 24 * 60 * 60;
/// A device backs up regularly once it did on this many days, over at least this many seconds.
const REGULAR_DAYS: i64 = 5;
const REGULAR_FOR: i64 = 14 * DAY;
/// No device counts as silent earlier: three weeks of holidays without a network are nothing to worry about.
const SILENT_AFTER: i64 = 21 * DAY;
/// One that backs up rarely, such as a tablet in a drawer, may be silent for this many of its usual pauses.
const SILENT_PAUSES: i64 = 3;
/// Whoever replaces a phone uses the new one before the old one falls silent, or after it broke.
const REPLACED_BEFORE: i64 = 7 * DAY;

/// Notes that `device` backed up now, and so is used.
pub fn active(conn: &Connection, device: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO device_backups (device_id, first_at, last_at, active_days) VALUES (?1, ?2, ?2, 1) \
         ON CONFLICT (device_id) DO UPDATE SET last_at = max(last_at, ?2), unused_since = NULL, \
           active_days = active_days + (?2 / 86400 > last_at / 86400)",
        (device.to_string(), now),
    )?;
    Ok(())
}

/// When `device` last backed up, unless its owner says since that it is no longer used.
pub fn last_active(conn: &Connection, device: Uuid) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT last_at FROM device_backups WHERE device_id = ?1 AND unused_since IS NULL",
        [device.to_string()],
        |row| row.get(0),
    )
    .optional()
}

pub fn report(conn: &Connection, device: Uuid, report: &BackupReport, now: i64) -> rusqlite::Result<()> {
    active(conn, device, now)?;
    conn.execute(
        "UPDATE device_backups SET reported_at = ?2, waiting = ?3, failed = ?4, left_out = ?5 WHERE device_id = ?1",
        (device.to_string(), now, report.waiting, report.failed, report.left_out),
    )?;
    Ok(())
}

/// Sets whether `user` still uses `device`; false when it is not a device of theirs that backed up.
pub fn set_unused(conn: &Connection, user: Uuid, device: Uuid, unused: bool, now: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE device_backups SET unused_since = CASE WHEN ?3 THEN ifnull(unused_since, ?4) END \
         WHERE device_id = (SELECT id FROM devices WHERE id = ?1 AND user_id = ?2 AND revoked_at IS NULL)",
        (device.to_string(), user.to_string(), unused, now),
    )?;
    Ok(changed > 0)
}

/// The devices that backed up regularly and have not been heard from for a while, with their owners. Leaves out those
/// no longer used, and those whose owner backs up from a newer device of the same platform.
pub fn silent(conn: &Connection, now: i64) -> rusqlite::Result<Vec<(Uuid, Uuid)>> {
    let mut statement = conn.prepare(
        "SELECT d.id, d.user_id FROM device_backups b JOIN devices d ON d.id = b.device_id \
         JOIN users u ON u.id = d.user_id \
         WHERE d.revoked_at IS NULL AND u.disabled_at IS NULL AND b.unused_since IS NULL \
           AND b.active_days >= ?1 AND b.last_at - b.first_at >= ?2 \
           AND ?5 - max(d.last_seen_at, b.last_at) >= max(?3, ?4 * (b.last_at - b.first_at) / (b.active_days - 1)) \
           AND NOT EXISTS (SELECT 1 FROM devices n JOIN device_backups nb ON nb.device_id = n.id \
             WHERE n.user_id = d.user_id AND n.platform = d.platform AND n.id <> d.id AND n.revoked_at IS NULL \
               AND n.created_at > d.created_at AND n.created_at >= d.last_seen_at - ?6) \
         ORDER BY d.id",
    )?;
    statement
        .query_map((REGULAR_DAYS, REGULAR_FOR, SILENT_AFTER, SILENT_PAUSES, now, REPLACED_BEFORE), |row| {
            Ok((uuid(row, 0)?, uuid(row, 1)?))
        })?
        .collect()
}
