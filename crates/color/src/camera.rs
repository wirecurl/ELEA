//! The light of a developed RAW as the camera shows it in the small picture it keeps in the file.
//!
//! How bright how much of the photo is tells the curve between the two: the darkest hundredth of the one is the darkest
//! hundredth of the other. Nothing has to lie at the same place, so what the camera corrects of the lens does no harm.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in tables and in small maps, none of them negative"
)]

use crate::grid::{Means, cells_of, dot, light_of_8, light_of_16, lights, luminance_of, sides};
use crate::roots::Roots;
use crate::space::{Space, decode, encode};

/// The longer side of the map of a picture.
const SIDE: usize = 900;
/// A row or column that is darker everywhere, in linear light, is a bar.
const BAR: f32 = 0.003;
/// How much of each side does not count, since the camera may cut off a little more than the RAW is developed to.
const EDGE: f64 = 0.04;
/// Into how many parts of equal size both pictures are sorted by their light.
const PARTS: usize = 2000;
/// Brightness from where the camera may have cut off light, which says nothing of the curve.
const CUT: f64 = 0.975;
/// Fewer points make no curve.
const FEWEST: usize = 16;
/// A picture whose channels are closer together everywhere but in a few places has no colour.
const GREY: f64 = 0.02;
const COLORED: usize = 50;
/// How far the points are smoothed and how close together they are then, in stops.
const SMOOTH: f64 = 0.2;
const STEP: f64 = 0.125;

/// What cameras make of light, as brightness: the median of six, each over the light that is white in its picture.
const USUAL: [(f64, f64); 22] = [
    (0.0, 0.0),
    (0.0032, 0.02),
    (0.0076, 0.05),
    (0.0150, 0.10),
    (0.0219, 0.15),
    (0.0280, 0.20),
    (0.0366, 0.25),
    (0.0475, 0.30),
    (0.0603, 0.35),
    (0.0740, 0.40),
    (0.0884, 0.45),
    (0.1032, 0.50),
    (0.1199, 0.55),
    (0.1416, 0.60),
    (0.1704, 0.65),
    (0.2056, 0.70),
    (0.2473, 0.75),
    (0.3039, 0.80),
    (0.3721, 0.85),
    (0.4589, 0.90),
    (0.6161, 0.95),
    (1.0, 1.0),
];

/// The light of a picture in small squares.
#[derive(Debug, Clone, PartialEq)]
pub struct Tones {
    width: usize,
    height: usize,
    luminance: [f32; 3],
    cells: Vec<[f32; 3]>,
}

/// Collects the pixels of a picture, row by row in pieces of any length, for its [`Tones`].
#[derive(Debug)]
pub struct ToneSurvey {
    luminance: [f32; 3],
    means: Means<3>,
}

impl ToneSurvey {
    /// For a picture of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32), space: Space) -> Self {
        let full = sides(full);
        Self { luminance: luminance_of(space), means: Means::new(full, cells_of(full, SIDE)) }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        light_of_8(pixels).for_each(|light| self.means.add(light));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        light_of_16(pixels).for_each(|light| self.means.add(light));
    }

    /// Once all pixels were added.
    #[must_use]
    pub fn tones(self) -> Tones {
        let (width, height) = self.means.size();
        Tones { width, height, luminance: self.luminance, cells: self.means.done() }
    }
}

impl Tones {
    /// How much of each side is a bar, across and down: cameras lay them around a picture of another shape. They are as
    /// wide on both ends, or it is something dark in the photo.
    fn bars(&self) -> (f64, f64) {
        let dark = |cell: &[f32; 3]| cell.iter().all(|channel| *channel < BAR);
        let column = |at: usize| self.cells.iter().skip(at).step_by(self.width).all(dark);
        let row = |at: usize| self.cells[at * self.width..][..self.width].iter().all(dark);
        (bar(self.width, column), bar(self.height, row))
    }

