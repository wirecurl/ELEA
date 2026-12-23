//! The faces users mark in photos themselves, and what they say is none.

use elea_protocol::CropArea;
use rusqlite::{Connection, Row};
use uuid::Uuid;

use super::super::assets::check_editable;
use super::super::edits::{self, check_photos};
use super::super::{faces, uuid};
use super::edits::{Edit, find_ids};
use crate::error::Error;
use crate::faces::{Area, same_place};

/// The most frames users draw in one photo.
const MAX_DRAWN: u32 = 100;

/// Where a client put a frame, in the photo turned and cropped as `geometry` names or, without one, as its file is.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub place: CropArea,
    pub geometry: Option<Uuid>,
}

impl Frame {
    /// The part of the file of `asset` the frame is around; `before` is the part it was around until now.
    fn in_file(self, conn: &Connection, asset: Uuid, before: Option<Area>) -> Result<Area, Error> {
        let shown = edits::rendering(conn, asset)?;
        if shown.as_ref().and_then(|shown| shown.geometry) != self.geometry {
            return Err(Error::conflict("picture_changed", "the photo shows another picture than the place is in"));
        }
        let before = before.map(|Area { left, top, width, height }| CropArea { left, top, width, height });
        let part = match shown {
            Some(shown) => shown.part_at(self.place, before),
            None => Some(self.place),
        };
        let CropArea { left, top, width, height } =
            part.ok_or_else(|| Error::bad_request("invalid_face_place", "the frame is not on the photo"))?;
        Ok(Area { left, top, width, height })
    }
}

/// Adds a face at `frame` that a user sees in the photo `asset`, under the id the client made. It has no vector: the
/// models compare faces by eyes, nose and mouth, which one they did not find may not show.
pub fn add(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    face: Uuid,
    asset: Uuid,
    frame: Frame,
    now: i64,
) -> Result<(), Error> {
    check_editable(conn, user, &[asset])?;
    let id = face.to_string();
    check_photos(conn, &[asset])?;
    let library =
        conn.query_row("SELECT library_id FROM assets WHERE id = ?1", [asset.to_string()], |row| uuid(row, 0))?;
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM faces WHERE id = ?1) OR EXISTS (SELECT 1 FROM dismissed_faces WHERE id = ?1) \
           OR EXISTS (SELECT 1 FROM face_departures WHERE face_id = ?1)",
        [&id],
        |row| row.get(0),
    )?;
    if taken {
        return Err(Error::conflict("face_exists", "a face has this id"));
    }
    let drawn: u32 =
        conn.query_row("SELECT count(*) FROM faces WHERE asset_id = ?1 AND drawn = 1", [asset.to_string()], |row| {
            row.get(0)
        })?;
    if drawn >= MAX_DRAWN {
        return Err(Error::conflict("too_many_faces", "users drew 100 frames in the photo already"));
    }
    let place = frame.in_file(conn, asset, None)?;
    check_free(conn, asset, face, place)?;
    let edit = Edit::start(conn, command, user, library, now)?;
    conn.execute(
        "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
           drawn, created_at, seq) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, 0, '', 1, ?8, ?9)",
        (&id, asset.to_string(), library.to_string(), place.left, place.top, place.width, place.height, now, edit.seq),
    )?;
    remember_place(conn, &edit.id, face, None, place)?;
    faces::rescan(conn, asset)?;
    edit.finish()?;
    Ok(())
}

/// Moves the frame a user drew of `face`. Its vector was made of the place before, and so was a person the server gave
/// it on its own.
pub fn move_to(conn: &Connection, user: Uuid, command: Uuid, face: Uuid, frame: Frame, now: i64) -> Result<(), Error> {
    let (_, library) = find_ids(conn, user, &[face])?;
    let (asset, before, drawn, by_hand) = conn.query_row(
        "SELECT asset_id, \"left\", top, width, height, drawn, by_hand FROM faces WHERE id = ?1",
        [face.to_string()],
        |row| Ok((uuid(row, 0)?, faces::area(row, 1)?, row.get::<_, bool>(5)?, row.get::<_, bool>(6)?)),
    )?;
    check_editable(conn, user, &[asset])?;
    if !drawn {
        return Err(Error::conflict("face_not_drawn", "only a frame a user drew can be moved"));
    }
    let place = frame.in_file(conn, asset, Some(before))?;
    check_free(conn, asset, face, place)?;
    let mut edit = Edit::start(conn, command, user, library, now)?;
    if !by_hand {
        edit.set(face, None, false)?;
    }
    remember_place(conn, &edit.id, face, Some(before), place)?;
    put(conn, face, place, edit.seq)?;
    faces::rescan(conn, asset)?;
    edit.finish()?;
    Ok(())
}

