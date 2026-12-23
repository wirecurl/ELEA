//! Editing one photo: every state it went through since it was opened, to go back and forth between.

use std::time::{Duration, Instant};

use elea_protocol::PhotoEdit;

use super::Settings;
use super::draft::{Draft, Grip, Ratio, Rect, Size};
use super::settings::is_same;

/// Pauses this short between two changes of the same thing, as with an arrow key, do not make two steps.
const PAUSE: Duration = Duration::from_secs(1);
/// The most steps the server takes with one edit, and the most bytes of them that surely fit into a request.
const MAX_STEPS: usize = 200;
const MAX_BYTES: usize = 800_000;

/// What was changed: one change after the other of the same thing is one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Crop,
    Straighten,
}

#[derive(Debug, Clone)]
struct Step {
    draft: Draft,
    subject: Option<Subject>,
    /// The step an undo leads to.
    before: usize,
}

/// Until when a change of the same thing still belongs to the last step.
#[derive(Debug, Clone, Copy)]
enum Joins {
    Never,
    /// While it is dragged.
    Always,
    Until(Instant),
}

/// Going back only moves to another step. Nothing is ever taken out, so the steps saved with the edit tell all of it.
#[derive(Debug, Clone)]
pub struct Editor {
    size: Size,
    /// The edit the photo was opened with.
    saved: Option<Settings>,
    /// Whether the server could not draw that, so saving it again tries again.
    failed: bool,
    steps: Vec<Step>,
    at: usize,
    /// The steps a redo leads to, the next one last.
    ahead: Vec<usize>,
    joins: Joins,
    /// The draft a drag began with.
    held: Option<Draft>,
}

