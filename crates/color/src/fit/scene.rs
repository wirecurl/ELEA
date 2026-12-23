//! What can be said of a photo from its colours, and how surely.

use super::picture::{Picture, lab};
use crate::color::smooth;
use crate::space::{Rgb, decode};

/// Chroma over lightness below which a colour counts as grey.
const GREY: f64 = 0.015;
/// How far around the commonest colour near grey others belong to it.
const NEIGHBOURHOOD: f64 = 0.04;
/// What chroma varies by in a photo that is black and white or toned.
const TONED: f64 = 0.012;

/// A colour with what the measures need of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Tone {
    /// Lightness and the two axes of colour.
    pub lab: Rgb,
    /// The brightest channel, encoded.
    pub peak: f64,
    pub weight: f64,
    pub end: bool,
}

impl Tone {
    pub fn chroma(&self) -> f64 {
        self.lab[1].hypot(self.lab[2])
    }

    pub fn hue(&self) -> f64 {
        self.lab[2].atan2(self.lab[1]).to_degrees().rem_euclid(360.0)
    }

    /// How much this looks like skin, of whatever tone, 0 to 1. Sand, wood and brick do as well.
    pub fn skin(&self) -> f64 {
        let from_middle = (self.hue() - 46.0 + 180.0).rem_euclid(360.0) - 180.0;
        // Faces are often too pink, but what is pink and vivid is cloth.
        let pink = smooth((-from_middle - 12.0) / 20.0);
        let hue = 1.0 - smooth((from_middle.abs() - 18.0) / if from_middle < 0.0 { 20.0 } else { 14.0 });
        let most = 0.13 - 0.04 * pink;
        let chroma = smooth((self.chroma() - 0.025) / 0.02) * (1.0 - smooth((self.chroma() - most) / 0.04));
        let light = smooth((self.lab[0] - 0.2) / 0.12) * (1.0 - smooth((self.lab[0] - 0.9) / 0.06));
        hue * chroma * light
    }

    fn warm(&self) -> f64 {
        (1.0 - smooth(((self.hue() - 60.0).abs() - 25.0) / 15.0)) * smooth((self.chroma() - 0.02) / 0.02)
    }
}

/// The colour of the light that grey things in a photo seem to stand in: the axes of Oklab over lightness, which are
/// the same for a bright and a dark grey.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Cast {
    pub color: [f64; 2],
    /// 0 to 1.
    pub sure: f64,
}

#[derive(Debug, Clone)]
pub(super) struct Scene {
    /// The mean lightness.
    pub light: f64,
    /// The lightness that 2 and 98 % of the photo stay below.
    pub low: f64,
    pub top: f64,
    /// How many stops the brightest channels are below white, of all but the brightest 2 % and the brightest 0.5 %.
    pub headroom: f64,
    pub lamps: f64,
    /// The parts that are dark and that are bright.
    pub dark: f64,
    pub bright: f64,
    pub chroma: f64,
    /// The part whose light was lost, but for what is pure white.
    pub lost: f64,
    /// Black and white, or toned in one colour.
    pub toned: bool,
    pub cast: Cast,
}

impl Picture {
    /// Its colours after `develop`.
    pub(super) fn tones(&self, develop: impl Fn(Rgb) -> Rgb) -> Vec<Tone> {
        self.samples
            .iter()
            .map(|sample| {
                let color = develop(sample.color);
                let peak = color.into_iter().fold(0.0, f64::max);
                Tone { lab: lab(color), peak, weight: sample.weight, end: sample.end }
            })
            .collect()
    }
}

impl Scene {
    /// `None` when there is nothing between black and white to go by.
    pub fn new(tones: &[Tone]) -> Option<Self> {
        let inner: Vec<Tone> = tones.iter().copied().filter(|tone| !tone.end).collect();
        let whole: f64 = inner.iter().map(|tone| tone.weight).sum();
        if whole < 0.02 {
            return None;
        }
        let mean = |of: &dyn Fn(&Tone) -> f64| inner.iter().map(|tone| of(tone) * tone.weight).sum::<f64>() / whole;
        let sorted = |of: fn(&Tone) -> f64| {
            let mut values: Vec<(f64, f64)> = inner.iter().map(|tone| (of(tone), tone.weight / whole)).collect();
            values.sort_by(|a, b| a.0.total_cmp(&b.0));
            values
        };
        let below = |values: &[(f64, f64)], part: f64| {
            let mut sum = 0.0;
            let found = values.iter().find(|(_, weight)| {
                sum += weight;
                sum >= part
            });
            found.or(values.last()).map_or(0.0, |(value, _)| *value)
        };
        let (lightnesses, peaks) = (sorted(|tone| tone.lab[0]), sorted(|tone| tone.peak));
        // From an encoded channel to stops below white.
        let stops = |peak: f64| -decode(peak.max(0.05)).log2();
        let one_color = is_toned(&inner);
        Some(Self {
            light: mean(&|tone| tone.lab[0]),
            low: below(&lightnesses, 0.02),
            top: below(&lightnesses, 0.98),
            headroom: stops(below(&peaks, 0.98)),
            lamps: stops(below(&peaks, 0.995)),
            dark: mean(&|tone| 1.0 - smooth((tone.lab[0] - 0.3) / 0.15)),
            bright: mean(&|tone| smooth((tone.lab[0] - 0.7) / 0.15)),
            chroma: mean(&Tone::chroma),
            lost: mean(&|tone| smooth((tone.peak - 0.98) / 0.01)),
            toned: one_color,
            cast: if one_color { Cast::default() } else { cast(&inner) },
        })
    }
}

