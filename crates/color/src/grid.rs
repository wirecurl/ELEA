//! What the maps of a photo are made with: areas of its pixels, and places between them.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use crate::share::shared;
use crate::space::{Space, decode};

/// 18 % grey in stops, from where all others count.
pub const MIDDLE: f32 = -2.47;
/// Added to all light, so that noise in black does not count.
pub const BLACK: f32 = 0.002;

pub fn sides((width, height): (u32, u32)) -> (usize, usize) {
    (width as usize, height as usize)
}

pub fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

pub fn stops(luminance: f32) -> f32 {
    (luminance + BLACK).log2() - MIDDLE
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The light of all channels from 0 to `last`.
pub fn lights(last: u16) -> Vec<f32> {
    (0..=last).map(|level| decode(f64::from(level) / f64::from(last)) as f32).collect()
}

/// The mean of the square around each value, less of it at the borders.
pub fn blurred(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let across = |values: &[f32], width: usize| -> Vec<f32> {
        let height = values.len() / width;
        // Turned by a quarter, so doing it twice blurs both ways.
        let mut result = vec![0.0; values.len()];
        let mut sums = vec![0.0_f64; width + 1];
        for (row, line) in values.chunks(width).enumerate() {
            for (column, value) in line.iter().enumerate() {
                sums[column + 1] = sums[column] + f64::from(*value);
            }
            for column in 0..width {
                let (from, to) = (column.saturating_sub(radius), (column + radius + 1).min(width));
                result[column * height + row] = ((sums[to] - sums[from]) / (to - from) as f64) as f32;
            }
        }
        result
    };
    let height = values.len() / width;
    across(&across(values, width), height)
}

/// The two of `cells` that a pixel, one of `of`, lies in, and which part of each it covers. Without the parts a fine
/// pattern would look different in every size of a photo.
pub fn covered(pixel: usize, of: usize, cells: usize) -> [(usize, f32); 2] {
    let (first, last) = (pixel * cells / of, ((pixel + 1) * cells - 1) / of);
    let whole = cells as f32 / of as f32;
    let second = if last > first { ((pixel + 1) * cells - last * of) as f32 / of as f32 } else { 0.0 };
    [(first, whole - second), (last, second)]
}

/// The two of `cells` that the middle of a pixel, one of `of`, lies between, and how far it is towards the second.
pub fn between(pixel: usize, of: usize, cells: usize) -> (usize, usize, f32) {
    let place = ((pixel as f32 + 0.5) / of as f32 * cells as f32 - 0.5).clamp(0.0, (cells - 1) as f32);
    let first = place as usize;
    (first, (first + 1).min(cells - 1), place.fract())
}

pub fn mixed<const N: usize>(a: [f32; N], b: [f32; N], part: f32) -> [f32; N] {
    std::array::from_fn(|index| a[index] + (b[index] - a[index]) * part)
}

/// How large a map of a photo is, whose longer side it is to have `most` cells for: no more than there are pixels.
pub fn cells_of((width, height): (usize, usize), most: usize) -> (usize, usize) {
    let long = width.max(height);
    let cells = |side: usize| (side * most.min(long) / long).max(1);
    (cells(width), cells(height))
}

pub fn luminance_of(space: Space) -> [f32; 3] {
    space.luminance().map(|channel| channel as f32)
}

/// The light of pixels of 8 bits per channel, red, green and blue in turn.
pub fn light_of_8(pixels: &[u8]) -> impl Iterator<Item = [f32; 3]> {
    let lights = lights(u8::MAX.into());
    pixels.as_chunks::<3>().0.iter().map(move |pixel| pixel.map(|channel| lights[usize::from(channel)]))
}

/// The light of pixels of 16 bits per channel in the byte order of this machine.
pub fn light_of_16(pixels: &[u8]) -> impl Iterator<Item = [f32; 3]> {
    let lights = lights(u16::MAX);
    let light = move |bytes: [u8; 2]| lights[usize::from(u16::from_ne_bytes(bytes))];
    let pixels = pixels.as_chunks::<6>().0.iter();
    pixels.map(move |[r0, r1, g0, g1, b0, b1]| [light([*r0, *r1]), light([*g0, *g1]), light([*b0, *b1])])
}

/// Collects the means of the areas of a photo that is read row by row.
#[derive(Debug)]
pub struct Means<const N: usize> {
    full: (usize, usize),
    size: (usize, usize),
    columns: Vec<[(usize, f32); 2]>,
    seen: usize,
    /// The sums of the row that is being read, and those of all before it.
    line: Vec<[f32; N]>,
    sums: Vec<[f32; N]>,
}

impl<const N: usize> Means<N> {
    /// In `size` areas across and down, for a photo of `full` pixels across and down.
    pub fn new(full: (usize, usize), size: (usize, usize)) -> Self {
        let columns = (0..full.0).map(|column| covered(column, full.0, size.0)).collect();
        Self { full, size, columns, seen: 0, line: vec![[0.0; N]; size.0], sums: vec![[0.0; N]; size.0 * size.1] }
    }

    pub fn add(&mut self, pixel: [f32; N]) {
        let (row, column) = (self.seen / self.full.0, self.seen % self.full.0);
        for (cell, part) in self.columns[column] {
            for (sum, value) in self.line[cell].iter_mut().zip(pixel) {
                *sum += value * part;
            }
        }
        self.seen += 1;
        if column + 1 == self.full.0 {
            for (cells, part) in covered(row, self.full.1, self.size.1) {
                let cells = &mut self.sums[cells * self.size.0..][..self.size.0];
                for (cell, line) in cells.iter_mut().zip(&self.line) {
                    cell.iter_mut().zip(line).for_each(|(sum, value)| *sum += value * part);
                }
            }
            self.line.fill([0.0; N]);
        }
    }

    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// Once all pixels were added.
    pub fn done(self) -> Vec<[f32; N]> {
        self.sums
    }
}

/// The cells of a map that is `size` across and down between which `row` of `rows` lies, mixed.
pub fn row_of<T: Copy + Into<f32>, const N: usize>(
    cells: &[[T; N]],
    size: (usize, usize),
    row: usize,
    rows: usize,
) -> Vec<[f32; N]> {
    let (above, below, part) = between(row, rows, size.1);
    let [above, below] = [above, below].map(|row| &cells[row * size.0..][..size.0]);
    above.iter().zip(below).map(|(above, below)| mixed(above.map(Into::into), below.map(Into::into), part)).collect()
}

/// The largest value of the square around each.
pub fn spread(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let height = values.len() / width;
    let around = |at: usize, of: usize| at.saturating_sub(radius)..(at + radius + 1).min(of);
    let lines: Vec<f32> = values
        .chunks(width)
        .flat_map(|line| (0..width).map(|column| line[around(column, width)].iter().copied().fold(0.0, f32::max)))
        .collect();
    let mut result = vec![0.0_f32; values.len()];
    for (row, most) in result.chunks_mut(width).enumerate() {
        for line in lines[around(row, height).start * width..around(row, height).end * width].chunks(width) {
            most.iter_mut().zip(line).for_each(|(most, value)| *most = most.max(*value));
        }
    }
    result
}

/// As [`blurred`], for the many cells of a fine map: a few cores share the work, and it goes through them row by row.
pub fn softened(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    const ROWS: usize = 64;
    let height = values.len() / width;
    let around = |at: usize, of: usize| (at.saturating_sub(radius), (at + radius + 1).min(of));
    let mut lines = vec![0.0; values.len()];
    shared(lines.chunks_mut(width * ROWS).zip(values.chunks(width * ROWS)), |(lines, values)| {
        let mut sums = vec![0.0_f64; width + 1];
        for (line, values) in lines.chunks_mut(width).zip(values.chunks(width)) {
            for (column, value) in values.iter().enumerate() {
                sums[column + 1] = sums[column] + f64::from(*value);
            }
            for (column, mean) in line.iter_mut().enumerate() {
                let (from, to) = around(column, width);
                *mean = ((sums[to] - sums[from]) / (to - from) as f64) as f32;
            }
        }
    });
    let line = |row: usize| &lines[row * width..][..width];
    let mut result = vec![0.0; values.len()];
    shared(result.chunks_mut(width * ROWS).enumerate(), |(part, rows)| {
        let mut sums = vec![0.0_f64; width];
        let mut seen = around(part * ROWS, height);
        seen.1 = seen.0;
        for (row, means) in (part * ROWS..).zip(rows.chunks_mut(width)) {
            let (from, to) = around(row, height);
            for row in seen.1..to {
                sums.iter_mut().zip(line(row)).for_each(|(sum, value)| *sum += f64::from(*value));
            }
            for row in seen.0..from {
                sums.iter_mut().zip(line(row)).for_each(|(sum, value)| *sum -= f64::from(*value));
            }
            seen = (from, to);
            let part = 1.0 / (to - from) as f64;
            means.iter_mut().zip(&sums).for_each(|(mean, sum)| *mean = (sum * part) as f32);
        }
    });
    result
}

/// How `target` follows from `guide` in the areas around each place, as a slope and an offset (He and Sun, "Fast Guided
/// Filter"). Differences of the guide below `detail`, which is squared, make no edges.
pub fn guided(guide: &[f32], target: &[f32], width: usize, radius: usize, detail: f32) -> (Vec<f32>, Vec<f32>) {
    let blur = |values: &[f32]| softened(values, width, radius);
    let product = |other: &[f32]| blur(&guide.iter().zip(other).map(|(a, b)| a * b).collect::<Vec<_>>());
    let (guides, targets) = (blur(guide), blur(target));
    let (squares, both) = (product(guide), product(target));
    let slopes: Vec<f32> = (0..guide.len())
        .map(|index| {
            let spread = (squares[index] - guides[index] * guides[index]).max(0.0);
            (both[index] - guides[index] * targets[index]) / (spread + detail)
        })
        .collect();
    let offsets: Vec<f32> = (0..guide.len()).map(|index| targets[index] - slopes[index] * guides[index]).collect();
    (blur(&slopes), blur(&offsets))
}

/// As [`guided`], by the three channels of a guide for several targets (He, Sun and Tang, "Guided Image Filtering"): what
/// the channels are multiplied with for each target, and what is added.
pub fn followed<const N: usize>(
    guides: &[[f32; 3]],
    targets: &[[f32; N]],
    width: usize,
    radius: usize,
    detail: f32,
) -> Vec<[[f32; 4]; N]> {
    let mean = |of: &dyn Fn(usize) -> f32| -> Vec<f32> {
        softened(&(0..guides.len()).map(of).collect::<Vec<_>>(), width, radius)
    };
    let guide = [0, 1, 2].map(|channel| mean(&|at| guides[at][channel]));
    let target: [_; N] = std::array::from_fn(|part| mean(&|at| targets[at][part]));
    let squares = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)]
        .map(|(one, other)| (one, other, mean(&|at| guides[at][one] * guides[at][other])));
    let both: [_; N] =
        std::array::from_fn(|part| [0, 1, 2].map(|channel| mean(&|at| guides[at][channel] * targets[at][part])));
    let mut cells = vec![[[0.0; 4]; N]; guides.len()];
    for (at, cell) in cells.iter_mut().enumerate() {
        let middle = [0, 1, 2].map(|channel| guide[channel][at]);
        let [rr, rg, rb, gg, gb, bb] = [0, 1, 2, 3, 4, 5].map(|index| {
            let (one, other, mean) = &squares[index];
            mean[at] - middle[*one] * middle[*other] + if one == other { detail } else { 0.0 }
        });
        // The inverse of a symmetric matrix, whose diagonal is never 0.
        let minors = [gg * bb - gb * gb, rb * gb - rg * bb, rg * gb - rb * gg];
        let least = dot([rr, rg, rb], minors);
        let rows = [
            minors,
            [minors[1], rr * bb - rb * rb, rg * rb - rr * gb],
            [minors[2], rg * rb - rr * gb, rr * gg - rg * rg],
        ];
        for (part, cell) in cell.iter_mut().enumerate() {
            let along = [0, 1, 2].map(|channel| both[part][channel][at] - middle[channel] * target[part][at]);
            let [red, green, blue] = rows.map(|row| dot(row, along) / least);
            *cell = [red, green, blue, target[part][at] - dot([red, green, blue], middle)];
        }
    }
    for part in 0..N {
        for index in 0..4 {
            let blurred = softened(&cells.iter().map(|cell| cell[part][index]).collect::<Vec<_>>(), width, radius);
            cells.iter_mut().zip(blurred).for_each(|(cell, value)| cell[part][index] = value);
        }
    }
    cells
}
