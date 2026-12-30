//! Lays a style on a photo so that the finished picture is good: what looks fine on a well exposed photo crushes a dark
//! one, bleaches a bright one and doubles a cast.
//!
//! 1. The photo is brought carefully to the point styles are made for: [`corrected`].
//! 2. What the style does to a well exposed photo tells what its author meant. Where the photo already is on the way
//!    there, the style is to do less.
//! 3. A few sliders and the strength of the style are chosen so that the finished picture comes closest to that, loses
//!    no light or shadow the style does not mean to lose, and leaves skin believable.
//!
//! The results are ordinary settings. Nothing here depends on anything but the arguments.

use std::sync::Arc;

use elea_protocol::{Adjustments, ColorRange, ColorRanges, Exposing, MAX_AMOUNT, MAX_EXPOSURE, settle};

use crate::base::Base;
use crate::color::{from_oklab, smooth};
use crate::cube::Cube;
use crate::develop::{Develop, UnknownLook};
use crate::space::{Rgb, Space, apply, encode, inverse};

mod correct;
mod model;
mod picture;
mod scene;
pub mod solve;

pub use picture::Picture;
use scene::{Scene, Skin, Tone, cut, sunk};
use solve::{Unknown, solve};

/// How much darker white may become before it looks grey.
const GREYED: f64 = 0.08;
/// The part of a style's own colours that is to be left of it, and the least it eases off where a photo is already on the
/// way it goes.
const RECOGNISED: f64 = 0.9;
const EASED: f64 = 0.7;
/// The encoded grey that shows how far a style lifts black.
const NEAR_BLACK: Rgb = [0.02; 3];
/// Lightnesses at which greys are followed through the settings.
const GREYS: [f64; 3] = [0.35, 0.6, 0.85];

/// `own`, the settings a user made, with all of `style` laid on the photo: [`fitted`], or [`corrected`] for a style that
/// sets nothing. `imported` is the table of the look of `style`, or for the correction that of `own`; `exposing` tells how
/// an exposure that comes of it changes light.
pub fn with_style(
    picture: &Picture,
    own: &Adjustments,
    style: &Adjustments,
    imported: Option<&Arc<Cube>>,
    exposing: Exposing,
) -> Result<Adjustments, UnknownLook> {
    let own = &Adjustments { process: exposing.process_with(style), ..own.clone() };
    let mut found = if style.is_neutral() {
        corrected(picture, own, imported.cloned())
    } else {
        fitted(picture, own, style, imported)
    }?;
    settle(&mut found, None, &[], None);
    Ok(found)
}

/// `own`, the settings a user made, with what the photo lacks beside them. What `own` sets stays as it is, white
/// balance as one, so a photo that was corrected before is not corrected again. An exposure it lacks changes light by the
/// `process` of `own`. `imported` is the table of its look.
pub fn corrected(
    picture: &Picture,
    own: &Adjustments,
    imported: Option<Arc<Cube>>,
) -> Result<Adjustments, UnknownLook> {
    let develop = picture.develop(own, imported.clone())?;
    let Some(scene) = Scene::new(&picture.tones(develop.in_space(Space::Srgb))) else { return Ok(own.clone()) };
    let mut wanted = correct::light(&scene);
    if own.temperature == 0.0 && own.tint == 0.0 {
        [wanted.temperature, wanted.tint] = correct::white(scene.cast);
        wanted.temperature = picture.base.slider(wanted.temperature);
    }
    let mut result = own.clone();
    if own.exposure == 0.0 {
        result.exposure = wanted.exposure;
    }
    for (value, wanted) in sliders(&mut result).into_iter().zip(sliders(&mut wanted)) {
        if *value == 0.0 {
            *value = *wanted;
        }
    }
    if !scene.toned && own.ranges.orange == ColorRange::default() && own.ranges.red == ColorRange::default() {
        lean(picture, &mut result, imported)?;
    }
    Ok(whole_steps(result, own))
}

/// Turns skin towards a light gold. Its hues lie in the range of orange and, the pinker it is, that of red.
fn lean(picture: &Picture, settings: &mut Adjustments, imported: Option<Arc<Cube>>) -> Result<(), UnknownLook> {
    const TRIED: f64 = 10.0;
    let tones = picture.tones(picture.develop(settings, imported.clone())?.in_space(Space::Srgb));
    let is_skin: Vec<f64> = tones.iter().map(Tone::skin).collect();
    let Some(skin) = Skin::new(&tones, &is_skin) else { return Ok(()) };
    let mut tried = settings.clone();
    (tried.ranges.red.hue, tried.ranges.orange.hue) = (TRIED, TRIED);
    let turned = Skin::new(&picture.tones(picture.develop(&tried, imported)?.in_space(Space::Srgb)), &is_skin);
    let turned = turned.map_or(0.0, |turned| (turned.hue - skin.hue) / TRIED);
    settings.ranges.orange = correct::skin(skin, turned);
    settings.ranges.red.hue = settings.ranges.orange.hue.max(0.0);
    Ok(())
}

