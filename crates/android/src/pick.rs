//! What a tap on a photo picks from it.

use elea_color::{Patch, Unpicked};
use jni::objects::{JByteArray, JDoubleArray, JIntArray};
use jni::sys::{jboolean, jdouble, jint};

use crate::export::exported;
use crate::{Rows, space};

exported! { "elea.engine.Native"
    /// The left, top, right and bottom of the pixels that count for a place of a photo of this size; empty beside it.
    fn patch<'local>(env, x: jdouble, y: jdouble, width: jint, height: jint) -> JIntArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let sides = Patch::around([x, y], size)
            .map(|Patch { left, top, width, height }| [left, top, left + width, top + height].map(u32::cast_signed));
        let sides = sides.as_ref().map_or(&[][..], |sides| sides);
        let array = env.new_int_array(sides.len())?;
        array.set_region(env, 0, sides)?;
        Ok(array)
    }

    /// The temperature and the tint that make grey what these pixels show, or the number of the one of
    /// `elea.engine.Unpicked` that says why there is none.
    fn white<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        is_display_p3: jboolean,
    ) -> JDoubleArray<'local> {
        let pixels = Rows::new(0..height, width, height)?.read(env, &pixels)?;
        let found = Patch::white(&pixels, space(is_display_p3)).map_err(|reason| match reason {
            Unpicked::TooBright => [0.0],
            Unpicked::TooDark => [1.0],
            Unpicked::TooColourful => [2.0],
        });
        let numbers = found.as_ref().map_or_else(|reason| &reason[..], |white| white);
        let array = env.new_double_array(numbers.len())?;
        array.set_region(env, 0, numbers)?;
        Ok(array)
    }
}
