//! Light where the sensor was full.
//!
//! The channels fill up one after another, and each stops where it is while the others go on, so darker clouds turn pink
//! and the sun gets rings. What is missing is guessed from the channels that go on, by the colour of the bright light
//! around that did not fill any.

use crate::grid::{Means, between, cells_of, mixed, row_of, sides, smooth};
use crate::raw::MOST_LIGHT;

/// The longer side of the map.
const CELLS: usize = 256;
/// From which part of what a channel holds it counts as filling up, and as full.
const FILLING: f32 = 0.9;
const FULL: f32 = 0.985;
/// Light counts for the colour the more the brighter it is, from this part of what a channel holds.
const BRIGHT: f32 = 0.75;
/// All other light counts so little that it only matters where there is nothing bright.
const REST: f32 = 1e-6;
/// Darker light has no colour to go by.
const DARKEST: f32 = 1e-4;
/// How much of a cell has to count for it not to ask its surroundings.
const ENOUGH: f32 = 1.0 / 8.0;
/// How green follows from red and blue in cool light, as powers of them.
const GREEN: [f32; 2] = [0.6, 0.4];

/// Collects the light of a photo, row by row, for its [`FullMap`].
#[derive(Debug)]
pub struct FullSurvey {
    full: [f32; 3],
    means: Means<4>,
}

/// Which colour bright light has around each place.
#[derive(Debug, Clone, PartialEq)]
pub struct FullMap {
    full: [f32; 3],
    size: (usize, usize),
    /// Natural logarithms of the channels, without how bright it is.
    colors: Vec<[f32; 3]>,
}

impl FullSurvey {
    /// For a photo of `size` pixels across and down, whose channels hold the light `full`.
    #[must_use]
    pub fn new(size: (u32, u32), full: [f32; 3]) -> Self {
        let size = sides(size);
        Self { full, means: Means::new(size, cells_of(size, CELLS)) }
    }

    pub fn add(&mut self, light: [f32; 3]) {
        let level = part(light, self.full).into_iter().fold(0.0, f32::max);
        let darkest = light.into_iter().fold(f32::INFINITY, f32::min);
        if level > FULL || darkest <= DARKEST {
            self.means.add([0.0; 4]);
            return;
        }
        let weight = ((level - BRIGHT) / (FULL - BRIGHT)).max(0.0).powi(2) + REST;
        let [red, green, blue] = light.map(f32::ln);
        let mean = (red + green + blue) / 3.0;
        self.means.add([(red - mean) * weight, (green - mean) * weight, (blue - mean) * weight, weight]);
    }

    /// The map, once all pixels were added.
    #[must_use]
    pub fn map(self) -> FullMap {
        let size = self.means.size();
        FullMap { full: self.full, size, colors: spread(&self.means.done(), size) }
    }
}

/// The colours of cells from sums and what these weigh, those that weigh little from ever larger areas around them.
fn spread(sums: &[[f32; 4]], (width, height): (usize, usize)) -> Vec<[f32; 3]> {
    let color =
        |[red, green, blue, weight]: [f32; 4]| [red, green, blue].map(|sum| sum / weight.max(f32::MIN_POSITIVE));
    if width == 1 && height == 1 {
        return sums.iter().map(|sum| color(*sum)).collect();
    }
    let half = (width.div_ceil(2), height.div_ceil(2));
    let mut sums_of_four = vec![[0.0; 4]; half.0 * half.1];
    for (index, sum) in sums.iter().enumerate() {
        let four = &mut sums_of_four[index / width / 2 * half.0 + index % width / 2];
        four.iter_mut().zip(sum).for_each(|(four, sum)| *four += sum);
    }
    let around = spread(&sums_of_four, half);
    let mut colors = Vec::with_capacity(sums.len());
    for (row, sums) in sums.chunks(width).enumerate() {
        let around = row_of(&around, half, row, height);
        for (column, sum) in sums.iter().enumerate() {
            let (left, right, part) = between(column, width, half.0);
            colors.push(mixed(mixed(around[left], around[right], part), color(*sum), (sum[3] / ENOUGH).min(1.0)));
        }
    }
    colors
}

impl FullMap {
    /// Fills the channels of `row` of `rows`.
    pub fn fill(&self, row: usize, rows: usize, light: &mut [[f32; 3]]) {
        let colors = row_of(&self.colors, self.size, row, rows);
        let columns = light.len();
        for (column, light) in light.iter_mut().enumerate() {
            if part(*light, self.full).into_iter().any(|part| part > FILLING) {
                let (left, right, part) = between(column, columns, self.size.0);
                *light = filled(*light, self.full, mixed(colors[left], colors[right], part).map(f32::exp));
            }
        }
    }
}

fn part(light: [f32; 3], full: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|channel| light[channel] / full[channel])
}

/// Light with what its full channels would hold beside the others, if it had the colour of what is around it.
fn filled(light: [f32; 3], full: [f32; 3], color: [f32; 3]) -> [f32; 3] {
    let closed = part(light, full).map(|part| smooth((part - FILLING) / (FULL - FILLING)));
    let open = closed.map(|closed| 1.0 - closed);
    let all_open: f32 = open.iter().sum();
    let level = [0, 1, 2].map(|channel| light[channel] / color[channel] * open[channel]).iter().sum::<f32>();
    let by_open = color.map(|channel| level / all_open.max(1e-6) * channel);
    // A full channel holds at least what it shows. If the colour says less, it is wrong, and green, which lies between the
    // others, with it.
    let least =
        [0, 1, 2].map(|channel| 1.0 + ((full[channel] / by_open[channel].max(1e-9)).max(1.0) - 1.0) * closed[channel]);
    let more = [least[0].max(least[1]), least[1].max(least[0].max(least[2]).powf(GREEN[1])), least[2].max(least[1])];
    // Where none is open, the light is the least that fills all.
    let by_full = part(full, color).into_iter().fold(0.0, f32::max);
    let know = smooth(all_open / 0.5);
    let guess = [0, 1, 2].map(|channel| {
        let guess = by_full * color[channel] * (1.0 - know) + by_open[channel] * more[channel] * know;
        #[expect(clippy::cast_possible_truncation, reason = "a small whole number")]
        let most = MOST_LIGHT as f32;
        guess.clamp(light[channel], most.max(light[channel]))
    });
    let mixed = [0, 1, 2].map(|channel| light[channel] * open[channel] + guess[channel] * closed[channel]);
    let [red, green, blue] = mixed;
    // Nothing that shines is pink.
    let least = if blue > red { red.powf(GREEN[0]) * blue.powf(GREEN[1]) } else { blue };
    [red, green + (least.max(green) - green) * closed[1], blue]
}
