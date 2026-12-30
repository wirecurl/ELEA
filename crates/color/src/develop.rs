//! The whole way of a pixel through the settings.

use std::sync::Arc;

use elea_protocol::{Adjustments, MAX_AMOUNT, PROCESS};

use crate::color::{Aim, Color, from_oklab, oklab};
use crate::cube::Cube;
use crate::curve::{Light, Spline};
use crate::exposure::Exposure;
use crate::looks::built_in_looks;
use crate::space::{
    Matrix, Rgb, Space, WORKING_TO_CONES, apply, decode, encode, inverse, luminance, not_negative, product,
};

/// The change of temperature at the end of its slider, in reciprocal megakelvins.
const TEMPERATURE: f64 = 130.0;
/// What tint takes from green at the end of its slider, as a natural logarithm.
const TINT: f64 = 0.25;
/// The second radiation constant, in micrometres and megakelvins.
const RADIATION: f64 = 0.014_388;
/// Where the cones of the Bradford transform see the most, in micrometres.
const CONES: Rgb = [0.57, 0.54, 0.445];
/// A colour further out of sRGB than this is drawn through an imported look as if it were this close.
const LEAST_REACH: f64 = 0.5;

/// The settings hold a look this version does not have, or an imported one whose table was not given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the look {0:?} is unknown")]
pub struct UnknownLook(pub String);

/// The settings as a function of a pixel.
#[derive(Debug, Clone)]
pub struct Develop {
    settings: Stage,
    look: Option<(Look, f64)>,
}

#[derive(Debug, Clone)]
enum Look {
    BuiltIn(Box<Stage>),
    Imported(Table),
}

#[derive(Debug, Clone)]
struct Table {
    cube: Arc<Cube>,
    to_srgb: Matrix,
}

/// Settings without a look, in linear light of the working space.
#[derive(Debug, Clone)]
struct Stage {
    exposure: Option<Exposure>,
    gain: Option<Matrix>,
    light: Option<Light>,
    channels: Option<[Option<Spline>; 3]>,
    color: Option<Color>,
}

impl Develop {
    /// `imported` is the table of the settings' look when that is an imported one.
    pub fn new(adjustments: &Adjustments, imported: Option<Arc<Cube>>) -> Result<Self, UnknownLook> {
        let look = adjustments
            .look
            .as_ref()
            .map(|look| {
                let unknown = || UnknownLook(look.name.clone());
                let kind = if look.lut.is_some() {
                    let to_srgb = inverse(&Space::Srgb.to_working());
                    Look::Imported(Table { cube: imported.ok_or_else(unknown)?, to_srgb })
                } else {
                    Look::BuiltIn(Box::new(Stage::new(built_in_looks().get(&look.name).ok_or_else(unknown)?)))
                };
                Ok((kind, look.strength / MAX_AMOUNT))
            })
            .transpose()?;
        Ok(Self { settings: Stage::new(adjustments), look })
    }

    /// The function from encoded colours of `space` to encoded colours of it.
    pub fn in_space(&self, space: Space) -> impl Fn(Rgb) -> Rgb + '_ {
        let to_working = space.to_working();
        let from_working = inverse(&to_working);
        move |color| {
            let result = self.at(apply(&to_working, color.map(decode)));
            let color = apply(&from_working, result);
            let (part, grey) = space.reach(color);
            color.map(|channel| encode((grey + part * (channel - grey)).clamp(0.0, 1.0)))
        }
    }

    fn at(&self, working: Rgb) -> Rgb {
        let color = self.settings.at(working);
        let Some((look, strength)) = &self.look else { return color };
        let looked = match look {
            Look::BuiltIn(stage) => stage.at(color),
            Look::Imported(table) => table.at(color),
        };
        [0, 1, 2].map(|channel| {
            let (before, after) = (encode(color[channel]), encode(looked[channel]));
            decode(before + (after - before) * strength)
        })
    }
}

impl Stage {
    fn new(adjustments: &Adjustments) -> Self {
        let is_before_curve = adjustments.process == Some(PROCESS);
        let exposure = is_before_curve.then(|| Exposure::new(adjustments.exposure)).flatten();
        let gain = gain(adjustments, if is_before_curve { 0.0 } else { adjustments.exposure });
        let white = gain.map_or(1.0, |gain| apply(&gain, [1.0; 3]).into_iter().fold(0.0, f64::max));
        let curves = &adjustments.curves;
        let channels = [&curves.red, &curves.green, &curves.blue].map(|points| Spline::through(points));
        Self {
            exposure,
            gain,
            light: Light::new(adjustments, white),
            channels: channels.iter().any(Option::is_some).then_some(channels),
            color: Color::new(adjustments),
        }
    }

