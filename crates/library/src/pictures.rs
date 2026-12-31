//! The pictures kept on the disk, which go with the photos they show: when the server or the user takes one out of the
//! library, when an album shows it no more, and when an earlier run of the app ended before it could see to that.

use std::sync::{Arc, PoisonError};

use crate::error::{Error, Result};
use crate::media::MediaKind;
use crate::{Inner, Session, lock};

impl Inner {
    /// Keeps a picture for the account of `session` unless what it shows went away while it was fetched. Says whether
    /// that is still there.
    pub(crate) fn keep_media(
        &self,
        session: &Session,
        kind: MediaKind,
        id: &str,
        version: Option<u32>,
        bytes: &[u8],
    ) -> Result<bool> {
        let keep = || {
            let _keeping = self.keeping_pictures.read().unwrap_or_else(PoisonError::into_inner);
            let is_there = self.is_there(kind, id)?;
            if is_there {
                self.media.write(kind, id, version, bytes)?;
            }
            Ok(is_there)
        };
        session.stay.keep(keep).ok_or(Error::SignedOut)?
    }

    /// Deletes the pictures of what is not there any more, if something went since the last time that worked.
    pub(crate) fn drop_gone_pictures(&self) -> Result<()> {
        let _dropping = lock(&self.dropping_pictures);
        if !self.store.take_loss() {
            return Ok(());
        }
        // Waits for those who looked before it went; whoever looks from now on finds it gone.
        drop(self.keeping_pictures.write().unwrap_or_else(PoisonError::into_inner));
        let dropped = self.media.retain(&MediaKind::OF_ASSETS, |kind, id| self.is_there(kind, id));
        if dropped.is_err() {
            self.store.note_loss();
        }
        dropped
    }

    /// Does the same in the background. What fails there is left to the next refresh, which tells of it.
    pub(crate) fn start_dropping_gone_pictures(self: &Arc<Self>) {
        if self.store.has_loss() {
            let inner = Arc::clone(self);
            self.runtime.spawn_blocking(move || inner.drop_gone_pictures());
        }
    }

    fn is_there(&self, kind: MediaKind, id: &str) -> Result<bool> {
        match kind {
            MediaKind::Thumbnail
            | MediaKind::Preview
            | MediaKind::WidePreview
            | MediaKind::Light
            | MediaKind::Rendering
            | MediaKind::Full
            | MediaKind::Subject => self.store.has_asset(id),
            MediaKind::SeenThumbnail | MediaKind::SeenPreview => self.store.is_seen(id),
            MediaKind::Original => self.store.has_untouched(id),
            MediaKind::Face => self.store.has_face(id),
            MediaKind::Picture | MediaKind::Look => Ok(true),
        }
    }
}
