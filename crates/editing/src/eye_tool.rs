//! Correcting the red eyes of a photo with a pointer or by keys. Points are in pixels of the frame, as an [`Editor`] has
//! them, of which each is `scaling` pixels of the screen.

use elea_protocol::RedEye;
use elea_retouch::{Eye, EyeFound, EyeSearch, MAX_EYES, Place};

use crate::spot_shape::in_photo;
use crate::spot_tool::{SLOP, Under, far, is_in};
use crate::spots::Pixels;
use crate::{Darkroom, Editor};

/// How close to where somebody points a pupil or the ring around one is taken, in pixels of the screen.
const NEAR: f64 = 10.0;
/// How far a ring stays off the pupil, and how small it is at least, so that what became of that can be seen.
const GAP: f64 = 3.0;
const LEAST_RING: f64 = 8.0;

/// What there is to say about what was done last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EyeNotice {
    /// No red pupil is there.
    None,
    /// The photo takes no more.
    Full,
}

/// A place where a pupil is being looked for.
#[derive(Debug, Clone, PartialEq)]
struct Waiting {
    number: u64,
    search: EyeSearch,
    /// The eye that is moved there; without one it becomes another.
    replaces: Option<RedEye>,
    /// What the preview has there, while the file is to tell.
    rough: Option<Eye>,
}

/// What takes too long to be done while the photo is shown.
#[derive(Debug, Clone, Copy)]
pub struct EyeTask {
    number: u64,
    search: EyeSearch,
}

/// What came of it.
#[derive(Debug, Clone, Copy)]
pub struct EyeAnswer {
    number: u64,
    /// `None` when there was no picture to look at.
    found: Option<EyeFound>,
    size: (u32, u32),
}

/// What a pointer that is down does.
#[derive(Debug, Clone)]
struct Hold {
    /// The eye it takes along; none on the photo.
    eye: Option<RedEye>,
    from: [f64; 2],
    at: [f64; 2],
    scaling: f64,
    /// Whether it has not gone far enough yet to be more than a click.
    waits: bool,
}

/// A ring over the photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EyeMark {
    pub middle: [f64; 2],
    pub radius: f64,
    /// Whether the crop leaves its middle and nothing else is being looked for in its place.
    pub is_seen: bool,
}

/// What is to be seen of the eyes over a photo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EyeMarks {
    pub eyes: Vec<EyeMark>,
    /// Where pupils are being looked for.
    pub searched: Vec<EyeMark>,
}

/// The state of the tool. Pupils are found elsewhere: whenever there is a [`Self::task`] it is to be done, and what comes
/// of it to be [taken](Self::take).
#[derive(Debug, Clone)]
pub struct EyeTool {
    picked: Option<usize>,
    pub shows: bool,
    notice: Option<EyeNotice>,
    waiting: Vec<Waiting>,
    count: u64,
    hold: Option<Hold>,
}

impl Default for EyeTool {
    fn default() -> Self {
        Self { picked: None, shows: true, notice: None, waiting: Vec::new(), count: 0, hold: None }
    }
}

impl EyeTool {
    /// For another photo.
    pub fn forget(&mut self) {
        // What is being looked for must not be taken for something of the new one.
        *self = Self { count: self.count, ..Self::default() };
    }

    /// Whatever was held may be gone.
    pub fn let_go(&mut self) {
        self.hold = None;
        self.notice = None;
    }

    #[must_use]
    pub fn chosen(&self, editor: &Editor) -> Option<usize> {
        self.picked.filter(|index| *index < editor.eyes().len())
    }

    #[must_use]
    pub fn notice(&self) -> Option<EyeNotice> {
        self.notice
    }

    /// Whether something is being looked for that is to be part of the edit.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Whether that takes all pixels of the photo.
    #[must_use]
    pub fn needs_file(&self) -> bool {
        self.waiting.first().is_some_and(|waiting| waiting.search.unsure.is_some())
    }

    pub fn choose(&mut self, index: usize) {
        self.notice = None;
        self.picked = Some(index);
    }

