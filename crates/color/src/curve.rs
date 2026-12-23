//! The light of a photo as one curve over encoded values.

use elea_protocol::{Adjustments, CURVE_END, CurvePoint, MAX_AMOUNT};

use crate::space::{decode, encode};

/// Where the light starts to be rolled off when some of it would rise above white.
const SHOULDER: f64 = 0.5;

/// How much a slider at its end does. Beyond these the curves would no longer rise everywhere.
const CONTRAST: f64 = 1.6;
const RECOVER: f64 = 1.13;
const DEEPEN: f64 = 0.9;
const WHITES: f64 = 0.15;
const BLACKS: f64 = 0.12;

/// A curve through points: a natural cubic spline, level before the first point and after the last.
#[derive(Debug, Clone)]
pub struct Spline {
    points: Vec<CurvePoint>,
    /// The second derivative at each point.
    bend: Vec<f64>,
}

impl Spline {
    /// `None` when there are no points.
    #[must_use]
    pub fn through(points: &[CurvePoint]) -> Option<Self> {
        if points.len() < 2 {
            return None;
        }
        let points: Vec<_> =
            points.iter().map(|point| CurvePoint::new(point.x / CURVE_END, point.y / CURVE_END)).collect();
        // The tridiagonal system of a natural spline, solved forwards and back.
        let mut bend = vec![0.0; points.len()];
        let mut carry = vec![0.0; points.len()];
        for index in 1..points.len() - 1 {
            let [before, here, after] = [points[index - 1], points[index], points[index + 1]];
            let share = (here.x - before.x) / (after.x - before.x);
            let pivot = share * bend[index - 1] + 2.0;
            bend[index] = (share - 1.0) / pivot;
            let turn = (after.y - here.y) / (after.x - here.x) - (here.y - before.y) / (here.x - before.x);
            carry[index] = (6.0 * turn / (after.x - before.x) - share * carry[index - 1]) / pivot;
        }
        for index in (1..points.len() - 1).rev() {
            bend[index] = bend[index] * bend[index + 1] + carry[index];
        }
        bend[0] = 0.0;
        Some(Self { points, bend })
    }

    /// The height at `x`, both 0 to 1.
    #[must_use]
    pub fn at(&self, x: f64) -> f64 {
        let next = self.points.partition_point(|point| point.x <= x);
        let (Some(low), Some(high)) = (next.checked_sub(1), self.points.get(next)) else {
            return self.points[next.min(self.points.len() - 1)].y;
        };
        let start = self.points[low];
        let width = high.x - start.x;
        let (a, b) = ((high.x - x) / width, (x - start.x) / width);
        let bent = (a * a * a - a) * self.bend[low] + (b * b * b - b) * self.bend[next];
        (a * start.y + b * high.y + bent * width * width / 6.0).clamp(0.0, 1.0)
    }
}

/// What light, 0 to the brightest there can be, becomes.
#[derive(Debug, Clone)]
pub struct Light {
    /// The brightest light a white pixel of the photo has after exposure and white balance.
    white: f64,
    contrast: f64,
    highlights: f64,
    shadows: f64,
    whites: f64,
    blacks: f64,
    curve: Option<Spline>,
}

impl Light {
    /// `None` when it changes nothing.
    pub fn new(adjustments: &Adjustments, white: f64) -> Option<Self> {
        let part = |amount: f64| amount / MAX_AMOUNT;
        let light = Self {
            white,
            contrast: part(adjustments.contrast),
            highlights: part(adjustments.highlights),
            shadows: part(adjustments.shadows),
            whites: part(adjustments.whites),
            blacks: part(adjustments.blacks),
            curve: Spline::through(&adjustments.curves.master),
        };
        let sliders = [light.contrast, light.highlights, light.shadows, light.whites, light.blacks];
        let changes = light.curve.is_some() || white > 1.0 || sliders.into_iter().any(|amount| amount != 0.0);
        changes.then_some(light)
    }

