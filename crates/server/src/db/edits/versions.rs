//! States of a photo that are kept under names. A name is a mark on an entry of the history, which keeps every state
//! anyway: taking the name away loses nothing. A state has one name, and a name one state.

use elea_protocol::{MAX_VERSIONS, PhotoEdit, PhotoVersion, VersionNames, VersionRefusal};
use rusqlite::Connection;
use uuid::Uuid;

use super::history::Author;
use super::{Shown, optional, parsed};
use crate::db::{assets::touch, sight::join_seen_by, uuid};
use crate::error::Error;
use crate::validate;

/// An entry of the history that shows an edit.
struct State {
    entry: i64,
    name: Option<String>,
    shown: Shown,
}

pub fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<PhotoVersion>> {
    conn.prepare(
        "SELECT version, settings, style FROM edit_history WHERE asset_id = ?1 AND version IS NOT NULL ORDER BY id",
    )?
    .query_map([asset.to_string()], |row| {
        Ok(PhotoVersion { name: row.get(0)?, edit: parsed(row, 1)?, style: optional(row, 2)? })
    })?
    .collect()
}

/// Keeps what a photo shows since `by` saved it, and what it showed `before`, under `names`. Says why not if it does not
/// keep the first; the second has to stand back for every other name.
pub(super) fn keep_saved(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    names: &VersionNames,
    before: Option<&Shown>,
) -> rusqlite::Result<Option<VersionRefusal>> {
    let Some(now) = super::current(conn, asset)? else { return Ok(Some(VersionRefusal::Original)) };
    let Ok(name) = validate::version_name(&names.name) else { return Ok(Some(VersionRefusal::InvalidName)) };
    let states = states(conn, asset)?;
    let unnamed =
        before.filter(|before| !is_same(before, &now) && !states.iter().any(|state| state.is_kept_as(before)));
    if let Some(refusal) = name_state(conn, by, asset, &states, &name, &now)? {
        return Ok(Some(refusal.into()));
    }
    let earlier = names.earlier.as_deref().and_then(|earlier| validate::version_name(earlier).ok());
    if let (Some(before), Some(earlier)) = (unnamed, earlier) {
        let states = self::states(conn, asset)?;
        if !states.iter().any(|state| state.name.as_ref() == Some(&earlier)) {
            // It may be one too many or, from before there was a history, unknown.
            name_state(conn, by, asset, &states, &earlier, before)?;
        }
    }
    Ok(None)
}

/// Keeps a state the photo has or had under a name.
pub fn keep(conn: &Connection, by: &Author, asset: Uuid, name: &str, shown: Shown) -> Result<(), Error> {
    match name_state(conn, by, asset, &states(conn, asset)?, name, &shown.possible(conn, asset)?)? {
        None => Ok(()),
        Some(Unnamed::Unknown) => Err(Error::not_found("version_not_found")),
        Some(Unnamed::TooMany) => Err(Error::conflict("too_many_versions", "the photo has 20 versions already")),
    }
}

pub fn rename(conn: &Connection, by: &Author, asset: Uuid, from: &str, to: &str) -> Result<(), Error> {
    let states = states(conn, asset)?;
    let named = |name: &str| states.iter().find(|state| state.name.as_deref() == Some(name));
    let Some(version) = named(from) else { return Err(Error::not_found("version_not_found")) };
    if from == to {
        return Ok(());
    }
    if named(to).is_some() {
        return Err(Error::conflict("version_exists", "another version has this name"));
    }
    set_name(conn, by, version.entry, Some(to))?;
    Ok(touch(conn, asset)?)
}

/// Takes the name of a version away.
pub fn drop(conn: &Connection, by: &Author, asset: Uuid, name: &str) -> Result<(), Error> {
    let states = states(conn, asset)?;
    let Some(version) = states.iter().find(|state| state.name.as_deref() == Some(name)) else {
        return Err(Error::not_found("version_not_found"));
    };
    set_name(conn, by, version.entry, None)?;
    Ok(touch(conn, asset)?)
}

