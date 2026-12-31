//! What a photo's edits were, for good. Going back to an earlier one is a new edit; only an undo marks one, and even
//! that stays.

use elea_color::{Base, leave_light};
use elea_protocol::{EditAction, EditAuthor, EditHistory, EditHistoryEntry, EditStep, EditStyle, PhotoEdit};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{Shown, json, optional, steps};
use crate::db::{assets::optional_uuid, sight::join_seen_by, time, unsigned, uuid};

/// The most steps kept of a photo. Beyond that earlier edits lose some of theirs, never what was saved.
const MAX_STEPS: i64 = 1000;

/// Who edits photos, when, and by which command.
#[derive(Debug, Clone, Copy)]
pub struct Author {
    pub user: Uuid,
    pub command: Uuid,
    pub now: i64,
}

/// What an entry says besides the settings.
#[derive(Debug, Clone, Copy)]
pub struct Change<'a> {
    pub action: EditAction,
    pub name: Option<&'a str>,
    /// The last one is what is saved; a single one says nothing more.
    pub steps: &'a [EditStep],
}

impl From<EditAction> for Change<'_> {
    fn from(action: EditAction) -> Self {
        Self { action, name: None, steps: &[] }
    }
}

/// Adds that the photo is shown by `edit` from now on.
pub(super) fn append(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    change: Change<'_>,
    edit: Option<&Shown>,
) -> rusqlite::Result<()> {
    let steps = (change.steps.len() > 1).then(|| steps::pack(change.steps)).transpose().map_err(to_sql)?;
    conn.execute(
        "INSERT INTO edit_history (asset_id, command_id, user_id, created_at, action, name, settings, style, steps) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            asset.to_string(),
            by.command.to_string(),
            by.user.to_string(),
            by.now,
            serde_json::to_value(change.action).map_err(to_sql)?.as_str(),
            change.name.or(change.steps.last().and_then(|step| step.name.as_deref()).filter(|_| steps.is_none())),
            edit.map(|edit| json(&edit.settings)).transpose()?,
            edit.and_then(|edit| edit.style.as_ref()).map(json).transpose()?,
            &steps,
        ),
    )?;
    let entry = conn.last_insert_rowid();
    let edits = change.steps.iter().map(|step| (&step.edit, &step.style));
    let settings = edits
        .chain(edit.map(|edit| (&edit.settings, &edit.style)))
        .flat_map(|(edit, style)| style.iter().flat_map(EditStyle::all).chain([&edit.adjustments]));
    for lut in settings.filter_map(|settings| settings.look.as_ref()?.lut.as_deref()) {
        conn.execute("INSERT OR IGNORE INTO edit_history_luts (entry_id, sha256) VALUES (?1, ?2)", (entry, lut))?;
    }
    if steps.is_some() { thin(conn, asset) } else { Ok(()) }
}

