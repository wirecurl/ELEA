//! What users decide about people. A command keeps for a while what it changed, so it can be undone exactly.

use std::collections::BTreeSet;

use elea_protocol::{FaceIds, FaceSelection, PersonPhotos};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::super::assets::optional_uuid;
use super::super::sight::{in_library_of, join_seen_by};
use super::super::{next_seq, uuid};
use super::{frames, library_of, ordered, settle};
use crate::error::Error;

/// Names the person, or takes the name away. A name confirms the face the person is shown by.
pub fn rename(conn: &Connection, person: Uuid, name: Option<&str>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE people SET name = ?2, seq = ?3 WHERE id = ?1 AND name IS NOT ?2",
        (person.to_string(), name, next_seq(conn)?),
    )?;
    if name.is_some() {
        confirm(conn, person)?;
    }
    suggestions_changed(conn, person)?;
    settle(conn, [person], now)
}

pub fn set_hidden(conn: &Connection, person: Uuid, hidden: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE people SET hidden = ?2, seq = ?3 WHERE id = ?1 AND hidden <> ?2",
        (person.to_string(), hidden, next_seq(conn)?),
    )?;
    if hidden {
        confirm(conn, person)?;
    }
    suggestions_changed(conn, person)
}

/// `user` shows the person by `face`, which must be one of theirs in a photo the user sees, else `face_not_found`.
pub fn set_cover(conn: &Connection, user: Uuid, person: Uuid, face: Uuid, now: i64) -> Result<(), Error> {
    let changed = conn.execute(
        concat!(
            "UPDATE people SET chosen_cover_face_id = ?2 \
             WHERE id = ?1 AND EXISTS (SELECT 1 FROM faces f JOIN assets a ON a.id = f.asset_id ",
            join_seen_by!("a", "?3"),
            " WHERE f.id = ?2 AND f.person_id = ?1)",
        ),
        (person.to_string(), face.to_string(), user.to_string()),
    )?;
    if changed == 0 {
        return Err(Error::not_found("face_not_found"));
    }
    settle(conn, [person], now)?;
    confirm(conn, person)?;
    Ok(())
}

/// Marks the face the person is shown by as given by hand: whoever named or hid the person looked at it. It is what
/// the person is found again by when everything the server derived is made anew.
fn confirm(conn: &Connection, person: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE faces SET by_hand = 1 WHERE person_id = ?1 \
         AND id = (SELECT cover_face_id FROM people WHERE id = ?1)",
        [person.to_string()],
    )?;
    Ok(())
}

/// Tells the members of the person's library that its suggestions changed.
fn suggestions_changed(conn: &Connection, person: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE libraries SET people_seq = ?2 WHERE id = (SELECT library_id FROM people WHERE id = ?1)",
        (person.to_string(), next_seq(conn)?),
    )?;
    Ok(())
}

/// The ids of the faces, all of one library `user` may see, and that library. `faces_not_found` when one is not there
/// or not visible, `another_library` when they are not together.
fn find(conn: &Connection, user: Uuid, faces: &FaceSelection) -> Result<(Vec<Uuid>, Uuid), Error> {
    match faces {
        FaceSelection::Ids(FaceIds { face_ids }) => find_ids(conn, user, face_ids),
        FaceSelection::Photos(PersonPhotos { person_id, asset_ids }) => {
            let library = library_of(conn, user, *person_id)?;
            Ok((in_photos(conn, user, *person_id, asset_ids)?, library))
        }
    }
}

pub(super) fn find_ids(conn: &Connection, user: Uuid, faces: &[Uuid]) -> Result<(Vec<Uuid>, Uuid), Error> {
    let mut statement = conn.prepare(concat!(
        "SELECT f.library_id FROM faces f JOIN assets a ON a.id = f.asset_id ",
        join_seen_by!("a", "?2"),
        " WHERE f.id = ?1",
    ))?;
    let mut library = None;
    for face in faces {
        let of_face = statement
            .query_row((face.to_string(), user.to_string()), |row| uuid(row, 0))
            .optional()?
            .ok_or_else(no_faces)?;
        if *library.get_or_insert(of_face) != of_face {
            return Err(elsewhere());
        }
    }
    Ok((faces.to_vec(), library.ok_or_else(no_faces)?))
}

