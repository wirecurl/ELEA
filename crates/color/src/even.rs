//! Light by place: dark areas of a photo are brightened and bright ones darkened, which no table can do, since it does
//! not know where a pixel is.
//!
//! A small map tells for every place how the light of the area around it follows from the light of a pixel there: the
//! two coefficients of a guided filter (He and Sun, "Fast Guided Filter") over stops, weighted at edges against halos.
//! Applied to the photo itself, edges are its own, and it gets the same light in every size.
//!
//! An area that is dark without any difference in it, such as an outline against the sky, the sky of a night or a
//! backdrop, has nothing to show but noise and stays as it is.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use elea_protocol::{Adjustments, MAX_AMOUNT};

use crate::lut::Lut;
use crate::space::{Space, decode, encode};

/// The longer side of the map.
const SIDE: usize = 256;
/// The areas are about this part of the longer side.
const AREA: usize = 14;
/// Differences below this, in stops squared, are detail and make no areas of their own.
const DETAIL: f32 = 0.35;
/// 18 % grey in stops, from where all others count.
const MIDDLE: f32 = -2.47;
/// Added to all light, so that noise in black does not count.
const BLACK: f32 = 0.002;
/// How many stops dark areas are brightened and bright ones darkened at most.
const LIFT: f32 = 1.9;
const HOLD: f32 = 0.7;
/// How many stops below middle grey they are brightened the most, over how many more this fades towards black, and how
/// many above it they are darkened the most. Shorter ways would leave no difference between the tones on them.
const DEEP: f32 = 4.2;
const FADE: f32 = 4.5;
const HIGH: f32 = 2.2;
/// How much stronger differences within an area get there, since those between areas get weaker.
const RELIEF: f32 = 0.2;
/// Steps of the table over the root of light, of which the eye tells far fewer.
const ROOTS: usize = 4096;

/// What a photo has where, for [`EvenLight`].
#[derive(Debug, Clone, PartialEq)]
pub struct LightMap {
    width: usize,
    height: usize,
    /// The light of the area is the light of the pixel times the first plus the second. The third is how much of
    /// what is dark there is without any difference.
    cells: Vec<[f32; 3]>,
}

/// Collects the pixels of a photo, row by row in pieces of any length, for its [`LightMap`].
#[derive(Debug)]
pub struct Survey {
    full: (usize, usize),
    size: (usize, usize),
    luminance: [f32; 3],
    seen: usize,
    /// The sums of the row that is being read, and those of all before it.
    line: Vec<f32>,
    sums: Vec<f32>,
}

/// Evens out the light of a photo by its map and then looks its colours up in a table.
#[derive(Debug)]
pub struct EvenLight<'a> {
    lut: &'a Lut,
    map: &'a LightMap,
    /// Width and height of the photo.
    full: (usize, usize),
    luminance: [f32; 3],
    amount: f32,
    exposure: f32,
    /// The places in the table by the root of the light.
    places: Vec<f32>,
}