/// What an [`Editor`] shows. The crop is in pixels of the photo after its quarter turns, as the frame is.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the state")]
pub struct EditorState {
    /// Of the photo as displayed.
    pub width: f64,
    pub height: f64,
    pub mirrored: bool,
    pub quarter_turns: u8,
    pub straighten: f64,
    pub frame_width: f64,
    pub frame_height: f64,
    pub crop: Rect,
    /// The whole pixels the server will cut out.
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub ratio: Ratio,
    pub upright: bool,
    pub has_orientation: bool,
    /// Whether it neither turns nor crops.
    pub plain: bool,
    /// Whether closing would lose something.
    pub unsaved: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl Editor {
    /// An editor of a photo of `size` pixels as displayed that nobody edited yet.
    #[must_use]
    pub fn of(size: (u32, u32)) -> Self {
        Self::new((size.0.max(1), size.1.max(1)), None, false)
    }

    pub(super) fn new((width, height): (u32, u32), saved: Option<Settings>, failed: bool) -> Self {
        let size = Size { width: f64::from(width), height: f64::from(height) };
        let draft = Draft::of(&Settings::geometry_of(saved.as_ref()), size);
        let steps = vec![Step { draft, subject: None, before: 0 }];
        Self { size, saved, failed, steps, at: 0, ahead: Vec::new(), joins: Joins::Never, held: None }
    }

    #[must_use]
    pub fn state(&self) -> EditorState {
        let draft = self.draft();
        let frame = draft.frame(self.size);
        let edit = draft.edit(self.size);
        let pixels = edit.crop_of(whole(frame.width), whole(frame.height));
        EditorState {
            width: self.size.width,
            height: self.size.height,
            mirrored: draft.mirrored,
            quarter_turns: draft.quarter_turns,
            straighten: draft.straighten,
            frame_width: frame.width,
            frame_height: frame.height,
            crop: draft.crop(self.size),
            pixel_width: pixels.width,
            pixel_height: pixels.height,
            ratio: draft.ratio,
            upright: draft.upright,
            has_orientation: draft.has_orientation(),
            plain: is_same(&edit, &PhotoEdit::none()),
            unsaved: !is_same(&edit, &Settings::geometry_of(self.saved.as_ref())),
            can_undo: self.at > 0,
            can_redo: !self.ahead.is_empty(),
        }
    }

    /// Turns the photo clockwise by quarters.
    pub fn turn(&mut self, quarters: u8) {
        self.change(self.draft().turned(quarters), None);
    }

    pub fn mirror(&mut self) {
        self.change(self.draft().mirrored(), None);
    }

    /// Straightens by `degrees`, or as far towards it as the photo is large enough for.
    pub fn straighten(&mut self, degrees: f64) {
        self.change(self.draft().straightened(self.size, degrees), Some(Subject::Straighten));
    }

    /// Whether the photo is large enough to be cut to a ratio.
    #[must_use]
    pub fn takes_ratio(&self, ratio: Ratio) -> bool {
        self.draft().with_ratio(self.size, ratio).is_some()
    }

    pub fn set_ratio(&mut self, ratio: Ratio) {
        if let Some(draft) = self.draft().with_ratio(self.size, ratio) {
            self.change(draft, None);
        }
    }

    pub fn set_upright(&mut self, upright: bool) {
        if let Some(draft) = self.draft().with_upright(self.size, upright) {
            self.change(draft, None);
        }
    }

    /// Takes hold of the crop as it is, for [`Self::drag`].
    pub fn grab(&mut self) {
        self.held = Some(self.draft());
    }

    /// Drags the crop, or a side or corner of it, by pixels of the photo since [`Self::grab`], so what a pointer lost at
    /// an edge comes back with it.
    pub fn drag(&mut self, grip: Grip, x: f64, y: f64) {
        let from = self.held.unwrap_or_else(|| self.draft());
        self.change(from.dragged(self.size, grip, x, y), Some(Subject::Crop));
    }

    /// The end of a drag or of a key press.
    pub fn settle(&mut self) {
        self.held = None;
        if matches!(self.joins, Joins::Always) {
            self.joins = Joins::Until(Instant::now() + PAUSE);
        }
    }

    /// Takes turn and crop away.
    pub fn reset(&mut self) {
        self.change(Draft::of(&PhotoEdit::none(), self.size), None);
    }

    pub fn undo(&mut self) {
        if self.at > 0 {
            self.ahead.push(self.at);
            self.at = self.steps[self.at].before;
            self.joins = Joins::Never;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.ahead.pop() {
            self.at = next;
            self.joins = Joins::Never;
        }
    }

    /// Whether there is something to send: a change, or an edit to have drawn once more.
    #[must_use]
    pub fn is_worth_saving(&self) -> bool {
        self.failed || self.state().unsaved
    }

    /// The edit to save, none for the file as it is, and how it came to be; the last step is the edit. All but turn and
    /// crop stays as `now` has it, what the photo shows by now.
    pub(super) fn result(&self, now: Option<&Settings>) -> (Option<Settings>, Vec<PhotoEdit>) {
        let geometry = |step: &Step| step.draft.edit(self.size);
        let mut steps: Vec<PhotoEdit> = self.steps.iter().skip(1).map(geometry).collect();
        let shown = geometry(&self.steps[self.at]);
        if self.at != self.steps.len() - 1 || steps.is_empty() {
            steps.push(shown.clone());
        }
        steps.dedup_by(|next, step| is_same(next, step));
        // Of two alike the later one was left out, so the last may differ from what is shown by rounding.
        if let Some(last) = steps.last_mut() {
            *last = shown.clone();
        }
        let edit = Settings::with_geometry(now, &shown);
        let bytes = Settings::to_send(now, &shown).to_string().len() + "{\"edit\":},".len();
        (edit, thinned(&steps, MAX_STEPS.min(MAX_BYTES / bytes).max(1)))
    }

    fn draft(&self) -> Draft {
        self.steps[self.at].draft
    }

    fn change(&mut self, draft: Draft, subject: Option<Subject>) {
        if is_same(&draft.edit(self.size), &self.draft().edit(self.size)) {
            // The ratio and the like are no part of the photo yet.
            self.steps[self.at].draft = draft;
            return;
        }
        let last = self.steps.len() - 1;
        let goes_on = match self.joins {
            Joins::Never => false,
            Joins::Always => true,
            Joins::Until(end) => Instant::now() < end,
        };
        if goes_on && subject.is_some() && self.at == last && self.steps[last].subject == subject {
            self.steps[last].draft = draft;
            self.joins = Joins::Always;
            return;
        }
        if self.at != last {
            // The state gone back to follows the ones left behind, so that the steps read in order.
            let back = self.steps[self.at].clone();
            self.steps.push(back);
        }
        self.steps.push(Step { draft, subject, before: self.steps.len() - 1 });
        self.at = self.steps.len() - 1;
        self.ahead.clear();
        self.joins = if subject.is_some() { Joins::Always } else { Joins::Never };
    }
}

/// Evenly fewer steps, the last always among them.
fn thinned(steps: &[PhotoEdit], most: usize) -> Vec<PhotoEdit> {
    if steps.len() <= most {
        return steps.to_vec();
    }
    let last = steps.len() - 1;
    let place = |index: usize| if most == 1 { last } else { index * last / (most - 1) };
    (0..most).map(|index| steps[place(index)].clone()).collect()
}

/// A side of a photo, which was whole to begin with.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it came from a u32")]
fn whole(side: f64) -> u32 {
    side as u32
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::settings::tests::settings;
    use super::*;

    const SIZE: (u32, u32) = (4000, 3000);
    const RIGHT: Grip = Grip { x: 1, y: 0 };

    fn turns(steps: &[PhotoEdit]) -> Vec<u8> {
        steps.iter().map(|step| step.quarter_turns).collect()
    }

    #[test]
    fn steps_are_undone_and_done_again() {
        let mut editor = Editor::new(SIZE, None, false);
        let start = editor.state();
        assert!(!start.unsaved && start.plain && !start.can_undo && !start.can_redo);
        editor.undo();
        editor.turn(1);
        editor.mirror();
        let mirrored = editor.state();
        assert!(mirrored.unsaved && mirrored.can_undo && !mirrored.plain);
        assert_eq!((mirrored.frame_width, mirrored.pixel_width), (3000.0, 3000));
        editor.undo();
        assert_eq!((editor.state().quarter_turns, editor.state().mirrored), (1, false));
        editor.undo();
        assert_eq!(EditorState { can_redo: false, ..editor.state() }, start);
        editor.redo();
        editor.redo();
        assert_eq!(editor.state(), mirrored);
        editor.redo();
        assert_eq!(editor.state(), mirrored);
    }

    #[test]
    fn what_was_gone_back_from_stays_among_the_steps_and_the_shown_one_ends_them() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.turn(1);
        editor.turn(1);
        editor.undo();
        assert_eq!(turns(&editor.result(None).1), [1, 2, 1]);
        editor.turn(3);
        assert_eq!(turns(&editor.result(None).1), [1, 2, 1, 0]);
        assert_eq!(editor.result(None).0, None, "turned back, it is no edit");
        assert!(!editor.state().unsaved && !editor.state().can_redo);
        editor.undo();
        assert_eq!(editor.state().quarter_turns, 1);
    }

    #[test]
    fn a_drag_is_one_step_that_begins_where_it_was_grabbed() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.grab();
        for x in [-100.0, -9000.0, -500.0] {
            editor.drag(RIGHT, x, 0.0);
        }
        editor.settle();
        assert_eq!(editor.state().pixel_width, 3500);
        // By keys right after it, each from where the crop is by then.
        editor.drag(RIGHT, -100.0, 0.0);
        editor.settle();
        assert_eq!(editor.state().pixel_width, 3400);
        editor.straighten(3.0);
        editor.straighten(5.0);
        assert_eq!(editor.result(None).1.len(), 2);
        editor.undo();
        assert_eq!((editor.state().pixel_width, editor.state().straighten.abs() < 1e-9), (3400, true));
        editor.undo();
        assert!(editor.state().plain);
    }

