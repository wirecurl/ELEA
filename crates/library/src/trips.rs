//! The trips an Elea server finds in the library. What was taken on them is looked up here, so they show offline as well,
//! with what waits in the queue.

use crate::backend::elea_id;
use crate::changes::TripChange;
use crate::error::{Error, Result};
use crate::model::Trip;
use crate::{Inner, Library, ServerKind, Session, elea, lock};

impl Library {
    /// The trips of which the chosen libraries show something, hidden ones too, the latest first; none when the server
    /// finds no trips. Takes a moment in a large library.
    pub fn trips(&self) -> Result<Vec<Trip>> {
        let filter = *lock(&self.inner.filter);
        self.inner.store.trips(filter)
    }

    /// Names a trip; an empty name takes the one it has away.
    pub fn rename_trip(&self, id: &str, name: &str) -> Result<()> {
        let name = Some(name.trim()).filter(|name| !name.is_empty()).map(str::to_owned);
        self.change_trip(|| Ok(TripChange::Rename { trip: elea_id(id)?, name }))
    }

    /// Leaves a trip out where they are listed, or shows it there again.
    pub fn hide_trip(&self, id: &str, hidden: bool) -> Result<()> {
        self.change_trip(|| Ok(TripChange::Hide { trip: elea_id(id)?, hidden }))
    }

    fn change_trip(&self, change: impl FnOnce() -> Result<TripChange>) -> Result<()> {
        self.queue_through(|kind| match kind {
            ServerKind::Elea => self.inner.store.enqueue_trip(change()?).map(drop),
            ServerKind::Immich => Err(Error::Unsupported),
        })
    }
}

impl Inner {
    /// Fetches the trips. As with the albums, they stay as they were without an answer.
    pub(crate) async fn fetch_trips(&self, client: &elea::Client, session: &Session, epoch: i64) -> Result<()> {
        match client.trips().await {
            Ok(trips) => session
                .stay
                .keep(|| self.store.keep_trips(&trips.unwrap_or_default(), epoch))
                .ok_or(Error::SignedOut)?,
            Err(error @ (elea::Error::Network(_) | elea::Error::SignedOut)) => Err(error.into()),
            Err(_) => Ok(()),
        }
    }
}
