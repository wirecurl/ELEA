//! How photos have to be turned and tilted, by the lines in them. `apps/web/src/lib/level` calls it.

use std::ptr;
use std::sync::Mutex;

use crate::{held, taken};

static LEVEL: Mutex<[f64; 3]> = Mutex::new([0.0; 3]);

/// The angle and what tilts a photo vertically and horizontally, three numbers, once it is mirrored and then turned
/// clockwise by quarters; null when nothing in it tells. Its RGBA pixels are gone afterwards.
#[unsafe(no_mangle)]
pub extern "C" fn level(width: u32, height: u32, mirrored: bool, quarter_turns: u8) -> *const f64 {
    elea_level::level(&taken(), (width, height), mirrored, quarter_turns).map_or(ptr::null(), |found| {
        let mut level = held(&LEVEL);
        *level = [found.straighten, found.vertical, found.horizontal];
        level.as_ptr()
    })
}
