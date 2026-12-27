//! The people of a user's libraries as clients show them.

use std::collections::BTreeMap;

use elea_protocol::{AlikePeople, FaceRef, PeopleSuggestions, PersonFaces, PersonSummary, SuggestedFaces};
use rusqlite::{Connection, Row, named_params};
use uuid::Uuid;

use super::super::assets::optional_uuid;
use super::super::sight::{Libraries, seen_in};
use super::super::uuid;
use super::{LOOKS, PRESENT, library_of};
use crate::error::Error;

/// How many faces a suggestion shows at a time; the next come once these are answered.
const SUGGESTED_FACES: u32 = 60;

/// The face person `p` is shown by: their cover, or the best of the photos the user sees when that is in one they hid.
fn cover() -> String {
    let seen = seen_in("+a");
    format!(
        "iif(EXISTS (SELECT 1 FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.id = p.cover_face_id AND {seen}), \
           p.cover_face_id, (SELECT f.id FROM faces f JOIN assets a ON a.id = f.asset_id \
             WHERE f.person_id = p.id AND {seen} AND {PRESENT} ORDER BY {LOOKS} DESC, f.id LIMIT 1))"
    )
}

/// The people of the libraries, those with a name first, then by how many photos of the library view show them. One
/// without a name and without such a photo is left out.
pub fn list(conn: &Connection, libraries: Libraries) -> rusqlite::Result<Vec<PersonSummary>> {
    let mut statement = conn.prepare(&format!(
        "SELECT p.id, p.library_id, p.name, p.hidden, {cover}, coalesce(c.photos, 0) FROM people p \
         LEFT JOIN (SELECT f.person_id AS person, count(DISTINCT coalesce(a.stack_id, a.id)) AS photos \
           FROM faces f JOIN assets a ON a.id = f.asset_id \
           WHERE f.person_id IS NOT NULL AND {seen} AND a.archived = 0 AND {PRESENT} GROUP BY f.person_id) c \
           ON c.person = p.id \
         WHERE p.library_id IN (:personal, :shared) AND (p.name IS NOT NULL OR c.photos > 0) \
         ORDER BY p.name IS NULL, c.photos DESC, p.id",
        cover = cover(),
        seen = seen_in("+a"),
    ))?;
    statement
        .query_map(named_params! { ":personal": libraries.personal(), ":shared": libraries.shared(), ":viewer": libraries.viewer() }, summary)?
        .collect()
}

/// One person `user` may see, as [`list`] shows them for their `libraries`.
pub fn get(conn: &Connection, user: Uuid, libraries: Libraries, person: Uuid) -> Result<PersonSummary, Error> {
    library_of(conn, user, person)?;
    Ok(conn.query_row(
        &format!(
            "SELECT p.id, p.library_id, p.name, p.hidden, {cover}, \
               (SELECT count(DISTINCT coalesce(a.stack_id, a.id)) FROM faces f \
                JOIN assets a ON a.id = f.asset_id \
                WHERE f.person_id = p.id AND {seen} AND a.archived = 0 AND {PRESENT}) \
             FROM people p WHERE p.id = :person",
            seen = seen_in("+a"),
            cover = cover(),
        ),
        named_params! {
            ":person": person.to_string(),
            ":personal": libraries.personal(),
            ":shared": libraries.shared(),
            ":viewer": libraries.viewer(),
        },
        summary,
    )?)
}

fn summary(row: &Row<'_>) -> rusqlite::Result<PersonSummary> {
    Ok(PersonSummary {
        id: uuid(row, 0)?,
        library_id: uuid(row, 1)?,
        name: row.get(2)?,
        hidden: row.get(3)?,
        cover_face_id: optional_uuid(row, 4)?,
        photo_count: row.get(5)?,
    })
}

/// Up to `limit` faces of the person in photos of the libraries, outside the trash, after skipping `offset`, the best
/// looking first.
pub fn faces(
    conn: &Connection,
    libraries: Libraries,
    person: Uuid,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<PersonFaces> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.id, f.asset_id FROM faces f JOIN assets a ON a.id = f.asset_id \
         WHERE f.person_id = :person AND {seen} AND {PRESENT} ORDER BY {LOOKS} DESC, f.id LIMIT :limit OFFSET :offset",
        seen = seen_in("+a"),
    ))?;
    let mut faces: Vec<FaceRef> = statement
        .query_map(
            named_params! {
                ":person": person.to_string(),
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":limit": i64::from(limit) + 1,
                ":offset": offset,
            },
            face_ref,
        )?
        .collect::<Result<_, _>>()?;
    let has_more = faces.len() > usize::from(limit);
    faces.truncate(usize::from(limit));
    Ok(PersonFaces { faces, has_more })
}

fn face_ref(row: &Row<'_>) -> rusqlite::Result<FaceRef> {
    Ok(FaceRef { id: uuid(row, 0)?, asset_id: uuid(row, 1)? })
}

