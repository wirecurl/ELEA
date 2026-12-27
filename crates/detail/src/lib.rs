//! Noise reduction and sharpening of a photo.
//!
//! Both work on the numbers of the file, from 0 to 255: on its light, `0.299 r + 0.587 g + 0.114 b`, and on its colour,
//! which is how far red and blue are from the light, at half the size. In this order:
//!
//! 1. **Noise.** What is not larger than noise goes. That is told in blocks of 8 x 8 pixels that overlap, by their
//!    frequencies: grain is weak in all of them, while a hair or an edge is strong in few. The light is looked at twice,
//!    the second time with the first result as the measure, which spares fine structures. Coarse noise goes in a copy of
//!    half the size, the same way. Dark parts have more noise than bright ones, and so more is taken there: else dark
//!    skin would keep more of it than light skin.
//! 2. **Sharpness.** The light, less a blurred copy of it, is laid over it again. That fades out where there is little
//!    contrast, such as in skin and sky, and goes only a little beyond the brightest and the darkest neighbour, so edges
//!    get no halo. The colour stays, so they get no coloured rim either.
//!
//! Amounts are the same for every photo and do not go by what is in it. In a smaller copy of the photo they are less, as
//! noise and small details are weaker there: about what the photo shows when it is made smaller afterwards.
//!
//! Any part of a photo can be drawn alone and comes out as in the whole, with the same bits, if it is read with what
//! [`Detail::needed`] says.
//!
//! `cases.json` beside this crate's manifest holds what becomes of a made picture.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in a picture, far below where a number gets inexact, and colours"
)]

mod blocks;
mod noise;
mod planes;
mod sharpen;

use std::ops::Range;

use noise::{Noise, clean};
use planes::Plane;
use sharpen::Sharpening;

/// The ends of the radius of sharpening, in pixels of the file.
pub const RADII: [f64; 2] = [0.5, 3.0];
/// The largest value of all other amounts.
pub const MAX_AMOUNT: f64 = 100.0;

/// Parts of a photo that are drawn alone begin at multiples of this: the distance after which the blocks lie alike in all
/// sizes.
const GRID: usize = 16;

/// What the largest amounts take: noise of so many of 255 steps in a pixel of the file.
const MOST_NOISE: f64 = 20.0;
const MOST_COLOR_NOISE: f64 = 17.0;
/// Phones need little and high sensitivities much, so amounts begin slowly.
const SLOWNESS: f64 = 1.7;
/// How noise gets less in a copy, as a power of its size. White noise would have 1.
const LESS_NOISE: f64 = 0.6;

/// The amounts of a photo, as its sliders have them. Those that are out of range count as the closest one that is not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amounts {
    /// 0 to 100.
    pub sharpness: f64,
    /// How wide the edges are that get sharper, in pixels of the file: 0.5 to 3.
    pub radius: f64,
    /// How much contrast an area needs to get sharper, 0 to 100.
    pub protection: f64,
    /// How much noise goes from the light, 0 to 100.
    pub noise: f64,
    /// The same for the colour.
    pub color_noise: f64,
}

/// The number of a colour in one channel.
pub trait Channel: Copy {
    /// From 0 to 255.
    fn to_step(self) -> f32;
    /// The closest there is.
    fn of_step(step: f32) -> Self;
}

impl Channel for u8 {
    fn to_step(self) -> f32 {
        f32::from(self)
    }

    fn of_step(step: f32) -> Self {
        // A cast ends at the limits of the type.
        (step + 0.5) as Self
    }
}

impl Channel for u16 {
    fn to_step(self) -> f32 {
        f32::from(self) / 257.0
    }

    fn of_step(step: f32) -> Self {
        (step * 257.0 + 0.5) as Self
    }
}

/// Noise reduction and sharpening with the amounts of a photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Detail {
    noise: Option<Noise>,
    color_noise: Option<Noise>,
    sharpening: Option<Sharpening>,
}

