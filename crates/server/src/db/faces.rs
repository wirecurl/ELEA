//! The faces found in photos: what the models said about them, and what follows when their asset changes.

use std::collections::{BTreeSet, HashMap, HashSet};

use elea_protocol::{AssetFace, CropArea, FacePerson};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::optional_uuid;
use super::sight::join_seen_by;
use super::{next_seq, people, unsigned, uuid};
use crate::faces::group::{self, Basis, Found, Moment, Rules};
use crate::faces::{Area, Detected, Turn, framed, same_place};

/// How many of a person's faces the grouping compares others with, spread over the years the person was photographed.
const SPOKESMEN: u32 = 64;
/// How many of them at least are faces no user confirmed, where there are any: people change after the last one.
const UNCONFIRMED: u32 = 16;

/// Whether the grouping has to look at face `f`: it is new or its surroundings changed, or it may not be who it is.
const TO_GROUP: &str = "f.id IN (SELECT id FROM faces WHERE pending = 1 \
    UNION ALL SELECT id FROM faces WHERE doubted = 1 AND by_hand = 0 AND person_id IS NOT NULL)";

/// Whether a user had a say about face `f`: they drew its frame, gave it a person, here or in a library it left, or
/// refused one.
const TOUCHED: &str = "(f.by_hand = 1 OR f.drawn = 1 \
    OR EXISTS (SELECT 1 FROM face_rejections r WHERE r.face_id = f.id) \
    OR EXISTS (SELECT 1 FROM face_former_people h WHERE h.face_id = f.id AND h.by_hand = 1))";

/// Up to `limit` photos outside the trash with a preview whose faces `model` has not looked for, the newest first,
/// each with the thumbhash of what it shows.
pub fn unscanned(conn: &Connection, model: &str, limit: u32) -> rusqlite::Result<Vec<(Uuid, Vec<u8>)>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.thumbhash FROM assets a WHERE a.kind = 'image' AND a.thumbhash IS NOT NULL \
         AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
         AND NOT EXISTS (SELECT 1 FROM face_scans s WHERE s.asset_id = a.id AND s.model = ?1) \
         ORDER BY a.id DESC LIMIT ?2",
    )?;
    statement.query_map((model, limit), |row| Ok((uuid(row, 0)?, row.get(1)?)))?.collect()
}

/// How many photos `model` has looked at, and how many there are to look at.
pub fn progress(conn: &Connection, model: &str) -> rusqlite::Result<(u64, u64)> {
    conn.query_row(
        "SELECT count(s.asset_id), count(*) FROM assets a \
         LEFT JOIN face_scans s ON s.asset_id = a.id AND s.model = ?1 \
         WHERE a.kind = 'image' AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL",
        [model],
        |row| Ok((unsigned(0, row.get(0)?)?, unsigned(1, row.get(1)?)?)),
    )
}

/// How many faces and people there are.
pub fn counts(conn: &Connection) -> rusqlite::Result<(u64, u64)> {
    conn.query_row("SELECT (SELECT count(*) FROM faces), (SELECT count(*) FROM people)", [], |row| {
        Ok((unsigned(0, row.get(0)?)?, unsigned(1, row.get(1)?)?))
    })
}

/// How many faces `model` found the grouping has to look at.
pub fn pending(conn: &Connection, model: &str) -> rusqlite::Result<u64> {
    conn.query_row(
        &format!(
            "SELECT count(*) FROM faces f JOIN assets a ON a.id = f.asset_id \
             WHERE {TO_GROUP} AND f.model = ?1 AND f.vector IS NOT NULL AND a.trashed_at IS NULL"
        ),
        [model],
        |row| unsigned(0, row.get(0)?),
    )
}

/// A face of an asset as it is stored.
struct Known {
    id: Uuid,
    place: Area,
    vector: Option<Vec<i8>>,
    drawn: bool,
    touched: bool,
}

/// What users said is not a face.
struct Dismissed {
    place: Area,
    drawn: bool,
}

impl Dismissed {
    fn is_at(&self, place: Area) -> bool {
        let same = if self.drawn { framed } else { same_place };
        same(self.place, std::iter::once(place)).is_some()
    }
}

