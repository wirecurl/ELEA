//! Strokes of a brush as they are drawn: how large the brush is on the screen, and the few points of what a pointer did
//! that tell where it went.

use elea_protocol::{BRUSH_RADII, BrushStroke, MAX_STROKE_POINTS, MAX_STROKES, Mask, MaskShape};
use elea_retouch::simplified;

use crate::masks::{ShapePlace, is_around, within_reach};

/// The radius of the smallest and the largest brush in pixels of the screen.
const RADII: [f64; 2] = [2.0, 200.0];
/// The least and the largest [`Brush::size`].
pub const BRUSH_SIZES: [f64; 2] = [1.0, 100.0];
/// How far a stroke may run beside where the pointer went, in parts of its radius, and at least in the longer side.
const LOOSE: f64 = 0.03;
const FINE: f64 = 0.0003;
/// What the points are rounded to: a tenth of a pixel of a photo of 100 megapixels.
const DIGITS: f64 = 1e5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brush {
    /// 1 to 100, each step the same part larger than the one before.
    pub size: f64,
    /// 0 to 100 percent.
    pub softness: f64,
    pub erases: bool,
}

impl Default for Brush {
    fn default() -> Self {
        Self { size: 50.0, softness: 50.0, erases: false }
    }
}

impl Brush {
    /// Its radius in parts of the longer side of a photo, which is `long` pixels of the screen where it paints.
    #[must_use]
    pub fn radius_on(&self, long: f64) -> f64 {
        let [least, most] = BRUSH_SIZES;
        let pixels = RADII[0] * (RADII[1] / RADII[0]).powf(self.size.clamp(least, most) / most);
        (pixels / long).clamp(BRUSH_RADII[0], BRUSH_RADII[1])
    }

    /// The one that does to a shape of `mask` what this one is to do to what that stands for, which grows by what is taken
    /// from a shape that it is all around.
    #[must_use]
    pub fn on(self, mask: &Mask, shape: usize) -> Self {
        Self { erases: self.erases != is_around(mask, shape), ..self }
    }

    /// The stroke that goes where the pointer went, in no more than `most` points and with a radius from
    /// [`Self::radius_on`]; `None` without any.
    #[must_use]
    pub fn stroke_along(&self, path: &[[f64; 2]], radius: f64, most: usize) -> Option<BrushStroke> {
        let points = points_along(path, radius, most);
        if points.is_empty() {
            return None;
        }
        Some(BrushStroke { radius, softness: self.softness, erases: self.erases, points })
    }
}

/// The few points, no more than `most`, of a stroke with this radius that goes where the pointer went.
#[must_use]
pub fn points_along(path: &[[f64; 2]], radius: f64, most: usize) -> Vec<[f64; 2]> {
    if path.is_empty() || most == 0 {
        return Vec::new();
    }
    let path: Vec<_> = path.iter().copied().map(within_reach).collect();
    let mut loose = (radius * LOOSE).max(FINE);
    let mut points = simplified(&path, loose);
    while points.len() > most.max(2) {
        loose *= 1.5;
        points = simplified(&path, loose);
    }
    points.truncate(most);
    points.into_iter().map(|point| point.map(|side| (side * DIGITS).round() / DIGITS)).collect()
}

/// How many points a further stroke of a shape may have; one that is not there yet is a new one.
#[must_use]
pub fn room_in(masks: &[Mask], place: ShapePlace) -> usize {
    let shape = masks.get(place.mask).and_then(|mask| mask.shapes().nth(place.shape));
    if shape.is_some_and(|MaskShape { strokes, .. }| strokes.len() >= MAX_STROKES) {
        return 0;
    }
    let strokes = masks.iter().flat_map(Mask::shapes).flat_map(|shape| shape.strokes);
    let points: usize = strokes.map(|stroke| stroke.points.len()).sum();
    MAX_STROKE_POINTS.saturating_sub(points)
}

#[cfg(test)]
mod tests {
    use std::iter::repeat_n;

    use elea_protocol::{MASK_REACH, MaskPart};

    use super::*;

    const RADIUS: f64 = 0.02;

    fn dabs(count: usize) -> Mask {
        let dab = BrushStroke { radius: RADIUS, softness: 50.0, erases: false, points: vec![[0.5, 0.5]] };
        Mask { strokes: repeat_n(dab, count).collect(), ..Mask::default() }
    }

    fn at(mask: usize, shape: usize) -> ShapePlace {
        ShapePlace { mask, shape }
    }

    fn along(path: &[[f64; 2]], most: usize) -> Vec<[f64; 2]> {
        Brush::default().stroke_along(path, RADIUS, most).expect("a stroke").points
    }

    fn line() -> Vec<[f64; 2]> {
        (0..200).map(|index| [0.1 + f64::from(index) / 1000.0, 0.3]).collect()
    }

    #[test]
    fn a_brush_is_finer_on_the_photo_the_closer_that_is() {
        let brush = Brush::default();
        assert!((brush.radius_on(1000.0) - 0.02).abs() < 1e-9);
        assert!((brush.radius_on(4000.0) - 0.005).abs() < 1e-9);
        assert_eq!(Brush { size: 100.0, ..brush }.radius_on(100.0), BRUSH_RADII[1]);
        assert_eq!(Brush { size: 1.0, ..brush }.radius_on(100_000.0), BRUSH_RADII[0]);
    }