/// `style` laid on a photo that has the settings `own`, at full strength.
///
/// As with [`Adjustments::styled`], a style that is nothing but a look leaves all else that `own` sets, and any other
/// replaces it but for exposure and white balance, to which a style's own are added: its author meant them for a photo
/// that was right without. Light is evened out, haze and noise are taken away and edges sharpened as far as in `own`
/// unless the style asks for it, too.
/// What stays of `own` stays exactly: only what it leaves neutral is chosen for the photo. `own` must not hold an earlier
/// style, or both add up. All of the exposure changes light by the `process` of `own`. `imported` is the table of the look
/// of `style`.
pub fn fitted(
    picture: &Picture,
    own: &Adjustments,
    style: &Adjustments,
    imported: Option<&Arc<Cube>>,
) -> Result<Adjustments, UnknownLook> {
    let only_a_look = style.look.is_some() && (Adjustments { look: None, ..style.clone() }).is_neutral();
    let kept = if only_a_look {
        Adjustments { look: None, ..own.clone() }
    } else {
        let Adjustments { exposure, process, temperature, tint, .. } = *own;
        let even_light = if style.even_light == 0.0 { own.even_light } else { style.even_light };
        let dehaze = if style.dehaze == 0.0 { own.dehaze } else { style.dehaze };
        let Adjustments { sharpness, noise, color_noise, .. } = style.or_detail_of(own);
        let light = Adjustments { exposure, process, even_light, temperature, tint, dehaze, ..Adjustments::default() };
        Adjustments { sharpness, noise, color_noise, ..light }
    };
    // Refuses an unknown look before anything counts on it.
    let effect = Effect::new(style, imported)?;
    let mut base = corrected(picture, &kept, None)?;
    if effect.is_monochrome() {
        // Skin has no hue there.
        base.ranges = kept.ranges.clone();
    }
    let laid = Laid { kept: &kept, base: &base, style, of: picture.base, only_a_look };
    let before = picture.tones(picture.develop(&base, None)?.in_space(Space::Srgb));
    let Some(scene) = Scene::new(&before) else { return Ok(laid.with(&[], &[])) };
    let whole = picture.develop(&laid.with(&[], &[]), imported.cloned())?;
    let goal = Goal::new(before, &picture.tones(whole.in_space(Space::Srgb)), &scene, &effect);
    let knobs = laid.free_knobs(&effect, &scene);
    let unknowns: Vec<Unknown> = knobs.iter().map(|knob| knob.unknown()).collect();
    let found = solve(&unknowns, |values| {
        match picture.develop(&laid.with(&knobs, values), imported.cloned()) {
            Ok(develop) => goal.misses(picture, &develop),
            // Already refused above.
            Err(UnknownLook(_)) => Vec::new(),
        }
    });
    Ok(whole_steps(laid.with(&knobs, &found), &kept))
}

/// What a style does to a well exposed photo.
#[derive(Debug)]
struct Effect {
    /// The photo before it, which is what a usual one is like.
    usual: Finish,
    lighter: f64,
    /// These two are factors.
    spread: f64,
    chroma: f64,
    sunk: f64,
    cut: f64,
    vivid: f64,
    /// How far colours move on average.
    moved: f64,
    /// The colour of each of [`GREYS`].
    greys: [Rgb; 3],
    /// The lightness of [`NEAR_BLACK`].
    black: f64,
}

/// Numbers about a finished picture.
#[derive(Debug)]
struct Finish {
    light: f64,
    spread: f64,
    chroma: f64,
    sunk: f64,
    cut: f64,
    vivid: f64,
}

