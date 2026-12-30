//! Exposure as if the camera had caught more or less light.
//!
//! A photo is no picture of light but of what the camera's curve made of it, which brings the brightest light down to white.
//! So that curve is undone, the light multiplied and the curve gone through again: a darker sky keeps its white clouds,
//! and a brighter one does not run into white at once. Nobody knows the curve of a file, so one that is usual among
//! cameras stands for all.

use crate::space::{Rgb, decode, encode, luminance};

/// Light in the middle of the curve over what it is shown as.
const MIDDLE: f64 = 0.47;
/// How much light the curve swallows in the shadows, and what is shown where that is half of it. Only for brighter
/// photos: undone in darker ones it makes dark skin darker and paler.
const TOE: f64 = 0.01;
const TOE_START: f64 = 0.006;
/// How much of its saturation brighter light keeps instead of fading towards white.
const KEPT: f64 = 0.2;
/// The parts of encoded light between which the curve is straight.
const STEPS: u16 = 1024;

#[derive(Debug, Clone)]
pub struct Exposure {
    is_brighter: bool,
    /// Encoded light after it by encoded light before, from black to white, and one more.
    curve: Vec<f64>,
}

/// What a usual camera shows of light, encoded, at every binary logarithm of it: `shown` is one of the photo at light of
/// 1.
pub fn usual(shown: f64, logarithms: impl Iterator<Item = f64>) -> Vec<f64> {
    let camera = Camera { toe: 0.0, white: 1.0 };
    let middle = camera.light(decode(shown));
    let mut last = 0.0;
    let curve = logarithms.map(|logarithm| {
        last = camera.shown((logarithm.exp2() * middle).min(1.0), last);
        encode(last)
    });
    curve.collect()
}

/// The curve of a camera that shows light of `white` as white.
struct Camera {
    toe: f64,
    white: f64,
}

impl Exposure {
    /// `None` for one that changes nothing.
    pub fn new(stops: f64) -> Option<Self> {
        if stops == 0.0 {
            return None;
        }
        let (gain, is_brighter) = (stops.exp2(), stops > 0.0);
        let toe = if is_brighter { TOE } else { 0.0 };
        let (before, after) = (Camera { toe, white: 1.0 }, Camera { toe, white: gain.max(1.0) });
        let mut shown = 0.0;
        let step = |step: u16| {
            let light = before.light(decode(f64::from(step) / f64::from(STEPS)).min(1.0)) * gain;
            shown = after.shown(light, shown);
            encode(shown)
        };
        Some(Self { is_brighter, curve: (0..=STEPS + 1).map(step).collect() })
    }

    /// Of a colour of linear light, none of it below 0.
    pub fn at(&self, color: Rgb) -> Rgb {
        let color = color.map(|channel| channel.min(1.0));
        let high = color.into_iter().fold(0.0, f64::max);
        if high <= 0.0 {
            return color;
        }
        if !self.is_brighter {
            // By the luminance alone vivid colours would come out too bright, by the largest channel too dark.
            let light = f64::midpoint(high, luminance(color));
            let part = self.of(light) / light;
            return color.map(|channel| channel * part);
        }
        let low = color.into_iter().fold(high, f64::min);
        let bright = self.of(high);
        if high <= low {
            return [bright; 3];
        }
        let dim = self.of(low) * (1.0 - KEPT) + low * bright / high * KEPT;
        let scale = (bright - dim) / (high - low);
        color.map(|channel| dim + (channel - low) * scale)
    }

    fn of(&self, light: f64) -> f64 {
        let place = encode(light) * f64::from(STEPS);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to the number of steps")]
        let index = (place as usize).min(usize::from(STEPS));
        let (from, to) = (self.curve[index], self.curve[index + 1]);
        decode(from + (to - from) * (place - place.floor()))
    }
}

impl Camera {
    /// The light it shows so.
    fn light(&self, shown: f64) -> f64 {
        let caught = |shown: f64| MIDDLE * (shown + self.toe * shown / (shown + TOE_START));
        caught(shown) / (1.0 - (1.0 - caught(1.0) / self.white) * shown.powi(4))
    }

    /// The other way round, by Newton's method from `near`, what the step before is shown as.
    fn shown(&self, light: f64, near: f64) -> f64 {
        const APART: f64 = 1e-6;
        const ROUNDS: usize = 4;
        (0..ROUNDS).fold(near, |shown, _| {
            let here = self.light(shown);
            let slope = (self.light(shown + APART) - here) / APART;
            (shown - (here - light) / slope).clamp(0.0, 1.0)
        })
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Adjustments, MAX_EXPOSURE, PROCESS};

    use super::*;
    use crate::color::oklab;
    use crate::develop::Develop;
    use crate::space::{Space, apply};

    /// The ten tones of the Monk skin tone scale, from light to dark.
    const SKIN: [[u8; 3]; 10] = [
        [0xf6, 0xed, 0xe4],
        [0xf3, 0xe7, 0xdb],
        [0xf7, 0xea, 0xd0],
        [0xea, 0xda, 0xba],
        [0xd7, 0xbd, 0x96],
        [0xa0, 0x7e, 0x56],
        [0x82, 0x5c, 0x43],
        [0x60, 0x41, 0x34],
        [0x3a, 0x31, 0x2a],
        [0x29, 0x24, 0x20],
    ];
    /// What one step of the slider is dragged by.
    const STEP: f64 = 0.05;

    /// Lightness, chroma and hue of what becomes of an encoded colour, the first two in percent.
    fn seen(stops: f64, process: Option<u8>, space: Space, color: Rgb) -> [f64; 3] {
        let settings = Adjustments { exposure: stops, process, ..Adjustments::default() };
        let develop = Develop::new(&settings, None).expect("no look");
        lch(space, develop.in_space(space)(color))
    }

