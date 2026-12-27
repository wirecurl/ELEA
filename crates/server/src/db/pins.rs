//! What each user pinned to the top of their collections. A pin says no more than what it is of: name and picture come
//! from where the user sees that anyway, and a pin of something they no longer see is not told.

use std::collections::{BTreeMap, HashSet};

use elea_protocol::Pin;
use rusqlite::Connection;
use rusqlite::types::Type;
use uuid::Uuid;

use super::album_access::{BELONGS, IN_LIBRARY};
use super::album_rules::successor;
use super::next_seq;
use crate::error::Error;

/// The most pins of a user, those out of their sight not counted.
const MAX_PINS: usize = 100;

struct Stored {
    pin: Pin,
    /// What it is of today, which may be who took over from a person; `None` while the user does not see it.
    now: Option<Pin>,
}

/// What `user` pinned and sees, in their order.
pub fn list(conn: &Connection, user: Uuid) -> Result<Vec<Pin>, Error> {
    Ok(stored(conn, user)?.into_iter().filter_map(|stored| stored.now).collect())
}

/// Adds a pin at the end; one that is there already stays where it is.
pub fn add(conn: &Connection, user: Uuid, pin: Pin) -> Result<(), Error> {
    let pin = seen(conn, user, pin)?.ok_or_else(|| {
        Error::not_found(match pin {
            Pin::Album { .. } => "album_not_found",
            Pin::Person { .. } => "person_not_found",
            Pin::Trip { .. } => "trip_not_found",
            _ => "place_not_found",
        })
    })?;
    let mut pins = stored(conn, user)?;
    if pins.iter().any(|stored| stored.now == Some(pin)) {
        return Ok(());
    }
    if pins.iter().filter(|stored| stored.now.is_some()).count() >= MAX_PINS {
        return Err(Error::conflict("too_many_pins", "the user pinned as much as may be pinned"));
    }
    pins.push(Stored { pin, now: Some(pin) });
    write(conn, user, &pins)
}

/// Takes a pin away, if it is there.
pub fn remove(conn: &Connection, user: Uuid, pin: Pin) -> Result<(), Error> {
    let mut pins = stored(conn, user)?;
    if let Some(index) = find(conn, user, &pins, pin)? {
        pins.remove(index);
        write(conn, user, &pins)?;
    }
    Ok(())
}

/// Moves a pin right before another one, or to the end without one or when that is gone. A pin taken away in the meantime
/// stays away.
pub fn reorder(conn: &Connection, user: Uuid, pin: Pin, before: Option<Pin>) -> Result<(), Error> {
    let mut pins = stored(conn, user)?;
    let Some(from) = find(conn, user, &pins, pin)? else {
        return Ok(());
    };
    let next = before.map(|before| find(conn, user, &pins, before)).transpose()?.flatten();
    let to = match next {
        Some(next) if next > from => next - 1,
        // Before itself is where it is.
        Some(next) => next,
        None => pins.len() - 1,
    };
    if to != from {
        let moved = pins.remove(from);
        pins.insert(to, moved);
        write(conn, user, &pins)?;
    }
    Ok(())
}

/// Forgets the pins of an album that is deleted.
pub(super) fn forget_album(conn: &Connection, album: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM pins WHERE pin = ?1", [json(Pin::Album { album_id: album })?])?;
    Ok(())
}

/// Forgets the pins of a trip that is no more.
pub(super) fn forget_trip(conn: &Connection, trip: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM pins WHERE pin = ?1", [json(Pin::Trip { trip_id: trip })?])?;
    Ok(())
}

/// Has the pins of `user` go on with `copies` of the people they are of, whom the user sees no more. Called while they
/// still do.
pub(super) fn follow_people(conn: &Connection, user: Uuid, copies: &BTreeMap<Uuid, Uuid>) -> rusqlite::Result<()> {
    let mut update = conn.prepare("UPDATE OR REPLACE pins SET pin = ?3 WHERE user_id = ?1 AND pin = ?2")?;
    for stored in stored(conn, user)? {
        if let Some(Pin::Person { person_id }) = stored.now
            && let Some(&copy) = copies.get(&person_id)
        {
            update.execute((user.to_string(), json(stored.pin)?, json(Pin::Person { person_id: copy })?))?;
        }
    }
    Ok(())
}

/// What the pin is of today to `user`, or `None` while they do not see it.
fn seen(conn: &Connection, user: Uuid, pin: Pin) -> rusqlite::Result<Option<Pin>> {
    let exists = |from: &str, target: String| -> rusqlite::Result<bool> {
        conn.query_row(&format!("SELECT EXISTS (SELECT 1 FROM {from})"), (user.to_string(), target), |row| row.get(0))
    };
    let shown = match pin {
        Pin::Favourites | Pin::Places | Pin::Collection { .. } => true,
        Pin::Album { album_id } => exists(&format!("albums s WHERE s.id = ?2 AND {BELONGS}"), album_id.to_string())?,
        Pin::Person { person_id } => {
            return Ok(successor(conn, user, person_id)?.map(|person_id| Pin::Person { person_id }));
        }
        Pin::Trip { trip_id } => super::trips::is_seen(conn, user, trip_id)?,
        Pin::Place { place_id } => exists(
            &format!("assets a WHERE a.place_id = CAST(?2 AS INTEGER) AND a.trashed_at IS NULL AND {IN_LIBRARY}"),
            place_id.to_string(),
        )?,
    };
    Ok(shown.then_some(pin))
}

/// Every pin of `user` in their order. Of people who became one, the first stands for all.
fn stored(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<Stored>> {
    let mut statement = conn.prepare("SELECT pin FROM pins WHERE user_id = ?1 ORDER BY position, pin")?;
    let pins = statement
        .query_map([user.to_string()], |row| {
            serde_json::from_str(row.get_ref(0)?.as_str()?)
                .map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
        })?
        .collect::<rusqlite::Result<Vec<Pin>>>()?;
    let mut known = HashSet::new();
    let mut stored = Vec::with_capacity(pins.len());
    for pin in pins {
        let now = seen(conn, user, pin)?;
        if known.insert(now.unwrap_or(pin)) {
            stored.push(Stored { pin, now });
        }
    }
    Ok(stored)
}

/// Where the pin is, also when the client still knows somebody by whom they were before.
fn find(conn: &Connection, user: Uuid, pins: &[Stored], pin: Pin) -> rusqlite::Result<Option<usize>> {
    let now = seen(conn, user, pin)?;
    Ok(pins.iter().position(|stored| if now.is_some() { stored.now == now } else { stored.pin == pin }))
}

fn write(conn: &Connection, user: Uuid, pins: &[Stored]) -> Result<(), Error> {
    let user = user.to_string();
    conn.execute("DELETE FROM pins WHERE user_id = ?1", [&user])?;
    let mut insert = conn.prepare("INSERT INTO pins (user_id, pin, position) VALUES (?1, ?2, ?3)")?;
    for (stored, position) in pins.iter().zip(0_i64..) {
        insert.execute((&user, json(stored.now.unwrap_or(stored.pin))?, position))?;
    }
    conn.execute("UPDATE users SET pins_seq = ?1 WHERE id = ?2", (next_seq(conn)?, &user))?;
    Ok(())
}

fn json(pin: Pin) -> rusqlite::Result<String> {
    serde_json::to_string(&pin).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
