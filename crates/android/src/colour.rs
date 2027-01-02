//! Light and colour of a photo while they are changed, as JSON: `adjustments` and `style` as the server has them, either
//! left out when there is none, and `raw` where they start from the light behind a RAW. Kotlin keeps them, for that is
//! what outlasts the end of the app.

use elea_color::Base;
use elea_editing::{Channel, ColorPart, Colour, Section, Setting};
use elea_protocol::{Adjustments, CurvePoint, Exposing, Grain, Mask, RAW_PROCESS, Vignette, newest_process};
use jni::Env;
use jni::objects::{JDoubleArray, JString};
use jni::sys::{jboolean, jdouble, jint};
use serde_json::{Map, Value, json};

use crate::Error;
use crate::export::exported;
use crate::masks;

/// In the order of `elea.engine.Setting`. After them come the parts of the ranges and then those of the tones.
pub(crate) const SETTINGS: [Setting; 28] = [
    Setting::Exposure,
    Setting::Contrast,
    Setting::Highlights,
    Setting::Shadows,
    Setting::Whites,
    Setting::Blacks,
    Setting::EvenLight,
    Setting::Temperature,
    Setting::Tint,
    Setting::Vibrance,
    Setting::Saturation,
    Setting::Texture,
    Setting::Clarity,
    Setting::Dehaze,
    Setting::Sharpness,
    Setting::SharpnessRadius,
    Setting::SharpnessProtection,
    Setting::Noise,
    Setting::ColorNoise,
    Setting::Vignette,
    Setting::VignetteMidpoint,
    Setting::VignetteFeather,
    Setting::VignetteRoundness,
    Setting::Grain,
    Setting::GrainSize,
    Setting::GrainRoughness,
    Setting::Balance,
    Setting::Blending,
];
const PARTS: [ColorPart; 3] = [ColorPart::Hue, ColorPart::Saturation, ColorPart::Luminance];
const RANGES: usize = 8;
const TONES: usize = 4;

const FIELDS: [&str; 2] = ["adjustments", "style"];
const RAW: &str = "raw";

fn settings() -> impl Iterator<Item = Setting> {
    let ranges = (0..RANGES).flat_map(|index| PARTS.map(|part| Setting::Range(index, part)));
    let tones = (0..TONES).flat_map(|index| PARTS.map(|part| Setting::Tone(index, part)));
    SETTINGS.into_iter().chain(ranges).chain(tones)
}

/// The one of `all` that Kotlin counts as `number`.
fn counted<T>(all: impl IntoIterator<Item = T>, number: jint) -> Result<T, Error> {
    usize::try_from(number).ok().and_then(|index| all.into_iter().nth(index)).ok_or(Error::Setting)
}

fn channel(number: jint) -> Result<Channel, Error> {
    counted([Channel::All, Channel::Red, Channel::Green, Channel::Blue], number)
}

fn section(number: jint) -> Result<Section, Error> {
    counted([Section::Curves, Section::Ranges, Section::Grading], number)
}

/// A point has two numbers.
fn numbers<'local>(env: &mut Env<'local>, points: &[CurvePoint]) -> Result<JDoubleArray<'local>, Error> {
    let numbers: Vec<_> = points.iter().flat_map(|point| [point.x, point.y]).collect();
    let array = env.new_double_array(numbers.len())?;
    array.set_region(env, 0, &numbers)?;
    Ok(array)
}

/// What cannot be read is none.
pub(crate) fn read(text: &str) -> Colour {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    let is_from_light = json.get(RAW).and_then(Value::as_u64).is_some_and(|process| process != 0);
    let colour = Colour::of_json(FIELDS.map(|name| json.get(name).cloned().unwrap_or_default()));
    colour.starting_from(base(is_from_light))
}

pub(crate) const fn base(is_from_light: jboolean) -> Base {
    if is_from_light { Base::Light } else { Base::Picture }
}

pub(crate) fn written(colour: &Colour) -> String {
    let fields = FIELDS.into_iter().zip(colour.json());
    let set = fields.filter(|(_, value)| value.as_object().is_some_and(|fields| !fields.is_empty()));
    let raw = (colour.base == Base::Light).then(|| (RAW, json!(RAW_PROCESS)));
    Value::Object(set.chain(raw).map(|(name, value)| (name.to_owned(), value)).collect::<Map<_, _>>()).to_string()
}

pub(crate) fn text(env: &Env, colour: &JString) -> Result<String, Error> {
    Ok(colour.try_to_string(env)?)
}

pub(crate) fn exposing_from(env: &Env, exposing: &JString) -> Result<Exposing, Error> {
    serde_json::from_str(&text(env, exposing)?).map_err(|_| Error::Setting)
}

