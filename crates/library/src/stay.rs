use std::sync::{Arc, PoisonError, RwLock};

/// The time an account is signed in. Whatever is fetched for it is kept through its stay, so that nothing on its way
/// when the user signs out is kept afterwards or shows up in the next account.
#[derive(Debug, Clone, Default)]
pub(crate) struct Stay {
    ended: Arc<RwLock<bool>>,
}

impl Stay {
    /// Runs `keep`, which must not call this again, unless the stay has ended; it does not end before `keep` returns.
    pub fn keep<T>(&self, keep: impl FnOnce() -> T) -> Option<T> {
        let ended = self.ended.read().unwrap_or_else(PoisonError::into_inner);
        (!*ended).then(keep)
    }

    pub fn has_ended(&self) -> bool {
        *self.ended.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for what is being kept and refuses everything after it, so what was kept can be cleared for good.
    pub fn end(&self) {
        *self.ended.write().unwrap_or_else(PoisonError::into_inner) = true;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn keeps_nothing_after_the_end() {
        let stay = Stay::default();
        let on_its_way = stay.clone();
        assert_eq!(on_its_way.keep(|| 1), Some(1));
        stay.end();
        assert!(on_its_way.has_ended());
        assert_eq!(on_its_way.keep(|| 1), None);
        assert_eq!(Stay::default().keep(|| 1), Some(1), "the next account's");
    }

    #[test]
    fn ends_once_what_is_being_kept_is() {
        let stay = Stay::default();
        let keeping = stay.clone();
        let (begun, begins) = channel();
        let (go, gone) = channel::<()>();
        let kept = std::thread::spawn(move || {
            keeping.keep(|| {
                begun.send(()).expect("the test waits");
                gone.recv().expect("the test lets it go");
            })
        });
        begins.recv().expect("begins");
        let (over, ended) = channel();
        std::thread::spawn(move || {
            stay.end();
            over.send(()).expect("the test waits");
        });
        assert!(ended.recv_timeout(Duration::from_millis(100)).is_err(), "still being kept");
        go.send(()).expect("it waits");
        ended.recv_timeout(Duration::from_secs(10)).expect("ends");
        assert_eq!(kept.join().expect("no panic"), Some(()));
    }
}
