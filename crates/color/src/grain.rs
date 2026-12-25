//! Grain over a finished picture, after all else and by where a pixel is in what the crop leaves.
//!
//! A pattern has a random number in each of its cells, which are the same part of the picture in every size of it. Laying
//! a smooth bump of that height over each cell makes grain without edges, tiles or a visible grid. A pixel shows the mean
//! of what it covers, so a small picture looks like a large one that was made smaller.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use std::f64::consts::FRAC_PI_4;
use std::ops::Range;

use elea_protocol::{Grain, MAX_AMOUNT};

use crate::grid::{dot, luminance_of, sides};
use crate::share::shared;
use crate::space::Space;

/// How far grain moves a middle grey at most, as the standard deviation in 255 steps.
const DEPTH: f64 = 25.0;
/// The cells along the longer side of the picture at the lower end of the size, and how many times fewer at the upper.
const FINEST: f64 = 3600.0;
const COARSER: f64 = 4.0;
/// How much larger than the grain the clumps are that make it rough.
const CLUMPS: f64 = 2.6;
/// The standard deviation of a pattern: that of its numbers and of the bump, which is a cubic B-spline both ways.
const SPREAD: f64 = 0.577_350_269 * 151.0 / 315.0;
/// Parts of a step of 255 in the numbers of a [`GrainPattern`], which leaves all of them within 16 bits.
const PARTS: f32 = 256.0;
const NONE: f32 = 32_768.0;
/// How many rows of a pattern are found at a time.
const ROWS: usize = 32;

/// The grain of a picture.
#[derive(Debug)]
pub struct Grains {
    width: usize,
    luminance: [f32; 3],
    /// The grain itself, and clumps of it unless it is even.
    patterns: Vec<Pattern>,
}

/// The grain of a picture to be drawn in any strength, again and again or on a graphics card.
#[derive(Debug)]
pub struct GrainPattern {
    width: usize,
    luminance: [f32; 3],
    /// How far the strongest grain moves a middle grey at each pixel, in 1/256 of a step of 255 and 32768 for not at
    /// all: red has the high byte of that number and green the low one.
    texels: Vec<[u8; 4]>,
}

#[derive(Debug)]
struct Pattern {
    seed: u32,
    /// By how much its numbers count.
    height: f32,
    across: Side,
    down: Side,
}

/// Which cells each pixel along a side of the picture covers with the bumps around them.
#[derive(Debug)]
struct Side {
    /// How many cells count for a pixel, and the first of them.
    count: usize,
    firsts: Vec<usize>,
    /// `count` for each pixel.
    parts: Vec<f32>,
}

impl Grains {
    /// For a picture that is `full` pixels across and down; `None` when there is nothing to change.
    #[must_use]
    pub fn new(grain: &Grain, full: (u32, u32)) -> Option<Self> {
        if grain.amount == 0.0 {
            return None;
        }
        let (width, height) = sides(full);
        let [amount, size, roughness] = [grain.amount, grain.size, grain.roughness].map(|value| value / MAX_AMOUNT);
        let cells = FINEST * COARSER.powf(-size) / width.max(height) as f64;
        let (clumps, even) = (roughness * FRAC_PI_4).sin_cos();
        let patterns = [(11, even, cells), (12, clumps, cells / CLUMPS)].into_iter().filter(|(_, part, _)| *part > 0.0);
        Some(Self {
            width,
            luminance: luminance_of(Space::Srgb),
            patterns: patterns
                .map(|(seed, part, cells)| Pattern {
                    seed,
                    height: (DEPTH * amount * part / SPREAD) as f32,
                    across: Side::new(width, cells),
                    down: Side::new(height, cells),
                })
                .collect(),
        })
    }

