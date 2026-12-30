//! Photos made from the light on the sensor instead of from the camera's picture.
//!
//! The light comes as balanced channels of the camera, 1 where the last of them is full, and [`coded`], so that its steps
//! are as fine in shadows as in bright light. With 8 bits they show in skies unless noise of one step hides them.

mod fill;

pub use fill::{FullMap, FullSurvey};

/// The most light there is where the sensor was full, a guess by what is around it.
pub const MOST_LIGHT: f64 = 4.0;
/// Below this light the code is straight, above it a logarithm.
const DARK: f64 = 1.0 / 256.0;

/// Light as a number from 0 to 1.
#[must_use]
pub fn coded(light: f64) -> f64 {
    (light.clamp(0.0, MOST_LIGHT) / DARK).ln_1p() / (MOST_LIGHT / DARK).ln_1p()
}

/// The light a number stands for.
#[must_use]
pub fn uncoded(code: f64) -> f64 {
    (code * (MOST_LIGHT / DARK).ln_1p()).exp_m1() * DARK
}
