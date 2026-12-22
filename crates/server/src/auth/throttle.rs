//! Slows down password guessing, per username and per client address, in memory.
//!
//! Every attempt counts when it starts, so parallel requests cannot slip past the limit; a success takes its
//! attempt back. After the free attempts each further one waits twice as long as the one before, up to a cap, and a
//! key is forgotten an hour after its last attempt.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const FREE_PER_USERNAME: u32 = 5;
/// Higher than per username: a household shares one address, and behind a reverse proxy everyone does.
const FREE_PER_ADDRESS: u32 = 20;
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);
const FORGET_AFTER: Duration = Duration::from_secs(60 * 60);
/// Bounds the memory an attacker can make the table use with made-up usernames.
const MOST_KEYS: usize = 10_000;

/// What attempts are counted against.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Username(String),
    Address(IpAddr),
}

impl Key {
    /// The key of a client address. IPv6 counts per /64, the smallest network a household usually gets, so an
    /// attacker cannot hop between the addresses of their own network.
    pub fn address(ip: IpAddr) -> Self {
        match ip.to_canonical() {
            IpAddr::V6(v6) => {
                let network = u128::from(v6) & !u128::from(u64::MAX);
                Self::Address(IpAddr::V6(network.into()))
            }
            v4 @ IpAddr::V4(_) => Self::Address(v4),
        }
    }

