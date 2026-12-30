//! Pupils that throw the light of a flash back and are red.
//!
//! Where one is, is [found](crate::find_eye) once and kept, so a photo looks as it did whatever becomes of the search.
//! Drawing it looks at nothing but the pixel itself:
//!
//! 1. How much a pixel glows is `(r + 0.02) / (max(g, b) + 0.02)`, all of them from 0 to 1 as the file has them.
//! 2. Up to `least` it stays as it is. What glows more loses the red that is too much for that, so no rim is left, and
//!    gets dark the more it glows, smoothly and fully from 0.45 times more on, so an iris that glows a little stays.
//! 3. Dark is red as the mean of green and blue, and all of them two thirds as bright: a glint has no colour and stays.
//! 4. All that counts fully within the circle, and fades to nothing over the last fifth of its radius.

use crate::heal::{area_of, smooth};
use crate::photo::{Area, Rgb};
use crate::{EDGE, Place, is_inside, sides};

/// The most eyes of a photo.
pub const MAX_EYES: usize = 100;
/// The least and the largest radius of what is drawn of one.
pub const EYE_RADII: [f64; 2] = [0.0002, 0.05];
/// The least and the largest amount of glow from which on something may change.
pub const LEAST: [f64; 2] = [0.1, 20.0];

/// Keeps what is almost black from being red.
pub const DARK: f32 = 0.02;
/// How much more than the least glow is fully dark, in parts of it.
const RISE: f32 = 0.45;
/// On how much of the way from its edge to its middle the circle fades.
const FADE: f32 = 0.2;
/// How bright a pupil is of what its green and blue say.
const BRIGHTNESS: f32 = 0.66;

/// A red pupil.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    pub at: Place,
    pub radius: f64,
    /// What glows no more than this stays as it is.
    pub least: f64,
}

/// Whether these may be the eyes of a photo of `size` pixels as displayed.
#[must_use]
pub fn are_valid_eyes(eyes: &[Eye], size: (u32, u32)) -> bool {
    // Comparisons with NaN are false, so none gets past these.
    let is_valid = |eye: &Eye| {
        (EYE_RADII[0]..=EYE_RADII[1]).contains(&eye.radius)
            && (LEAST[0]..=LEAST[1]).contains(&eye.least)
            && is_inside(eye.at, sides(size), EDGE)
    };
    eyes.len() <= MAX_EYES && eyes.iter().all(is_valid)
}

impl Eye {
    /// The pixels of a photo of `size` that it may change.
    #[must_use]
    pub fn area(&self, size: (u32, u32)) -> Area {
        let long = f64::from(size.0.max(size.1));
        let [low, high] = [-self.radius, self.radius].map(|by| self.at.map(|at| at + by));
        area_of([low, high], long, Area::whole(size))
    }
}

/// Darkens the pupils in the pixels of an `area` of a photo of `size`, which may have been healed before.
pub fn darken(eyes: &[Eye], size: (u32, u32), area: Area, pixels: &mut [Rgb]) {
    let long = f64::from(size.0.max(size.1));
    for eye in eyes {
        let part = eye.area(size).within(area);
        if part.is_empty() {
            continue;
        }
        let places = (part.top..part.bottom).flat_map(|row| (part.left..part.right).map(move |column| (column, row)));
        for ((column, row), index) in places.zip(area.indices(part)) {
            let place = [column, row].map(|at| (f64::from(at) + 0.5) / long);
            let far = ((place[0] - eye.at[0]).hypot(place[1] - eye.at[1]) / eye.radius) as f32;
            if let Some(pixel) = pixels.get_mut(index).filter(|_| far < 1.0) {
                *pixel = eye.darkened(*pixel, smooth((1.0 - far) / FADE));
            }
        }
    }
}

impl Eye {
    fn darkened(&self, pixel: Rgb, part: f32) -> Rgb {
        let color = pixel.map(|value| f32::from(value) / 65535.0);
        let least = self.least as f32;
        let more = glow(color) / least - 1.0;
        if part <= 0.0 || more <= 0.0 {
            return pixel;
        }
        let [_, green, blue] = color;
        let pale = [least * (green.max(blue) + DARK) - DARK, green, blue];
        let dark = [f32::midpoint(green, blue), green, blue].map(|value| value * BRIGHTNESS);
        let depth = smooth(more / RISE);
        std::array::from_fn(|channel| {
            let new = pale[channel] + depth * (dark[channel] - pale[channel]);
            let value = color[channel] + part * (new - color[channel]);
            (value * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16
        })
    }
}

/// How red a colour is.
pub fn glow([red, green, blue]: [f32; 3]) -> f32 {
    (red + DARK) / (green.max(blue) + DARK)
}
