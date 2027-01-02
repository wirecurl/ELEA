//! The turn and crop of a photo while they are made, in pixels of the photo as displayed.

use elea_level::Level;
use elea_protocol::{CropArea, MAX_STRAIGHTEN, MAX_TILT, MIN_CROP, Perspective, PhotoEdit};

/// Steps of the angle per degree.
const STEPS: f64 = 10.0;
/// Far below a pixel: a crop lying on an edge may still slide along it.
const HAIR: f64 = 1e-6;
/// By what part a crop may miss a ratio and still be told to have it.
const NEAR_RATIO: f64 = 0.01;
/// How often the span is halved in which the largest crop is looked for, until that is far below a pixel.
const HALVINGS: usize = 40;

/// The ratios a crop can keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ratio {
    Free,
    /// That of the photo.
    Original,
    Square,
    FourToThree,
    ThreeToTwo,
    SixteenToNine,
}

impl Ratio {
    /// The longer side over the shorter one, for those that are the same for every photo.
    fn long(self) -> Option<f64> {
        match self {
            Self::Free | Self::Original => None,
            Self::Square => Some(1.0),
            Self::FourToThree => Some(4.0 / 3.0),
            Self::ThreeToTwo => Some(3.0 / 2.0),
            Self::SixteenToNine => Some(16.0 / 9.0),
        }
    }
}

/// The two numbers of a perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tilt {
    Vertical,
    Horizontal,
}

/// The side or corner of a crop that is dragged: -1 for its left or top, 1 for its right or bottom, 0 for neither.
/// Neither of both is the crop as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// That of the photo as displayed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// The turn and crop of a photo while they are made.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draft {
    pub mirrored: bool,
    pub quarter_turns: u8,
    pub straighten: f64,
    /// In the photo as its file is, before it is mirrored and turned.
    pub perspective: Perspective,
    /// The crop as last drawn by hand. The ratio, the angle and the perspective only narrow it down for as long as they
    /// are chosen, so trying them out loses nothing.
    pub area: CropArea,
    pub ratio: Ratio,
    /// Whether the crop is taller than wide, for the ratios with a longer side.
    pub upright: bool,
}

impl Draft {
    pub fn of(edit: &PhotoEdit, size: Size) -> Self {
        let crop = to_pixels(edit.crop, turned(size, edit.quarter_turns));
        Self {
            mirrored: edit.mirrored,
            quarter_turns: edit.quarter_turns,
            straighten: edit.straighten,
            perspective: edit.perspective.unwrap_or_default(),
            area: edit.crop,
            ratio: Ratio::Free,
            upright: crop.height > crop.width,
        }
    }

    #[must_use]
    pub fn edit(&self, size: Size) -> PhotoEdit {
        PhotoEdit { crop: to_fractions(self.crop(size), self.frame(size)), ..self.lying() }
    }

    /// How the photo lies in its frame, uncropped.
    fn lying(&self) -> PhotoEdit {
        let Self { mirrored, quarter_turns, straighten, perspective, .. } = *self;
        PhotoEdit { mirrored, quarter_turns, straighten, perspective: Some(perspective), ..PhotoEdit::none() }.tidied()
    }

    fn limits(&self, size: Size) -> Limits {
        if self.perspective.is_neutral() {
            Limits::Straightened(self.frame(size), self.straighten)
        } else {
            Limits::Edges(edges_of(&self.lying(), size, self.frame(size)))
        }
    }

    /// The size of the photo after its quarter turns, which the crop is measured in.
    pub(crate) fn frame(&self, size: Size) -> Size {
        turned(size, self.quarter_turns)
    }

    #[must_use]
    pub fn crop(&self, size: Size) -> Rect {
        let frame = self.frame(size);
        let area = to_pixels(self.area, frame);
        let shaped = self.aspect(frame).map_or(area, |aspect| reshape(area, aspect, frame));
        self.fitted(shaped, size)
    }

    /// The crop as large as it fits into what there is of the photo, and as close to where it is as it then can be.
    fn fitted(&self, rect: Rect, size: Size) -> Rect {
        match self.limits(size) {
            Limits::Straightened(frame, straighten) => fit(rect, frame, straighten),
            Limits::Edges(edges) => fit_within(rect, &edges),
        }
    }

    /// Turns what the draft shows clockwise by quarters.
    pub fn turned(mut self, quarters: u8) -> Self {
        for _ in 0..quarters % 4 {
            let CropArea { left, top, width, height } = self.area;
            self = Self {
                quarter_turns: (self.quarter_turns + 1) % 4,
                area: CropArea { left: (1.0 - top - height).max(0.0), top: left, width: height, height: width },
                upright: !self.upright,
                ..self
            };
        }
        self
    }

    /// Flips what the draft shows left to right: its turns and its angle go the other way round.
    pub fn mirrored(self) -> Self {
        let left = (1.0 - self.area.left - self.area.width).max(0.0);
        Self {
            mirrored: !self.mirrored,
            quarter_turns: (4 - self.quarter_turns) % 4,
            straighten: 0.0 - self.straighten,
            area: CropArea { left, ..self.area },
            ..self
        }
    }