/// Whether the colours of all lightnesses lie on one line, as when a grey photo was toned.
fn is_toned(tones: &[Tone]) -> bool {
    let mut bands = [[0.0; 3]; 8];
    let band = |tone: &Tone| {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a lightness is 0 to 1")]
        let band = (tone.lab[0] * 8.0) as usize;
        band.min(7)
    };
    for tone in tones {
        let sums = &mut bands[band(tone)];
        for (sum, value) in sums.iter_mut().zip([1.0, tone.lab[1], tone.lab[2]]) {
            *sum += value * tone.weight;
        }
    }
    let (mut varied, mut whole) = (0.0, 0.0);
    for tone in tones {
        let [weight, a, b] = bands[band(tone)];
        varied += tone.weight * (tone.lab[1] - a / weight).hypot(tone.lab[2] - b / weight).powi(2);
        whole += tone.weight;
    }
    (varied / whole).sqrt() < TONED
}

/// The commonest colour near grey. One can be the surer of it the more of the photo gathers there, when bright things,
/// which are often white, agree, and when hardly anything is a true grey, as in a photo that is balanced.
fn cast(tones: &[Tone]) -> Cast {
    let near: Vec<([f64; 2], f64, f64)> = tones
        .iter()
        .filter(|tone| tone.lab[0] > 0.2 && tone.peak < 0.99)
        .map(|tone| ([tone.lab[1] / tone.lab[0], tone.lab[2] / tone.lab[0]], tone.weight, tone.lab[0]))
        .collect();
    let whole: f64 = near.iter().map(|(_, weight, _)| weight).sum();
    if whole < 0.1 {
        return Cast::default();
    }
    let distance = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mean = |weigh: &dyn Fn([f64; 2], f64) -> f64| {
        let mut sums = [0.0; 3];
        for (color, weight, light) in &near {
            let weight = weight * weigh(*color, *light);
            for (sum, value) in sums.iter_mut().zip([color[0], color[1], 1.0]) {
                *sum += value * weight;
            }
        }
        (sums[2] > 0.0).then(|| [sums[0] / sums[2], sums[1] / sums[2]])
    };
    // Vivid things have a colour of their own.
    let mut common = mean(&|color, _| (-(distance(color, [0.0; 2]) / 0.1).powi(2)).exp()).unwrap_or_default();
    for _ in 0..8 {
        common = mean(&|color, _| (-(distance(color, common) / NEIGHBOURHOOD).powi(2)).exp()).unwrap_or(common);
    }
    let share = |of: &dyn Fn([f64; 2]) -> bool| {
        near.iter().filter(|(color, ..)| of(*color)).map(|(_, weight, _)| weight).sum::<f64>() / whole
    };
    let gathered = share(&|color| distance(color, common) < NEIGHBOURHOOD);
    let grey = share(&|color| distance(color, [0.0; 2]) < GREY);
    let mut lights: Vec<f64> = near.iter().map(|(.., light)| *light).collect();
    lights.sort_by(f64::total_cmp);
    let bright = lights[lights.len() * 4 / 5];
    let white = mean(&|_, light| if light >= bright { 1.0 } else { 0.0 }).unwrap_or(common);
    let agree = 1.0 - smooth((distance(white, common) - 0.02) / 0.06);
    Cast { color: common, sure: smooth((gathered - 0.2) / 0.4) * agree * (1.0 - smooth((grey - 0.04) / 0.16)) }
}

/// The skin in a photo, on average.
#[derive(Debug, Clone, Copy)]
pub(super) struct Skin {
    /// 0 to 1.
    pub sure: f64,
    pub light: f64,
    pub hue: f64,
    pub chroma: f64,
}

impl Skin {
    /// `is_skin` says how much each of the tones is skin, before what was done to them since.
    pub fn new(tones: &[Tone], is_skin: &[f64]) -> Option<Self> {
        let sum = |of: &dyn Fn(&Tone) -> f64| -> f64 {
            tones.iter().zip(is_skin).map(|(tone, skin)| of(tone) * tone.weight * skin).sum()
        };
        let whole = sum(&|_| 1.0);
        if whole < 0.005 {
            return None;
        }
        // Where nearly all is warm it is wood, sand or the light of an evening.
        let warm: f64 = tones.iter().map(|tone| tone.warm() * tone.weight).sum();
        let (a, b) = (sum(&|tone| tone.lab[1]) / whole, sum(&|tone| tone.lab[2]) / whole);
        Some(Self {
            sure: smooth(whole / 0.08) * (1.0 - smooth((warm - 0.52) / 0.16)),
            light: sum(&|tone| tone.lab[0]) / whole,
            hue: b.atan2(a).to_degrees(),
            chroma: a.hypot(b),
        })
    }
}

/// How far a brightest channel is into being cut off, 0 to 1.
pub(super) fn cut(peak: f64) -> f64 {
    smooth((peak - 0.965) / 0.03)
}

/// How far a lightness is into black, 0 to 1.
pub(super) fn sunk(lightness: f64) -> f64 {
    1.0 - smooth((lightness - 0.12) / 0.13)
}
