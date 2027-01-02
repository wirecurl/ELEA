//! Improvements of the sky, or of the persons or the subject of a photo, at a touch.

use elea_color::{SkyTones, SubjectTones};
use elea_editing::masks::Full;
use elea_editing::{
    Improved, Improvement, Laid, Unsuited, improvement_in, starts_on_sky, starts_on_subject, with_improvement,
};
use elea_protocol::{Mask, MaskSubject};
use jni::objects::{JByteArray, JString};
use jni::sys::{jboolean, jint};
use serde_json::{Value, json};

use crate::colour::base;
use crate::export::exported;
use crate::masks::read;
use crate::{Error, Rows, found};

fn start((improvement, start): (Improvement, Result<u8, Unsuited>)) -> Value {
    match start {
        Ok(strength) => json!({ "improvement": improvement, "strength": strength }),
        Err(unsuited) => json!({ "improvement": improvement, "unsuited": unsuited }),
    }
}

fn laid(Laid { improvement, strength, subject, masks }: &Laid) -> Value {
    json!({ "improvement": improvement, "strength": strength, "subject": subject, "masks": masks })
}

/// As `elea.core.Full`.
const fn full_name(full: Full) -> &'static str {
    match full {
        Full::Masks => "MASKS",
        Full::Parts => "PARTS",
        Full::Shapes => "SHAPES",
        Full::Subjects => "SUBJECTS",
        Full::OtherSubject => "OTHER_SUBJECT",
    }
}

exported! { "elea.engine.Native"
    /// How strong each improvement of the sky, or else of a subject, begins in a photo, or why it does not suit it.
    /// `pixels` are all of the photo without its edit, small and in sRGB, and `map` is where the server found it. Null
    /// when nothing of it is clearly there.
    fn improvement_starts<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        map: JByteArray<'local>,
        across: jint,
        down: jint,
        is_sky: jboolean,
    ) -> JString<'local> {
        let Some(map) = found(env, &map, across, down)? else { return Ok(JString::null()) };
        let rows = Rows::new(0..height, width, height)?;
        let pixels = rows.read(env, &pixels)?;
        let colours: Vec<u8> = pixels.as_chunks::<4>().0.iter().flat_map(|[red, green, blue, _]| [*red, *green, *blue]).collect();
        let starts = if is_sky {
            SkyTones::new(&colours, rows.full, &map).map(|sky| starts_on_sky(&sky))
        } else {
            SubjectTones::new(&colours, rows.full, &map).map(|subject| starts_on_subject(&subject))
        };
        match starts {
            Some(starts) => Ok(env.new_string(json!(starts.map(start)).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// Those that some masks have: that of the sky, and that of the persons or the subject, each null for none.
    fn improvements_in<'local>(env, masks: JString<'local>, is_from_light: jboolean) -> JString<'local> {
        let masks: Vec<Mask> = read(env, &masks)?;
        let found = [Improved::Sky, Improved::Subject]
            .map(|improved| improvement_in(&masks, improved, base(is_from_light)).as_ref().map(laid));
        Ok(env.new_string(json!(found).to_string())?)
    }

    /// Some `masks` with another improvement of `subject` in the place of the one they have, or with none for null, or
    /// else of what they are `full`.
    fn with_improvement_of<'local>(
        env,
        masks: JString<'local>,
        subject: JString<'local>,
        improvement: JString<'local>,
        strength: jint,
        is_from_light: jboolean,
    ) -> JString<'local> {
        let masks: Vec<Mask> = read(env, &masks)?;
        let subject: MaskSubject = read(env, &subject)?;
        let next = if improvement.is_null() {
            None
        } else {
            let strength = u8::try_from(strength).ok().filter(|strength| (1..=100).contains(strength));
            Some((read(env, &improvement)?, strength.ok_or(Error::Mask)?))
        };
        let made = match with_improvement(&masks, next, &subject, base(is_from_light)) {
            Ok(masks) => json!({ "masks": masks }),
            Err(full) => json!({ "full": full_name(full) }),
        };
        Ok(env.new_string(made.to_string())?)
    }
}
