//! Light and colour of a photo while they are changed, as JSON: `adjustments` and `style` as the server has them, either
//! left out when there is none. Kotlin keeps them, for that is what outlasts the end of the app.

use elea_editing::{Colour, Setting};
use elea_protocol::Adjustments;
use jni::Env;
use jni::objects::{JDoubleArray, JString};
use jni::sys::{jdouble, jint};
use serde_json::{Map, Value, json};

use crate::Error;
use crate::export::exported;

/// In the order of `elea.engine.Setting`.
const SETTINGS: [Setting; 11] = [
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
];

const FIELDS: [&str; 2] = ["adjustments", "style"];

/// What cannot be read is none.
pub(crate) fn read(text: &str) -> Colour {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    Colour::of_json(FIELDS.map(|name| json.get(name).cloned().unwrap_or_default()))
}

pub(crate) fn written(colour: &Colour) -> String {
    let fields = FIELDS.into_iter().zip(colour.json());
    let set = fields.filter(|(_, value)| value.as_object().is_some_and(|fields| !fields.is_empty()));
    Value::Object(set.map(|(name, value)| (name.to_owned(), value)).collect::<Map<_, _>>()).to_string()
}

pub(crate) fn text(env: &Env, colour: &JString) -> Result<String, Error> {
    Ok(colour.try_to_string(env)?)
}

exported! { "elea.engine.Native"
    /// The one text there is for the same light and colour.
    fn colour<'local>(env, colour: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        Ok(env.new_string(written(&colour))?)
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
        Ok(env.new_string(written(&without))?)
    }

    /// Adjustments without what is right for one photo only.
    fn without_exposure<'local>(env, adjustments: JString<'local>) -> JString<'local> {
        let adjustments = serde_json::from_str(&text(env, &adjustments)?).unwrap_or_default();
        Ok(env.new_string(json!(elea_editing::without_exposure(&adjustments)).to_string())?)
    }

    fn amounts<'local>(env, colour: JString<'local>) -> JDoubleArray<'local> {
        let adjustments = read(&text(env, &colour)?).adjustments;
        let amounts = env.new_double_array(SETTINGS.len())?;
        amounts.set_region(env, 0, &SETTINGS.map(|setting| setting.of(&adjustments)))?;
        Ok(amounts)
    }

    /// With another value of one setting, which leaves the style as strong as it is.
    fn with_amount<'local>(env, colour: JString<'local>, setting: jint, value: jdouble) -> JString<'local> {
        let setting = usize::try_from(setting).ok().and_then(|index| SETTINGS.get(index)).ok_or(Error::Setting)?;
        let colour = read(&text(env, &colour)?).with_amount(*setting, value);
        Ok(env.new_string(written(&colour))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_outlasts_that_what_it_does_is_taken_back_by_hand() {
        let brighter = json!({ "exposure": 1.0 });
        let style = json!({ "strength": 100.0, "adjustments": brighter, "own": {}, "fitted": brighter });
        let before = json!({ "adjustments": brighter, "style": style }).to_string();
        let plain = written(&read(&before).with_amount(Setting::Exposure, 0.0));
        let fields: Value = serde_json::from_str(&plain).expect("JSON");
        assert_eq!(fields.get("adjustments"), None);
        assert_eq!(fields["style"]["adjustments"], brighter);
        let after = read(&plain).with_amount(Setting::Contrast, 5.0);
        assert_eq!(after.json()[1]["own"], json!({ "contrast": 5.0 }));
    }

    #[test]
    fn what_is_no_light_and_colour_is_none() {
        for text in ["", "null", "[]", "7", r#"{"adjustments": {}, "style": null}"#] {
            assert_eq!(written(&read(text)), "{}", "{text}");
        }
    }
}
