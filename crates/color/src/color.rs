//! Colour ranges, vibrance, saturation and grading, in Oklab.

use elea_protocol::{Adjustments, ColorRange, MAX_AMOUNT, Tone};

use crate::space::{Matrix, Rgb, Space, apply, decode, inverse};

const WORKING_TO_LMS: Matrix = [
    [0.715_448_463_492_942_8, 0.352_791_547_981_727_6, -0.068_240_011_474_670_45],
    [0.274_411_655_117_935_14, 0.667_797_640_874_894_8, 0.057_790_704_007_170_01],
    [0.109_784_438_490_837_38, 0.186_198_287_465_969_92, 0.704_017_274_043_192_7],
];
/// From the cube roots of light on the cones. The first row adds up to 1 and the others to 0, so that grey has no
/// colour.
const LMS_TO_LAB: Matrix = [
    [0.210_454_256_7, 0.793_617_790_2, -0.004_072_046_9],
    [1.977_998_495_1, -2.428_592_205_0, 0.450_593_709_9],
    [0.025_904_037_1, 0.782_771_766_2, -0.808_675_803_3],
];

/// The hues of the ranges in Oklab: those of pure red, orange, yellow, green, cyan, blue, violet and magenta.
const HUES: [f64; 8] = [29.23, 52.78, 109.77, 142.5, 194.77, 264.05, 293.77, 328.36];
/// The part of the way to the next hue a range moves at most.
const HUE_SHIFT: f64 = 0.5;
const RANGE_LUMINANCE: f64 = 0.25;
/// Below this chroma a colour is more and more a grey, whose brightness no range changes.
const GREY: f64 = 0.06;
/// Below this chroma a colour is grey to the eye, and its hue is one of chance.
const COLOURLESS: f64 = 0.008;
/// The part of a colour from which on a range counts for it beside the one that has the most of it.
const SHARED: f64 = 0.15;
/// Above this chroma vibrance no longer adds any.
const VIVID: f64 = 0.25;
/// The hue of skin, and how far from it vibrance is still held back.
const SKIN: f64 = 55.0;
const SKIN_WIDTH: f64 = 35.0;
const GRADING_CHROMA: f64 = 0.13;
const GRADING_LUMINANCE: f64 = 0.25;

#[derive(Debug, Clone)]
pub struct Color {
    from_lab: Matrix,
    from_lms: Matrix,
    ranges: Option<[ColorRange; 8]>,
    vibrance: f64,
    saturation: f64,
    grading: Option<Grading>,
}

#[derive(Debug, Clone)]
struct Grading {
    /// For the dark, middle and light tones and all of them.
    tones: [Shift; 4],
    /// The lightness in the middle between dark and light, and how far around it they mix.
    middle: f64,
    width: f64,
}

/// What a tone adds.
#[derive(Debug, Clone, Copy)]
struct Shift {
    a: f64,
    b: f64,
    lightness: f64,
}

impl Color {
    /// `None` when it changes nothing.
    pub fn new(adjustments: &Adjustments) -> Option<Self> {
        let ranges = adjustments.ranges.all().map(|range| *range);
        let ranges = ranges.iter().any(|range| *range != ColorRange::default()).then_some(ranges);
        let grading = &adjustments.grading;
        let tints = grading.all().into_iter().any(|tone| tone.saturation != 0.0 || tone.luminance != 0.0);
        let grading = tints.then(|| Grading {
            tones: grading.all().map(shift),
            middle: 0.55 - 0.25 * grading.balance / MAX_AMOUNT,
            width: 0.15 + 0.3 * grading.blending / MAX_AMOUNT,
        });
        if ranges.is_none() && grading.is_none() && adjustments.vibrance == 0.0 && adjustments.saturation == 0.0 {
            return None;
        }
        Some(Self {
            from_lab: inverse(&LMS_TO_LAB),
            from_lms: inverse(&WORKING_TO_LMS),
            ranges,
            vibrance: adjustments.vibrance / MAX_AMOUNT,
            saturation: adjustments.saturation / MAX_AMOUNT,
            grading,
        })
    }

