//! What users decide about the people in their photos, applied to what the store shows as the server will do it.

use std::collections::HashSet;

use elea_protocol::{
    Command, FaceAddition, FaceDismissal, FaceIds, FaceMove, FacePlace, FaceSelection, FacesOfPerson, PeopleEdit,
    PeopleMerge, PeoplePair, PersonCover, PersonCreate, PersonHiding, PersonName, PersonPhotos,
};
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::frames::{self, FormerFrame};

/// The most people an Elea command merges into one.
const MAX_MERGED: usize = 100;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub(crate) enum PeopleChange {
    /// An empty name takes it away.
    Rename {
        person: String,
        name: String,
    },
    Hide {
        person: String,
        hidden: bool,
    },
    Cover {
        person: String,
        face: String,
    },
    /// The others become one with the person.
    Merge {
        person: String,
        others: Vec<String>,
    },
    /// Under an id made here, so what follows can name the person.
    Create {
        person: String,
        faces: Faces,
        name: String,
    },
    Assign {
        person: String,
        faces: Faces,
    },
    /// The faces are not the person.
    Reject {
        person: String,
        faces: Faces,
    },
    KeepApart {
        person: String,
        other: String,
    },
    /// Marks a face nobody found, under an id made here, so what follows can say whose it is. Like the place of a face
    /// to move, its place is in the picture `geometry` names; none is the photo as its file is.
    AddFace {
        face: String,
        asset: String,
        place: FacePlace,
        geometry: Option<String>,
    },
    /// Moves a frame a user drew.
    MoveFace {
        face: String,
        place: FacePlace,
        geometry: Option<String>,
    },
    /// The face is none.
    DismissFace {
        face: String,
    },
    Undo {
        command: Uuid,
        before: Box<Before>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub(crate) enum Faces {
    Ids {
        faces: Vec<String>,
    },
    /// Those of a person in some photos and in the rest of their stacks.
    Photos {
        of: String,
        assets: Vec<String>,
    },
}

/// Who faces were before a change and where, for its undo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Before {
    library: String,
    /// The person the change gave the faces to; `None` when it took them from one.
    after: Option<String>,
    /// Whether the change made that person.
    created: bool,
    /// The faces by who they were.
    faces: Vec<(Option<String>, Vec<String>)>,
    /// Those who had them, whom the change may have ended or left without their name, and whoever took over a name.
    people: Vec<FormerPerson>,
    /// Where the face was whose frame the change is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    frame: Option<FormerFrame>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FormerPerson {
    id: String,
    name: String,
    /// The name after the change.
    became: String,
    hidden: bool,
    cover: Option<String>,
}

impl PeopleChange {
    /// The change that takes this one back once it was sent as `command`; `None` when it changes nothing or cannot be
    /// taken back. To be asked before it is applied.
    pub fn undo(&self, transaction: &Transaction<'_>, command: Uuid) -> rusqlite::Result<Option<Self>> {
        let shown = "SELECT name, is_hidden FROM people WHERE id = ?1";
        Ok(match self {
            Self::Rename { person, name } => {
                let before: Option<String> =
                    transaction.prepare_cached(shown)?.query_row([person], |row| row.get(0)).optional()?;
                let other = before.filter(|before| before != name.trim());
                other.map(|name| Self::Rename { person: person.clone(), name })
            }
            Self::Hide { person, hidden } => {
                let before: Option<bool> =
                    transaction.prepare_cached(shown)?.query_row([person], |row| row.get(1)).optional()?;
                let other = before.filter(|before| before != hidden);
                other.map(|hidden| Self::Hide { person: person.clone(), hidden })
            }
            _ => self.before(transaction)?.map(|before| Self::Undo { command, before: Box::new(before) }),
        })
    }

    /// The change in parts naming at most `most` photos or faces each, in order.
    pub fn split(self, most: usize) -> Vec<Self> {
        match self {
            Self::Merge { person, others } => {
                let part = |others: &[String]| Self::Merge { person: person.clone(), others: others.to_vec() };
                others.chunks(MAX_MERGED).map(part).collect()
            }
            Self::Create { person, faces, name } => {
                let mut parts = faces.split(most).into_iter();
                let first = parts.next().map(|faces| Self::Create { person: person.clone(), faces, name });
                first.into_iter().chain(parts.map(|faces| Self::Assign { person: person.clone(), faces })).collect()
            }
            Self::Assign { person, faces } => {
                faces.split(most).into_iter().map(|faces| Self::Assign { person: person.clone(), faces }).collect()
            }
            Self::Reject { person, faces } => {
                faces.split(most).into_iter().map(|faces| Self::Reject { person: person.clone(), faces }).collect()
            }
            single => vec![single],
        }
    }

    /// The command for an Elea server; `None` when it names something that is no Elea id.
    pub fn command(&self) -> Option<Command> {
        let id = |id: &str| Uuid::parse_str(id).ok();
        let named = |name: &str| Some(name.trim()).filter(|name| !name.is_empty()).map(str::to_owned);
        Some(match self {
            Self::Rename { person, name } => {
                Command::RenamePerson(PersonName { person_id: id(person)?, name: named(name) })
            }
            Self::Hide { person, hidden } => {
                Command::SetPersonHidden(PersonHiding { person_id: id(person)?, hidden: *hidden })
            }
            Self::Cover { person, face } => {
                Command::SetPersonCover(PersonCover { person_id: id(person)?, face_id: id(face)? })
            }
            Self::Merge { person, others } => {
                Command::MergePeople(PeopleMerge { person_id: id(person)?, other_ids: uuids(others)? })
            }
            Self::Create { person, faces, name } => Command::CreatePerson(PersonCreate {
                person_id: id(person)?,
                faces: faces.selection()?,
                name: named(name),
            }),
            Self::Assign { person, faces } => {
                Command::AssignFaces(FacesOfPerson { person_id: id(person)?, faces: faces.selection()? })
            }
            Self::Reject { person, faces } => {
                Command::RejectFaces(FacesOfPerson { person_id: id(person)?, faces: faces.selection()? })
            }
            Self::KeepApart { person, other } => {
                Command::KeepPeopleApart(PeoplePair { person_id: id(person)?, other_id: id(other)? })
            }
            Self::AddFace { face, asset, place, geometry } => Command::AddFace(FaceAddition {
                face_id: id(face)?,
                asset_id: id(asset)?,
                place: *place,
                geometry_id: geometry.as_deref().map(Uuid::parse_str).transpose().ok()?,
            }),
            Self::MoveFace { face, place, geometry } => Command::MoveFace(FaceMove {
                face_id: id(face)?,
                place: *place,
                geometry_id: geometry.as_deref().map(Uuid::parse_str).transpose().ok()?,
            }),
            Self::DismissFace { face } => Command::DismissFace(FaceDismissal { face_id: id(face)? }),
            Self::Undo { command, .. } => Command::UndoPeopleEdit(PeopleEdit { command_id: *command }),
        })
    }

    /// The face the change adds.
    pub fn added_face(&self) -> Option<&str> {
        match self {
            Self::AddFace { face, .. } => Some(face),
            _ => None,
        }
    }

    /// Whether the change says something about this face alone.
    pub fn is_only_about(&self, face: &str) -> bool {
        match self {
            Self::Create { faces: Faces::Ids { faces }, .. }
            | Self::Assign { faces: Faces::Ids { faces }, .. }
            | Self::Reject { faces: Faces::Ids { faces }, .. } => matches!(faces.as_slice(), [only] if only == face),
            Self::Cover { face: about, .. }
            | Self::MoveFace { face: about, .. }
            | Self::DismissFace { face: about } => about == face,
            _ => false,
        }
    }

    /// What the store shows that the change is about to end; `None` when the server knows no undo for it, or it is about
    /// the frame of a face and changes nothing.
    fn before(&self, transaction: &Transaction<'_>) -> rusqlite::Result<Option<Before>> {
        let (person, faces) = match self {
            Self::Rename { .. } | Self::Hide { .. } | Self::Cover { .. } | Self::Undo { .. } => return Ok(None),
            Self::AddFace { face, asset, place, geometry } => {
                return Before::of_frame(transaction, FormerFrame::of_added(face, asset, *place, geometry.as_deref()));
            }
            Self::MoveFace { face, place, .. } => {
                let former = FormerFrame::of(transaction, face, Some(*place))?;
                return former.map_or(Ok(None), |frame| Before::of_frame(transaction, frame));
            }
            Self::DismissFace { face } => {
                let Some(frame) = FormerFrame::of(transaction, face, None)? else { return Ok(None) };
                let faces = Faces::Ids { faces: vec![face.clone()] }.by_person(transaction, |shown| shown.is_some())?;
                let involved = faces.iter().filter_map(|(former, _)| former.as_ref());
                let people = former_people(transaction, involved)?;
                let before = Before::of_frame(transaction, frame)?;
                return Ok(before.map(|before| Before { faces, people, ..before }));
            }
            Self::KeepApart { person, .. } => (person, Vec::new()),
            Self::Merge { person, others } => {
                let of = |other: &String| Ok((Some(other.clone()), faces_of(transaction, other)?));
                (person, others.iter().map(of).collect::<rusqlite::Result<_>>()?)
            }
            Self::Create { person, faces, .. } | Self::Assign { person, faces } => {
                (person, faces.by_person(transaction, |shown| shown != Some(person.as_str()))?)
            }
            Self::Reject { person, faces } => {
                (person, faces.by_person(transaction, |shown| shown == Some(person.as_str()))?)
            }
        };
        let library: Option<String> = match faces.iter().find_map(|(_, faces)| faces.first()) {
            Some(face) => {
                let sql = "SELECT a.library_id FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.id = ?1";
                transaction.prepare_cached(sql)?.query_row([face], |row| row.get(0)).optional()?.flatten()
            }
            None => None,
        };
        let is_merge = matches!(self, Self::Merge { .. });
        let involved =
            is_merge.then_some(person).into_iter().chain(faces.iter().filter_map(|(former, _)| former.as_ref()));
        let mut people = former_people(transaction, involved)?;
        if is_merge {
            // The person comes first, and takes the first name there is.
            let mut name = people.iter().map(|former| former.name.clone()).find(|name| !name.is_empty());
            for former in &mut people {
                former.became = if former.id == *person { name.take().unwrap_or_default() } else { String::new() };
            }
        }
        Ok(Some(Before {
            library: library.unwrap_or_default(),
            after: (!matches!(self, Self::Reject { .. })).then(|| person.clone()),
            created: matches!(self, Self::Create { .. }),
            faces,
            people,
            frame: None,
        }))
    }

    /// Applies the change to what the store shows. Applying it again changes nothing more. A person who is gone gets
    /// nothing, since the server will refuse it.
    pub fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        let run = |sql: &str, parameters: &[&dyn rusqlite::ToSql]| -> rusqlite::Result<()> {
            transaction.prepare_cached(sql)?.execute(parameters).map(drop)
        };
        match self {
            Self::Rename { person, name } => run("UPDATE people SET name = ?2 WHERE id = ?1", &[person, &name.trim()]),
            Self::Hide { person, hidden } => run("UPDATE people SET is_hidden = ?2 WHERE id = ?1", &[person, hidden]),
            Self::Cover { person, face } => run(
                "UPDATE people SET cover_face_id = ?2
                 WHERE id = ?1 AND EXISTS (SELECT 1 FROM faces WHERE id = ?2 AND person_id = ?1)",
                &[person, face],
            ),
            Self::Merge { person, others } => {
                if !exists(transaction, person)? {
                    return Ok(());
                }
                for other in others {
                    run("UPDATE faces SET person_id = ?1 WHERE person_id = ?2", &[person, other])?;
                    run(
                        "UPDATE people SET name = IFNULL((SELECT name FROM people WHERE id = ?2), '')
                         WHERE id = ?1 AND name = ''",
                        &[person, other],
                    )?;
                    // Without a name and a face it is not shown.
                    run("UPDATE people SET name = '' WHERE id = ?1", &[other])?;
                }
                Ok(())
            }
            Self::Create { person, faces, name } => {
                let found = faces.found(transaction)?;
                if let Some((face, _)) = found.first() {
                    run(
                        "INSERT OR IGNORE INTO people (id, library_id, name, is_hidden, is_favorite, on_server)
                         SELECT ?1, a.library_id, ?2, 0, 0, 0 FROM faces f JOIN assets a ON a.id = f.asset_id
                         WHERE f.id = ?3",
                        &[person, &name.trim(), face],
                    )?;
                }
                give(transaction, &found, person)
            }
            Self::Assign { person, faces } => give(transaction, &faces.found(transaction)?, person),
            Self::Reject { person, faces } => {
                for (face, _) in faces.found(transaction)? {
                    run("UPDATE faces SET person_id = NULL WHERE id = ?1 AND person_id = ?2", &[&face, person])?;
                }
                Ok(())
            }
            // Only what the server suggests depends on it.
            Self::KeepApart { .. } => Ok(()),
            Self::AddFace { face, asset, place, geometry } => {
                frames::add(transaction, face, asset, *place, geometry.as_deref(), true)
            }
            Self::MoveFace { face, place, geometry } => frames::put(transaction, face, *place, geometry.as_deref()),
            Self::DismissFace { face } => frames::dismiss(transaction, face),
            Self::Undo { before, .. } => before.restore(transaction),
        }
    }
}