    fn free_attempts(&self) -> u32 {
        match self {
            Self::Username(_) => FREE_PER_USERNAME,
            Self::Address(_) => FREE_PER_ADDRESS,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    attempts: u32,
    last: Instant,
}

impl Entry {
    fn blocked_until(&self, free: u32) -> Instant {
        let over = self.attempts.saturating_sub(free);
        if over == 0 {
            return self.last;
        }
        let wait = Duration::from_secs(1).saturating_mul(2_u32.saturating_pow(over - 1)).min(LONGEST_WAIT);
        self.last + wait
    }
}

/// The attempt counters.
#[derive(Debug, Default)]
pub struct Throttle {
    entries: Mutex<HashMap<Key, Entry>>,
}

impl Throttle {
    /// Counts an attempt against every key, or returns how long to wait when one of them is blocked.
    pub fn attempt(&self, keys: &[Key], now: Instant) -> Result<(), Duration> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let forgotten = |entry: &Entry| now.saturating_duration_since(entry.last) >= FORGET_AFTER;
        for key in keys {
            if entries.get(key).is_some_and(forgotten) {
                entries.remove(key);
            }
        }
        let wait = keys
            .iter()
            .filter_map(|key| entries.get(key).map(|entry| entry.blocked_until(key.free_attempts())))
            .map(|until| until.saturating_duration_since(now))
            .max()
            .unwrap_or_default();
        if !wait.is_zero() {
            return Err(wait);
        }
        for key in keys {
            if !entries.contains_key(key) && entries.len() >= MOST_KEYS {
                entries.retain(|_, entry| !forgotten(entry));
                if entries.len() >= MOST_KEYS {
                    let oldest = entries.iter().min_by_key(|(_, entry)| entry.last).map(|(key, _)| key.clone());
                    if let Some(oldest) = oldest {
                        entries.remove(&oldest);
                    }
                }
            }
            let entry = entries.entry(key.clone()).or_insert(Entry { attempts: 0, last: now });
            entry.attempts = entry.attempts.saturating_add(1);
            entry.last = now;
        }
        Ok(())
    }

    /// Takes back a successful attempt: the username starts over, the address keeps its other attempts.
    pub fn succeeded(&self, keys: &[Key]) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        for key in keys {
            match key {
                Key::Username(_) => {
                    entries.remove(key);
                }
                Key::Address(_) => {
                    if let Some(entry) = entries.get_mut(key) {
                        entry.attempts = entry.attempts.saturating_sub(1);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    use std::time::{Duration, Instant};

    use super::{FORGET_AFTER, FREE_PER_ADDRESS, FREE_PER_USERNAME, Key, LONGEST_WAIT, MOST_KEYS, Throttle};

    fn anna() -> Key {
        Key::Username("anna".to_owned())
    }

    fn address(last: u8) -> Key {
        Key::Address(IpAddr::V4(Ipv4Addr::new(192, 168, 1, last)))
    }

    #[test]
    fn allows_the_free_attempts_then_waits_twice_as_long_each_time() {
        let throttle = Throttle::default();
        let start = Instant::now();
        let keys = [anna()];
        for _ in 0..FREE_PER_USERNAME {
            assert_eq!(throttle.attempt(&keys, start), Ok(()));
        }

        assert_eq!(throttle.attempt(&keys, start), Ok(()), "the attempt after the free ones still runs");
        assert_eq!(throttle.attempt(&keys, start), Err(Duration::from_secs(1)));
        let later = start + Duration::from_secs(1);
        assert_eq!(throttle.attempt(&keys, later), Ok(()));
        assert_eq!(throttle.attempt(&keys, later), Err(Duration::from_secs(2)));
        assert_eq!(throttle.attempt(&keys, later + Duration::from_millis(500)), Err(Duration::from_millis(1500)));
    }

    #[test]
    fn the_wait_is_capped() {
        let throttle = Throttle::default();
        let mut now = Instant::now();
        for _ in 0..FREE_PER_USERNAME + 40 {
            now += LONGEST_WAIT;
            assert_eq!(throttle.attempt(&[anna()], now), Ok(()));
        }

        assert_eq!(throttle.attempt(&[anna()], now), Err(LONGEST_WAIT));
    }

    #[test]
    fn a_blocked_key_blocks_the_attempt_for_all_keys_without_counting_it() {
        let throttle = Throttle::default();
        let now = Instant::now();
        for _ in 0..=FREE_PER_USERNAME {
            throttle.attempt(&[anna(), address(1)], now).expect("allowed");
        }

        assert!(throttle.attempt(&[anna(), address(2)], now).is_err());
        assert_eq!(throttle.attempt(&[Key::Username("ben".to_owned()), address(1)], now), Ok(()));
        for _ in 0..FREE_PER_USERNAME {
            assert_eq!(throttle.attempt(&[address(2)], now), Ok(()), "address 2 was not charged");
        }
    }

    #[test]
    fn addresses_get_more_free_attempts() {
        let throttle = Throttle::default();
        let now = Instant::now();
        for n in 0..=FREE_PER_ADDRESS {
            let username = Key::Username(format!("user{n}"));
            assert_eq!(throttle.attempt(&[username, address(1)], now), Ok(()));
        }

        assert!(throttle.attempt(&[anna(), address(1)], now).is_err());
    }

    #[test]
    fn success_resets_the_username_and_takes_back_one_address_attempt() {
        let throttle = Throttle::default();
        let now = Instant::now();
        let keys = [anna(), address(1)];
        for _ in 0..FREE_PER_USERNAME {
            throttle.attempt(&keys, now).expect("allowed");
        }

        throttle.attempt(&keys, now).expect("allowed");
        throttle.succeeded(&keys);

        for _ in 0..FREE_PER_USERNAME {
            assert_eq!(throttle.attempt(&[anna()], now), Ok(()));
        }
        let address_attempts = throttle.entries.lock().expect("lock")[&address(1)].attempts;
        assert_eq!(address_attempts, FREE_PER_USERNAME);
    }

    #[test]
    fn forgets_a_key_an_hour_after_its_last_attempt() {
        let throttle = Throttle::default();
        let now = Instant::now();
        for _ in 0..=FREE_PER_USERNAME {
            throttle.attempt(&[anna()], now).expect("allowed");
        }
        assert!(throttle.attempt(&[anna()], now).is_err());

        assert_eq!(throttle.attempt(&[anna()], now + FORGET_AFTER), Ok(()));
        assert_eq!(throttle.entries.lock().expect("lock")[&anna()].attempts, 1);
    }

    #[test]
    fn ipv6_addresses_count_per_network() {
        let ip = |text: &str| text.parse::<IpAddr>().expect("an address");

        assert_eq!(Key::address(ip("2001:db8:1:2:aaaa::1")), Key::address(ip("2001:db8:1:2:bbbb::2")));
        assert_ne!(Key::address(ip("2001:db8:1:2::1")), Key::address(ip("2001:db8:1:3::1")));
        assert_eq!(
            Key::address(ip("2001:db8:1:2:aaaa::1")),
            Key::Address(IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 2, 0, 0, 0, 0)))
        );
        assert_eq!(Key::address(ip("::ffff:192.168.1.10")), address(10));
        assert_eq!(Key::address(ip("192.168.1.10")), address(10));
    }

    #[test]
    fn drops_forgotten_keys_before_evicting_when_full() {
        let throttle = Throttle::default();
        let start = Instant::now();
        for n in 0..MOST_KEYS - 1 {
            throttle.attempt(&[Key::Username(format!("user{n}"))], start).expect("allowed");
        }
        let later = start + FORGET_AFTER;
        throttle.attempt(&[anna()], later).expect("allowed");

        throttle.attempt(&[Key::Username("ben".to_owned())], later).expect("allowed");

        let entries = throttle.entries.lock().expect("lock");
        assert_eq!(entries.len(), 2);
        assert!(entries.contains_key(&anna()));
    }

    #[test]
    fn evicts_the_oldest_key_when_full() {
        let throttle = Throttle::default();
        let start = Instant::now();
        throttle.attempt(&[anna()], start).expect("allowed");
        for n in 0..MOST_KEYS {
            let now = start + Duration::from_millis(1);
            throttle.attempt(&[Key::Username(format!("user{n}"))], now).expect("allowed");
        }

        let entries = throttle.entries.lock().expect("lock");
        assert_eq!(entries.len(), MOST_KEYS);
        assert!(!entries.contains_key(&anna()));
    }
}
