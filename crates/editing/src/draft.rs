//! The turn and crop of a photo while they are made, in pixels of the photo as displayed.

use elea_protocol::{CropArea, MAX_STRAIGHTEN, MIN_CROP, PhotoEdit};

/// Steps of the angle per degree.
const STEPS: f64 = 10.0;
/// Far below a pixel: a crop lying on an edge may still slide along it.
const HAIR: f64 = 1e-6;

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Draft {
    pub mirrored: bool,
    pub quarter_turns: u8,
    pub straighten: f64,
    /// The crop as last drawn by hand. The ratio and the angle only narrow it down for as long as they are chosen, so
    /// trying them out loses nothing.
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
            area: edit.crop,
            ratio: Ratio::Free,
            upright: crop.height > crop.width,
        }
    }

    pub fn edit(&self, size: Size) -> PhotoEdit {
        PhotoEdit {
            mirrored: self.mirrored,
            quarter_turns: self.quarter_turns,
            straighten: self.straighten,
            crop: to_fractions(self.crop(size), self.frame(size)),
            ..PhotoEdit::none()
        }
    }

    /// The size of the photo after its quarter turns, which the crop is measured in.
    pub fn frame(&self, size: Size) -> Size {
        turned(size, self.quarter_turns)
    }

    pub fn crop(&self, size: Size) -> Rect {
        let frame = self.frame(size);
        let area = to_pixels(self.area, frame);
        let shaped = self.aspect(frame).map_or(area, |aspect| reshape(area, aspect, frame));
        fit(shaped, frame, self.straighten)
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

    /// Keeps the crop to a ratio from now on, across or upright as it is; `None` when the photo is too small for it.
    pub fn with_ratio(self, size: Size, ratio: Ratio) -> Option<Self> {
        let frame = self.frame(size);
        let Rect { width, height, .. } =
            if ratio == Ratio::Original { to_pixels(CropArea::WHOLE, frame) } else { to_pixels(self.area, frame) };
        Some(Self { ratio, upright: height > width, ..self }).filter(|next| next.is_possible(size))
    }

    pub fn with_upright(self, size: Size, upright: bool) -> Option<Self> {
        Some(Self { upright, ..self }).filter(|next| next.is_possible(size))
    }

    /// Whether the ratio has a longer side, so it can be across or upright.
    pub fn has_orientation(&self) -> bool {
        !matches!(self.ratio, Ratio::Free | Ratio::Square)
    }

    /// Drags the crop, or a side or corner of it, by pixels of the photo, as far as it stays inside and is not too
    /// small.
    pub fn dragged(self, size: Size, grip: Grip, x: f64, y: f64) -> Self {
        let frame = self.frame(size);
        let start = self.crop(size);
        let inside = |rect: Rect| excess(rect, frame, self.straighten);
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

    /// Whether the photo is large enough for the draft: a small one straightened far, or cut to 16:9, is not.
    fn is_possible(&self, size: Size) -> bool {
        too_small(self.crop(size), self.frame(size)).iter().all(|missing| *missing <= HAIR)
    }

    /// The width over the height that the draft keeps its crop to, if any.
    fn aspect(&self, frame: Size) -> Option<f64> {
        let long = match self.ratio {
            Ratio::Free => return None,
            Ratio::Original => frame.width.max(frame.height) / frame.width.min(frame.height),
            Ratio::Square => 1.0,
            Ratio::FourToThree => 4.0 / 3.0,
            Ratio::ThreeToTwo => 3.0 / 2.0,
            Ratio::SixteenToNine => 16.0 / 9.0,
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

/// How far a crop reaches over each of its limits: the frame, and the edges of the photo turned inside it. All of them
/// are linear in the crop's sides, which [`advance`] relies on.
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
    use super::*;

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
    }

    #[test]
    fn a_tiny_or_very_wide_photo_takes_only_what_it_is_large_enough_for() {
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
