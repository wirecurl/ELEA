//! Setting the spots of a photo in the editor. C++ gives points in pixels of the frame of the crop.

use elea_library::spot_shape::MAX_SPOTS;
use elea_library::{SpotNotice, SpotTrail, Under};

use crate::{Darkroom, Editor, ffi, place};

pub struct SpotTool(elea_library::SpotTool);
pub struct SpotSearch(Option<elea_library::SpotSearch>);
pub struct SpotAnswer(Option<elea_library::SpotAnswer>);

pub(crate) fn new_spot_tool() -> Box<SpotTool> {
    Box::new(SpotTool(elea_library::SpotTool::default()))
}

pub(crate) fn most_spots() -> usize {
    MAX_SPOTS
}

fn points(points: &[[f64; 2]]) -> Vec<ffi::Spot> {
    points.iter().map(|[x, y]| ffi::Spot { x: *x, y: *y }).collect()
}

fn lines(lines: &[Vec<[f64; 2]>]) -> Vec<ffi::Line> {
    lines.iter().map(|line| ffi::Line { points: points(line) }).collect()
}

fn trail(SpotTrail { points: along, width, outline }: &SpotTrail) -> ffi::SpotTrail {
    ffi::SpotTrail { points: points(along), width: *width, outline: lines(outline) }
}

impl From<Under> for ffi::Under {
    fn from(under: Under) -> Self {
        match under {
            Under::Outside => Self::Outside,
            Under::Photo => Self::Photo,
            Under::Mark(_) => Self::Mark,
            Under::Chosen => Self::Chosen,
            Under::Source => Self::Source,
        }
    }
}

impl SpotTool {
    pub(crate) fn forget(&mut self) {
        self.0.forget();
    }

    pub(crate) fn let_go(&mut self) {
        self.0.let_go();
    }

    pub(crate) fn chosen(&self, editor: &Editor) -> i32 {
        place(self.0.chosen(&editor.0))
    }

    pub(crate) fn notice(&self) -> ffi::SpotNotice {
        match self.0.notice() {
            None => ffi::SpotNotice::Nothing,
            Some(SpotNotice::Poor) => ffi::SpotNotice::Poor,
            Some(SpotNotice::None) => ffi::SpotNotice::NoPatch,
            Some(SpotNotice::Full) => ffi::SpotNotice::Full,
        }
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.0.is_searching()
    }

    pub(crate) fn is_sizing(&self) -> bool {
        self.0.is_sizing()
    }

    pub(crate) fn size(&self, editor: &Editor) -> f64 {
        self.0.size(&editor.0)
    }

    pub(crate) fn copies(&self, editor: &Editor) -> bool {
        self.0.copies(&editor.0)
    }

    pub(crate) fn shows(&self) -> bool {
        self.0.shows
    }

    pub(crate) fn set_shows(&mut self, shows: bool) {
        self.0.shows = shows;
    }

    pub(crate) fn leave(&mut self) {
        self.0.leave();
    }

    pub(crate) fn choose(&mut self, editor: &Editor, index: u32) {
        self.0.choose(&editor.0, crate::at(index));
    }

    pub(crate) fn resize(&mut self, size: f64) {
        self.0.resize(size);
    }

    pub(crate) fn settle_size(&mut self, editor: &Editor) {
        self.0.settle_size(&editor.0);
    }

    pub(crate) fn set_copies(&mut self, editor: &mut Editor, copies: bool) {
        self.0.set_copies(&mut editor.0, copies);
    }

    pub(crate) fn remove(&mut self, editor: &mut Editor, goes_on: bool) {
        self.0.remove(&mut editor.0, goes_on);
    }

    pub(crate) fn nudge(&mut self, editor: &mut Editor, right: i32, down: i32, is_far: bool) {
        self.0.nudge(&mut editor.0, f64::from(right), f64::from(down), is_far);
    }

    pub(crate) fn drop_last(&mut self) -> bool {
        self.0.drop_last()
    }

    pub(crate) fn under(&self, editor: &Editor, x: f64, y: f64, near: f64) -> ffi::Under {
        self.0.under(&editor.0, [x, y], near).into()
    }

    pub(crate) fn press(&mut self, editor: &Editor, x: f64, y: f64, near: f64, scaling: f64) -> bool {
        self.0.press(&editor.0, [x, y], near, scaling)
    }

    pub(crate) fn go_to(&mut self, editor: &mut Editor, x: f64, y: f64) {
        self.0.go_to(&mut editor.0, [x, y]);
    }

    pub(crate) fn release(&mut self, editor: &mut Editor) {
        self.0.release(&mut editor.0);
    }

    pub(crate) fn cancel(&mut self, editor: &mut Editor) {
        self.0.cancel(&mut editor.0);
    }

    pub(crate) fn marks(&self, editor: &Editor) -> ffi::SpotMarks {
        let marks = self.0.marks(&editor.0);
        let places = marks.places.into_iter().map(|place| {
            let [[x, y], [source_x, source_y]] = place.unwrap_or_default();
            ffi::SpotPlace { is_seen: place.is_some(), x, y, source_x, source_y }
        });
        ffi::SpotMarks {
            places: places.collect(),
            outline: lines(&marks.outline),
            source: lines(&marks.source),
            is_changing: marks.is_changing,
            searched: marks.searched.iter().map(trail).collect(),
            drawn: marks.drawn.iter().map(trail).collect(),
        }
    }

    pub(crate) fn radius_at(&self, editor: &Editor, x: f64, y: f64) -> f64 {
        self.0.radius_at(&editor.0, [x, y])
    }

    pub(crate) fn search(&self, editor: &Editor) -> Box<SpotSearch> {
        Box::new(SpotSearch(self.0.search(&editor.0)))
    }

    pub(crate) fn take(&mut self, editor: &mut Editor, answer: &SpotAnswer) {
        if let Some(answer) = &answer.0 {
            self.0.take(&mut editor.0, answer.clone());
        }
    }
}

impl SpotSearch {
    pub(crate) fn is_due(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn run(&self, room: &Darkroom) -> Box<SpotAnswer> {
        Box::new(SpotAnswer(self.0.clone().map(|search| search.run(&room.0))))
    }
}
