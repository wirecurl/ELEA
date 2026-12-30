//! The means of light and picture in small areas of a photo, to learn from what the camera did.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture, small and none below 0"
)]

use super::Sample;
use crate::grid::{Means, cells_of, lights, sides};
use crate::space::encode;

/// Collects a photo and its light by area. Both may have any number of pixels.
#[derive(Debug)]
pub struct Areas {
    size: (usize, usize),
    /// The light of each channel, and how many pixels it is of.
    light: Vec<[f64; 4]>,
    shown: Means<3>,
    decoded: Vec<f32>,
}

impl Areas {
    /// For a picture of `size` pixels, in at most `most` areas along its longer side.
    #[must_use]
    pub fn new(size: (u32, u32), most: usize) -> Self {
        let full = sides(size);
        let size = cells_of(full, most);
        Self { size, light: vec![[0.0; 4]; size.0 * size.1], shown: Means::new(full, size), decoded: lights(u16::MAX) }
    }

    /// Adds light of the sensor and where the picture shows it, as in [`Sample::place`].
    pub fn see(&mut self, place: [f64; 2], light: [f32; 3]) {
        let long = self.size.0.max(self.size.1) as f64 / 2.0;
        let [column, row] = [(place[0], self.size.0), (place[1], self.size.1)]
            .map(|(at, side)| (at * long + side as f64 / 2.0).floor());
        if column < 0.0 || row < 0.0 || column >= self.size.0 as f64 || row >= self.size.1 as f64 {
            return;
        }
        let [red, green, blue] = light.map(f64::from);
        let cell = &mut self.light[row as usize * self.size.0 + column as usize];
        cell.iter_mut().zip([red, green, blue, 1.0]).for_each(|(sum, value)| *sum += value);
    }

    /// Adds the next pixel of the picture, row by row, encoded in 16 bits.
    pub fn show(&mut self, color: [u16; 3]) {
        self.shown.add(color.map(|channel| self.decoded[usize::from(channel)]));
    }

    /// One place for each area that light was seen in, once all of the photo was added.
    #[must_use]
    pub fn samples(self) -> Vec<Sample> {
        let (width, height) = self.size;
        let half = width.max(height) as f64 / 2.0;
        // An area that reaches over the rim of the sensor would tell of another part of it than the picture does.
        let least = 0.75 * self.light.iter().map(|[.., count]| count).sum::<f64>() / self.light.len() as f64;
        let shown = self.shown.done();
        let areas = self.light.iter().zip(shown).enumerate().filter(|(_, ([.., count], _))| *count >= least.max(1.0));
        areas
            .map(|(index, ([red, green, blue, count], shown))| Sample {
                light: [red, green, blue].map(|sum| sum / count),
                shown: shown.map(|light| encode(f64::from(light))),
                place: [
                    ((index % width) as f64 + 0.5 - width as f64 / 2.0) / half,
                    ((index / width) as f64 + 0.5 - height as f64 / 2.0) / half,
                ],
            })
            .collect()
    }
}
