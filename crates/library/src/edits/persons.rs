//! The persons of a photo: having the server tell them apart, and where each of them is for who is to choose one. Who
//! they are, nothing here knows.

use elea_color::Subject;
use elea_editing::{Editor, Rect};
use elea_protocol::{MaskSubject, PhotoPerson, PhotoPersons, SubjectKind};

use super::subject::{FoundSubject, SubjectSearch};
use crate::elea::Error as EleaError;
use crate::{Error, Library, Result, elea_id};

/// From here on a place belongs to somebody, 0 to 255.
const THEIRS: u8 = 128;

/// How much of a cut-out of somebody tall is left free above them.
const AIR: f64 = 0.08;

/// Somebody in a photo, whose masks are of `found`.
#[derive(Debug, Clone)]
pub struct FoundPerson {
    pub found: FoundSubject,
    /// Around them in the photo as its file is.
    frame: Rect,
    /// On them, in parts of the longer side.
    middle: Option<[f64; 2]>,
}

/// The persons of a photo.
#[derive(Debug, Default)]
pub struct FoundPersons {
    /// From left to right in the photo as its file is. Nobody where the photo has no clear one.
    pub persons: Vec<FoundPerson>,
    /// All of them together and whoever else is there. `None` without several of them, and from a server that does not
    /// draw masks of that yet.
    pub everyone: Option<FoundSubject>,
}

/// What came of [`Library::find_persons`].
#[derive(Debug)]
pub enum PersonsAnswer {
    Found(FoundPersons),
    Stopped,
}

impl FoundPerson {
    /// `frame` is in parts of the photo.
    #[must_use]
    pub fn new(found: FoundSubject, frame: Rect) -> Self {
        let middle = found.place.middle();
        Self { found, frame, middle }
    }

    /// How much of each part of the photo is theirs.
    #[must_use]
    pub fn place(&self) -> &Subject {
        &self.found.place
    }

    /// Around them where an editor has the photo turned, straightened and tilted, in pixels of its frame.
    #[must_use]
    pub fn frame_in(&self, editor: &Editor) -> Rect {
        let (width, height) = editor.size();
        let (width, height) = (f64::from(width), f64::from(height));
        let long = width.max(height);
        let Rect { left, top, width: across, height: down } = self.frame;
        let map = editor.mask_map();
        let corners = [(left, top), (left + across, top), (left, top + down), (left + across, top + down)]
            .map(|(x, y)| map.to_frame([x * width / long, y * height / long]));
        let ends = |side: usize| {
            let sides = corners.map(|corner| corner[side]);
            (sides.into_iter().fold(f64::INFINITY, f64::min), sides.into_iter().fold(f64::NEG_INFINITY, f64::max))
        };
        let ((left, right), (top, bottom)) = (ends(0), ends(1));
        Rect { left, top, width: right - left, height: bottom - top }
    }

    /// A place on them there; `None` where they are nowhere.
    #[must_use]
    pub fn middle_in(&self, editor: &Editor) -> Option<[f64; 2]> {
        self.middle.map(|middle| editor.mask_map().to_frame(middle))
    }
}

/// Who of some persons is at a point of the frame of an editor.
#[must_use]
pub fn person_at(persons: &[FoundPerson], editor: &Editor, point: [f64; 2]) -> Option<usize> {
    let place = editor.mask_map().to_photo(point);
    let parts = persons.iter().map(|person| person.found.place.part_at(place));
    let (index, _) = parts.enumerate().filter(|(_, part)| *part >= THEIRS).max_by_key(|(_, part)| *part)?;
    Some(index)
}

/// What a picture that is `aspect` times as wide as high shows of somebody in a `frame`: all of them, or the upper part
/// of somebody taller than that, where their face is.
#[must_use]
pub fn cut_out(frame: Rect, aspect: f64) -> Rect {
    let height = frame.width / aspect;
    if height >= frame.height { frame } else { Rect { top: (frame.top - AIR * height).max(0.0), height, ..frame } }
}

impl Library {
    /// Has the server tell the persons in a photo apart, which may take it minutes, and keeps the maps of all of them.
    /// Refused, and asked again what it does, as [`Self::find_subject`]. Blocks; call it from a worker thread.
    pub fn find_persons(&self, key: i64, search: &SubjectSearch) -> Result<PersonsAnswer> {
        self.unless_gone(self.look_for_persons(key, search))
    }

    fn look_for_persons(&self, key: i64, search: &SubjectSearch) -> Result<PersonsAnswer> {
        let photo = self.photo_source(key)?;
        let session = self.live_session()?;
        let asset = elea_id(&photo.id)?;
        let answer = self.ask(&session, search, async |client| client.find_persons(asset).await)?;
        let Some(PhotoPersons { persons, everyone }) = answer else { return Ok(PersonsAnswer::Stopped) };
        let mut found = Vec::with_capacity(persons.len());
        for person in persons {
            let frame = frame_of(&person)?;
            let subject = MaskSubject { map: person.map, kind: SubjectKind::Person };
            let Some(subject) = self.found(&session, &photo, subject, search)? else {
                return Ok(PersonsAnswer::Stopped);
            };
            found.push(FoundPerson::new(subject, frame));
        }
        let everyone = match everyone {
            Some(map) => {
                let subject = MaskSubject { map, kind: SubjectKind::Everyone };
                let Some(everyone) = self.found(&session, &photo, subject, search)? else {
                    return Ok(PersonsAnswer::Stopped);
                };
                Some(everyone)
            }
            None => None,
        };
        Ok(PersonsAnswer::Found(FoundPersons { persons: found, everyone }))
    }
}

