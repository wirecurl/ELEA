//! What guests may take up, so that no link and no address fills the disk or keeps the server from others.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use rusqlite::Connection;
use uuid::Uuid;

use crate::auth::throttle::network;
use crate::db;
use crate::db::guests::Held;
use crate::error::Error;

const GIB: u64 = 1 << 30;
/// The largest file: a long video of a phone.
pub const MAX_FILE: u64 = 4 * GIB;
/// What the server holds from guests until it is decided about.
const PER_LINK: Held = Held { files: 5_000, bytes: 100 * GIB };
const OVERALL: Held = Held { files: 20_000, bytes: 300 * GIB };
const BATCHES_PER_LINK: u32 = 2_000;
/// What one address may begin in an hour. The guests of a party share the address of its network.
const WINDOW: Duration = Duration::from_secs(60 * 60);
const BATCHES_PER_WINDOW: u32 = 60;
const FILES_PER_WINDOW: u32 = 3_000;
/// Requests that send bytes at the same time.
const DOORS_PER_ADDRESS: usize = 24;
const DOORS: usize = 64;
/// When a guest who found no place should come back.
const DOOR_RETRY: Duration = Duration::from_secs(5);
/// Bounds the memory of the counters.
const MOST_ADDRESSES: usize = 10_000;
/// Slower than this on average, a request only holds its place.
const LEAST_PER_SECOND: u64 = 1024;
/// How long a request may take to begin, or say nothing.
pub const PATIENCE: Duration = Duration::from_secs(60);

fn full() -> Error {
    Error::client(StatusCode::CONFLICT, "link_full", "the server holds as much from guests as it takes")
}

/// Refuses another batch through a link that has very many.
pub fn check_batch(conn: &Connection, link: Uuid) -> Result<(), Error> {
    if db::guests::batch_count(conn, link)? < BATCHES_PER_LINK { Ok(()) } else { Err(full()) }
}

/// Refuses a file of `bytes` that would go over a limit.
pub fn check_file(conn: &Connection, link: Uuid, bytes: u64) -> Result<(), Error> {
    let fits = |held: Held, most: Held| held.files < most.files && held.bytes.saturating_add(bytes) <= most.bytes;
    if fits(db::guests::held(conn, Some(link))?, PER_LINK) && fits(db::guests::held(conn, None)?, OVERALL) {
        Ok(())
    } else {
        Err(full())
    }
}

/// Whether a request that brought `received` bytes in `elapsed` is too slow to go on.
pub fn stalls(received: u64, elapsed: Duration) -> bool {
    elapsed > PATIENCE && received < elapsed.as_secs().saturating_mul(LEAST_PER_SECOND)
}

/// What is counted for an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Begun {
    Batch,
    File,
}

#[derive(Debug, Clone, Copy)]
struct Count {
    since: Instant,
    number: u32,
}

/// How much each address began lately.
#[derive(Debug, Default)]
pub struct Pace(Mutex<HashMap<(IpAddr, Begun), Count>>);

impl Pace {
    /// Counts one more, or says how long to wait.
    pub fn count(&self, ip: IpAddr, what: Begun, now: Instant) -> Result<(), Error> {
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let key = (network(ip), what);
        let is_over = |count: &Count| now.saturating_duration_since(count.since) >= WINDOW;
        if !counts.contains_key(&key) && counts.len() >= MOST_ADDRESSES {
            counts.retain(|_, count| !is_over(count));
            if counts.len() >= MOST_ADDRESSES {
                return Err(Error::TooManyAttempts { retry_after: WINDOW });
            }
        }
        let count = counts.entry(key).or_insert(Count { since: now, number: 0 });
        if is_over(count) {
            *count = Count { since: now, number: 0 };
        }
        let most = match what {
            Begun::Batch => BATCHES_PER_WINDOW,
            Begun::File => FILES_PER_WINDOW,
        };
        if count.number >= most {
            return Err(Error::TooManyAttempts { retry_after: (count.since + WINDOW).saturating_duration_since(now) });
        }
        count.number += 1;
        Ok(())
    }
}

/// The requests of guests that send bytes right now, by address.
#[derive(Debug, Default, Clone)]
pub struct Doors(Arc<Mutex<HashMap<IpAddr, usize>>>);