/// What the finished picture should be like.
#[derive(Debug)]
struct Goal {
    light: f64,
    spread: f64,
    chroma: f64,
    sunk: f64,
    cut: f64,
    vivid: f64,
    /// Greys in the light of the photo, with the direction the style colours them in and how far that may go.
    greys: Vec<(Rgb, [f64; 2], f64)>,
    /// The photo before the style, and how far its colours may move.
    before: Vec<Tone>,
    moved: f64,
    character: Character,
    black: f64,
    skin: Option<Skin>,
    /// How much each sample looks like skin.
    is_skin: Vec<f64>,
    /// Dark skin and faces in the shade, and which samples they are. They drown long before the average of all skin.
    dark_skin: Option<(Skin, Vec<f64>)>,
    /// The lightness of white things, such as snow.
    white: Option<f64>,
}

/// Which way the whole style takes each colour of the photo, but for colours that are protected from it.
#[derive(Debug)]
struct Character {
    ways: Vec<[f64; 2]>,
    size: f64,
}

impl Finish {
    fn new(tones: &[Tone]) -> Self {
        let sum = |of: &dyn Fn(&Tone) -> f64| tones.iter().map(|tone| of(tone) * tone.weight).sum::<f64>();
        let whole = sum(&|tone| if tone.end { 0.0 } else { 1.0 }).max(f64::MIN_POSITIVE);
        let inner = |of: &dyn Fn(&Tone) -> f64| sum(&|tone| if tone.end { 0.0 } else { of(tone) }) / whole;
        let light = inner(&|tone| tone.lab[0]);
        Self {
            light,
            spread: inner(&|tone| (tone.lab[0] - light).powi(2)).sqrt(),
            chroma: inner(&Tone::chroma),
            sunk: inner(&|tone| sunk(tone.lab[0])),
            cut: inner(&|tone| cut(tone.peak)),
            vivid: inner(&|tone| smooth((tone.chroma() - 0.17) / 0.08)),
        }
    }
}

impl Effect {
    fn new(style: &Adjustments, imported: Option<&Arc<Cube>>) -> Result<Self, UnknownLook> {
        let develop = Develop::new(style, imported.cloned())?;
        let model = model::picture();
        let (plain, styled) = (model.tones(|color| color), model.tones(develop.in_space(Space::Srgb)));
        let (before, after) = (Finish::new(&plain), Finish::new(&styled));
        let of = |color| picture::lab(develop.in_space(Space::Srgb)(color));
        let greys = GREYS.map(|lightness| of([encode(lightness.powi(3)); 3]));
        Ok(Self {
            lighter: after.light - before.light,
            spread: after.spread / before.spread,
            chroma: after.chroma / before.chroma,
            sunk: (after.sunk - before.sunk).max(0.0),
            cut: (after.cut - before.cut).max(0.0),
            vivid: (after.vivid - before.vivid).max(0.0),
            moved: moved(&plain, &styled),
            greys,
            black: of(NEAR_BLACK)[0],
            usual: before,
        })
    }

    /// Whether nothing of the photo's own colour is left.
    fn is_monochrome(&self) -> bool {
        self.chroma < 0.7 && self.chroma * self.usual.chroma < 0.02
    }
}

/// The lightness of what is white `before`, unless that is next to nothing.
fn white(before: &[Tone], after: &[Tone]) -> Option<f64> {
    let (mut sum, mut whole) = (0.0, 0.0);
    for (before, after) in before.iter().zip(after) {
        let weight =
            after.weight * smooth((before.lab[0] - 0.8) / 0.1) * (1.0 - smooth((before.chroma() - 0.02) / 0.04));
        sum += after.lab[0] * weight;
        whole += weight;
    }
    (whole > 0.03).then(|| sum / whole)
}

/// How far colours are from what they were, on average and without their lightness.
fn moved(before: &[Tone], after: &[Tone]) -> f64 {
    let distance = |(before, after): (&Tone, &Tone)| {
        after.weight * (after.lab[1] - before.lab[1]).hypot(after.lab[2] - before.lab[2])
    };
    before.iter().zip(after).map(distance).sum()
}

/// The part of a change that is left to do when `here` is further than `usual` the way the change goes, by `room`.
fn remaining(change: f64, here: f64, usual: f64, room: f64) -> f64 {
    let ahead = if change > 0.0 { here - usual } else { usual - here };
    (1.0 - ahead / room).clamp(0.0, 1.0)
}

impl Character {
    fn new(before: &[Tone], whole: &[Tone], is_skin: &[f64], sure: f64) -> Self {
        let ways: Vec<[f64; 2]> = before
            .iter()
            .zip(whole)
            .zip(is_skin)
            .map(|((before, whole), skin)| {
                // Skin has rules of its own, and what glows is not to glow more.
                let glows = smooth((whole.chroma() - 0.15) / 0.08) * smooth((whole.chroma() - before.chroma()) / 0.02);
                let free = whole.weight * (1.0 - skin * sure) * (1.0 - glows);
                [1, 2].map(|axis| (whole.lab[axis] - before.lab[axis]) * free)
            })
            .collect();
        let size =
            ways.iter().zip(before.iter().zip(whole)).map(|(way, (before, whole))| along(*way, before, whole)).sum();
        Self { ways, size }
    }