/// Takes `face` out of its photo, as it is none. The server does not find it at that place again.
pub fn dismiss(conn: &Connection, user: Uuid, command: Uuid, face: Uuid, now: i64) -> Result<(), Error> {
    let (_, library) = find_ids(conn, user, &[face])?;
    let id = face.to_string();
    let asset = conn.query_row("SELECT asset_id FROM faces WHERE id = ?1", [&id], |row| uuid(row, 0))?;
    check_editable(conn, user, &[asset])?;
    let mut edit = Edit::start(conn, command, user, library, now)?;
    for person in rejected(conn, face)? {
        edit.set_rejected(face, person, false)?;
    }
    edit.set(face, None, false)?;
    conn.execute(
        "INSERT INTO people_edit_former_people (edit_id, face_id, person_id, by_hand) \
         SELECT ?1, face_id, person_id, by_hand FROM face_former_people WHERE face_id = ?2",
        (&edit.id, &id),
    )?;
    conn.execute(
        "INSERT INTO dismissed_faces (id, asset_id, \"left\", top, width, height, pixels, score, clarity, model, \
           drawn, edit_id, created_at) \
         SELECT id, asset_id, \"left\", top, width, height, pixels, score, clarity, model, drawn, ?2, created_at \
         FROM faces WHERE id = ?1",
        (&id, &edit.id),
    )?;
    faces::take_away(conn, face, &library.to_string(), edit.seq, now)?;
    edit.finish()?;
    Ok(())
}

fn rejected(conn: &Connection, face: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare("SELECT person_id FROM face_rejections WHERE face_id = ?1")?;
    statement.query_map([face.to_string()], |row| uuid(row, 0))?.collect()
}

/// `place_taken` when another face of the photo is at `place`, as when two members mark the same one.
fn check_free(conn: &Connection, asset: Uuid, face: Uuid, place: Area) -> Result<(), Error> {
    if is_free(conn, asset, face, place)? {
        Ok(())
    } else {
        Err(Error::conflict("place_taken", "the photo has a face at this place"))
    }
}

fn is_free(conn: &Connection, asset: Uuid, face: Uuid, place: Area) -> rusqlite::Result<bool> {
    let mut statement =
        conn.prepare("SELECT \"left\", top, width, height FROM faces WHERE asset_id = ?1 AND id <> ?2")?;
    let others: Vec<Area> = statement
        .query_map((asset.to_string(), face.to_string()), |row| faces::area(row, 0))?
        .collect::<Result<_, _>>()?;
    Ok(same_place(place, others.into_iter()).is_none())
}

fn put(conn: &Connection, face: Uuid, place: Area, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE faces SET \"left\" = ?2, top = ?3, width = ?4, height = ?5, vector = NULL, seq = ?6 WHERE id = ?1",
        (face.to_string(), place.left, place.top, place.width, place.height, seq),
    )?;
    Ok(())
}

fn remember_place(
    conn: &Connection,
    edit: &str,
    face: Uuid,
    before: Option<Area>,
    after: Area,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO people_edit_places (edit_id, face_id, \"left\", top, width, height, new_left, new_top, new_width, \
           new_height) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            edit,
            face.to_string(),
            before.map(|area| area.left),
            before.map(|area| area.top),
            before.map(|area| area.width),
            before.map(|area| area.height),
            after.left,
            after.top,
            after.width,
            after.height,
        ),
    )?;
    Ok(())
}

