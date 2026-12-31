//! Photos made from the light on the sensor instead of from the camera's picture.
//!
//! The light comes as balanced channels of the camera, 1 where the last of them is full, and [`coded`], so that its steps
//! are as fine in shadows as in bright light. With 8 bits they show in skies unless noise of one step hides them.
//!
//! A [`Rendering`] tells what the camera made of it: a matrix, one curve for all channels and a small table of what these
//! leave. White balance and a darker exposure go in front of all that, where they are what they would have been at the
//! camera, and the camera's picture is changed by as much as what comes out ([`Relight`]). Everything else works on the
//! picture as it does without the light.

mod areas;
mod fill;
mod fit;

use elea_protocol::{Adjustments, Mask};
use serde::{Deserialize, Serialize};

pub use areas::Areas;
pub use fill::{FullMap, FullSurvey};
pub use fit::{Miss, Sample};

use crate::base::Base;
use crate::color::smooth;
use crate::cube::cell;
use crate::develop::gain;
use crate::lut::Lut;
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
const NEAR_WHITE: f64 = 0.85;
/// More than the curve of any camera draws two channels apart. Without an end, next to no colour would become one.
const STEEPEST: f64 = 3.0;
/// From which encoded light on the curves of cameras bend towards white.
const SHOULDER: f64 = 0.6;
/// Added to linear light before it is compared: where there is next to none, its noise tells nothing.
const LEAST: f32 = 0.002;
/// More than any setting asks of light that is more than noise.
const MOST_CHANGE: f64 = 16.0;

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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Stored")]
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

/// A [`Rendering`] as it is kept, whose table may have any length.
#[derive(Deserialize)]
struct Stored {
    camera: Matrix,
    matrix: Matrix,
    rim: [f64; 2],
    curve: [f64; KNOTS],
    table: Vec<Rgb>,
}

impl TryFrom<Stored> for Rendering {
    type Error = &'static str;

    fn try_from(Stored { camera, matrix, rim, curve, table }: Stored) -> Result<Self, Self::Error> {
        if table.len() != SIDE.pow(3) {
            return Err("the table has another size");
        }
        Ok(Self { camera, matrix, rim, curve, table })
    }
}

impl Rendering {
    /// What the light at a place is multiplied by, the place as in [`Sample`]. It goes in front of [`coded`], as nothing
    /// that follows knows where a pixel is.
    #[must_use]
    pub fn rim(&self, place: [f64; 2]) -> f64 {
        rim(self.rim, squared(place))
    }

    /// The picture that the camera made: encoded colours by coded light.
    #[must_use]
    pub fn table(&self, size: usize) -> Lut {
        Lut::of(|code| self.shows(apply(&self.matrix, code.map(uncoded))), size)
    }

    /// The encoded colour the camera makes of light that went through the matrix.
    fn shows(&self, light: Rgb) -> Rgb {
        self.added(light.map(|channel| curved(&self.curve, channel).clamp(0.0, 1.0)))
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

/// What the light on the sensor changes in the camera's picture.
///
/// The picture stays what it is, with its sharpness and size, and each place of it is multiplied by what the light says
/// about it: how the camera would show it now, compared to how it did. So a photo without such a change is the camera's.
#[derive(Debug, Clone)]
pub struct Relight<'a> {
    rendering: &'a Rendering,
    matrix: Matrix,
    /// Whether it has another white than that of the rendering.
    balances: bool,
    /// What a darker exposure multiplies light by.
    darker: Option<f64>,
    space: Space,
}

impl<'a> Relight<'a> {
    /// The fewest samples a [`table`](Self::table) follows its bends close to white with. With half as many, grey walls
    /// turn red in a warmer light.
    pub const LEAST_SIZE: usize = 33;

    /// `None` if nothing in the settings asks for more than the picture has. `space` is that of the picture `rendering`
    /// was fitted to. What is left to do on the picture after this is [`beside_light`].
    #[must_use]
    pub fn new(rendering: &'a Rendering, space: Space, adjustments: &Adjustments) -> Option<Self> {
        let gain = gain(&Base::Light.acting(adjustments), 0.0);
        let darker = (adjustments.exposure < 0.0).then(|| adjustments.exposure.exp2());
        if gain.is_none() && darker.is_none() {
            return None;
        }
        let balances = gain.is_some();
        let matrix = gain.map_or(rendering.matrix, |gain| {
            let to_working = product(&Space::Srgb.to_working(), &rendering.camera);
            product(&rendering.matrix, &product(&inverse(&to_working), &product(&gain, &to_working)))
        });
        Some(Self { rendering, matrix, balances, darker, space })
    }