    /// Changes pixels of `channels` channels of 8 bits, of which the first three are red, green and blue. `first` is the
    /// place of the first pixel in the picture, counted row by row.
    pub fn apply_8(&self, pixels: &mut [u8], channels: usize, first: usize) {
        self.each_row(first, pixels.len() / channels, |part, moves| {
            let pixels = pixels[part.start * channels..part.end * channels].chunks_exact_mut(channels);
            for (pixel, step) in pixels.zip(moves) {
                let changed = changed([pixel[0], pixel[1], pixel[2]], self.luminance, *step);
                pixel[..3].copy_from_slice(&changed);
            }
        });
    }

    /// Changes pixels of 16 bits per channel, red, green and blue in turn, that hold whole steps of 8 bits, as
    /// [`Lut::apply_16`](crate::Lut::apply_16) leaves them.
    pub fn apply_16(&self, pixels: &mut [u8], first: usize) {
        let pixels = pixels.as_chunks_mut::<6>().0;
        self.each_row(first, pixels.len(), |part, moves| {
            for (pixel, step) in pixels[part].iter_mut().zip(moves) {
                let [red, green, blue] = changed([pixel[0], pixel[2], pixel[4]], self.luminance, *step);
                *pixel = [red, red, green, green, blue, blue];
            }
        });
    }

    /// Has `draw` work on `count` pixels from `first` on, which gets those of one row at a time and how far the grain
    /// moves a middle grey at each.
    fn each_row(&self, first: usize, count: usize, mut draw: impl FnMut(Range<usize>, &[f32])) {
        let mut readers: Vec<_> = self.patterns.iter().map(Reader::new).collect();
        let mut moves = vec![0.0; self.width];
        let mut done = 0;
        while done < count {
            let (row, column) = ((first + done) / self.width, (first + done) % self.width);
            let moves = &mut moves[..(self.width - column).min(count - done)];
            moves.fill(0.0);
            for reader in &mut readers {
                reader.add(row, column, moves);
            }
            draw(done..done + moves.len(), moves);
            done += moves.len();
        }
    }
}

impl GrainPattern {
    /// For a picture that is `full` pixels across and down, whatever the strength of `grain`; `None` when it has none.
    #[must_use]
    pub fn new(grain: &Grain, full: (u32, u32)) -> Option<Self> {
        if grain.amount == 0.0 {
            return None;
        }
        let grains = Grains::new(&Grain { amount: MAX_AMOUNT, ..*grain }, full)?;
        let mut texels = vec![[0, 0, 0, u8::MAX]; grains.width * sides(full).1];
        shared(texels.chunks_mut(grains.width * ROWS).enumerate(), |(index, texels)| {
            grains.each_row(index * ROWS * grains.width, texels.len(), |part, moves| {
                for (texel, step) in texels[part].iter_mut().zip(moves) {
                    let [high, low] = ((step * PARTS + NONE).round() as u16).to_be_bytes();
                    [texel[0], texel[1]] = [high, low];
                }
            });
        });
        Some(Self { width: grains.width, luminance: grains.luminance, texels })
    }

    /// The pattern as a picture for a graphics card, whose shader does what [`apply_8`](Self::apply_8) does.
    #[must_use]
    pub fn texels(&self) -> &[u8] {
        self.texels.as_flattened()
    }

    /// As [`Grains::apply_8`] for grain of this `amount`.
    pub fn apply_8(&self, amount: f64, pixels: &mut [u8], channels: usize, first: usize) {
        let part = (amount / MAX_AMOUNT) as f32 / PARTS;
        let rows = pixels.chunks_mut(self.width * channels * ROWS).zip(self.texels[first..].chunks(self.width * ROWS));
        shared(rows, |(pixels, texels)| {
            for (pixel, [high, low, ..]) in pixels.chunks_exact_mut(channels).zip(texels) {
                let step = (f32::from(u16::from_be_bytes([*high, *low])) - NONE) * part;
                let changed = changed([pixel[0], pixel[1], pixel[2]], self.luminance, step);
                pixel[..3].copy_from_slice(&changed);
            }
        });
    }
}