/// Takes every other step out of the earlier edit with the most of them, until there are few enough.
fn thin(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    loop {
        let count: i64 = conn.query_row(
            "SELECT ifnull(sum(json_array_length(steps)), 0) FROM edit_history WHERE asset_id = ?1",
            [asset.to_string()],
            |row| row.get(0),
        )?;
        if count <= MAX_STEPS {
            return Ok(());
        }
        let (entry, packed): (i64, String) = conn.query_row(
            "SELECT id, steps FROM edit_history WHERE asset_id = ?1 AND steps IS NOT NULL \
             ORDER BY id = (SELECT max(id) FROM edit_history WHERE asset_id = ?1), json_array_length(steps) DESC, id LIMIT 1",
            [asset.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut kept = steps::unpack(&packed).map_err(|error| from_sql(1, error))?;
        steps::thin(&mut kept);
        let packed = (kept.len() > 1).then(|| steps::pack(&kept)).transpose().map_err(to_sql)?;
        conn.execute("UPDATE edit_history SET steps = ?1 WHERE id = ?2", (packed, entry))?;
    }
}

/// Marks what `user` did with `command` to photos they still see as undone and returns the photos with what they show
/// without it: the last edit that is left, be it from before or since. None when there is nothing left to undo.
pub(super) fn undo(conn: &Connection, user: Uuid, command: Uuid) -> rusqlite::Result<Vec<(Uuid, Option<Shown>)>> {
    let assets: Vec<Uuid> = conn
        .prepare(concat!(
            "UPDATE edit_history SET undone = 1 \
             WHERE command_id = ?1 AND user_id = ?2 AND NOT undone AND action <> 'undone' \
               AND EXISTS (SELECT 1 FROM assets a ",
            join_seen_by!("a", "?2"),
            " WHERE a.id = edit_history.asset_id) RETURNING asset_id",
        ))?
        .query_map((command.to_string(), user.to_string()), |row| uuid(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut left = conn.prepare(
        "SELECT settings, style FROM edit_history \
         WHERE asset_id = ?1 AND NOT undone AND action <> 'undone' ORDER BY id DESC LIMIT 1",
    )?;
    assets
        .into_iter()
        .map(|asset| {
            let edit = left.query_row([asset.to_string()], |row| shown(row, 0)).optional()?;
            Ok((asset, edit.flatten()))
        })
        .collect()
}

/// Whether `user` edited photos with `command` without changing any they still see: all of them were like that already,
/// or are gone. Whether one is deleted or only out of sight is not told.
pub(super) fn changed_nothing(conn: &Connection, user: Uuid, command: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM commands WHERE id = ?1 AND user_id = ?2 \
                 AND kind IN ('setPhotoEdit', 'adjustPhotos', 'turnPhotos', 'resetPhotoEdit')) \
               AND NOT EXISTS (SELECT 1 FROM edit_history h JOIN assets a ON a.id = h.asset_id ",
            join_seen_by!("a", "?2"),
            " WHERE h.command_id = ?1)",
        ),
        (command.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// The state whose settings are in the column `at`, and the style in the next.
fn shown(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Shown>> {
    optional(row, at)?.map(|settings| Ok(Shown { settings, style: optional(row, at + 1)? })).transpose()
}

pub(super) fn is_empty(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row("SELECT NOT EXISTS (SELECT 1 FROM edit_history WHERE asset_id = ?1)", [asset.to_string()], |row| {
        row.get(0)
    })
}

/// Gives `copy`, which has none, the history of `asset`, without the commands: an undo is of the photo it was made for.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO edit_history (asset_id, user_id, created_at, action, name, settings, style, steps, undone, version) \
         SELECT ?2, user_id, created_at, action, name, settings, style, steps, undone, version FROM edit_history \
         WHERE asset_id = ?1 ORDER BY id",
        (asset.to_string(), copy.to_string()),
    )?;
    conn.execute(
        "WITH numbered AS ( \
           SELECT id, asset_id, row_number() OVER (PARTITION BY asset_id ORDER BY id) AS place \
           FROM edit_history WHERE asset_id IN (?1, ?2)) \
         INSERT INTO edit_history_luts (entry_id, sha256) SELECT c.id, l.sha256 \
         FROM numbered c JOIN numbered o ON o.place = c.place JOIN edit_history_luts l ON l.entry_id = o.id \
         WHERE o.asset_id = ?1 AND c.asset_id = ?2",
        (asset.to_string(), copy.to_string()),
    )?;
    Ok(())
}

/// Has all states of a photo start from the camera's picture instead of sensor data. Returns whether one did not.
pub(super) fn on_picture(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    let mut changed = false;
    let mut entries = conn.prepare("SELECT id, settings, style, steps FROM edit_history WHERE asset_id = ?1")?;
    let entries = entries.query_map([asset.to_string()], |row| {
        let steps = row.get::<_, Option<String>>(3)?.map(|steps| steps::unpack(&steps)).transpose();
        Ok((row.get::<_, i64>(0)?, shown(row, 1)?, steps.map_err(|error| from_sql(3, error))?.unwrap_or_default()))
    })?;
    let is_on_light = |edit: &PhotoEdit| Base::of(edit) == Base::Light;
    for (entry, shown, mut steps) in entries.collect::<rusqlite::Result<Vec<_>>>()? {
        if let Some(shown) = shown.filter(|shown| is_on_light(&shown.settings)) {
            changed = true;
            let Shown { settings, style } = shown.on_picture();
            conn.execute(
                "UPDATE edit_history SET settings = ?2, style = ?3 WHERE id = ?1",
                (entry, json(&settings)?, style.as_ref().map(json).transpose()?),
            )?;
        }
        if steps.iter().any(|step| is_on_light(&step.edit)) {
            changed = true;
            for step in &mut steps {
                leave_light(&mut step.edit, step.style.as_mut());
            }
            let packed = steps::pack(&steps).map_err(to_sql)?;
            conn.execute("UPDATE edit_history SET steps = ?2 WHERE id = ?1", (entry, packed))?;
        }
    }
    Ok(changed)
}

/// How many states the histories of the photos in `library` hold, steps included.
pub fn states_in(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT count(*) + ifnull(sum(json_array_length(h.steps)), 0) FROM edit_history h \
         JOIN assets a ON a.id = h.asset_id WHERE a.library_id = ?1",
        [library.to_string()],
        |row| unsigned(0, row.get(0)?),
    )
}

pub fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<EditHistory> {
    let mut statement = conn.prepare(
        "SELECT h.id, h.action, h.name, u.id, u.name, h.created_at, h.settings, h.steps, h.undone, h.style, h.version \
         FROM edit_history h LEFT JOIN users u ON u.id = h.user_id WHERE h.asset_id = ?1 ORDER BY h.id",
    )?;
    let entries = statement.query_map([asset.to_string()], |row| {
        let author = match optional_uuid(row, 3)? {
            Some(id) => Some(EditAuthor { id, name: row.get(4)? }),
            None => None,
        };
        let steps = match row.get::<_, Option<String>>(7)? {
            Some(steps) => steps::unpack(&steps).map_err(|error| from_sql(7, error))?,
            None => Vec::new(),
        };
        Ok(EditHistoryEntry {
            id: row.get(0)?,
            action: serde_json::from_value(row.get::<_, String>(1)?.into()).map_err(|error| from_sql(1, error))?,
            name: row.get(2)?,
            author,
            created_at: time(row, 5)?,
            edit: optional(row, 6)?,
            style: optional(row, 9)?,
            steps,
            undone: row.get(8)?,
            version: row.get(10)?,
        })
    })?;
    Ok(EditHistory { entries: entries.collect::<rusqlite::Result<_>>()? })
}

fn to_sql(error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(error.into())
}

fn from_sql(index: usize, error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into())
}
