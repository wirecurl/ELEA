//! Photos like another one, as an Elea server finds them.

use crate::elea::code;
use crate::{Backend, Error, Library, Result, elea_id};

impl Library {
    /// The keys of a photo and those of the same subject taken around it, in the order they were taken. What the server
    /// finds and this library does not show is left out. Refused with [`Error::Unsupported`] where the server finds
    /// none, as on Immich. Blocks; call it from a worker thread.
    pub fn nearby(&self, key: i64) -> Result<Vec<i64>> {
        let Backend::Elea(client) = self.backend()? else { return Err(Error::Unsupported) };
        let photo = elea_id(&self.photo_source(key)?.id)?;
        let found = match self.inner.runtime.block_on(client.nearby(photo)) {
            Err(error) if error.code() == Some(code::NOT_FOUND) => return Err(Error::Unsupported),
            found => self.inner.noting(&client, found)?,
        };
        let ids: Vec<String> = found.into_iter().map(|asset| asset.id.to_string()).collect();
        let keys = self.inner.store.keys_by_id(&ids)?;
        let known: Vec<i64> = ids.iter().filter_map(|id| keys.get(id).copied()).collect();
        Ok(self.assets(&known)?.into_iter().map(|asset| asset.key).collect())
    }
}