    fn at(&self, working: Rgb) -> Rgb {
        let color = self.lit(working);
        match &self.color {
            Some(steps) => not_negative(steps.at(color)),
            None => color,
        }
    }

    /// Before its colours are changed.
    fn lit(&self, working: Rgb) -> Rgb {
        let mut color = not_negative(working);
        if let Some(exposure) = &self.exposure {
            color = exposure.at(color);
        }
        if let Some(gain) = &self.gain {
            color = not_negative(apply(gain, color));
        }
        if let Some(light) = &self.light {
            color = keeping_hue(color, |channel| light.at(channel));
        }
        if let Some(channels) = &self.channels {
            for (channel, curve) in color.iter_mut().zip(channels) {
                if let Some(curve) = curve {
                    *channel = decode(curve.at(encode(*channel)));
                }
            }
        }
        color
    }
}

impl Table {
    /// The table holds sRGB only. A colour outside goes through it from as close as it gets on the way to its grey, and
    /// the same way back out.
    fn at(&self, working: Rgb) -> Rgb {
        let color = apply(&self.to_srgb, working);
        let (part, grey) = Space::Srgb.reach(color);
        let inside = color.map(|channel| (grey + part * (channel - grey)).clamp(0.0, 1.0));
        let looked = self.cube.at(inside.map(encode)).map(|channel| decode(channel.clamp(0.0, 1.0)));
        let result = apply(&Space::Srgb.to_working(), looked);
        let grey = luminance(result);
        let part = part.max(LEAST_REACH);
        not_negative(result.map(|channel| grey + (channel - grey) / part))
    }
}

/// What so many stops and white balance multiply light by, or `None` when they are neutral.
pub fn gain(adjustments: &Adjustments, exposure: f64) -> Option<Matrix> {
    let Adjustments { temperature, tint, .. } = adjustments;
    if exposure == 0.0 && *temperature == 0.0 && *tint == 0.0 {
        return None;
    }
    // By Wien's law, light of another temperature differs at each wavelength by an exponential of the change in
    // reciprocal temperature over that wavelength.
    let warmth = temperature / MAX_AMOUNT * TEMPERATURE * RADIATION;
    let green = tint / MAX_AMOUNT * TINT;
    let cones = [-warmth / CONES[0], -warmth / CONES[1] - green, -warmth / CONES[2]].map(f64::exp);
    let scaled = [0, 1, 2].map(|row| WORKING_TO_CONES[row].map(|value| value * cones[row]));
    let balance = product(&inverse(&WORKING_TO_CONES), &scaled);
    // White stays as bright as it was.
    let factor = exposure.exp2() / luminance(apply(&balance, [1.0; 3]));
    Some(balance.map(|row| row.map(|value| value * factor)))
}

/// The ranges that change a colour of linear light under these settings; `None` for a grey.
pub(crate) fn aim(adjustments: &Adjustments, working: Rgb) -> Option<Aim> {
    Aim::at(Stage::new(adjustments).lit(working))
}

/// The temperature and tint that turn a colour of linear light into a grey, however far that is.
pub fn balancing(color: Rgb) -> [f64; 2] {
    let [long, middle, short] = apply(&WORKING_TO_CONES, color).map(|cone| cone.max(f64::MIN_POSITIVE).ln());
    // For grey all cones are alike, and `gain` adds to the logarithm of each something in proportion to both.
    let warmth = (short - long) / (1.0 / CONES[2] - 1.0 / CONES[0]);
    let green = middle - long - warmth * (1.0 / CONES[1] - 1.0 / CONES[0]);
    [warmth / (TEMPERATURE * RADIATION) * MAX_AMOUNT, green / TINT * MAX_AMOUNT]
}

/// A colour of linear light with a temperature and a tint.
pub fn balanced(color: Rgb, [temperature, tint]: [f64; 2]) -> Rgb {
    let settings = Adjustments { temperature, tint, ..Adjustments::default() };
    gain(&settings, 0.0).map_or(color, |gain| apply(&gain, color))
}

