//! Darker or brighter corners of a finished picture, after all else and by where a pixel is in what the crop leaves.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use elea_protocol::{MAX_AMOUNT, Vignette};

use crate::grid::{sides, smooth};

/// How much darker or brighter the corners get at most.
const DEPTH: f32 = 0.8;
/// How far from the middle its edge lies at both ends of the slider, where the corners are at 1.
const NEAR: f32 = 0.35;
const FAR: f32 = 1.05;
/// How far its edge reaches both ways at both ends of the slider.
const HARD: f32 = 0.02;
const SOFT: f32 = 0.7;
/// How much more than for an ellipse the power is that makes it a rectangle.
const SQUARE: f32 = 6.0;
/// Steps of the table over how far a pixel is from the middle.
const STEPS: usize = 4096;

/// The corners of a picture that is `full` pixels across and down.
#[derive(Debug)]
pub struct Corners {
    width: usize,
    /// What each column and each row adds to the power of the distance from the middle, which is 1 in a corner.
    columns: Vec<f32>,
    rows: Vec<f32>,
    /// How much a pixel changes, by the root of that sum.
    parts: Vec<f32>,
    brighter: bool,
}

/// The numbers a vignette is drawn with, for drawing on a graphics card: a pixel that is `x` and `y` from the middle of
/// the picture, 1 at its edges, is `(across * |x|^power + down * |y|^power)^(1 / power)` far from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub across: f32,
    pub down: f32,
    pub power: f32,
    /// Where the change starts and where it is whole.
    pub from: f32,
    pub to: f32,
    /// How much of a pixel goes at most, or of what it lacks to white comes to it when that is below 0.
    pub depth: f32,
}

impl Shape {
    /// For a picture that is `width` to `height`.
    #[must_use]
    pub fn new(vignette: &Vignette, width: f32, height: f32) -> Self {
        let [amount, midpoint, feather, roundness] =
            [vignette.amount, vignette.midpoint, vignette.feather, vignette.roundness]
                .map(|value| (value / MAX_AMOUNT) as f32);
        let round = roundness.max(0.0);
        let side = |side: f32| 1.0 + (side / width.max(height) - 1.0) * round;
        let power = 2.0 + SQUARE * (-roundness).max(0.0);
        let (across, down) = (side(width).powf(power), side(height).powf(power));
        let (edge, reach) = (NEAR + (FAR - NEAR) * midpoint, HARD + (SOFT - HARD) * feather);
        let whole = across + down;
        Self {
            across: across / whole,
            down: down / whole,
            power,
            from: edge - reach,
            to: edge + reach,
            depth: -DEPTH * amount,
        }
    }

    fn part(&self, sum: f32) -> f32 {
        self.depth.abs() * smooth((sum.powf(1.0 / self.power) - self.from) / (self.to - self.from))
    }
}

impl Corners {
    /// `None` when there is nothing to change.
    #[must_use]
    pub fn new(vignette: &Vignette, full: (u32, u32)) -> Option<Self> {
        if vignette.amount == 0.0 {
            return None;
        }
        let (width, height) = sides(full);
        let shape = Shape::new(vignette, width as f32, height as f32);
        let line = |side: usize, weight: f32| {
            let place = |at: usize| (((at as f32 + 0.5) / side as f32) * 2.0 - 1.0).abs();
            (0..side).map(|at| weight * place(at).powf(shape.power)).collect()
        };
        Some(Self {
            width,
            columns: line(width, shape.across),
            rows: line(height, shape.down),
            // One more than there are steps, to mix the last one with.
            parts: (0..=STEPS + 1).map(|step| shape.part((step as f32 / STEPS as f32).powi(2))).collect(),
            brighter: shape.depth < 0.0,
        })
    }

    /// Changes pixels of `channels` channels of 8 bits, of which the first three are red, green and blue. `first` is the
    /// place of the first pixel in the picture, counted row by row.
    pub fn apply_8(&self, pixels: &mut [u8], channels: usize, first: usize) {
        for (index, pixel) in (first..).zip(pixels.chunks_exact_mut(channels)) {
            let part = self.part(index);
            pixel[..3].iter_mut().for_each(|channel| *channel = self.changed(*channel, part));
        }
    }

    /// Changes pixels of 16 bits per channel, red, green and blue in turn, that hold whole steps of 8 bits, as
    /// [`Lut::apply_16`](crate::Lut::apply_16) leaves them.
    pub fn apply_16(&self, pixels: &mut [u8], first: usize) {
        for (index, pixel) in (first..).zip(pixels.as_chunks_mut::<6>().0) {
            let part = self.part(index);
            pixel.as_chunks_mut::<2>().0.iter_mut().for_each(|channel| *channel = [self.changed(channel[0], part); 2]);
        }
    }

    /// How much of each pixel the change takes, in 255 steps, for laying black or white over the picture.
    #[must_use]
    pub fn veil(&self) -> Vec<u8> {
        (0..self.width * self.rows.len()).map(|index| (self.part(index) * 255.0 + 0.5) as u8).collect()
    }

    fn part(&self, index: usize) -> f32 {
        let place = (self.columns[index % self.width] + self.rows[index / self.width]).min(1.0).sqrt() * STEPS as f32;
        let step = place as usize;
        self.parts[step] + (self.parts[step + 1] - self.parts[step]) * place.fract()
    }

    fn changed(&self, channel: u8, part: f32) -> u8 {
        let channel = f32::from(channel);
        let goal = if self.brighter { 255.0 } else { 0.0 };
        (channel + (goal - channel) * part + 0.5) as u8
    }
}
