//! Corrections of the capture time and the location of assets. A corrected value is stored with the asset and marked
//! fixed, so it wins over the files and stays when they are read again. What the files say is kept in the resources,
//! which is where a reset takes it from.
//!
//! Each correction remembers what it replaced under its command, until the command is pruned.

use axum::http::StatusCode;
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::FILE_CAPTURE;
use super::{next_seq, uuid};
use crate::error::Error;

/// 1800-01-01, before the first photograph.
const EARLIEST: i64 = -5_364_662_400;
/// How far a capture time may be ahead of the server's clock: the wall clock is up to 14 hours ahead of UTC.
const AHEAD: i64 = 24 * 60 * 60;

/// What a correction changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Capture,
    Location,
}

impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Location => "location",
        }
    }
}

/// A corrected capture time: local seconds as if in UTC, and the UTC offset when it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub local: i64,
    pub nanos: u32,
    pub offset: Option<i32>,
}

pub fn plausible(local: i64, now: i64) -> bool {
    (EARLIEST..=now + AHEAD).contains(&local)
}

pub fn set_capture(conn: &Connection, command: Uuid, assets: &[Uuid], moment: Moment, now: i64) -> Result<(), Error> {
    if !plausible(moment.local, now) {
        return Err(Error::bad_request("invalid_capture_time", "a capture time is from 1800 to tomorrow"));
    }
    let seq = remember(conn, command, assets, Field::Capture)?;
    for &asset in assets {
        store_capture(conn, asset, moment, seq)?;
    }
    Ok(())
}

pub fn shift_capture(conn: &Connection, command: Uuid, assets: &[Uuid], seconds: i64, now: i64) -> Result<(), Error> {
    let mut moments = moments(conn, assets)?;
    let mut implausible = Vec::new();
    for (asset, moment) in &mut moments {
        match moment.local.checked_add(seconds).filter(|&local| plausible(local, now)) {
            Some(local) => moment.local = local,
            None => implausible.push(*asset),
        }
    }
    if !implausible.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::BAD_REQUEST,
            code: "invalid_capture_time",
            message: "some assets would be taken before 1800 or after tomorrow",
            asset_ids: implausible,
        });
    }
    let seq = remember(conn, command, assets, Field::Capture)?;
    for (asset, moment) in moments {
        store_capture(conn, asset, moment, seq)?;
    }
    Ok(())
}

pub fn set_offset(conn: &Connection, command: Uuid, assets: &[Uuid], offset: i32) -> Result<(), Error> {
    let moments = moments(conn, assets)?;
    let seq = remember(conn, command, assets, Field::Capture)?;
    for (asset, moment) in moments {
        store_capture(conn, asset, Moment { offset: Some(offset), ..moment }, seq)?;
    }
    Ok(())
}

pub fn reset_capture(conn: &Connection, command: Uuid, assets: &[Uuid]) -> rusqlite::Result<()> {
    let seq = remember(conn, command, assets, Field::Capture)?;
    for &asset in assets {
        release_capture(conn, asset, seq)?;
    }
    Ok(())
}

/// Sets where the assets were taken, in degrees; `None` leaves them without a location.
pub fn set_location(
    conn: &Connection,
    command: Uuid,
    assets: &[Uuid],
    position: Option<(f64, f64)>,
) -> rusqlite::Result<()> {
    let seq = remember(conn, command, assets, Field::Location)?;
    let (latitude, longitude) = position.unzip();
    for &asset in assets {
        store_location(conn, asset, (latitude, longitude, None), seq)?;
    }
    Ok(())
}

pub fn reset_location(conn: &Connection, command: Uuid, assets: &[Uuid]) -> rusqlite::Result<()> {
    let seq = remember(conn, command, assets, Field::Location)?;
    for &asset in assets {
        release_location(conn, asset, seq)?;
    }
    Ok(())
}