    /// Straightens by `degrees`, or as far towards it as the photo is large enough for.
    pub fn straightened(self, size: Size, degrees: f64) -> Self {
        let wanted = if degrees.is_nan() { 0.0 } else { degrees.clamp(-MAX_STRAIGHTEN, MAX_STRAIGHTEN) };
        let mut step = (wanted * STEPS).round();
        let at = |step: f64| Self { straighten: step / STEPS, ..self };
        while step != 0.0 && !at(step).is_possible(size) {
            step -= step.signum();
        }
        // Without the sign a zero may have.
        at(step + 0.0)
    }

    /// The perspective as the mirrored and turned photo has it.
    pub(crate) fn tilt(&self) -> Perspective {
        as_seen(self.perspective, self.mirrored, self.quarter_turns)
    }

    /// Tilts what the draft shows one way by `amount`, or as far towards it as the photo is large enough for.
    pub fn tilted(self, size: Size, way: Tilt, amount: f64) -> Self {
        let wanted = if amount.is_nan() { 0.0 } else { amount.clamp(-MAX_TILT, MAX_TILT) };
        let mut value = wanted.round();
        let tilt = self.tilt();
        let at = |value: f64| {
            self.with_tilt(match way {
                Tilt::Vertical => Perspective { vertical: value, ..tilt },
                Tilt::Horizontal => Perspective { horizontal: value, ..tilt },
            })
        };
        while value != 0.0 && !at(value).is_possible(size) {
            value -= value.signum();
        }
        at(value + 0.0)
    }

    /// The other way round of [`Self::tilt`].
    fn with_tilt(self, tilt: Perspective) -> Self {
        let Perspective { vertical, horizontal } = as_seen(tilt, false, (4 - self.quarter_turns) % 4);
        let horizontal = if self.mirrored { 0.0 - horizontal } else { horizontal };
        Self { perspective: Perspective { vertical, horizontal }, ..self }
    }

    /// Straightens and tilts the draft as its lines tell; `None` when the photo is too small for all of it.
    #[must_use]
    pub fn levelled(self, size: Size, Level { straighten, vertical, horizontal }: Level) -> Option<Self> {
        let tilted = self.with_tilt(Perspective { vertical, horizontal });
        Some(Self { straighten, ..tilted }).filter(|next| next.is_possible(size))
    }

    /// Keeps the crop to a ratio from now on, across or upright as it is; `None` when the photo is too small for it.
    #[must_use]
    pub fn with_ratio(self, size: Size, ratio: Ratio) -> Option<Self> {
        let frame = self.frame(size);
        let Rect { width, height, .. } =
            if ratio == Ratio::Original { to_pixels(CropArea::WHOLE, frame) } else { to_pixels(self.area, frame) };
        Some(Self { ratio, upright: height > width, ..self }).filter(|next| next.is_possible(size))
    }

    #[must_use]
    pub fn with_upright(self, size: Size, upright: bool) -> Option<Self> {
        Some(Self { upright, ..self }).filter(|next| next.is_possible(size))
    }

    /// Whether the ratio has a longer side, so it can be across or upright.
    pub(crate) fn has_orientation(&self) -> bool {
        !matches!(self.ratio, Ratio::Free | Ratio::Square)
    }

    /// Drags the crop, or a side or corner of it, by pixels of the photo, as far as it stays inside and is not too
    /// small.
    pub fn dragged(self, size: Size, grip: Grip, x: f64, y: f64) -> Self {
        let frame = self.frame(size);
        let start = self.crop(size);
        let limits = self.limits(size);
        let inside = |rect: Rect| limits.excess(rect);
        let large = |rect: Rect| [inside(rect), too_small(rect, frame).to_vec()].concat();
        let (grip_x, grip_y) = (f64::from(grip.x), f64::from(grip.y));
        let crop = match (grip, self.aspect(frame)) {
            (Grip { x: 0, y: 0 }, _) => {
                let across = |from: Rect| Rect { left: start.left + x, ..from };
                let down = |from: Rect| Rect { top: start.top + y, ..from };
                slide(start, [&across, &down, &across], inside)
            }
            (_, None) => {
                let across = |from: Rect| Rect {
                    left: if grip.x == -1 { start.left + x } else { from.left },
                    width: start.width + grip_x * x,
                    ..from
                };
                let down = |from: Rect| Rect {
                    top: if grip.y == -1 { start.top + y } else { from.top },
                    height: start.height + grip_y * y,
                    ..from
                };
                slide(start, [&across, &down, &across], large)
            }
            (_, Some(aspect)) => {
                let wider = start.width + grip_x * x;
                let higher = (start.height + grip_y * y) * aspect;
                let width = match (grip.x, grip.y) {
                    (0, _) => higher,
                    (_, 0) => wider,
                    _ => wider.max(higher),
                };
                let width = width.max(0.0);
                let height = width / aspect;
                // The opposite side or corner stays; of a side, the middle does.
                let target = Rect {
                    left: start.left + (1.0 - grip_x) / 2.0 * (start.width - width),
                    top: start.top + (1.0 - grip_y) / 2.0 * (start.height - height),
                    width,
                    height,
                };
                advance(start, target, large)
            }
        };
        Self { area: to_fractions(crop, frame), ..self }
    }

