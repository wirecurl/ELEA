//! Finding the red eyes of a photo of which the app has a part at hand.

use elea_protocol::RedEye;
use elea_retouch::{Eye, EyeFound, EyeSearch, Parts, colors};
use jni::objects::{JByteArray, JDoubleArray, JIntArray, JString};
use jni::sys::{jboolean, jdouble, jint};

use crate::colour::text;
use crate::export::exported;
use crate::retouch::{area, numbers};
use crate::{Error, Rows};

/// `unsure` is the longer side of the preview that did not tell for sure when the picture is the file, else 0.
fn search(at: [jdouble; 2], reach: jdouble, unsure: jint) -> Result<EyeSearch, Error> {
    let unsure = u32::try_from(unsure).map_err(|_| Error::Rows)?;
    Ok(EyeSearch { unsure: (unsure > 0).then_some(unsure), ..EyeSearch::new(at, reach) })
}

exported! { "elea.engine.Native"
    /// Whether a photo of this size may have all of these.
    fn are_eyes<'local>(env, eyes: JString<'local>, width: jint, height: jint) -> jboolean {
        let (width, height) = Rows::new(0..height, width, height)?.full;
        let eyes: Vec<RedEye> = serde_json::from_str(&text(env, &eyes)?).map_err(|_| Error::Edit)?;
        Ok(RedEye::are_valid(&eyes, width, height))
    }

    /// The part of a picture of this size that a search there has to be given, as four numbers.
    fn eye_area<'local>(
        env,
        across: jdouble,
        down: jdouble,
        reach: jdouble,
        unsure: jint,
        width: jint,
        height: jint,
    ) -> JIntArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        numbers(env, [search([across, down], reach, unsure)?.area(size)].into_iter())
    }

    /// The red eye closest to there: 1 if that is sure, else 0, and if there is one its place, its radius and the least a
    /// pixel of it glows.
    fn find_eye<'local>(
        env,
        across: jdouble,
        down: jdouble,
        reach: jdouble,
        unsure: jint,
        pixels: JByteArray<'local>,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
        width: jint,
        height: jint,
    ) -> JDoubleArray<'local> {
        let search = search([across, down], reach, unsure)?;
        let part = area([left, top, right, bottom])?;
        let bytes = Rows::new(0..bottom - top, right - left, bottom - top)?.read(env, &pixels)?;
        let mut parts = Parts::new(Rows::new(0..height, width, height)?.full);
        if !parts.add(part, colors(&bytes, 4)) {
            return Err(Error::Rows);
        }
        let EyeFound { eye, is_sure } = search.run(&parts).map_err(|_| Error::Rows)?;
        let told = eye.map(|Eye { at: [x, y], radius, least }| [x, y, radius, least]);
        let found: Vec<_> = [f64::from(u8::from(is_sure))].into_iter().chain(told.into_iter().flatten()).collect();
        let array = env.new_double_array(found.len())?;
        array.set_region(env, 0, &found)?;
        Ok(array)
    }
}
