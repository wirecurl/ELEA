//! Setting the spots of a photo with a pointer or by keys. Points are in pixels of the frame, as an [`Editor`] has them.

use elea_protocol::{RetouchPiece, RetouchSpot};
use elea_retouch::{Found, POOR, Piece, Place, Spot, off_stroke, outline};

use crate::masks::MaskMap;
use crate::spot_shape::{
    Mark, NEW_SPOT_SIZE, SPOT_SIZES, in_photo, mark_of, moved_stroke, radius_of, room_beside, size_of, source_of,
    stroke_of, with_source_moved,
};
use crate::stroke::points_along;
use crate::{Darkroom, Editor, Rect, SpotPart};

/// How far a pointer goes on the screen before that is more than a click.
pub(crate) const SLOP: f64 = 3.0;
/// How far a key moves a source, in parts of the longer side of the photo, and with Shift.
const STEP: f64 = 0.002;
const LONG_STEP: f64 = 0.02;

/// What there is to say about what was done last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotNotice {
    /// What it shows may not fit.
    Poor,
    /// Nothing in the photo fits.
    None,
    /// The photo takes no more.
    Full,
}

/// What a pointer would take hold of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Under {
    /// What the crop leaves out.
    Outside,
    Photo,
    /// The mark of the spot or eye at that place.
    Mark(usize),
    /// The chosen spot.
    Chosen,
    /// What that shows.
    Source,
}

/// A stroke that patches are being looked for.
#[derive(Debug, Clone, PartialEq)]
struct Waiting {
    number: u64,
    points: Vec<Place>,
    radius: f64,
    copies: bool,
    /// The spot that changes; without one it becomes another.
    replaces: Option<RetouchSpot>,
    /// What that shows, which stays if it still can.
    patches: Option<Vec<RetouchPiece>>,
}

#[derive(Debug, Clone, PartialEq)]
enum Task {
    Find(Waiting),
    /// Whether a source that was moved still fits.
    Look(RetouchSpot),
}

/// What takes too long to be done while the photo is shown.
#[derive(Debug, Clone)]
pub struct SpotSearch {
    task: Task,
    others: Vec<RetouchSpot>,
}

/// What came of it.
#[derive(Debug, Clone)]
pub struct SpotAnswer {
    task: Task,
    found: Option<Found>,
}

#[derive(Debug, Clone)]
enum Grip {
    Photo { mark: Option<usize> },
    Chosen(RetouchSpot),
    Source(RetouchSpot),
}

/// What a pointer that is down does.
#[derive(Debug, Clone)]
struct Hold {
    grip: Grip,
    at: [f64; 2],
    /// How many pixels of the screen each of the frame has.
    scaling: f64,
    /// Where it was in the photo.
    path: Vec<Place>,
    /// Whether it has not gone far enough yet to be more than a click.
    waits: bool,
}

/// A stroke and what it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct SpotTrail {
    pub points: Vec<[f64; 2]>,
    pub width: f64,
    pub outline: Vec<Vec<[f64; 2]>>,
}

/// What is to be seen of the spots over a photo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpotMarks {
    /// Where each spot is marked and where the middle of what it shows is; nothing for one that the crop leaves out.
    pub places: Vec<Option<[[f64; 2]; 2]>>,
    /// Around the chosen spot.
    pub outline: Vec<Vec<[f64; 2]>>,
    /// Around what it shows; nothing while that is yet to be found.
    pub source: Vec<Vec<[f64; 2]>>,
    /// Whether that is so.
    pub is_changing: bool,
    /// The strokes that become spots once something for them is found.
    pub searched: Vec<SpotTrail>,
    /// The one that is being drawn.
    pub drawn: Option<SpotTrail>,
}

/// Which spot is chosen, though it may be gone.
#[derive(Debug, Clone, Copy)]
struct Pick {
    index: usize,
    /// Whether a person chose it or changed it since, not the tool because it was set last.
    is_by_hand: bool,
}

/// The state of the tool. Patches are found elsewhere: whenever there is a [`Self::search`] it is to be done, and what
/// comes of it to be [taken](Self::take).
#[derive(Debug, Clone)]
pub struct SpotTool {
    picked: Option<Pick>,
    /// Of the next spot, and of the chosen one while that is being changed.
    size: f64,
    copies: bool,
    /// Whether the size is being changed, under whose outline alone the photo is to be seen.
    is_sizing: bool,
    pub shows: bool,
    notice: Option<SpotNotice>,
    waiting: Vec<Waiting>,
    count: u64,
    /// A source that came to rest.
    rested: Option<RetouchSpot>,
    hold: Option<Hold>,
}

impl Default for SpotTool {
    fn default() -> Self {
        Self {
            picked: None,
            size: NEW_SPOT_SIZE,
            copies: false,
            is_sizing: false,
            shows: true,
            notice: None,
            waiting: Vec::new(),
            count: 0,
            rested: None,
            hold: None,
        }
    }
}

