//! Finds what a camera made of its light by comparing that with the picture it showed.
//!
//! A matrix and one curve for all channels explain most of it. They are found together, by Gauss and Newton, on places
//! that neither filled the sensor nor came out white or black. A small table then learns what is left, smoothly, so that
//! colours the photo does not have stay as the matrix and the curve make them.

use super::{APART, FIRST, KNOTS, LAST, Rendering, SIDE, corners, curved, rim, squared};
use crate::color::oklab;
use crate::cube::cell;
use crate::exposure::usual;
use crate::fit::solve::linear;
use crate::space::{Matrix, Rgb, Space, apply, decode};

/// The part of what a channel holds and the encoded light up to which places count, and from which on.
const NOT_FULL: f64 = 0.93;
const NOT_WHITE: f64 = 0.985;
const NOT_BLACK: f64 = 0.012;
/// With fewer places than this nothing is learned, and more than this do not teach more about the matrix.
const FEWEST: usize = 2000;
const MOST: usize = 12_000;
/// What is this far off, encoded, counts half.
const OFF: f64 = 0.03;
/// How much all this counts beside the places, for each of them. The curve bends as a usual one, its knots stay where
/// that has them, and from the knot [`FULL`] on, where the sensor is full, they stay at white.
const STIFF: f64 = 5e-2;
const KNOT: f64 = 1e-4;
const WHITE: f64 = 1e-2;
const FULL: usize = 26;
/// The rim is as bright as the middle, the matrix as the maker measured it, and the table equal to its neighbours and 0.
const RIM: f64 = 1e-4;
const MATRIX: f64 = 1e-5;
const TABLE: f64 = 1e-4;
const TABLE_ZERO: f64 = 2e-6;
const FIXED: f64 = 1e4;
const ROUNDS: usize = 40;
/// The areas along the longer side and along half of it, and with how many places one counts.
const AREAS: usize = 50;
const HALF: f64 = 25.0;
const FEWEST_IN_AREA: u32 = 16;
/// The unknowns: two parts of each row of the matrix, the third makes it 1; the rim; the knots.
const ROW: usize = 2;
const RIMS: usize = 6;
const CURVE: usize = 8;
const UNKNOWNS: usize = CURVE + KNOTS;

/// One place of a photo.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    /// The light of the sensor there.
    pub light: Rgb,
    /// The encoded colour the camera showed there.
    pub shown: Rgb,
    /// How far right of the middle of the photo and below it; half the longer side is 1.
    pub place: [f64; 2],
}

/// How far a rendering is from the picture of the camera in the median, in hundredths of Oklab's lightness, of which an
/// eye sees one or two side by side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Miss {
    /// In single places, where noise and what the camera sharpened add to it.
    pub places: f64,
    /// In the mean of small areas. A camera that brightened some areas more than others leaves much of this.
    pub areas: f64,
}

#[derive(Debug, Clone)]
struct Guess {
    matrix: Matrix,
    rim: [f64; 2],
    curve: [f64; KNOTS],
}

impl Rendering {
    /// Learns what the camera did from places all over a photo, whose channels hold the light `full`, and tells how well.
    /// `camera` leads from its light to linear sRGB, `space` is that of the picture. `None` if the photo has too little
    /// to learn from.
    #[must_use]
    pub fn fitted(camera: Matrix, full: Rgb, samples: &[Sample], space: Space) -> Option<(Self, Miss)> {
        let camera = camera.map(|row| row.map(|value| value / row.iter().sum::<f64>()));
        let of = |wanted: &dyn Fn(&Sample) -> bool| -> Vec<Sample> {
            samples.iter().filter(|sample| wanted(sample)).copied().collect()
        };
        let (samples, white) = (of(&|sample| teaches(sample, full)), of(&is_white));
        if samples.len() < FEWEST {
            return None;
        }
        let few = |samples: &[Sample], most: usize| -> Vec<Sample> {
            samples.iter().step_by(samples.len().div_ceil(most).max(1)).copied().collect()
        };
        let (few, white) = (few(&samples, MOST), few(&white, MOST / 4));
        let guess = Guess::found(camera, &few, &white)?;
        let table = table(&guess, &samples)?;
        let rendering = Self { camera, matrix: guess.matrix, rim: guess.rim, curve: guess.curve, table };
        let miss = rendering.miss(&samples, space);
        Some((rendering, miss))
    }