    /// The part of the style that is left in `now`; `None` when it does next to nothing to these colours.
    fn left(&self, before: &[Tone], now: &[Tone]) -> Option<f64> {
        let sum: f64 =
            self.ways.iter().zip(before.iter().zip(now)).map(|(way, (before, now))| along(*way, before, now)).sum();
        (self.size > 1e-5).then(|| sum / self.size)
    }
}

/// How far a colour went along `way`.
fn along(way: [f64; 2], before: &Tone, now: &Tone) -> f64 {
    way[0] * (now.lab[1] - before.lab[1]) + way[1] * (now.lab[2] - before.lab[2])
}

impl Goal {
    fn new(before: Vec<Tone>, whole: &[Tone], scene: &Scene, effect: &Effect) -> Self {
        let now = Finish::new(&before);
        let lighter = effect.lighter * remaining(effect.lighter, now.light, effect.usual.light, 0.3);
        let wider = effect.spread - 1.0;
        let stronger = effect.chroma - 1.0;
        let monochrome = effect.is_monochrome();
        let greys = GREYS.into_iter().zip(effect.greys).map(|(lightness, tinted)| {
            let color = scene.cast.color.map(|axis| axis * scene.cast.sure);
            let tint = [tinted[1], tinted[2]];
            let size = tint[0].hypot(tint[1]);
            let direction = tint.map(|axis| if size > 0.0 { axis / size } else { 0.0 });
            let along = (color[0] * direction[0] + color[1] * direction[1]).max(0.0) * lightness;
            (grey(lightness, color), direction, (size.max(along) + 0.3 * size.min(along)).max(along + EASED * size))
        });
        let is_skin: Vec<f64> = before.iter().map(Tone::skin).collect();
        let skin = (!monochrome && !scene.toned).then(|| Skin::new(&before, &is_skin)).flatten();
        let sure = skin.map_or(0.0, |skin| skin.sure);
        let dark = |(tone, skin): (&Tone, &f64)| skin * (1.0 - smooth((tone.lab[0] - 0.42) / 0.16));
        let is_dark_skin: Vec<f64> = before.iter().zip(&is_skin).map(dark).collect();
        let dark_skin = skin.and_then(|_| Skin::new(&before, &is_dark_skin)).map(|skin| (skin, is_dark_skin));
        let character = Character::new(&before, whole, &is_skin, sure);
        let white = white(&before, &before);
        Self {
            light: now.light + lighter,
            spread: now.spread * (1.0 + wider * remaining(wider, now.spread, effect.usual.spread, 0.1).max(EASED)),
            chroma: now.chroma
                * (1.0 + stronger * remaining(stronger, now.chroma, effect.usual.chroma, 0.08).max(EASED)),
            // Which colours of a photo turn black is what makes a style in grey.
            sunk: now.sunk + effect.sunk + if monochrome { 0.08 } else { 0.01 },
            cut: now.cut + effect.cut + 0.005,
            vivid: now.vivid + effect.vivid,
            greys: if monochrome { Vec::new() } else { greys.collect() },
            moved: if monochrome { f64::INFINITY } else { effect.moved.max(RECOGNISED * moved(&before, whole)) },
            character,
            black: effect.black,
            before,
            skin,
            is_skin,
            dark_skin,
            white,
        }
    }

