//! Light by place: dark areas of a photo are brightened and bright ones darkened, which no table can do, since it does
//! not know where a pixel is.
//!
//! A small map tells for every place how the light of the area around it follows from the light of a pixel there: the
//! two coefficients of a guided filter (He and Sun, "Fast Guided Filter") over stops, weighted at edges against halos.
//! Applied to the photo itself, edges are its own, and it gets the same light in every size.
//!
//! An area that is dark without any difference in it, such as an outline against the sky, the sky of a night or a
//! backdrop, has nothing to show but noise and stays as it is.
#![expect(clippy::cast_precision_loss, reason = "the cells of a small map")]

use crate::grid::{Means, blurred, cells_of, dot, light_of_8, light_of_16, luminance_of, row_of, sides, smooth, stops};
use crate::space::Space;

/// The longer side of the map.
const SIDE: usize = 256;
/// The areas are about this part of the longer side.
const AREA: usize = 14;
/// Differences below this, in stops squared, are detail and make no areas of their own.
const DETAIL: f32 = 0.35;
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

/// What a photo has where, for [`LocalLight`](crate::LocalLight).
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
    luminance: [f32; 3],
    means: Means<1>,
}

impl Survey {
    /// For a photo of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32), space: Space) -> Self {
        let full = sides(full);
        Self { luminance: luminance_of(space), means: Means::new(full, cells_of(full, SIDE)) }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        light_of_8(pixels).for_each(|light| self.add(light));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        light_of_16(pixels).for_each(|light| self.add(light));
    }

    fn add(&mut self, light: [f32; 3]) {
        self.means.add([dot(self.luminance, light)]);
    }

    /// The map, once all pixels were added.
    #[must_use]
    pub fn map(self) -> LightMap {
        let size = self.means.size();
        let lights: Vec<f32> = self.means.done().into_iter().map(|[light]| stops(light)).collect();
        LightMap::of(&lights, size)
    }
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
    pub(crate) fn row(&self, row: usize, rows: usize) -> Vec<[f32; 3]> {
        row_of(&self.cells, (self.width, self.height), row, rows)
    }
}

/// How many stops a pixel gets that is `off` from an area of the light `area`, of which `open` has something to show.
pub fn change(area: f32, off: f32, open: f32) -> f32 {
    let lift = LIFT * smooth(-area / DEEP) * (1.0 - smooth((-area - DEEP) / FADE));
    (lift + RELIEF * off.clamp(-1.5, 1.5)) * open - HOLD * smooth(area / HIGH)
}
