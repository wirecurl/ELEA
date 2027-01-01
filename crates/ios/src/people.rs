use elea_library::{FaceChoice, PersonSummary, Whose};
use elea_protocol::FacePlace;

use crate::{Engine, LibraryPart, Picture, Problem};

/// Somebody in the photos.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Person {
    pub id: String,
    /// Empty until someone names them.
    pub name: String,
    /// Left out where people are listed, unless the user asks for them.
    pub is_hidden: bool,
    /// Of the shared library, whose members all see and change them.
    pub is_shared: bool,
    /// The photos of the timeline that show them, a stack once.
    pub count: u32,
    /// What [`Engine::face`] shows them by; nothing while all their photos are in the trash.
    pub face: Option<String>,
}

impl From<PersonSummary> for Person {
    fn from(person: PersonSummary) -> Self {
        Self {
            id: person.id,
            name: person.name,
            is_hidden: person.hidden,
            is_shared: person.shared,
            count: person.count,
            face: person.cover,
        }
    }
}

/// What the server says about its recognition of people.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct PeopleStatus {
    /// It looks for faces. People found before it stopped stay.
    pub is_on: bool,
    /// The user may change that.
    pub is_admin: bool,
    /// How many questions wait for an answer.
    pub questions: u32,
}

/// What the server is not sure about.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct PeopleQuestions {
    /// The most alike first.
    pub alike: Vec<AlikePeople>,
    /// Those with the most faces first.
    pub faces: Vec<SuggestedFaces>,
}

/// Two people who may be one.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AlikePeople {
    pub one: Person,
    pub other: Person,
}

/// Faces that may be a person's.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SuggestedFaces {
    pub person: Person,
    /// The best looking; the next come once these are answered.
    pub faces: Vec<String>,
    /// How many there are in all.
    pub count: u32,
}

/// Which faces something is said about.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Faces {
    These {
        ids: Vec<String>,
    },
    /// Those of a person in these photos and in the rest of their stacks.
    InPhotos {
        person: String,
        keys: Vec<i64>,
    },
}

impl From<Faces> for FaceChoice {
    fn from(faces: Faces) -> Self {
        match faces {
            Faces::These { ids } => Self::Faces(ids),
            Faces::InPhotos { person, keys } => Self::Photos { person, keys },
        }
    }
}

/// Who a face is said to show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Somebody {
    /// Who is there already.
    Known { person: String },
    /// Who only has this name so far.
    New { name: String },
}

impl From<Somebody> for Whose {
    fn from(somebody: Somebody) -> Self {
        match somebody {
            Somebody::Known { person } => Self::Person(person),
            Somebody::New { name } => Self::New(name),
        }
    }
}

/// A part of a photo as it is shown, in fractions of its width and height.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Frame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl From<FacePlace> for Frame {
    fn from(place: FacePlace) -> Self {
        Self { left: place.left, top: place.top, width: place.width, height: place.height }
    }
}

impl From<Frame> for FacePlace {
    fn from(frame: Frame) -> Self {
        Self { left: frame.left, top: frame.top, width: frame.width, height: frame.height }
    }
}

/// A face in a photo.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Face {
    pub id: String,
    /// Whose it is, once that is known.
    pub person: Option<String>,
    /// Their name; empty while they have none or are not known.
    pub name: String,
    /// Missing once an edit cut the face away.
    pub frame: Option<Frame>,
    /// It is known here that a user drew the frame; [`crate::PhotoDetails::drawn_faces`] has the others.
    pub is_drawn: bool,
}

impl From<elea_library::Face> for Face {
    fn from(face: elea_library::Face) -> Self {
        let (person, name) = face.person.map(|person| (person.id, person.name)).unzip();
        let is_shown = face.place.width > 0.0 && face.place.height > 0.0;
        Self {
            id: face.id,
            person,
            name: name.unwrap_or_default(),
            frame: is_shown.then(|| face.place.into()),
            is_drawn: face.drawn,
        }
    }
}

/// The faces in a photo, from left to right.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PhotoFaces {
    /// Names the turn and crop the frames are for, and goes along with one that is put there.
    pub geometry: Option<String>,
    /// Frames can be put there and moved now.
    pub takes_frames: bool,
    pub faces: Vec<Face>,
}

/// Who the server takes a face for that nobody named.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Guess {
    pub face: String,
    pub person: String,
    pub name: String,
}

/// What is said about people shows at once and reaches the server when it can. What the calls return takes it back when
/// handed to [`Engine::undo_about_people`]; empty when there is nothing to undo.
#[uniffi::export]
impl Engine {
    /// Those in the photos with the hidden ones: with a name first, then those in the most photos.
    pub fn people(&self, library: LibraryPart) -> Result<Vec<Person>, Problem> {
        let people = self.ask(elea_library::Library::people)?.into_iter().filter(|person| match library {
            LibraryPart::All => true,
            LibraryPart::Personal => !person.shared,
            LibraryPart::Shared => person.shared,
        });
        Ok(people.map(Person::from).collect())
    }