impl SpotTool {
    /// For another photo: only how the next spot will be stays.
    pub fn forget(&mut self) {
        // What is being looked for must not be taken for something of the new one.
        *self = Self { size: self.size, copies: self.copies, count: self.count, ..Self::default() };
    }

    /// Whatever was held may be gone.
    pub fn let_go(&mut self) {
        self.hold = None;
        self.is_sizing = false;
        self.say(None);
    }

    #[must_use]
    pub fn chosen(&self, editor: &Editor) -> Option<usize> {
        self.picked.map(|pick| pick.index).filter(|index| *index < editor.spots().len())
    }

    #[must_use]
    pub fn notice(&self) -> Option<SpotNotice> {
        self.notice
    }

    /// Whether something is being looked for that is to be part of the edit.
    #[must_use]
    pub fn is_searching(&self) -> bool {
        !self.waiting.is_empty()
    }

    #[must_use]
    pub fn is_sizing(&self) -> bool {
        self.is_sizing
    }

    /// Of the chosen spot, else of the next one.
    #[must_use]
    pub fn size(&self, editor: &Editor) -> f64 {
        self.radius_set(editor).map_or(self.size, size_of)
    }

    #[must_use]
    pub fn copies(&self, editor: &Editor) -> bool {
        self.chosen_spot(editor).map_or(self.copies, |spot| spot.copies)
    }

    /// The one that the chosen spot has or is to have, unless the size is just being changed.
    fn radius_set(&self, editor: &Editor) -> Option<f64> {
        let spot = self.chosen_spot(editor).filter(|_| !self.is_sizing)?;
        Some(self.changing(spot).map_or(spot.radius, |waiting| waiting.radius))
    }

    fn radius(&self, editor: &Editor) -> f64 {
        self.radius_set(editor).unwrap_or_else(|| radius_of(self.size))
    }

    /// Has none chosen, as something else is done to the photo.
    pub fn leave(&mut self) {
        self.notice = None;
        self.picked = None;
    }

    pub fn choose(&mut self, editor: &Editor, index: usize) {
        self.say(None);
        self.picked = Some(Pick { index, is_by_hand: true });
        if let Some(spot) = editor.spots().get(index) {
            (self.size, self.copies) = (size_of(spot.radius), spot.copies);
        }
    }

    /// What a person works with stays chosen, whatever is found meanwhile.
    fn keep(&mut self) {
        if let Some(pick) = &mut self.picked {
            pick.is_by_hand = true;
        }
    }

    /// Changes the size, for the chosen spot not before [`Self::settle_size`].
    pub fn resize(&mut self, size: f64) {
        self.size = size.clamp(SPOT_SIZES[0], SPOT_SIZES[1]);
        self.is_sizing = true;
        self.keep();
        self.say(None);
    }

    pub fn settle_size(&mut self, editor: &Editor) {
        if !std::mem::take(&mut self.is_sizing) {
            return;
        }
        let Some(spot) = self.chosen_spot(editor).cloned() else { return };
        let changing = self.changing(&spot);
        if (size_of(changing.map_or(spot.radius, |waiting| waiting.radius)) - self.size).abs() < 0.5 {
            return;
        }
        let (points, patches) = match changing {
            Some(waiting) => (waiting.points.clone(), waiting.patches.clone()),
            None => (stroke_of(&spot), Some(spot.pieces.clone())),
        };
        self.wait(points, radius_of(self.size), Some(spot), patches);
    }

    pub fn set_copies(&mut self, editor: &mut Editor, copies: bool) {
        self.copies = copies;
        self.keep();
        if let Some(spot) = self.chosen_spot(editor).cloned() {
            self.exchange(editor, None, &RetouchSpot { copies, ..spot });
        }
    }

    /// Removes the chosen spot. `goes_on` has the one after it chosen.
    pub fn remove(&mut self, editor: &mut Editor, goes_on: bool) {
        let Some(index) = self.chosen(editor) else { return };
        let gone = editor.spots()[index].clone();
        self.hold = None;
        editor.remove_spot(index);
        self.waiting.retain(|waiting| waiting.replaces.as_ref() != Some(&gone));
        self.say(None);
        self.picked = None;
        if goes_on && index < editor.spots().len() {
            self.choose(editor, index);
        }
    }

    /// Moves what the chosen spot shows by keys, a step to the right and down in the frame.
    pub fn nudge(&mut self, editor: &mut Editor, right: f64, down: f64, is_far: bool) {
        let Some(spot) = self.chosen_spot(editor).cloned() else { return };
        let Some(mark) = mark_of(&spot, |_| true) else { return };
        let (map, (width, height)) = (editor.mask_map(), editor.size());
        let step = if is_far { LONG_STEP } else { STEP } * f64::from(width.max(height));
        let [x, y] = map.to_frame(mark.source());
        let [to_x, to_y] = map.to_photo([x + right * step, y + down * step]);
        let [from_x, from_y] = mark.source();
        self.keep();
        self.move_source(editor, &spot, [to_x - from_x, to_y - from_y]);
        self.settle_source(editor);
    }