    #[test]
    fn in_an_inverted_mask_painting_takes_from_the_shape() {
        let [paints, erases] = [false, true].map(|erases| Brush { size: 30.0, erases, ..Brush::default() });
        let mut mask = dabs(1);
        assert_eq!((paints.on(&mask, 0), erases.on(&mask, 0)), (paints, erases));
        mask.inverted = true;
        assert_eq!((paints.on(&mask, 0), erases.on(&mask, 0)), (erases, paints));

        let further = |subtracts, inverted| MaskPart { subtracts, inverted, ..MaskPart::default() };
        mask.parts = vec![further(false, false), further(false, true), further(true, false), further(true, true)];
        // On one that takes away or that the mask is only within, painting adds to that shape.
        assert_eq!([1, 2, 3, 4, 5].map(|shape| paints.on(&mask, shape).erases), [false, true, false, false, false]);
    }

    #[test]
    fn a_line_is_its_two_ends() {
        let brush = Brush { softness: 20.0, erases: true, ..Brush::default() };
        let points = vec![[0.1, 0.3], [0.299, 0.3]];
        let expected = BrushStroke { radius: RADIUS, softness: 20.0, erases: true, points };
        assert_eq!(brush.stroke_along(&line(), RADIUS, 3000), Some(expected));
        assert_eq!((brush.stroke_along(&[], RADIUS, 3000), brush.stroke_along(&line(), RADIUS, 0)), (None, None));
    }

    #[test]
    fn a_stroke_ends_where_masks_do() {
        assert_eq!(along(&[[0.5, 0.5], [0.5, 1e4]], 3000), [[0.5, 0.5], [0.5, MASK_REACH]]);
    }

    #[test]
    fn a_stroke_keeps_its_corners_and_turns_back_where_the_pointer_did() {
        let path: Vec<_> = line().into_iter().chain([[0.299, 0.499]]).chain(line().into_iter().rev()).collect();
        assert_eq!(along(&path, 3000), [[0.1, 0.3], [0.299, 0.3], [0.299, 0.499], [0.299, 0.3], [0.1, 0.3]]);
    }

    #[test]
    fn a_stroke_runs_nowhere_far_beside_a_curve() {
        let at = |index: i32| {
            let (sin, cos) = (f64::from(index) / 499.0 * std::f64::consts::TAU).sin_cos();
            [0.5 + 0.2 * cos, 0.4 + 0.2 * sin]
        };
        let points = along(&(0..500).map(at).collect::<Vec<_>>(), 3000);
        assert!(points.len() < 80, "{}", points.len());
        for pair in points.windows(2) {
            let [x, y] = [0, 1].map(|axis| f64::midpoint(pair[0][axis], pair[1][axis]));
            let off = ((x - 0.5).hypot(y - 0.4) - 0.2).abs();
            assert!(off < LOOSE * RADIUS + 1e-4, "{off}");
        }
    }

    #[test]
    fn a_pointer_that_went_nowhere_leaves_one_point() {
        let still = [[0.123_456_789, 0.5], [0.1235, 0.5], [0.123_456_789, 0.5001]];
        assert_eq!(along(&still, 3000), [[0.12346, 0.5]]);
        assert_eq!(along(&still[..1], 3000), [[0.12346, 0.5]]);
    }

    #[test]
    fn a_stroke_has_no_more_points_than_there_is_room_for() {
        let wild: Vec<_> =
            (0..900).map(|index| [(f64::from(index) * 0.37).fract(), (f64::from(index) * 0.61).fract()]).collect();
        assert!(along(&wild, 3000).len() > 800);
        assert!(along(&wild, 50).len() <= 50);
        assert_eq!(along(&wild, 1).len(), 1);
    }

    #[test]
    fn the_room_for_strokes_is_what_all_masks_leave() {
        assert_eq!(room_in(&[], at(0, 0)), MAX_STROKE_POINTS);
        assert_eq!(room_in(&[dabs(3), dabs(2)], at(0, 0)), MAX_STROKE_POINTS - 5);
        let part = MaskPart { strokes: dabs(4).strokes, ..MaskPart::default() };
        assert_eq!(room_in(&[Mask { parts: vec![part], ..dabs(3) }, dabs(2)], at(1, 0)), MAX_STROKE_POINTS - 9);
        let full = [dabs(MAX_STROKES), dabs(1)];
        assert!(Mask::are_valid(&full));
        assert_eq!((room_in(&full, at(0, 0)), room_in(&full, at(2, 0))), (0, MAX_STROKE_POINTS - MAX_STROKES - 1));
        let winding = BrushStroke { points: vec![[0.5, 0.5]; MAX_STROKE_POINTS], ..dabs(1).strokes[0].clone() };
        assert_eq!(room_in(&[Mask { strokes: vec![winding], ..Mask::default() }], at(1, 0)), 0);
    }
}
