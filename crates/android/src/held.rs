//! What Kotlin keeps in Rust, under a number, so that no pointer leaves this crate.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use jni::sys::jlong;

use crate::Error;

pub(crate) struct Held<T> {
    things: LazyLock<Mutex<HashMap<jlong, Arc<T>>>>,
    last: AtomicI64,
}

impl<T> Held<T> {
    pub const fn new() -> Self {
        Self { things: LazyLock::new(Mutex::default), last: AtomicI64::new(0) }
    }

    fn things(&self) -> MutexGuard<'_, HashMap<jlong, Arc<T>>> {
        // Each change of the map is complete by itself.
        self.things.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `thing` until [`Self::close`] and gives the number for it, which is never 0.
    pub fn keep(&self, thing: T) -> jlong {
        let number = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.things().insert(number, Arc::new(thing));
        number
    }

    pub fn get(&self, number: jlong) -> Result<Arc<T>, Error> {
        self.things().get(&number).cloned().ok_or(Error::Closed)
    }

    /// Whoever still works with it goes on.
    pub fn close(&self, number: jlong) {
        self.things().remove(&number);
    }
}