    pub fn at(&self, working: Rgb) -> Rgb {
        let [mut lightness, a, b] = oklab(working);
        let mut chroma = a.hypot(b);
        let mut hue = b.atan2(a).to_degrees().rem_euclid(360.0);
        if let Some(ranges) = &self.ranges {
            let (first, second, part) = neighbours(hue);
            let (one, two) = (&ranges[first], &ranges[second]);
            let mix = |a: f64, b: f64| (a + (b - a) * part) / MAX_AMOUNT;
            let light = mix(one.luminance, two.luminance) * smooth(chroma / GREY);
            lightness = lighter(lightness, light * RANGE_LUMINANCE);
            hue += mix(one.hue * room(first, one.hue), two.hue * room(second, two.hue)) * HUE_SHIFT;
            chroma *= 1.0 + mix(one.saturation, two.saturation);
        }
        chroma *= self.vibrance_at(chroma, hue) * (1.0 + self.saturation);
        let (sin, cos) = hue.to_radians().sin_cos();
        let (mut a, mut b) = (chroma * cos, chroma * sin);
        if let Some(grading) = &self.grading {
            (lightness, a, b) = grading.at(lightness, a, b);
        }
        let lms = apply(&self.from_lab, [lightness, a, b]).map(|root| root * root * root);
        apply(&self.from_lms, lms)
    }

    /// What vibrance multiplies a chroma by: pale colours gain and lose more than vivid ones, and skin gains less.
    fn vibrance_at(&self, chroma: f64, hue: f64) -> f64 {
        let vivid = (chroma / VIVID).min(1.0);
        if self.vibrance < 0.0 {
            return 1.0 + self.vibrance * (0.9 - 0.5 * vivid);
        }
        let from_skin = ((hue - SKIN + 180.0).rem_euclid(360.0) - 180.0).abs();
        let skin = 1.0 - smooth(from_skin / SKIN_WIDTH);
        1.0 + self.vibrance * (1.0 - vivid).powi(2) * (1.0 - 0.5 * skin)
    }
}

/// Lightness and the two axes of colour, 0 and 0 for grey.
pub fn oklab(working: Rgb) -> Rgb {
    apply(&LMS_TO_LAB, apply(&WORKING_TO_LMS, working).map(f64::cbrt))
}

/// The way back from [`oklab`].
pub fn from_oklab(lab: Rgb) -> Rgb {
    apply(&inverse(&WORKING_TO_LMS), apply(&inverse(&LMS_TO_LAB), lab).map(|root| root * root * root))
}

impl Grading {
    fn at(&self, lightness: f64, a: f64, b: f64) -> (f64, f64, f64) {
        let rise = |middle: f64| smooth((lightness - middle + self.width) / (2.0 * self.width));
        let (light, not_dark) = (rise(self.middle + 0.15), rise(self.middle - 0.15));
        let weights = [1.0 - not_dark, not_dark - light, light, 1.0];
        let sum = |of: fn(&Shift) -> f64| -> f64 {
            self.tones.iter().zip(weights).map(|(tone, weight)| of(tone) * weight).sum()
        };
        // Black and white stay without colour.
        let ends = smooth(lightness.min(1.0 - lightness) / 0.2);
        let shifted = sum(|tone| tone.lightness);
        let room = if shifted > 0.0 { 1.0 - lightness } else { lightness };
        (lightness + shifted * room.max(0.0), a + sum(|tone| tone.a) * ends, b + sum(|tone| tone.b) * ends)
    }
}

fn shift(tone: &Tone) -> Shift {
    let (sin, cos) = wheel_hue(tone.hue).sin_cos();
    let chroma = tone.saturation / MAX_AMOUNT * GRADING_CHROMA;
    Shift { a: cos * chroma, b: sin * chroma, lightness: tone.luminance / MAX_AMOUNT * GRADING_LUMINANCE }
}

/// The Oklab hue, in radians, of the pure sRGB colour at `degrees` of the colour wheel.
fn wheel_hue(degrees: f64) -> f64 {
    let sixth = degrees.rem_euclid(360.0) / 60.0;
    let channel = |shift: f64| ((sixth + shift).rem_euclid(6.0) - 3.0).abs() - 1.0;
    let pure = [channel(0.0), channel(4.0), channel(2.0)].map(|value| decode(value.clamp(0.0, 1.0)));
    let [_, a, b] = oklab(apply(&Space::Srgb.to_working(), pure));
    b.atan2(a)
}