    fn lch(space: Space, color: Rgb) -> [f64; 3] {
        let [lightness, a, b] = oklab(apply(&space.to_working(), color.map(decode)));
        [lightness * 100.0, a.hypot(b) * 100.0, b.atan2(a).to_degrees()]
    }

    fn skin() -> impl Iterator<Item = Rgb> {
        SKIN.into_iter().map(|tone| tone.map(|channel| f64::from(channel) / 255.0))
    }

    fn stops(from: f64, to: f64, step: f64) -> impl Iterator<Item = f64> {
        // Half a step further for what the sums lose.
        (0..=u16::MAX)
            .map(move |index| from + f64::from(index) * step)
            .take_while(move |stops| *stops < to + step / 2.0)
    }

    #[test]
    fn darker_skin_is_never_darker_or_paler_than_it_was_in_edits_before() {
        for tone in skin() {
            for stops in stops(-1.5, -0.1, 0.1) {
                let [[light, chroma, hue], [light_before, chroma_before, hue_before]] =
                    [Some(PROCESS), None].map(|process| seen(stops, process, Space::Srgb, tone));
                assert!(light > light_before - 0.01, "{tone:?} at {stops}: {light} was {light_before}");
                assert!(chroma > chroma_before * 0.99, "{tone:?} at {stops}: {chroma} was {chroma_before}");
                assert!((hue - hue_before).abs() < 1.0, "{tone:?} at {stops}: {hue} was {hue_before}");
            }
        }
    }

    #[test]
    fn brighter_skin_keeps_its_hue_and_does_not_fade_more_than_in_edits_before() {
        for tone in skin() {
            let [light, _, hue] = lch(Space::Srgb, tone);
            for stops in stops(0.1, 1.5, 0.1) {
                let [brighter, chroma, turned] = seen(stops, Some(PROCESS), Space::Srgb, tone);
                let [_, chroma_before, _] = seen(stops, None, Space::Srgb, tone);
                assert!(brighter > light, "{tone:?} at {stops}");
                assert!((turned - hue).abs() < 3.5, "{tone:?} at {stops}: {turned} was {hue}");
                assert!(chroma > chroma_before - 1.0, "{tone:?} at {stops}: {chroma} was {chroma_before}");
            }
        }
    }

    #[test]
    fn no_step_of_the_slider_shows_as_a_jump() {
        const SIDE: u8 = 5;
        let colors = (0..u32::from(SIDE).pow(3)).map(|index| {
            [index / 25, index / 5 % 5, index % 5].map(|channel| f64::from(channel) / f64::from(SIDE - 1))
        });
        let colors: Vec<Rgb> = colors.collect();
        for space in [Space::Srgb, Space::DisplayP3] {
            let mut before: Option<Vec<Rgb>> = None;
            for stops in stops(-MAX_EXPOSURE, MAX_EXPOSURE, STEP) {
                let settings = Adjustments { exposure: stops, process: Some(PROCESS), ..Adjustments::default() };
                let develop = Develop::new(&settings, None).expect("no look");
                let of = |color: &Rgb| oklab(apply(&space.to_working(), develop.in_space(space)(*color).map(decode)));
                let now: Vec<Rgb> = colors.iter().map(of).collect();
                for (index, (old, new)) in before.iter().flatten().zip(&now).enumerate() {
                    let step = old.iter().zip(new).map(|(old, new)| (old - new).powi(2)).sum::<f64>().sqrt() * 100.0;
                    assert!(step < 1.7, "{:?} by {step} at {stops}", colors[index]);
                }
                before = Some(now);
            }
        }
    }

    #[test]
    fn light_rises_everywhere_and_with_every_step() {
        let ends = [-MAX_EXPOSURE, -1.0, -0.01, 0.01, 1.0, MAX_EXPOSURE].map(Exposure::new);
        for exposure in ends.iter().flatten() {
            for step in 0..STEPS {
                let of = |step: u16| exposure.at([decode(f64::from(step) / f64::from(STEPS)); 3])[0];
                assert!(of(step) < of(step + 1), "{step}");
            }
        }
        for level in [0.001, 0.05, 0.5, 0.95] {
            let of = |stops: f64| Exposure::new(stops).map_or(level, |exposure| exposure.at([level; 3])[0]);
            for stops in stops(-MAX_EXPOSURE, MAX_EXPOSURE - STEP, STEP) {
                assert!(of(stops) < of(stops + STEP), "{level} at {stops}");
            }
        }
    }

    #[test]
    fn white_stays_bright_in_a_darker_photo_and_white_in_a_brighter_one() {
        let of = |stops: f64, light: f64| encode(Exposure::new(stops).expect("a change").at([decode(light); 3])[0]);
        assert!(of(-1.5, 1.0) > 0.83, "{}", of(-1.5, 1.0));
        assert!(of(-1.5, 0.9) > 0.62, "{}", of(-1.5, 0.9));
        assert!((of(2.0, 1.0) - 1.0).abs() < 1e-9 && of(2.0, 0.9) < 0.999);
        // Shadows change by whole stops.
        let dark = Exposure::new(-1.0).expect("a change").at([0.01; 3])[0];
        assert!((dark - 0.005).abs() < 1e-4, "{dark}");
    }

    #[test]
    fn black_stays_black_and_nothing_is_no_exposure() {
        assert!(Exposure::new(0.0).is_none());
        for stops in [-MAX_EXPOSURE, MAX_EXPOSURE] {
            let black = Exposure::new(stops).expect("a change").at([0.0; 3]);
            assert!(black.iter().all(|channel| channel.abs() < 1e-12), "{black:?}");
        }
    }
}
