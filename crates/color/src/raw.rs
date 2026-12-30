//! Photos made from the light on the sensor instead of from the camera's picture.
//!
//! The light comes as balanced channels of the camera, 1 where the last of them is full, and [`coded`], so that its steps
//! are as fine in shadows as in bright light. With 8 bits they show in skies unless noise of one step hides them.
//!
//! A [`Rendering`] tells what the camera made of it: a matrix, one curve for all channels and a small table of what these
//! leave. White balance and a darker exposure go in front of all that, where they are what they would have been at the
//! camera. Everything else works on the picture that comes out, as it does without the light.

mod fill;
mod fit;

use std::sync::Arc;

use elea_protocol::{Adjustments, PROCESS};

pub use fill::{FullMap, FullSurvey};
pub use fit::{Miss, Sample};

use crate::color::smooth;
use crate::cube::{Cube, cell};
use crate::develop::{Develop, UnknownLook, gain};
use crate::space::{Matrix, Rgb, Space, apply, decode, dot, encode, inverse, product};

/// The most light there is where the sensor was full, a guess by what is around it.
pub const MOST_LIGHT: f64 = 4.0;
/// Below this light the code is straight, above it a logarithm.
const DARK: f64 = 1.0 / 256.0;

/// The knots of the curve: the binary logarithm of the light of the first, and how far they are apart.
const FIRST: f64 = -13.0;
const APART: f64 = 0.5;
const KNOTS: usize = 30;
/// The place of the last knot.
const LAST: f64 = 29.0;
/// The samples along each side of the table.
const SIDE: usize = 5;

/// From which encoded light on a colour is close to white.
const NEAR_WHITE: f64 = 0.7;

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

/// What a camera made of the light of one photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendering {
    /// From light of the sensor to linear sRGB, as the maker measured it. Tells what white balance does.
    camera: Matrix,
    /// From light of the sensor to that which the curve bends.
    matrix: Matrix,
    /// How much brighter the camera made the rim, as natural logarithms by the second and the fourth power of the
    /// distance from the middle.
    rim: [f64; 2],
    curve: [f64; KNOTS],
    /// What is added to the encoded colour that comes out, red changing first.
    table: Vec<Rgb>,
}

impl Rendering {
    /// What the light at a place is multiplied by, the place as in [`Sample`]. It goes in front of [`coded`], as nothing
    /// that follows knows where a pixel is.
    #[must_use]
    pub fn rim(&self, place: [f64; 2]) -> f64 {
        rim(self.rim, squared(place))
    }

    fn added(&self, color: Rgb) -> Rgb {
        let more = corners(color).map(|(corner, weight)| self.table[corner].map(|value| value * weight));
        [0, 1, 2].map(|channel| (color[channel] + more.iter().map(|more| more[channel]).sum::<f64>()).clamp(0.0, 1.0))
    }
}

/// The samples of the table around an encoded colour and what each counts, those of the tetrahedron it lies in.
fn corners(color: Rgb) -> [(usize, f64); 4] {
    const LAST: f64 = 4.0;
    let cells = color.map(|channel| cell(channel * LAST, SIDE));
    let start = cells[0].0 + SIDE * (cells[1].0 + SIDE * cells[2].0);
    let mut axes = [(cells[0].1, 1), (cells[1].1, SIDE), (cells[2].1, SIDE * SIDE)];
    axes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let [(first, one), (second, two), (third, three)] = axes;
    [
        (start, 1.0 - first),
        (start + one, first - second),
        (start + one + two, second - third),
        (start + one + two + three, third),
    ]
}

/// The square of the distance from the middle.
fn squared([x, y]: [f64; 2]) -> f64 {
    x * x + y * y
}

fn rim([second, fourth]: [f64; 2], square: f64) -> f64 {
    (square * (second + square * fourth)).exp()
}

/// The settings as a function of coded light.
#[derive(Debug, Clone)]
pub struct RawDevelop<'a> {
    rendering: &'a Rendering,
    matrix: Matrix,
    /// What a darker exposure multiplies light by.
    darker: Option<f64>,
    develop: Develop,
    space: Space,
}

impl<'a> RawDevelop<'a> {
    /// `space` is that of the picture `rendering` was fitted to. `imported` is as for [`Develop::new`].
    pub fn new(
        rendering: &'a Rendering,
        space: Space,
        adjustments: &Adjustments,
        imported: Option<Arc<Cube>>,
    ) -> Result<Self, UnknownLook> {
        // Brighter light has nothing to show that the picture has not, and Elea's way there is kinder to skin than that of
        // a camera.
        let after = Adjustments {
            exposure: adjustments.exposure.max(0.0),
            process: Some(PROCESS),
            temperature: 0.0,
            tint: 0.0,
            ..adjustments.clone()
        };
        let matrix = match gain(adjustments, 0.0) {
            Some(gain) => {
                let to_working = product(&Space::Srgb.to_working(), &rendering.camera);
                product(&rendering.matrix, &product(&inverse(&to_working), &product(&gain, &to_working)))
            }
            None => rendering.matrix,
        };
        Ok(Self {
            rendering,
            matrix,
            darker: (adjustments.exposure < 0.0).then(|| adjustments.exposure.exp2()),
            develop: Develop::new(&after, imported)?,
            space,
        })
    }

    /// From coded light to an encoded colour of the space.
    pub fn function(&self) -> impl Fn(Rgb) -> Rgb + '_ {
        let develop = self.develop.in_space(self.space);
        move |code| develop(self.shown(apply(&self.matrix, code.map(uncoded))))
    }

    /// What the camera makes of light, encoded.
    fn shown(&self, light: Rgb) -> Rgb {
        let through = |light: Rgb| {
            self.rendering.added(light.map(|channel| curved(&self.rendering.curve, channel).clamp(0.0, 1.0)))
        };
        let before = through(light);
        let Some(gain) = self.darker else { return before };
        let now = through(light.map(|channel| channel * gain));
        let high = before.into_iter().fold(0.0, f64::max);
        let [before, now] = [before, now].map(|color| color.map(decode));
        let [was, is] = [before, now].map(|color| dot(self.space.luminance(), color));
        if was <= 0.0 || is <= 0.0 {
            return now.map(encode);
        }
        // Where the camera was close to white it lost colour, which the light still has. All other colours are as it
        // showed them.
        let part = smooth((high - NEAR_WHITE) / (1.0 - NEAR_WHITE));
        // The curve of a camera swallows light in the shadows, and dark skin would get darker than by these stops.
        let luminance = is.max(was * gain);
        [0, 1, 2].map(|channel| {
            encode(luminance * (before[channel] / was * (1.0 - part) + now[channel] / is * part)).min(1.0)
        })
    }
}

/// The curve between its knots.
fn curved(curve: &[f64; KNOTS], light: f64) -> f64 {
    if light <= FIRST.exp2() {
        // Down to 0 with the light.
        return curve[0] * light.max(0.0) / FIRST.exp2();
    }
    let (knot, part) = cell(((light.log2() - FIRST) / APART).min(LAST), KNOTS);
    curve[knot] + (curve[knot + 1] - curve[knot]) * part
}
