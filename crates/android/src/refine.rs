//! Noise reduction and sharpening of a part of a photo.

use elea_detail::{Amounts, Detail};
use elea_editing::refine::{draw, needed};
use elea_protocol::Adjustments;
use jni::objects::{JByteArray, JIntArray, JString};
use jni::sys::{jdouble, jint, jlong};

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::retouch::{area, numbers};
use crate::{Error, Rows};

static REFININGS: Held<Detail> = Held::new();

exported! { "elea.engine.Native"
    /// Begins to take noise out of a picture and to sharpen it as `adjustments` say. It is `scale` times as large as its
    /// file. 0 when they leave it as it is.
    fn refining<'local>(env, adjustments: JString<'local>, scale: jdouble) -> jlong {
        let adjustments: Adjustments = serde_json::from_str(&text(env, &adjustments)?).unwrap_or_default();
        Ok(Detail::new(&Amounts::from(&adjustments), scale).map_or(0, |detail| REFININGS.keep(detail)))
    }

    /// The area of a picture of this size that it has to be told to draw a part of it, four numbers.
    fn refining_needs<'local>(
        env,
        refining: jlong,
        width: jint,
        height: jint,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> JIntArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let needed = needed(&*REFININGS.get(refining)?, area([left, top, right, bottom])?, size).ok_or(Error::Rows)?;
        numbers(env, std::iter::once(needed))
    }

    /// Draws a part of a picture of this size from the pixels of what it needs.
    fn refine<'local>(
        env,
        refining: jlong,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> JByteArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let (detail, part) = (REFININGS.get(refining)?, area([left, top, right, bottom])?);
        let told = needed(&detail, part, size).ok_or(Error::Rows)?;
        let signed = |number: u32| jint::try_from(number).map_err(|_| Error::Rows);
        let rows = signed(told.height())?;
        let bytes = Rows::new(0..rows, signed(told.width())?, rows)?.read(env, &pixels)?;
        Ok(env.byte_array_from_slice(&draw(&detail, &bytes, told, part, size).ok_or(Error::Rows)?)?)
    }

    fn close_refining<'local>(_env, refining: jlong) -> () {
        REFININGS.close(refining);
        Ok(())
    }
}