    fn miss(&self, samples: &[Sample], space: Space) -> Miss {
        let to_working = space.to_working();
        let seen = |color: Rgb| oklab(apply(&to_working, color.map(decode)));
        let guess = Guess { matrix: self.matrix, rim: self.rim, curve: self.curve };
        let mut places = Vec::with_capacity(samples.len());
        let mut areas = vec![([0.0; 3], 0_u32); AREAS * AREAS];
        for sample in samples {
            let (here, there) = (seen(self.added(guess.at(sample))), seen(sample.shown));
            let off = [0, 1, 2].map(|channel| here[channel] - there[channel]);
            places.push(length(off));
            let [column, row] = sample.place.map(|place| cell((place + 1.0) * HALF, AREAS + 1).0);
            let (sum, count) = &mut areas[row * AREAS + column];
            sum.iter_mut().zip(off).for_each(|(sum, off)| *sum += off);
            *count += 1;
        }
        let areas = areas.into_iter().filter(|(_, count)| *count >= FEWEST_IN_AREA);
        let areas = areas.map(|(sum, count)| length(sum) / f64::from(count)).collect();
        Miss { places: 100.0 * median(places), areas: 100.0 * median(areas) }
    }
}

fn length(color: Rgb) -> f64 {
    color.iter().map(|part| part.powi(2)).sum::<f64>().sqrt()
}

/// 0 if there is none.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(0.0)
}

/// Whether the camera's curve leaves a mark on what it showed there.
fn teaches(sample: &Sample, full: Rgb) -> bool {
    sample.light.iter().zip(full).all(|(light, full)| (0.0..NOT_FULL * full).contains(light))
        && sample.shown.iter().all(|shown| (NOT_BLACK..NOT_WHITE).contains(shown))
}

fn is_white(sample: &Sample) -> bool {
    sample.shown.iter().all(|shown| *shown >= NOT_WHITE)
}

impl Guess {
    fn at(&self, sample: &Sample) -> Rgb {
        self.light(sample).map(|light| curved(&self.curve, light).clamp(0.0, 1.0))
    }

    /// The light the curve gets.
    fn light(&self, sample: &Sample) -> Rgb {
        let square = squared(sample.place);
        let rim = rim(self.rim, square);
        apply(&self.matrix, sample.light).map(|light| light * rim)
    }

    fn found(camera: Matrix, samples: &[Sample], white: &[Sample]) -> Option<Self> {
        let start = Self { matrix: camera, rim: [0.0; 2], curve: usual_curve(camera, samples)? };
        let mut now = start.clone();
        for _ in 0..ROUNDS {
            let step = now.step(&start, samples, white)?;
            let large = step.iter().any(|value| value.abs() > 1e-4);
            now.go(&step);
            if !large {
                break;
            }
        }
        Some(now)
    }

    fn go(&mut self, step: &[f64]) {
        for ((index, row), step) in self.matrix.iter_mut().enumerate().zip(step.chunks(ROW)) {
            for (other, step) in others(index).into_iter().zip(step) {
                row[other] += step;
                row[index] -= step;
            }
        }
        self.rim.iter_mut().zip(&step[RIMS..]).for_each(|(rim, step)| *rim += step);
        self.curve.iter_mut().zip(&step[CURVE..]).for_each(|(knot, step)| *knot += step);
        // Brighter light is never shown darker. From the middle, where there is always something to go by.
        for knot in KNOTS / 2..KNOTS {
            self.curve[knot] = self.curve[knot].max(self.curve[knot - 1]);
        }
        for knot in (0..KNOTS / 2).rev() {
            self.curve[knot] = self.curve[knot].min(self.curve[knot + 1]).max(0.0);
        }
    }

