//! Light, colour and detail of a photo. What the numbers do to a pixel is defined in the crates `elea-color` and, for
//! sharpness and noise, `elea-detail`.

use elea_detail::{Amounts, RADII};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The furthest the exposure is changed either way, in stops.
pub const MAX_EXPOSURE: f64 = 5.0;
/// The ends of every slider that has no unit.
pub const MAX_AMOUNT: f64 = 100.0;
/// The ends of a tone curve's axes.
pub const CURVE_END: f64 = 255.0;
/// The most points of a tone curve.
pub const MAX_CURVE_POINTS: usize = 32;
/// The most characters of the name of a look.
pub const MAX_LOOK_NAME: usize = 100;
/// What [`Adjustments::process`] is for an exposure that changes light as if the camera had caught more or less of it.
pub const PROCESS: u8 = 2;
const DEFAULT_BLENDING: f64 = 50.0;
const DEFAULT_MIDPOINT: f64 = 50.0;
const DEFAULT_FEATHER: f64 = 50.0;
const DEFAULT_GRAIN_SIZE: f64 = 25.0;
const DEFAULT_ROUGHNESS: f64 = 50.0;
const DEFAULT_RADIUS: f64 = 1.0;
const DEFAULT_PROTECTION: f64 = 30.0;

/// Light, colour and detail of a photo, applied to each pixel on its own but for `even_light`, `texture`, `clarity`,
/// `dehaze`, `sharpness`, `noise`, `color_noise`, `vignette` and `grain`. Everything is neutral at 0 and left out then,
/// and all amounts go from -100 to 100 unless they say otherwise.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Adjustments {
    /// In stops, -5 to 5.
    #[serde(skip_serializing_if = "is_zero")]
    pub exposure: f64,
    /// How exposure changes light, that of masks included: 2 as if the camera had caught more or less of it, so that
    /// white stays bright in a darker photo. Left out, it multiplies the finished picture, as every edit from before
    /// `editing` 12 of the server does. Only there when the photo, a mask or, in a preset, the preset has an exposure.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, minimum = 2, maximum = 2)]
    pub process: Option<u8>,
    #[serde(skip_serializing_if = "is_zero")]
    pub contrast: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub highlights: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub shadows: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub whites: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub blacks: f64,
    /// How far dark areas of the photo are brightened and bright ones darkened, 0 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub even_light: f64,
    /// From blue to yellow.
    #[serde(skip_serializing_if = "is_zero")]
    pub temperature: f64,
    /// From green to magenta.
    #[serde(skip_serializing_if = "is_zero")]
    pub tint: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub vibrance: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub saturation: f64,
    /// How strong small differences are, such as those of bark, cloth or hair.
    #[serde(skip_serializing_if = "is_zero")]
    pub texture: f64,
    /// How strong the differences within an area are.
    #[serde(skip_serializing_if = "is_zero")]
    pub clarity: f64,
    /// Above 0 haze is taken away, below 0 added.
    #[serde(skip_serializing_if = "is_zero")]
    pub dehaze: f64,
    #[serde(skip_serializing_if = "is_neutral")]
    pub sharpness: Sharpness,
    /// How much noise is taken out of the light, 0 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub noise: f64,
    /// The same for the colour.
    #[serde(skip_serializing_if = "is_zero")]
    pub color_noise: f64,
    #[serde(skip_serializing_if = "is_neutral")]
    pub vignette: Vignette,
    #[serde(skip_serializing_if = "is_neutral")]
    pub grain: Grain,
    #[serde(skip_serializing_if = "is_neutral")]
    pub curves: Curves,
    #[serde(skip_serializing_if = "is_neutral")]
    pub ranges: ColorRanges,
    #[serde(skip_serializing_if = "is_neutral")]
    pub grading: Grading,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub look: Option<Look>,
}

/// Sharper edges, after noise was taken out and before light and colour.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Sharpness {
    /// 0 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub amount: f64,
    /// How wide the edges are, in pixels of the file, 0.5 to 3; 1 when it is left out.
    #[serde(skip_serializing_if = "is_default_radius")]
    pub radius: f64,
    /// How much contrast an area needs to get sharper, 0 to 100; 30 when it is left out.
    #[serde(skip_serializing_if = "is_default_protection")]
    pub protection: f64,
}

/// Darker or brighter corners of what the crop leaves of a photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Vignette {
    /// Below 0 the corners get darker, above 0 brighter.
    #[serde(skip_serializing_if = "is_zero")]
    pub amount: f64,
    /// How far from the middle it lies, 0 to 100; 50 when it is left out.
    #[serde(skip_serializing_if = "is_default_midpoint")]
    pub midpoint: f64,
    /// How soft its edge is, 0 to 100; 50 when it is left out.
    #[serde(skip_serializing_if = "is_default_feather")]
    pub feather: f64,
    /// From the shape of the photo at 0 towards a rectangle below and a circle above.
    #[serde(skip_serializing_if = "is_zero")]
    pub roundness: f64,
}

/// Grain as of film over what the crop leaves of a photo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Grain {
    /// 0 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub amount: f64,
    /// How large it is as a part of the picture, 0 to 100; 25 when it is left out.
    #[serde(skip_serializing_if = "is_default_grain_size")]
    pub size: f64,
    /// From even at 0 to clumped at 100; 50 when it is left out.
    #[serde(skip_serializing_if = "is_default_roughness")]
    pub roughness: f64,
}

/// Tone curves: one for all three channels, and one for each that follows it. One without points changes nothing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Curves {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 32)]
    pub master: Vec<CurvePoint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 32)]
    pub red: Vec<CurvePoint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 32)]
    pub green: Vec<CurvePoint>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 32)]
    pub blue: Vec<CurvePoint>,
}

/// A point a tone curve goes through, both 0 to 255. The points of a curve are at least two and their `x` rises by 1
/// or more from each to the next.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvePoint {
    pub x: f64,
    pub y: f64,
}

/// Changes to the colours around eight hues.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ColorRanges {
    #[serde(skip_serializing_if = "is_neutral")]
    pub red: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub orange: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub yellow: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub green: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub aqua: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub blue: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub purple: ColorRange,
    #[serde(skip_serializing_if = "is_neutral")]
    pub magenta: ColorRange,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ColorRange {
    /// Towards the hue before or after it.
    #[serde(skip_serializing_if = "is_zero")]
    pub hue: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub saturation: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub luminance: f64,
}

