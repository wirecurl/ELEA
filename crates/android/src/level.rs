//! How photos have to be turned and tilted, by the lines in them.

use jni::objects::{JByteArray, JDoubleArray};
use jni::sys::{jboolean, jint};

use crate::export::exported;
use crate::{Error, Rows};

exported! { "elea.engine.Native"
    /// The angle, and what tilts the photo vertically and horizontally, once it is mirrored and then turned clockwise by
    /// quarters; empty when nothing in it tells.
    fn level<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        mirrored: jboolean,
        quarter_turns: jint,
    ) -> JDoubleArray<'local> {
        let rows = Rows::new(0..height, width, height)?;
        let quarter_turns = u8::try_from(quarter_turns).map_err(|_| Error::Edit)?;
        let found = elea_editing::level(&rows.read(env, &pixels)?, rows.full, mirrored, quarter_turns);
        let numbers = found.map(|found| [found.straighten, found.vertical, found.horizontal]);
        let numbers = numbers.as_ref().map_or(&[][..], |numbers| numbers);
        let array = env.new_double_array(numbers.len())?;
        array.set_region(env, 0, numbers)?;
        Ok(array)
    }
}