impl Detail {
    /// For a copy of the photo that is `scale` times as large as its file, at most 1. `None` when nothing changes.
    #[must_use]
    pub fn new(amounts: &Amounts, scale: f64) -> Option<Self> {
        let scale = within(scale, [0.0, 1.0]);
        let part = |amount: f64| within(amount, [0.0, MAX_AMOUNT]) / MAX_AMOUNT;
        let sigma = |amount: f64, most: f64| (most * part(amount).powf(SLOWNESS) * scale.powf(LESS_NOISE)) as f32;
        let detail = Self {
            noise: Noise::of_light(sigma(amounts.noise, MOST_NOISE)),
            color_noise: Noise::of_color(sigma(amounts.color_noise, MOST_COLOR_NOISE)),
            sharpening: Sharpening::new(
                part(amounts.sharpness),
                within(amounts.radius, RADII),
                part(amounts.protection),
                scale,
            ),
        };
        let does_something = detail.noise.is_some() || detail.color_noise.is_some() || detail.sharpening.is_some();
        does_something.then_some(detail)
    }

    /// The columns to read for the columns `part` of a photo that is `side` pixels wide, or the rows for some of its
    /// rows.
    #[must_use]
    pub fn needed(&self, part: Range<usize>, side: usize) -> Range<usize> {
        let around = self.around();
        let start = part.start.saturating_sub(around);
        start - start % GRID..part.end.saturating_add(around).min(side)
    }

    /// The pixels of `width` columns with less noise and sharper. Those at an edge that is not one of the photo are
    /// only right for [as many](Self::needed) further in.
    #[must_use]
    pub fn draw<C: Channel>(&self, pixels: &[[C; 3]], width: usize) -> Vec<[C; 3]> {
        let mut steps: Vec<_> = pixels.iter().map(|pixel| pixel.map(C::to_step)).collect();
        self.change(&mut steps, width);
        steps.into_iter().map(|pixel| pixel.map(C::of_step)).collect()
    }

    /// Not generic, so that it is made fast in this crate whatever the crates that use it are built like.
    fn change(&self, pixels: &mut [[f32; 3]], width: usize) {
        let height = pixels.len().checked_div(width).unwrap_or(0);
        if height == 0 {
            return;
        }
        let before = Plane::new(width, height, pixels.iter().map(light).collect());
        let color = self.color_noise.as_ref().map(|noise| noise::ColorChange::new(pixels, &before, noise));
        let mut after = match &self.noise {
            Some(noise) => {
                let [cleaned] = clean([before.clone()], &before, noise);
                cleaned
            }
            None => before.clone(),
        };
        if let Some(sharpening) = &self.sharpening {
            sharpening.apply(&mut after);
        }
        for (row, line) in pixels.chunks_exact_mut(width).enumerate() {
            let lights = before.row(row).iter().zip(after.row(row));
            for (column, (pixel, (before, after))) in line.iter_mut().zip(lights).enumerate() {
                let off = [pixel[0] - before, pixel[2] - before];
                let [red, blue] = color.as_ref().map_or([0.0; 2], |color| color.at(column, row, off));
                // The colour changes without the light.
                let green = -(LIGHT[0] * red + LIGHT[2] * blue) / LIGHT[1];
                for (value, color) in pixel.iter_mut().zip([red, green, blue]) {
                    *value += after - before + color;
                }
            }
        }
    }

    fn around(&self) -> usize {
        let noise = if self.noise.is_some() { noise::AROUND_LIGHT } else { 0 };
        let light = noise + self.sharpening.as_ref().map_or(0, Sharpening::around);
        light.max(if self.color_noise.is_some() { noise::AROUND_COLOR } else { 0 })
    }
}

/// What of each channel the light is.
const LIGHT: [f32; 3] = [0.299, 0.587, 0.114];

fn light([red, green, blue]: &[f32; 3]) -> f32 {
    LIGHT[0] * red + LIGHT[1] * green + LIGHT[2] * blue
}

/// The value closest to this one; the least for no number.
fn within(value: f64, [low, high]: [f64; 2]) -> f64 {
    // Unlike `clamp`, which keeps what is no number.
    value.max(low).min(high)
}
