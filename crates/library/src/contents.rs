//! What photos show, as an Elea server recognises it and the user corrects it, and how far that is.

use elea_protocol::{CollectionProgress, PhotoContent};

use crate::store::Said;
use crate::{Backend, Error, Library, MAX_COMMAND_ASSETS, Result};

/// What was said of what photos show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recognised {
    /// The photos that show something else now.
    pub count: usize,
    /// Takes it back when it is handed to [`Library::undo_contents`]. To be kept as it is; empty when there is nothing
    /// to undo.
    pub undo: String,
}

impl Library {
    /// What a photo shows; `None` for a video, for a photo that is not in the user's libraries and on a server that
    /// does not recognise it.
    pub fn contents(&self, key: i64) -> Result<Option<Vec<PhotoContent>>> {
        self.inner.store.contents(key)
    }

    /// Says of those of the photos that show `content` that they do not.
    pub fn deny_content(&self, keys: &[i64], content: PhotoContent) -> Result<Recognised> {
        self.keep_decision(|| recognised(&self.inner.store.deny_content(keys, content, MAX_COMMAND_ASSETS)?))
    }

    /// Says that a photo shows just `shows`.
    pub fn recognise(&self, key: i64, shows: &[PhotoContent]) -> Result<Recognised> {
        self.keep_decision(|| recognised(&self.inner.store.recognise(key, shows)?))
    }

    /// Takes back what was said of photos of which nobody said otherwise since.
    pub fn undo_contents(&self, undo: &str) -> Result<()> {
        // Made by this library a moment ago, so one it cannot read is none.
        let said: Vec<Said> = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        self.keep_decision(|| self.inner.store.undo_contents(said, MAX_COMMAND_ASSETS))
    }

    /// How far the server is with recognising what the photos of the libraries show that
    /// [`Library::set_library_filter`] chose; `None` from one that does not. Blocks; call it from a worker thread.
    pub fn collection_progress(&self) -> Result<Option<CollectionProgress>> {
        let Backend::Elea(client) = self.backend()? else { return Ok(None) };
        let answer = self.inner.runtime.block_on(client.collection_progress(self.shown_libraries()));
        self.inner.noting(&client, answer)
    }
}

fn recognised(said: &[Said]) -> Result<Recognised> {
    let mut photos: Vec<&String> = said.iter().flat_map(|said| &said.ids).collect();
    if photos.is_empty() {
        return Ok(Recognised::default());
    }
    photos.sort_unstable();
    photos.dedup();
    let undo = serde_json::to_string(said).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(Recognised { count: photos.len(), undo })
}