impl Faces {
    fn split(self, most: usize) -> Vec<Self> {
        match self {
            Self::Ids { faces } => faces.chunks(most).map(|faces| Self::Ids { faces: faces.to_vec() }).collect(),
            Self::Photos { of, assets } => {
                assets.chunks(most).map(|assets| Self::Photos { of: of.clone(), assets: assets.to_vec() }).collect()
            }
        }
    }

    fn selection(&self) -> Option<FaceSelection> {
        Some(match self {
            Self::Ids { faces } => FaceSelection::Ids(FaceIds { face_ids: uuids(faces)? }),
            Self::Photos { of, assets } => {
                FaceSelection::Photos(PersonPhotos { person_id: Uuid::parse_str(of).ok()?, asset_ids: uuids(assets)? })
            }
        })
    }

    /// The faces the store has of these, each with the person it shows.
    fn found(&self, transaction: &Transaction<'_>) -> rusqlite::Result<Vec<(String, Option<String>)>> {
        let (sql, person, ids) = match self {
            Self::Ids { faces } => (
                "SELECT f.id, f.person_id FROM json_each(?2) i JOIN faces f ON f.id = i.value WHERE ?1 IS NULL",
                None,
                faces,
            ),
            Self::Photos { of, assets } => (
                "SELECT f.id, f.person_id FROM assets a JOIN faces f ON f.asset_id = a.id AND f.person_id = ?1
                 WHERE a.id IN (SELECT value FROM json_each(?2)) OR a.stack_id IN (
                    SELECT s.stack_id FROM json_each(?2) i JOIN assets s ON s.id = i.value)",
                Some(of),
                assets,
            ),
        };
        let ids = serde_json::Value::from(ids.as_slice()).to_string();
        transaction
            .prepare_cached(sql)?
            .query_map(params![person, ids], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// The faces of the people `counts` picks, by the person each shows.
    fn by_person(
        &self,
        transaction: &Transaction<'_>,
        counts: impl Fn(Option<&str>) -> bool,
    ) -> rusqlite::Result<Vec<(Option<String>, Vec<String>)>> {
        let mut by_person: Vec<(Option<String>, Vec<String>)> = Vec::new();
        for (face, person) in self.found(transaction)?.into_iter().filter(|(_, person)| counts(person.as_deref())) {
            match by_person.iter_mut().find(|(known, _)| *known == person) {
                Some((_, faces)) => faces.push(face),
                None => by_person.push((person, vec![face])),
            }
        }
        Ok(by_person)
    }
}

impl Before {
    /// Of a change of one frame; `None` when its photo is gone.
    fn of_frame(transaction: &Transaction<'_>, frame: FormerFrame) -> rusqlite::Result<Option<Self>> {
        let library: Option<Option<String>> = transaction
            .prepare_cached("SELECT library_id FROM assets WHERE id = ?1")?
            .query_row([frame.asset()], |row| row.get(0))
            .optional()?;
        Ok(library.map(|library| Self {
            library: library.unwrap_or_default(),
            after: None,
            created: false,
            faces: Vec::new(),
            people: Vec::new(),
            frame: Some(frame),
        }))
    }

    /// Shows it again, as far as nothing changed it since.
    fn restore(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        if let Some(frame) = &self.frame {
            frame.restore(transaction)?;
        }
        let mut insert = transaction.prepare_cached(
            "INSERT OR IGNORE INTO people (id, library_id, name, is_hidden, is_favorite, cover_face_id, on_server)
             SELECT ?1, id, ?3, ?4, 0, ?5, 0 FROM libraries WHERE id = ?2",
        )?;
        let mut rename =
            transaction.prepare_cached("UPDATE people SET name = ?2 WHERE id = ?1 AND name = ?3 AND name != ?2")?;
        for person in &self.people {
            insert.execute(params![person.id, self.library, person.name, person.hidden, person.cover])?;
            rename.execute([&person.id, &person.name, &person.became])?;
        }
        let mut give = transaction.prepare_cached(
            "UPDATE faces SET person_id = ?2 WHERE id = ?1 AND person_id IS ?3
                AND asset_id IN (SELECT id FROM assets WHERE library_id = ?4)",
        )?;
        for (person, faces) in &self.faces {
            for face in faces {
                give.execute(params![face, person, self.after, self.library])?;
            }
        }
        if self.created {
            transaction.execute(
                "UPDATE people SET name = '' WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM faces WHERE person_id = ?1)",
                [&self.after],
            )?;
        }
        Ok(())
    }
}

/// The questions about people that queued decisions answer.
#[derive(Debug, Default)]
pub(crate) struct Answered {
    /// Faces that were given to someone, or are none.
    given: HashSet<String>,
    /// Faces with whom they are not.
    refused: HashSet<(String, String)>,
    apart: HashSet<(String, String)>,
    /// People who became one with another.
    merged: HashSet<String>,
}

impl Answered {
    pub fn note(&mut self, change: PeopleChange) {
        match change {
            PeopleChange::Assign { faces: Faces::Ids { faces }, .. }
            | PeopleChange::Create { faces: Faces::Ids { faces }, .. } => self.given.extend(faces),
            PeopleChange::Reject { person, faces: Faces::Ids { faces } } => {
                self.refused.extend(faces.into_iter().map(|face| (person.clone(), face)));
            }
            PeopleChange::KeepApart { person, other } => {
                self.apart.insert((person.clone(), other.clone()));
                self.apart.insert((other, person));
            }
            PeopleChange::Merge { others, .. } => self.merged.extend(others),
            PeopleChange::DismissFace { face } => self.given.extend([face]),
            _ => {}
        }
    }

    /// Whether it was said if the face is the person.
    pub fn has_face(&self, person: &str, face: &str) -> bool {
        self.given.contains(face)
            || self.merged.contains(person)
            || self.refused.contains(&(person.to_owned(), face.to_owned()))
    }

    /// Whether it was said if two people are one.
    pub fn has_pair(&self, one: &str, other: &str) -> bool {
        self.merged.contains(one)
            || self.merged.contains(other)
            || self.apart.contains(&(one.to_owned(), other.to_owned()))
    }
}

fn give(transaction: &Transaction<'_>, faces: &[(String, Option<String>)], person: &str) -> rusqlite::Result<()> {
    if !exists(transaction, person)? {
        return Ok(());
    }
    let mut update = transaction.prepare_cached("UPDATE faces SET person_id = ?2 WHERE id = ?1")?;
    for (face, _) in faces {
        update.execute([face.as_str(), person])?;
    }
    Ok(())
}

fn exists(transaction: &Transaction<'_>, person: &str) -> rusqlite::Result<bool> {
    transaction
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM people WHERE id = ?1)")?
        .query_row([person], |row| row.get(0))
}

fn faces_of(transaction: &Transaction<'_>, person: &str) -> rusqlite::Result<Vec<String>> {
    transaction
        .prepare_cached("SELECT id FROM faces WHERE person_id = ?1 ORDER BY id")?
        .query_map([person], |row| row.get(0))?
        .collect()
}

fn former_people<'a>(
    transaction: &Transaction<'_>,
    ids: impl Iterator<Item = &'a String>,
) -> rusqlite::Result<Vec<FormerPerson>> {
    let mut select = transaction.prepare_cached("SELECT name, is_hidden, cover_face_id FROM people WHERE id = ?1")?;
    let mut people = Vec::new();
    for id in ids {
        let former = |row: &rusqlite::Row<'_>| {
            let name: String = row.get(0)?;
            Ok(FormerPerson { id: id.clone(), became: name.clone(), name, hidden: row.get(1)?, cover: row.get(2)? })
        };
        people.extend(select.query_row([id], former).optional()?);
    }
    Ok(people)
}

fn uuids(ids: &[String]) -> Option<Vec<Uuid>> {
    ids.iter().map(|id| Uuid::parse_str(id).ok()).collect()
}