/// All channels move as far, so there is no colour in the grain. Black and white stay, and a channel that is near its end
/// moves less both ways, or a deep colour would fade.
fn changed(pixel: [u8; 3], luminance: [f32; 3], step: f32) -> [u8; 3] {
    let pixel = pixel.map(f32::from);
    let light = dot(pixel, luminance) / 255.0;
    let step = 4.0 * light * (1.0 - light) * step;
    pixel.map(|channel| {
        let room = channel.min(255.0 - channel);
        (channel + step.clamp(-room, room) + 0.5) as u8
    })
}

/// Works a pattern out row by row and keeps the cells that the next row needs, too.
struct Reader<'a> {
    pattern: &'a Pattern,
    /// Rows of cells, each where its number leaves it when divided by how many there are.
    held: Vec<(Option<usize>, Vec<f32>)>,
    mixed: Vec<f32>,
}

impl<'a> Reader<'a> {
    fn new(pattern: &'a Pattern) -> Self {
        let cells = pattern.across.cells();
        Self { pattern, held: vec![(None, vec![0.0; cells]); pattern.down.count], mixed: vec![0.0; cells] }
    }

    /// Adds the pattern to the pixels of a row from `column` on.
    fn add(&mut self, row: usize, column: usize, moves: &mut [f32]) {
        let Pattern { seed, height, across, down } = self.pattern;
        self.mixed.fill(0.0);
        for (index, part) in (down.firsts[row]..).zip(down.of(row)) {
            let place = index % self.held.len();
            let (held, cells) = &mut self.held[place];
            if *held != Some(index) {
                *held = Some(index);
                cells
                    .iter_mut()
                    .enumerate()
                    .for_each(|(column, cell)| *cell = number(column as u32, index as u32, *seed));
            }
            self.mixed.iter_mut().zip(cells).for_each(|(sum, cell)| *sum += *cell * part * height);
        }
        for (column, step) in (column..).zip(moves) {
            let cells = &self.mixed[across.firsts[column]..][..across.count];
            *step += cells.iter().zip(across.of(column)).map(|(cell, part)| cell * part).sum::<f32>();
        }
    }
}

impl Side {
    /// For `pixels` that are `cells` wide.
    fn new(pixels: usize, cells: f64) -> Self {
        // The bump of a cell reaches two cells both ways from its middle, which is one before its number.
        let count = cells.ceil() as usize + 4;
        let place = |pixel: usize| pixel as f64 * cells;
        let firsts: Vec<_> = (0..pixels).map(|pixel| place(pixel) as usize).collect();
        let parts = firsts.iter().enumerate().flat_map(|(pixel, first)| {
            (*first..first + count).map(move |cell| {
                let [from, to] = [place(pixel), place(pixel + 1)].map(|place| place - (cell as f64 - 1.0));
                ((bump_below(to) - bump_below(from)) / cells) as f32
            })
        });
        Self { count, parts: parts.collect(), firsts }
    }

    fn of(&self, pixel: usize) -> &[f32] {
        &self.parts[pixel * self.count..][..self.count]
    }

    /// How many cells all pixels cover.
    fn cells(&self) -> usize {
        self.firsts.last().map_or(0, |first| first + self.count)
    }
}

/// How much of the bump around 0 is below a place: the integral of the cubic B-spline.
fn bump_below(place: f64) -> f64 {
    let place = place.clamp(-2.0, 2.0);
    let powers = (0..5).zip([1.0, -4.0, 6.0, -4.0, 1.0]);
    powers.map(|(knot, part)| part * (place + 2.0 - f64::from(knot)).max(0.0).powi(4)).sum::<f64>() / 24.0
}

/// The number in a cell, -1 to 1: always the same, and to be had without those of the cells before it.
fn number(column: u32, row: u32, seed: u32) -> f32 {
    let mut bits = column.wrapping_mul(0x9e37_79b1) ^ row.wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x2c1b_3c6d);
    bits = (bits ^ (bits >> 12)).wrapping_mul(0x297a_2d39);
    bits ^= bits >> 15;
    // As many bits as the number holds without rounding.
    (bits >> 8) as f32 / 8_388_608.0 - 1.0
}