    /// Takes back what was set last while something is being looked for it. Whether there was something.
    pub fn drop_last(&mut self) -> bool {
        let is_there = self.waiting.pop().is_some();
        if is_there {
            self.say(None);
        }
        is_there
    }

    /// What is under a pointer, with marks within `near` pixels of the frame.
    #[must_use]
    pub fn under(&self, editor: &Editor, at: [f64; 2], near: f64) -> Under {
        let crop = editor.state().crop;
        let map = editor.mask_map();
        let place = map.to_photo(at);
        let near_there = near / map.scale_at(at);
        if self.shows {
            if let Some(spot) = self.chosen_spot(editor) {
                let is_on = |points: &[Place]| off_stroke(place, points) < spot.radius.max(near_there);
                let marks = self.mark(spot, &map, crop);
                let is_on_handle = marks.is_some_and(|mark| far(map.to_frame(mark.source()), at) < near);
                if is_on_handle || spot.pieces.iter().any(|piece| is_on(&source_of(piece))) {
                    return Under::Source;
                }
                if is_on(&stroke_of(spot)) {
                    return Under::Chosen;
                }
            }
            let marks = editor.spots().iter().enumerate().filter_map(|(index, spot)| {
                let mark = mark_of(spot, |place| is_in(crop, map.to_frame(place)))?;
                Some((index, far(map.to_frame(mark.place), at)))
            });
            let nearest = marks.min_by(|(_, one), (_, other)| one.total_cmp(other));
            if let Some((index, _)) = nearest.filter(|(_, far)| *far < near) {
                return Under::Mark(index);
            }
        }
        if is_in(crop, at) { Under::Photo } else { Under::Outside }
    }

    /// A pointer went down on what is [`Self::under`] it, on a screen with `scaling` pixels for each of the frame. Whether
    /// that begins something.
    pub fn press(&mut self, editor: &Editor, at: [f64; 2], near: f64, scaling: f64) -> bool {
        let spot = || self.chosen_spot(editor).cloned();
        let grip = match self.under(editor, at, near) {
            Under::Outside => None,
            Under::Photo => Some(Grip::Photo { mark: None }),
            Under::Mark(index) => Some(Grip::Photo { mark: Some(index) }),
            Under::Chosen => spot().map(Grip::Chosen),
            Under::Source => spot().map(Grip::Source),
        };
        if matches!(grip, Some(Grip::Chosen(_) | Grip::Source(_))) {
            self.keep();
        }
        let path = vec![editor.mask_map().to_photo(at)];
        self.hold = grip.map(|grip| Hold { grip, at, scaling, path, waits: true });
        self.hold.is_some()
    }

    pub fn go_to(&mut self, editor: &mut Editor, at: [f64; 2]) {
        let Some(hold) = &mut self.hold else { return };
        if hold.waits && far(hold.at, at) * hold.scaling < SLOP {
            return;
        }
        hold.waits = false;
        hold.path.push(editor.mask_map().to_photo(at));
        if let Grip::Source(spot) = &hold.grip {
            let (spot, way) = (spot.clone(), hold.way());
            self.move_source(editor, &spot, way);
        }
    }

    /// The pointer was let go of.
    pub fn release(&mut self, editor: &mut Editor) {
        let Some(hold) = self.hold.take() else { return };
        match (&hold.grip, hold.waits) {
            (Grip::Source(_), false) => self.settle_source(editor),
            (Grip::Photo { mark: Some(index) }, true) => self.choose(editor, *index),
            (Grip::Photo { .. }, _) => self.add(editor, &hold.path),
            (Grip::Chosen(spot), false) => {
                let points = moved_stroke(&stroke_of(spot), hold.way(), editor.size());
                self.wait(points, self.radius(editor), Some(spot.clone()), None);
            }
            (Grip::Chosen(_) | Grip::Source(_), true) => {}
        }
    }

    /// The pointer was taken away, which leaves only what it moved already.
    pub fn cancel(&mut self, editor: &mut Editor) {
        if let Some(Hold { grip: Grip::Source(_), waits: false, .. }) = self.hold.take() {
            self.settle_source(editor);
        }
    }

    fn add(&mut self, editor: &Editor, path: &[Place]) {
        let news = self.waiting.iter().filter(|waiting| waiting.replaces.is_none());
        // The second click of a double one.
        if let [place] = path
            && news.clone().any(|waiting| off_stroke(*place, &waiting.points) < waiting.radius)
        {
            return;
        }
        let radius = self.radius(editor);
        let room = room_beside(editor.spots(), &news.map(|waiting| waiting.points.len()).collect::<Vec<_>>());
        (self.size, self.copies) = (self.size(editor), self.copies(editor));
        let path: Vec<_> = path.iter().map(|place| in_photo(*place, editor.size())).collect();
        let points = points_along(&path, radius, room);
        if points.is_empty() {
            self.say(Some(SpotNotice::Full));
            return;
        }
        self.picked = None;
        self.wait(points, radius, None, None);
    }