    /// The light at the borders of [`PARTS`] parts of equal size of an area, which begins and ends at parts of the sides.
    fn sorted(&self, (left, right): (f64, f64), (top, bottom): (f64, f64)) -> Vec<f64> {
        let cells = |(from, to): (f64, f64), side: usize| {
            let from = ((from * side as f64) as usize).min(side - 1);
            from..((to * side as f64).ceil() as usize).clamp(from + 1, side)
        };
        let columns = cells((left, right), self.width);
        let rows = cells((top, bottom), self.height);
        let mut light: Vec<f32> = rows
            .flat_map(|row| &self.cells[row * self.width..][columns.clone()])
            .map(|cell| dot(self.luminance, *cell))
            .collect();
        light.sort_unstable_by(f32::total_cmp);
        (0..=PARTS).map(|part| light[part * (light.len() - 1) / PARTS].into()).collect()
    }

    fn is_grey(&self) -> bool {
        let colored = self.cells.iter().filter(|cell| {
            let shown = cell.map(|channel| encode(channel.into()));
            shown.into_iter().fold(0.0, f64::max) - shown.into_iter().fold(1.0, f64::min) >= GREY
        });
        colored.count() * COLORED <= self.cells.len()
    }
}

/// How much of a side with `length` cells is dark on both ends.
fn bar(length: usize, dark: impl Fn(usize) -> bool) -> f64 {
    let half = length / 2;
    let from = (0..half).take_while(|at| dark(*at)).count();
    let to = (0..half).take_while(|at| dark(length - 1 - at)).count();
    let both = from.min(to);
    // One more, as the bar may end within it.
    if both == 0 || both == half { 0.0 } else { (both + 1) as f64 / length as f64 }
}

/// What the camera makes of the light of a photo, for a RAW that is developed to sRGB.
#[derive(Debug, Clone)]
pub struct CameraCurve {
    /// Of a channel by its number.
    light: Vec<f32>,
    /// What the curve makes of it.
    bent: Vec<f32>,
    encoded: Roots,
}

impl CameraCurve {
    /// For a RAW by the picture the camera made of it. The same two always give the same curve.
    ///
    /// Where that picture tells too little, as it has hardly any tones or is black and white, whose contrast is made for
    /// having no colours, the curve is the usual one of a camera, as bright as the picture.
    #[must_use]
    pub fn new(raw: &Tones, camera: &Tones) -> Self {
        Self::through(&points(raw, camera))
    }

    /// For a RAW without such a picture: `gain` times as much light, up to white.
    #[must_use]
    pub fn brighter(gain: f64) -> Self {
        Self::of(|light| (light * gain).min(1.0))
    }

    fn through(points: &[(f64, f64)]) -> Self {
        Self::of(|light| decode(height(points, light).clamp(0.0, 1.0)))
    }

    fn of(bent: impl Fn(f64) -> f64) -> Self {
        let light = lights(u16::MAX);
        Self {
            bent: light.iter().map(|light| bent((*light).into()) as f32).collect(),
            light,
            encoded: Roots::encoding(),
        }
    }

    /// Lays the curve on pixels of 16 bits per channel in the byte order of this machine, red, green and blue in turn.
    ///
    /// The most and the least of a colour follow the curve, which makes it as strong as the camera shows it, and what is
    /// between keeps its place, or the hue would turn: the blue of a sky to violet.
    pub fn apply_16(&self, pixels: &mut [u8]) {
        for pixel in pixels.as_chunks_mut::<6>().0 {
            let [r0, r1, g0, g1, b0, b1] = *pixel;
            let numbers = [[r0, r1], [g0, g1], [b0, b1]].map(|bytes| usize::from(u16::from_ne_bytes(bytes)));
            let least = numbers.into_iter().fold(usize::MAX, usize::min);
            let most = numbers.into_iter().fold(0, usize::max);
            let (dark, bright) = (self.light[least], self.light[most]);
            let (low, high) = (self.bent[least], self.bent[most]);
            let [red, green, blue] = numbers.map(|number| {
                let part = if most > least { (self.light[number] - dark) / (bright - dark) } else { 1.0 };
                ((self.encoded.at(low + part * (high - low)) + 0.5) as u16).to_ne_bytes()
            });
            *pixel = [red[0], red[1], green[0], green[1], blue[0], blue[1]];
        }
    }
}

/// The brightness for linear light on straight lines between points.
fn height(points: &[(f64, f64)], light: f64) -> f64 {
    let next = points.partition_point(|point| point.0 <= light);
    let (Some(low), Some(high)) = (next.checked_sub(1), points.get(next)) else {
        return points[next.min(points.len() - 1)].1;
    };
    let low = points[low];
    low.1 + (high.1 - low.1) * (light - low.0) / (high.0 - low.0)
}

