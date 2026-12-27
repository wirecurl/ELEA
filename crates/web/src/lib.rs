//! What the web app has Rust compute, so that it finds the numbers of the other apps. `apps/web/src/lib/level` calls it.
//!
//! JavaScript writes the pixels of a picture where [`reserve`] says and then calls what is to look at them.

use std::ptr;
use std::sync::{Mutex, MutexGuard, PoisonError};

static PIXELS: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static LEVEL: Mutex<[f64; 3]> = Mutex::new([0.0; 3]);

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes room for a picture of this many bytes. The place is good until the next call of any function.
#[unsafe(no_mangle)]
pub extern "C" fn reserve(bytes: usize) -> *mut u8 {
    let mut pixels = held(&PIXELS);
    *pixels = vec![0; bytes];
    pixels.as_mut_ptr()
}

/// The angle and what tilts a photo vertically and horizontally, three numbers, once it is mirrored and then turned
/// clockwise by quarters; null when nothing in it tells. Its RGBA pixels are gone afterwards.
#[unsafe(no_mangle)]
pub extern "C" fn level(width: u32, height: u32, mirrored: bool, quarter_turns: u8) -> *const f64 {
    let pixels = std::mem::take(&mut *held(&PIXELS));
    elea_level::level(&pixels, (width, height), mirrored, quarter_turns).map_or(ptr::null(), |found| {
        let mut level = held(&LEVEL);
        *level = [found.straighten, found.vertical, found.horizontal];
        level.as_ptr()
    })
}
