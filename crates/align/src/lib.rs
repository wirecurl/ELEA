//! How the picture a photo shows lies on its sensor data, found by comparing the two.
//!
//! The camera straightens what the lens bends, cuts off the rim and writes none of it down in a way that holds for all
//! makes. So the pictures themselves are asked: blocks of one are looked for in the other, and the few numbers of a
//! radial distortion that explain best where they were found are the answer. When they explain it badly, the two do
//! not belong together, or there is nothing in the photo to go by.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in a picture, far below where a float gets inexact"
)]

use std::f64::consts::PI;
use std::num::NonZeroUsize;

use serde::{Deserialize, Serialize};

/// The longer side of the pictures to compare, or less where there is less.
pub const EDGE: u32 = 1600;
/// The side of the smallest block.
const SMALLEST: usize = 128;
/// For a first look over a wide range.
const COARSE_EDGE: usize = 400;
/// How strongly a block has to stick out where it is found, in standard deviations of everywhere else.
const LEAST_PEAK: f32 = 9.0;
const FEWEST_BLOCKS: usize = 40;
/// How far the blocks may lie from where the numbers put them in the median, in pixels of `EDGE`.
const MOST_LEFT: f64 = 0.6;
/// How uncertain the numbers may be anywhere in the photo, in the same pixels.
const MOST_DOUBT: f64 = 0.5;

/// Brightness, each value the share of the pixels that are darker. Two pictures of one scene agree in it whatever the
/// curve and the exposure of each.
#[derive(Debug, Clone)]
pub struct Ranks {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

/// Where the points of the shown picture lie on the sensor data. In both the middle is 0 and half the longer side is 1,
/// and a point `p` is found at `p * (radial[0] + radial[1] * r² + radial[2] * r⁴) + shift`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Warp {
    pub radial: [f64; 3],
    pub shift: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
struct Match {
    /// The middle of the block in the shown picture.
    shown: [f64; 2],
    /// Where the same is on the sensor data.
    sensor: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
struct Fit {
    warp: Warp,
    blocks: usize,
    left: f64,
    doubt: f64,
}

impl Ranks {
    /// Of the brightness of a picture `width` pixels wide. What does not fill a row is left out.
    #[must_use]
    pub fn of(width: usize, brightness: &[u16]) -> Self {
        let height = brightness.len().checked_div(width).unwrap_or_default();
        let brightness = &brightness[..width * height];
        let mut darker = vec![0_u32; usize::from(u16::MAX) + 1];
        for &value in brightness {
            darker[usize::from(value)] += 1;
        }
        let mut below = 0;
        for count in &mut darker {
            below += std::mem::replace(count, below);
        }
        let rank = |&value: &u16| darker[usize::from(value)] as f32 / brightness.len() as f32;
        Self { width, height, values: brightness.iter().map(rank).collect() }
    }

    fn half_edge(&self) -> f64 {
        self.width.max(self.height) as f64 / 2.0
    }

    fn middle(&self) -> [f64; 2] {
        [(self.width as f64 - 1.0) / 2.0, (self.height as f64 - 1.0) / 2.0]
    }

    fn to_plane(&self, pixel: [f64; 2]) -> [f64; 2] {
        let middle = self.middle();
        [0, 1].map(|axis| (pixel[axis] - middle[axis]) / self.half_edge())
    }

    fn to_pixel(&self, point: [f64; 2]) -> [f64; 2] {
        let middle = self.middle();
        [0, 1].map(|axis| point[axis] * self.half_edge() + middle[axis])
    }

    /// Between pixels, and at the rim beyond it.
    fn at(&self, [x, y]: [f64; 2]) -> f32 {
        let (left, top) =
            (x.floor().clamp(0.0, self.width as f64 - 2.0), y.floor().clamp(0.0, self.height as f64 - 2.0));
        let (right_share, low_share) = ((x - left).clamp(0.0, 1.0) as f32, (y - top).clamp(0.0, 1.0) as f32);
        let start = top as usize * self.width + left as usize;
        let row = |start: usize| self.values[start] * (1.0 - right_share) + self.values[start + 1] * right_share;
        row(start) * (1.0 - low_share) + row(start + self.width) * low_share
    }