/// Brightness in the picture of the camera by linear light of the RAW.
fn points(raw: &Tones, camera: &Tones) -> Vec<(f64, f64)> {
    let bars = camera.bars();
    let across = camera.width as f64 * (1.0 - 2.0 * bars.0);
    let down = camera.height as f64 * (1.0 - 2.0 * bars.1);
    let (width, height) = (raw.width as f64, raw.height as f64);
    // One may be stored upright and the other not. How bright how much is does not change by that.
    let turned = (across - down) * (width - height) < 0.0;
    let shape = if turned { down / across } else { across / down };
    let cut = if shape < width / height {
        ((1.0 - shape * height / width) / 2.0, 0.0)
    } else {
        (0.0, (1.0 - width / shape / height) / 2.0)
    };
    let inner = |cut: f64| {
        let cut = cut + EDGE * (1.0 - 2.0 * cut);
        (cut, 1.0 - cut)
    };
    let light = raw.sorted(inner(cut.0), inner(cut.1));
    let shown: Vec<f64> = camera.sorted(inner(bars.0), inner(bars.1)).into_iter().map(encode).collect();

    let mut points = vec![(0.0, 0.0)];
    for (light, shown) in light.iter().zip(&shown) {
        let last = points[points.len() - 1];
        if *light > last.0 * 1.02 + 1e-5 && (last.1..CUT).contains(shown) {
            points.push((*light, *shown));
        }
    }
    if points.len() <= FEWEST || camera.is_grey() {
        return usual(light[PARTS / 2], shown[PARTS / 2]);
    }
    let has_white = shown[PARTS / 1000 * 999] >= CUT;
    continued(smoothed(&points), has_white)
}

/// The usual curve with as much light as makes the tone in the middle as bright as it is `shown`.
fn usual(light: f64, shown: f64) -> Vec<(f64, f64)> {
    let turned = USUAL.map(|(light, shown)| (shown, light));
    let gain = (height(&turned, shown.clamp(0.02, 0.95)) / light.max(1e-6)).clamp(0.25, 4.0);
    USUAL.map(|(light, shown)| (light / gain, shown)).to_vec()
}

/// In even steps, without the unevenness of single points, which smooth skies would show as edges.
fn smoothed(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    const AROUND: i32 = 12;
    let (first, last) = (points[1].0.log2(), points[points.len() - 1].0.log2());
    let steps = ((last - first) / STEP).ceil() as usize;
    let mut result = vec![(0.0, 0.0)];
    let mut risen = 0.0_f64;
    for step in 0..=steps {
        let place = first + (last - first) * step as f64 / steps as f64;
        // As far on both sides, or the ends would be bent.
        let reach = (place - first).min(last - place).clamp(0.0, 3.0 * SMOOTH);
        let (sum, weights) = (-AROUND..=AROUND).fold((0.0, 0.0), |(sum, weights), at| {
            let off = f64::from(at) / f64::from(AROUND) * reach;
            let weight = (-0.5 * (off / SMOOTH).powi(2)).exp();
            (sum + weight * height(points, (place + off).exp2()), weights + weight)
        });
        risen = risen.max(sum / weights);
        result.push((place.exp2(), risen));
    }
    result
}

/// Up to white as the curve was going, over the logarithm of light. What the sensor could not hold any more is white if
/// the picture of the camera has any.
fn continued(mut points: Vec<(f64, f64)>, has_white: bool) -> Vec<(f64, f64)> {
    const MORE: i32 = 16;
    let end = points[points.len() - 1];
    let before = points[1..].iter().rfind(|point| point.0 < end.0 * 0.6).copied().unwrap_or(points[1]);
    let slope = ((end.1 - before.1) / (end.0 / before.0).ln()).max(0.05);
    let white = end.0 * ((1.0 - end.1) / slope).exp();
    let white = if has_white { white.min(1.0) } else { white }.max(end.0 * 1.001);
    points.extend((1..=MORE).map(|step| {
        let part = f64::from(step) / f64::from(MORE);
        (end.0 * (white / end.0).powf(part), end.1 + (1.0 - end.1) * part)
    }));
    points
}