    /// Has patches looked for, no longer for what the same spot was to become before.
    fn wait(
        &mut self,
        points: Vec<Place>,
        radius: f64,
        replaces: Option<RetouchSpot>,
        patches: Option<Vec<RetouchPiece>>,
    ) {
        self.say(None);
        self.waiting.retain(|waiting| waiting.replaces.is_none() || waiting.replaces != replaces);
        self.count += 1;
        let copies = replaces.as_ref().map_or(self.copies, |spot| spot.copies);
        self.waiting.push(Waiting { number: self.count, points, radius, copies, replaces, patches });
    }

    /// Has the chosen spot show what is so far from what it did as `start`.
    fn move_source(&mut self, editor: &mut Editor, start: &RetouchSpot, by: Place) {
        if let Some(moved) = with_source_moved(start, by, editor.size()) {
            self.exchange(editor, Some(SpotPart::Source), &moved);
        }
    }

    fn settle_source(&mut self, editor: &mut Editor) {
        editor.settle();
        self.rested = self.chosen_spot(editor).cloned();
    }

    /// Puts another spot in the place of the chosen one, also for what is being looked for.
    fn exchange(&mut self, editor: &mut Editor, part: Option<SpotPart>, by: &RetouchSpot) {
        let Some(index) = self.chosen(editor) else { return };
        let old = editor.spots()[index].clone();
        self.say(None);
        if !editor.change_spot(index, part, by.clone()) {
            return;
        }
        for waiting in self.waiting.iter_mut().filter(|waiting| waiting.replaces.as_ref() == Some(&old)) {
            // What is found for it as it was is of no use.
            self.count += 1;
            waiting.number = self.count;
            waiting.copies = by.copies;
            if waiting.patches.is_some() {
                waiting.patches = Some(by.pieces.clone());
            }
            waiting.replaces = Some(by.clone());
        }
    }

    fn say(&mut self, notice: Option<SpotNotice>) {
        self.notice = notice;
        self.rested = None;
    }

