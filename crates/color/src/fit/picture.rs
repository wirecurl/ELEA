//! A photo as a few hundred colours, enough to judge what settings make of it.

use std::collections::BTreeMap;
use std::sync::Arc;

use elea_protocol::Adjustments;

use crate::base::Base;
use crate::color::oklab;
use crate::cube::Cube;
use crate::develop::{Develop, UnknownLook};
use crate::space::{Rgb, Space, apply, decode, encode};

/// The most samples along the longer side.
const GRID: usize = 128;
/// Samples are taken from the photo as if its longer side had this many pixels, so noise does not count as contrast.
const DETAIL: usize = 512;
/// How close colours are that count as one, in Oklab.
const NEAR: f64 = 0.03;
/// What a corner counts for against the middle.
const CORNER: f64 = 0.6;
const BLACK: u8 = 1;
const WHITE: u8 = 254;

/// The colours of a photo with how much of it they cover.
#[derive(Debug, Clone, Default)]
pub struct Picture {
    pub(super) samples: Vec<Sample>,
    pub(super) base: Base,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Sample {
    /// Encoded sRGB.
    pub color: Rgb,
    /// All of a picture add up to 1.
    pub weight: f64,
    /// Pure black or white: a frame, a cut-out or light that was lost. It says nothing about how bright the photo is.
    pub end: bool,
}

impl Picture {
    /// Reads pixels of sRGB with 8 bits per channel, `width` in a row. A few hundred thousand of them are plenty.
    #[must_use]
    pub fn new(pixels: &[u8], width: usize) -> Self {
        let pixels = pixels.as_chunks::<3>().0;
        let Some(height) = pixels.len().checked_div(width).filter(|height| *height > 0) else {
            return Self::default();
        };
        let light: Vec<f64> = (0..=u8::MAX).map(|level| decode(f64::from(level) / 255.0)).collect();
        let long = width.max(height);
        let (step, patch) = (long.div_ceil(GRID), (long / DETAIL).max(1));
        let mut found: BTreeMap<_, (Rgb, f64)> = BTreeMap::new();
        for top in (0..height).step_by(step) {
            for left in (0..width).step_by(step) {
                let (mut sum, mut count) = ([0.0; 3], 0.0);
                let mut ends = [true; 2];
                for row in top..(top + patch).min(height) {
                    for pixel in &pixels[row * width + left..row * width + (left + patch).min(width)] {
                        count += 1.0;
                        ends[0] &= pixel.iter().all(|channel| *channel <= BLACK);
                        ends[1] &= pixel.iter().all(|channel| *channel >= WHITE);
                        for (sum, channel) in sum.iter_mut().zip(pixel) {
                            *sum += light[usize::from(*channel)];
                        }
                    }
                }
                let color = sum.map(|channel| encode(channel / count));
                let weight = centred(left, width) * centred(top, height);
                let entry = found.entry((ends[0] || ends[1], place(color))).or_insert(([0.0; 3], 0.0));
                entry.1 += weight;
                for (sum, channel) in entry.0.iter_mut().zip(color) {
                    *sum += channel * weight;
                }
            }
        }
        let whole: f64 = found.values().map(|(_, weight)| weight).sum();
        let samples = found
            .into_iter()
            .map(|((end, _), (sum, weight))| Sample {
                color: sum.map(|channel| channel / weight),
                weight: weight / whole,
                end,
            })
            .collect();
        Self { samples, base: Base::Picture }
    }

    /// The same photo for an edit that starts from the sensor data. What a darker exposure and white balance make of the
    /// light is judged by the picture all the same; they differ little where a photo is about right.
    #[must_use]
    pub fn with_light(self) -> Self {
        Self { base: Base::Light, ..self }
    }

    pub(super) fn develop(&self, settings: &Adjustments, imported: Option<Arc<Cube>>) -> Result<Develop, UnknownLook> {
        Develop::new(&self.base.acting(settings), imported)
    }
}

/// Lightness and colour of encoded sRGB.
pub(super) fn lab(color: Rgb) -> Rgb {
    oklab(apply(&Space::Srgb.to_working(), color.map(decode)))
}

#[expect(clippy::cast_possible_truncation, reason = "a colour is a few dozen steps from grey")]
fn place(color: Rgb) -> [i32; 3] {
    lab(color).map(|axis| (axis / NEAR).round() as i32)
}

/// What a row or column counts for: 1 in the middle, less towards the edges.
#[expect(clippy::cast_precision_loss, reason = "a photo has fewer pixels along a side than f64 can count")]
fn centred(at: usize, of: usize) -> f64 {
    let from_middle = ((at as f64 + 0.5) / of as f64 - 0.5) * 2.0;
    1.0 - (1.0 - CORNER.sqrt()) * from_middle * from_middle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_gathered_by_how_much_they_cover() {
        // The upper half dark, the lower half bright, so both are as far from the middle.
        let pixels: Vec<u8> = (0..64 * 64).flat_map(|at| if at < 64 * 32 { [40; 3] } else { [200; 3] }).collect();
        let samples = Picture::new(&pixels, 64).samples;
        assert_eq!(samples.len(), 2);
        for (sample, level) in samples.iter().zip([40.0, 200.0]) {
            assert!((sample.weight - 0.5).abs() < 1e-9 && !sample.end, "{sample:?}");
            assert!(sample.color.iter().all(|channel| (channel * 255.0 - level).abs() < 1e-6), "{sample:?}");
        }
    }

    #[test]
    fn a_large_photo_is_read_as_a_small_one() {
        let scene = |side: usize| -> Vec<u8> {
            (0..side * side).flat_map(|at| if at % side < side / 4 { [90, 60, 40] } else { [140, 170, 210] }).collect()
        };
        let (large, small) = (Picture::new(&scene(1200), 1200).samples, Picture::new(&scene(120), 120).samples);
        assert_eq!(large.len(), small.len());
        for (large, small) in large.iter().zip(&small) {
            assert!((large.weight - small.weight).abs() < 0.01, "{large:?} {small:?}");
        }
    }

    #[test]
    fn only_pure_black_and_white_are_ends() {
        let end = |color: [u8; 3]| Picture::new(&color.repeat(64), 8).samples[0].end;
        assert!(end([0; 3]) && end([1; 3]) && end([255; 3]) && end([254; 3]));
        assert!(!end([2; 3]) && !end([255, 255, 240]) && !end([0, 0, 9]) && !end([128; 3]));
    }

    #[test]
    fn what_is_no_picture_has_no_samples() {
        for (pixels, width) in [(vec![], 4), (vec![1, 2], 1), (vec![9; 30], 0), (vec![9; 30], 11)] {
            assert_eq!(Picture::new(&pixels, width).samples, []);
        }
    }
}
