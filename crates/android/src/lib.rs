//! What the Android app has Rust compute, so that it finds the numbers of the server and the desktop app. Kotlin calls it
//! through `elea.engine.Native`.

mod export;

use elea_color::{Lut, Space};
use elea_editing::{Image, SizeMismatch, draw, raster};
use elea_protocol::Adjustments;
use jni::objects::{JByteArray, JString};
use jni::sys::{jboolean, jint};

use export::exported;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Java(#[from] jni::errors::Error),
    #[error(transparent)]
    Size(#[from] SizeMismatch),
}

exported! { "elea.engine.Native"
    fn develop<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        is_display_p3: jboolean,
        adjustments: JString<'local>,
    ) -> jboolean {
        let Ok(adjustments) = serde_json::from_str(&adjustments.try_to_string(env)?) else { return Ok(false) };
        let side = |side: jint| u32::try_from(side).map_err(|_| SizeMismatch);
        let photo = Image { width: side(width)?, height: side(height)?, pixels: env.convert_byte_array(&pixels)? };
        let space = if is_display_p3 { Space::DisplayP3 } else { Space::Srgb };
        let Some(photo) = developed(photo, space, &adjustments)? else { return Ok(false) };
        pixels.set_region(env, 0, bytemuck::cast_slice(&photo.pixels))?;
        Ok(true)
    }
}

#[cfg(debug_assertions)]
exported! { "elea.engine.Panics"
    /// For the test of what Kotlin gets then.
    ///
    /// # Panics
    /// Always.
    fn panic<'local>(_env) -> () {
        panic!("on purpose")
    }
}

/// A whole photo with the light and colour of an edit, as finely as the server draws it; `None` with a look that is not
/// to be had.
fn developed(photo: Image, space: Space, adjustments: &Adjustments) -> Result<Option<Image>, SizeMismatch> {
    let mut photo = Image::from(raster(photo)?);
    let Some(lut) = draw::lut(adjustments, None, space, Lut::SIZE) else { return Ok(None) };
    draw::develop(&mut photo, adjustments, space, &lut, |photo| draw::of_itself(photo, space));
    Ok(Some(photo))
}
