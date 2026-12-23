use elea_protocol::{BackupReport, Device, DeviceBackup, DevicePlatform};
use rusqlite::{Connection, OptionalExtension, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use super::assets::optional_time;
use super::{time, uuid};
use crate::auth::token::TokenHash;

/// Stores a new device and returns its id.
pub fn create(
    conn: &Connection,
    token: TokenHash,
    user: Uuid,
    name: &str,
    platform: DevicePlatform,
    now: i64,
) -> rusqlite::Result<Uuid> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO devices (id, token_hash, user_id, name, platform, created_at, last_seen_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        (id.to_string(), token, user.to_string(), name, platform_name(platform), now),
    )?;
    Ok(id)
}

/// A device that is not revoked, and its enabled user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub id: Uuid,
    pub user: Uuid,
    pub is_admin: bool,
    pub last_seen_at: i64,
}

/// The device a token belongs to, unless it is revoked or its user is disabled.
pub fn find_live(conn: &Connection, token: TokenHash) -> rusqlite::Result<Option<Live>> {
    conn.query_row(
        "SELECT d.id, d.user_id, u.is_admin, d.last_seen_at FROM devices d JOIN users u ON u.id = d.user_id \
         WHERE d.token_hash = ?1 AND d.revoked_at IS NULL AND u.disabled_at IS NULL",
        [token],
        |row| Ok(Live { id: uuid(row, 0)?, user: uuid(row, 1)?, is_admin: row.get(2)?, last_seen_at: row.get(3)? }),
    )
    .optional()
}

/// Whether device `id` is not revoked and its user is enabled.
pub fn is_live(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM devices d JOIN users u ON u.id = d.user_id \
         WHERE d.id = ?1 AND d.revoked_at IS NULL AND u.disabled_at IS NULL)",
        [id.to_string()],
        |row| row.get(0),
    )
}

pub fn touch(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE devices SET last_seen_at = ?1 WHERE id = ?2", (now, id.to_string()))?;
    Ok(())
}

/// The user's devices that are not revoked, oldest first; `current` marks the one asking.
pub fn list(conn: &Connection, user: Uuid, current: Option<Uuid>) -> rusqlite::Result<Vec<Device>> {
    let mut statement = conn.prepare(
        "SELECT d.id, d.name, d.platform, d.created_at, d.last_seen_at, b.last_at, b.reported_at, b.waiting, b.failed, \
           b.left_out, b.unused_since IS NOT NULL, \
           EXISTS (SELECT 1 FROM alerts a WHERE a.kind = 'silent_device' AND a.subject = d.id) \
         FROM devices d LEFT JOIN device_backups b ON b.device_id = d.id \
         WHERE d.user_id = ?1 AND d.revoked_at IS NULL ORDER BY d.id",
    )?;
    statement.query_map([user.to_string()], |row| device(row, current))?.collect()
}

fn device(row: &Row<'_>, current: Option<Uuid>) -> rusqlite::Result<Device> {
    let id = uuid(row, 0)?;
    Ok(Device {
        id,
        name: row.get(1)?,
        platform: platform(row, 2)?,
        created_at: time(row, 3)?,
        last_seen_at: time(row, 4)?,
        current: current == Some(id),
        backup: optional_time(row, 5)?.map(|active_at| backup(row, active_at)).transpose()?,
    })
}

fn backup(row: &Row<'_>, active_at: OffsetDateTime) -> rusqlite::Result<DeviceBackup> {
    let report = match row.get::<_, Option<i64>>(6)? {
        Some(_) => Some(BackupReport { waiting: row.get(7)?, failed: row.get(8)?, left_out: row.get(9)? }),
        None => None,
    };
    Ok(DeviceBackup { active_at, report, unused: row.get(10)?, silent: row.get(11)? })
}

/// Revokes a device that is not revoked yet. Without `owner` (an admin asking) any user's device qualifies.
/// Returns whether one was revoked.
pub fn revoke(conn: &Connection, id: Uuid, owner: Option<Uuid>, now: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE devices SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL AND (?3 IS NULL OR user_id = ?3)",
        (now, id.to_string(), owner.map(|owner| owner.to_string())),
    )?;
    Ok(changed > 0)
}

/// Revokes every device of `user`.
pub fn revoke_all(conn: &Connection, user: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE devices SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
        (now, user.to_string()),
    )?;
    Ok(())
}

fn platform_name(platform: DevicePlatform) -> &'static str {
    match platform {
        DevicePlatform::Ios => "ios",
        DevicePlatform::Android => "android",
        DevicePlatform::Macos => "macos",
        DevicePlatform::Windows => "windows",
        DevicePlatform::Linux => "linux",
    }
}

pub(super) fn platform(row: &Row<'_>, index: usize) -> rusqlite::Result<DevicePlatform> {
    let name: String = row.get(index)?;
    match name.as_str() {
        "ios" => Ok(DevicePlatform::Ios),
        "android" => Ok(DevicePlatform::Android),
        "macos" => Ok(DevicePlatform::Macos),
        "windows" => Ok(DevicePlatform::Windows),
        "linux" => Ok(DevicePlatform::Linux),
        _ => Err(rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("unknown platform {name}").into(),
        )),
    }
}