    /// Has the crop show the photo `factor` times as large around the point `x`, `y` of it, as far as there is enough of
    /// it.
    pub fn zoomed(self, size: Size, factor: f64, x: f64, y: f64) -> Self {
        if !(factor > 0.0 && factor.is_finite()) {
            return self;
        }
        let frame = self.frame(size);
        let start = self.crop(size);
        let most = (start.width / smallest(frame.width)).min(start.height / smallest(frame.height));
        let scale = 1.0 / factor.min(most.max(1.0));
        let target = Rect {
            left: x - (x - start.left) * scale,
            top: y - (y - start.top) * scale,
            width: start.width * scale,
            height: start.height * scale,
        };
        Self { area: to_fractions(self.fitted(target, size), frame), ..self }
    }

    /// The ratio the crop has just now, whether it is kept to it or not.
    #[must_use]
    pub fn near_ratio(&self, size: Size) -> Option<Ratio> {
        let Rect { width, height, .. } = self.crop(size);
        let shape = width.max(height) / width.min(height);
        let fixed = [Ratio::Square, Ratio::FourToThree, Ratio::ThreeToTwo, Ratio::SixteenToNine];
        fixed.into_iter().find(|ratio| ratio.long().is_some_and(|long| (shape / long - 1.0).abs() < NEAR_RATIO))
    }

    /// Whether the photo is large enough for the draft: a small one straightened far, or cut to 16:9, is not.
    fn is_possible(&self, size: Size) -> bool {
        too_small(self.crop(size), self.frame(size)).iter().all(|missing| *missing <= HAIR)
    }

    /// The width over the height that the draft keeps its crop to, if any.
    fn aspect(&self, frame: Size) -> Option<f64> {
        let long = match self.ratio {
            Ratio::Free => return None,
            Ratio::Original => frame.width.max(frame.height) / frame.width.min(frame.height),
            ratio => ratio.long()?,
        };
        Some(if self.upright { 1.0 / long } else { long })
    }
}

fn turned(size: Size, quarters: u8) -> Size {
    if quarters % 2 == 1 { Size { width: size.height, height: size.width } } else { size }
}

fn to_pixels(area: CropArea, frame: Size) -> Rect {
    Rect {
        left: area.left * frame.width,
        top: area.top * frame.height,
        width: area.width * frame.width,
        height: area.height * frame.height,
    }
}

fn to_fractions(rect: Rect, frame: Size) -> CropArea {
    let left = (rect.left / frame.width).clamp(0.0, 1.0);
    let top = (rect.top / frame.height).clamp(0.0, 1.0);
    let width = (rect.width / frame.width).clamp(0.0, 1.0 - left);
    let height = (rect.height / frame.height).clamp(0.0, 1.0 - top);
    CropArea { left, top, width, height }
}

/// The perspective of a file as the photo has it once it is mirrored and turned.
pub(crate) fn as_seen(perspective: Perspective, mirrored: bool, quarter_turns: u8) -> Perspective {
    // The two numbers are an arrow to where the photo gets smaller, which turns along with it.
    let Perspective { mut vertical, mut horizontal } = perspective;
    if mirrored {
        horizontal = 0.0 - horizontal;
    }
    for _ in 0..quarter_turns % 4 {
        (horizontal, vertical) = (0.0 - vertical, horizontal);
    }
    Perspective { vertical, horizontal }
}

/// What a crop has to stay within.
enum Limits {
    /// The frame and the photo that is turned in it by an angle.
    Straightened(Size, f64),
    Edges(Vec<Edge>),
}

/// The points `x`, `y` of a frame with `across x + down y <= most`, where `across` and `down` are a vector of length 1.
#[derive(Debug, Clone, Copy)]
struct Edge {
    across: f64,
    down: f64,
    most: f64,
}

impl Limits {
    /// How far a crop reaches over each limit. All of them are linear in its sides, which [`advance`] relies on.
    fn excess(&self, rect: Rect) -> Vec<f64> {
        match self {
            Self::Straightened(frame, straighten) => excess(rect, *frame, *straighten),
            Self::Edges(edges) => edges.iter().map(|edge| edge.excess(rect)).collect(),
        }
    }
}

impl Edge {
    fn beyond(&self, (x, y): (f64, f64)) -> f64 {
        self.across * x + self.down * y - self.most
    }

    /// That of the corner of a crop that is the furthest out.
    fn excess(&self, Rect { left, top, width, height }: Rect) -> f64 {
        self.beyond((
            if self.across > 0.0 { left + width } else { left },
            if self.down > 0.0 { top + height } else { top },
        ))
    }

    /// The edge that the middle of a crop has to stay within for all of it to be within this one.
    fn around(self, width: f64, height: f64) -> Self {
        Self { most: self.most - f64::midpoint(self.across.abs() * width, self.down.abs() * height), ..self }
    }
}

/// The edges of the frame and of the photo as a perspective shows it in there.
fn edges_of(lying: &PhotoEdit, size: Size, frame: Size) -> Vec<Edge> {
    let there = lying.projection(size.width, size.height);
    let corners =
        [(0.0, 0.0), (size.width, 0.0), (size.width, size.height), (0.0, size.height)].map(|(x, y)| there.point(x, y));
    // Mirrored, the corners go the other way round.
    let outwards = if lying.mirrored { -1.0 } else { 1.0 };
    let sides = (0..corners.len()).map(|index| {
        let (from, to) = (corners[index], corners[(index + 1) % corners.len()]);
        let (x, y) = (to.0 - from.0, to.1 - from.1);
        let by = outwards / x.hypot(y);
        let (across, down) = (y * by, (0.0 - x) * by);
        Edge { across, down, most: across * from.0 + down * from.1 }
    });
    let of_frame = [
        Edge { across: -1.0, down: 0.0, most: 0.0 },
        Edge { across: 0.0, down: -1.0, most: 0.0 },
        Edge { across: 1.0, down: 0.0, most: frame.width },
        Edge { across: 0.0, down: 1.0, most: frame.height },
    ];
    of_frame.into_iter().chain(sides).collect()
}