/// Stores the faces `model` found in `asset` while it showed the picture with `thumbhash`; one that shows another by
/// now is looked at again. A face that was there before keeps its id and person, and a frame a user drew also its place;
/// one that is not found again goes unless a user had a say about it.
pub fn record(
    conn: &Connection,
    model: &str,
    asset: Uuid,
    thumbhash: &[u8],
    found: &[Detected],
    now: i64,
) -> rusqlite::Result<()> {
    let id = asset.to_string();
    let library: Option<String> = conn
        .query_row("SELECT library_id FROM assets WHERE id = ?1 AND thumbhash = ?2", (&id, thumbhash), |row| row.get(0))
        .optional()?;
    let Some(library) = library else {
        return Ok(());
    };
    let mut known = known(conn, model, asset)?;
    let mut new: Vec<&Detected> = Vec::new();
    let mut same: Vec<(Uuid, &Detected)> = Vec::new();
    for face in found {
        match same_place(face.place, known.iter().map(|known| known.place)) {
            Some(index) => same.push((known.swap_remove(index).id, face)),
            None => new.push(face),
        }
    }
    let dismissed = dismissed(conn, asset)?;
    new.retain(|face| !dismissed.iter().any(|dismissed| dismissed.is_at(face.place)));
    same.extend(in_frames(&mut known, &mut new));
    // An edit such as a crop moves the faces within the photo; the same person is hardly in it twice.
    new.retain(|face| {
        let alike = |known: &Known| known.vector.as_ref().is_some_and(|vector| group::alike(vector, &face.vector));
        let index = known.iter().position(alike);
        same.extend(index.map(|index| (known.swap_remove(index).id, *face)));
        index.is_none()
    });
    let seq = next_seq(conn)?;
    for face in new {
        let face_id = Uuid::now_v7();
        conn.execute(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               created_at, seq) VALUES (?1, ?2, ?3, 0, 0, 0, 0, 0, 0, 0, ?4, ?5, ?6)",
            (face_id.to_string(), &id, &library, model, now, seq),
        )?;
        same.push((face_id, face));
    }
    for (face_id, face) in same {
        conn.execute(
            "UPDATE faces SET \"left\" = iif(drawn, \"left\", ?2), top = iif(drawn, top, ?3), \
               width = iif(drawn, width, ?4), height = iif(drawn, height, ?5), pixels = ?6, score = ?7, clarity = ?8, \
               model = ?9, vector = ?10, pending = 1, seq = ?11 WHERE id = ?1",
            (
                face_id.to_string(),
                face.place.left,
                face.place.top,
                face.place.width,
                face.place.height,
                face.pixels,
                face.score,
                face.clarity,
                model,
                bytes(&face.vector),
                seq,
            ),
        )?;
    }
    let mut left = BTreeSet::new();
    for face in known {
        if face.touched {
            conn.execute("UPDATE faces SET vector = NULL WHERE id = ?1", [face.id.to_string()])?;
        } else {
            left.extend(take_away(conn, face.id, &library, seq, now)?);
        }
    }
    people::settle(conn, left, now)?;
    looked_at(conn, model, asset, now)
}

/// Takes out of both the frames users drew and the one of `new` within each, and returns them as pairs. A frame around
/// several faces is of none of them: its person would get the looks of somebody else.
fn in_frames<'a>(known: &mut Vec<Known>, new: &mut Vec<&'a Detected>) -> Vec<(Uuid, &'a Detected)> {
    let drawn: Vec<(Uuid, Area)> = known.iter().filter(|face| face.drawn).map(|face| (face.id, face.place)).collect();
    let mut within: HashMap<Uuid, Vec<&'a Detected>> = HashMap::new();
    for face in new.iter() {
        if let Some(index) = framed(face.place, drawn.iter().map(|(_, place)| *place)) {
            within.entry(drawn[index].0).or_default().push(face);
        }
    }
    let pairs: Vec<_> = within
        .into_iter()
        .filter_map(|(frame, faces)| match faces[..] {
            [face] => Some((frame, face)),
            _ => None,
        })
        .collect();
    known.retain(|known| !pairs.iter().any(|(frame, _)| *frame == known.id));
    new.retain(|new| !pairs.iter().any(|(_, face)| std::ptr::eq(*face, *new)));
    pairs
}