    /// Leaves the chosen eye as red as it was. `goes_on` has the one after it chosen.
    pub fn remove(&mut self, editor: &mut Editor, goes_on: bool) {
        let Some(index) = self.chosen(editor) else { return };
        let gone = editor.eyes()[index].clone();
        editor.remove_eye(index);
        self.waiting.retain(|waiting| waiting.replaces.as_ref() != Some(&gone));
        self.hold = None;
        self.notice = None;
        self.picked = Some(index).filter(|index| goes_on && *index < editor.eyes().len());
    }

    /// Takes back what was clicked last while it is being looked for. Whether there was something.
    pub fn drop_last(&mut self) -> bool {
        self.notice = None;
        self.waiting.pop().is_some()
    }

    /// What is under a pointer: the ring that is closest there, else the photo.
    #[must_use]
    pub fn under(&self, editor: &Editor, at: [f64; 2], scaling: f64) -> Under {
        let rings = if self.shows { self.marks(editor, scaling).eyes } else { Vec::new() };
        let off = |ring: &EyeMark| far(ring.middle, at) - ring.radius.max(NEAR / scaling);
        let near = rings.iter().enumerate().filter(|(_, ring)| ring.is_seen).map(|(index, ring)| (index, off(ring)));
        let nearest = near.min_by(|(_, one), (_, other)| one.total_cmp(other));
        match nearest.filter(|(_, off)| *off <= 0.0) {
            Some((index, _)) => Under::Mark(index),
            None if is_in(editor.state().crop, at) => Under::Photo,
            None => Under::Outside,
        }
    }

    /// A pointer went down on what is [`Self::under`] it, which chooses an eye. Whether that begins something.
    pub fn press(&mut self, editor: &Editor, at: [f64; 2], scaling: f64) -> bool {
        let under = self.under(editor, at, scaling);
        let eye = match under {
            Under::Mark(index) => {
                self.choose(index);
                editor.eyes().get(index).cloned()
            }
            _ => None,
        };
        self.hold = (under != Under::Outside).then_some(Hold { eye, from: at, at, scaling, waits: true });
        self.hold.is_some()
    }

    pub fn go_to(&mut self, at: [f64; 2]) {
        if let Some(hold) = &mut self.hold {
            hold.waits &= far(hold.from, at) * hold.scaling < SLOP;
            hold.at = at;
        }
    }

    /// The pointer was let go of: a click looks for a pupil there, and an eye that was dragged becomes one where it is.
    pub fn release(&mut self, editor: &Editor) {
        let Some(hold) = self.hold.take() else { return };
        match &hold.eye {
            Some(eye) if !hold.waits => {
                let search = searched(editor, hold.moved(editor, eye), hold.scaling);
                self.waiting.retain(|waiting| waiting.replaces.as_ref() != Some(eye));
                self.wait(search, Some(eye.clone()));
            }
            None if hold.waits => self.add(editor, searched(editor, hold.at, hold.scaling)),
            _ => {}
        }
    }

    /// The pointer was taken away, which leaves all as it was.
    pub fn cancel(&mut self) {
        self.hold = None;
    }

    fn add(&mut self, editor: &Editor, search: EyeSearch) {
        let news = self.waiting.iter().filter(|waiting| waiting.replaces.is_none());
        // The second click of a double one.
        if news.clone().any(|waiting| far(waiting.search.at, search.at) < search.reach) {
            return;
        }
        if editor.eyes().len() + news.count() >= MAX_EYES {
            self.notice = Some(EyeNotice::Full);
            return;
        }
        self.picked = None;
        self.wait(search, None);
    }

    fn wait(&mut self, search: EyeSearch, replaces: Option<RedEye>) {
        self.notice = None;
        self.count += 1;
        self.waiting.push(Waiting { number: self.count, search, replaces, rough: None });
    }

    /// What is next to be done elsewhere.
    #[must_use]
    pub fn task(&self) -> Option<EyeTask> {
        self.waiting.first().map(|Waiting { number, search, .. }| EyeTask { number: *number, search: *search })
    }

