//! Resumable uploads apart from HTTP: exclusive access and removal.
//!
//! The newest request for an upload wins: one still writing is asked to stop
//! and one still waiting gives up, because a client only sends a new request once it has given up the old one, and a
//! connection that died unnoticed would otherwise hold the upload until a TCP timeout.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedMutexGuard, watch};
use uuid::Uuid;

use crate::db;
use crate::error::Error;
use crate::state::AppState;

/// An upload expires this long after its last request, finished or not.
pub const LIFETIME: i64 = 24 * 60 * 60;

/// Removes an upload and its bytes; the caller holds it.
pub async fn discard(state: &AppState, id: Uuid) -> Result<(), Error> {
    // The file goes first: a row left without its file is noticed and removed, a file without its row would not be.
    match tokio::fs::remove_file(state.storage().upload_path(id)).await {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(Error::internal(error)),
    }
    state.store().write(move |tx| Ok::<_, Error>(db::uploads::delete(tx, id)?)).await
}

/// The uploads requests are working on.
#[derive(Debug, Default)]
pub struct Slots {
    map: Arc<Mutex<HashMap<Uuid, Arc<Slot>>>>,
}

#[derive(Debug)]
struct Slot {
    turn: Arc<tokio::sync::Mutex<()>>,
    /// Counts the requests that asked to take the upload over.
    newest: watch::Sender<u64>,
}

/// A newer request took the upload over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Superseded;

/// The right to change one upload, until dropped.
#[derive(Debug)]
pub struct Held {
    _turn: OwnedMutexGuard<()>,
    ticket: u64,
    newest: watch::Receiver<u64>,
    _entry: Entry,
}

impl Held {
    /// Completes once a newer request wants the upload.
    pub async fn superseded(&mut self) {
        let ticket = self.ticket;
        // The sender lives in the slot this holds, so waiting ends only when a newer request bumped the count.
        let _ = self.newest.wait_for(|newest| *newest != ticket).await;
    }
}

/// A reference to a slot that removes it from the map when it is the last.
#[derive(Debug)]
struct Entry {
    map: Arc<Mutex<HashMap<Uuid, Arc<Slot>>>>,
    id: Uuid,
    slot: Arc<Slot>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        // Clones are made under the same lock, so nobody else can be taking this slot right now.
        if Arc::strong_count(&self.slot) == 2 {
            map.remove(&self.id);
        }
    }
}

impl Slots {
    /// Waits until the upload is free. A request that `takes_over` asks the current holder to stop and makes earlier
    /// waiters give up; otherwise the caller waits its turn and gives up itself when a newer request came meanwhile.
    pub async fn acquire(&self, id: Uuid, takes_over: bool) -> Result<Held, Superseded> {
        let entry = {
            let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
            let slot = map.entry(id).or_insert_with(|| {
                Arc::new(Slot { turn: Arc::new(tokio::sync::Mutex::new(())), newest: watch::Sender::new(0) })
            });
            Entry { map: Arc::clone(&self.map), id, slot: Arc::clone(slot) }
        };
        let mut ticket = *entry.slot.newest.borrow();
        if takes_over {
            entry.slot.newest.send_modify(|newest| {
                *newest += 1;
                ticket = *newest;
            });
        }
        let turn = Arc::clone(&entry.slot.turn).lock_owned().await;
        let newest = entry.slot.newest.subscribe();
        if *newest.borrow() != ticket {
            return Err(Superseded);
        }
        Ok(Held { _turn: turn, ticket, newest, _entry: entry })
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.map.lock().unwrap_or_else(PoisonError::into_inner).len()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use uuid::Uuid;

    use super::{Slots, Superseded};

    const SOON: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn a_newer_request_asks_the_holder_to_stop_and_waits_for_it() {
        let slots = Slots::default();
        let id = Uuid::now_v7();
        let mut first = slots.acquire(id, true).await.expect("free");

        let (second, ()) = tokio::join!(slots.acquire(id, true), async {
            tokio::time::timeout(SOON * 20, first.superseded()).await.expect("told to stop");
            drop(first);
        });

        let mut second = second.expect("its turn");
        assert!(tokio::time::timeout(SOON, second.superseded()).await.is_err(), "nobody newer yet");
    }

    #[tokio::test]
    async fn a_waiting_request_gives_up_when_a_newer_one_arrives() {
        let slots = Slots::default();
        let id = Uuid::now_v7();
        let holder = slots.acquire(id, true).await.expect("free");

        let (older, newer, ()) = tokio::join!(
            slots.acquire(id, true),
            async {
                tokio::time::sleep(SOON).await;
                slots.acquire(id, true).await
            },
            async {
                tokio::time::sleep(SOON * 2).await;
                drop(holder);
            }
        );

        assert_eq!(older.err(), Some(Superseded));
        assert!(newer.is_ok());
    }

    #[tokio::test]
    async fn a_request_that_does_not_take_over_waits_its_turn() {
        let slots = Slots::default();
        let id = Uuid::now_v7();
        let mut holder = slots.acquire(id, true).await.expect("free");

        let (waiter, ()) = tokio::join!(slots.acquire(id, false), async {
            assert!(tokio::time::timeout(SOON, holder.superseded()).await.is_err(), "not asked to stop");
            drop(holder);
        });

        assert!(waiter.is_ok());
    }

    #[tokio::test]
    async fn forgets_uploads_nobody_works_on() {
        let slots = Slots::default();
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());

        let held = slots.acquire(a, true).await.expect("free");
        drop(slots.acquire(b, false).await.expect("free"));
        assert_eq!(slots.len(), 1);
        drop(held);

        assert_eq!(slots.len(), 0);
    }
}