/// The point within `edges` that is closest to `to`, if there is any.
fn closest(to: (f64, f64), edges: &[Edge]) -> Option<(f64, f64)> {
    let on_edges = edges.iter().map(|edge| {
        let beyond = edge.beyond(to);
        (to.0 - edge.across * beyond, to.1 - edge.down * beyond)
    });
    let crossings = edges.iter().enumerate().flat_map(|(index, one)| {
        edges[index + 1..].iter().map(|other| {
            let determinant = one.across * other.down - other.across * one.down;
            let x = (one.most * other.down - other.most * one.down) / determinant;
            (x, (one.across * other.most - other.across * one.most) / determinant)
        })
    });
    let distance = |(x, y): (f64, f64)| (x - to.0).hypot(y - to.1);
    // Parallel edges cross nowhere, and what is no number is not within any.
    std::iter::once(to)
        .chain(on_edges)
        .chain(crossings)
        .filter(|point| edges.iter().all(|edge| edge.beyond(*point) <= HAIR))
        .min_by(|one, other| distance(*one).total_cmp(&distance(*other)))
}

/// The largest crop of the shape of `rect` within `edges` that is no larger, at the place closest to it. A perspective
/// leaves a photo that is no longer the same on all sides of its centre, so growing it from there would end too early.
fn fit_within(rect: Rect, edges: &[Edge]) -> Rect {
    let Rect { width, height, .. } = rect;
    let wanted = middle(rect);
    let middle_of = |scale: f64| {
        let edges: Vec<Edge> = edges.iter().map(|edge| edge.around(scale * width, scale * height)).collect();
        closest(wanted, &edges)
    };
    if let Some(found) = middle_of(1.0) {
        return around(found, width, height);
    }
    let (mut scale, mut too_large) = (0.0, 1.0);
    let mut at = wanted;
    for _ in 0..HALVINGS {
        let between = f64::midpoint(scale, too_large);
        match middle_of(between) {
            Some(found) => (scale, at) = (between, found),
            None => too_large = between,
        }
    }
    around(at, width * scale, height * scale)
}

/// How far a crop reaches over the frame, and over the edges of the photo turned inside it.
fn excess(Rect { left, top, width, height }: Rect, frame: Size, straighten: f64) -> Vec<f64> {
    let mut over = vec![-left, -top, left + width - frame.width, top + height - frame.height];
    if straighten == 0.0 {
        return over;
    }
    let edit = PhotoEdit { straighten, ..PhotoEdit::none() };
    for corner_x in [left, left + width] {
        for corner_y in [top, top + height] {
            let (x, y) = edit.source_of(corner_x, corner_y, (frame.width, frame.height));
            over.extend([-x, x - frame.width, -y, y - frame.height]);
        }
    }
    over
}

fn smallest(side: f64) -> f64 {
    MIN_CROP.min(side)
}

fn too_small(rect: Rect, frame: Size) -> [f64; 2] {
    [smallest(frame.width) - rect.width, smallest(frame.height) - rect.height]
}

/// As far from `from` towards `to` as the limits allow.
fn advance(from: Rect, to: Rect, limits: impl Fn(Rect) -> Vec<f64>) -> Rect {
    let part = limits(from).into_iter().zip(limits(to)).fold(1.0, |least: f64, (before, after)| {
        if after <= HAIR {
            return least;
        }
        let start = before.min(0.0);
        least.min(start / (start - after))
    });
    let mix = |from: f64, to: f64| from + (to - from) * part;
    Rect {
        left: mix(from.left, to.left),
        top: mix(from.top, to.top),
        width: mix(from.width, to.width),
        height: mix(from.height, to.height),
    }
}

/// Goes as far as each of the steps can, one after the other, so it slides along an edge it meets.
fn slide(start: Rect, steps: [&dyn Fn(Rect) -> Rect; 3], limits: impl Fn(Rect) -> Vec<f64>) -> Rect {
    steps.into_iter().fold(start, |from, step| advance(from, step(from), &limits))
}

fn around((x, y): (f64, f64), width: f64, height: f64) -> Rect {
    Rect { left: x - width / 2.0, top: y - height / 2.0, width, height }
}

fn middle(rect: Rect) -> (f64, f64) {
    (rect.left + rect.width / 2.0, rect.top + rect.height / 2.0)
}

/// The crop inside the straightened photo: as large as fits, and as close to where it was as it then can be.
fn fit(rect: Rect, frame: Size, straighten: f64) -> Rect {
    let limits = |candidate: Rect| excess(candidate, frame, straighten);
    let centre = (frame.width / 2.0, frame.height / 2.0);
    let Rect { width, height, .. } = advance(around(centre, 0.0, 0.0), around(centre, rect.width, rect.height), limits);
    advance(around(centre, width, height), around(middle(rect), width, height), limits)
}