    /// The picture of a face, from the server unless this device has it.
    pub fn face(&self, id: String) -> Result<Picture, Problem> {
        self.ask(|library| {
            let version = library.face_version(&id)?;
            let image = library.face(&id)?;
            Ok(Picture { width: image.width, height: image.height, pixels: image.pixels, version, stands_in: false })
        })
    }

    /// Changes when the picture of a face does.
    pub fn face_version(&self, id: String) -> Result<u32, Problem> {
        self.ask(|library| library.face_version(&id))
    }

    /// The faces of a person, the largest in their photo first.
    pub fn faces_of(&self, person: String) -> Result<Vec<String>, Problem> {
        self.ask(|library| library.faces_of(&person))
    }

    pub fn faces_in(&self, key: i64) -> Result<PhotoFaces, Problem> {
        let found = self.ask(|library| library.faces(key))?;
        Ok(PhotoFaces {
            geometry: found.geometry,
            takes_frames: found.takes_frames,
            faces: found.faces.into_iter().map(Face::from).collect(),
        })
    }

    /// Asks the server whether it looks for faces and what it is not sure about.
    pub fn people_status(&self) -> Result<PeopleStatus, Problem> {
        let status = self.ask(elea_library::Library::people_status)?;
        Ok(PeopleStatus { is_on: status.enabled, is_admin: status.admin, questions: status.suggestions })
    }

    /// Asks the server what it is not sure about, without what was answered here already.
    pub fn people_questions(&self) -> Result<PeopleQuestions, Problem> {
        let open = self.ask(elea_library::Library::people_suggestions)?;
        let alike = open.alike.into_iter().map(|pair| AlikePeople { one: pair.one.into(), other: pair.other.into() });
        let faces = open.faces.into_iter().map(|suggested| SuggestedFaces {
            person: suggested.person.into(),
            faces: suggested.faces,
            count: suggested.count,
        });
        Ok(PeopleQuestions { alike: alike.collect(), faces: faces.collect() })
    }

    /// An empty name takes the one they have away.
    pub fn rename_person(&self, person: String, name: String) -> Result<String, Problem> {
        self.ask(|library| library.rename_person(&person, &name))
    }

    pub fn set_person_hidden(&self, person: String, is_hidden: bool) -> Result<String, Problem> {
        self.ask(|library| library.hide_person(&person, is_hidden))
    }

    /// Shows a person by one of their faces.
    pub fn set_person_face(&self, person: String, face: String) -> Result<(), Problem> {
        self.ask(|library| library.set_person_cover(&person, &face))
    }

    /// Makes `other` one with a person, who stays.
    pub fn merge_people(&self, person: String, other: String) -> Result<String, Problem> {
        self.ask(|library| library.merge_people(&person, &[other]))
    }

    /// Says that two people are not one.
    pub fn keep_people_apart(&self, person: String, other: String) -> Result<String, Problem> {
        self.ask(|library| library.keep_people_apart(&person, &other))
    }

    /// Says whose faces these are.
    pub fn assign_faces(&self, faces: Faces, to: Somebody) -> Result<String, Problem> {
        let faces = faces.into();
        self.ask(|library| match to {
            Somebody::Known { person } => library.assign_faces(&person, &faces),
            Somebody::New { name } => library.create_person(&faces, &name),
        })
    }

    /// Says that these faces are not the person's.
    pub fn reject_faces(&self, faces: Faces, person: String) -> Result<String, Problem> {
        self.ask(|library| library.reject_faces(&person, &faces.into()))
    }

    /// Puts a frame around somebody nobody found in a photo whose frames are for this [`PhotoFaces::geometry`].
    pub fn add_face(&self, key: i64, frame: Frame, geometry: Option<String>, of: Somebody) -> Result<String, Problem> {
        self.ask(|library| library.add_face(key, frame.into(), geometry.as_deref(), of.into()))
    }

    /// Moves a frame a user drew.
    pub fn move_face(&self, face: String, frame: Frame, geometry: Option<String>) -> Result<String, Problem> {
        self.ask(|library| library.move_face(&face, frame.into(), geometry.as_deref()))
    }

    /// Says that a face is none, or takes the frame away that a user drew.
    pub fn dismiss_face(&self, face: String) -> Result<String, Problem> {
        self.ask(|library| library.dismiss_face(&face))
    }

    pub fn undo_about_people(&self, undo: String) -> Result<(), Problem> {
        self.ask(|library| library.undo_people_edit(&undo))
    }
}