    /// Whether the photo or a mask asks for more than the picture has.
    #[must_use]
    pub fn is_asked_for(photo: &Adjustments, masks: &[Mask]) -> bool {
        let asks =
            |settings: &Adjustments| settings.temperature != 0.0 || settings.tint != 0.0 || settings.exposure < 0.0;
        asks(photo) || masks.iter().any(|mask| !mask.adjustments.is_neutral() && asks(&mask.adjustments.on(photo)))
    }

    /// From coded light to the change of each channel, as [`LocalLight::relit`](crate::LocalLight::relit) uses it.
    pub fn function(&self) -> impl Fn(Rgb) -> Rgb + '_ {
        move |code| {
            let light = code.map(uncoded);
            let [before, now] = [&self.rendering.matrix, &self.matrix].map(|matrix| apply(matrix, light));
            let (was, before) = (before, self.rendering.shows(before).map(decode));
            let now = self.shown(was, before, now);
            let least = f64::from(LEAST);
            [0, 1, 2].map(|channel| ((now[channel] + least) / (before[channel] + least)).min(MOST_CHANGE))
        }
    }

    /// The function as a table.
    #[must_use]
    pub fn table(&self, size: usize) -> Lut {
        Lut::of(self.function(), size)
    }

    /// What the camera would make of light that was another before the white balance, linear. It `made` this of that.
    fn shown(&self, was: Rgb, made: Rgb, light: Rgb) -> Rgb {
        let before = self.balanced(was, light, || made);
        let Some(gain) = self.darker else { return before };
        let [was, light] = [was, light].map(|light| light.map(|channel| channel * gain));
        let now = self.balanced(was, light, || self.rendering.shows(was).map(decode));
        let high = encode(before.into_iter().fold(0.0, f64::max));
        let [was, is] = [before, now].map(|color| dot(self.space.luminance(), color));
        if was <= 0.0 || is <= 0.0 {
            return now;
        }
        // Where the camera was close to white it lost colour, which the light still has. All other colours are as it
        // showed them.
        let part = smooth((high - NEAR_WHITE) / (1.0 - NEAR_WHITE));
        // The curve of a camera swallows light in the shadows, and dark skin would get darker than by these stops.
        let luminance = is.max(was * gain);
        [0, 1, 2]
            .map(|channel| (luminance * (before[channel] / was * (1.0 - part) + now[channel] / is * part)).min(1.0))
    }

    /// The colour of light after the white balance, linear.
    ///
    /// The curve bends each channel on its own. Of white that turns blue, blue stops at the shoulder while red goes on
    /// falling, and what is left is turquoise. So close to white the channels keep the distances they have in the
    /// camera's colour after the same change, only drawn together as far as the curve does.
    fn balanced(&self, was: Rgb, light: Rgb, before: impl FnOnce() -> Rgb) -> Rgb {
        let shown = self.rendering.shows(light);
        let now = shown.map(decode);
        let part = smooth((range(shown).1 - SHOULDER) / (1.0 - SHOULDER));
        if part <= 0.0 || !self.balances {
            return now;
        }
        let before = before();
        let least = f64::from(LEAST);
        let meant = [0, 1, 2].map(|channel| {
            let change = (light[channel].max(0.0) + least) / (was[channel].max(0.0) + least);
            // What burnt out had more light than the camera showed, and is still white with a little less of it.
            before[channel] * change.min(MOST_CHANGE).max(((now[channel] + least) / (before[channel] + least)).min(1.0))
        });
        let [(low, high), (dark, bright)] = [now, meant].map(range);
        if bright <= dark {
            return now;
        }
        let together = ((high - low) / (bright - dark)).min(STEEPEST);
        [0, 1, 2].map(|channel| {
            let kept = high - (bright - meant[channel]) * together;
            now[channel] + (kept - now[channel]) * part
        })
    }
}

/// The least and the most of a colour's channels.
fn range(color: Rgb) -> (f64, f64) {
    color.into_iter().fold((f64::MAX, f64::MIN), |(low, high), channel| (low.min(channel), high.max(channel)))
}

/// The settings without what [`Relight`] does. Brighter light has nothing to show that the picture has not, and Elea's
/// way there is kinder to skin than that of a camera.
#[must_use]
pub fn beside_light(adjustments: &Adjustments) -> Adjustments {
    Adjustments { exposure: adjustments.exposure.max(0.0), temperature: 0.0, tint: 0.0, ..adjustments.clone() }
}

/// Linear light of the camera's picture after a change by the light of the sensor.
pub(crate) fn changed(light: f32, change: f32) -> f32 {
    ((light + LEAST) * change - LEAST).clamp(0.0, 1.0)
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