exported! { "elea.engine.Native"
    /// The one text there is for the same light and colour.
    fn colour<'local>(env, colour: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        Ok(env.new_string(written(&colour))?)
    }

    /// Whether this version knows all it does.
    fn is_all_known<'local>(env, colour: JString<'local>) -> jboolean {
        Ok(read(&text(env, &colour)?).is_all_known())
    }

    /// The part of it that is drawn.
    fn adjustments<'local>(env, colour: JString<'local>) -> JString<'local> {
        let [adjustments, _] = read(&text(env, &colour)?).json();
        Ok(env.new_string(if adjustments.is_null() { "{}".to_owned() } else { adjustments.to_string() })?)
    }

    /// What of light and colour shows where their look cannot be drawn.
    fn without_look<'local>(env, colour: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        let adjustments = Adjustments { look: None, ..colour.adjustments };
        let without = Colour::of_json([json!(adjustments), Value::Null]);
        Ok(env.new_string(written(&without.starting_from(colour.base)))?)
    }

    /// What of it changes light and colour: neither what comes before, sharpness and noise reduction, nor what comes last,
    /// the vignette and the grain.
    fn developing<'local>(env, colour: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        let adjustments = colour.adjustments.without_detail();
        let adjustments = Adjustments { vignette: Vignette::default(), grain: Grain::default(), ..adjustments };
        let developing = Colour::of_json([json!(adjustments), Value::Null]);
        Ok(env.new_string(written(&developing.starting_from(colour.base)))?)
    }

    /// Adjustments without what is right for one photo only.
    fn without_exposure<'local>(env, adjustments: JString<'local>) -> JString<'local> {
        let adjustments = serde_json::from_str(&text(env, &adjustments)?).unwrap_or_default();
        Ok(env.new_string(json!(elea_editing::without_exposure(&adjustments)).to_string())?)
    }

    fn amounts<'local>(env, colour: JString<'local>) -> JDoubleArray<'local> {
        let adjustments = read(&text(env, &colour)?).adjustments;
        let values: Vec<_> = settings().map(|setting| setting.of(&adjustments)).collect();
        let amounts = env.new_double_array(values.len())?;
        amounts.set_region(env, 0, &values)?;
        Ok(amounts)
    }

    /// How a further exposure changes the light of a photo with these masks, for [`with_amount`] and [`settled`].
    fn exposing<'local>(env, colour: JString<'local>, masks: JString<'local>, editing: jint) -> JString<'local> {
        let editing = u32::try_from(editing).unwrap_or(0);
        let exposing = read(&text(env, &colour)?).exposing(&masks::read::<Vec<_>>(env, &masks)?, newest_process(editing));
        Ok(env.new_string(json!(exposing).to_string())?)
    }

    /// Made to agree with the masks on how exposure changes light, after a change; `before` is that of the state it began
    /// with.
    fn settled<'local>(env, colour: JString<'local>, masks: JString<'local>, before: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?).settled(&masks::read::<Vec<_>>(env, &masks)?, exposing_from(env, &before)?);
        Ok(env.new_string(written(&colour))?)
    }

    /// Whether it starts from the light behind a RAW.
    fn is_from_light<'local>(env, colour: JString<'local>) -> jboolean {
        Ok(read(&text(env, &colour)?).base == Base::Light)
    }

    /// The same numbers for another start.
    fn starting_from<'local>(env, colour: JString<'local>, is_from_light: jboolean) -> JString<'local> {
        let colour = read(&text(env, &colour)?).starting_from(base(is_from_light));
        Ok(env.new_string(written(&colour))?)
    }

    /// Whether it or one of the masks asks for other light than that of the picture.
    fn asks_for_light<'local>(env, colour: JString<'local>, masks: JString<'local>) -> jboolean {
        Ok(read(&text(env, &colour)?).asks_for_light(&masks::read::<Vec<_>>(env, &masks)?))
    }

    /// `colour` and `masks` that do the same from the other start.
    fn carried<'local>(
        env,
        colour: JString<'local>,
        masks: JString<'local>,
        is_from_light: jboolean,
    ) -> JString<'local> {
        let mut masks: Vec<Mask> = masks::read(env, &masks)?;
        let colour = read(&text(env, &colour)?).carried(base(is_from_light), &mut masks);
        Ok(env.new_string(json!({ "colour": written(&colour), "masks": masks }).to_string())?)
    }

    /// As it is copied to a photo that had the light and colour `had` and keeps its `masks`, and which `has_light` behind
    /// it or not.
    fn copied<'local>(
        env,
        colour: JString<'local>,
        had: JString<'local>,
        masks: JString<'local>,
        has_light: jboolean,
    ) -> JString<'local> {
        let (colour, had) = (read(&text(env, &colour)?), read(&text(env, &had)?).base);
        let masks: Vec<Mask> = masks::read(env, &masks)?;
        let base = had.after_copy(colour.base, &masks, || Ok::<_, Error>(has_light))?;
        let mut colour = colour.carried(base, &mut []);
        if !colour.asks_for_light(&masks) {
            colour.base = Base::Picture;
        }
        Ok(env.new_string(written(&colour))?)
    }

    /// With another value of one setting, which leaves the style as strong as it is.
    fn with_amount<'local>(
        env,
        colour: JString<'local>,
        setting: jint,
        value: jdouble,
        exposing: JString<'local>,
    ) -> JString<'local> {
        let (setting, exposing) = (counted(settings(), setting)?, exposing_from(env, &exposing)?);
        let colour = read(&text(env, &colour)?).with_amount(setting, value, exposing);
        Ok(env.new_string(written(&colour))?)
    }

    fn curve<'local>(env, colour: JString<'local>, channel: jint) -> JDoubleArray<'local> {
        let points = read(&text(env, &colour)?).curve(self::channel(channel)?);
        numbers(env, &points)
    }

    fn curve_line<'local>(env, colour: JString<'local>, channel: jint) -> JDoubleArray<'local> {
        let points = read(&text(env, &colour)?).curve_line(self::channel(channel)?);
        numbers(env, &points)
    }

    fn with_point_moved<'local>(
        env,
        colour: JString<'local>,
        channel: jint,
        index: jint,
        x: jdouble,
        y: jdouble,
    ) -> JString<'local> {
        let index = usize::try_from(index).map_err(|_| Error::Setting)?;
        let colour = read(&text(env, &colour)?).with_point_moved(self::channel(channel)?, index, x, y);
        Ok(env.new_string(written(&colour))?)
    }

    /// Null when there is no room for it.
    fn with_point<'local>(env, colour: JString<'local>, channel: jint, x: jdouble, y: jdouble) -> JString<'local> {
        match read(&text(env, &colour)?).with_point(self::channel(channel)?, x, y) {
            Some((colour, _)) => Ok(env.new_string(written(&colour))?),
            None => Ok(JString::null()),
        }
    }

    /// Null when there is no room for one more point.
    fn with_curve_split<'local>(env, colour: JString<'local>, channel: jint) -> JString<'local> {
        match read(&text(env, &colour)?).with_curve_split(self::channel(channel)?) {
            Some((colour, _)) => Ok(env.new_string(written(&colour))?),
            None => Ok(JString::null()),
        }
    }

    fn without_point<'local>(env, colour: JString<'local>, channel: jint, index: jint) -> JString<'local> {
        let index = usize::try_from(index).map_err(|_| Error::Setting)?;
        let colour = read(&text(env, &colour)?).without_point(self::channel(channel)?, index);
        Ok(env.new_string(written(&colour))?)
    }

    fn has<'local>(env, colour: JString<'local>, section: jint) -> jboolean {
        Ok(read(&text(env, &colour)?).has(self::section(section)?))
    }

    fn without<'local>(env, colour: JString<'local>, section: jint) -> JString<'local> {
        let colour = read(&text(env, &colour)?).without(self::section(section)?);
        Ok(env.new_string(written(&colour))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_outlasts_that_what_it_does_is_taken_back_by_hand() {
        let (old, brighter) = (Exposing::First(None), json!({ "exposure": 1.0 }));
        let style = json!({ "strength": 100.0, "adjustments": brighter, "own": {}, "fitted": brighter });
        let before = json!({ "adjustments": brighter, "style": style }).to_string();
        let plain = written(&read(&before).with_amount(Setting::Exposure, 0.0, old));
        let fields: Value = serde_json::from_str(&plain).expect("JSON");
        assert_eq!(fields.get("adjustments"), None);
        assert_eq!(fields["style"]["adjustments"], brighter);
        let after = read(&plain).with_amount(Setting::Contrast, 5.0, old);
        assert_eq!(after.json()[1]["own"], json!({ "contrast": 5.0 }));
    }

    #[test]
    fn what_starts_from_the_light_says_so_until_nothing_asks_for_it() {
        let lit = json!({ "adjustments": { "temperature": 40.0 }, "raw": 1 }).to_string();
        assert_eq!(written(&read(&lit)), lit);
        assert_eq!(read(&lit).base, Base::Light);
        for raw in [json!(0), json!(null), json!("1"), json!(-1)] {
            let text = json!({ "adjustments": { "temperature": 40.0 }, "raw": raw }).to_string();
            assert_eq!(read(&text).base, Base::Picture, "{text}");
        }
        let settled = |text: &str, masks: &[Mask]| written(&read(text).settled(masks, Exposing::First(None)));
        assert_eq!(settled(&lit, &[]), lit);
        assert_eq!(settled(r#"{"adjustments":{"contrast":5.0},"raw":1}"#, &[]), r#"{"adjustments":{"contrast":5.0}}"#);
        let warm: Mask = serde_json::from_value(json!({ "adjustments": { "temperature": 9.0 } })).expect("a mask");
        assert_eq!(settled(r#"{"raw":1}"#, &[warm]), r#"{"raw":1}"#);
        assert_eq!(settled(r#"{"raw":1}"#, &[]), "{}");
    }

    #[test]
    fn what_is_no_light_and_colour_is_none() {
        for text in ["", "null", "[]", "7", r#"{"adjustments": {}, "style": null}"#] {
            assert_eq!(written(&read(text)), "{}", "{text}");
        }
    }
}
