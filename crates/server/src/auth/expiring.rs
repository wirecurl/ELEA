//! A small table in memory whose entries count for a fixed time, for the short-lived state of sign-ins.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Entries that count for a fixed time after they were added, at most `capacity` of them.
#[derive(Debug)]
pub(crate) struct Expiring<K, V> {
    entries: Mutex<HashMap<K, (Instant, V)>>,
    capacity: usize,
    lifetime: Duration,
}

impl<K: Copy + Eq + Hash, V> Expiring<K, V> {
    pub(crate) fn new(capacity: usize, lifetime: Duration) -> Self {
        Self { entries: Mutex::new(HashMap::new()), capacity, lifetime }
    }

    fn live(&self, added: Instant, now: Instant) -> bool {
        now.saturating_duration_since(added) < self.lifetime
    }

    /// Adds or renews an entry. When full, expired entries go first, then the oldest.
    pub(crate) fn insert(&self, key: K, value: V, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if !entries.contains_key(&key) && entries.len() >= self.capacity {
            entries.retain(|_, (added, _)| self.live(*added, now));
            if entries.len() >= self.capacity {
                let oldest = entries.iter().min_by_key(|(_, (added, _))| *added).map(|(key, _)| *key);
                if let Some(oldest) = oldest {
                    entries.remove(&oldest);
                }
            }
        }
        entries.insert(key, (now, value));
    }

    /// Has an entry that has not expired count from `now`, and returns whether there is one.
    pub(crate) fn renew(&self, key: K, now: Instant) -> bool {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((added, _)) = entries.get_mut(&key).filter(|(added, _)| self.live(*added, now)) else {
            return false;
        };
        *added = now;
        true
    }

    pub(crate) fn remove(&self, key: K) {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner).remove(&key);
    }

    /// Removes an entry and returns it unless it expired.
    pub(crate) fn take(&self, key: K, now: Instant) -> Option<V> {
        let (added, value) = self.entries.lock().unwrap_or_else(PoisonError::into_inner).remove(&key)?;
        self.live(added, now).then_some(value)
    }

    pub(crate) fn contains(&self, key: K, now: Instant) -> bool {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.get(&key).is_some_and(|(added, _)| self.live(*added, now))
    }

    /// A copy of an entry that has not expired, which stays.
    pub(crate) fn get(&self, key: K, now: Instant) -> Option<V>
    where
        V: Clone,
    {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.get(&key).filter(|(added, _)| self.live(*added, now)).map(|(_, value)| value.clone())
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use uuid::Uuid;

    use super::Expiring;

    #[test]
    fn entries_are_taken_once_and_expire() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        expiring.insert(a, "a", now);
        expiring.insert(b, "b", now);

        assert_eq!(expiring.take(a, now + Duration::from_secs(59)), Some("a"));
        assert_eq!(expiring.take(a, now), None, "taken already");
        assert_eq!(expiring.take(b, now + Duration::from_secs(60)), None, "expired");
        assert_eq!(expiring.take(Uuid::now_v7(), now), None);
    }

    #[test]
    fn getting_an_entry_leaves_it_until_it_expires() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let key = Uuid::now_v7();
        expiring.insert(key, "a", now);

        assert_eq!(expiring.get(key, now), Some("a"));
        assert_eq!(expiring.get(key, now + Duration::from_secs(59)), Some("a"));
        assert_eq!(expiring.get(key, now + Duration::from_secs(60)), None);
        assert_eq!(expiring.get(Uuid::now_v7(), now), None);
    }

    #[test]
    fn a_renewed_entry_counts_from_its_renewal() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let key = Uuid::now_v7();
        expiring.insert(key, (), now);
        expiring.insert(key, (), now + Duration::from_secs(50));

        assert!(expiring.contains(key, now + Duration::from_secs(100)));
        assert!(!expiring.contains(key, now + Duration::from_secs(110)));
    }

    #[test]
    fn only_an_entry_that_has_not_expired_is_renewed() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let key = Uuid::now_v7();
        assert!(!expiring.renew(key, now), "there is none");
        expiring.insert(key, (), now);

        assert!(expiring.renew(key, now + Duration::from_secs(59)));
        assert!(expiring.renew(key, now + Duration::from_secs(118)));
        assert!(!expiring.renew(key, now + Duration::from_secs(178)), "expired");
        expiring.insert(key, (), now);
        expiring.remove(key);
        assert!(!expiring.contains(key, now));
    }

    #[test]
    fn when_full_expired_entries_go_first_then_the_oldest() {
        let expiring = Expiring::new(3, Duration::from_secs(60));
        let start = Instant::now();
        let keys: Vec<Uuid> = (0..3).map(|_| Uuid::now_v7()).collect();
        expiring.insert(keys[0], 0, start);
        expiring.insert(keys[1], 1, start + Duration::from_secs(30));
        expiring.insert(keys[2], 2, start + Duration::from_secs(40));

        let later = start + Duration::from_secs(60);
        expiring.insert(Uuid::now_v7(), 3, later);
        assert!(expiring.contains(keys[1], later) && expiring.contains(keys[2], later), "only the expired one went");

        expiring.insert(Uuid::now_v7(), 4, later);
        assert!(!expiring.contains(keys[1], later), "the oldest gave way");
        assert!(expiring.contains(keys[2], later));
        assert_eq!(expiring.entries.lock().expect("lock").len(), 3);
    }
}