fn frame_of(person: &PhotoPerson) -> Result<Rect> {
    let &PhotoPerson { left, top, width, height, .. } = person;
    let is_within =
        |start: f64, length: f64| (0.0..1.0).contains(&start) && length > 0.0 && start + length < 1.0 + 1e-6;
    if is_within(left, width) && is_within(top, height) {
        Ok(Rect { left, top, width, height })
    } else {
        Err(Error::from(EleaError::Malformed("a person outside the photo".to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A photo of 400 by 200 pixels with somebody tall in the left quarter of it and somebody small to the right, of whom
    /// the upper half of the first one hides a part.
    fn two() -> [FoundPerson; 2] {
        let person = |name: &str, is_theirs: fn(usize, usize) -> bool, frame| {
            let cells = (0..40 * 20).map(|cell| if is_theirs(cell % 40, cell / 40) { 200 } else { 0 }).collect();
            let subject = MaskSubject { map: name.repeat(32), kind: SubjectKind::Person };
            FoundPerson::new(FoundSubject::new(subject, Subject::new((40, 20), cells).expect("a map")), frame)
        };
        let tall = Rect { left: 0.0, top: 0.0, width: 0.25, height: 1.0 };
        let small = Rect { left: 0.75, top: 0.5, width: 0.25, height: 0.25 };
        [
            person("0a", |column, _| column < 10, tall),
            person("5b", |column, row| (30..40).contains(&column) && (10..15).contains(&row), small),
        ]
    }

    fn is_near(one: Rect, [left, top, width, height]: [f64; 4]) -> bool {
        [one.left - left, one.top - top, one.width - width, one.height - height].iter().all(|off| off.abs() < 1e-6)
    }

    #[test]
    fn persons_are_where_the_photo_lies() {
        let persons = two();
        let mut editor = Editor::new((400, 200), None, false);
        assert!(is_near(persons[0].frame_in(&editor), [0.0, 0.0, 100.0, 200.0]));
        assert!(is_near(persons[1].frame_in(&editor), [300.0, 100.0, 100.0, 50.0]));
        let at = |editor: &Editor, x, y| person_at(&persons, editor, [x, y]);
        assert_eq!((at(&editor, 50.0, 190.0), at(&editor, 350.0, 120.0)), (Some(0), Some(1)));
        assert_eq!((at(&editor, 200.0, 100.0), at(&editor, 350.0, 20.0)), (None, None));
        for beside in [[-1.0, 50.0], [50.0, -1.0], [401.0, 120.0], [50.0, 201.0]] {
            assert_eq!(person_at(&persons, &editor, beside), None, "{beside:?}");
        }

        editor.turn(1);
        assert!(is_near(persons[0].frame_in(&editor), [0.0, 0.0, 200.0, 100.0]), "{:?}", persons[0].frame_in(&editor));
        assert!(is_near(persons[1].frame_in(&editor), [50.0, 300.0, 50.0, 100.0]));
        assert_eq!(at(&editor, 80.0, 350.0), Some(1));
        let middle = persons[1].middle_in(&editor).expect("somewhere");
        assert_eq!(person_at(&persons, &editor, middle), Some(1));
    }

    #[test]
    fn a_cut_out_shows_where_the_face_is() {
        let frame = |left, top, width, height| Rect { left, top, width, height };
        let wide = frame(10.0, 20.0, 90.0, 60.0);
        assert_eq!(cut_out(wide, 0.75), wide, "all of somebody who fits");
        assert!(is_near(cut_out(frame(10.0, 100.0, 90.0, 300.0), 0.75), [10.0, 90.4, 90.0, 120.0]));
        assert!(is_near(cut_out(frame(10.0, 3.0, 90.0, 300.0), 0.75), [10.0, 0.0, 90.0, 120.0]), "up to the edge");
    }

    #[test]
    fn a_frame_is_within_its_photo() {
        let of = |left, top, width, height| frame_of(&PhotoPerson { map: String::new(), left, top, width, height });
        assert_eq!(of(0.25, 0.0, 0.75, 1.0).expect("a frame"), Rect { left: 0.25, top: 0.0, width: 0.75, height: 1.0 });
        for (left, width) in [(-0.1, 0.5), (0.5, 0.0), (0.5, -0.1), (0.5, 0.6), (f64::NAN, 0.5), (0.5, f64::INFINITY)] {
            of(left, 0.0, width, 1.0).expect_err("beside the photo");
            of(0.0, left, 1.0, width).expect_err("above or below it");
        }
    }
}