    #[test]
    fn picking_a_ratio_the_crop_has_already_is_no_step() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.set_ratio(Ratio::Original);
        let state = editor.state();
        assert!(state.ratio == Ratio::Original && !state.unsaved && !state.can_undo && state.has_orientation);
        editor.set_upright(true);
        assert_eq!((editor.state().pixel_width, editor.state().pixel_height), (2250, 3000));
        let mut tiny = Editor::new((60, 40), None, false);
        assert!(!tiny.takes_ratio(Ratio::Square) && tiny.takes_ratio(Ratio::Free));
        tiny.set_ratio(Ratio::Square);
        assert_eq!(tiny.state().ratio, Ratio::Free);
    }

    #[test]
    fn light_and_colour_stay_with_whatever_a_later_version_wrote() {
        let before = settings(&json!({}));
        let mut editor = Editor::new(SIZE, Some(before.clone()), false);
        assert!(!editor.is_worth_saving());
        assert_eq!(Settings::quarters_between(Some(&before), editor.result(Some(&before)).0.as_ref()), Some(0));
        editor.reset();
        assert!(editor.state().plain && editor.is_worth_saving());
        let (edit, steps) = editor.result(Some(&before));
        let edit = edit.expect("light and colour are left");
        assert_eq!((edit.adjustments(), steps.len()), (before.adjustments(), 1));
        assert!(Editor::new(SIZE, Some(before), true).is_worth_saving(), "to have it drawn once more");
    }

    #[test]
    fn no_more_steps_are_told_than_the_server_takes() {
        let mut editor = Editor::new(SIZE, None, false);
        for _ in 0..500 {
            editor.turn(1);
            editor.mirror();
        }
        let (edit, steps) = editor.result(None);
        assert_eq!(steps.len(), MAX_STEPS);
        assert!(is_same(&Settings::geometry_of(edit.as_ref()), &steps[MAX_STEPS - 1]));
        assert_eq!(thinned(&steps, 1), steps[MAX_STEPS - 1..]);
    }
}