/// The places in an asset the server does not store a face at.
fn dismissed(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Dismissed>> {
    let mut statement = conn.prepare(
        "SELECT \"left\", top, width, height, drawn FROM dismissed_faces WHERE asset_id = ?1 AND model <> ''",
    )?;
    statement
        .query_map([asset.to_string()], |row| Ok(Dismissed { place: area(row, 0)?, drawn: row.get(4)? }))?
        .collect()
}

/// Copies what users said is not a face in `original` to `copy`, where `original` has the same picture.
pub(super) fn copy_dismissed(conn: &Connection, original: Uuid, copy: Uuid, now: i64) -> rusqlite::Result<()> {
    let known = dismissed(conn, copy)?;
    let mut statement = conn.prepare(
        "SELECT id, \"left\", top, width, height FROM dismissed_faces WHERE asset_id = ?1 AND model <> '' ORDER BY id",
    )?;
    let faces: Vec<(String, Area)> = statement
        .query_map([original.to_string()], |row| Ok((row.get(0)?, area(row, 1)?)))?
        .collect::<Result<_, _>>()?;
    for (face, place) in faces {
        if known.iter().any(|known| known.is_at(place)) {
            continue;
        }
        conn.execute(
            "INSERT INTO dismissed_faces (id, asset_id, \"left\", top, width, height, pixels, score, clarity, model, \
               drawn, created_at) \
             SELECT ?2, ?3, \"left\", top, width, height, pixels, score, clarity, model, drawn, ?4 \
             FROM dismissed_faces WHERE id = ?1",
            (face, Uuid::now_v7().to_string(), copy.to_string(), now),
        )?;
    }
    Ok(())
}

/// The faces of an asset, with the vectors `model` made.
fn known(conn: &Connection, model: &str, asset: Uuid) -> rusqlite::Result<Vec<Known>> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.id, f.\"left\", f.top, f.width, f.height, iif(f.model = ?2, f.vector, NULL), f.drawn, \
           {TOUCHED} \
         FROM faces f WHERE f.asset_id = ?1 ORDER BY f.id"
    ))?;
    statement
        .query_map((asset.to_string(), model), |row| {
            let vector: Option<Vec<u8>> = row.get(5)?;
            Ok(Known {
                id: uuid(row, 0)?,
                place: area(row, 1)?,
                vector: vector.map(|bytes| values(&bytes)),
                drawn: row.get(6)?,
                touched: row.get(7)?,
            })
        })?
        .collect()
}

/// The place of a face from the four columns starting at `index`.
pub(super) fn area(row: &Row<'_>, index: usize) -> rusqlite::Result<Area> {
    Ok(Area {
        left: row.get(index)?,
        top: row.get(index + 1)?,
        width: row.get(index + 2)?,
        height: row.get(index + 3)?,
    })
}

/// Has `model` pass over `asset`, whose photo it cannot read, until the photo is rendered again.
pub fn skip(conn: &Connection, model: &str, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    if super::assets::exists(conn, asset)? { looked_at(conn, model, asset, now) } else { Ok(()) }
}

fn looked_at(conn: &Connection, model: &str, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO face_scans (asset_id, model, created_at) VALUES (?1, ?2, ?3)",
        (asset.to_string(), model, now),
    )?;
    Ok(())
}

/// Deletes a face and returns whose it was.
fn remove(conn: &Connection, face: Uuid) -> rusqlite::Result<Option<Uuid>> {
    let id = face.to_string();
    conn.execute("DELETE FROM face_rejections WHERE face_id = ?1", [&id])?;
    conn.execute("DELETE FROM face_former_people WHERE face_id = ?1", [&id])?;
    conn.query_row("DELETE FROM faces WHERE id = ?1 RETURNING person_id", [&id], |row| optional_uuid(row, 0))
}

/// Deletes a face of `library`, tells its members and returns whose it was.
pub(super) fn take_away(
    conn: &Connection,
    face: Uuid,
    library: &str,
    seq: i64,
    now: i64,
) -> rusqlite::Result<Option<Uuid>> {
    let person = remove(conn, face)?;
    conn.execute(
        "INSERT INTO face_departures (face_id, library_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
        (face.to_string(), library, seq, now),
    )?;
    Ok(person)
}