/// Takes back what `command` did to the names of photos that `user` sees, where nobody changed them since. A name that
/// went elsewhere meanwhile stays there.
pub(super) fn undo(conn: &Connection, user: Uuid, command: Uuid) -> rusqlite::Result<()> {
    let entries: Vec<(i64, Uuid, Option<String>)> = conn
        .prepare(concat!(
            "SELECT h.id, h.asset_id, h.version_before FROM edit_history h JOIN assets a ON a.id = h.asset_id ",
            join_seen_by!("a", "?2"),
            " WHERE h.version_command_id = ?1",
        ))?
        .query_map((command.to_string(), user.to_string()), |row| Ok((row.get(0)?, uuid(row, 1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // All names first, as one of them may be what another entry had.
    for (entry, ..) in &entries {
        conn.execute(
            "UPDATE edit_history SET version = NULL, version_command_id = NULL, version_before = NULL WHERE id = ?1",
            [entry],
        )?;
    }
    for (entry, asset, before) in entries {
        conn.execute(
            "UPDATE edit_history SET version = ?2 WHERE id = ?1 \
               AND NOT EXISTS (SELECT 1 FROM edit_history o WHERE o.asset_id = ?3 AND o.version = ?2)",
            (entry, before, asset.to_string()),
        )?;
        touch(conn, asset)?;
    }
    Ok(())
}

impl State {
    /// Whether it is this one and has a name.
    fn is_kept_as(&self, shown: &Shown) -> bool {
        self.name.is_some() && is_same(&self.shown, shown)
    }
}

/// The state of the photo that `wanted` tells of, if it is its file, what it shows, or a version. That it once was one is
/// not enough: what was cropped away may be why it is none any more.
pub fn find(conn: &Connection, asset: Uuid, wanted: &Shown) -> rusqlite::Result<Option<Shown>> {
    let kept = of_asset(conn, asset)?.into_iter().map(|version| Shown { settings: version.edit, style: version.style });
    let wanted = wanted.clone().possible(conn, asset)?;
    let offered = [Shown::as_its_file()].into_iter().chain(super::current(conn, asset)?).chain(kept);
    Ok(offered.into_iter().find(|state| is_same(state, &wanted)))
}

fn is_same(a: &Shown, b: &Shown) -> bool {
    a.settings.is_same_state(a.style.as_ref(), &b.settings, b.style.as_ref())
}

/// The newest first.
fn states(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<State>> {
    conn.prepare(
        "SELECT id, version, settings, style FROM edit_history WHERE asset_id = ?1 AND settings IS NOT NULL \
         ORDER BY id DESC",
    )?
    .query_map([asset.to_string()], |row| {
        let shown = Shown { settings: parsed::<PhotoEdit>(row, 2)?, style: optional(row, 3)? };
        Ok(State { entry: row.get(0)?, name: row.get(1)?, shown })
    })?
    .collect()
}

enum Unnamed {
    Unknown,
    TooMany,
}

impl From<Unnamed> for VersionRefusal {
    fn from(unnamed: Unnamed) -> Self {
        match unnamed {
            // What the photo shows is in its history, unless that is its file.
            Unnamed::Unknown => Self::Original,
            Unnamed::TooMany => Self::TooManyVersions,
        }
    }
}

/// Gives the newest of `states` that is `shown`, or the one with a name, this name in the place of its own and takes it
/// from any other. Says why not if it does not.
fn name_state(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    states: &[State],
    name: &str,
    shown: &Shown,
) -> rusqlite::Result<Option<Unnamed>> {
    let mut same = states.iter().filter(|state| is_same(&state.shown, shown));
    let Some(newest) = same.next() else { return Ok(Some(Unnamed::Unknown)) };
    let state = states.iter().find(|state| state.is_kept_as(shown)).unwrap_or(newest);
    if state.name.as_deref() == Some(name) {
        return Ok(None);
    }
    let holder = states.iter().find(|state| state.name.as_deref() == Some(name));
    let count = states.iter().filter(|state| state.name.is_some()).count();
    if state.name.is_none() && holder.is_none() && count >= MAX_VERSIONS {
        return Ok(Some(Unnamed::TooMany));
    }
    if let Some(holder) = holder {
        set_name(conn, by, holder.entry, None)?;
    }
    set_name(conn, by, state.entry, Some(name))?;
    touch(conn, asset)?;
    Ok(None)
}

fn set_name(conn: &Connection, by: &Author, entry: i64, name: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE edit_history SET version_before = version, version = ?2, version_command_id = ?3 WHERE id = ?1",
        (entry, name, by.command.to_string()),
    )?;
    Ok(())
}