    /// How far what `develop` makes of the photo is from this, in units of what is tolerable.
    fn misses(&self, picture: &Picture, develop: &Develop) -> Vec<f64> {
        let develop = develop.in_space(Space::Srgb);
        let tones = picture.tones(&develop);
        let now = Finish::new(&tones);
        let above = |value: f64, most: f64, tolerance: f64| (value - most).max(0.0) / tolerance;
        // What a style does depends on the colours of the photo, too, so these three have some freedom.
        let off = |value: f64, goal: f64, less: f64, more: f64, tolerance: f64| {
            (above(value, goal + more, tolerance)) - above(goal - less, value, tolerance)
        };
        let mut misses = vec![
            off(now.light, self.light, 0.015, 0.015, 0.02),
            off(now.spread, self.spread, 0.01, 0.01, 0.012),
            off(now.chroma, self.chroma, 0.35 * self.chroma, 0.05 * self.chroma, 0.01),
            above(now.sunk, self.sunk, 0.015),
            above(now.cut, self.cut, 0.015),
            above(now.vivid, self.vivid, 0.01),
            // More than on a common photo when it consists of just the colours the style changes.
            above(moved(&self.before, &tones), self.moved, 0.006),
        ];
        if let Some(left) = self.character.left(&self.before, &tones) {
            misses.push(above(RECOGNISED, left, 0.05));
        }
        misses.push(above(self.black, picture::lab(develop(NEAR_BLACK))[0] + 0.02, 0.015));
        for (color, direction, most) in &self.greys {
            let [_, a, b] = picture::lab(develop(*color));
            misses.push(above(a * direction[0] + b * direction[1], *most, 0.008));
        }
        if let (Some(before), Some(white)) = (self.white, white(&self.before, &tones)) {
            misses.push(above(before - GREYED, white, 0.015));
        }
        if let Some(before) = self.skin
            && let Some(skin) = Skin::new(&tones, &self.is_skin)
        {
            let hue = (skin.hue - before.hue).clamp(-60.0, 60.0);
            misses.extend([
                before.sure * (hue.abs() - 6.0).max(0.0) / 3.0,
                before.sure * above(skin.chroma, (before.chroma * 1.2).max(0.06).min(before.chroma.max(0.12)), 0.006),
                before.sure * above(before.chroma * 0.6, skin.chroma, 0.008),
                before.sure * above(before.light - 0.03, skin.light, 0.02),
            ]);
        }
        if let Some((before, is_dark_skin)) = &self.dark_skin
            && let Some(skin) = Skin::new(&tones, is_dark_skin)
        {
            misses.push(before.sure * above(before.light - 0.02, skin.light, 0.012));
        }
        misses
    }
}

/// A grey thing of `lightness` in light of `color`, the axes of Oklab over lightness, in encoded sRGB.
fn grey(lightness: f64, color: [f64; 2]) -> Rgb {
    let working = from_oklab([lightness, color[0] * lightness, color[1] * lightness]);
    apply(&inverse(&Space::Srgb.to_working()), working).map(|channel| encode(channel.clamp(0.0, 1.0)))
}

/// What is chosen for a photo besides its correction. All but the strength are added to a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Knob {
    Strength,
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Temperature,
    Tint,
    Saturation,
    SkinSaturation,
    SkinHue,
}

impl Knob {
    fn unknown(self) -> Unknown {
        let (least, most, scale) = match self {
            Self::Strength => (0.55, 1.0, 0.3),
            Self::Exposure => (-1.0, 1.0, 0.4),
            Self::Contrast => (-60.0, 30.0, 30.0),
            Self::Highlights => (-60.0, 20.0, 35.0),
            Self::Shadows => (-20.0, 60.0, 35.0),
            Self::Whites | Self::Blacks => (-30.0, 40.0, 30.0),
            Self::Temperature | Self::Tint => (-25.0, 25.0, 12.0),
            Self::Saturation => (-40.0, 15.0, 16.0),
            Self::SkinSaturation => (-40.0, 20.0, 26.0),
            Self::SkinHue => (-35.0, 35.0, 20.0),
        };
        Unknown { start: if self == Self::Strength { 1.0 } else { 0.0 }, least, most, scale }
    }

    fn slider(self, settings: &mut Adjustments) -> Option<&mut f64> {
        Some(match self {
            Self::Strength => return None,
            Self::Exposure => &mut settings.exposure,
            Self::Contrast => &mut settings.contrast,
            Self::Highlights => &mut settings.highlights,
            Self::Shadows => &mut settings.shadows,
            Self::Whites => &mut settings.whites,
            Self::Blacks => &mut settings.blacks,
            Self::Temperature => &mut settings.temperature,
            Self::Tint => &mut settings.tint,
            Self::Saturation => &mut settings.saturation,
            Self::SkinSaturation => &mut settings.ranges.orange.saturation,
            Self::SkinHue => &mut settings.ranges.orange.hue,
        })
    }
}

/// A style on the settings of a photo.
struct Laid<'a> {
    kept: &'a Adjustments,
    /// `kept` with the correction of the photo.
    base: &'a Adjustments,
    style: &'a Adjustments,
    /// What the photo starts from.
    of: Base,
    only_a_look: bool,
}