/// Has the faces of `asset` looked for again, as when it shows another picture.
pub fn rescan(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM face_scans WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Deletes the faces of `asset`, which is purged.
pub(super) fn forget(conn: &Connection, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    rescan(conn, asset)?;
    let mut statement = conn.prepare("SELECT id FROM faces WHERE asset_id = ?1")?;
    let faces: Vec<Uuid> = statement.query_map([asset.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    let mut left = BTreeSet::new();
    for face in faces {
        left.extend(remove(conn, face)?);
    }
    conn.execute("DELETE FROM dismissed_faces WHERE asset_id = ?1", [asset.to_string()])?;
    people::settle(conn, left, now)
}

/// Takes the faces of `asset` along into `library`. The people of the library they come from stay there: their names
/// are for its members, so a face shows nobody until it is grouped anew or comes back to a library it was in before.
pub(super) fn moved(conn: &Connection, asset: Uuid, library: Uuid, now: i64) -> rusqlite::Result<()> {
    let (asset, library) = (asset.to_string(), library.to_string());
    let mut left = conn.prepare("SELECT id, person_id FROM faces WHERE asset_id = ?1 AND library_id <> ?2")?;
    let left: Vec<(String, Option<Uuid>)> = left
        .query_map((&asset, &library), |row| Ok((row.get(0)?, optional_uuid(row, 1)?)))?
        .collect::<Result<_, _>>()?;
    if left.is_empty() {
        return Ok(());
    }
    let seq = next_seq(conn)?;
    let mut touched = BTreeSet::new();
    for (face, person) in left {
        touched.extend(person);
        conn.execute(
            "INSERT OR REPLACE INTO face_former_people (face_id, person_id, by_hand) \
             SELECT id, person_id, by_hand FROM faces WHERE id = ?1 AND person_id IS NOT NULL",
            [&face],
        )?;
        let former = conn
            .query_row(
                "DELETE FROM face_former_people WHERE face_id = ?1 \
                 AND person_id IN (SELECT id FROM people WHERE library_id = ?2) RETURNING person_id, by_hand",
                (&face, &library),
                |row| Ok((uuid(row, 0)?, row.get::<_, bool>(1)?)),
            )
            .optional()?;
        touched.extend(former.map(|(person, _)| person));
        conn.execute(
            "UPDATE faces SET library_id = ?2, person_id = ?3, by_hand = ?4, suggested_person_id = NULL, \
               pending = 1, seq = ?5 WHERE id = ?1",
            (
                &face,
                &library,
                former.map(|(person, _)| person.to_string()),
                former.is_some_and(|(_, by_hand)| by_hand),
                seq,
            ),
        )?;
    }
    people::settle(conn, touched, now)
}

/// Shows the people of `assets`, just put in the trash or taken out of it, by faces that are there.
pub(super) fn trash_changed(conn: &Connection, assets: &[Uuid], now: i64) -> rusqlite::Result<()> {
    people::settle(conn, people::shown_in(conn, assets)?, now)
}

/// A face as [`take_over`] compares it.
struct Said {
    id: Uuid,
    place: Area,
    person: Option<Uuid>,
    by_hand: bool,
    drawn: bool,
}

/// `kept` takes over what users said about the faces of `others`, copies of its photo that go to the trash, where
/// nobody said anything about its own face at the same place: who it is, a frame they drew, and that it is none.
pub(super) fn take_over(conn: &Connection, kept: Uuid, others: &[Uuid], now: i64) -> rusqlite::Result<()> {
    // Only within a library: the people of another one stay there.
    let mut statement = conn.prepare(
        "SELECT f.id, f.\"left\", f.top, f.width, f.height, f.person_id, f.by_hand, f.drawn FROM faces f \
         WHERE f.asset_id = ?1 AND f.library_id = (SELECT library_id FROM assets WHERE id = ?2) ORDER BY f.id",
    )?;
    let mut faces = |asset: Uuid| -> rusqlite::Result<Vec<Said>> {
        statement
            .query_map((asset.to_string(), kept.to_string()), |row| {
                Ok(Said {
                    id: uuid(row, 0)?,
                    place: area(row, 1)?,
                    person: optional_uuid(row, 5)?,
                    by_hand: row.get(6)?,
                    drawn: row.get(7)?,
                })
            })?
            .collect()
    };
    let mut own = faces(kept)?;
    let mut touched = BTreeSet::new();
    for &other in others {
        for face in faces(other)?.into_iter().filter(|face| face.by_hand || face.drawn) {
            let same = if face.drawn { framed } else { same_place };
            let person = face.person.filter(|_| face.by_hand);
            if let Some(index) = same(face.place, own.iter().map(|own| own.place)) {
                if let Some(person) = person.filter(|_| !own[index].by_hand) {
                    touched.extend(own[index].person.replace(person));
                    touched.insert(person);
                    own[index].by_hand = true;
                    give(conn, own[index].id, person)?;
                }
            } else if face.drawn && (person.is_none() || own.iter().all(|own| own.person != person)) {
                let id = Uuid::now_v7();
                copy_drawn(conn, &face, id, kept, now)?;
                touched.extend(person);
                own.push(Said { id, person, ..face });
            }
        }
    }
    for &other in others {
        copy_dismissed(conn, other, kept, now)?;
    }
    let dismissed = dismissed(conn, kept)?;
    for face in own.iter().filter(|own| !own.by_hand && !own.drawn) {
        if dismissed.iter().any(|dismissed| dismissed.is_at(face.place)) {
            let library: String =
                conn.query_row("SELECT library_id FROM faces WHERE id = ?1", [face.id.to_string()], |row| row.get(0))?;
            touched.extend(take_away(conn, face.id, &library, next_seq(conn)?, now)?);
        }
    }
    people::settle(conn, touched, now)
}

fn give(conn: &Connection, face: Uuid, person: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE faces SET person_id = ?2, by_hand = 1, suggested_person_id = NULL, pending = 1, seq = ?3 WHERE id = ?1",
        (face.to_string(), person.to_string(), next_seq(conn)?),
    )?;
    conn.execute(
        "DELETE FROM face_rejections WHERE face_id = ?1 AND person_id = ?2",
        (face.to_string(), person.to_string()),
    )?;
    Ok(())
}

/// Copies the frame of `face` to `asset` of the same library, with the person a user gave it.
fn copy_drawn(conn: &Connection, face: &Said, id: Uuid, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
           person_id, by_hand, drawn, created_at, seq) \
         SELECT ?2, ?3, library_id, \"left\", top, width, height, 0, 0, 0, '', iif(by_hand, person_id, NULL), by_hand, 1, \
           ?4, ?5 FROM faces WHERE id = ?1",
        (face.id.to_string(), id.to_string(), asset.to_string(), now, next_seq(conn)?),
    )?;
    Ok(())
}