/// The ranges that change a colour, in the order of their hues from red.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aim {
    /// The one that changes it the most.
    pub range: usize,
    /// Another one that has a say in it, and how far that goes along with the first: 0 to 1.
    pub beside: Option<(usize, f64)>,
}

impl Aim {
    /// At a colour as it comes to the ranges; `None` for a grey.
    pub(crate) fn at(working: Rgb) -> Option<Self> {
        let [_, a, b] = oklab(working);
        if a.hypot(b) < COLOURLESS {
            return None;
        }
        let (first, second, part) = neighbours(b.atan2(a).to_degrees().rem_euclid(360.0));
        let (range, other, part) = if part > 0.5 { (second, first, 1.0 - part) } else { (first, second, part) };
        Some(Self { range, beside: (part >= SHARED).then(|| (other, part / (1.0 - part))) })
    }
}

/// The two ranges a hue lies between and how much of it belongs to the second.
fn neighbours(hue: f64) -> (usize, usize, f64) {
    let second = HUES.iter().position(|start| hue < *start).unwrap_or(0);
    let first = (second + HUES.len() - 1) % HUES.len();
    let between = (hue - HUES[first]).rem_euclid(360.0) / (HUES[second] - HUES[first]).rem_euclid(360.0);
    (first, second, (1.0 - (between * std::f64::consts::PI).cos()) / 2.0)
}

/// How many degrees there are from a range to the next one, on the side it is moved to.
fn room(range: usize, towards: f64) -> f64 {
    let last = HUES.len() - 1;
    let other = if towards > 0.0 { (range + 1) % HUES.len() } else { (range + last) % HUES.len() };
    let distance = (HUES[other] - HUES[range]).rem_euclid(360.0);
    distance.min(360.0 - distance)
}

/// A lightness moved by `amount`, less the closer it is to black or white.
fn lighter(lightness: f64, amount: f64) -> f64 {
    lightness + amount * 4.0 * lightness * (1.0 - lightness).max(0.0)
}

/// Rises smoothly from 0 at 0 to 1 at 1.
pub fn smooth(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn color(value: serde_json::Value) -> Color {
        Color::new(&serde_json::from_value(value).expect("adjustments")).expect("a change")
    }

    #[test]
    fn every_hue_lies_between_its_neighbours() {
        assert_eq!(neighbours(0.0).0, 7);
        assert_eq!(neighbours(350.0).1, 0);
        for (index, hue) in HUES.into_iter().enumerate() {
            let (first, _, part) = neighbours(hue);
            assert_eq!((first, part), (index, 0.0));
        }
        assert!((neighbours(f64::midpoint(HUES[2], HUES[3])).2 - 0.5).abs() < 1e-12);
    }

    #[test]
    fn the_wheel_starts_at_red() {
        for (degrees, hue) in [(0.0, 29.23), (30.0, 52.78), (60.0, 109.77), (120.0, 142.5), (240.0, 264.05)] {
            assert!((wheel_hue(degrees).to_degrees().rem_euclid(360.0) - hue).abs() < 0.02, "{degrees}");
        }
        assert!((wheel_hue(360.0) - wheel_hue(0.0)).abs() < 1e-12);
    }

    #[test]
    fn grey_has_no_colour_to_change() {
        let range = json!({"hue": 100, "saturation": 100, "luminance": 100});
        let color = color(json!({"saturation": 100, "vibrance": 100, "ranges": {"red": range, "green": range}}));
        for grey in [0.0, 0.01, 0.2, 1.0] {
            for channel in color.at([grey; 3]) {
                assert!((channel - grey).abs() < 1e-9, "{grey} became {channel}");
            }
        }
    }

    #[test]
    fn without_saturation_everything_is_grey() {
        let color = color(json!({"saturation": -100}));
        let [red, green, blue] = color.at([0.5, 0.1, 0.02]);
        assert!((red - green).abs() < 1e-9 && (green - blue).abs() < 1e-9 && red > 0.0);
    }

    #[test]
    fn grading_leaves_black_and_white() {
        let tone = json!({"hue": 210, "saturation": 100});
        let color = color(json!({"grading": {"global": tone, "shadows": tone, "highlights": tone}}));
        for end in [0.0, 1.0] {
            assert!(color.at([end; 3]).into_iter().all(|channel| (channel - end).abs() < 1e-9));
        }
        let [red, _, blue] = color.at([0.2; 3]);
        assert!(blue > red + 0.05);
    }
}
