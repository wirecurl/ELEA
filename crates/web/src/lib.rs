//! What the web app has Rust compute, so that it finds the numbers of the other apps. Each feature makes a module of its
//! own, as few photos need any.
//!
//! JavaScript writes something where [`reserve`] says and then calls what is to look at it.

#[cfg(feature = "detail")]
mod detail;
#[cfg(feature = "level")]
mod level;
#[cfg(feature = "relight")]
mod relight;
#[cfg(feature = "retouch")]
mod retouch;

use std::sync::{Mutex, MutexGuard, PoisonError};

static BYTES: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What JavaScript wrote.
fn taken() -> Vec<u8> {
    std::mem::take(&mut *held(&BYTES))
}

/// Makes room for so many bytes. The place is good until the next call of any function.
#[unsafe(no_mangle)]
pub extern "C" fn reserve(bytes: usize) -> *mut u8 {
    let mut place = held(&BYTES);
    *place = vec![0; bytes];
    place.as_mut_ptr()
}
