//! Taking noise away.

use crate::blocks::{Blocks, Measure, SIDE};
use crate::light;
use crate::planes::Plane;

/// How far what a pixel becomes goes by those around it, in pixels of the photo: for the light two rounds of blocks in
/// the photo and before these two in its half, for the colour, which is a half already, one in it and one in its half.
pub const AROUND_LIGHT: usize = 48;
pub const AROUND_COLOR: usize = 52;

/// Coarse noise is this many times as strong as that of a sensor alone would be: cameras spread it.
const COARSER: f32 = 1.2;
/// What is left of coarse noise in the photo once it was taken out of its half.
const LEFT: f32 = 0.5;
/// How high the frequencies are that the half has as well, as a part of the highest across.
const COARSE: f32 = 0.35;
/// How noise grows towards the dark, as a power of the brightness, and below which one no more.
const DARKER: f32 = -0.4;
const DARKEST: f32 = 40.0;
const MIDDLE: f32 = 128.0;
/// Noise below this is not to be seen in any photo.
const NONE: f32 = 0.05;
/// What the half size leaves of the finest noise in colour, as a part of that of a pixel.
const FINEST: f32 = 1.33;

/// How much noise there is, in steps of 255, and how it is told from the photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Noise {
    sigma: f32,
    /// How many times the noise something is that surely belongs to the photo.
    threshold: f32,
    /// How far blocks are apart in a first round and, if there is one, in a second that goes by what the first left.
    steps: (usize, Option<usize>),
}

impl Noise {
    pub fn of_light(sigma: f32) -> Option<Self> {
        Self::new(sigma, 3.2, (4, Some(2)))
    }

    pub fn of_color(sigma: f32) -> Option<Self> {
        Self::new(sigma, 2.7, (4, None))
    }

    fn new(sigma: f32, threshold: f32, steps: (usize, Option<usize>)) -> Option<Self> {
        (sigma >= NONE).then_some(Self { sigma, threshold, steps })
    }
}

/// How many times the noise what the first round left has to be to stay, in the second round.
const SECOND: f32 = 0.8;

/// Planes with less noise, which share what is told of a place. `light` is how bright the photo is, as large as they are.
pub fn clean<const COUNT: usize>(mut planes: [Plane; COUNT], light: &Plane, noise: &Noise) -> [Plane; COUNT] {
    let half_light = light.halved();
    let half = planes.each_ref().map(Plane::halved);
    let coarse = cleaned(&half, &half_light, noise, |_| 0.5 * COARSER);
    for ((plane, mut coarse), half) in planes.iter_mut().zip(coarse).zip(&half) {
        coarse.subtract(half);
        plane.add_doubled(&coarse);
    }
    cleaned(&planes, light, noise, |frequency| {
        if frequency < COARSE { LEFT } else { 1.0 + (COARSER - 1.0) * (1.0 - frequency).max(0.0) }
    })
}

/// The planes without noise as fine as they are. `part` says how strong it is in a frequency, of which 1 is nearly the
/// highest across.
fn cleaned<const COUNT: usize>(
    planes: &[Plane; COUNT],
    light: &Plane,
    noise: &Noise,
    part: impl Fn(f32) -> f32,
) -> [Plane; COUNT] {
    let power = std::array::from_fn(|down| {
        std::array::from_fn(|across| {
            let frequency = ((down * down + across * across) as f32).sqrt() / SIDE as f32;
            (noise.sigma * part(frequency)).powi(2)
        })
    });
    let stronger = std::array::from_fn(|light| ((light as f32).max(DARKEST) / MIDDLE).powf(DARKER));
    let light = framed(light);
    let framed = planes.each_ref().map(framed);
    let blocks = |step| Blocks { step, noise: &power, stronger: &stronger, light: &light };
    let first = blocks(noise.steps.0).clean(&framed, &Measure::Threshold(noise.threshold.powi(2)));
    let last = match noise.steps.1 {
        Some(step) => blocks(step).clean(&framed, &Measure::Cleaned(&first, SECOND)),
        None => first,
    };
    let mut place = planes.each_ref().map(|plane| Plane::empty(plane.width, plane.height));
    for (plane, last) in place.iter_mut().zip(&last) {
        for row in 0..plane.height {
            let width = plane.width;
            plane.row_mut(row).copy_from_slice(&last.row(row + SIDE)[SIDE..][..width]);
        }
    }
    place
}

/// The plane with [`SIDE`] more numbers on each side, which go on as at its edges, and as wide as blocks fill.
fn framed(plane: &Plane) -> Plane {
    let width = (plane.width + 2 * SIDE).next_multiple_of(SIDE);
    let mut framed = Plane::empty(width, plane.height + 2 * SIDE);
    for row in 0..framed.height {
        let source = plane.row(row.saturating_sub(SIDE).min(plane.height - 1));
        let line = framed.row_mut(row);
        line[SIDE..SIDE + plane.width].copy_from_slice(source);
        line[..SIDE].fill(source[0]);
        line[SIDE + plane.width..].fill(source[plane.width - 1]);
    }
    framed
}

/// How often a row or column counts in its half: the last one twice if it is alone.
fn times(place: usize, side: usize) -> f32 {
    if place + 1 == side && !side.is_multiple_of(2) { 2.0 } else { 1.0 }
}

/// How red and blue differ from the light before and after noise was taken out of them, at half the size.
pub struct ColorChange {
    before: [Plane; 2],
    after: [Plane; 2],
    /// How much stays of what is finer than that.
    fine: Plane,
}

impl ColorChange {
    pub fn new(pixels: &[[f32; 3]], light_of: &Plane, noise: &Noise) -> Self {
        let (width, height) = (light_of.width, light_of.height);
        let off = |channel: usize| {
            let values = pixels.iter().map(|pixel| pixel[channel] - light(pixel)).collect();
            Plane::new(width, height, values)
        };
        let whole = [off(0), off(2)];
        let before = whole.each_ref().map(Plane::halved);
        // How far the four pixels are from their mean, which tells noise from the lines of a pattern.
        let mut fine = Plane::empty(before[0].width, before[0].height);
        for (whole, before) in whole.iter().zip(&before) {
            for (row, line) in whole.rows().enumerate() {
                let means = before.row(row / 2);
                let sums = fine.row_mut(row / 2);
                let lines = times(row, height);
                for (column, value) in line.iter().enumerate() {
                    let of_eight = lines * times(column, width);
                    sums[column / 2] += (value - means[column / 2]).powi(2) * of_eight / 8.0;
                }
            }
        }
        let mut fine = fine.averaged::<1>();
        let least = (noise.sigma * FINEST).powi(2);
        for power in fine.values_mut() {
            let part = least / (*power + 1e-6);
            *power = (1.0 - part * part).max(0.0);
        }
        let after = clean(before.clone(), &light_of.halved(), noise);
        Self { before, after, fine }
    }

    /// By how much red and blue differ more from the light after than before, for a pixel where that was `off`.
    pub fn at(&self, column: usize, row: usize, off: [f32; 2]) -> [f32; 2] {
        let fine = self.fine.row(row / 2)[column / 2];
        std::array::from_fn(|channel| {
            let [before, after] = [&self.before, &self.after].map(|planes| planes[channel].at_double(column, row));
            after + fine * (off[channel] - before) - off[channel]
        })
    }
}