/// The temperature and tint that turn a grey in light of colour `from` into one of colour `to`, both the axes of Oklab
/// over lightness and no further apart than those of common lamps.
pub fn whitened(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    /// About what one step of a slider changes.
    const STEP: f64 = 1.0;
    let grey = from_oklab([1.0, from[0], from[1]]);
    let miss = |amounts: [f64; 2]| {
        let [lightness, a, b] = oklab(balanced(grey, amounts));
        [a / lightness - to[0], b / lightness - to[1]]
    };
    let mut found = [0.0; 2];
    for _ in 0..3 {
        let here = miss(found);
        let slope = |moved: [f64; 2]| {
            let there = miss(moved);
            [(there[0] - here[0]) / STEP, (there[1] - here[1]) / STEP]
        };
        let (warm, green) = (slope([found[0] + STEP, found[1]]), slope([found[0], found[1] + STEP]));
        let area = warm[0] * green[1] - warm[1] * green[0];
        found[0] -= (here[0] * green[1] - here[1] * green[0]) / area;
        found[1] -= (warm[0] * here[1] - warm[1] * here[0]) / area;
        found = found.map(|value| value.clamp(-35.0, 35.0));
    }
    found
}

/// Bends the largest and the smallest channel, and keeps the middle one at its place between them.
fn keeping_hue(color: Rgb, bend: impl Fn(f64) -> f64) -> Rgb {
    let high = color.into_iter().fold(0.0, f64::max);
    let low = color.into_iter().fold(high, f64::min);
    let (bent_high, bent_low) = (bend(high), bend(low));
    if high <= low {
        return [bent_high; 3];
    }
    let scale = (bent_high - bent_low) / (high - low);
    color.map(|channel| bent_low + (channel - low) * scale)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn adjustments(value: serde_json::Value) -> Adjustments {
        serde_json::from_value(value).expect("adjustments")
    }

    fn develop(value: serde_json::Value) -> Develop {
        Develop::new(&adjustments(value), None).expect("a known look")
    }

    fn colors() -> impl Iterator<Item = Rgb> {
        let steps = [0.0, 0.01, 0.2, 0.5, 0.75, 1.0];
        steps
            .into_iter()
            .flat_map(move |red| steps.into_iter().flat_map(move |green| steps.map(|blue| [red, green, blue])))
    }

    fn assert_near(actual: Rgb, expected: Rgb, tolerance: f64) {
        assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() <= tolerance), "{actual:?} is not {expected:?}");
    }

    #[test]
    fn neutral_settings_change_no_colour_of_either_space() {
        let develop = develop(json!({}));
        for space in [Space::Srgb, Space::DisplayP3] {
            for color in colors() {
                // Linear ProPhoto RGB lacks a hair of the reddest reds of Display P3.
                assert_near(develop.in_space(space)(color), color, 2e-2);
            }
        }
        for color in colors() {
            assert_near(develop.in_space(Space::Srgb)(color), color, 1e-6);
        }
    }

    #[test]
    fn grey_stays_grey_without_a_setting_that_colours_it() {
        let develop = develop(json!({
            "exposure": 1.3, "contrast": 60, "highlights": -80, "shadows": 70, "whites": 20, "blacks": -30,
            "vibrance": 50, "saturation": 30, "curves": {"master": [{"x": 0, "y": 20}, {"x": 90, "y": 100}, {"x": 255, "y": 240}]},
            "ranges": {"red": {"hue": 50, "saturation": 80, "luminance": 60}},
        }));
        for space in [Space::Srgb, Space::DisplayP3] {
            for level in 0..=255 {
                let [red, green, blue] = develop.in_space(space)([f64::from(level) / 255.0; 3]);
                assert!((red - green).abs() < 1e-6 && (green - blue).abs() < 1e-6, "{level}: {red} {green} {blue}");
            }
        }
    }

    #[test]
    fn a_stop_doubles_light_and_white_stays_white() {
        let brighter = develop(json!({"exposure": 1}));
        let develop = brighter.in_space(Space::Srgb);
        assert!((decode(develop([encode(0.18); 3])[1]) - 0.36).abs() < 1e-6);
        assert_near(develop([1.0; 3]), [1.0; 3], 1e-9);
        assert!(develop([0.9; 3])[0] < 1.0);
    }

    #[test]
    fn without_exposure_both_ways_to_change_light_are_the_same() {
        let settings = json!({"contrast": 30, "highlights": -40, "temperature": 20, "vibrance": 25});
        let mut newer = settings.clone();
        newer["process"] = json!(PROCESS);
        let (old, new) = (develop(settings), develop(newer));
        for space in [Space::Srgb, Space::DisplayP3] {
            for color in colors() {
                assert_eq!(old.in_space(space)(color), new.in_space(space)(color));
            }
        }
    }

    #[test]
    fn temperature_goes_from_blue_to_yellow_and_tint_from_green_to_magenta() {
        let at = |value| develop(value).in_space(Space::Srgb)([0.5; 3]);
        let [red, _, blue] = at(json!({"temperature": 50}));
        assert!(red > 0.52 && blue < 0.45);
        let [red, _, blue] = at(json!({"temperature": -50}));
        assert!(red < 0.46 && blue > 0.56);
        let [red, green, blue] = at(json!({"tint": 50}));
        assert!(green < red && green < blue);
        // Together they are one change of white, whose brightness stays.
        let color = at(json!({"temperature": 80, "tint": -40})).map(decode);
        assert!((luminance(apply(&Space::Srgb.to_working(), color)) - decode(0.5)).abs() < 1e-3);
    }

    #[test]
    fn vivid_colours_of_display_p3_are_not_lost() {
        let warmer = develop(json!({"exposure": -0.2, "contrast": 10}));
        let develop = warmer.in_space(Space::DisplayP3);
        let [vivid, _, _] = develop([1.0, 0.1, 0.1]);
        let srgb_edge = develop([0.917, 0.2, 0.139]);
        assert!(vivid > srgb_edge[0] + 0.03, "the red of Display P3 stays apart from that of sRGB");
    }

    #[test]
    fn an_imported_look_that_changes_nothing_changes_nothing() {
        let (cube, _) = Cube::parse(b"LUT_1D_SIZE 2\n0 0 0\n1 1 1").expect("a table");
        let settings = adjustments(json!({"look": {"name": "None", "lut": "0".repeat(64), "strength": 100}}));
        assert_eq!(Develop::new(&settings, None).err(), Some(UnknownLook("None".into())));
        let develop = Develop::new(&settings, Some(Arc::new(cube))).expect("a known look");
        for space in [Space::Srgb, Space::DisplayP3] {
            for color in colors() {
                let neutral = self::develop(json!({})).in_space(space)(color);
                assert_near(develop.in_space(space)(color), neutral, 1e-6);
            }
        }
    }

    #[test]
    fn an_imported_look_in_grey_leaves_no_colour() {
        let (cube, _) = Cube::parse(b"LUT_1D_SIZE 2\n0.5 0.5 0.5\n0.5 0.5 0.5").expect("a table");
        let settings = adjustments(json!({"look": {"name": "Flat", "lut": "0".repeat(64), "strength": 100}}));
        let develop = Develop::new(&settings, Some(Arc::new(cube))).expect("a known look");
        assert_near(develop.in_space(Space::DisplayP3)([1.0, 0.0, 0.0]), [0.5; 3], 1e-6);
    }

    #[test]
    fn the_strength_of_a_look_mixes_it_in() {
        let at = |strength: u32| {
            develop(json!({"look": {"name": "deep", "strength": strength}})).in_space(Space::Srgb)([0.3; 3])
        };
        let (none, half, whole) = (at(0), at(50), at(100));
        assert_near(none, [0.3; 3], 1e-6);
        assert!((none[0] - whole[0]).abs() > 0.01, "the look does something to a grey");
        for channel in 0..3 {
            assert!((half[channel] - f64::midpoint(none[channel], whole[channel])).abs() < 1e-3);
        }
        let unknown = adjustments(json!({"look": {"name": "later", "strength": 50}}));
        assert_eq!(Develop::new(&unknown, None).err(), Some(UnknownLook("later".into())));
    }

    /// Whatever the settings, a colour is a colour.
    #[test]
    fn the_ends_of_all_settings_stay_in_the_space() {
        let range = |sign: i32| json!({"hue": 100 * sign, "saturation": 100, "luminance": 100 * sign});
        let names = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"];
        for sign in [-1, 1] {
            let ranges: serde_json::Map<_, _> = names
                .into_iter()
                .enumerate()
                .map(|(index, name)| {
                    let turn = if index % 2 == 0 { sign } else { -sign };
                    (name.to_owned(), range(turn))
                })
                .collect();
            let tone = json!({"hue": 300, "saturation": 100, "luminance": 100 * sign});
            let develop = develop(json!({
                "exposure": 5 * sign, "temperature": 100 * sign, "tint": -100 * sign, "vibrance": 100, "saturation": 100,
                "contrast": 100, "ranges": ranges,
                "grading": {"shadows": tone, "midtones": tone, "highlights": tone, "global": tone, "blending": 0},
            }));
            for color in colors() {
                let result = develop.in_space(Space::DisplayP3)(color);
                assert!(result.iter().all(|channel| (0.0..=1.0).contains(channel)), "{color:?} became {result:?}");
            }
        }
    }
}
