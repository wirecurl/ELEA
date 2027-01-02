//! The persons the server found in a photo, for who is to choose one of them for a mask. Who they are, nothing here knows.

use std::sync::Arc;

use elea_editing::{bounded, draw};
use elea_library::masks::full_for_person;
use elea_library::{Editor, FoundPerson, FoundPersons, Mask, Rect, cut_out, person_at};
use elea_protocol::{CropArea, MaskSubject, PhotoEdit};

use super::editor::{PhotoEditor, lock};
use super::masking::{MaskArea, MaskLimit, MaskPoint, View, limit_of};
use crate::Picture;

/// Where in the photo as it lies somebody is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PersonSide {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PersonState {
    /// Names them for a new mask.
    pub map: String,
    /// Why the masks of the photo, or that mask, cannot be of them, too.
    pub limit: Option<MaskLimit>,
    pub side: PersonSide,
    /// On them, in what the crop leaves of the photo; `None` where that is beside it.
    pub middle: Option<MaskPoint>,
}

#[uniffi::export]
impl PhotoEditor {
    /// Those to choose from for a mask of its own, or for a further shape of the mask at `index`, from left to right as the
    /// photo lies.
    pub fn persons(&self, index: Option<u32>) -> Vec<PersonState> {
        let (editor, persons) = (lock(&self.editor), lock(&self.persons));
        let mask = index.and_then(|index| editor.masks().get(index as usize));
        let mut all: Vec<_> = several(persons.as_ref()).iter().map(|person| state_of(person, &editor, mask)).collect();
        all.sort_by(|(one, _), (other, _)| one.total_cmp(other));
        all.into_iter().map(|(_, person)| person).collect()
    }

    /// Names who is at a place in what the crop leaves of the photo.
    pub fn person_at(&self, x: f64, y: f64) -> Option<String> {
        let (editor, persons) = (lock(&self.editor), lock(&self.persons));
        let persons = several(persons.as_ref());
        let person = person_at(persons, &editor, View::of(&editor).in_frame(x, y))?;
        Some(persons.get(person)?.found.subject.map.clone())
    }

    /// Where somebody is. Takes a moment.
    pub fn person_area(&self, map: &str) -> Option<MaskArea> {
        let editor = lock(&self.editor).clone();
        let person = self.person(map)?;
        Some(View::of(&editor).area_of(person.place()))
    }

    /// Somebody in the photo without its light and colour, no higher than `height` and `aspect` times as wide unless the
    /// photo ends there: of who is tall the upper part, and of who is not what is above and below them. Takes a moment.
    pub fn person_picture(&self, map: &str, aspect: f64, height: u32) -> Option<Picture> {
        let editor = lock(&self.editor).clone();
        let cut = heightened(cut_out(self.person(map)?.frame_in(&editor), aspect), aspect);
        let edit = PhotoEdit { crop: part_of(cut, &editor)?, ..editor.geometry() };
        let room = Arc::clone(&lock(&self.negative).room);
        let cropped = draw::cropped(room.file().clone(), &edit).and_then(|picture| bounded(picture, Some(height)));
        let mut picture = cropped.ok()?;
        draw::show(&mut picture, room.space());
        let (width, height) = (picture.width, picture.height);
        Some(Picture { width, height, pixels: picture.pixels, version: 0, stands_in: false })
    }
}

impl PhotoEditor {
    fn person(&self, map: &str) -> Option<FoundPerson> {
        lock(&self.persons).as_ref()?.persons.iter().find(|person| person.found.subject.map == map).cloned()
    }

    /// Lets masks be of them.
    pub(super) fn meet(&self, found: FoundPersons) {
        self.teach(found.everyone.iter().chain(found.persons.iter().map(|person| &person.found)));
        *lock(&self.persons) = Some(found);
    }

    /// `None` while that is not known.
    pub(super) fn count_persons(&self) -> Option<usize> {
        lock(&self.persons).as_ref().map(|found| found.persons.len())
    }

    /// Names somebody for a mask; `None` for who was not found.
    pub(super) fn somebody(&self, map: &str) -> Option<MaskSubject> {
        self.person(map).map(|person| person.found.subject)
    }
}

/// Nobody unless there is somebody to choose.
fn several(found: Option<&FoundPersons>) -> &[FoundPerson] {
    found.map(|found| found.persons.as_slice()).filter(|persons| persons.len() > 1).unwrap_or_default()
}

/// How far to the right somebody is.
pub(super) fn placed(person: &FoundPerson, editor: &Editor) -> (f64, PersonSide) {
    let Rect { left, width, .. } = person.frame_in(editor);
    let across = (left + width / 2.0) / editor.state().frame_width;
    let side = match across {
        ..0.333 => PersonSide::Left,
        0.667.. => PersonSide::Right,
        _ => PersonSide::Middle,
    };
    (across, side)
}

/// Also how far to the right they are.
fn state_of(person: &FoundPerson, editor: &Editor, mask: Option<&Mask>) -> (f64, PersonState) {
    let (across, side) = placed(person, editor);
    let subject = &person.found.subject;
    let shown = person.middle_in(editor).map(|middle| View::of(editor).seen(middle));
    let state = PersonState {
        map: subject.map.clone(),
        limit: full_for_person(editor.masks(), subject, mask).map(limit_of),
        side,
        middle: shown.filter(|at| [at.x, at.y].iter().all(|part| (0.0..=1.0).contains(part))),
    };
    (across, state)
}

/// With as much more above as below as that takes.
fn heightened(frame: Rect, aspect: f64) -> Rect {
    let more = (frame.width / aspect - frame.height).max(0.0);
    Rect { top: frame.top - more / 2.0, height: frame.height + more, ..frame }
}

/// What of a frame is in the photo, in parts of that; `None` for one beside it.
fn part_of(Rect { left, top, width, height }: Rect, editor: &Editor) -> Option<CropArea> {
    let frame = editor.state();
    let part = |start: f64, length: f64, whole: f64| {
        let (from, to) = ((start / whole).max(0.0), ((start + length) / whole).min(1.0));
        (to > from).then_some((from, to - from))
    };
    let ((left, width), (top, height)) =
        (part(left, width, frame.frame_width)?, part(top, height, frame.frame_height)?);
    Some(CropArea { left, top, width, height })
}
