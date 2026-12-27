//! The people of a library.
//!
//! What users say about them stays: a face they gave to a person is marked `by_hand` and never moves on its own, a
//! face they took from one is not given back, and people they told apart are not suggested as one again. The frames they
//! drew stay, and what they said is not a face does not come back.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::optional_uuid;
use super::sight::in_library_of;
use super::{next_seq, uuid};
use crate::error::Error;

mod edits;
mod frames;
mod shown;

pub use edits::{assign, create, keep_apart, merge, prune, reject, rename, set_cover, set_hidden, undo};
pub use frames::{Frame, add, dismiss, move_to};
pub use shown::{faces, get, list, suggestion_count, suggestions};

/// How good a face looks: sure, large and sharp. Beyond 200 pixels size no longer helps.
const LOOKS: &str = "f.score * min(f.pixels, 200.0) * f.clarity";

/// Whether the photo `a` of a face is there and outside the trash.
const PRESENT: &str = "a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL";

/// The library of a person `user` may see, else `person_not_found`.
pub fn library_of(conn: &Connection, user: Uuid, person: Uuid) -> Result<Uuid, Error> {
    conn.query_row(
        concat!("SELECT p.library_id FROM people p ", in_library_of!("p.library_id", "?2"), " WHERE p.id = ?1"),
        (person.to_string(), user.to_string()),
        |row| uuid(row, 0),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("person_not_found"))
}

/// Brings each of `people` in line with their faces: one without a name and without any face is deleted, and the face
/// they are shown by is the chosen one, else the one before, else the best, always of a photo outside the trash.
pub fn settle(conn: &Connection, people: impl IntoIterator<Item = Uuid>, now: i64) -> rusqlite::Result<()> {
    let mut empty = conn.prepare(
        "SELECT name IS NULL AND NOT EXISTS (SELECT 1 FROM faces WHERE person_id = ?1) FROM people WHERE id = ?1",
    )?;
    let mut cover = conn.prepare(&format!(
        "UPDATE people SET cover_face_id = c.face, seq = ?2 FROM ( \
           SELECT (SELECT f.id FROM faces f JOIN assets a ON a.id = f.asset_id \
             WHERE f.person_id = p.id AND {PRESENT} \
             ORDER BY f.id IS p.chosen_cover_face_id DESC, f.id IS p.cover_face_id DESC, {LOOKS} DESC, f.id LIMIT 1) \
             AS face FROM people p WHERE p.id = ?1) AS c \
         WHERE people.id = ?1 AND people.cover_face_id IS NOT c.face"
    ))?;
    for person in people {
        match empty.query_row([person.to_string()], |row| row.get(0)).optional()? {
            Some(true) => delete(conn, person, now)?,
            Some(false) => {
                cover.execute((person.to_string(), next_seq(conn)?))?;
            }
            None => {}
        }
    }
    Ok(())
}

/// Deletes a person without faces.
fn delete(conn: &Connection, person: Uuid, now: i64) -> rusqlite::Result<()> {
    let id = person.to_string();
    conn.execute("UPDATE faces SET suggested_person_id = NULL, pending = 1 WHERE suggested_person_id = ?1", [&id])?;
    conn.execute("DELETE FROM face_rejections WHERE person_id = ?1", [&id])?;
    conn.execute("DELETE FROM face_former_people WHERE person_id = ?1", [&id])?;
    conn.execute("DELETE FROM people_apart WHERE person_id = ?1 OR other_id = ?1", [&id])?;
    conn.execute("DELETE FROM people_alike WHERE person_id = ?1 OR other_id = ?1", [&id])?;
    conn.execute(
        "INSERT INTO person_departures (person_id, library_id, seq, created_at) \
         SELECT id, library_id, ?2, ?3 FROM people WHERE id = ?1",
        (&id, next_seq(conn)?, now),
    )?;
    conn.execute("DELETE FROM people WHERE id = ?1", [&id])?;
    Ok(())
}

/// The people `assets` show.
pub(super) fn shown_in(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<BTreeSet<Uuid>> {
    let mut statement = conn.prepare("SELECT person_id FROM faces WHERE asset_id = ?1 AND person_id IS NOT NULL")?;
    let mut people = BTreeSet::new();
    for asset in assets {
        for person in statement.query_map([asset.to_string()], |row| uuid(row, 0))? {
            people.insert(person?);
        }
    }
    Ok(people)
}

/// Moves the people of a library with all its faces into another one, as when the shared library is dissolved.
pub(super) fn move_library(conn: &Connection, from: Uuid, to: Uuid) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    for table in ["people", "faces"] {
        conn.execute(
            &format!("UPDATE {table} SET library_id = ?2, seq = ?3 WHERE library_id = ?1"),
            (from.to_string(), to.to_string(), seq),
        )?;
    }
    Ok(())
}