    fn chosen_spot<'a>(&self, editor: &'a Editor) -> Option<&'a RetouchSpot> {
        self.chosen(editor).map(|index| &editor.spots()[index])
    }

    /// What this spot is to become.
    fn changing(&self, spot: &RetouchSpot) -> Option<&Waiting> {
        self.waiting.iter().find(|waiting| waiting.replaces.as_ref() == Some(spot))
    }

    /// Whether what a spot shows is yet to be found, or whether the spot itself is on its way.
    fn is_unsettled(&self, spot: &RetouchSpot) -> bool {
        self.moved(spot).is_some() || self.changing(spot).is_some_and(|waiting| waiting.patches.is_none())
    }

    /// Where the chosen spot is being dragged.
    fn moved(&self, spot: &RetouchSpot) -> Option<Place> {
        let hold = self.hold.as_ref().filter(|hold| !hold.waits)?;
        matches!(&hold.grip, Grip::Chosen(start) if start == spot).then(|| hold.way())
    }

    /// Where the source of the chosen spot can be taken.
    fn mark(&self, spot: &RetouchSpot, map: &MaskMap, crop: Rect) -> Option<Mark> {
        if self.is_unsettled(spot) {
            return None;
        }
        mark_of(spot, |place| is_in(crop, map.to_frame(place)))
    }

    /// What is next to be done elsewhere.
    #[must_use]
    pub fn search(&self, editor: &Editor) -> Option<SpotSearch> {
        let rested = self.rested.clone().map(Task::Look);
        let task = rested.or_else(|| self.waiting.first().cloned().map(Task::Find))?;
        let this = match &task {
            Task::Find(waiting) => waiting.replaces.as_ref(),
            Task::Look(spot) => Some(spot),
        };
        let others = editor.spots().iter().filter(|spot| Some(*spot) != this).cloned().collect();
        Some(SpotSearch { task, others })
    }

    /// Goes on with what was found, unless nobody waits for it any more.
    pub fn take(&mut self, editor: &mut Editor, answer: SpotAnswer) {
        let SpotAnswer { task, found } = answer;
        let is_poor = found.as_ref().is_none_or(|found| found.misfit >= POOR);
        let done = match task {
            Task::Look(spot) => {
                if self.rested.as_ref() == Some(&spot) {
                    self.say(is_poor.then_some(SpotNotice::Poor));
                }
                return;
            }
            Task::Find(waiting) => waiting,
        };
        let Some(place) = self.waiting.iter().position(|waiting| waiting.number == done.number) else { return };
        self.waiting.remove(place);
        let spots = editor.spots();
        let index = done.replaces.as_ref().map_or(Some(spots.len()), |old| spots.iter().position(|spot| spot == old));
        // An undo may have taken it away.
        let Some(index) = index else { return };
        let Some(found) = found else {
            self.say(Some(SpotNotice::None));
            return;
        };
        let pieces = found.pieces.into_iter().map(|Piece { points, from }| RetouchPiece { points, from }).collect();
        let spot = RetouchSpot { radius: done.radius, copies: done.copies, pieces };
        let does_fit = if done.replaces.is_some() {
            // Without patches it was laid somewhere else, else it has another size.
            editor.change_spot(index, done.patches.map(|_| SpotPart::Size), spot)
        } else {
            editor.add_spot(spot)
        };
        if !does_fit {
            self.say(Some(SpotNotice::Full));
            return;
        }
        editor.settle();
        // Another may have been chosen meanwhile.
        let is_kept = self.chosen(editor).is_some() && self.picked.is_some_and(|pick| pick.is_by_hand);
        if done.replaces.is_none() && !is_kept {
            self.picked = Some(Pick { index, is_by_hand: false });
        }
        self.say(is_poor.then_some(SpotNotice::Poor));
        // Its source can only be moved where it shows.
        self.shows |= is_poor;
    }

    /// What is to be seen over the photo.
    #[must_use]
    pub fn marks(&self, editor: &Editor) -> SpotMarks {
        let (map, crop) = (editor.mask_map(), editor.state().crop);
        let radius = self.radius(editor);
        let line = |points: &[Place]| points.iter().map(|point| map.to_frame(*point)).collect::<Vec<_>>();
        let lines = |points: &[Place], radius: f64| outline(points, radius).iter().map(|part| line(part)).collect();
        let width = |at: Place, radius: f64| 2.0 * radius * map.scale_at(map.to_frame(at));
        let trail = |Waiting { points, radius, .. }: &Waiting| SpotTrail {
            points: line(points),
            width: width(points[0], *radius),
            outline: lines(points, *radius),
        };
        let places = editor.spots().iter().map(|spot| {
            let mark = mark_of(spot, |place| is_in(crop, map.to_frame(place)))?;
            Some([map.to_frame(mark.place), map.to_frame(mark.source())])
        });
        let chosen = self.chosen_spot(editor);
        let changing = chosen.and_then(|spot| self.changing(spot));
        let searched = self.waiting.iter().filter(|waiting| changing != Some(*waiting));
        let stroke = chosen.map(|spot| match (self.moved(spot), changing) {
            (Some(way), _) => moved_stroke(&stroke_of(spot), way, editor.size()),
            (None, Some(waiting)) => waiting.points.clone(),
            (None, None) => stroke_of(spot),
        });
        let source = chosen.filter(|spot| !self.is_unsettled(spot));
        let drawn = self.hold.as_ref().filter(|hold| !hold.waits && matches!(hold.grip, Grip::Photo { .. }));
        SpotMarks {
            places: places.collect(),
            outline: stroke.map(|points| lines(&points, radius)).unwrap_or_default(),
            source: source
                .iter()
                .flat_map(|spot| &spot.pieces)
                .flat_map(|piece| lines(&source_of(piece), radius))
                .collect::<Vec<_>>(),
            is_changing: chosen.is_some_and(|spot| self.moved(spot).is_some()) || changing.is_some(),
            searched: searched.map(trail).collect(),
            drawn: drawn.map(|Hold { path, .. }| SpotTrail {
                points: line(path),
                width: width(path[0], radius),
                // It would be worked out anew with every move of the pointer.
                outline: Vec::new(),
            }),
        }
    }

    /// How large the next spot is at a point of the frame, in pixels of that.
    #[must_use]
    pub fn radius_at(&self, editor: &Editor, at: [f64; 2]) -> f64 {
        self.radius(editor) * editor.mask_map().scale_at(at)
    }
}

impl Hold {
    /// How far it went in the photo.
    fn way(&self) -> Place {
        match (self.path.first(), self.path.last()) {
            (Some([from_x, from_y]), Some([x, y])) => [x - from_x, y - from_y],
            _ => [0.0, 0.0],
        }
    }
}

impl SpotSearch {
    /// Does it in the photo of `room`.
    #[must_use]
    pub fn run(self, room: &Darkroom) -> SpotAnswer {
        let Self { task, others } = self;
        let others: Vec<_> = others.iter().map(Spot::from).collect();
        let found = room.finder().and_then(|finder| {
            let kept = |spot: &RetouchSpot| {
                let spot = Spot::from(spot);
                let misfit = finder.misfit(&spot, &others)?;
                Some(Found { pieces: spot.pieces, misfit })
            };
            match &task {
                Task::Look(spot) => kept(spot),
                Task::Find(Waiting { points, radius, copies, patches, .. }) => {
                    let as_before = patches.as_ref().and_then(|pieces| {
                        kept(&RetouchSpot { radius: *radius, copies: *copies, pieces: pieces.clone() })
                    });
                    as_before.or_else(|| finder.find(points, *radius, &others))
                }
            }
        });
        SpotAnswer { task, found }
    }
}

pub(crate) fn far([x, y]: [f64; 2], [to_x, to_y]: [f64; 2]) -> f64 {
    (to_x - x).hypot(to_y - y)
}