/// The faces of `person` in those of `assets` that `user` sees and in the rest of their stacks.
fn in_photos(conn: &Connection, user: Uuid, person: Uuid, assets: &[Uuid]) -> Result<Vec<Uuid>, Error> {
    let mut statement = conn.prepare(concat!(
        "SELECT f.id FROM assets a ",
        join_seen_by!("a", "?3"),
        " JOIN faces f ON f.asset_id = a.id AND f.person_id = ?2 \
         WHERE a.id = ?1 OR a.stack_id = (SELECT stack_id FROM assets WHERE id = ?1)",
    ))?;
    let mut faces = BTreeSet::new();
    for asset in assets {
        for face in
            statement.query_map((asset.to_string(), person.to_string(), user.to_string()), |row| uuid(row, 0))?
        {
            faces.insert(face?);
        }
    }
    if faces.is_empty() { Err(no_faces()) } else { Ok(faces.into_iter().collect()) }
}

fn no_faces() -> Error {
    Error::not_found("faces_not_found")
}

fn elsewhere() -> Error {
    Error::conflict("another_library", "faces and people are of different libraries")
}

/// Gives the faces to a person of their library.
pub fn assign(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    faces: &FaceSelection,
    person: Uuid,
    now: i64,
) -> Result<(), Error> {
    let (faces, library) = find(conn, user, faces)?;
    if library_of(conn, user, person)? != library {
        return Err(elsewhere());
    }
    let mut edit = Edit::start(conn, command, user, library, now)?;
    for face in faces {
        edit.give(face, person)?;
    }
    edit.finish()?;
    Ok(())
}

/// Creates a person from faces, under the id the client made. Those they had are told apart from the new person.
pub fn create(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    person: Uuid,
    faces: &FaceSelection,
    name: Option<&str>,
    now: i64,
) -> Result<(), Error> {
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM people WHERE id = ?1) OR EXISTS (SELECT 1 FROM person_departures WHERE person_id = ?1)",
        [person.to_string()],
        |row| row.get(0),
    )?;
    if taken {
        return Err(Error::conflict("person_exists", "a person has this id"));
    }
    let (faces, library) = find(conn, user, faces)?;
    let mut edit = Edit::start(conn, command, user, library, now)?;
    conn.execute(
        "INSERT INTO people (id, library_id, name, created_at, seq) VALUES (?1, ?2, ?3, ?4, ?5)",
        (person.to_string(), library.to_string(), name, now, edit.seq),
    )?;
    conn.execute(
        "INSERT INTO people_edit_people (edit_id, person_id, hidden, new_name) VALUES (?1, ?2, 0, ?3)",
        (&edit.id, person.to_string(), name),
    )?;
    let mut before = BTreeSet::new();
    for face in faces {
        before.extend(edit.give(face, person)?);
    }
    for other in before {
        edit.set_apart(person, other)?;
    }
    edit.finish()?;
    Ok(())
}

/// Takes the faces from the person and remembers that they are not them.
pub fn reject(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    faces: &FaceSelection,
    person: Uuid,
    now: i64,
) -> Result<(), Error> {
    let (faces, library) = find(conn, user, faces)?;
    if library_of(conn, user, person)? != library {
        return Err(elsewhere());
    }
    let mut edit = Edit::start(conn, command, user, library, now)?;
    for face in faces {
        edit.refuse(face, person)?;
    }
    edit.finish()?;
    Ok(())
}