impl Laid<'_> {
    fn free_knobs(&self, effect: &Effect, scene: &Scene) -> Vec<Knob> {
        use Knob::{
            Blacks, Contrast, Exposure, Highlights, Saturation, Shadows, SkinHue, SkinSaturation, Strength,
            Temperature, Tint, Whites,
        };
        let kept = self.kept;
        let own_white = kept.temperature != 0.0 || kept.tint != 0.0;
        let own_skin = kept.ranges.orange != ColorRange::default() || kept.ranges.red != ColorRange::default();
        let grey = effect.is_monochrome();
        [
            Strength,
            Exposure,
            Contrast,
            Highlights,
            Shadows,
            Whites,
            Blacks,
            Temperature,
            Tint,
            Saturation,
            SkinSaturation,
            SkinHue,
        ]
        .into_iter()
        .filter(|knob| match knob {
            // Half of a look in grey is a pale photo.
            Strength => !grey,
            Temperature | Tint => !own_white && !grey && !scene.toned,
            SkinHue | SkinSaturation => !own_skin && !grey && !scene.toned,
            Saturation => !grey && !scene.toned && kept.saturation == 0.0,
            other => other.slider(&mut kept.clone()).is_some_and(|slider| *slider == 0.0),
        })
        .collect()
    }

    fn with(&self, knobs: &[Knob], values: &[f64]) -> Adjustments {
        let strength = knobs.iter().position(|knob| *knob == Knob::Strength).map_or(1.0, |index| values[index]);
        let style = self.style.clone().at_strength(strength * 100.0);
        let mut result = if self.only_a_look {
            Adjustments { look: style.look, ..self.base.clone() }
        } else {
            let base = self.base;
            Adjustments {
                exposure: style.exposure + base.exposure,
                process: base.process,
                contrast: style.contrast + base.contrast,
                highlights: style.highlights + base.highlights,
                shadows: style.shadows + base.shadows,
                whites: style.whites + base.whites,
                blacks: style.blacks + base.blacks,
                even_light: base.even_light,
                dehaze: base.dehaze,
                sharpness: base.sharpness,
                noise: base.noise,
                color_noise: base.color_noise,
                temperature: self.of.slider(style.temperature + self.of.acting(base).temperature),
                tint: style.tint + base.tint,
                vibrance: style.vibrance + base.vibrance,
                ranges: ColorRanges {
                    red: ColorRange { hue: style.ranges.red.hue + base.ranges.red.hue, ..style.ranges.red },
                    orange: ColorRange {
                        hue: style.ranges.orange.hue + base.ranges.orange.hue,
                        saturation: style.ranges.orange.saturation + base.ranges.orange.saturation,
                        luminance: style.ranges.orange.luminance + base.ranges.orange.luminance,
                    },
                    ..style.ranges
                },
                ..style
            }
        };
        for (knob, value) in knobs.iter().zip(values) {
            if let Some(slider) = knob.slider(&mut result) {
                *slider += value;
            }
        }
        within(result)
    }
}

/// All sums back between the ends of their sliders.
fn within(mut settings: Adjustments) -> Adjustments {
    settings.exposure = settings.exposure.clamp(-MAX_EXPOSURE, MAX_EXPOSURE);
    for value in sliders(&mut settings) {
        *value = value.clamp(-MAX_AMOUNT, MAX_AMOUNT);
    }
    settings
}

/// Rounds what was added to `kept` to the steps the sliders have. Nobody sees a difference between two of them.
fn whole_steps(mut settings: Adjustments, kept: &Adjustments) -> Adjustments {
    settings.exposure = ((settings.exposure - kept.exposure) * 100.0).round() / 100.0 + kept.exposure;
    for (value, kept) in sliders(&mut settings).into_iter().zip(sliders(&mut kept.clone())) {
        *value = (*value - *kept).round() + *kept;
    }
    if let Some(look) = &mut settings.look {
        look.strength = look.strength.round();
    }
    settings
}

/// All that is ever chosen for a photo and ends at 100.
fn sliders(settings: &mut Adjustments) -> [&mut f64; 13] {
    let Adjustments { contrast, highlights, shadows, whites, blacks, temperature, tint, vibrance, saturation, .. } =
        settings;
    let ColorRanges { red: ColorRange { hue: red, .. }, orange, .. } = &mut settings.ranges;
    let ColorRange { hue, saturation: orange, luminance } = orange;
    [
        contrast,
        highlights,
        shadows,
        whites,
        blacks,
        temperature,
        tint,
        vibrance,
        saturation,
        red,
        hue,
        orange,
        luminance,
    ]
}