/// Deletes what the server found out about faces on its own, in every library: the faces but those a user had a say
/// about, everyone's vectors, the suggestions, and the people nobody named that are left without a face. Where users
/// said is no face stays, but undoing that brings none back any more.
pub fn delete_derived(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    conn.execute_batch(
        "DELETE FROM people_alike; DELETE FROM face_scans; DELETE FROM face_former_people WHERE by_hand = 0; \
         UPDATE faces SET suggested_person_id = NULL WHERE suggested_person_id IS NOT NULL;",
    )?;
    conn.execute(
        "INSERT INTO face_departures (face_id, library_id, seq, created_at) \
         SELECT NULL, library_id, ?1, ?2 FROM faces GROUP BY library_id",
        (seq, now),
    )?;
    conn.execute(&format!("DELETE FROM faces AS f WHERE NOT {TOUCHED}"), [])?;
    conn.execute("UPDATE faces SET vector = NULL, seq = ?1", [seq])?;
    conn.execute("UPDATE dismissed_faces SET edit_id = NULL WHERE drawn = 0", [])?;
    conn.execute("UPDATE libraries SET people_seq = ?1", [seq])?;
    let mut everyone = conn.prepare("SELECT id FROM people")?;
    let everyone: Vec<Uuid> = everyone.query_map([], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    people::settle(conn, everyone, now)
}

/// The asset of a face `user` may see, the face's place in the photo as its file is, and how the photo is shown turned.
pub fn place(conn: &Connection, user: Uuid, face: Uuid) -> rusqlite::Result<Option<(Uuid, Area, Turn)>> {
    let place = conn
        .query_row(
            concat!(
                "SELECT f.asset_id, f.\"left\", f.top, f.width, f.height FROM faces f \
                 JOIN assets a ON a.id = f.asset_id ",
                join_seen_by!("a", "?2"),
                " WHERE f.id = ?1 AND a.primary_resource_id IS NOT NULL",
            ),
            (face.to_string(), user.to_string()),
            |row| Ok((uuid(row, 0)?, area(row, 1)?)),
        )
        .optional()?;
    let Some((asset, area)) = place else { return Ok(None) };
    let turn = super::edits::rendering(conn, asset)?.map_or_else(Turn::default, |edited| Turn {
        mirrored: edited.settings.mirrored,
        quarters: edited.settings.quarter_turns,
    });
    Ok(Some((asset, area, turn)))
}

/// The faces in an asset from left to right, with who they are and may be.
pub(super) fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<AssetFace>> {
    let edited = super::edits::rendering(conn, asset)?;
    let mut statement = conn.prepare(
        "SELECT f.id, f.\"left\", f.top, f.width, f.height, f.drawn, p.id, p.name, p.hidden, s.id, s.name, \
           s.hidden FROM faces f LEFT JOIN people p ON p.id = f.person_id \
         LEFT JOIN people s ON s.id = f.suggested_person_id AND s.name IS NOT NULL AND s.hidden = 0 \
         WHERE f.asset_id = ?1 ORDER BY f.\"left\", f.id",
    )?;
    let mut faces = statement
        .query_map([asset.to_string()], |row| {
            let area = CropArea { left: row.get(1)?, top: row.get(2)?, width: row.get(3)?, height: row.get(4)? };
            let CropArea { left, top, width, height } = edited.as_ref().map_or(area, |edited| edited.place(area));
            Ok(AssetFace {
                id: uuid(row, 0)?,
                left,
                top,
                width,
                height,
                drawn: row.get(5)?,
                person: person(row, 6)?,
                suggestion: person(row, 9)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    faces.sort_by(|a, b| a.left.total_cmp(&b.left));
    Ok(faces)
}

fn person(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<FacePerson>> {
    let Some(id) = optional_uuid(row, index)? else {
        return Ok(None);
    };
    Ok(Some(FacePerson { id, name: row.get(index + 1)?, hidden: row.get(index + 2)? }))
}

/// The libraries with faces the grouping has to look at.
pub fn libraries_to_group(conn: &Connection, model: &str) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(&format!(
        "SELECT DISTINCT f.library_id FROM faces f JOIN assets a ON a.id = f.asset_id \
         WHERE {TO_GROUP} AND f.model = ?1 AND f.vector IS NOT NULL AND a.trashed_at IS NULL"
    ))?;
    statement.query_map([model], |row| uuid(row, 0))?.collect()
}

/// What the grouping compares in a library: the faces without a person, those a user refused for one, and for each
/// person some that speak for them, those users confirmed before others, spread evenly over time so a child is known at
/// every age. Of the pending faces the newest `limit` are marked, of the doubted ones as many, person by person. With
/// each face comes the number of its last change.
pub fn to_group(
    conn: &Connection,
    model: &str,
    library: Uuid,
    limit: u32,
) -> rusqlite::Result<(Vec<group::Face>, HashMap<Uuid, i64>)> {
    let mut statement = conn.prepare(&format!(
        "WITH f AS ( \
           SELECT f.id, f.asset_id, f.person_id, f.seq, f.pending AND f.id IN ( \
               SELECT p.id FROM faces p JOIN assets b ON b.id = p.asset_id \
               WHERE p.pending = 1 AND p.library_id = ?1 AND p.model = ?2 AND p.vector IS NOT NULL \
                 AND b.trashed_at IS NULL ORDER BY p.asset_id DESC, p.id LIMIT ?3) AS pending, \
             f.doubted AND f.id IN ( \
               SELECT p.id FROM faces p JOIN assets b ON b.id = p.asset_id \
               WHERE p.doubted = 1 AND p.by_hand = 0 AND p.person_id IS NOT NULL AND p.library_id = ?1 \
                 AND p.model = ?2 AND p.vector IS NOT NULL AND b.trashed_at IS NULL \
               ORDER BY p.person_id, p.asset_id DESC, p.id LIMIT ?3) AS doubted, f.by_hand, \
             f.pixels >= {pixels} AND f.clarity >= {clarity} AS clear, a.captured_local, \
             coalesce(a.captured_local, a.created_at) AS placed \
           FROM faces f JOIN assets a ON a.id = f.asset_id \
           WHERE f.library_id = ?1 AND f.model = ?2 AND f.vector IS NOT NULL AND a.trashed_at IS NULL), \
         numbered AS ( \
           SELECT f.*, row_number() OVER person AS number, \
             count(*) OVER (PARTITION BY person_id, clear, by_hand) AS total, \
             iif(by_hand, ?4, max(?4 - sum(by_hand) OVER (PARTITION BY person_id, clear), ?5)) AS room \
           FROM f WINDOW person AS (PARTITION BY person_id, clear, by_hand ORDER BY placed, id)) \
         SELECT n.id, n.asset_id, n.person_id, v.vector, n.seq, n.pending, n.clear, n.captured_local, n.doubted, \
           n.by_hand \
         FROM numbered n JOIN faces v ON v.id = n.id \
         WHERE n.person_id IS NULL OR n.pending OR n.doubted \
           OR (n.clear AND n.number * n.room / n.total > (n.number - 1) * n.room / n.total) \
           OR (n.clear AND EXISTS (SELECT 1 FROM face_rejections r WHERE r.face_id = n.id)) \
         ORDER BY n.pending DESC, n.asset_id DESC, n.id",
        pixels = group::CLEAR_PIXELS,
        clarity = group::CLEAR_CLARITY,
    ))?;
    let mut numbers = HashMap::new();
    let mut rows = statement.query((library.to_string(), model, limit, SPOKESMEN, UNCONFIRMED))?;
    let mut faces = Vec::new();
    while let Some(row) = rows.next()? {
        let (id, asset) = (uuid(row, 0)?, uuid(row, 1)?);
        numbers.insert(id, row.get(4)?);
        faces.push(group::Face {
            id,
            asset,
            person: optional_uuid(row, 2)?,
            vector: values(row.get_ref(3)?.as_blob()?),
            pending: row.get(5)?,
            clear: row.get(6)?,
            basis: match (row.get(9)?, row.get(8)?) {
                (true, _) => Basis::Confirmed,
                (false, true) => Basis::Doubted,
                (false, false) => Basis::Found,
            },
            moment: row
                .get::<_, Option<i64>>(7)?
                .map_or(Moment::Asset(asset), |captured| Moment::Minute(captured.div_euclid(60))),
        });
    }
    Ok((faces, numbers))
}

/// What the grouping of a library has to keep to.
pub fn rules(conn: &Connection, library: Uuid) -> rusqlite::Result<Rules> {
    let library = library.to_string();
    let mut statement = conn.prepare(
        "SELECT r.face_id, r.person_id FROM face_rejections r JOIN people p ON p.id = r.person_id \
         WHERE p.library_id = ?1",
    )?;
    let rejected: HashSet<(Uuid, Uuid)> =
        statement.query_map([&library], |row| Ok((uuid(row, 0)?, uuid(row, 1)?)))?.collect::<Result<_, _>>()?;
    let mut statement = conn.prepare(
        "SELECT a.person_id, a.other_id FROM people_apart a JOIN people p ON p.id = a.person_id WHERE p.library_id = ?1",
    )?;
    let apart: HashSet<(Uuid, Uuid)> =
        statement.query_map([&library], |row| Ok((uuid(row, 0)?, uuid(row, 1)?)))?.collect::<Result<_, _>>()?;
    let mut statement = conn.prepare("SELECT id FROM people WHERE library_id = ?1 AND name IS NOT NULL")?;
    let named: HashSet<Uuid> = statement.query_map([&library], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    let mut statement = conn.prepare(
        "SELECT DISTINCT o.asset_id, o.id, o.person_id FROM faces f \
         JOIN faces o ON o.asset_id = f.asset_id AND o.person_id IS NOT NULL \
         WHERE f.library_id = ?1 AND (f.person_id IS NULL OR f.doubted = 1)",
    )?;
    let mut present: HashMap<Uuid, Vec<(Uuid, Uuid)>> = HashMap::new();
    for row in statement.query_map([&library], |row| Ok((uuid(row, 0)?, uuid(row, 1)?, uuid(row, 2)?)))? {
        let (asset, face, person) = row?;
        present.entry(asset).or_default().push((face, person));
    }
    Ok(Rules { rejected, apart, named, present })
}

/// Stores what the grouping found, but for faces that changed since it read them (`numbers`), which stay pending.
pub fn apply(
    conn: &Connection,
    library: Uuid,
    numbers: &HashMap<Uuid, i64>,
    found: &Found,
    now: i64,
) -> rusqlite::Result<()> {
    let seq = next_seq(conn)?;
    let library_id = library.to_string();
    for person in &found.people {
        conn.execute(
            "INSERT INTO people (id, library_id, created_at, seq) VALUES (?1, ?2, ?3, ?4)",
            (person.to_string(), &library_id, now, seq),
        )?;
    }
    let mut touched: BTreeSet<Uuid> = found.people.iter().copied().collect();
    let mut take = conn.prepare(
        "UPDATE faces SET person_id = NULL, doubted = 0, pending = 1, seq = ?2 \
         WHERE id = ?1 AND seq = ?3 AND by_hand = 0",
    )?;
    let mut lost = HashSet::new();
    for (face, person) in &found.lost {
        if take.execute((face.to_string(), seq, numbers.get(face)))? > 0 {
            lost.insert(*face);
            touched.insert(*person);
        }
    }
    let read = |face: &Uuid| if lost.contains(face) { seq } else { numbers.get(face).copied().unwrap_or(-1) };
    let mut join = conn.prepare(
        "UPDATE faces SET person_id = ?2, suggested_person_id = NULL, pending = 0, seq = ?3 \
         WHERE id = ?1 AND seq = ?4 AND person_id IS NULL AND EXISTS (SELECT 1 FROM people WHERE id = ?2)",
    )?;
    for (face, person) in &found.joined {
        join.execute((face.to_string(), person.to_string(), seq, read(face)))?;
        touched.insert(*person);
    }
    let mut suggest = conn.prepare(
        "UPDATE faces SET suggested_person_id = (SELECT id FROM people WHERE id = ?2), pending = 0 \
         WHERE id = ?1 AND seq = ?3 AND person_id IS NULL AND (pending = 1 OR suggested_person_id IS NOT ?2)",
    )?;
    for (face, person) in &found.suggested {
        suggest.execute((face.to_string(), person.map(|person| person.to_string()), read(face)))?;
    }
    let mut seen = conn.prepare("UPDATE faces SET pending = 0 WHERE id = ?1 AND seq = ?2")?;
    for face in &found.seen {
        seen.execute((face.to_string(), read(face)))?;
    }
    let mut keep = conn.prepare("UPDATE faces SET doubted = 0 WHERE id = ?1 AND seq = ?2")?;
    for face in &found.kept {
        keep.execute((face.to_string(), read(face)))?;
    }
    people::settle(conn, touched, now)?;
    replace_alike(conn, &library_id, &found.alike)?;
    conn.execute("UPDATE libraries SET people_seq = ?2 WHERE id = ?1", (&library_id, seq))?;
    Ok(())
}

/// Suggests `pairs` as the same person, without those a photo shows together, instead of the pairs before.
fn replace_alike(conn: &Connection, library: &str, pairs: &[(Uuid, Uuid, f32)]) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM people_alike WHERE person_id IN (SELECT id FROM people WHERE library_id = ?1)",
        [library],
    )?;
    let mut insert = conn.prepare(
        "INSERT INTO people_alike (person_id, other_id, similarity) SELECT p.id, o.id, ?3 FROM people p, people o \
         WHERE p.id = ?1 AND o.id = ?2 \
           AND NOT EXISTS (SELECT 1 FROM people_apart WHERE person_id = ?1 AND other_id = ?2) \
           AND NOT EXISTS (SELECT 1 FROM faces f JOIN faces g ON g.asset_id = f.asset_id AND g.person_id = ?2 \
             WHERE f.person_id = ?1)",
    )?;
    for (person, other, similarity) in pairs {
        insert.execute((person.to_string(), other.to_string(), similarity))?;
    }
    Ok(())
}

fn values(bytes: &[u8]) -> Vec<i8> {
    bytes.iter().map(|&byte| i8::from_ne_bytes([byte])).collect()
}

fn bytes(values: &[i8]) -> Vec<u8> {
    values.iter().map(|&value| value.to_ne_bytes()[0]).collect()
}