fn sides((width, height): (u32, u32)) -> (usize, usize) {
    (width as usize, height as usize)
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn stops(luminance: f32) -> f32 {
    (luminance + BLACK).log2() - MIDDLE
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The light of all channels from 0 to `last`.
fn lights(last: u16) -> Vec<f32> {
    (0..=last).map(|level| decode(f64::from(level) / f64::from(last)) as f32).collect()
}

/// The mean of the square around each value, less of it at the borders.
fn blurred(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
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

impl Survey {
    /// For a photo of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32), space: Space) -> Self {
        let full = sides(full);
        let long = full.0.max(full.1);
        let cells = |side: usize| (side * SIDE.min(long) / long).max(1);
        let size = (cells(full.0), cells(full.1));
        let luminance = space.luminance().map(|channel| channel as f32);
        Self { full, size, luminance, seen: 0, line: vec![0.0; size.0], sums: vec![0.0; size.0 * size.1] }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        let lights = lights(u8::MAX.into());
        self.add(pixels.as_chunks::<3>().0.iter().map(|pixel| pixel.map(|channel| lights[usize::from(channel)])));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        let lights = lights(u16::MAX);
        let light = |bytes: [u8; 2]| lights[usize::from(u16::from_ne_bytes(bytes))];
        let pixels = pixels.as_chunks::<6>().0.iter();
        self.add(pixels.map(|[r0, r1, g0, g1, b0, b1]| [light([*r0, *r1]), light([*g0, *g1]), light([*b0, *b1])]));
    }

    fn add(&mut self, pixels: impl Iterator<Item = [f32; 3]>) {
        for pixel in pixels {
            let (row, column) = (self.seen / self.full.0, self.seen % self.full.0);
            let light = dot(self.luminance, pixel);
            for (cell, part) in covered(column, self.full.0, self.size.0) {
                self.line[cell] += light * part;
            }
            self.seen += 1;
            if column + 1 == self.full.0 {
                for (cells, part) in covered(row, self.full.1, self.size.1) {
                    let cells = &mut self.sums[cells * self.size.0..][..self.size.0];
                    cells.iter_mut().zip(&self.line).for_each(|(sum, light)| *sum += light * part);
                }
                self.line.fill(0.0);
            }
        }
    }

    /// The map, once all pixels were added.
    #[must_use]
    pub fn map(self) -> LightMap {
        let lights: Vec<f32> = self.sums.into_iter().map(stops).collect();
        LightMap::of(&lights, self.size)
    }
}

/// The two of `cells` that a pixel, one of `of`, lies in, and which part of each it covers. Without the parts a fine
/// pattern would look different in every size of a photo.
fn covered(pixel: usize, of: usize, cells: usize) -> [(usize, f32); 2] {
    let (first, last) = (pixel * cells / of, ((pixel + 1) * cells - 1) / of);
    let whole = cells as f32 / of as f32;
    let second = if last > first { ((pixel + 1) * cells - last * of) as f32 / of as f32 } else { 0.0 };
    [(first, whole - second), (last, second)]
}

impl LightMap {
    /// How many cells there are across and down.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// The cells row by row, for drawing on a graphics card.
    #[must_use]
    pub fn cells(&self) -> &[[f32; 3]] {
        &self.cells
    }

    /// Of the light of its cells, in stops from middle grey.
    fn of(lights: &[f32], (width, height): (usize, usize)) -> Self {
        let radius = (width.max(height) / AREA).max(2);
        let blur = |values: &[f32], radius: usize| blurred(values, width, radius);
        let soft = |values: &[f32]| blur(&blur(values, radius / 2), radius / 2);
        let squares: Vec<f32> = lights.iter().map(|light| light * light).collect();
        let spread = |radius: usize| -> (Vec<f32>, Vec<f32>) {
            let means = blur(lights, radius);
            let spread =
                blur(&squares, radius).into_iter().zip(&means).map(|(square, mean)| (square - mean * mean).max(0.0));
            let spread = spread.collect();
            (means, spread)
        };
        let ((means, far), (_, near)) = (spread(radius), spread(2));
        let usual = near.iter().sum::<f32>() / near.len() as f32 + 0.02;
        let slopes = far.iter().zip(&near).map(|(far, near)| {
            let edge = ((near + 0.02) / usual).clamp(0.3, 8.0);
            far / (far + DETAIL / edge)
        });
        let slopes: Vec<f32> = slopes.collect();
        let offsets: Vec<f32> = means.iter().zip(&slopes).map(|(mean, slope)| mean * (1.0 - slope)).collect();
        let (slopes, offsets) = (soft(&slopes), soft(&offsets));

        // The differences among what is dark alone, or those to the sky behind an outline would count.
        let dark: Vec<f32> = lights
            .iter()
            .zip(slopes.iter().zip(&offsets))
            .map(|(light, (slope, offset))| smooth(-slope * light - offset - 1.5))
            .collect();
        let weighted = |values: &[f32]| blur(&dark.iter().zip(values).map(|(a, b)| a * b).collect::<Vec<_>>(), radius);
        let (weights, sums, squares) = (blur(&dark, radius), weighted(lights), weighted(&squares));
        let flat: Vec<f32> = dark
            .iter()
            .zip(weights.iter().zip(sums.iter().zip(&squares)))
            .map(|(dark, (weight, (sum, square)))| {
                let weight = weight + 1e-4;
                let spread = (square / weight - (sum / weight).powi(2)).max(0.0).sqrt();
                dark * (1.0 - smooth((spread - 0.2) / 0.35))
            })
            .collect();
        // Among the dark alone again, so that an outline is dark up to its edge.
        let flat = soft(&flat).into_iter().zip(soft(&dark)).map(|(flat, dark)| flat / (dark + 1e-3));
        let cells = slopes.iter().zip(&offsets).zip(flat).map(|((slope, offset), flat)| [*slope, *offset, flat]);
        let cells = cells.collect();
        Self { width, height, cells }
    }

    /// The cells between which `row` of `rows` lies, mixed.
    fn row(&self, row: usize, rows: usize) -> Vec<[f32; 3]> {
        let (above, below, part) = between(row, rows, self.height);
        let [above, below] = [above, below].map(|row| &self.cells[row * self.width..][..self.width]);
        above.iter().zip(below).map(|(above, below)| mixed(*above, *below, part)).collect()
    }
}

/// The two of `cells` that the middle of a pixel, one of `of`, lies between, and how far it is towards the second.
fn between(pixel: usize, of: usize, cells: usize) -> (usize, usize, f32) {
    let place = ((pixel as f32 + 0.5) / of as f32 * cells as f32 - 0.5).clamp(0.0, (cells - 1) as f32);
    let first = place as usize;
    (first, (first + 1).min(cells - 1), place.fract())
}

fn mixed(a: [f32; 3], b: [f32; 3], part: f32) -> [f32; 3] {
    [0, 1, 2].map(|index| a[index] + (b[index] - a[index]) * part)
}

impl<'a> EvenLight<'a> {
    /// `lut` is the table of `adjustments` for `space`, and `map` of a photo that is `full` pixels across and down.
    #[must_use]
    pub fn new(adjustments: &Adjustments, space: Space, lut: &'a Lut, map: &'a LightMap, full: (u32, u32)) -> Self {
        let place = |root: usize| lut.place(encode((root as f64 / ROOTS as f64).powi(2)));
        Self {
            lut,
            map,
            full: sides(full),
            luminance: space.luminance().map(|channel| channel as f32),
            amount: (adjustments.even_light / MAX_AMOUNT) as f32,
            exposure: adjustments.exposure as f32,
            // One more than there are roots, to mix the last one with.
            places: (0..=ROOTS).chain([ROOTS]).map(place).collect(),
        }
    }

    /// Changes pixels of 8 bits per channel, red, green and blue in turn. `first` is the place of the first of them in
    /// the photo, counted row by row.
    pub fn apply_8(&self, pixels: &mut [u8], first: usize) {
        let lights = lights(u8::MAX.into());
        let read = |pixel: &[u8; 3]| pixel.map(|channel| lights[usize::from(channel)]);
        self.apply(pixels.as_chunks_mut::<3>().0, first, read, |color| color);
    }

    /// Changes pixels of 16 bits per channel in the byte order of this machine, as [`Lut::apply_16`] does.
    pub fn apply_16(&self, pixels: &mut [u8], first: usize) {
        let lights = lights(u16::MAX);
        let read = |[r0, r1, g0, g1, b0, b1]: &[u8; 6]| {
            [[*r0, *r1], [*g0, *g1], [*b0, *b1]].map(|bytes| lights[usize::from(u16::from_ne_bytes(bytes))])
        };
        self.apply(pixels.as_chunks_mut::<6>().0, first, read, |[red, green, blue]| {
            [red, red, green, green, blue, blue]
        });
    }

    fn apply<P>(
        &self,
        mut pixels: &mut [P],
        first: usize,
        read: impl Fn(&P) -> [f32; 3],
        write: impl Fn([u8; 3]) -> P,
    ) {
        let (width, height) = self.full;
        let (mut row, mut start) = (first / width, first % width);
        while !pixels.is_empty() {
            let (line, rest) = pixels.split_at_mut((width - start).min(pixels.len()));
            let cells = self.map.row(row, height);
            for (column, pixel) in (start..).zip(line) {
                let (left, right, part) = between(column, width, cells.len());
                let cell = mixed(cells[left], cells[right], part);
                *pixel = write(self.lut.fast(self.lit(read(pixel), cell)));
            }
            (pixels, row, start) = (rest, row + 1, 0);
        }
    }

    /// The place in the table of a pixel with this light, once that is evened out.
    fn lit(&self, light: [f32; 3], [slope, offset, flat]: [f32; 3]) -> [f32; 3] {
        // Exposure comes later, but what it makes bright is to count as that.
        let own = stops(dot(self.luminance, light));
        let area = slope * own + offset;
        let gain = (self.amount * change(area + self.exposure, own - area, 1.0 - flat)).exp2();
        // White stays white, whatever the gain.
        let most = light[0].max(light[1]).max(light[2]) * self.exposure.exp2();
        let factor = gain / (1.0 + most.min(1.0) * (gain - 1.0));
        light.map(|channel| {
            let root = (channel * factor).min(1.0).sqrt() * ROOTS as f32;
            let (low, high) = (self.places[root as usize], self.places[root as usize + 1]);
            low + (high - low) * root.fract()
        })
    }
}

/// How many stops a pixel gets that is `off` from an area of the light `area`, of which `open` has something to show.
fn change(area: f32, off: f32, open: f32) -> f32 {
    let lift = LIFT * smooth(-area / DEEP) * (1.0 - smooth((-area - DEEP) / FADE));
    (lift + RELIEF * off.clamp(-1.5, 1.5)) * open - HOLD * smooth(area / HIGH)
}