    /// In linear light, as its result.
    pub fn at(&self, light: f64) -> f64 {
        let mut x = encode(self.rolled_off(light));
        x = x + self.whites * WHITES * x * x + self.blacks * BLACKS * (1.0 - x).powi(3);
        x = x.clamp(0.0, 1.0);
        let shadows = self.shadows * if self.shadows > 0.0 { RECOVER } else { DEEPEN };
        let highlights = self.highlights * if self.highlights < 0.0 { RECOVER } else { DEEPEN };
        x = x + shadows * x * (1.0 - x).powi(3) + highlights * x.powi(3) * (1.0 - x);
        x += self.contrast * CONTRAST * x * (1.0 - x) * (x - 0.5);
        decode(self.curve.as_ref().map_or(x, |curve| curve.at(x)))
    }

    /// Unchanged up to the shoulder, then ever flatter up to 1 for the brightest light.
    fn rolled_off(&self, light: f64) -> f64 {
        if self.white <= 1.0 || light <= SHOULDER {
            return light.min(1.0);
        }
        let room = 1.0 - SHOULDER;
        let (above, most) = ((light - SHOULDER) / room, (self.white - SHOULDER) / room);
        (SHOULDER + room * above / (1.0 + above * (1.0 - 1.0 / most))).min(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spline(points: &[(f64, f64)]) -> Spline {
        let points: Vec<_> = points.iter().map(|(x, y)| CurvePoint::new(*x, *y)).collect();
        Spline::through(&points).expect("enough points")
    }

    #[test]
    fn a_spline_goes_through_its_points_and_is_level_outside() {
        let points = [(20.0, 40.0), (64.0, 50.0), (128.0, 140.0), (200.0, 210.0)];
        let spline = spline(&points);
        for (x, y) in points {
            assert!((spline.at(x / 255.0) - y / 255.0).abs() < 1e-12);
        }
        assert!((spline.at(0.0) - 40.0 / 255.0).abs() < 1e-12);
        assert!((spline.at(1.0) - 210.0 / 255.0).abs() < 1e-12);
        assert!(Spline::through(&[]).is_none());
    }

    #[test]
    fn a_spline_through_a_line_is_that_line() {
        let spline = spline(&[(0.0, 0.0), (30.0, 30.0), (200.0, 200.0), (255.0, 255.0)]);
        for step in 0..=100 {
            let x = f64::from(step) / 100.0;
            assert!((spline.at(x) - x).abs() < 1e-12);
        }
    }

    #[test]
    fn a_spline_that_swings_out_is_held_between_black_and_white() {
        let spline = spline(&[(0.0, 0.0), (10.0, 0.0), (20.0, 255.0), (255.0, 255.0)]);
        assert!((0..=1000).all(|step| (0.0..=1.0).contains(&spline.at(f64::from(step) / 1000.0))));
    }

    /// Every slider at its ends, alone and together: brighter light never becomes darker than less light.
    #[test]
    fn light_keeps_its_order() {
        let ends = [-100.0, 0.0, 100.0];
        for number in 0..3_usize.pow(5) {
            let pick = |place: u32| ends[number / 3_usize.pow(place) % 3];
            let adjustments = Adjustments {
                contrast: pick(0),
                highlights: pick(1),
                shadows: pick(2),
                whites: pick(3),
                blacks: pick(4),
                ..Adjustments::default()
            };
            for white in [0.5, 1.0, 8.0] {
                let Some(light) = Light::new(&adjustments, white) else { continue };
                let mut last = 0.0;
                for step in 0..=500 {
                    let value = light.at(white * decode(f64::from(step) / 500.0));
                    assert!((0.0..=1.0).contains(&value) && value >= last - 1e-12, "{adjustments:?} {step}");
                    last = value;
                }
            }
        }
    }

    #[test]
    fn rolled_off_light_is_unchanged_below_the_shoulder_and_ends_at_white() {
        let light = Light::new(&Adjustments::default(), 4.0).expect("a change");
        assert!((light.at(0.36) - 0.36).abs() < 1e-6);
        assert!((light.at(4.0) - 1.0).abs() < 1e-12);
        assert!(light.at(2.0) < 1.0);
        assert!(Light::new(&Adjustments::default(), 1.0).is_none());
    }
}
