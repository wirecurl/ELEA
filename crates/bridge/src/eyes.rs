//! Correcting the red eyes of a photo in the editor. C++ gives points in pixels of the frame of the crop.

use elea_library::{EyeMark, EyeNotice, MAX_EYES};

use crate::{Darkroom, Editor, ffi, place};

pub struct EyeTool(elea_library::EyeTool);
pub struct EyeTask(Option<elea_library::EyeTask>);
pub struct EyeAnswer(Option<elea_library::EyeAnswer>);

pub(crate) fn new_eye_tool() -> Box<EyeTool> {
    Box::new(EyeTool(elea_library::EyeTool::default()))
}

pub(crate) fn most_eyes() -> usize {
    MAX_EYES
}

fn marks(marks: Vec<EyeMark>) -> Vec<ffi::EyeMark> {
    let mark = |EyeMark { middle: [x, y], radius, is_seen }| ffi::EyeMark { is_seen, x, y, radius };
    marks.into_iter().map(mark).collect()
}

impl EyeTool {
    pub(crate) fn forget(&mut self) {
        self.0.forget();
    }

    pub(crate) fn let_go(&mut self) {
        self.0.let_go();
    }

    pub(crate) fn chosen(&self, editor: &Editor) -> i32 {
        place(self.0.chosen(&editor.0))
    }

    pub(crate) fn notice(&self) -> ffi::EyeNotice {
        match self.0.notice() {
            None => ffi::EyeNotice::Nothing,
            Some(EyeNotice::None) => ffi::EyeNotice::NoPupil,
            Some(EyeNotice::Full) => ffi::EyeNotice::Full,
        }
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.0.is_searching()
    }

    pub(crate) fn needs_file(&self) -> bool {
        self.0.needs_file()
    }

    pub(crate) fn shows(&self) -> bool {
        self.0.shows
    }

    pub(crate) fn set_shows(&mut self, shows: bool) {
        self.0.shows = shows;
    }

    pub(crate) fn choose(&mut self, index: u32) {
        self.0.choose(crate::at(index));
    }

    pub(crate) fn remove(&mut self, editor: &mut Editor, goes_on: bool) {
        self.0.remove(&mut editor.0, goes_on);
    }

    pub(crate) fn drop_last(&mut self) -> bool {
        self.0.drop_last()
    }

    pub(crate) fn under(&self, editor: &Editor, x: f64, y: f64, scaling: f64) -> ffi::Under {
        self.0.under(&editor.0, [x, y], scaling).into()
    }

    pub(crate) fn press(&mut self, editor: &Editor, x: f64, y: f64, scaling: f64) -> bool {
        self.0.press(&editor.0, [x, y], scaling)
    }

    pub(crate) fn go_to(&mut self, x: f64, y: f64) {
        self.0.go_to([x, y]);
    }

    pub(crate) fn release(&mut self, editor: &Editor) {
        self.0.release(&editor.0);
    }

    pub(crate) fn cancel(&mut self) {
        self.0.cancel();
    }

    pub(crate) fn marks(&self, editor: &Editor, scaling: f64) -> ffi::EyeMarks {
        let elea_library::EyeMarks { eyes, searched } = self.0.marks(&editor.0, scaling);
        ffi::EyeMarks { eyes: marks(eyes), searched: marks(searched) }
    }

    pub(crate) fn task(&self) -> Box<EyeTask> {
        Box::new(EyeTask(self.0.task()))
    }

    pub(crate) fn take(&mut self, editor: &mut Editor, answer: &EyeAnswer) {
        if let Some(answer) = answer.0 {
            self.0.take(&mut editor.0, answer);
        }
    }

    pub(crate) fn go_without_file(&mut self, editor: &mut Editor) {
        self.0.go_without_file(&mut editor.0);
    }
}

impl EyeTask {
    pub(crate) fn is_due(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn needs_file(&self) -> bool {
        self.0.is_some_and(|task| task.needs_file())
    }

    pub(crate) fn run(&self, room: &Darkroom) -> Box<EyeAnswer> {
        Box::new(EyeAnswer(self.0.map(|task| task.run(&room.0))))
    }

    pub(crate) fn run_in_file(&self, pixels: &[u8], width: u32, height: u32) -> Box<EyeAnswer> {
        Box::new(EyeAnswer(self.0.map(|task| task.run_in_file(pixels, (width, height)))))
    }
}