/// Copies the faces of each original of `pairs` to its copy in `library`, with the people they show: every person of
/// the originals gets a counterpart there. Returns the counterparts by whom they are of.
pub(super) fn copy_into(
    conn: &Connection,
    pairs: &[(Uuid, Uuid)],
    library: Uuid,
    now: i64,
) -> rusqlite::Result<BTreeMap<Uuid, Uuid>> {
    let seq = next_seq(conn)?;
    let mut statement = conn.prepare("SELECT id, person_id FROM faces WHERE asset_id = ?1 ORDER BY id")?;
    let mut people = BTreeMap::new();
    let mut faces = BTreeMap::new();
    for (original, copy) in pairs {
        let of_original: Vec<(Uuid, Option<Uuid>)> = statement
            .query_map([original.to_string()], |row| Ok((uuid(row, 0)?, optional_uuid(row, 1)?)))?
            .collect::<Result<_, _>>()?;
        for (face, person) in of_original {
            let mut counterpart = None;
            if let Some(person) = person {
                let known = people.get(&person).copied();
                let id = known.map_or_else(|| copy_person(conn, person, library, seq, now), Ok)?;
                people.insert(person, id);
                counterpart = Some(id.to_string());
            }
            let id = Uuid::now_v7();
            conn.execute(
                "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, \
                   model, vector, person_id, by_hand, pending, drawn, created_at, seq) \
                 SELECT ?2, ?3, ?4, \"left\", top, width, height, pixels, score, clarity, model, vector, ?5, by_hand, \
                   person_id IS NULL, drawn, ?6, ?7 FROM faces WHERE id = ?1",
                (face.to_string(), id.to_string(), copy.to_string(), library.to_string(), counterpart, now, seq),
            )?;
            faces.insert(face, id);
        }
        super::faces::copy_dismissed(conn, *original, *copy, now)?;
        conn.execute(
            "INSERT INTO face_scans (asset_id, model, created_at) \
             SELECT ?2, model, ?3 FROM face_scans WHERE asset_id = ?1",
            (original.to_string(), copy.to_string(), now),
        )?;
    }
    copy_decisions(conn, &people, &faces)?;
    settle(conn, people.values().copied(), now)?;
    Ok(people)
}

fn copy_person(conn: &Connection, person: Uuid, library: Uuid, seq: i64, now: i64) -> rusqlite::Result<Uuid> {
    let copy = Uuid::now_v7();
    conn.execute(
        "INSERT INTO people (id, library_id, name, hidden, created_at, seq) \
         SELECT ?2, ?3, name, hidden, ?4, ?5 FROM people WHERE id = ?1",
        (person.to_string(), copy.to_string(), library.to_string(), now, seq),
    )?;
    Ok(copy)
}

/// Copies what users decided about `people` and `faces`, each with its copy, as far as it is about these alone.
fn copy_decisions(
    conn: &Connection,
    people: &BTreeMap<Uuid, Uuid>,
    faces: &BTreeMap<Uuid, Uuid>,
) -> rusqlite::Result<()> {
    let mut apart = conn.prepare("SELECT other_id FROM people_apart WHERE person_id = ?1")?;
    for (person, copy) in people {
        let cover: Option<Uuid> =
            conn.query_row("SELECT chosen_cover_face_id FROM people WHERE id = ?1", [person.to_string()], |row| {
                optional_uuid(row, 0)
            })?;
        conn.execute(
            "UPDATE people SET chosen_cover_face_id = ?2 WHERE id = ?1",
            (copy.to_string(), cover.and_then(|face| faces.get(&face)).map(Uuid::to_string)),
        )?;
        for other in apart.query_map([person.to_string()], |row| uuid(row, 0))? {
            if let Some(other) = people.get(&other?) {
                conn.execute("INSERT INTO people_apart (person_id, other_id) VALUES (?1, ?2)", ordered(*copy, *other))?;
            }
        }
    }
    let mut rejected = conn.prepare("SELECT person_id FROM face_rejections WHERE face_id = ?1")?;
    for (face, copy) in faces {
        for person in rejected.query_map([face.to_string()], |row| uuid(row, 0))? {
            if let Some(person) = people.get(&person?) {
                conn.execute(
                    "INSERT INTO face_rejections (face_id, person_id) VALUES (?1, ?2)",
                    (copy.to_string(), person.to_string()),
                )?;
            }
        }
    }
    Ok(())
}

/// A pair of people as the tables of pairs hold it.
fn ordered(one: Uuid, other: Uuid) -> (String, String) {
    let (first, second) = if one < other { (one, other) } else { (other, one) };
    (first.to_string(), second.to_string())
}