/// Which faces may be a person with a name, the person with the most of them first.
fn suggested_faces(conn: &Connection, libraries: Libraries) -> rusqlite::Result<Vec<SuggestedFaces>> {
    let mut found = Vec::new();
    for library in libraries.ids() {
        let mut people = conn.prepare(&format!(
            "SELECT p.id, count(*) FROM people p JOIN faces f ON f.suggested_person_id = p.id \
             JOIN assets a ON a.id = f.asset_id \
             WHERE p.library_id = :library AND p.name IS NOT NULL AND p.hidden = 0 AND {seen} AND {PRESENT} \
             GROUP BY p.id",
            seen = seen_in("+a"),
        ))?;
        let people: Vec<(Uuid, u32)> = people
            .query_map(
                named_params! {
                    ":library": library.to_string(),
                    ":personal": libraries.personal(),
                    ":shared": libraries.shared(),
                    ":viewer": libraries.viewer(),
                },
                |row| Ok((uuid(row, 0)?, row.get(1)?)),
            )?
            .collect::<Result<_, _>>()?;
        let mut faces = conn.prepare(&format!(
            "SELECT f.id, f.asset_id FROM faces f JOIN assets a ON a.id = f.asset_id \
             WHERE f.suggested_person_id = :person AND {seen} AND {PRESENT} ORDER BY {LOOKS} DESC, f.id LIMIT :limit",
            seen = seen_in("+a"),
        ))?;
        for (person_id, count) in people {
            let params = named_params! {
                ":person": person_id.to_string(),
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
                ":limit": SUGGESTED_FACES,
            };
            let faces = faces.query_map(params, face_ref)?.collect::<Result<_, _>>()?;
            found.push(SuggestedFaces { person_id, faces, count });
        }
    }
    found.sort_by_key(|suggested| (std::cmp::Reverse(suggested.count), suggested.person_id));
    Ok(found)
}

/// The pairs of people who may be the same, at least one of them with a name and neither hidden, both with a face to
/// look at.
fn alike(conn: &Connection, libraries: Libraries) -> rusqlite::Result<Vec<AlikePeople>> {
    let mut found = Vec::new();
    for library in libraries.ids() {
        let mut statement = conn.prepare(&format!(
            "SELECT s.person_id, s.other_id FROM people_alike s JOIN people p ON p.id = s.person_id \
             JOIN people o ON o.id = s.other_id \
             WHERE p.library_id = :library AND p.hidden = 0 AND o.hidden = 0 \
               AND (p.name IS NOT NULL OR o.name IS NOT NULL) \
               AND EXISTS (SELECT 1 FROM faces f JOIN assets a ON a.id = f.asset_id \
                 WHERE f.person_id = p.id AND {seen} AND {PRESENT}) \
               AND EXISTS (SELECT 1 FROM faces f JOIN assets a ON a.id = f.asset_id \
                 WHERE f.person_id = o.id AND {seen} AND {PRESENT}) \
             ORDER BY s.similarity DESC, s.person_id, s.other_id",
            seen = seen_in("+a"),
        ))?;
        let params = named_params! {
            ":library": library.to_string(),
            ":personal": libraries.personal(),
            ":shared": libraries.shared(),
            ":viewer": libraries.viewer(),
        };
        for pair in
            statement.query_map(params, |row| Ok(AlikePeople { person_id: uuid(row, 0)?, other_id: uuid(row, 1)? }))?
        {
            found.push(pair?);
        }
    }
    Ok(found)
}

/// Everything the server is not sure about in the libraries, with the people it is about.
pub fn suggestions(conn: &Connection, user: Uuid, libraries: Libraries) -> Result<PeopleSuggestions, Error> {
    let (faces, alike) = (suggested_faces(conn, libraries)?, alike(conn, libraries)?);
    let mut people = BTreeMap::new();
    let named = faces.iter().map(|suggested| suggested.person_id);
    for person in named.chain(alike.iter().flat_map(|pair| [pair.person_id, pair.other_id])) {
        people.insert(person, get(conn, user, libraries, person)?);
    }
    Ok(PeopleSuggestions { people: people.into_values().collect(), faces, alike })
}

/// How many suggestions [`suggestions`] has.
pub fn suggestion_count(conn: &Connection, libraries: Libraries) -> rusqlite::Result<u32> {
    let mut count = u32::try_from(alike(conn, libraries)?.len()).unwrap_or(u32::MAX);
    for library in libraries.ids() {
        count += conn.query_row(
            &format!(
                "SELECT count(DISTINCT p.id) FROM people p JOIN faces f ON f.suggested_person_id = p.id \
                 JOIN assets a ON a.id = f.asset_id \
                 WHERE p.library_id = :library AND p.name IS NOT NULL AND p.hidden = 0 AND {seen} AND {PRESENT}",
                seen = seen_in("+a"),
            ),
            named_params! {
                ":library": library.to_string(),
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":viewer": libraries.viewer(),
            },
            |row| row.get::<_, u32>(0),
        )?;
    }
    Ok(count)
}