/// Brings back the faces the edit dismissed, without what was said about them, unless their photo left the library or
/// has another face at their place by now.
pub(super) fn bring_back(conn: &Connection, edit: &str, library: &str, seq: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "SELECT d.id, d.asset_id, d.\"left\", d.top, d.width, d.height FROM dismissed_faces d \
         JOIN assets a ON a.id = d.asset_id AND a.library_id = ?2 WHERE d.edit_id = ?1",
    )?;
    let dismissed: Vec<(Uuid, Uuid, Area)> = statement
        .query_map((edit, library), |row| Ok((uuid(row, 0)?, uuid(row, 1)?, faces::area(row, 2)?)))?
        .collect::<Result<_, _>>()?;
    for (face, asset, place) in dismissed {
        if !is_free(conn, asset, face, place)? {
            continue;
        }
        conn.execute(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               drawn, created_at, seq) \
             SELECT id, asset_id, ?2, \"left\", top, width, height, pixels, score, clarity, model, drawn, created_at, ?3 \
             FROM dismissed_faces WHERE id = ?1",
            (face.to_string(), library, seq),
        )?;
        conn.execute("DELETE FROM dismissed_faces WHERE id = ?1", [face.to_string()])?;
        faces::rescan(conn, asset)?;
    }
    conn.execute(
        "INSERT OR IGNORE INTO face_former_people (face_id, person_id, by_hand) \
         SELECT f.id, p.id, e.by_hand FROM people_edit_former_people e JOIN faces f ON f.id = e.face_id \
         JOIN people p ON p.id = e.person_id WHERE e.edit_id = ?1",
        [edit],
    )?;
    Ok(())
}

/// Puts the frames the edit moved back where they were, and takes away the faces it added, as far as nobody moved or
/// named them since.
pub(super) fn put_back(conn: &Connection, edit: &str, library: &str, seq: i64, now: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "SELECT f.id, f.asset_id, e.\"left\" IS NOT NULL, \
           coalesce(e.\"left\", 0), coalesce(e.top, 0), coalesce(e.width, 0), coalesce(e.height, 0), \
           f.person_id IS NOT NULL, f.model = '' \
         FROM people_edit_places e JOIN faces f ON f.id = e.face_id AND f.library_id = ?2 \
           AND f.\"left\" = e.new_left AND f.top = e.new_top AND f.width = e.new_width AND f.height = e.new_height \
         WHERE e.edit_id = ?1",
    )?;
    let read = |row: &Row<'_>| {
        Ok((
            (uuid(row, 0)?, uuid(row, 1)?),
            row.get::<_, bool>(2)?.then(|| faces::area(row, 3)).transpose()?,
            row.get::<_, bool>(7)?,
            row.get::<_, bool>(8)?,
        ))
    };
    let placed: Vec<_> = statement.query_map((edit, library), read)?.collect::<Result<_, rusqlite::Error>>()?;
    for ((face, asset), before, named, unfound) in placed {
        match before {
            Some(before) if is_free(conn, asset, face, before)? => put(conn, face, before, seq)?,
            None if !named && unfound => {
                faces::take_away(conn, face, library, seq, now)?;
            }
            // A model found the face too, so what goes is only that a user drew it.
            None if !named => {
                conn.execute("UPDATE faces SET drawn = 0 WHERE id = ?1", [face.to_string()])?;
            }
            _ => continue,
        }
        faces::rescan(conn, asset)?;
    }
    // Who the server took a face for belongs to the place before.
    conn.execute(
        "DELETE FROM people_edit_faces WHERE edit_id = ?1 AND face_id IN ( \
           SELECT e.face_id FROM people_edit_places e LEFT JOIN faces f ON f.id = e.face_id \
             AND f.\"left\" = e.\"left\" AND f.top = e.top AND f.width = e.width AND f.height = e.height \
           WHERE e.edit_id = ?1 AND f.id IS NULL)",
        [edit],
    )?;
    Ok(())
}

/// Forgets the dismissed frames only a user drew once their command cannot be undone any more.
pub(super) fn forget_drawn(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM dismissed_faces WHERE model = '' AND NOT EXISTS (SELECT 1 FROM people_edits e WHERE e.id = edit_id)",
        [],
    )?;
    Ok(())
}
