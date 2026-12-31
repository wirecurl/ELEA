//! What a tap on a photo picks from it.

use elea_color::{Aim, Patch, Tints, Unpicked};
use elea_protocol::TintRange;
use jni::objects::{JByteArray, JDoubleArray, JFloatArray, JIntArray, JString};
use jni::sys::{jboolean, jdouble, jint};

use crate::colour::{base, read, text};
use crate::export::exported;
use crate::{Rows, space};

/// Of the one of `elea.engine.Unpicked`.
const fn number(reason: Unpicked) -> f64 {
    match reason {
        Unpicked::TooBright => 0.0,
        Unpicked::TooDark => 1.0,
        Unpicked::TooColourful => 2.0,
    }
}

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

    /// The temperature and the tint that make grey what these pixels show, where the light behind a RAW changes if it
    /// `is_from_light`, or the number of the one of `elea.engine.Unpicked` that says why there is none.
    fn white<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        is_display_p3: jboolean,
        is_from_light: jboolean,
    ) -> JDoubleArray<'local> {
        let pixels = Rows::new(0..height, width, height)?.read(env, &pixels)?;
        let found = Patch::white(&pixels, space(is_display_p3), base(is_from_light)).map_err(|reason| [number(reason)]);
        let numbers = found.as_ref().map_or_else(|reason| &reason[..], |white| white);
        let array = env.new_double_array(numbers.len())?;
        array.set_region(env, 0, numbers)?;
        Ok(array)
    }

    /// How red and how yellow the colour range of a mask around what these pixels show is, and its tolerance; without one as
    /// `white`.
    fn tint<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        is_display_p3: jboolean,
    ) -> JDoubleArray<'local> {
        let pixels = Rows::new(0..height, width, height)?.read(env, &pixels)?;
        let found = Patch::range(&pixels, space(is_display_p3))
            .map(|TintRange { red, yellow, tolerance, .. }| [red, yellow, tolerance])
            .map_err(|reason| [number(reason)]);
        let numbers = found.as_ref().map_or_else(|reason| &reason[..], |range| range);
        let array = env.new_double_array(numbers.len())?;
        array.set_region(env, 0, numbers)?;
        Ok(array)
    }

    /// Red, green and blue of what the colour of a range looks like, each from 0 to 255.
    fn swatch<'local>(_env, red: jdouble, yellow: jdouble) -> jint {
        let [red, green, blue] = elea_color::swatch(TintRange { red, yellow, tolerance: 0.0, inverted: false });
        Ok(i32::from_be_bytes([0, red, green, blue]))
    }

    /// Two rows of three numbers, which take the tint of a photo and 1 to where the colours of a range are within 1 of the
    /// middle; it fades up to 2.
    fn tint_rows<'local>(env, red: jdouble, yellow: jdouble, tolerance: jdouble) -> JFloatArray<'local> {
        let rows = Tints::from(TintRange { red, yellow, tolerance, inverted: false }).rows();
        let array = env.new_float_array(rows.as_flattened().len())?;
        array.set_region(env, 0, rows.as_flattened())?;
        Ok(array)
    }

    /// The numbers of the colour ranges that change what these pixels show under this light and colour, each with how far
    /// it goes along: first the one that changes it the most, and maybe one beside it. Empty for a grey.
    fn aim<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        is_display_p3: jboolean,
        colour: JString<'local>,
    ) -> JDoubleArray<'local> {
        let pixels = Rows::new(0..height, width, height)?.read(env, &pixels)?;
        let colour = read(&text(env, &colour)?);
        let mut numbers = Vec::new();
        let shown = colour.base.acting(&colour.adjustments);
        if let Some(Aim { range, beside }) = Patch::aim(&pixels, space(is_display_p3), &shown) {
            for (range, share) in [(range, 1.0)].into_iter().chain(beside) {
                numbers.extend([f64::from(u8::try_from(range).unwrap_or(u8::MAX)), share]);
            }
        }
        let array = env.new_double_array(numbers.len())?;
        array.set_region(env, 0, &numbers)?;
        Ok(array)
    }
}
