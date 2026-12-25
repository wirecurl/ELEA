//! The presets of each user. A photo takes over the settings of one, never a reference to it.

use elea_protocol::{Adjustments, Preset, PresetNote};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::{time, uuid};
use crate::error::Error;

const COLUMNS: &str = "id, name, group_name, adjustments, notes, created_at";

pub fn list(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Preset>> {
    conn.prepare(&format!(
        "SELECT {COLUMNS} FROM presets WHERE user_id = ?1 \
         ORDER BY group_name IS NULL, group_name COLLATE NOCASE, group_name, name COLLATE NOCASE, id"
    ))?
    .query_map([user.to_string()], preset)?
    .collect()
}

/// The settings of one of the user's presets.
pub fn adjustments(conn: &Connection, user: Uuid, id: Uuid) -> Result<Adjustments, Error> {
    conn.query_row(
        "SELECT adjustments FROM presets WHERE id = ?1 AND user_id = ?2",
        (id.to_string(), user.to_string()),
        |row| parsed(row, 0),
    )
    .optional()?
    .ok_or_else(not_found)
}

pub fn count(conn: &Connection, user: Uuid) -> rusqlite::Result<u32> {
    conn.query_row("SELECT count(*) FROM presets WHERE user_id = ?1", [user.to_string()], |row| row.get(0))
}

/// The user's presets of this name and group that set just this.
pub fn same(
    conn: &Connection,
    user: Uuid,
    name: &str,
    group: Option<&str>,
    adjustments: &Adjustments,
) -> rusqlite::Result<Vec<Preset>> {
    conn.prepare(&format!(
        "SELECT {COLUMNS} FROM presets WHERE user_id = ?1 AND name = ?2 AND group_name IS ?3 AND adjustments = ?4"
    ))?
    .query_map((user.to_string(), name, group, json(adjustments)?), preset)?
    .collect()
}

/// Changes what a preset does. Its look must stay the same: the LUT it refers to is not touched here.
pub fn replace(
    conn: &Connection,
    user: Uuid,
    id: Uuid,
    adjustments: &Adjustments,
    notes: &[PresetNote],
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE presets SET adjustments = ?3, notes = ?4 WHERE id = ?1 AND user_id = ?2",
        (id.to_string(), user.to_string(), json(adjustments)?, json(&notes)?),
    )?;
    Ok(())
}

pub fn insert(conn: &Connection, user: Uuid, preset: &Preset) -> rusqlite::Result<()> {
    let lut = preset.adjustments.look.as_ref().and_then(|look| look.lut.as_deref());
    conn.execute(
        "INSERT INTO presets (id, user_id, name, group_name, adjustments, notes, lut_sha256, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        (
            preset.id.to_string(),
            user.to_string(),
            &preset.name,
            &preset.group,
            json(&preset.adjustments)?,
            json(&preset.notes)?,
            lut,
            preset.created_at.unix_timestamp(),
        ),
    )?;
    Ok(())
}

pub fn rename(conn: &Connection, user: Uuid, id: Uuid, name: &str, group: Option<&str>) -> Result<Preset, Error> {
    conn.prepare(&format!(
        "UPDATE presets SET name = ?3, group_name = ?4 WHERE id = ?1 AND user_id = ?2 RETURNING {COLUMNS}"
    ))?
    .query_map((id.to_string(), user.to_string(), name, group), preset)?
    .next()
    .transpose()?
    .ok_or_else(not_found)
}

pub fn set_group(conn: &Connection, user: Uuid, ids: &[Uuid], group: Option<&str>) -> Result<(), Error> {
    let mut statement = conn.prepare("UPDATE presets SET group_name = ?3 WHERE id = ?1 AND user_id = ?2")?;
    for id in ids {
        if statement.execute((id.to_string(), user.to_string(), group))? == 0 {
            return Err(not_found());
        }
    }
    Ok(())
}

/// Deletes presets; those that are gone already are none to delete.
pub fn delete(conn: &Connection, user: Uuid, ids: &[Uuid]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("DELETE FROM presets WHERE id = ?1 AND user_id = ?2")?;
    for id in ids {
        statement.execute((id.to_string(), user.to_string()))?;
    }
    Ok(())
}

fn not_found() -> Error {
    Error::not_found("preset_not_found")
}

fn preset(row: &Row<'_>) -> rusqlite::Result<Preset> {
    Ok(Preset {
        id: uuid(row, 0)?,
        name: row.get(1)?,
        group: row.get(2)?,
        adjustments: parsed(row, 3)?,
        notes: parsed::<Vec<PresetNote>>(row, 4)?,
        created_at: time(row, 5)?,
    })
}

fn parsed<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    serde_json::from_str(row.get_ref(index)?.as_str()?)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}

fn json(value: &impl serde::Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