/// The right of one request to send, until dropped.
#[derive(Debug)]
pub struct Door {
    doors: Doors,
    ip: IpAddr,
}

impl Doors {
    pub fn open(&self, ip: IpAddr) -> Result<Door, Error> {
        let ip = network(ip);
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if open.values().sum::<usize>() >= DOORS || open.get(&ip).is_some_and(|count| *count >= DOORS_PER_ADDRESS) {
            return Err(Error::TooManyAttempts { retry_after: DOOR_RETRY });
        }
        *open.entry(ip).or_default() += 1;
        Ok(Door { doors: self.clone(), ip })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let mut open = self.doors.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    use super::{
        BATCHES_PER_WINDOW, Begun, DOORS, DOORS_PER_ADDRESS, Doors, FILES_PER_WINDOW, MOST_ADDRESSES, Pace, WINDOW,
        stalls,
    };
    use crate::error::Error;

    fn address(number: usize) -> IpAddr {
        IpAddr::V4(Ipv4Addr::from(u32::try_from(number).expect("small") + 0x0a00_0000))
    }

    #[test]
    fn an_address_begins_so_much_an_hour_and_then_waits_for_the_rest_of_it() {
        let (pace, start) = (Pace::default(), Instant::now());
        for _ in 0..BATCHES_PER_WINDOW {
            pace.count(address(1), Begun::Batch, start).expect("below the limit");
        }

        let later = start + Duration::from_secs(60);
        let refused = pace.count(address(1), Begun::Batch, later);

        assert!(
            matches!(refused, Err(Error::TooManyAttempts { retry_after }) if retry_after == WINDOW.checked_sub(Duration::from_secs(60)).expect("longer")),
            "{refused:?}"
        );
        pace.count(address(1), Begun::File, later).expect("files count apart");
        pace.count(address(2), Begun::Batch, later).expect("another address");
        pace.count(address(1), Begun::Batch, start + WINDOW).expect("an hour later");
    }

    #[test]
    fn the_addresses_of_one_ipv6_network_count_together() {
        let (pace, now) = (Pace::default(), Instant::now());
        for number in 0..FILES_PER_WINDOW {
            let ip = format!("2001:db8::{number:x}").parse().expect("an address");
            pace.count(ip, Begun::File, now).expect("below the limit");
        }

        assert!(pace.count("2001:db8::ffff:1".parse().expect("an address"), Begun::File, now).is_err());
        assert!(pace.count("2001:db8:0:1::1".parse().expect("an address"), Begun::File, now).is_ok());
    }

    #[test]
    fn the_counters_stay_bounded_and_make_room_when_their_hour_is_over() {
        let (pace, now) = (Pace::default(), Instant::now());
        for number in 0..MOST_ADDRESSES {
            pace.count(address(number), Begun::Batch, now).expect("room");
        }

        assert!(pace.count(address(MOST_ADDRESSES), Begun::Batch, now).is_err());
        assert!(pace.count(address(MOST_ADDRESSES), Begun::Batch, now + WINDOW).is_ok());
    }

    #[test]
    fn requests_that_send_have_places_and_give_them_back() {
        let doors = Doors::default();
        let mut open: Vec<_> = (0..DOORS_PER_ADDRESS).map(|_| doors.open(address(1)).expect("a place")).collect();

        assert!(doors.open(address(1)).is_err());
        open.extend((DOORS_PER_ADDRESS..DOORS).map(|number| doors.open(address(number)).expect("a place")));
        assert!(doors.open(address(9_999)).is_err(), "all places are taken");

        open.clear();
        assert!(doors.open(address(1)).is_ok());
        assert_eq!(doors.0.lock().expect("lock").len(), 0, "nobody is remembered");
    }

    #[test]
    fn a_request_that_trickles_stalls_after_a_while() {
        assert!(!stalls(0, Duration::from_secs(60)));
        assert!(stalls(60 * 1024, Duration::from_secs(61)));
        assert!(!stalls(61 * 1024, Duration::from_secs(61)));
        assert!(stalls(1 << 20, Duration::from_secs(2_000)));
    }
}