/// Makes `others` one with `person`, who takes over their faces, what was decided about them and, without a name of
/// their own, the first of their names.
pub fn merge(
    conn: &Connection,
    user: Uuid,
    command: Uuid,
    person: Uuid,
    others: &[Uuid],
    now: i64,
) -> Result<(), Error> {
    let library = library_of(conn, user, person)?;
    for &other in others {
        if library_of(conn, user, other)? != library {
            return Err(elsewhere());
        }
    }
    let mut edit = Edit::start(conn, command, user, library, now)?;
    edit.remember_person(person)?;
    for &other in others {
        edit.absorb(person, other)?;
    }
    conn.execute(
        "UPDATE people_edit_people SET new_name = (SELECT name FROM people WHERE id = ?2) \
         WHERE edit_id = ?1 AND person_id = ?2",
        (&edit.id, person.to_string()),
    )?;
    edit.finish()?;
    Ok(())
}

/// Remembers that two people are not the same.
pub fn keep_apart(conn: &Connection, user: Uuid, command: Uuid, one: Uuid, other: Uuid, now: i64) -> Result<(), Error> {
    let library = library_of(conn, user, one)?;
    if library_of(conn, user, other)? != library {
        return Err(elsewhere());
    }
    let edit = Edit::start(conn, command, user, library, now)?;
    edit.set_apart(one, other)?;
    edit.finish()?;
    Ok(())
}

/// A command that changes who the faces of a library are, which keeps what was there before.
pub(super) struct Edit<'a> {
    conn: &'a Connection,
    pub(super) id: String,
    library: Uuid,
    now: i64,
    /// Everything the command changes gets this number.
    pub(super) seq: i64,
    /// The people whose faces changed.
    touched: BTreeSet<Uuid>,
    /// The people a face was refused for: what the grouping gave them may be as wrong.
    doubted: BTreeSet<Uuid>,
}

impl<'a> Edit<'a> {
    pub(super) fn start(
        conn: &'a Connection,
        command: Uuid,
        user: Uuid,
        library: Uuid,
        now: i64,
    ) -> rusqlite::Result<Self> {
        let id = command.to_string();
        conn.execute(
            "INSERT INTO people_edits (id, user_id, library_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            (&id, user.to_string(), library.to_string(), now),
        )?;
        Ok(Self { conn, id, library, now, seq: next_seq(conn)?, touched: BTreeSet::new(), doubted: BTreeSet::new() })
    }