    fn reaches(&self, [x, y]: [f64; 2], beyond: f64) -> bool {
        x > -beyond && y > -beyond && x < self.width as f64 + beyond && y < self.height as f64 + beyond
    }

    fn shrunk(&self, by: usize) -> Self {
        let (width, height) = (self.width / by, self.height / by);
        let values = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| {
                let rows = self.values.chunks(self.width).skip(y * by).take(by);
                rows.flat_map(|row| &row[x * by..(x + 1) * by]).sum::<f32>() / (by * by) as f32
            })
            .collect();
        Self { width, height, values }
    }
}

impl Warp {
    #[must_use]
    pub fn at(self, [x, y]: [f64; 2]) -> [f64; 2] {
        let r2 = x * x + y * y;
        let [k0, k1, k2] = self.radial;
        let scale = k0 + r2 * (k1 + r2 * k2);
        [x * scale + self.shift[0], y * scale + self.shift[1]]
    }
}

/// Finds a block of one picture in the other by the phases of their waves.
struct Finder {
    side: usize,
    window: Vec<f32>,
    fft: Fft,
    values: Vec<[f32; 2]>,
}

impl Finder {
    fn new(side: usize) -> Self {
        let slope = |i: usize| (0.5 - 0.5 * (2.0 * PI * i as f64 / (side - 1) as f64).cos()) as f32;
        let window = (0..side * side).map(|i| slope(i / side) * slope(i % side)).collect();
        Self { side, window, fft: Fft::new(side), values: vec![[0.0; 2]; side * side] }
    }

    /// How far the first of the pictures in the block at `corner` of `shown` is shifted against the second, which is
    /// `sensor` seen through `warp`, and how far that stands out.
    fn find(&mut self, shown: &Ranks, sensor: &Ranks, warp: Warp, corner: [usize; 2]) -> Option<([f64; 2], f32)> {
        let side = self.side;
        for y in 0..side {
            for x in 0..side {
                let (column, row) = (corner[0] + x, corner[1] + y);
                let point = sensor.to_pixel(warp.at(shown.to_plane([column as f64, row as f64])));
                self.values[y * side + x] = [shown.values[row * shown.width + column], sensor.at(point)];
            }
        }
        let count = (side * side) as f32;
        for channel in 0..2 {
            let mean = self.values.iter().map(|value| value[channel]).sum::<f32>() / count;
            let mut square = 0.0;
            for (value, window) in self.values.iter_mut().zip(&self.window) {
                value[channel] = (value[channel] - mean) * window;
                square += value[channel] * value[channel];
            }
            // Nothing to be seen in it.
            if (square / count).sqrt() < 0.004 {
                return None;
            }
        }
        // Two real pictures as one of complex numbers. Their spectra come apart again by symmetry.
        self.fft.transform(&mut self.values);
        let mut product = vec![[0.0_f32; 2]; side * side];
        for y in 0..side {
            for x in 0..side {
                let [a, b] = self.values[y * side + x];
                let [c, d] = self.values[(side - y) % side * side + (side - x) % side];
                let (first, second) =
                    ([f32::midpoint(a, c), f32::midpoint(b, -d)], [f32::midpoint(b, d), f32::midpoint(c, -a)]);
                let real = first[0] * second[0] + first[1] * second[1];
                let imaginary = first[1] * second[0] - first[0] * second[1];
                // Mostly the phase. A little of the strength keeps out the noise of waves that are hardly there.
                let weight = 1.0 / (real.hypot(imaginary).powf(0.75) + 1e-9);
                // The conjugate makes the same transform the inverse.
                product[y * side + x] = [real * weight, -imaginary * weight];
            }
        }
        self.fft.transform(&mut product);
        let spread = (product.iter().map(|value| value[0] * value[0]).sum::<f32>() / count).sqrt();
        let (peak, _) = product.iter().enumerate().max_by(|a, b| a.1[0].total_cmp(&b.1[0]))?;
        let at = |x: usize, y: usize| product[y % side * side + x % side][0];
        let (x, y) = (peak % side, peak / side);
        let between = |before: f32, middle: f32, after: f32| {
            let bend = before - 2.0 * middle + after;
            if bend == 0.0 { 0.0 } else { f64::from(0.5 * (before - after) / bend) }
        };
        let signed = |i: usize| if i < side / 2 { i as f64 } else { i as f64 - side as f64 };
        let shift = [
            signed(x) + between(at(x + side - 1, y), at(x, y), at(x + 1, y)),
            signed(y) + between(at(x, y + side - 1), at(x, y), at(x, y + 1)),
        ];
        Some((shift, at(x, y) / spread))
    }
}

/// The Fourier transform of a square whose side is a power of two.
struct Fft {
    side: usize,
    turns: Vec<[f32; 2]>,
    column: Vec<[f32; 2]>,
}

impl Fft {
    fn new(side: usize) -> Self {
        let turns = (0..side / 2)
            .map(|i| {
                let angle = -2.0 * PI * i as f64 / side as f64;
                [angle.cos() as f32, angle.sin() as f32]
            })
            .collect();
        Self { side, turns, column: vec![[0.0; 2]; side * 8] }
    }

