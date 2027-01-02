//! The persons of a photo in the editor while one of them is chosen for a mask. C++ names them by their places and
//! points in pixels of the frame of the crop.

use elea_library::masks::full_for_person;
use elea_library::{FoundPerson, Mask, MaskSubject, Rect, Subject, SubjectKind, cut_out};

use crate::improvements::Improvable;
use crate::masks::tinted;
use crate::{Darkroom, Editor, FoundSubject, at, empty_image, ffi, place};

#[derive(Default)]
pub struct FoundPersons(pub(crate) elea_library::FoundPersons);

pub(crate) fn new_found_persons() -> Box<FoundPersons> {
    Box::default()
}

impl FoundPersons {
    pub(crate) fn add(&mut self, map: &str, frame: [f64; 4], width: u32, height: u32, cells: Vec<u8>) {
        let [left, top, across, down] = frame;
        let subject = MaskSubject { map: map.to_owned(), kind: SubjectKind::Person };
        let place = Subject::new((width, height), cells);
        let person = |place| {
            FoundPerson::new(
                elea_library::FoundSubject::new(subject, place),
                Rect { left, top, width: across, height: down },
            )
        };
        self.0.persons.extend(place.map(person));
    }

    pub(crate) fn add_everyone(&mut self, map: &str, width: u32, height: u32, cells: Vec<u8>) {
        let subject = MaskSubject { map: map.to_owned(), kind: SubjectKind::Everyone };
        let place = Subject::new((width, height), cells);
        self.0.everyone = place.map(|place| elea_library::FoundSubject::new(subject, place));
    }

    pub(crate) fn count(&self) -> usize {
        self.0.persons.len()
    }

    pub(crate) fn has_everyone(&self) -> bool {
        self.0.everyone.is_some()
    }

    /// Everyone together first.
    fn all(&self) -> impl Iterator<Item = &elea_library::FoundSubject> {
        self.0.everyone.iter().chain(self.0.persons.iter().map(|person| &person.found))
    }

    /// As the editing crate wants them.
    pub(crate) fn subjects(&self) -> Vec<MaskSubject> {
        self.all().map(|found| found.subject.clone()).collect()
    }

    pub(crate) fn improvable(&self, place: u32) -> Box<Improvable> {
        Box::new(Improvable(self.all().nth(at(place)).map(|found| found.subject.clone())))
    }

    pub(crate) fn subject_of(&self, index: u32) -> Box<FoundSubject> {
        Box::new(FoundSubject(self.0.persons.get(at(index)).map(|person| person.found.clone())))
    }

    pub(crate) fn tint(&self, index: u32, color: [u8; 4]) -> ffi::Image {
        let Some(person) = self.0.persons.get(at(index)) else { return empty_image() };
        tinted(person.place().size(), person.place().cells(), color)
    }
}

impl Darkroom {
    pub(crate) fn learn_persons(&self, persons: &FoundPersons) {
        persons.all().for_each(|found| found.teach(&self.0));
    }
}

impl Editor {
    pub(crate) fn place_persons(&self, persons: &FoundPersons, mask: i32, aspect: f64) -> Vec<ffi::PlacedPerson> {
        let masks = self.0.masks();
        let joined: Option<&Mask> = usize::try_from(mask).ok().and_then(|index| masks.get(index));
        let across = self.0.state().frame_width;
        let placed = |(person, one): (u32, &FoundPerson)| {
            let frame = one.frame_in(&self.0);
            let Rect { left, top, width, height } = cut_out(frame, aspect);
            let middle = one.middle_in(&self.0);
            let [x, y] = middle.unwrap_or_default();
            ffi::PlacedPerson {
                person,
                is_free: full_for_person(masks, &one.found.subject, joined).is_none(),
                across: (frame.left + frame.width / 2.0) / across,
                left,
                top,
                width,
                height,
                has_letter: middle.is_some(),
                x,
                y,
            }
        };
        let mut all: Vec<_> = (0..).zip(&persons.0.persons).map(placed).collect();
        all.sort_by(|one, other| one.across.total_cmp(&other.across));
        all
    }

    pub(crate) fn person_at(&self, persons: &FoundPersons, x: f64, y: f64) -> i32 {
        place(elea_library::person_at(&persons.0.persons, &self.0, [x, y]))
    }
}