/// Colour laid over the dark, middle and light tones and over all of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Grading {
    #[serde(skip_serializing_if = "is_neutral")]
    pub shadows: Tone,
    #[serde(skip_serializing_if = "is_neutral")]
    pub midtones: Tone,
    #[serde(skip_serializing_if = "is_neutral")]
    pub highlights: Tone,
    #[serde(skip_serializing_if = "is_neutral")]
    pub global: Tone,
    /// Above 0 more tones count as light, below 0 more as dark.
    #[serde(skip_serializing_if = "is_zero")]
    pub balance: f64,
    /// How far the tones run into each other, 0 to 100; 50 when it is left out.
    #[serde(skip_serializing_if = "is_default_blending")]
    pub blending: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Tone {
    /// On the colour wheel, 0 to 360 degrees: 0 is red, 120 green, 240 blue.
    #[serde(skip_serializing_if = "is_zero")]
    pub hue: f64,
    /// 0 to 100.
    #[serde(skip_serializing_if = "is_zero")]
    pub saturation: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub luminance: f64,
}

/// A look over the photo as the other settings leave it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    /// The key of a built-in look, or the title of an imported one.
    #[schema(min_length = 1, max_length = 100)]
    pub name: String,
    /// The SHA-256 of an imported look's table. A look without one is built in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, pattern = "^[0-9a-f]{64}$")]
    pub lut: Option<String>,
    /// 0 to 100.
    pub strength: f64,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_blending(value: &f64) -> bool {
    *value == DEFAULT_BLENDING
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_midpoint(value: &f64) -> bool {
    *value == DEFAULT_MIDPOINT
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_feather(value: &f64) -> bool {
    *value == DEFAULT_FEATHER
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_grain_size(value: &f64) -> bool {
    *value == DEFAULT_GRAIN_SIZE
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_roughness(value: &f64) -> bool {
    *value == DEFAULT_ROUGHNESS
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_radius(value: &f64) -> bool {
    *value == DEFAULT_RADIUS
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_default_protection(value: &f64) -> bool {
    *value == DEFAULT_PROTECTION
}

fn is_neutral<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Comparisons with NaN are false, so none gets past these.
fn is_amount(value: f64) -> bool {
    (-MAX_AMOUNT..=MAX_AMOUNT).contains(&value)
}

fn is_part(value: f64) -> bool {
    (0.0..=MAX_AMOUNT).contains(&value)
}

impl Default for Grading {
    fn default() -> Self {
        let tone = Tone::default();
        Self { shadows: tone, midtones: tone, highlights: tone, global: tone, balance: 0.0, blending: DEFAULT_BLENDING }
    }
}

impl Default for Sharpness {
    fn default() -> Self {
        Self { amount: 0.0, radius: DEFAULT_RADIUS, protection: DEFAULT_PROTECTION }
    }
}

impl Default for Vignette {
    fn default() -> Self {
        Self { amount: 0.0, midpoint: DEFAULT_MIDPOINT, feather: DEFAULT_FEATHER, roundness: 0.0 }
    }
}

impl Default for Grain {
    fn default() -> Self {
        Self { amount: 0.0, size: DEFAULT_GRAIN_SIZE, roughness: DEFAULT_ROUGHNESS }
    }
}

impl CurvePoint {
    /// The curve that does nothing. A curve is level outside its points, so between two others the diagonal does.
    pub const STRAIGHT: [Self; 2] = [Self::new(0.0, 0.0), Self::new(CURVE_END, CURVE_END)];

    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl Curves {
    fn all(&self) -> [&Vec<CurvePoint>; 4] {
        [&self.master, &self.red, &self.green, &self.blue]
    }

    fn all_mut(&mut self) -> [&mut Vec<CurvePoint>; 4] {
        [&mut self.master, &mut self.red, &mut self.green, &mut self.blue]
    }
}

impl ColorRanges {
    /// In the order of their hues, from red.
    #[must_use]
    pub fn all(&self) -> [&ColorRange; 8] {
        [&self.red, &self.orange, &self.yellow, &self.green, &self.aqua, &self.blue, &self.purple, &self.magenta]
    }

    pub fn all_mut(&mut self) -> [&mut ColorRange; 8] {
        [
            &mut self.red,
            &mut self.orange,
            &mut self.yellow,
            &mut self.green,
            &mut self.aqua,
            &mut self.blue,
            &mut self.purple,
            &mut self.magenta,
        ]
    }
}

impl Grading {
    /// Dark, middle, light and all tones.
    #[must_use]
    pub fn all(&self) -> [&Tone; 4] {
        [&self.shadows, &self.midtones, &self.highlights, &self.global]
    }

    pub fn all_mut(&mut self) -> [&mut Tone; 4] {
        [&mut self.shadows, &mut self.midtones, &mut self.highlights, &mut self.global]
    }
}

impl Look {
    fn is_valid(&self) -> bool {
        let named = !self.name.trim().is_empty() && self.name.chars().count() <= MAX_LOOK_NAME;
        let hash = |hash: &str| hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        named && is_part(self.strength) && self.lut.as_deref().is_none_or(hash)
    }
}

impl Adjustments {
    /// The sliders with ends at 100.
    fn amounts_mut(&mut self) -> [&mut f64; 18] {
        [
            &mut self.contrast,
            &mut self.highlights,
            &mut self.shadows,
            &mut self.whites,
            &mut self.blacks,
            &mut self.even_light,
            &mut self.temperature,
            &mut self.tint,
            &mut self.vibrance,
            &mut self.saturation,
            &mut self.texture,
            &mut self.clarity,
            &mut self.dehaze,
            &mut self.sharpness.amount,
            &mut self.noise,
            &mut self.color_noise,
            &mut self.vignette.amount,
            &mut self.grain.amount,
        ]
    }

    /// Whether they change nothing.
    #[must_use]
    pub fn is_neutral(&self) -> bool {
        *self == Self { process: self.process, ..Self::default() }
    }

    /// Whether there is nothing to be written. Those of a photo may only say how the exposure of its masks changes light.
    pub(crate) fn is_empty(&self) -> bool {
        is_neutral(self)
    }

    /// The settings without curves that are the straight line, which are as good as none.
    #[must_use]
    pub fn tidied(mut self) -> Self {
        for curve in self.curves.all_mut() {
            // Points between the ends change nothing either, but somebody put them there to drag them next.
            if *curve == CurvePoint::STRAIGHT {
                curve.clear();
            }
        }
        self
    }

    /// Whether both are the same but for what rounding does.
    #[must_use]
    pub fn is_nearly(&self, other: &Self) -> bool {
        const ROUNDING: f64 = 1e-6;
        let look = |settings: &Self| settings.look.as_ref().map(|look| (look.name.clone(), look.lut.clone()));
        let points = |settings: &Self| settings.curves.all().map(Vec::len);
        let (numbers, others) = (self.numbers(), other.numbers());
        look(self) == look(other)
            && (self.exposure == 0.0 || self.process == other.process)
            && points(self) == points(other)
            && numbers.iter().zip(&others).all(|(a, b)| (a - b).abs() <= ROUNDING)
    }

    /// Everything that is a number, those of curves and a look last.
    fn numbers(&self) -> Vec<f64> {
        let Sharpness { radius, protection, .. } = self.sharpness;
        let Vignette { midpoint, feather, roundness, .. } = self.vignette;
        let Grain { size, roughness, .. } = self.grain;
        let mut numbers = vec![self.exposure, self.grading.balance, self.grading.blending];
        numbers.extend([radius, protection, midpoint, feather, roundness, size, roughness]);
        numbers.extend(self.clone().amounts_mut().map(|amount| *amount));
        numbers.extend(self.ranges.all().iter().flat_map(|range| [range.hue, range.saturation, range.luminance]));
        numbers.extend(self.grading.all().iter().flat_map(|tone| [tone.hue, tone.saturation, tone.luminance]));
        numbers.extend(self.curves.all().into_iter().flatten().flat_map(|point| [point.x, point.y]));
        numbers.extend(self.look.as_ref().map(|look| look.strength));
        numbers
    }

    /// Whether all numbers are in their ranges. That a look exists is not checked.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let amounts = [
            self.contrast,
            self.highlights,
            self.shadows,
            self.whites,
            self.blacks,
            self.temperature,
            self.tint,
            self.vibrance,
            self.saturation,
            self.texture,
            self.clarity,
            self.dehaze,
            self.vignette.amount,
            self.vignette.roundness,
            self.grading.balance,
        ];
        let on_axis = |value: f64| (0.0..=CURVE_END).contains(&value);
        let curve = |points: &Vec<CurvePoint>| {
            points.is_empty()
                || ((2..=MAX_CURVE_POINTS).contains(&points.len())
                    && points.iter().all(|point| on_axis(point.x) && on_axis(point.y))
                    && points.windows(2).all(|pair| pair[1].x - pair[0].x >= 1.0))
        };
        let range = |range: &ColorRange| [range.hue, range.saturation, range.luminance].into_iter().all(is_amount);
        let tone =
            |tone: &Tone| (0.0..=360.0).contains(&tone.hue) && is_part(tone.saturation) && is_amount(tone.luminance);
        (-MAX_EXPOSURE..=MAX_EXPOSURE).contains(&self.exposure)
            && self.process.is_none_or(|process| process == PROCESS)
            && amounts.into_iter().all(is_amount)
            && self.curves.all().into_iter().all(curve)
            && self.ranges.all().into_iter().all(range)
            && self.grading.all().into_iter().all(tone)
            && is_part(self.grading.blending)
            && is_part(self.even_light)
            && is_part(self.sharpness.amount)
            && (RADII[0]..=RADII[1]).contains(&self.sharpness.radius)
            && is_part(self.sharpness.protection)
            && is_part(self.noise)
            && is_part(self.color_noise)
            && is_part(self.vignette.midpoint)
            && is_part(self.vignette.feather)
            && is_part(self.grain.amount)
            && is_part(self.grain.size)
            && is_part(self.grain.roughness)
            && self.look.as_ref().is_none_or(Look::is_valid)
    }

    /// The same at `strength` percent: every amount is that part of itself.
    #[must_use]
    pub fn at_strength(mut self, strength: f64) -> Self {
        let part = (strength / 100.0).clamp(0.0, 1.0);
        if part == 0.0 {
            return Self::default();
        }
        self.exposure *= part;
        self.amounts_mut().into_iter().for_each(|amount| *amount *= part);
        for point in self.curves.all_mut().into_iter().flatten() {
            point.y = point.x + (point.y - point.x) * part;
        }
        for range in self.ranges.all_mut() {
            *range = ColorRange {
                hue: range.hue * part,
                saturation: range.saturation * part,
                luminance: range.luminance * part,
            };
        }
        for tone in self.grading.all_mut() {
            tone.saturation *= part;
            tone.luminance *= part;
        }
        if let Some(look) = &mut self.look {
            look.strength *= part;
        }
        self
    }

    /// These settings as a style for a photo that has `current`. They replace its light and colour, except that exposure,
    /// even light, white balance, dehazing, sharpness and noise reduction, which are right for that one photo, stay where
    /// the style has none of its own. A style that is nothing but a look replaces only the look.
    ///
    /// `style-cases.json` beside this crate's manifest holds examples.
    #[must_use]
    pub fn styled(self, current: &Self) -> Self {
        if self.look.is_some() && (Self { look: None, ..self.clone() }).is_neutral() {
            return Self { look: self.look, ..current.clone() };
        }
        let (exposure, process) =
            if self.exposure == 0.0 { (current.exposure, current.process) } else { (self.exposure, self.process) };
        let even_light = if self.even_light == 0.0 { current.even_light } else { self.even_light };
        let dehaze = if self.dehaze == 0.0 { current.dehaze } else { self.dehaze };
        let (temperature, tint) = if self.temperature == 0.0 && self.tint == 0.0 {
            (current.temperature, current.tint)
        } else {
            (self.temperature, self.tint)
        };
        let Self { sharpness, noise, color_noise, .. } = self.or_detail_of(current);
        Self { exposure, process, even_light, temperature, tint, dehaze, sharpness, noise, color_noise, ..self }
    }

    /// Only what is done to a photo after it was sharpened and its noise taken away.
    #[must_use]
    pub fn without_detail(&self) -> Self {
        Self { sharpness: Sharpness::default(), noise: 0.0, color_noise: 0.0, ..self.clone() }
    }

    /// These settings with the sharpness and the noise reduction of `other` where they have none.
    #[must_use]
    pub fn or_detail_of(&self, other: &Self) -> Self {
        Self {
            sharpness: if self.sharpness.amount == 0.0 { other.sharpness } else { self.sharpness },
            noise: if self.noise == 0.0 { other.noise } else { self.noise },
            color_noise: if self.color_noise == 0.0 { other.color_noise } else { self.color_noise },
            ..self.clone()
        }
    }

    /// The settings `strength` percent of the way to `fitted`, which are these with a style and what the photo needs for
    /// it. At 0 they are these. What is the same in both stays at every strength. A curve, a tone of the grading or a
    /// look that takes the place of another does so at once and only then grows, since there is nothing between the two; so
    /// does the way an exposure changes light.
    ///
    /// `towards-cases.json` beside this crate's manifest holds examples.
    #[must_use]
    pub fn towards(&self, fitted: &Self, strength: f64) -> Self {
        let part = (strength / 100.0).clamp(0.0, 1.0);
        if part == 0.0 {
            return self.clone();
        }
        let mix = |from: f64, to: f64| from + (to - from) * part;
        let mut result = fitted.clone();
        result.exposure = mix(self.exposure, fitted.exposure);
        if fitted.exposure == 0.0 && self.exposure != 0.0 {
            result.process = self.process;
        }
        for (value, from) in result.amounts_mut().into_iter().zip(self.clone().amounts_mut()) {
            *value = mix(*from, *value);
        }
        for (range, from) in result.ranges.all_mut().into_iter().zip(self.ranges.all()) {
            *range = ColorRange {
                hue: mix(from.hue, range.hue),
                saturation: mix(from.saturation, range.saturation),
                luminance: mix(from.luminance, range.luminance),
            };
        }
        if fitted.sharpness.amount == 0.0 && result.sharpness.amount != 0.0 {
            result.sharpness = Sharpness { amount: result.sharpness.amount, ..self.sharpness };
        }
        if fitted.vignette.amount == 0.0 && result.vignette.amount != 0.0 {
            result.vignette = Vignette { amount: result.vignette.amount, ..self.vignette };
        }
        if fitted.grain.amount == 0.0 && result.grain.amount != 0.0 {
            result.grain = Grain { amount: result.grain.amount, ..self.grain };
        }
        let grown = fitted.clone().at_strength(strength);
        let curves = result.curves.all_mut().into_iter().zip(self.curves.all()).zip(grown.curves.all());
        for ((curve, _), grown) in curves.filter(|((curve, own), _)| *curve != *own) {
            curve.clone_from(grown);
        }
        let tones = result.grading.all_mut().into_iter().zip(self.grading.all()).zip(grown.grading.all());
        for ((tone, _), grown) in tones.filter(|((tone, own), _)| *tone != *own) {
            *tone = *grown;
        }
        result.look = match (&self.look, grown.look) {
            (Some(from), Some(to)) if from.name == to.name && from.lut == to.lut => {
                let strength = mix(from.strength, fitted.look.as_ref().map_or(0.0, |look| look.strength));
                Some(Look { strength, ..to })
            }
            (_, look) => look,
        };
        result
    }

    /// These settings with everything that differs between `before` and `after` as it is in the latter: each slider and
    /// each part of a colour range on its own, curves, tones and the look as a whole.
    #[must_use]
    pub fn with_changes(&self, before: &Self, after: &Self) -> Self {
        fn take<T: Clone + PartialEq>(value: &mut T, before: &T, after: &T) {
            if before != after {
                value.clone_from(after);
            }
        }
        let mut result = self.clone();
        // The sliders are only to be had to be changed.
        let (mut old, mut new) = (before.clone(), after.clone());
        take(&mut result.exposure, &before.exposure, &after.exposure);
        let exposed = |settings: &Self| (settings.exposure, settings.process);
        if exposed(before) != exposed(after) {
            result.process = after.process;
        }
        for ((value, old), new) in result.amounts_mut().into_iter().zip(old.amounts_mut()).zip(new.amounts_mut()) {
            take(value, old, new);
        }
        take(&mut result.sharpness.radius, &before.sharpness.radius, &after.sharpness.radius);
        take(&mut result.sharpness.protection, &before.sharpness.protection, &after.sharpness.protection);
        take(&mut result.vignette.midpoint, &before.vignette.midpoint, &after.vignette.midpoint);
        take(&mut result.vignette.feather, &before.vignette.feather, &after.vignette.feather);
        take(&mut result.vignette.roundness, &before.vignette.roundness, &after.vignette.roundness);
        take(&mut result.grain.size, &before.grain.size, &after.grain.size);
        take(&mut result.grain.roughness, &before.grain.roughness, &after.grain.roughness);
        let curves = result.curves.all_mut().into_iter().zip(before.curves.all()).zip(after.curves.all());
        curves.for_each(|((curve, old), new)| take(curve, old, new));
        for ((range, old), new) in result.ranges.all_mut().into_iter().zip(before.ranges.all()).zip(after.ranges.all())
        {
            take(&mut range.hue, &old.hue, &new.hue);
            take(&mut range.saturation, &old.saturation, &new.saturation);
            take(&mut range.luminance, &old.luminance, &new.luminance);
        }
        let tones = result.grading.all_mut().into_iter().zip(before.grading.all()).zip(after.grading.all());
        tones.for_each(|((tone, old), new)| take(tone, old, new));
        take(&mut result.grading.balance, &before.grading.balance, &after.grading.balance);
        take(&mut result.grading.blending, &before.grading.blending, &after.grading.blending);
        take(&mut result.look, &before.look, &after.look);
        result
    }
}

impl From<&Adjustments> for Amounts {
    fn from(Adjustments { sharpness, noise, color_noise, .. }: &Adjustments) -> Self {
        let Sharpness { amount, radius, protection } = *sharpness;
        Self { sharpness: amount, radius, protection, noise: *noise, color_noise: *color_noise }
    }
}

/// The same types refusing fields they do not know, which responses may have.
pub(crate) mod strict {
    use serde::de::{Error as _, Unexpected};
    use serde::{Deserialize, Deserializer};

    use super::{
        Adjustments, ColorRange, ColorRanges, CurvePoint, Curves, DEFAULT_BLENDING, DEFAULT_FEATHER,
        DEFAULT_GRAIN_SIZE, DEFAULT_MIDPOINT, DEFAULT_PROTECTION, DEFAULT_RADIUS, DEFAULT_ROUGHNESS, Grading, Grain,
        Look, PROCESS, Sharpness, Tone, Vignette,
    };

    pub fn adjustments<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Adjustments, D::Error> {
        StrictAdjustments::deserialize(deserializer)
    }

    fn look<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Look>, D::Error> {
        StrictLook::deserialize(deserializer).map(Some)
    }

    /// Another way for an exposure to change light would give another picture.
    fn process<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
        match u8::deserialize(deserializer)? {
            PROCESS => Ok(Some(PROCESS)),
            other => Err(D::Error::invalid_value(Unexpected::Unsigned(other.into()), &"2")),
        }
    }

    #[derive(Deserialize)]
    #[serde(remote = "Adjustments", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictAdjustments {
        #[serde(default)]
        exposure: f64,
        #[serde(default, deserialize_with = "process")]
        process: Option<u8>,
        #[serde(default)]
        contrast: f64,
        #[serde(default)]
        highlights: f64,
        #[serde(default)]
        shadows: f64,
        #[serde(default)]
        whites: f64,
        #[serde(default)]
        blacks: f64,
        #[serde(default)]
        even_light: f64,
        #[serde(default)]
        temperature: f64,
        #[serde(default)]
        tint: f64,
        #[serde(default)]
        vibrance: f64,
        #[serde(default)]
        saturation: f64,
        #[serde(default)]
        texture: f64,
        #[serde(default)]
        clarity: f64,
        #[serde(default)]
        dehaze: f64,
        #[serde(default, with = "StrictSharpness")]
        sharpness: Sharpness,
        #[serde(default)]
        noise: f64,
        #[serde(default)]
        color_noise: f64,
        #[serde(default, with = "StrictVignette")]
        vignette: Vignette,
        #[serde(default, with = "StrictGrain")]
        grain: Grain,
        #[serde(default, with = "StrictCurves")]
        curves: Curves,
        #[serde(default, with = "StrictRanges")]
        ranges: ColorRanges,
        #[serde(default, with = "StrictGrading")]
        grading: Grading,
        #[serde(default, deserialize_with = "look")]
        look: Option<Look>,
    }

    #[derive(Deserialize)]
    #[serde(remote = "Sharpness", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictSharpness {
        #[serde(default)]
        amount: f64,
        #[serde(default = "default_radius")]
        radius: f64,
        #[serde(default = "default_protection")]
        protection: f64,
    }

    fn default_radius() -> f64 {
        DEFAULT_RADIUS
    }

    fn default_protection() -> f64 {
        DEFAULT_PROTECTION
    }

    #[derive(Deserialize)]
    #[serde(remote = "Vignette", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictVignette {
        #[serde(default)]
        amount: f64,
        #[serde(default = "default_midpoint")]
        midpoint: f64,
        #[serde(default = "default_feather")]
        feather: f64,
        #[serde(default)]
        roundness: f64,
    }

    fn default_midpoint() -> f64 {
        DEFAULT_MIDPOINT
    }

    fn default_feather() -> f64 {
        DEFAULT_FEATHER
    }

    #[derive(Deserialize)]
    #[serde(remote = "Grain", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictGrain {
        #[serde(default)]
        amount: f64,
        #[serde(default = "default_grain_size")]
        size: f64,
        #[serde(default = "default_roughness")]
        roughness: f64,
    }

    fn default_grain_size() -> f64 {
        DEFAULT_GRAIN_SIZE
    }

    fn default_roughness() -> f64 {
        DEFAULT_ROUGHNESS
    }

    #[derive(Deserialize)]
    #[serde(remote = "Curves", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictCurves {
        #[serde(default)]
        master: Vec<CurvePoint>,
        #[serde(default)]
        red: Vec<CurvePoint>,
        #[serde(default)]
        green: Vec<CurvePoint>,
        #[serde(default)]
        blue: Vec<CurvePoint>,
    }

    #[derive(Deserialize)]
    #[serde(remote = "ColorRanges", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictRanges {
        #[serde(default, with = "StrictRange")]
        red: ColorRange,
        #[serde(default, with = "StrictRange")]
        orange: ColorRange,
        #[serde(default, with = "StrictRange")]
        yellow: ColorRange,
        #[serde(default, with = "StrictRange")]
        green: ColorRange,
        #[serde(default, with = "StrictRange")]
        aqua: ColorRange,
        #[serde(default, with = "StrictRange")]
        blue: ColorRange,
        #[serde(default, with = "StrictRange")]
        purple: ColorRange,
        #[serde(default, with = "StrictRange")]
        magenta: ColorRange,
    }

    #[derive(Deserialize)]
    #[serde(remote = "ColorRange", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictRange {
        #[serde(default)]
        hue: f64,
        #[serde(default)]
        saturation: f64,
        #[serde(default)]
        luminance: f64,
    }

    #[derive(Deserialize)]
    #[serde(remote = "Grading", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictGrading {
        #[serde(default, with = "StrictTone")]
        shadows: Tone,
        #[serde(default, with = "StrictTone")]
        midtones: Tone,
        #[serde(default, with = "StrictTone")]
        highlights: Tone,
        #[serde(default, with = "StrictTone")]
        global: Tone,
        #[serde(default)]
        balance: f64,
        #[serde(default = "default_blending")]
        blending: f64,
    }

    fn default_blending() -> f64 {
        DEFAULT_BLENDING
    }

    #[derive(Deserialize)]
    #[serde(remote = "Tone", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictTone {
        #[serde(default)]
        hue: f64,
        #[serde(default)]
        saturation: f64,
        #[serde(default)]
        luminance: f64,
    }

    #[derive(Deserialize)]
    #[serde(remote = "Look", rename_all = "camelCase", deny_unknown_fields)]
    struct StrictLook {
        name: String,
        #[serde(default)]
        lut: Option<String>,
        strength: f64,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Every setting away from neutral.
    fn everything() -> serde_json::Value {
        let range = json!({"hue": 10.0, "saturation": -20.0, "luminance": 30.0});
        let tone = json!({"hue": 210.0, "saturation": 20.0, "luminance": -5.0});
        let curve = json!([{"x": 0.0, "y": 10.0}, {"x": 255.0, "y": 240.0}]);
        json!({
            "exposure": 0.5, "process": 2, "contrast": 1.0, "highlights": 2.0, "shadows": 3.0, "whites": 4.0, "blacks": 5.0,
            "evenLight": 12.0, "temperature": 6.0, "tint": 7.0, "vibrance": 8.0, "saturation": 9.0,
            "texture": 11.0, "clarity": -12.0, "dehaze": 13.0,
            "sharpness": {"amount": 40.0, "radius": 1.5, "protection": 20.0}, "noise": 25.0, "colorNoise": 35.0,
            "vignette": {"amount": -20.0, "midpoint": 40.0, "feather": 60.0, "roundness": 15.0},
            "grain": {"amount": 30.0, "size": 45.0, "roughness": 65.0},
            "curves": {"master": curve, "red": curve, "green": curve, "blue": curve},
            "ranges": {
                "red": range, "orange": range, "yellow": range, "green": range, "aqua": range, "blue": range,
                "purple": range, "magenta": range,
            },
            "grading": {
                "shadows": tone, "midtones": tone, "highlights": tone, "global": tone, "balance": 10.0,
                "blending": 70.0,
            },
            "look": {"name": "A film", "lut": "0".repeat(64), "strength": 80.0},
        })
    }

    fn adjustments(value: serde_json::Value) -> Adjustments {
        serde_json::from_value(value).expect("adjustments")
    }

    #[test]
    fn everything_survives_and_what_is_neutral_is_left_out() {
        let all = adjustments(everything());
        assert!(all.is_valid());
        assert_eq!(serde_json::to_value(&all).expect("JSON"), everything());
        assert_eq!(strict::adjustments(everything()).expect("known fields only"), all);
        assert_eq!(serde_json::to_string(&Adjustments::default()).expect("JSON"), "{}");
        let zeros = json!({"exposure": 0.0, "contrast": -0.0, "curves": {"red": []}, "grading": {"blending": 50},
            "vignette": {"midpoint": 50, "feather": 50}, "grain": {"size": 25, "roughness": 50}, "noise": 0,
            "sharpness": {"radius": 1, "protection": 30}});
        assert!(adjustments(zeros).is_neutral());
    }

    #[test]
    fn unknown_fields_are_refused_only_where_that_is_asked() {
        for path in [
            "",
            "/sharpness",
            "/vignette",
            "/grain",
            "/curves",
            "/curves/red/0",
            "/ranges",
            "/ranges/aqua",
            "/grading",
            "/grading/midtones",
            "/look",
        ] {
            let mut value = everything();
            let place = value.pointer_mut(path).and_then(serde_json::Value::as_object_mut).expect("an object");
            place.insert("later".into(), json!(10));
            assert!(strict::adjustments(value.clone()).is_err(), "{path}");
            // A point has nothing to add; everything else may grow.
            assert_eq!(serde_json::from_value::<Adjustments>(value).is_ok(), path != "/curves/red/0", "{path}");
        }
    }

    /// An app that drew it as if it knew would show another picture than the server.
    #[test]
    fn another_way_for_exposure_to_change_light_is_not_known() {
        for process in [json!(3), json!(1), json!(null)] {
            assert!(strict::adjustments(json!({"exposure": 1.0, "process": process})).is_err(), "{process}");
        }
        assert_eq!(adjustments(json!({"exposure": 1.0, "process": 3})).process, Some(3));
        let word = adjustments(json!({"process": 2}));
        assert!(word.is_neutral() && !word.is_empty(), "it is there for the masks");
    }

    #[test]
    fn numbers_outside_their_ranges_are_invalid() {
        for (path, bad) in [
            ("/exposure", json!(5.01)),
            ("/process", json!(1)),
            ("/process", json!(3)),
            ("/contrast", json!(-100.5)),
            ("/saturation", json!(101)),
            ("/evenLight", json!(-1)),
            ("/evenLight", json!(101)),
            ("/texture", json!(101)),
            ("/clarity", json!(-101)),
            ("/dehaze", json!(1e300)),
            ("/sharpness/amount", json!(-1)),
            ("/sharpness/amount", json!(100.5)),
            ("/sharpness/radius", json!(0.49)),
            ("/sharpness/radius", json!(3.01)),
            ("/sharpness/protection", json!(101)),
            ("/noise", json!(-0.5)),
            ("/noise", json!(101)),
            ("/colorNoise", json!(-0.5)),
            ("/colorNoise", json!(1e300)),
            ("/vignette/amount", json!(-100.5)),
            ("/vignette/midpoint", json!(-1)),
            ("/vignette/feather", json!(101)),
            ("/vignette/roundness", json!(101)),
            ("/grain/amount", json!(-1)),
            ("/grain/amount", json!(101)),
            ("/grain/size", json!(100.5)),
            ("/grain/roughness", json!(-0.5)),
            ("/ranges/green/hue", json!(-101)),
            ("/grading/shadows/hue", json!(361)),
            ("/grading/shadows/saturation", json!(-1)),
            ("/grading/blending", json!(101)),
            ("/grading/balance", json!(-101)),
            ("/curves/master", json!([{"x": 0, "y": 0}])),
            ("/curves/master", json!([{"x": 0, "y": 0}, {"x": 0.5, "y": 1}])),
            ("/curves/master", json!([{"x": 9, "y": 0}, {"x": 5, "y": 1}])),
            ("/curves/blue", json!([{"x": 0, "y": 0}, {"x": 255, "y": 256}])),
            ("/curves/blue", json!((0..33).map(|x| json!({"x": x, "y": x})).collect::<Vec<_>>())),
            ("/look/strength", json!(100.1)),
            ("/look/name", json!(" ")),
            ("/look/name", json!("x".repeat(101))),
            ("/look/lut", json!("A".repeat(64))),
            ("/look/lut", json!("ab")),
        ] {
            let mut value = everything();
            *value.pointer_mut(path).expect("there") = bad.clone();
            assert!(!adjustments(value).is_valid(), "{path} {bad}");
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let none = Adjustments::default;
            let sharpness = |sharpness| Adjustments { sharpness, ..none() };
            let vignette = |vignette| Adjustments { vignette, ..none() };
            let grain = |grain| Adjustments { grain, ..none() };
            for settings in [
                Adjustments { tint: bad, ..none() },
                Adjustments { texture: bad, ..none() },
                Adjustments { clarity: bad, ..none() },
                Adjustments { dehaze: bad, ..none() },
                Adjustments { noise: bad, ..none() },
                Adjustments { color_noise: bad, ..none() },
                sharpness(Sharpness { amount: bad, ..Sharpness::default() }),
                sharpness(Sharpness { radius: bad, ..Sharpness::default() }),
                sharpness(Sharpness { protection: bad, ..Sharpness::default() }),
                vignette(Vignette { amount: bad, ..Vignette::default() }),
                vignette(Vignette { midpoint: bad, ..Vignette::default() }),
                vignette(Vignette { feather: bad, ..Vignette::default() }),
                vignette(Vignette { roundness: bad, ..Vignette::default() }),
                grain(Grain { amount: bad, ..Grain::default() }),
                grain(Grain { size: bad, ..Grain::default() }),
                grain(Grain { roughness: bad, ..Grain::default() }),
            ] {
                assert!(!settings.is_valid(), "{settings:?}");
            }
        }
    }

    #[test]
    fn a_strength_is_a_part_of_every_amount() {
        let all = adjustments(everything());
        assert_eq!(all.clone().at_strength(100.0), all);
        assert_eq!(all.clone().at_strength(0.0), Adjustments::default());
        let half = all.at_strength(50.0);
        assert!(half.is_valid());
        assert_eq!((half.exposure, half.contrast, half.ranges.red.luminance), (0.25, 0.5, 15.0));
        assert_eq!(
            (half.grading.shadows.hue, half.grading.shadows.saturation, half.grading.blending),
            (210.0, 10.0, 70.0)
        );
        assert_eq!((half.texture, half.clarity, half.dehaze), (5.5, -6.0, 6.5));
        assert_eq!(half.sharpness, Sharpness { amount: 20.0, radius: 1.5, protection: 20.0 });
        assert_eq!((half.noise, half.color_noise), (12.5, 17.5));
        assert_eq!(half.vignette, Vignette { amount: -10.0, midpoint: 40.0, feather: 60.0, roundness: 15.0 });
        assert_eq!(half.grain, Grain { amount: 15.0, size: 45.0, roughness: 65.0 });
        assert_eq!(half.curves.red, [CurvePoint::new(0.0, 5.0), CurvePoint::new(255.0, 247.5)]);
        assert_eq!(half.look.map(|look| look.strength), Some(40.0));
    }

    #[test]
    fn a_style_keeps_what_is_right_for_the_photo() {
        let current = adjustments(json!({"exposure": 1.0, "temperature": 10.0, "contrast": 20.0, "vibrance": 5.0}));
        let style = adjustments(json!({"contrast": -10.0, "saturation": 15.0}));
        assert_eq!(
            style.styled(&current),
            adjustments(json!({"exposure": 1.0, "temperature": 10.0, "contrast": -10.0, "saturation": 15.0}))
        );
        // Temperature and tint are one white balance.
        let own = adjustments(json!({"exposure": -0.5, "tint": 5.0}));
        assert_eq!(own.clone().styled(&current), own);
        let look = adjustments(json!({"look": {"name": "ember", "strength": 60.0}}));
        assert_eq!(look.clone().styled(&current), Adjustments { look: look.look, ..current });
    }

    /// Every photo has noise and sharpness of its own.
    #[test]
    fn a_style_takes_the_place_of_sharpness_and_noise_only_with_its_own() {
        let current = adjustments(json!({"sharpness": {"amount": 40, "radius": 2}, "noise": 30, "colorNoise": 20}));
        let plain = adjustments(json!({"contrast": 10}));
        assert_eq!(plain.clone().styled(&current), Adjustments { contrast: 10.0, ..current.clone() });
        let own = adjustments(json!({"sharpness": {"amount": 10}, "colorNoise": 50}));
        assert_eq!(own.clone().styled(&current), Adjustments { noise: 30.0, ..own });
    }

    #[test]
    fn sharpness_that_fades_keeps_its_radius() {
        let own = adjustments(json!({"sharpness": {"amount": 40, "radius": 2, "protection": 10}, "noise": 30}));
        let half = own.towards(&Adjustments { color_noise: 8.0, ..Adjustments::default() }, 50.0);
        let expected =
            json!({"sharpness": {"amount": 20, "radius": 2, "protection": 10}, "noise": 15, "colorNoise": 4});
        assert_eq!(half, adjustments(expected));
    }

    #[test]
    fn the_way_to_fitted_settings_starts_at_those_before() {
        let own = adjustments(json!({
            "exposure": 1.0, "contrast": 20.0, "ranges": {"red": {"hue": 10.0}}, "grading": {"global": {"hue": 9.0, "saturation": 8.0}},
        }));
        let fitted = adjustments(json!({
            "exposure": 2.0, "contrast": -10.0, "temperature": 8.0, "ranges": {"red": {"hue": 20.0, "luminance": 6.0}},
            "curves": {"red": [{"x": 0, "y": 10}, {"x": 255, "y": 255}]},
            "grading": {"shadows": {"hue": 210.0, "saturation": 20.0}, "blending": 70.0}, "look": {"name": "dusk", "strength": 80.0},
        }));
        assert_eq!(own.towards(&fitted, 0.0), own);
        assert_eq!(own.towards(&fitted, 100.0), fitted);
        assert_eq!(
            own.towards(&fitted, 50.0),
            adjustments(json!({
                "exposure": 1.5, "contrast": 5.0, "temperature": 4.0, "ranges": {"red": {"hue": 15.0, "luminance": 3.0}},
                "curves": {"red": [{"x": 0, "y": 5}, {"x": 255, "y": 255}]},
                "grading": {"shadows": {"hue": 210.0, "saturation": 10.0}, "blending": 70.0}, "look": {"name": "dusk", "strength": 40.0},
            }))
        );
    }

    #[test]
    fn what_fitted_settings_leave_alone_stays_at_every_strength() {
        let own = adjustments(json!({
            "curves": {"master": [{"x": 0, "y": 10}, {"x": 255, "y": 255}]}, "grading": {"global": {"hue": 9.0, "saturation": 8.0}},
            "look": {"name": "dusk", "strength": 20.0},
        }));
        let look = |name: &str, strength: f64| Some(Look { name: name.into(), lut: None, strength });
        let fitted = Adjustments { look: look("dusk", 100.0), ..own.clone() };
        assert_eq!(own.towards(&fitted, 50.0), Adjustments { look: look("dusk", 60.0), ..own.clone() });
        // There is nothing between two looks.
        let other = Adjustments { look: look("ember", 100.0), ..own.clone() };
        assert_eq!(own.towards(&other, 50.0), Adjustments { look: look("ember", 50.0), ..own.clone() });
    }

    #[test]
    fn only_what_changed_is_taken_over() {
        let look = |strength| Some(Look { name: "dusk".to_owned(), lut: None, strength });
        let mut before = Adjustments { exposure: 1.0, tint: 3.0, look: look(50.0), ..Adjustments::default() };
        before.ranges.red = ColorRange { hue: 5.0, saturation: 6.0, luminance: 7.0 };
        let mut after = Adjustments { exposure: 1.0, tint: 4.0, look: look(80.0), ..Adjustments::default() };
        after.ranges.red = ColorRange { saturation: 0.0, ..before.ranges.red };
        after.curves.blue = vec![CurvePoint::new(0.0, 9.0), CurvePoint::new(255.0, 255.0)];
        after.grading.shadows = Tone { hue: 200.0, saturation: 10.0, luminance: 0.0 };
        after.grading.blending = 20.0;
        after.clarity = 30.0;
        after.noise = 15.0;
        after.sharpness = Sharpness { radius: 2.0, ..Sharpness::default() };
        after.vignette = Vignette { midpoint: 20.0, ..Vignette::default() };
        after.grain = Grain { size: 60.0, ..Grain::default() };

        let mut own = Adjustments { exposure: -2.0, contrast: 8.0, ..Adjustments::default() };
        own.ranges.red = ColorRange { hue: 1.0, saturation: 2.0, luminance: 3.0 };
        own.curves.master = vec![CurvePoint::new(0.0, 5.0), CurvePoint::new(255.0, 255.0)];
        own.sharpness = Sharpness { amount: 50.0, protection: 60.0, ..Sharpness::default() };
        own.vignette = Vignette { amount: -40.0, feather: 80.0, ..Vignette::default() };
        own.grain = Grain { amount: 20.0, size: 10.0, roughness: 70.0 };
        let changed = own.with_changes(&before, &after);
        assert_eq!((changed.exposure, changed.contrast, changed.tint), (-2.0, 8.0, 4.0));
        assert_eq!(changed.ranges.red, ColorRange { hue: 1.0, saturation: 0.0, luminance: 3.0 });
        assert_eq!((&changed.curves.master, &changed.curves.blue), (&own.curves.master, &after.curves.blue));
        assert_eq!((changed.grading, changed.look), (after.grading.clone(), look(80.0)));
        assert_eq!((changed.clarity, changed.vignette), (30.0, Vignette { midpoint: 20.0, ..own.vignette }));
        assert_eq!((changed.noise, changed.sharpness), (15.0, Sharpness { radius: 2.0, ..own.sharpness }));
        assert_eq!(changed.grain, Grain { size: 60.0, ..own.grain });
        assert_eq!(own.with_changes(&before, &before), own);
        let newer = Adjustments { exposure: 3.0, process: Some(PROCESS), ..before.clone() };
        assert_eq!(own.with_changes(&newer, &newer), own);
        let same = Adjustments { exposure: 1.0, ..newer.clone() };
        for before in [&before, &same] {
            let changed = own.with_changes(before, &newer);
            assert_eq!((changed.exposure, changed.process), (3.0, Some(PROCESS)), "one with the other");
        }
        assert_eq!(before.with_changes(&before, &after), after);
    }

    /// The file is for the tests of other clients.
    #[test]
    fn the_shared_cases_hold() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            settings: Adjustments,
            current: Adjustments,
            result: Adjustments,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../style-cases.json")).expect("the cases are readable");
        for Case { name, settings, current, result } in cases {
            assert_eq!(settings.styled(&current), result, "{name}");
        }
    }

    /// The file is for the tests of other clients.
    #[test]
    fn the_shared_cases_of_the_way_to_fitted_settings_hold() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            own: Adjustments,
            fitted: Adjustments,
            strength: f64,
            result: Adjustments,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../towards-cases.json")).expect("the cases are readable");
        for Case { name, own, fitted, strength, result } in cases {
            assert_eq!(own.towards(&fitted, strength), result, "{name}");
        }
    }

    #[test]
    fn only_rounding_makes_no_difference() {
        let all = adjustments(everything());
        for path in [
            "/exposure",
            "/tint",
            "/evenLight",
            "/clarity",
            "/sharpness/radius",
            "/colorNoise",
            "/vignette/amount",
            "/vignette/feather",
            "/grain/amount",
            "/grain/roughness",
            "/curves/blue/1/y",
            "/ranges/purple/luminance",
            "/grading/global/saturation",
            "/grading/blending",
            "/look/strength",
        ] {
            let moved = |by: f64| {
                let mut value = everything();
                let number = value.pointer_mut(path).expect("there");
                *number = json!(number.as_f64().expect("a number") - by);
                adjustments(value)
            };
            assert!(all.is_nearly(&moved(1e-9)), "{path}");
            assert!(!all.is_nearly(&moved(0.01)), "{path}");
        }
        for (path, other) in [
            ("/look/name", json!("Another film")),
            ("/look/lut", json!("1".repeat(64))),
            ("/curves/red", json!([])),
            ("/look", json!(null)),
        ] {
            let mut value = everything();
            *value.pointer_mut(path).expect("there") = other;
            assert!(!all.is_nearly(&adjustments(value)), "{path}");
        }
    }
}
