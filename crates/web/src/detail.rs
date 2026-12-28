//! Taking noise out of photos and sharpening them. `apps/web/src/lib/detail` calls it.

use std::ptr;
use std::sync::Mutex;

use elea_detail::{Amounts, Detail};

use crate::{held, taken};

static DRAWN: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// The RGBA pixels of a picture of this width with less noise and sharper, as many as they were, all of them opaque. It
/// is `scale` times as large as its file. Null when they are no picture.
#[unsafe(no_mangle)]
pub extern "C" fn detail(
    width: usize,
    scale: f64,
    sharpness: f64,
    radius: f64,
    protection: f64,
    noise: f64,
    color_noise: f64,
) -> *const u8 {
    let bytes = taken();
    if width == 0 || bytes.is_empty() || !bytes.len().is_multiple_of(4 * width) {
        return ptr::null();
    }
    let pixels: Vec<_> = bytes.as_chunks().0.iter().map(|&[red, green, blue, _]| [red, green, blue]).collect();
    drop(bytes);
    let amounts = Amounts { sharpness, radius, protection, noise, color_noise };
    let pixels = match Detail::new(&amounts, scale) {
        Some(detail) => detail.draw(&pixels, width),
        None => pixels,
    };
    let mut drawn = held(&DRAWN);
    *drawn = pixels.into_iter().flat_map(|[red, green, blue]| [red, green, blue, u8::MAX]).collect();
    drawn.as_ptr()
}