    fn transform(&mut self, square: &mut [[f32; 2]]) {
        let side = self.side;
        for row in square.chunks_mut(side) {
            line(&self.turns, row);
        }
        // Eight columns at once, which are beside each other in memory.
        for left in (0..side).step_by(8) {
            for y in 0..side {
                for i in 0..8 {
                    self.column[i * side + y] = square[y * side + left + i];
                }
            }
            for column in self.column.chunks_mut(side) {
                line(&self.turns, column);
            }
            for y in 0..side {
                for i in 0..8 {
                    square[y * side + left + i] = self.column[i * side + y];
                }
            }
        }
    }
}

fn line(turns: &[[f32; 2]], values: &mut [[f32; 2]]) {
    let side = values.len();
    let shift = usize::BITS - side.trailing_zeros();
    for i in 0..side {
        let j = i.reverse_bits() >> shift;
        if i < j {
            values.swap(i, j);
        }
    }
    let mut half = 1;
    while half < side {
        let step = side / (2 * half);
        for block in values.chunks_mut(2 * half) {
            let (low, high) = block.split_at_mut(half);
            for ((low, high), turn) in low.iter_mut().zip(high).zip(turns.iter().step_by(step)) {
                let turned = [high[0] * turn[0] - high[1] * turn[1], high[0] * turn[1] + high[1] * turn[0]];
                *high = [low[0] - turned[0], low[1] - turned[1]];
                *low = [low[0] + turned[0], low[1] + turned[1]];
            }
        }
        half *= 2;
    }
}

/// Finds how `shown` lies on `sensor`, or `None` when they do not belong together or nothing tells.
#[must_use]
pub fn align(shown: &Ranks, sensor: &Ranks, threads: NonZeroUsize) -> Option<Warp> {
    fit(shown, sensor, threads)
        .filter(|fit| fit.blocks >= FEWEST_BLOCKS && fit.left <= MOST_LEFT && fit.doubt <= MOST_DOUBT)
        .map(|fit| fit.warp)
}

fn fit(shown: &Ranks, sensor: &Ranks, threads: NonZeroUsize) -> Option<Fit> {
    if [shown.width, shown.height, sensor.width, sensor.height].into_iter().any(|side| side < SMALLEST) {
        return None;
    }
    let mut warp = first_look(shown, sensor)?;
    let mut fit = None;
    for (side, step, order) in [(256, 110, 1), (256, 90, 2), (SMALLEST, 64, 3), (SMALLEST, 48, 3), (SMALLEST, 48, 3)] {
        let matches = find_blocks(shown, sensor, warp, side, step, threads);
        // Far fewer than a fit takes in the end, yet more than two pictures share by chance.
        if matches.len() < 12 {
            return None;
        }
        let found = solve(&matches, order, shown)?;
        warp = found.warp;
        fit = Some(found);
    }
    fit
}

/// The scale and shift at which the middle of the two agrees best.
fn first_look(shown: &Ranks, sensor: &Ranks) -> Option<Warp> {
    let small = |picture: &Ranks| picture.shrunk((picture.width.max(picture.height) / COARSE_EDGE).max(1));
    let (shown, sensor) = (small(shown), small(sensor));
    let side = if shown.width.min(shown.height) >= 256 { 256 } else { SMALLEST };
    let corner = [shown.width.checked_sub(side)? / 2, shown.height.checked_sub(side)? / 2];
    let mut finder = Finder::new(side);
    (0..42)
        .filter_map(|step| {
            let warp = Warp { radial: [0.7 + 0.01 * f64::from(step), 0.0, 0.0], shift: [0.0; 2] };
            let (shift, peak) = finder.find(&shown, &sensor, warp, corner)?;
            let shift = shift.map(|shift| -shift * warp.radial[0] / shown.half_edge());
            Some((Warp { shift, ..warp }, peak))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(warp, _)| warp)
}

fn find_blocks(
    shown: &Ranks,
    sensor: &Ranks,
    warp: Warp,
    side: usize,
    step: usize,
    threads: NonZeroUsize,
) -> Vec<Match> {
    let places = |length: usize| {
        let room = length - side.min(length);
        let count = (room / step).max(1);
        (0..=count).map(move |i| room * i / count)
    };
    let corners: Vec<_> = places(shown.height).flat_map(|y| places(shown.width).map(move |x| [x, y])).collect();
    let find = |corners: &[[usize; 2]]| {
        let mut finder = Finder::new(side);
        let mut matches = Vec::new();
        for &corner in corners {
            let end = corner.map(|start| (start + side - 1) as f64);
            let start = corner.map(|start| start as f64);
            let ends = [start, [end[0], start[1]], [start[0], end[1]], end];
            let on_sensor = |pixel| sensor.to_pixel(warp.at(shown.to_plane(pixel)));
            if !ends.iter().all(|&pixel| sensor.reaches(on_sensor(pixel), side as f64 / 3.0)) {
                continue;
            }
            if let Some((shift, peak)) = finder.find(shown, sensor, warp, corner)
                && peak > LEAST_PEAK
            {
                let middle = [0, 1].map(|axis| f64::midpoint(start[axis], end[axis]));
                // What the block shows is, by the present numbers, where the block shifted back is.
                let found = shown.to_plane([0, 1].map(|axis| middle[axis] - shift[axis]));
                matches.push(Match { shown: shown.to_plane(middle), sensor: warp.at(found) });
            }
        }
        matches
    };
    std::thread::scope(|scope| {
        let parts = corners.chunks(corners.len().div_ceil(threads.get()));
        let workers: Vec<_> = parts.map(|part| scope.spawn(|| find(part))).collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    })
}

/// The numbers that explain the matches best. Those that disagree with the rest lose their say.
fn solve(matches: &[Match], order: usize, shown: &Ranks) -> Option<Fit> {
    let pixels = shown.half_edge();
    let count = order + 2;
    let terms = |[x, y]: [f64; 2]| {
        let r2 = x * x + y * y;
        let mut rows = [[0.0; 5]; 2];
        for (axis, value) in [x, y].into_iter().enumerate() {
            for (power, exponent) in (0..order).zip(0..) {
                rows[axis][power] = value * r2.powi(exponent);
            }
            rows[axis][order + axis] = 1.0;
        }
        rows
    };
    let dot = |row: &[f64; 5], numbers: &[f64; 5]| row.iter().zip(numbers).map(|(a, b)| a * b).sum::<f64>();
    let mut say = vec![1.0; matches.len()];
    let (mut numbers, mut inverse, mut left) = ([0.0; 5], [[0.0; 5]; 5], 0.0);
    for _ in 0..30 {
        let (mut square, mut right) = ([[0.0; 5]; 5], [0.0; 5]);
        for (found, say) in matches.iter().zip(&say) {
            for (row, sensor) in terms(found.shown).iter().zip(found.sensor) {
                for i in 0..count {
                    right[i] += say * row[i] * sensor;
                    for j in 0..count {
                        square[i][j] += say * row[i] * row[j];
                    }
                }
            }
        }
        inverse = invert(square, count)?;
        numbers = inverse.map(|row| dot(&row, &right));
        let errors: Vec<_> = matches
            .iter()
            .map(|found| {
                let rows = terms(found.shown);
                (dot(&rows[0], &numbers) - found.sensor[0]).hypot(dot(&rows[1], &numbers) - found.sensor[1])
            })
            .collect();
        left = median(&errors);
        let close = (2.5 * left).max(2e-5);
        for (say, error) in say.iter_mut().zip(errors) {
            *say = (1.0 + (error / close).powi(2)).powi(-4);
        }
    }
    // The doubt about a point follows from that about the numbers. It is greatest somewhere at the rim.
    let [right, low] = [shown.width, shown.height].map(|side| side as f64 / 2.0 / pixels);
    let rim = [
        [right, low],
        [-right, low],
        [right, -low],
        [-right, -low],
        [right, 0.0],
        [-right, 0.0],
        [0.0, low],
        [0.0, -low],
    ];
    let doubt = rim
        .iter()
        .flat_map(|&point| terms(point))
        .map(|row| dot(&row, &inverse.map(|other| dot(&other, &row))).max(0.0).sqrt() * left)
        .fold(0.0, f64::max);
    let mut radial = [0.0; 3];
    radial[..order].copy_from_slice(&numbers[..order]);
    let warp = Warp { radial, shift: [numbers[order], numbers[order + 1]] };
    Some(Fit { warp, blocks: matches.len(), left: left * pixels, doubt: 3.0 * doubt * pixels })
}

fn median(values: &[f64]) -> f64 {
    let mut values = values.to_vec();
    let middle = values.len() / 2;
    *values.select_nth_unstable_by(middle, f64::total_cmp).1
}

/// Of the first `count` rows and columns.
fn invert(mut square: [[f64; 5]; 5], count: usize) -> Option<[[f64; 5]; 5]> {
    let mut inverse = [[0.0; 5]; 5];
    for (i, row) in inverse.iter_mut().enumerate().take(count) {
        row[i] = 1.0;
    }
    for i in 0..count {
        let pivot = (i..count).max_by(|&a, &b| square[a][i].abs().total_cmp(&square[b][i].abs()))?;
        square.swap(i, pivot);
        inverse.swap(i, pivot);
        let by = square[i][i];
        if by.abs() < 1e-12 {
            return None;
        }
        for j in 0..count {
            square[i][j] /= by;
            inverse[i][j] /= by;
        }
        for other in (0..count).filter(|&other| other != i) {
            let by = square[other][i];
            for j in 0..count {
                square[other][j] -= by * square[i][j];
                inverse[other][j] -= by * inverse[i][j];
            }
        }
    }
    Some(inverse)
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREADS: NonZeroUsize = NonZeroUsize::new(4).unwrap();
    const SIZE: [usize; 2] = [1600, 1067];

    /// Something to see in every size, different for each `scene`. The same place is always as bright.
    fn brightness(scene: u32, [x, y]: [f64; 2]) -> f64 {
        let corner = |x: f64, y: f64, layer: u32| {
            let mut hash = (x as i64 as u32).wrapping_mul(0x9e37_79b1) ^ (y as i64 as u32).wrapping_mul(0x85eb_ca77);
            hash = (hash ^ layer.wrapping_mul(0xc2b2_ae3d) ^ scene.wrapping_mul(0x27d4_eb2f)).wrapping_mul(0x9e37_79b1);
            hash = (hash ^ (hash >> 15)).wrapping_mul(0x85eb_ca77);
            f64::from(hash ^ (hash >> 13)) / f64::from(u32::MAX)
        };
        (0..5)
            .map(|layer| {
                let [x, y] = [x, y].map(|at| (at + 4.0) * 8.0 * 2.0_f64.powi(layer));
                let (left, top) = (x.floor(), y.floor());
                let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
                let (across, down) = (smooth(x - left), smooth(y - top));
                let layer = layer.unsigned_abs();
                let row = |y| corner(left, y, layer) * (1.0 - across) + corner(left + 1.0, y, layer) * across;
                (row(top) * (1.0 - down) + row(top + 1.0) * down) / 5.0
            })
            .sum()
    }

    /// The scene as a picture sees it whose points `place` puts somewhere, after `curve`.
    fn picture(scene: u32, [width, height]: [usize; 2], place: impl Fn([f64; 2]) -> [f64; 2], curve: f64) -> Ranks {
        let half = width.max(height) as f64 / 2.0;
        let to_plane = |at: usize, side: usize| (at as f64 - (side - 1) as f64 / 2.0) / half;
        let values: Vec<_> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| brightness(scene, place([to_plane(x, width), to_plane(y, height)])))
            .map(|value| (value.powf(curve) * f64::from(u16::MAX)) as u16)
            .collect();
        Ranks::of(width, &values)
    }

    #[test]
    fn a_distortion_is_found_whatever_the_curve() {
        for (radial, shift, size) in [
            ([1.0, 0.0, 0.0], [0.0, 0.0], SIZE),
            ([0.95, 0.03, 0.0], [0.001, -0.002], [SIZE[1], SIZE[0]]),
            ([1.03, -0.08, 0.02], [0.0, 0.0], SIZE),
            ([0.8, 0.0, 0.0], [0.01, 0.02], SIZE),
        ] {
            let warp = Warp { radial, shift };
            let shown = picture(1, size, |point| warp.at(point), 0.45);
            let found = align(&shown, &picture(1, size, |point| point, 1.0), THREADS).expect("one scene");
            for pixel in [[0.0, 0.0], [size[0] as f64, 0.0], [size[0] as f64 / 2.0, size[1] as f64 * 0.8]] {
                let (is, should) = (found.at(shown.to_plane(pixel)), warp.at(shown.to_plane(pixel)));
                let off = (is[0] - should[0]).hypot(is[1] - should[1]) * shown.half_edge();
                assert!(off < 0.3, "{radial:?} {shift:?} in {size:?}: {off} pixels off at {pixel:?}");
            }
        }
    }

    #[test]
    fn what_does_not_belong_together_is_not_aligned() {
        let sensor = picture(1, SIZE, |point| point, 1.0);
        assert_eq!(align(&picture(2, SIZE, |point| point, 1.0), &sensor, THREADS), None, "another scene");
        // From another place, near and far things move differently.
        let elsewhere = picture(1, SIZE, |[x, y]| [x + 0.01 * (7.0 * y).sin(), y + 0.01 * (5.0 * x).cos()], 1.0);
        assert_eq!(align(&elsewhere, &sensor, THREADS), None, "another photo of the scene");
    }

    #[test]
    fn where_nothing_tells_nothing_is_guessed() {
        let sensor = picture(1, SIZE, |point| point, 1.0);
        let flat = Ranks::of(SIZE[0], &vec![20_000; SIZE[0] * SIZE[1]]);
        assert_eq!(align(&flat, &flat, THREADS), None, "a clear sky");
        assert_eq!(align(&flat, &sensor, THREADS), None);
        // A bird in the sky says nothing of the corners.
        let bird = |noise: f64| {
            let place =
                move |[x, y]: [f64; 2]| if x.hypot(y) < 0.25 { [x + noise * (900.0 * y).sin(), y] } else { [0.0; 2] };
            picture(1, SIZE, place, 1.0)
        };
        assert_eq!(align(&bird(0.0), &bird(0.001), THREADS), None);
        for size in [[1, 1], [2000, 1], [100, 3000], [127, 127]] {
            let tiny = picture(1, size, |point| point, 1.0);
            assert_eq!(align(&tiny, &tiny, THREADS), None, "{size:?}");
            assert_eq!(align(&tiny, &sensor, THREADS), None, "{size:?}");
            assert_eq!(align(&sensor, &tiny, THREADS), None, "{size:?}");
        }
    }
}