    fn remember_person(&self, person: Uuid) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO people_edit_people \
               (edit_id, person_id, name, hidden, chosen_cover_face_id, created_at, new_name) \
             SELECT ?1, id, name, hidden, chosen_cover_face_id, created_at, name FROM people WHERE id = ?2",
            (&self.id, person.to_string()),
        )?;
        Ok(())
    }

    /// Gives the face to `person`, or to nobody, and has the grouping look at it. Returns who it was before.
    pub(super) fn set(&mut self, face: Uuid, person: Option<Uuid>, by_hand: bool) -> rusqlite::Result<Option<Uuid>> {
        let face = face.to_string();
        let before =
            self.conn.query_row("SELECT person_id FROM faces WHERE id = ?1", [&face], |row| optional_uuid(row, 0))?;
        let new = person.map(|person| person.to_string());
        self.conn.execute(
            "INSERT INTO people_edit_faces (edit_id, face_id, person_id, by_hand, suggested_person_id, new_person_id) \
             SELECT ?1, id, person_id, by_hand, suggested_person_id, ?3 FROM faces WHERE id = ?2 \
             ON CONFLICT (edit_id, face_id) DO UPDATE SET new_person_id = excluded.new_person_id",
            (&self.id, &face, &new),
        )?;
        self.conn.execute(
            "UPDATE faces SET person_id = ?2, by_hand = ?3, suggested_person_id = NULL, pending = 1, seq = ?4 \
             WHERE id = ?1",
            (&face, &new, by_hand, self.seq),
        )?;
        self.touched.extend(before.into_iter().chain(person));
        Ok(before)
    }

    /// Gives the face to `person` by hand, whatever was said before. Returns another person it was before, who it is
    /// not then.
    fn give(&mut self, face: Uuid, person: Uuid) -> rusqlite::Result<Option<Uuid>> {
        self.set_rejected(face, person, false)?;
        let before = self.set(face, Some(person), true)?.filter(|before| *before != person);
        if let Some(before) = before {
            self.set_rejected(face, before, true)?;
            self.doubted.insert(before);
        }
        Ok(before)
    }

    /// Takes the face from `person`, when it is theirs, and remembers that it is not them.
    fn refuse(&mut self, face: Uuid, person: Uuid) -> rusqlite::Result<()> {
        self.set_rejected(face, person, true)?;
        self.doubted.insert(person);
        let theirs: bool = self.conn.query_row(
            "SELECT person_id IS ?2 OR (person_id IS NULL AND suggested_person_id IS ?2) FROM faces WHERE id = ?1",
            (face.to_string(), person.to_string()),
            |row| row.get(0),
        )?;
        if theirs {
            self.set(face, None, false)?;
        }
        Ok(())
    }

    pub(super) fn set_rejected(&self, face: Uuid, person: Uuid, rejected: bool) -> rusqlite::Result<()> {
        let ids = (face.to_string(), person.to_string());
        let changed = if rejected {
            self.conn.execute("INSERT OR IGNORE INTO face_rejections (face_id, person_id) VALUES (?1, ?2)", ids)?
        } else {
            self.conn.execute("DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2", ids)?
        };
        if changed > 0 {
            self.conn.execute(
                "INSERT INTO people_edit_rejections (edit_id, face_id, person_id, added) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT DO NOTHING",
                (&self.id, face.to_string(), person.to_string(), rejected),
            )?;
        }
        Ok(())
    }

    fn set_apart(&self, one: Uuid, other: Uuid) -> rusqlite::Result<()> {
        let pair = ordered(one, other);
        let added = self
            .conn
            .execute("INSERT OR IGNORE INTO people_apart (person_id, other_id) VALUES (?1, ?2)", (&pair.0, &pair.1))?;
        if added > 0 {
            self.remember_apart(&pair, true)?;
        }
        self.conn.execute("DELETE FROM people_alike WHERE person_id = ?1 AND other_id = ?2", pair)?;
        Ok(())
    }

    fn remember_apart(&self, (person, other): &(String, String), added: bool) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT INTO people_edit_apart (edit_id, person_id, other_id, added) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT DO NOTHING",
            (&self.id, person, other, added),
        )?;
        Ok(())
    }

    /// Moves everything of `other` to `person`; settling then deletes `other`.
    fn absorb(&mut self, person: Uuid, other: Uuid) -> rusqlite::Result<()> {
        self.remember_person(other)?;
        // The face the other was shown by is one the user looked at: their decision that the two are one.
        let mut faces = self.conn.prepare(
            "SELECT id, by_hand OR id IS (SELECT cover_face_id FROM people WHERE id = ?1) FROM faces \
             WHERE person_id = ?1",
        )?;
        let faces: Vec<(Uuid, bool)> =
            faces.query_map([other.to_string()], |row| Ok((uuid(row, 0)?, row.get(1)?)))?.collect::<Result<_, _>>()?;
        for (face, by_hand) in faces {
            self.set(face, Some(person), by_hand)?;
            // As when it was moved from the one to the other before.
            self.set_rejected(face, person, false)?;
        }
        let mut rejected = self.conn.prepare("SELECT face_id FROM face_rejections WHERE person_id = ?1")?;
        let rejected: Vec<Uuid> =
            rejected.query_map([other.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
        for face in rejected {
            self.set_rejected(face, other, false)?;
            // A face that is the kept person stays theirs, whatever was said about the other.
            let theirs: bool = self.conn.query_row(
                "SELECT person_id IS ?2 FROM faces WHERE id = ?1",
                (face.to_string(), person.to_string()),
                |row| row.get(0),
            )?;
            if !theirs {
                self.set_rejected(face, person, true)?;
            }
        }
        let mut apart = self.conn.prepare(
            "SELECT iif(person_id = ?1, other_id, person_id) FROM people_apart WHERE person_id = ?1 OR other_id = ?1",
        )?;
        let apart: Vec<Uuid> = apart.query_map([other.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
        for third in apart {
            let pair = ordered(other, third);
            self.conn.execute("DELETE FROM people_apart WHERE person_id = ?1 AND other_id = ?2", (&pair.0, &pair.1))?;
            self.remember_apart(&pair, false)?;
            if third != person {
                self.set_apart(person, third)?;
            }
        }
        self.conn.execute(
            "UPDATE people SET name = coalesce(name, (SELECT name FROM people WHERE id = ?2)), seq = ?3 WHERE id = ?1",
            (person.to_string(), other.to_string(), self.seq),
        )?;
        // Nobody needs the name twice; without it the empty person goes.
        self.conn.execute("UPDATE people SET name = NULL WHERE id = ?1", [other.to_string()])?;
        self.conn.execute(
            "INSERT INTO person_successors (person_id, successor_id) VALUES (?1, ?2) \
             ON CONFLICT DO UPDATE SET successor_id = excluded.successor_id",
            (other.to_string(), person.to_string()),
        )?;
        self.touched.insert(other);
        Ok(())
    }

    pub(super) fn finish(self) -> rusqlite::Result<()> {
        let mut doubt = self.conn.prepare("UPDATE faces SET doubted = 1 WHERE person_id = ?1 AND by_hand = 0")?;
        for person in &self.doubted {
            doubt.execute([person.to_string()])?;
        }
        settle(self.conn, self.touched, self.now)?;
        self.conn
            .execute("UPDATE libraries SET people_seq = ?2 WHERE id = ?1", (self.library.to_string(), self.seq))?;
        Ok(())
    }
}

/// Undoes what the command `edit` of `user` changed about people, as far as nobody changed it since;
/// `edit_not_found` when it is not theirs, too long ago or undone already.
pub fn undo(conn: &Connection, user: Uuid, edit: Uuid, now: i64) -> Result<(), Error> {
    let id = edit.to_string();
    let library = conn
        .query_row(
            concat!(
                "SELECT e.library_id FROM people_edits e ",
                in_library_of!("e.library_id", "e.user_id"),
                " WHERE e.id = ?1 AND e.user_id = ?2",
            ),
            (&id, user.to_string()),
            |row| row.get::<_, String>(0),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("edit_not_found"))?;
    let seq = next_seq(conn)?;
    conn.execute(
        "INSERT INTO people (id, library_id, name, hidden, chosen_cover_face_id, created_at, seq) \
         SELECT person_id, ?2, name, hidden, chosen_cover_face_id, created_at, ?3 FROM people_edit_people \
         WHERE edit_id = ?1 AND created_at IS NOT NULL AND NOT EXISTS (SELECT 1 FROM people WHERE id = person_id)",
        (&id, &library, seq),
    )?;
    conn.execute("DELETE FROM person_successors WHERE person_id IN (SELECT id FROM people)", [])?;
    conn.execute(
        "UPDATE people SET name = e.name, seq = ?2 FROM people_edit_people e \
         WHERE e.edit_id = ?1 AND e.person_id = people.id AND people.name IS e.new_name AND e.name IS NOT e.new_name",
        (&id, seq),
    )?;
    frames::bring_back(conn, &id, &library, seq)?;
    frames::put_back(conn, &id, &library, seq, now)?;
    let mut touched = touched_by(conn, &id)?;
    conn.execute(
        "UPDATE faces SET person_id = p.id, by_hand = e.by_hand AND p.id IS NOT NULL, suggested_person_id = s.id, \
           pending = p.id IS NULL AND e.person_id IS NOT NULL, seq = ?2 \
         FROM people_edit_faces e LEFT JOIN people p ON p.id = e.person_id \
         LEFT JOIN people s ON s.id = e.suggested_person_id \
         WHERE e.edit_id = ?1 AND faces.id = e.face_id \
           AND (faces.person_id IS e.new_person_id OR (e.new_person_id IS NULL AND faces.by_hand = 0)) \
           AND faces.library_id = ?3",
        (&id, seq, &library),
    )?;
    conn.execute(
        "DELETE FROM face_rejections WHERE (face_id, person_id) IN \
         (SELECT face_id, person_id FROM people_edit_rejections WHERE edit_id = ?1 AND added = 1)",
        [&id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO face_rejections (face_id, person_id) \
         SELECT f.id, p.id FROM people_edit_rejections e JOIN faces f ON f.id = e.face_id \
         JOIN people p ON p.id = e.person_id WHERE e.edit_id = ?1 AND e.added = 0",
        [&id],
    )?;
    // What the refusal made the grouping take from the person may be theirs again.
    conn.execute(
        "UPDATE faces SET pending = 1 WHERE person_id IS NULL AND suggested_person_id IN \
         (SELECT person_id FROM people_edit_rejections WHERE edit_id = ?1 AND added = 1)",
        [&id],
    )?;
    conn.execute(
        "DELETE FROM people_apart WHERE (person_id, other_id) IN \
         (SELECT person_id, other_id FROM people_edit_apart WHERE edit_id = ?1 AND added = 1)",
        [&id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO people_apart (person_id, other_id) \
         SELECT p.id, o.id FROM people_edit_apart e JOIN people p ON p.id = e.person_id \
         JOIN people o ON o.id = e.other_id WHERE e.edit_id = ?1 AND e.added = 0",
        [&id],
    )?;
    // What the grouping gave a person the command created waits again, as it did before.
    conn.execute(
        "UPDATE faces SET person_id = NULL, pending = 1, seq = ?2 WHERE by_hand = 0 AND person_id IN \
         (SELECT person_id FROM people_edit_people WHERE edit_id = ?1 AND created_at IS NULL)",
        (&id, seq),
    )?;
    // Settling deletes a person without a name once their last face is gone.
    conn.execute(
        "UPDATE people SET name = NULL WHERE id IN (SELECT person_id FROM people_edit_people \
           WHERE edit_id = ?1 AND created_at IS NULL) \
         AND NOT EXISTS (SELECT 1 FROM faces WHERE person_id = people.id)",
        [&id],
    )?;
    touched.extend(touched_by(conn, &id)?);
    settle(conn, touched, now)?;
    conn.execute("UPDATE libraries SET people_seq = ?2 WHERE id = ?1", (&library, seq))?;
    forget_edits(conn, "id = ?1", &id)?;
    Ok(())
}

/// The people who have a face the edit changed now, and those who had it before.
fn touched_by(conn: &Connection, edit: &str) -> rusqlite::Result<BTreeSet<Uuid>> {
    let mut statement = conn.prepare(
        "SELECT f.person_id FROM people_edit_faces e JOIN faces f ON f.id = e.face_id \
         WHERE e.edit_id = ?1 AND f.person_id IS NOT NULL \
         UNION SELECT person_id FROM people_edit_people WHERE edit_id = ?1",
    )?;
    statement.query_map([edit], |row| uuid(row, 0))?.collect()
}

/// Forgets how to undo what was changed before `before`.
pub fn prune(conn: &Connection, before: i64) -> rusqlite::Result<()> {
    forget_edits(conn, "created_at < CAST(?1 AS INTEGER)", &before.to_string())
}

fn forget_edits(conn: &Connection, condition: &str, value: &str) -> rusqlite::Result<()> {
    for table in [
        "people_edit_faces",
        "people_edit_people",
        "people_edit_rejections",
        "people_edit_apart",
        "people_edit_places",
        "people_edit_former_people",
    ] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE edit_id IN (SELECT id FROM people_edits WHERE {condition})"),
            [value],
        )?;
    }
    conn.execute(&format!("DELETE FROM people_edits WHERE {condition}"), [value])?;
    frames::forget_drawn(conn)
}
