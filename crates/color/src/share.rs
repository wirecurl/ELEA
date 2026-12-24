use std::sync::{Mutex, PoisonError};
use std::thread::{available_parallelism, scope};

/// The most cores that work on one picture.
const MOST: usize = 4;

/// Has a few cores do `work` with all `parts`. Some of a phone are much faster than others, so each takes the next part
/// when it is done with one.
pub fn shared<T>(parts: impl Iterator<Item = T> + Send, work: impl Fn(T) + Sync) {
    let parts = Mutex::new(parts);
    let run = || {
        loop {
            let next = parts.lock().unwrap_or_else(PoisonError::into_inner).next();
            let Some(part) = next else { break };
            work(part);
        }
    };
    scope(|scope| {
        for _ in 1..available_parallelism().map_or(1, usize::from).min(MOST) {
            scope.spawn(run);
        }
        run();
    });
}
