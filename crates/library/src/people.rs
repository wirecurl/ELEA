//! What users decide about the people in their photos. Elea only. The decisions are queued like any other change; what
//! the server suggests, and whether it looks for faces at all, comes from the server alone.

use elea_protocol::{FacePlace, TimelineScope};

use crate::changes::{Faces, PeopleChange};
use crate::model::{
    AlikePeople, FaceChoice, LibraryFilter, PeopleStatus, PeopleSuggestions, PersonSummary, SuggestedFaces, Whose,
};
use crate::{Error, Library, MAX_COMMAND_ASSETS, Result, lock};

/// Hands a decision back to [`Library::undo_people_edit`]. To be kept as it is; empty when there is nothing to undo.
pub type PeopleUndo = String;

impl Library {
    /// The people of all the user's libraries, whichever the timelines show.
    pub fn all_people(&self) -> Result<Vec<PersonSummary>> {
        self.inner.store.people(LibraryFilter::All)
    }

    /// The faces of a person outside the trash, the largest in their photo first.
    pub fn faces_of(&self, person: &str) -> Result<Vec<String>> {
        self.inner.store.faces_of(person)
    }

    /// Gives a person another name; an empty one takes it away.
    pub fn rename_person(&self, person: &str, name: &str) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::Rename { person: person.to_owned(), name: name.to_owned() }))
    }

    /// Leaves a person out of lists, or no longer.
    pub fn hide_person(&self, person: &str, hidden: bool) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::Hide { person: person.to_owned(), hidden }))
    }

    /// Shows a person by one of their faces.
    pub fn set_person_cover(&self, person: &str, face: &str) -> Result<()> {
        self.decide(|| Ok(PeopleChange::Cover { person: person.to_owned(), face: face.to_owned() })).map(drop)
    }

    /// Makes others one with a person. Only once the user confirmed it.
    pub fn merge_people(&self, person: &str, others: &[String]) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::Merge { person: person.to_owned(), others: others.to_vec() }))
    }

    /// Makes a new person of faces.
    pub fn create_person(&self, faces: &FaceChoice, name: &str) -> Result<PeopleUndo> {
        let person = uuid::Uuid::now_v7().to_string();
        self.decide(|| Ok(PeopleChange::Create { person, faces: self.chosen(faces)?, name: name.to_owned() }))
    }

    /// Says that faces are a person's.
    pub fn assign_faces(&self, person: &str, faces: &FaceChoice) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::Assign { person: person.to_owned(), faces: self.chosen(faces)? }))
    }

    /// Says that faces are not a person's.
    pub fn reject_faces(&self, person: &str, faces: &FaceChoice) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::Reject { person: person.to_owned(), faces: self.chosen(faces)? }))
    }

    /// Says that two people are not one.
    pub fn keep_people_apart(&self, person: &str, other: &str) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::KeepApart { person: person.to_owned(), other: other.to_owned() }))
    }

    /// Marks a face nobody found in the asset with `key` and says whose it is. Its place is in the picture `geometry` of
    /// [`crate::PhotoFaces`]; refused when the photo shows another one by now, or has a face there.
    pub fn add_face(&self, key: i64, place: FacePlace, geometry: Option<&str>, whose: Whose) -> Result<PeopleUndo> {
        let face = uuid::Uuid::now_v7().to_string();
        self.decide_all(|| {
            let asset = self.asset_id(key)?;
            self.inner.store.check_frame(&asset, &face, place, geometry)?;
            let faces = Faces::Ids { faces: vec![face.clone()] };
            let named = match whose {
                Whose::Person(person) => PeopleChange::Assign { person, faces },
                Whose::New(name) => PeopleChange::Create { person: uuid::Uuid::now_v7().to_string(), faces, name },
            };
            Ok(vec![PeopleChange::AddFace { face, asset, place, geometry: geometry.map(str::to_owned) }, named])
        })
    }

    /// Moves the frame a user drew of a face, with a place as for [`Library::add_face`].
    pub fn move_face(&self, face: &str, place: FacePlace, geometry: Option<&str>) -> Result<PeopleUndo> {
        self.decide(|| {
            let asset = self.inner.store.asset_of_face(face)?.ok_or(Error::UnknownFace)?;
            self.inner.store.check_frame(&asset, face, place, geometry)?;
            Ok(PeopleChange::MoveFace { face: face.to_owned(), place, geometry: geometry.map(str::to_owned) })
        })
    }

    /// Says that a face is none.
    pub fn dismiss_face(&self, face: &str) -> Result<PeopleUndo> {
        self.decide(|| Ok(PeopleChange::DismissFace { face: face.to_owned() }))
    }

    pub fn undo_people_edit(&self, undo: &str) -> Result<()> {
        // Made by this library a moment ago, so one it cannot read is none.
        let changes: Vec<PeopleChange> = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        let queue = || self.inner.store.enqueue_people(changes).map(drop);
        self.keep_decision(queue)
    }

    /// Whether the server looks for faces, and how many suggestions it has for the libraries the timelines show.
    /// Blocks; call it from a worker thread.
    pub fn people_status(&self) -> Result<PeopleStatus> {
        let client = self.elea()?;
        let scope = self.shown_libraries();
        let fetched = self.inner.runtime.block_on(async { tokio::try_join!(client.people(scope), client.me()) });
        let (people, me) = self.inner.noting(&client, fetched)?;
        Ok(PeopleStatus { enabled: people.enabled, admin: me.is_admin, suggestions: people.suggestion_count })
    }

    /// What the server asks about the people of the libraries the timelines show, without what the user answered
    /// already. Blocks; call it from a worker thread.
    pub fn people_suggestions(&self) -> Result<PeopleSuggestions> {
        let client = self.elea()?;
        let fetched = self.inner.runtime.block_on(client.people_suggestions(self.shown_libraries()));
        let found = self.inner.noting(&client, fetched)?;
        let shared = self.inner.store.shared_library_id()?;
        let answered = self.inner.store.answered()?;
        let person = |id: uuid::Uuid| {
            found.people.iter().find(|person| person.id == id).map(|person| PersonSummary {
                id: person.id.to_string(),
                name: person.name.clone().unwrap_or_default(),
                favorite: false,
                hidden: person.hidden,
                shared: shared.as_ref().is_some_and(|shared| *shared == person.library_id.to_string()),
                count: person.photo_count,
                cover: person.cover_face_id.map(|face| face.to_string()),
            })
        };
        let faces = found.faces.iter().filter_map(|suggested| {
            let id = suggested.person_id.to_string();
            let (gone, faces): (Vec<String>, Vec<String>) =
                suggested.faces.iter().map(|face| face.id.to_string()).partition(|face| answered.has_face(&id, face));
            let count = suggested.count.saturating_sub(u32::try_from(gone.len()).unwrap_or(u32::MAX));
            (!faces.is_empty()).then_some(SuggestedFaces { person: person(suggested.person_id)?, faces, count })
        });
        let alike = found.alike.iter().filter_map(|pair| {
            let (one, other) = (person(pair.person_id)?, person(pair.other_id)?);
            (!answered.has_pair(&one.id, &other.id)).then_some(AlikePeople { one, other })
        });
        Ok(PeopleSuggestions { faces: faces.collect(), alike: alike.collect() })
    }

    fn shown_libraries(&self) -> TimelineScope {
        match *lock(&self.inner.filter) {
            LibraryFilter::All => TimelineScope::All,
            LibraryFilter::Personal => TimelineScope::Personal,
            LibraryFilter::Shared => TimelineScope::Shared,
        }
    }

    fn chosen(&self, faces: &FaceChoice) -> Result<Faces> {
        Ok(match faces {
            FaceChoice::Faces(faces) => Faces::Ids { faces: faces.clone() },
            FaceChoice::Photos { person, keys } => {
                Faces::Photos { of: person.clone(), assets: self.inner.store.asset_ids(keys)? }
            }
        })
    }

    /// Applies a decision to the store and queues it, in parts the size of a command.
    fn decide(&self, change: impl FnOnce() -> Result<PeopleChange>) -> Result<PeopleUndo> {
        self.decide_all(|| Ok(change()?.split(MAX_COMMAND_ASSETS)))
    }

    /// Applies decisions that are undone as one and queues them.
    fn decide_all(&self, changes: impl FnOnce() -> Result<Vec<PeopleChange>>) -> Result<PeopleUndo> {
        self.keep_decision(|| {
            let undo = self.inner.store.enqueue_people(changes()?)?;
            if undo.is_empty() {
                return Ok(PeopleUndo::new());
            }
            serde_json::to_string(&undo).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()).into())
        })
    }

    pub(crate) fn keep_decision<T>(&self, queue: impl FnOnce() -> Result<T>) -> Result<T> {
        let session = self.session().ok_or(Error::SignedOut)?;
        if session.file.kind != crate::ServerKind::Elea {
            return Err(Error::Unsupported);
        }
        let kept = session.stay.keep(queue).ok_or(Error::SignedOut)??;
        self.queued();
        Ok(kept)
    }
}