/// The largest crop of `aspect` inside `rect`, or the smallest there may be.
fn reshape(rect: Rect, aspect: f64, frame: Size) -> Rect {
    let width = rect.width.min(rect.height * aspect);
    let height = width / aspect;
    let grown = (smallest(frame.width) / width).max(smallest(frame.height) / height).max(1.0);
    around(middle(rect), width * grown, height * grown)
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        drafts: Vec<Case>,
    }

    /// What a draft is after some steps, as another program found it from the model of a camera.
    #[derive(Deserialize)]
    struct Case {
        width: f64,
        height: f64,
        edit: PhotoEdit,
        steps: Vec<Step>,
        result: PhotoEdit,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Step {
        Vertical(f64),
        Horizontal(f64),
        Straighten(f64),
        Turn(u8),
        Mirror(bool),
        Ratio(String),
        Drag { grip: [i8; 2], by: [f64; 2] },
    }

    impl Step {
        fn take(&self, draft: Draft, size: Size) -> Draft {
            match self {
                Self::Vertical(amount) => draft.tilted(size, Tilt::Vertical, *amount),
                Self::Horizontal(amount) => draft.tilted(size, Tilt::Horizontal, *amount),
                Self::Straighten(degrees) => draft.straightened(size, *degrees),
                Self::Turn(quarters) => draft.turned(*quarters),
                Self::Mirror(is_on) => {
                    if *is_on {
                        draft.mirrored()
                    } else {
                        draft
                    }
                }
                Self::Ratio(name) => {
                    let ratio = match name.as_str() {
                        "original" => Ratio::Original,
                        "square" => Ratio::Square,
                        "16:9" => Ratio::SixteenToNine,
                        _ => panic!("{name} is no ratio of the cases"),
                    };
                    draft.with_ratio(size, ratio).expect("large enough")
                }
                Self::Drag { grip: [x, y], by } => draft.dragged(size, Grip { x: *x, y: *y }, by[0], by[1]),
            }
        }
    }

    use crate::settings::is_near;

    const LANDSCAPE: Size = Size { width: 4000.0, height: 3000.0 };

    fn draft() -> Draft {
        Draft::of(&PhotoEdit::none(), LANDSCAPE)
    }

    fn is_valid(draft: Draft, size: Size) -> bool {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "sizes of the tests")]
        let (width, height) = (size.width as u32, size.height as u32);
        draft.edit(size).is_valid(width, height)
    }

    fn assert_crop(draft: Draft, size: Size, expected: [f64; 4]) {
        let Rect { left, top, width, height } = draft.crop(size);
        let near = [left, top, width, height].iter().zip(expected).all(|(one, other)| (one - other).abs() < 0.01);
        assert!(near, "{:?} is not {expected:?}", draft.crop(size));
    }

    #[test]
    fn an_edit_is_the_same_after_it_was_open() {
        let edit = PhotoEdit {
            mirrored: true,
            quarter_turns: 3,
            straighten: -4.5,
            crop: CropArea { left: 0.3, top: 0.3, width: 0.4, height: 0.35 },
            ..PhotoEdit::none()
        };
        let again = Draft::of(&edit, LANDSCAPE).edit(LANDSCAPE);
        assert!(super::super::settings::is_same(&again, &edit), "{again:?}");
    }

    #[test]
    fn four_turns_and_two_mirrors_change_nothing_and_a_turn_goes_the_way_the_server_turns() {
        let start = draft().dragged(LANDSCAPE, Grip { x: -1, y: -1 }, 400.0, 900.0).straightened(LANDSCAPE, 3.0);
        assert_eq!(start.turned(4).edit(LANDSCAPE).quarter_turns, 0);
        for quarters in 1..4 {
            let turned = start.turned(quarters).edit(LANDSCAPE);
            let server = start.edit(LANDSCAPE).turned_by(quarters);
            let sides = |crop: CropArea| [crop.left, crop.top, crop.width, crop.height];
            let near = sides(turned.crop).iter().zip(sides(server.crop)).all(|(one, other)| (one - other).abs() < 1e-9);
            assert!(near && turned.quarter_turns == server.quarter_turns, "{turned:?} is not {server:?}");
        }
        let twice = start.mirrored().mirrored();
        assert!(super::super::settings::is_same(&twice.edit(LANDSCAPE), &start.edit(LANDSCAPE)));
        let mirrored = start.turned(1).mirrored();
        assert_eq!((mirrored.mirrored, mirrored.quarter_turns, mirrored.straighten), (true, 3, -3.0));
    }

    #[test]
    fn a_crop_is_dragged_as_far_as_the_photo_goes() {
        assert_crop(
            draft().dragged(LANDSCAPE, Grip { x: 1, y: 0 }, -1000.0, 77.0),
            LANDSCAPE,
            [0.0, 0.0, 3000.0, 3000.0],
        );
        let corner = draft().dragged(LANDSCAPE, Grip { x: -1, y: -1 }, 1000.0, 500.0);
        assert_crop(corner, LANDSCAPE, [1000.0, 500.0, 3000.0, 2500.0]);
        assert_crop(
            corner.dragged(LANDSCAPE, Grip { x: 0, y: 0 }, -5000.0, -200.0),
            LANDSCAPE,
            [0.0, 300.0, 3000.0, 2500.0],
        );
        let least = draft().dragged(LANDSCAPE, Grip { x: 1, y: 1 }, -9000.0, -9000.0);
        assert_crop(least, LANDSCAPE, [0.0, 0.0, 64.0, 64.0]);
    }

    #[test]
    fn a_crop_slides_along_an_edge_it_meets() {
        let draft = cut(LANDSCAPE, 0.25, 0.25, 0.5, 0.5).dragged(LANDSCAPE, Grip { x: 1, y: 1 }, 5000.0, 100.0);
        assert_crop(draft, LANDSCAPE, [1000.0, 750.0, 3000.0, 1600.0]);
        let moved = draft.dragged(LANDSCAPE, Grip { x: 0, y: 0 }, 50.0, -200.0);
        assert_crop(moved, LANDSCAPE, [1000.0, 550.0, 3000.0, 1600.0]);
    }

    #[test]
    fn straightening_goes_in_tenths_of_a_degree() {
        assert_eq!(draft().straightened(LANDSCAPE, 1.2345).straighten, 1.2);
        assert_eq!(draft().straightened(LANDSCAPE, -2.25).straighten, -2.3);
        let none = draft().straightened(LANDSCAPE, -0.01);
        assert!(none.straighten.is_sign_positive() && none == draft(), "no -0.0");
    }

    #[test]
    fn straightening_moves_a_crop_out_of_a_corner_that_turned_away_and_shrinks_it_only_where_it_has_to() {
        let corner = cut(LANDSCAPE, 0.0, 0.0, 0.2, 0.2).straightened(LANDSCAPE, 20.0);
        let CropArea { left, width, .. } = corner.edit(LANDSCAPE).crop;
        assert!((width - 0.2).abs() < 1e-9 && left > 0.0 && is_valid(corner, LANDSCAPE), "{left} {width}");
        let inside = cut(LANDSCAPE, 0.4, 0.4, 0.2, 0.2).straightened(LANDSCAPE, 10.0);
        assert!((inside.edit(LANDSCAPE).crop.left - 0.4).abs() < 1e-9);
        // The largest crop of the same shape: 1 / (cos 5° + 4/3 sin 5°).
        let whole = draft().straightened(LANDSCAPE, 5.0).edit(LANDSCAPE).crop.width;
        assert!((whole - 0.89896).abs() < 1e-4, "{whole}");
    }

    #[test]
    fn photos_of_all_shapes_are_straightened_by_any_angle_turned_or_not() {
        for (width, height) in [(4000.0, 3000.0), (3000.0, 4000.0), (23216.0, 2700.0), (301.0, 299.0)] {
            let size = Size { width, height };
            for start in [cut(size, 0.0, 0.0, 1.0, 1.0), cut(size, 0.7, 0.0, 0.3, 0.9)] {
                for step in -18..=18 {
                    let degrees = f64::from(step) * 2.5;
                    for lying in [start, start.turned(1)] {
                        assert!(is_valid(lying.straightened(size, degrees), size), "{lying:?} by {degrees}");
                    }
                }
            }
        }
    }

    #[test]
    fn levelling_is_what_each_of_its_numbers_does_by_hand_unless_the_photo_is_too_small_for_it() {
        let turned = cut(LANDSCAPE, 0.25, 0.25, 0.5, 0.5).turned(1).mirrored();
        let level = Level { straighten: -2.5, vertical: 30.0, horizontal: -6.0 };
        let by_hand = turned
            .tilted(LANDSCAPE, Tilt::Vertical, 30.0)
            .tilted(LANDSCAPE, Tilt::Horizontal, -6.0)
            .straightened(LANDSCAPE, -2.5);
        assert_eq!(turned.levelled(LANDSCAPE, level), Some(by_hand));
        assert_eq!(by_hand.tilt(), Perspective { vertical: 30.0, horizontal: -6.0 });
        let small = Size { width: 80.0, height: 65.0 };
        assert_eq!(Draft::of(&PhotoEdit::none(), small).levelled(small, level), None);
    }

    #[test]
    fn a_straightened_crop_has_no_corner_outside_the_photo() {
        for degrees in [-45.0, -10.0, 0.1, 5.0, 45.0] {
            for ratio in [Ratio::Free, Ratio::Original, Ratio::Square, Ratio::SixteenToNine] {
                let draft =
                    draft().with_ratio(LANDSCAPE, ratio).expect("large enough").straightened(LANDSCAPE, degrees);
                assert!(is_valid(draft, LANDSCAPE), "{draft:?}");
                for grip in [Grip { x: 0, y: 0 }, Grip { x: 1, y: 0 }, Grip { x: -1, y: 1 }] {
                    assert!(is_valid(draft.dragged(LANDSCAPE, grip, 300.0, -7000.0), LANDSCAPE), "{draft:?} {grip:?}");
                }
            }
        }
        let back = draft().straightened(LANDSCAPE, 20.0).straightened(LANDSCAPE, 0.0);
        assert_crop(back, LANDSCAPE, [0.0, 0.0, 4000.0, 3000.0]);
        assert!(draft().straightened(LANDSCAPE, f64::NAN).straighten.abs() < f64::EPSILON);
        assert!((draft().straightened(LANDSCAPE, 100.0).straighten - 45.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_draft_in_perspective_is_cut_as_the_shared_cases_say() {
        let cases: Cases =
            serde_json::from_str(include_str!("../../protocol/crop-cases.json")).expect("the cases are readable");
        assert!(!cases.drafts.is_empty());
        for Case { width, height, edit, steps, result } in cases.drafts {
            let size = Size { width, height };
            let draft = steps.iter().fold(Draft::of(&edit, size), |draft, step| step.take(draft, size));
            assert!(is_valid(draft, size), "{edit:?} {steps:?}");
            let drawn = draft.edit(size);
            assert!(is_near(&drawn, &result, 1e-6), "{edit:?} {steps:?}: {drawn:?} is not {result:?}");
        }
    }

    #[test]
    fn a_tilt_goes_by_what_the_photo_shows() {
        for mirrored in [false, true] {
            for quarters in 0..4 {
                let turned = draft().turned(quarters);
                let turned = if mirrored { turned.mirrored() } else { turned };
                let tilted = turned.tilted(LANDSCAPE, Tilt::Vertical, 50.0).tilted(LANDSCAPE, Tilt::Horizontal, -20.0);
                assert_eq!(tilted.tilt(), Perspective { vertical: 50.0, horizontal: -20.0 });
                assert_eq!(tilted.turned(1).tilt(), Perspective { vertical: -20.0, horizontal: -50.0 });
                assert_eq!(tilted.mirrored().tilt(), Perspective { vertical: 50.0, horizontal: 20.0 });
                let frame = tilted.frame(LANDSCAPE);
                let source = tilted.edit(LANDSCAPE).source(LANDSCAPE.width, LANDSCAPE.height);
                let across = |y: f64| {
                    let ((left, top), (right, bottom)) =
                        (source.point(frame.width / 2.0 - 1.0, y), source.point(frame.width / 2.0 + 1.0, y));
                    (right - left).hypot(bottom - top) / 2.0
                };
                assert!(across(100.0) < 0.95 && across(frame.height - 100.0) > 1.05, "it leans back: larger above");
            }
        }
        for amount in [f64::NAN, -0.3] {
            assert_eq!(draft().tilted(LANDSCAPE, Tilt::Vertical, amount).edit(LANDSCAPE), PhotoEdit::none());
        }
        assert_eq!(draft().tilted(LANDSCAPE, Tilt::Horizontal, 500.0).tilt().horizontal, 100.0);
    }

    /// A crop in parts of the photo.
    fn cut(size: Size, left: f64, top: f64, width: f64, height: f64) -> Draft {
        Draft { area: CropArea { left, top, width, height }, ..Draft::of(&PhotoEdit::none(), size) }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_fingers() {
        assert_crop(draft().zoomed(LANDSCAPE, 2.0, 1000.0, 3000.0), LANDSCAPE, [500.0, 1500.0, 2000.0, 1500.0]);
    }

    #[test]
    fn zooming_out_ends_at_the_edges_and_zooming_in_at_64_pixels() {
        let quarter = cut(LANDSCAPE, 0.0, 0.0, 0.5, 0.5);
        assert_crop(quarter.zoomed(LANDSCAPE, 0.1, 500.0, 500.0), LANDSCAPE, [0.0, 0.0, 4000.0, 3000.0]);
        let closest = quarter.zoomed(LANDSCAPE, 1000.0, 500.0, 500.0);
        let height = |draft: Draft| draft.crop(LANDSCAPE).height;
        assert!((height(closest) - 64.0).abs() < 1e-6, "{}", height(closest));
        assert!(is_valid(closest, LANDSCAPE));
        assert!((height(closest.zoomed(LANDSCAPE, 2.0, 500.0, 500.0)) - height(closest)).abs() < 1e-6);
        for factor in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(quarter.zoomed(LANDSCAPE, factor, 500.0, 500.0), quarter);
        }
    }

    #[test]
    fn a_zoomed_crop_stays_inside_the_photo_wherever_it_goes() {
        let straightened = cut(LANDSCAPE, 0.25, 0.25, 0.5, 0.5).straightened(LANDSCAPE, 12.0);
        let kept = straightened.with_ratio(LANDSCAPE, Ratio::ThreeToTwo).expect("large enough");
        for start in [straightened, kept, draft().turned(1).straightened(LANDSCAPE, -40.0)] {
            for (x, y) in [(900.0, -700.0), (-5000.0, 5000.0), (40.0, 3000.0), (0.0, 0.0)] {
                for factor in [0.3, 1.0, 3.0] {
                    let zoomed = start.zoomed(LANDSCAPE, factor, x, y);
                    assert!(is_valid(zoomed, LANDSCAPE), "{start:?} {factor} at {x}, {y}");
                }
            }
        }
        let Rect { width, height, .. } = kept.zoomed(LANDSCAPE, 1.7, 1200.0, 900.0).crop(LANDSCAPE);
        assert!((width / height - 1.5).abs() < 1e-6, "it keeps its ratio");
    }

    #[test]
    fn a_photo_in_perspective_is_zoomed_as_far_as_there_is_something_of_it() {
        let tilted = draft().tilted(LANDSCAPE, Tilt::Vertical, 60.0);
        let near = tilted.zoomed(LANDSCAPE, 3.0, 500.0, 400.0);
        assert!(is_valid(near, LANDSCAPE));
        assert!((tilted.crop(LANDSCAPE).width / 3.0 - near.crop(LANDSCAPE).width).abs() < 1e-6);
        let back = near.zoomed(LANDSCAPE, 0.1, 500.0, 400.0).edit(LANDSCAPE).crop.width;
        assert!((tilted.edit(LANDSCAPE).crop.width - back).abs() < 1e-6, "{back}");
    }

    #[test]
    fn a_crop_tells_the_ratio_it_comes_by() {
        let portrait = Size { width: 3000.0, height: 4000.0 };
        assert_eq!(draft().near_ratio(LANDSCAPE), Some(Ratio::FourToThree));
        assert_eq!(cut(LANDSCAPE, 0.0, 0.0, 0.75, 1.0).near_ratio(LANDSCAPE), Some(Ratio::Square));
        assert_eq!(cut(portrait, 0.0, 0.0, 0.5, 0.5625).near_ratio(portrait), Some(Ratio::ThreeToTwo));
        assert_eq!(cut(LANDSCAPE, 0.0, 0.0, 0.8, 1.0).near_ratio(LANDSCAPE), None);
    }

    #[test]
    fn a_ratio_holds_across_and_upright() {
        let across = draft().with_ratio(LANDSCAPE, Ratio::SixteenToNine).expect("large enough");
        assert_crop(across, LANDSCAPE, [0.0, 375.0, 4000.0, 2250.0]);
        assert!(across.has_orientation() && !draft().has_orientation());
        let upright = across.with_upright(LANDSCAPE, true).expect("large enough");
        assert_crop(upright, LANDSCAPE, [1156.25, 0.0, 1687.5, 3000.0]);
        let dragged = across.dragged(LANDSCAPE, Grip { x: 1, y: 0 }, -400.0, 0.0);
        assert_crop(dragged, LANDSCAPE, [0.0, 487.5, 3600.0, 2025.0]);
        let free = across.with_ratio(LANDSCAPE, Ratio::Free).expect("large enough");
        assert_crop(free, LANDSCAPE, [0.0, 0.0, 4000.0, 3000.0]);
        let square = cut(LANDSCAPE, 0.25, 0.25, 0.5, 0.5).with_ratio(LANDSCAPE, Ratio::Square).expect("large enough");
        assert_crop(square, LANDSCAPE, [1250.0, 750.0, 1500.0, 1500.0]);
        let corner = square.dragged(LANDSCAPE, Grip { x: -1, y: -1 }, 300.0, 100.0);
        assert_crop(corner, LANDSCAPE, [1350.0, 850.0, 1400.0, 1400.0]);
    }

    #[test]
    fn every_ratio_has_its_shape_however_the_photo_lies() {
        let portrait = Size { width: 3000.0, height: 4000.0 };
        for (ratio, long) in [
            (Ratio::Original, 4.0 / 3.0),
            (Ratio::Square, 1.0),
            (Ratio::FourToThree, 4.0 / 3.0),
            (Ratio::ThreeToTwo, 1.5),
            (Ratio::SixteenToNine, 16.0 / 9.0),
        ] {
            let assert_shape = |draft: Draft, size: Size, expected: f64| {
                let Rect { width, height, .. } = draft.crop(size);
                assert!((width / height - expected).abs() < 1e-9, "{ratio:?}: {width} x {height}");
            };
            let kept = |size: Size| Draft::of(&PhotoEdit::none(), size).with_ratio(size, ratio).expect("large enough");
            assert_shape(kept(LANDSCAPE), LANDSCAPE, long);
            assert_shape(kept(LANDSCAPE).turned(1), LANDSCAPE, 1.0 / long);
            assert_shape(kept(portrait), portrait, 1.0 / long);
            assert_shape(kept(portrait).with_upright(portrait, false).expect("large enough"), portrait, long);
        }
    }

    #[test]
    fn a_tiny_or_very_wide_photo_takes_only_what_it_is_large_enough_for() {
        let small = Size { width: 90.0, height: 64.0 };
        assert_eq!(Draft::of(&PhotoEdit::none(), small).with_ratio(small, Ratio::SixteenToNine), None);
        let grown = cut(LANDSCAPE, 0.5, 0.5, 0.016, 0.022).with_ratio(LANDSCAPE, Ratio::SixteenToNine);
        assert!(grown.is_some_and(|grown| is_valid(grown, LANDSCAPE)), "a small crop grows for it");
        let tiny = Size { width: 60.0, height: 40.0 };
        let draft = Draft::of(&PhotoEdit::none(), tiny);
        assert_eq!(draft.with_ratio(tiny, Ratio::Square), None);
        assert_crop(draft.dragged(tiny, Grip { x: 1, y: 1 }, -30.0, -30.0), tiny, [0.0, 0.0, 60.0, 40.0]);
        assert!(draft.straightened(tiny, 30.0).straighten.abs() < f64::EPSILON);
        let wide = Size { width: 8000.0, height: 640.0 };
        let straightened = Draft::of(&PhotoEdit::none(), wide).straightened(wide, 45.0);
        assert!(straightened.straighten > 1.0 && is_valid(straightened, wide), "{straightened:?}");
        let line = Size { width: 5000.0, height: 1.0 };
        let cut = Draft::of(&PhotoEdit::none(), line).dragged(line, Grip { x: 1, y: 0 }, -4990.0, 0.0);
        assert_crop(cut, line, [0.0, 0.0, 64.0, 1.0]);
    }
}