    /// The step of Gauss and Newton from here.
    fn step(&self, start: &Self, samples: &[Sample], white: &[Sample]) -> Option<Vec<f64>> {
        let mut matrix = vec![vec![0.0; UNKNOWNS]; UNKNOWNS];
        let mut target = vec![0.0; UNKNOWNS];
        for sample in samples.iter().chain(white) {
            let is_white = is_white(sample);
            let square = squared(sample.place);
            let rim = rim(self.rim, square);
            for (channel, light) in self.light(sample).into_iter().enumerate() {
                let (knot, part) = place(light);
                let rise = self.curve[knot + 1] - self.curve[knot];
                let off = self.curve[knot] + rise * part - sample.shown[channel];
                // White tells that light was at least so bright.
                if is_white && off > 0.0 {
                    continue;
                }
                let weight = 1.0 / (1.0 + (off / OFF).powi(2));
                let slope = if light > FIRST.exp2() { rise / (APART * light) / 2_f64.ln() } else { 0.0 };
                let along = |other: usize| slope * rim * (sample.light[other] - sample.light[channel]);
                let [one, two] = others(channel);
                let rims = slope * light * square;
                let slopes = [
                    (ROW * channel, along(one)),
                    (ROW * channel + 1, along(two)),
                    (RIMS, rims),
                    (RIMS + 1, rims * square),
                    (CURVE + knot, 1.0 - part),
                    (CURVE + knot + 1, part),
                ];
                for (row, a) in slopes {
                    target[row] -= weight * a * off;
                    for (column, b) in slopes {
                        matrix[row][column] += weight * a * b;
                    }
                }
            }
        }
        #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
        let places = samples.len() as f64;
        // The curve bends as a usual one does where the photo does not tell.
        for first in 0..KNOTS - 2 {
            let bend = |curve: &[f64; KNOTS]| curve[first] - 2.0 * curve[first + 1] + curve[first + 2];
            let off = bend(&self.curve) - bend(&start.curve);
            for (row, a) in [1.0, -2.0, 1.0].into_iter().enumerate() {
                target[CURVE + first + row] -= STIFF * places * a * off;
                for (column, b) in [1.0, -2.0, 1.0].into_iter().enumerate() {
                    matrix[CURVE + first + row][CURVE + first + column] += STIFF * places * a * b;
                }
            }
        }
        let mut hold = |index: usize, strength: f64, off: f64| {
            matrix[index][index] += strength * places;
            target[index] -= strength * places * off;
        };
        for row in 0..3 {
            for (index, other) in others(row).into_iter().enumerate() {
                hold(ROW * row + index, MATRIX, self.matrix[row][other] - start.matrix[row][other]);
            }
        }
        for (index, rim) in self.rim.into_iter().enumerate() {
            hold(RIMS + index, RIM, rim);
        }
        for knot in 0..KNOTS {
            hold(CURVE + knot, KNOT, self.curve[knot] - start.curve[knot]);
            if knot >= FULL && self.curve[knot] < 1.0 {
                hold(CURVE + knot, WHITE, self.curve[knot] - 1.0);
            }
        }
        let step = linear(matrix, target);
        step.iter().all(|value| value.is_finite()).then_some(step)
    }
}

/// The usual curve, as bright as the photo in the middle.
fn usual_curve(camera: Matrix, samples: &[Sample]) -> Option<[f64; KNOTS]> {
    let light = median(samples.iter().map(|sample| apply(&camera, sample.light)[1]).collect());
    let shown = median(samples.iter().map(|sample| sample.shown[1]).collect());
    if light <= 0.0 {
        return None;
    }
    let mut knot = FIRST - light.log2() - APART;
    let logarithms = std::iter::repeat_with(|| {
        knot += APART;
        knot
    });
    usual(shown, logarithms.take(KNOTS)).try_into().ok()
}

fn others(channel: usize) -> [usize; 2] {
    match channel {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

fn place(light: f64) -> (usize, f64) {
    cell(((light.max(FIRST.exp2()).log2() - FIRST) / APART).min(LAST), KNOTS)
}

/// What the rest of a guess is at the colours it makes, each sample drawn to its neighbours where there is little to go by.
fn table(guess: &Guess, samples: &[Sample]) -> Option<Vec<Rgb>> {
    let size = SIDE.pow(3);
    let mut matrix = vec![vec![0.0; size]; size];
    let mut targets = [0, 1, 2].map(|_| vec![0.0; size]);
    for sample in samples {
        let color = guess.at(sample);
        let corners = corners(color);
        for (row, a) in corners {
            for (target, (shown, color)) in targets.iter_mut().zip(sample.shown.iter().zip(color)) {
                target[row] += a * (shown - color);
            }
            for (column, b) in corners {
                matrix[row][column] += a * b;
            }
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "no more than there are pixels in a small picture")]
    let places = samples.len() as f64;
    for index in 0..size {
        // Black and white are what they are.
        matrix[index][index] += if index == 0 || index == size - 1 { FIXED * places } else { TABLE_ZERO * places };
        for step in [1, SIDE, SIDE * SIDE] {
            if index / step % SIDE + 1 < SIDE {
                let next = index + step;
                matrix[index][index] += TABLE * places;
                matrix[next][next] += TABLE * places;
                matrix[index][next] -= TABLE * places;
                matrix[next][index] -= TABLE * places;
            }
        }
    }
    let [red, green, blue] = targets.map(|target| linear(matrix.clone(), target));
    let table: Vec<Rgb> =
        red.iter().zip(green.iter().zip(&blue)).map(|(red, (green, blue))| [*red, *green, *blue]).collect();
    table.iter().flatten().all(|value| value.is_finite()).then_some(table)
}