    /// Goes on with what was found, unless nobody waits for it any more.
    pub fn take(&mut self, editor: &mut Editor, answer: EyeAnswer) {
        let EyeAnswer { number, found, size } = answer;
        let Some(place) = self.waiting.iter().position(|waiting| waiting.number == number) else { return };
        let waiting = &mut self.waiting[place];
        let eye = match found {
            Some(EyeFound { eye, is_sure: false }) => {
                waiting.rough = eye;
                waiting.search = waiting.search.in_file(size);
                return;
            }
            Some(EyeFound { eye, .. }) => eye,
            None => waiting.rough,
        };
        let done = self.waiting.remove(place);
        let eyes = editor.eyes();
        let index = done.replaces.as_ref().map_or(Some(eyes.len()), |old| eyes.iter().position(|eye| eye == old));
        // An undo may have taken it away.
        let Some(index) = index else { return };
        let Some(Eye { at, radius, least }) = eye else {
            self.notice = Some(EyeNotice::None);
            return;
        };
        let is_known =
            |(other, eye): &(usize, &RedEye)| *other != index && far(eye.at, at) < eye.radius.max(radius) / 2.0;
        if let Some((known, _)) = eyes.iter().enumerate().find(is_known) {
            // No pupil is ever darkened twice.
            self.choose(known);
        } else if editor.set_eye(index, RedEye { at, radius, least }) {
            self.choose(index);
        } else {
            self.notice = Some(EyeNotice::Full);
        }
    }

    /// Goes on with what the preview had, as the file is not to be had.
    pub fn go_without_file(&mut self, editor: &mut Editor) {
        if let Some(EyeTask { number, .. }) = self.task().filter(|_| self.needs_file()) {
            self.take(editor, EyeAnswer { number, found: None, size: (0, 0) });
        }
    }

    /// What is to be seen over the photo.
    #[must_use]
    pub fn marks(&self, editor: &Editor, scaling: f64) -> EyeMarks {
        let (map, crop) = (editor.mask_map(), editor.state().crop);
        let hold = self.hold.as_ref().filter(|hold| !hold.waits);
        let ring = |eye: &RedEye| {
            let place = map.to_frame(eye.at);
            let own = hold.filter(|hold| hold.eye.as_ref() == Some(eye));
            EyeMark {
                middle: own.map_or(place, |hold| hold.moved(editor, eye)),
                radius: (eye.radius * map.scale_at(place) + GAP / scaling).max(LEAST_RING / scaling),
                is_seen: is_in(crop, place)
                    && !self.waiting.iter().any(|waiting| waiting.replaces.as_ref() == Some(eye)),
            }
        };
        let searched = self.waiting.iter().map(|waiting| EyeMark {
            middle: map.to_frame(waiting.search.at),
            radius: LEAST_RING / scaling,
            is_seen: true,
        });
        EyeMarks { eyes: editor.eyes().iter().map(ring).collect(), searched: searched.collect() }
    }
}

impl Hold {
    /// Where the eye it takes along is in the frame.
    fn moved(&self, editor: &Editor, eye: &RedEye) -> [f64; 2] {
        let [x, y] = editor.mask_map().to_frame(eye.at);
        [x + self.at[0] - self.from[0], y + self.at[1] - self.from[1]]
    }
}

/// A search around a point of the frame.
fn searched(editor: &Editor, at: [f64; 2], scaling: f64) -> EyeSearch {
    let map = editor.mask_map();
    let place: Place = in_photo(map.to_photo(at), editor.size());
    EyeSearch::new(place, NEAR / scaling / map.scale_at(map.to_frame(place)))
}

impl EyeTask {
    /// Whether it is to be done with all pixels of the photo instead of the preview.
    #[must_use]
    pub fn needs_file(&self) -> bool {
        self.search.unsure.is_some()
    }

    /// Looks at the preview, the picture of `room`.
    #[must_use]
    pub fn run(&self, room: &Darkroom) -> EyeAnswer {
        let file = room.file();
        self.run_in_file(&file.pixels, (file.width, file.height))
    }

