//! Tables over linear light that are as fine in the dark as the curve of sRGB is steep there.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in a table, none of them negative"
)]

use crate::space::encode;

/// Steps over the root of light.
const STEPS: usize = 16_384;

/// What a function makes of light from 0 to 1.
#[derive(Debug, Clone)]
pub struct Roots(Vec<f32>);

impl Roots {
    pub fn of(function: impl Fn(f64) -> f64) -> Self {
        // One more than is ever looked up, so that there is always a next one.
        Self((0..=STEPS + 1).map(|step| function((step as f64 / STEPS as f64).powi(2)) as f32).collect())
    }

    /// The number of a channel of 16 bits.
    pub fn encoding() -> Self {
        Self::of(|light| encode(light) * f64::from(u16::MAX))
    }

    /// For light beyond the ends, what is at the end.
    pub fn at(&self, light: f32) -> f32 {
        let place = light.clamp(0.0, 1.0).sqrt() * STEPS as f32;
        let step = place as usize;
        self.0[step] + (self.0[step + 1] - self.0[step]) * (place - step as f32)
    }
}