pub(crate) fn is_in(Rect { left, top, width, height }: Rect, [x, y]: [f64; 2]) -> bool {
    (left..=left + width).contains(&x) && (top..=top + height).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spots::tests::{spot, wall, with_spots};
    use crate::{Ratio, Stage};

    const SIZE: (u32, u32) = (400, 200);
    /// How close a mark is taken.
    const NEAR: f64 = 10.0;
    /// Of a spot that covers a speck of dust.
    const DUST: f64 = 75.0;

    struct Desk {
        room: Darkroom,
        editor: Editor,
        tool: SpotTool,
    }

    impl Desk {
        /// Of a wall with dust, a pixel of which is one of the screen.
        fn new() -> Self {
            let room = Darkroom::new(wall(SIZE, &[[100, 60], [300, 100]]));
            let tool = SpotTool { size: DUST, ..SpotTool::default() };
            Self { room, editor: Editor::of(SIZE), tool }
        }

        fn drag(&mut self, path: &[[f64; 2]]) {
            assert!(self.tool.press(&self.editor, path[0], NEAR, 1.0));
            for at in &path[1..] {
                self.tool.go_to(&mut self.editor, *at);
            }
            self.tool.release(&mut self.editor);
        }

        fn find(&mut self) {
            while let Some(search) = self.tool.search(&self.editor) {
                let answer = search.run(&self.room);
                self.tool.take(&mut self.editor, answer);
            }
        }

        fn set(&mut self, at: [f64; 2]) {
            self.drag(&[at]);
            self.find();
        }

        fn steps(&self) -> usize {
            self.editor.stages().len() - 1
        }

        fn chosen(&self) -> Option<usize> {
            self.tool.chosen(&self.editor)
        }

        fn source(&self) -> [f64; 2] {
            let index = self.chosen().expect("a chosen spot");
            self.tool.marks(&self.editor).places[index].expect("a mark")[1]
        }
    }

    #[test]
    fn a_double_click_sets_one_spot() {
        let mut desk = Desk::new();
        desk.drag(&[[100.0, 60.0]]);
        desk.drag(&[[101.0, 60.0]]);
        desk.drag(&[[300.0, 100.0]]);
        desk.find();
        assert_eq!(desk.editor.spots().len(), 2);
    }

    #[test]
    fn a_click_sets_a_spot_once_something_for_it_is_found() {
        let mut desk = Desk::new();
        desk.drag(&[[100.0, 60.0], [102.0, 60.0]]);
        assert!(desk.tool.is_searching() && desk.editor.spots().is_empty() && !desk.editor.state().can_undo);
        assert_eq!(desk.tool.marks(&desk.editor).searched.len(), 1);
        // Meanwhile the next one can be set.
        desk.drag(&[[300.0, 100.0]]);
        assert_eq!(desk.tool.marks(&desk.editor).searched.len(), 2);
        desk.find();
        assert!(!desk.tool.is_searching());
        let [first, second] = desk.editor.spots() else { panic!("two spots") };
        assert_eq!((first.pieces[0].points[0], second.pieces[0].points[0]), ([0.25, 0.15], [0.75, 0.25]));
        assert_eq!((desk.steps(), desk.chosen(), desk.tool.notice()), (2, Some(1), None));
        assert_eq!(first.radius, radius_of(DUST));
    }

    #[test]
    fn what_is_being_dragged_stays_chosen() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        desk.tool.wait(vec![[0.75, 0.25]], 0.01, None, None);
        let from = desk.source();
        assert!(desk.tool.press(&desk.editor, from, NEAR, 1.0));
        desk.find();
        desk.tool.go_to(&mut desk.editor, [from[0], from[1] + 20.0]);
        desk.tool.release(&mut desk.editor);
        assert_eq!((desk.editor.spots().len(), desk.chosen()), (2, Some(0)));
        assert!((desk.source()[1] - from[1] - 20.0).abs() < 0.1);
        assert_eq!(desk.editor.spots()[1].pieces[0].points, [[0.75, 0.25]]);
    }

    #[test]
    fn a_stroke_is_one_spot() {
        let mut desk = Desk::new();
        let path: Vec<_> = (0..=50).map(|step| [50.0 + 5.0 * f64::from(step), 150.0]).collect();
        assert!(desk.tool.press(&desk.editor, path[0], NEAR, 1.0));
        for at in &path {
            desk.tool.go_to(&mut desk.editor, *at);
        }
        let drawn = desk.tool.marks(&desk.editor).drawn.expect("a stroke");
        assert!((drawn.width - 2.0 * radius_of(DUST) * 400.0).abs() < 1e-6);
        desk.tool.release(&mut desk.editor);
        desk.find();
        assert_eq!(desk.editor.spots().len(), 1);
        assert_eq!(stroke_of(&desk.editor.spots()[0]).len(), 2);
        let marks = desk.tool.marks(&desk.editor);
        assert!(marks.drawn.is_none() && !marks.outline.is_empty() && !marks.source.is_empty());
        // Another one begins right beside the mark of the one before when nothing of that is held.
        desk.tool.shows = false;
        desk.drag(&[[175.0, 150.0], [175.0, 180.0]]);
        desk.find();
        assert_eq!(desk.editor.spots().len(), 2);
    }

    #[test]
    fn where_nothing_fits_nothing_is_set() {
        let mut desk = Desk::new();
        desk.tool.resize(100.0);
        desk.tool.settle_size(&desk.editor);
        // All over the photo, so that nothing is left to show.
        let path: Vec<_> = (0..=60).map(|step| [f64::from(step % 2) * 400.0, 200.0 / 60.0 * f64::from(step)]).collect();
        desk.drag(&path);
        desk.find();
        assert_eq!((desk.tool.notice(), desk.editor.spots().len(), desk.steps()), (Some(SpotNotice::None), 0, 0));
        desk.set([100.0, 60.0]);
        assert_eq!((desk.tool.notice(), desk.editor.spots().len()), (None, 1));
    }

    #[test]
    fn a_photo_takes_no_more_than_it_can_have() {
        let mut desk = Desk::new();
        let radius = 0.005;
        let many =
            (0..100).map(|index| spot([0.1 + 0.005 * f64::from(index), 0.4], radius, [0.0, -0.1])).collect::<Vec<_>>();
        desk.editor.go_back_to(&Stage::original().with_retouching(with_spots(&many)));
        desk.set([100.0, 30.0]);
        assert_eq!((desk.tool.notice(), desk.editor.spots().len()), (Some(SpotNotice::Full), 100));
        assert!(!desk.tool.is_searching());
    }

    #[test]
    fn what_a_spot_shows_can_be_moved_in_one_step_and_is_looked_at() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        let from = desk.source();
        assert_eq!(desk.tool.under(&desk.editor, from, NEAR), Under::Source);
        // Onto the dust of the other place.
        desk.drag(&[from, [200.0, 100.0], [299.0, 99.0], [300.0, 100.0]]);
        let [x, y] = desk.source();
        assert!((x - 300.0).abs() < 0.1 && (y - 100.0).abs() < 0.1, "{x} {y}");
        assert_eq!((desk.steps(), desk.tool.notice()), (2, None), "nobody looked yet");
        desk.find();
        assert_eq!(desk.tool.notice(), Some(SpotNotice::Poor));
        desk.tool.nudge(&mut desk.editor, 0.0, -1.0, true);
        assert!((desk.source()[1] - 92.0).abs() < 0.1 && desk.tool.notice().is_none());
        desk.editor.undo();
        assert!(far(desk.source(), from) < 0.1, "one move soon after the other is the same step");
    }

    #[test]
    fn a_spot_that_is_laid_elsewhere_shows_something_else() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        assert_eq!(desk.tool.under(&desk.editor, [103.0, 60.0], NEAR), Under::Chosen);
        assert!(desk.tool.press(&desk.editor, [103.0, 60.0], NEAR, 1.0));
        desk.tool.go_to(&mut desk.editor, [303.0, 100.0]);
        let marks = desk.tool.marks(&desk.editor);
        assert!(marks.is_changing && marks.source.is_empty());
        desk.tool.release(&mut desk.editor);
        assert_eq!(desk.editor.spots()[0].pieces[0].points, [[0.25, 0.15]], "until something is found");
        desk.find();
        assert_eq!(desk.editor.spots()[0].pieces[0].points, [[0.75, 0.25]]);
        assert_eq!((desk.steps(), desk.chosen()), (2, Some(0)));
    }

    #[test]
    fn a_pointer_that_is_taken_away_sets_nothing() {
        let mut desk = Desk::new();
        assert!(desk.tool.press(&desk.editor, [100.0, 60.0], NEAR, 1.0));
        desk.tool.go_to(&mut desk.editor, [200.0, 60.0]);
        desk.tool.cancel(&mut desk.editor);
        desk.tool.release(&mut desk.editor);
        assert!(!desk.tool.is_searching());
        assert!(!desk.tool.press(&desk.editor, [500.0, 60.0], NEAR, 1.0), "beside the photo");
    }

    #[test]
    fn a_mark_is_chosen_by_a_click_and_a_stroke_begins_on_it() {
        let mut desk = Desk::new();
        for at in [[100.0, 60.0], [300.0, 100.0]] {
            desk.set(at);
        }
        assert_eq!(desk.tool.under(&desk.editor, [106.0, 60.0], NEAR), Under::Mark(0));
        desk.drag(&[[106.0, 60.0]]);
        assert_eq!((desk.chosen(), desk.editor.spots().len()), (Some(0), 2));
        desk.drag(&[[300.0, 100.0], [300.0, 150.0]]);
        desk.find();
        assert_eq!(desk.editor.spots().len(), 3);
        desk.tool.choose(&desk.editor, 1);
        desk.drag(&[[50.0, 150.0]]);
        desk.tool.choose(&desk.editor, 0);
        desk.find();
        assert_eq!((desk.chosen(), desk.editor.spots().len()), (Some(0), 4), "what was chosen meanwhile stays");
    }

    #[test]
    fn a_spot_takes_another_size_once_the_slider_rests() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        let before = desk.editor.spots()[0].clone();
        for size in [74.0, 72.0, 70.0] {
            desk.tool.resize(size);
        }
        assert!(desk.tool.is_sizing());
        assert_eq!((desk.steps(), desk.tool.size(&desk.editor)), (1, 70.0));
        desk.tool.settle_size(&desk.editor);
        desk.find();
        let after = desk.editor.spots()[0].clone();
        assert_eq!((after.radius, desk.steps()), (radius_of(70.0), 2));
        assert_eq!((after.pieces, desk.tool.size(&desk.editor)), (before.pieces.clone(), 70.0), "it still fits");
        desk.tool.resize(100.0);
        desk.tool.settle_size(&desk.editor);
        desk.find();
        assert_eq!(desk.editor.spots()[0].radius, radius_of(100.0));
        assert_ne!(desk.editor.spots()[0].pieces, before.pieces, "it would show itself");
        desk.editor.undo();
        assert_eq!(desk.tool.size(&desk.editor), DUST, "one soon after the other is the same step");
        desk.tool.resize(DUST);
        desk.tool.settle_size(&desk.editor);
        assert!(!desk.tool.is_searching());
    }

    #[test]
    fn a_spot_copies_or_heals_and_the_next_ones_as_well() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        desk.tool.set_copies(&mut desk.editor, true);
        assert!(desk.editor.spots()[0].copies && desk.steps() == 2);
        desk.set([300.0, 100.0]);
        assert!(desk.editor.spots()[1].copies);
        desk.editor.undo();
        desk.editor.undo();
        desk.tool.choose(&desk.editor, 0);
        assert!(!desk.tool.copies(&desk.editor));
    }

    #[test]
    fn what_changes_while_something_is_looked_for_is_kept() {
        let mut desk = Desk::new();
        desk.set([100.0, 60.0]);
        desk.tool.resize(70.0);
        desk.tool.settle_size(&desk.editor);
        let old = desk.tool.search(&desk.editor).expect("a search").run(&desk.room);
        desk.tool.nudge(&mut desk.editor, 1.0, 0.0, true);
        desk.tool.set_copies(&mut desk.editor, true);
        let moved = desk.editor.spots()[0].clone();
        desk.tool.take(&mut desk.editor, old);
        assert_eq!(desk.editor.spots()[0], moved, "found for what it was before");
        desk.find();
        assert_eq!(desk.editor.spots()[0], RetouchSpot { radius: radius_of(70.0), ..moved });
    }

    #[test]
    fn what_nobody_waits_for_any_more_is_not_set() {
        let mut desk = Desk::new();
        desk.drag(&[[100.0, 60.0]]);
        let answer = desk.tool.search(&desk.editor).expect("a search").run(&desk.room);
        assert!(desk.tool.drop_last() && !desk.tool.drop_last());
        desk.tool.take(&mut desk.editor, answer.clone());
        assert_eq!(desk.editor.spots(), []);
        desk.tool.forget();
        desk.drag(&[[100.0, 60.0]]);
        desk.tool.take(&mut desk.editor, answer);
        assert_eq!(desk.editor.spots(), [], "it was found in another photo");

        desk.find();
        desk.tool.resize(60.0);
        desk.tool.settle_size(&desk.editor);
        desk.editor.undo();
        desk.find();
        assert!(desk.editor.spots().is_empty() && !desk.tool.is_searching());
    }

    #[test]
    fn a_removed_spot_leaves_nothing_behind() {
        let mut desk = Desk::new();
        for at in [[100.0, 60.0], [300.0, 100.0], [200.0, 160.0]] {
            desk.set(at);
        }
        desk.tool.choose(&desk.editor, 1);
        desk.tool.resize(60.0);
        desk.tool.settle_size(&desk.editor);
        desk.tool.remove(&mut desk.editor, true);
        assert!(!desk.tool.is_searching());
        assert_eq!((desk.chosen(), desk.editor.spots().len()), (Some(1), 2));
        desk.tool.remove(&mut desk.editor, true);
        assert_eq!((desk.chosen(), desk.editor.spots().len()), (None, 1));
        desk.tool.remove(&mut desk.editor, false);
        assert_eq!(desk.editor.spots().len(), 1, "none is chosen");
        desk.editor.undo();
        desk.editor.undo();
        assert_eq!(desk.editor.spots().len(), 3);
    }

    #[test]
    fn marks_are_where_the_photo_shows() {
        let mut desk = Desk::new();
        desk.set([40.0, 60.0]);
        desk.set([200.0, 60.0]);
        desk.editor.set_ratio(Ratio::Square);
        let marks = desk.tool.marks(&desk.editor);
        assert!(marks.places[0].is_none() && marks.places[1].is_some(), "{:?}", marks.places);
        desk.editor.turn(1);
        let turned = desk.tool.marks(&desk.editor).places[1].expect("a mark")[0];
        assert!(far(turned, [140.0, 200.0]) < 0.1, "{turned:?}");
        assert_eq!(desk.tool.under(&desk.editor, [140.0, 40.0], NEAR), Under::Outside);
        desk.tool.shows = false;
        assert_eq!(desk.tool.under(&desk.editor, [140.0, 200.0], NEAR), Under::Photo);
    }
}