    /// Looks at all pixels of the photo, RGBA and in the space of its preview.
    #[must_use]
    pub fn run_in_file(&self, bytes: &[u8], size: (u32, u32)) -> EyeAnswer {
        let pixels = Pixels { size, bytes };
        let found = pixels.is_whole().then(|| {
            let Ok(found) = self.search.run(&pixels);
            found
        });
        EyeAnswer { number: self.number, found, size }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spots::Retouching;
    use crate::spots::tests::wall;
    use crate::{Image, Ratio, Stage};

    /// A preview, the photo of which has five times as many pixels along each side.
    const PREVIEW: (u32, u32) = (400, 300);
    const SIZE: (u32, u32) = (2000, 1500);
    /// How large a pixel of the photo is on the screen.
    const SCALING: f64 = 0.4;
    /// Where the pupils are in the photo, and how large.
    const LARGE: ([f64; 2], f64) = ([600.0, 500.0], 40.0);
    const SMALL: ([f64; 2], f64) = ([1800.0, 500.0], 10.0);

    /// Skin with two eyes in it.
    fn faces((width, height): (u32, u32)) -> Image {
        let scale = f64::from(SIZE.0) / f64::from(width);
        let pixel = |x: u32, y: u32| {
            let at = [x, y].map(|at| (f64::from(at) + 0.5) * scale);
            let off = [LARGE, SMALL].map(|(middle, radius)| far(middle, at) / radius);
            let off = off[0].min(off[1]);
            if off < 1.0 {
                [190, 40, 45, 255]
            } else if off < 2.0 {
                [70, 105, 135, 255]
            } else {
                [205, 155, 130, 255]
            }
        };
        let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y))).collect();
        Image { width, height, pixels }
    }

    struct Desk {
        room: Darkroom,
        file: Option<Image>,
        editor: Editor,
        tool: EyeTool,
    }

    impl Desk {
        fn new() -> Self {
            Self {
                room: Darkroom::scaled(faces(PREVIEW), 0.2, elea_color::Space::Srgb),
                file: Some(faces(SIZE)),
                editor: Editor::of(SIZE),
                tool: EyeTool::default(),
            }
        }

        fn drag(&mut self, path: &[[f64; 2]]) {
            assert!(self.tool.press(&self.editor, path[0], SCALING));
            for at in &path[1..] {
                self.tool.go_to(*at);
            }
            self.tool.release(&self.editor);
        }

        /// How often the file was looked at.
        fn find(&mut self) -> usize {
            let mut count = 0;
            while let Some(task) = self.tool.task() {
                if !task.needs_file() {
                    self.tool.take(&mut self.editor, task.run(&self.room));
                } else if let Some(file) = &self.file {
                    count += 1;
                    self.tool.take(&mut self.editor, task.run_in_file(&file.pixels, SIZE));
                } else {
                    count += 1;
                    self.tool.go_without_file(&mut self.editor);
                }
            }
            count
        }

        fn click(&mut self, at: [f64; 2]) -> usize {
            self.drag(&[at]);
            self.find()
        }

        fn chosen(&self) -> Option<usize> {
            self.tool.chosen(&self.editor)
        }

        fn is_at(&self, index: usize, (at, radius): ([f64; 2], f64)) -> bool {
            let eye = &self.editor.eyes()[index];
            let is_as_large = (1.0..2.0).contains(&(eye.radius * 2000.0 / radius));
            is_as_large && far(eye.at.map(|at| at * 2000.0), at) < 0.3 * radius
        }
    }

    #[test]
    fn a_click_finds_a_large_pupil_in_the_preview_and_a_small_one_in_the_file() {
        let mut desk = Desk::new();
        assert_eq!(desk.click([610.0, 495.0]), 0);
        assert_eq!((desk.chosen(), desk.tool.notice(), desk.editor.eyes().len()), (Some(0), None, 1));
        assert!(desk.is_at(0, LARGE), "{:?}", desk.editor.eyes());

        desk.drag(&[SMALL.0, [1801.0, 501.0]]);
        assert!(desk.tool.is_searching() && !desk.tool.needs_file());
        let [searched] = desk.tool.marks(&desk.editor, SCALING).searched[..] else { panic!("one place") };
        assert!(far(searched.middle, [1801.0, 501.0]) < 2.0, "{searched:?}");
        assert_eq!(desk.find(), 1);
        assert!(desk.is_at(1, SMALL), "{:?}", desk.editor.eyes());
        assert_eq!((desk.chosen(), desk.editor.stages().len()), (Some(1), 3));
        assert!(!desk.tool.is_searching() && !desk.tool.needs_file());
    }

    #[test]
    fn without_the_file_the_preview_has_to_do() {
        let mut desk = Desk { file: None, ..Desk::new() };
        desk.tool.go_without_file(&mut desk.editor);
        assert_eq!(desk.click([1000.0, 1000.0]), 1);
        assert_eq!((desk.tool.notice(), desk.editor.eyes().len()), (Some(EyeNotice::None), 0));
        desk.drag(&[LARGE.0]);
        let task = desk.tool.task().expect("a task");
        desk.tool.take(&mut desk.editor, task.run_in_file(&[0; 8], SIZE));
        assert_eq!(desk.tool.notice(), Some(EyeNotice::None), "a file without all its pixels tells nothing");
    }

    #[test]
    fn where_no_pupil_is_nothing_changes() {
        let mut desk = Desk::new();
        assert_eq!(desk.click([1000.0, 1000.0]), 1);
        assert_eq!((desk.tool.notice(), desk.chosen()), (Some(EyeNotice::None), None));
        assert!(!desk.editor.state().can_undo && desk.editor.eyes().is_empty());
        desk.click(LARGE.0);
        assert_eq!(desk.tool.notice(), None);
    }

    #[test]
    fn a_pupil_is_never_darkened_twice() {
        let mut desk = Desk::new();
        desk.drag(&[LARGE.0]);
        desk.drag(&[[603.0, 500.0]]);
        desk.drag(&[SMALL.0]);
        desk.find();
        assert_eq!((desk.editor.eyes().len(), desk.chosen()), (2, Some(1)), "a double click is one");
        desk.tool.shows = false;
        desk.click(LARGE.0);
        assert_eq!((desk.editor.eyes().len(), desk.chosen(), desk.tool.notice()), (2, Some(0), None));
    }

    #[test]
    fn a_ring_is_dragged_to_another_pupil_or_stays() {
        let mut desk = Desk::new();
        desk.click(LARGE.0);
        assert_eq!(desk.tool.under(&desk.editor, [640.0, 500.0], SCALING), Under::Mark(0));
        assert!(desk.tool.press(&desk.editor, [640.0, 500.0], SCALING));
        desk.tool.go_to([1840.0, 500.0]);
        let marks = desk.tool.marks(&desk.editor, SCALING);
        assert!(far(marks.eyes[0].middle, SMALL.0) < 12.0 && marks.eyes[0].is_seen);
        desk.tool.release(&desk.editor);
        assert!(!desk.tool.marks(&desk.editor, SCALING).eyes[0].is_seen, "until something is found");
        desk.find();
        assert!(desk.is_at(0, SMALL), "{:?}", desk.editor.eyes());
        assert_eq!((desk.editor.eyes().len(), desk.editor.stages().len()), (1, 3));

        desk.drag(&[SMALL.0, [1000.0, 1000.0]]);
        desk.find();
        assert!(desk.is_at(0, SMALL) && desk.tool.notice() == Some(EyeNotice::None));
        desk.click(LARGE.0);
        desk.drag(&[LARGE.0, SMALL.0]);
        desk.find();
        assert_eq!((desk.editor.eyes().len(), desk.chosen()), (2, Some(0)), "the other is there already");
        assert!(desk.is_at(1, LARGE));
    }

    #[test]
    fn what_is_no_click_and_what_is_taken_away_does_nothing() {
        let mut desk = Desk::new();
        desk.click(LARGE.0);
        desk.drag(&[[1000.0, 1000.0], [1100.0, 1000.0]]);
        assert!(desk.tool.press(&desk.editor, LARGE.0, SCALING));
        desk.tool.go_to(SMALL.0);
        desk.tool.cancel();
        desk.tool.release(&desk.editor);
        assert!(desk.tool.press(&desk.editor, SMALL.0, SCALING));
        desk.tool.let_go();
        desk.tool.release(&desk.editor);
        assert!(!desk.tool.is_searching() && desk.is_at(0, LARGE));
        assert!(!desk.tool.press(&desk.editor, [2300.0, 60.0], SCALING), "beside the photo");
        assert_eq!(desk.tool.under(&desk.editor, [2300.0, 60.0], SCALING), Under::Outside);
        desk.tool.shows = false;
        assert_eq!(desk.tool.under(&desk.editor, LARGE.0, SCALING), Under::Photo);
    }

    #[test]
    fn what_nobody_waits_for_any_more_changes_nothing() {
        let mut desk = Desk::new();
        desk.drag(&[LARGE.0]);
        let answer = desk.tool.task().expect("a task").run(&desk.room);
        assert!(desk.tool.drop_last() && !desk.tool.drop_last());
        desk.tool.take(&mut desk.editor, answer);
        desk.tool.forget();
        desk.drag(&[LARGE.0]);
        desk.tool.take(&mut desk.editor, answer);
        assert_eq!(desk.editor.eyes(), [], "it was found in another photo");
        desk.find();

        desk.drag(&[LARGE.0, SMALL.0]);
        desk.editor.undo();
        desk.find();
        assert!(desk.editor.eyes().is_empty() && !desk.tool.is_searching());
    }

    #[test]
    fn a_removed_eye_is_red_again_and_leaves_nothing_behind() {
        let mut desk = Desk::new();
        desk.click(LARGE.0);
        desk.click(SMALL.0);
        desk.tool.choose(0);
        desk.drag(&[LARGE.0, [1000.0, 1000.0]]);
        desk.tool.remove(&mut desk.editor, true);
        assert!(!desk.tool.is_searching() && desk.is_at(0, SMALL));
        assert_eq!((desk.chosen(), desk.editor.eyes().len()), (Some(0), 1));
        desk.tool.remove(&mut desk.editor, false);
        desk.tool.remove(&mut desk.editor, false);
        assert_eq!((desk.chosen(), desk.editor.eyes().len()), (None, 0));
        let retouching = desk.editor.retouching().clone();
        assert_eq!(desk.room.retouched(&retouching).picture(), desk.room.file());
    }

    #[test]
    fn a_photo_takes_no_more_than_it_can_have() {
        let mut desk = Desk::new();
        let eye = |index: u32| RedEye { at: [f64::from(index) / 100.0, 0.7], radius: 0.001, least: 2.0 };
        let eyes = (0..99).map(eye).collect();
        desk.editor.go_back_to(&Stage::original().with_retouching(Retouching { eyes, ..Retouching::default() }));
        desk.drag(&[LARGE.0]);
        desk.drag(&[SMALL.0]);
        assert_eq!(desk.tool.notice(), Some(EyeNotice::Full));
        desk.find();
        assert_eq!((desk.editor.eyes().len(), desk.chosen()), (100, Some(99)));
    }

    #[test]
    fn rings_are_where_the_photo_shows_and_never_too_small_to_be_seen() {
        let mut desk = Desk::new();
        desk.click(SMALL.0);
        let ring = |desk: &Desk| desk.tool.marks(&desk.editor, SCALING).eyes[0];
        assert!((ring(&desk).radius - LEAST_RING / SCALING).abs() < 1.0);
        let close = desk.tool.marks(&desk.editor, 8.0).eyes[0];
        assert!((close.radius - desk.editor.eyes()[0].radius * 2000.0 - GAP / 8.0).abs() < 0.1);
        desk.editor.turn(1);
        assert!(far(ring(&desk).middle, [1000.0, 1800.0]) < 5.0, "{:?}", ring(&desk));
        desk.editor.turn(3);
        desk.editor.set_ratio(Ratio::Square);
        assert!(!ring(&desk).is_seen);
        assert_eq!(desk.tool.under(&desk.editor, ring(&desk).middle, SCALING), Under::Outside);
    }

    #[test]
    fn a_photo_without_eyes_has_none() {
        let mut desk = Desk { room: Darkroom::new(wall(PREVIEW, &[])), ..Desk::new() };
        desk.file = Some(wall(SIZE, &[]));
        desk.click(LARGE.0);
        assert_eq!((desk.tool.notice(), desk.editor.eyes().len()), (Some(EyeNotice::None), 0));
    }
}