/// Undoes the correction `user` made with `command` for the assets they still see, those in the trash included, and
/// returns what it had changed. An asset corrected again since keeps that; undoing the later correction then leads back
/// to before this one.
pub fn undo(conn: &Connection, user: Uuid, command: Uuid) -> Result<Field, Error> {
    let mut statement = conn.prepare(
        "SELECT r.asset_id, r.field, r.fixed, \
           (SELECT l.command_id FROM replaced_corrections l \
            WHERE l.asset_id = r.asset_id AND l.field = r.field AND l.seq > r.seq ORDER BY l.seq LIMIT 1) \
         FROM replaced_corrections r JOIN commands c ON c.id = r.command_id \
         JOIN assets a ON a.id = r.asset_id \
         JOIN library_members m ON m.library_id = a.library_id AND m.user_id = c.user_id \
         WHERE r.command_id = ?1 AND c.user_id = ?2",
    )?;
    let replaced = statement
        .query_map((command.to_string(), user.to_string()), |row| {
            let field: String = row.get(1)?;
            let field = match field.as_str() {
                "capture" => Field::Capture,
                "location" => Field::Location,
                _ => return Err(super::unknown(1, &field)),
            };
            Ok((uuid(row, 0)?, field, row.get::<_, bool>(2)?, row.get::<_, Option<String>>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let Some(&(_, field, ..)) = replaced.first() else {
        return Err(Error::not_found("correction_not_found"));
    };
    let seq = next_seq(conn)?;
    for (asset, field, fixed, later) in replaced {
        match (later, field, fixed) {
            (Some(later), ..) => {
                conn.execute(
                    "UPDATE replaced_corrections SET (fixed, captured_local, captured_nanos, captured_offset, \
                       capture_source, latitude, longitude, altitude) = \
                       (SELECT fixed, captured_local, captured_nanos, captured_offset, capture_source, latitude, \
                          longitude, altitude FROM replaced_corrections WHERE command_id = ?1 AND asset_id = ?2) \
                     WHERE command_id = ?3 AND asset_id = ?2",
                    (command.to_string(), asset.to_string(), later),
                )?;
            }
            (None, Field::Capture, true) => {
                conn.execute(
                    "UPDATE assets SET capture_fixed = 1, seq = ?3, \
                       (captured_local, captured_nanos, captured_offset, capture_source) = \
                       (SELECT captured_local, captured_nanos, captured_offset, capture_source \
                        FROM replaced_corrections WHERE command_id = ?1 AND asset_id = ?2) \
                     WHERE id = ?2",
                    (command.to_string(), asset.to_string(), seq),
                )?;
            }
            (None, Field::Location, true) => {
                let position = conn.query_row(
                    "SELECT latitude, longitude, altitude FROM replaced_corrections \
                     WHERE command_id = ?1 AND asset_id = ?2",
                    (command.to_string(), asset.to_string()),
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
                store_location(conn, asset, position, seq)?;
            }
            (None, Field::Capture, false) => release_capture(conn, asset, seq)?,
            (None, Field::Location, false) => release_location(conn, asset, seq)?,
        }
        conn.execute(
            "DELETE FROM replaced_corrections WHERE command_id = ?1 AND asset_id = ?2",
            (command.to_string(), asset.to_string()),
        )?;
    }
    Ok(field)
}

/// Lets an earlier correction no longer be undone, as when a merge takes over another value.
pub fn forget(conn: &Connection, asset: Uuid, field: Field) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM replaced_corrections WHERE asset_id = ?1 AND field = ?2",
        (asset.to_string(), field.name()),
    )?;
    Ok(())
}

/// Remembers what `command` replaces and returns the sequence number for its changes.
fn remember(conn: &Connection, command: Uuid, assets: &[Uuid], field: Field) -> rusqlite::Result<i64> {
    let seq = next_seq(conn)?;
    let mut statement = conn.prepare(match field {
        Field::Capture => {
            "INSERT INTO replaced_corrections (command_id, asset_id, field, seq, fixed, captured_local, \
               captured_nanos, captured_offset, capture_source) \
             SELECT ?1, id, ?2, ?3, capture_fixed, iif(capture_fixed, captured_local, NULL), \
               iif(capture_fixed, captured_nanos, NULL), iif(capture_fixed, captured_offset, NULL), \
               iif(capture_fixed, capture_source, NULL) \
             FROM assets WHERE id = ?4"
        }
        Field::Location => {
            "INSERT INTO replaced_corrections (command_id, asset_id, field, seq, fixed, latitude, longitude, altitude) \
             SELECT ?1, id, ?2, ?3, location_fixed, latitude, longitude, altitude FROM assets WHERE id = ?4"
        }
    })?;
    for asset in assets {
        statement.execute((command.to_string(), field.name(), seq, asset.to_string()))?;
    }
    Ok(seq)
}

/// The capture times of the assets; refused with `no_capture_time` when some have none.
fn moments(conn: &Connection, assets: &[Uuid]) -> Result<Vec<(Uuid, Moment)>, Error> {
    let mut statement =
        conn.prepare("SELECT captured_local, captured_nanos, captured_offset FROM assets WHERE id = ?1")?;
    let (mut moments, mut without) = (Vec::with_capacity(assets.len()), Vec::new());
    for &asset in assets {
        let moment = statement.query_row([asset.to_string()], |row| {
            let Some(local) = row.get(0)? else { return Ok(None) };
            Ok(Some(Moment { local, nanos: row.get(1)?, offset: row.get(2)? }))
        })?;
        match moment {
            Some(moment) => moments.push((asset, moment)),
            None => without.push(asset),
        }
    }
    if without.is_empty() {
        Ok(moments)
    } else {
        Err(Error::Assets {
            status: StatusCode::CONFLICT,
            code: "no_capture_time",
            message: "some assets have no capture time",
            asset_ids: without,
        })
    }
}

/// Gives the asset a capture time from elsewhere than its files, as when Google knows it. There is no command to
/// undo; a reset leads back to the files. Returns whether the time is plausible.
pub fn fill_capture(conn: &Connection, asset: Uuid, moment: Moment, now: i64) -> rusqlite::Result<bool> {
    let plausible = plausible(moment.local, now);
    if plausible {
        store_capture(conn, asset, moment, next_seq(conn)?)?;
    }
    Ok(plausible)
}

/// Gives the asset a location from elsewhere than its files.
pub fn fill_location(
    conn: &Connection,
    asset: Uuid,
    latitude: f64,
    longitude: f64,
    altitude: Option<f64>,
) -> rusqlite::Result<()> {
    store_location(conn, asset, (Some(latitude), Some(longitude), altitude), next_seq(conn)?)
}

fn store_capture(conn: &Connection, asset: Uuid, moment: Moment, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE assets SET captured_local = ?2, captured_nanos = ?3, captured_offset = ?4, \
           capture_source = iif(?4 IS NULL, 'local', 'offset'), capture_fixed = 1, seq = ?5 WHERE id = ?1",
        (asset.to_string(), moment.local, moment.nanos, moment.offset, seq),
    )?;
    Ok(())
}

/// Lets the files decide the capture time again.
fn release_capture(conn: &Connection, asset: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        &format!(
            "UPDATE assets SET capture_fixed = 0, seq = ?2, \
           (captured_local, captured_nanos, captured_offset, capture_source) = \
           (SELECT {FILE_CAPTURE} FROM resources p WHERE p.id = assets.primary_resource_id) \
         WHERE id = ?1 AND capture_fixed = 1"
        ),
        (asset.to_string(), seq),
    )?;
    Ok(())
}

/// Fixes the location as latitude, longitude and altitude. The place goes with the old one until it is looked up.
fn store_location(
    conn: &Connection,
    asset: Uuid,
    (latitude, longitude, altitude): (Option<f64>, Option<f64>, Option<f64>),
    seq: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE assets SET latitude = ?2, longitude = ?3, altitude = ?4, location_fixed = 1, place_id = NULL, \
           place_checked = 0, seq = ?5 WHERE id = ?1",
        (asset.to_string(), latitude, longitude, altitude, seq),
    )?;
    Ok(())
}

/// Lets the files decide the location again.
fn release_location(conn: &Connection, asset: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE assets SET latitude = NULL, longitude = NULL, altitude = NULL, location_fixed = 0, place_id = NULL, \
           place_checked = 0, seq = ?2 WHERE id = ?1 AND location_fixed = 1",
        (asset.to_string(), seq),
    )?;
    Ok(())
}
