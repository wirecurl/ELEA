//! Links that open an album of the user's to people without an account. Elea only, and nothing here is queued: nobody
//! should believe that a link is revoked while that still waits for the server.

use elea_protocol::{AlbumLinkCreate, AlbumLinkUpdate, Change};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::backend::elea_id;
use crate::model::{AlbumLink, AlbumLinkChange, AlbumLinks, NewAlbumLink};
use crate::{Error, Library, Result};

impl Library {
    /// The links to an album, as the server says now. Blocks, as everything here; call it from a worker thread.
    pub fn album_links(&self, album: &str) -> Result<AlbumLinks> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let has_criteria = self.has_criteria(album)?;
        let leaves_out = async { if has_criteria { client.album_leaves_out(id).await } else { Ok(false) } };
        // The links show without it.
        let guests = async { Ok(if has_criteria { None } else { client.guests_may_add().await.ok() }) };
        let found = self.inner.runtime.block_on(async { tokio::try_join!(client.album_links(id), leaves_out, guests) });
        let (links, leaves_out, guests_may_add) = self.inner.noting(&client, found)?;
        let links = links.into_iter().map(Into::into).collect();
        Ok(AlbumLinks { links, is_shareable: !leaves_out, guests_may_add })
    }

    /// Makes a link and returns its address, which nobody can look up later. For a smart album the user has to have
    /// accepted that it goes on to show whatever matches it later.
    pub fn create_album_link(&self, album: &str, link: NewAlbumLink) -> Result<String> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let body = AlbumLinkCreate {
            label: link.label,
            expires_at: link.expires_at.map(moment).transpose()?,
            password: link.password,
            allow_downloads: link.allows_downloads,
            originals: link.gives_originals,
            accepts_future_photos: link.accepts_future_photos,
            access: link.access,
        };
        let created = self.inner.runtime.block_on(client.create_album_link(id, &body));
        let created = self.inner.noting(&client, created)?;
        Ok(created.url.unwrap_or_else(|| client.album_link_url(&created.token)))
    }

    /// Changes what `change` names, so that what somebody else changed about the link meanwhile stays.
    pub fn change_album_link(&self, album: &str, link: &str, change: AlbumLinkChange) -> Result<()> {
        let client = self.elea()?;
        let (album, link) = (elea_id(album)?, link_id(link)?);
        let body = AlbumLinkUpdate {
            label: change.label,
            expires_at: match change.expires_at {
                Change::Keep => Change::Keep,
                Change::Remove => Change::Remove,
                Change::Set(seconds) => Change::Set(moment(seconds)?),
            },
            password: change.password,
            allow_downloads: change.allows_downloads,
            originals: change.gives_originals,
            access: change.access,
        };
        let changed = self.inner.runtime.block_on(client.update_album_link(album, link, &body));
        self.inner.noting(&client, changed)
    }

    /// Ends a link, also for people who opened it before.
    pub fn revoke_album_link(&self, album: &str, link: &str) -> Result<()> {
        let client = self.elea()?;
        let (album, link) = (elea_id(album)?, link_id(link)?);
        let revoked = self.inner.runtime.block_on(client.revoke_album_link(album, link));
        self.inner.noting(&client, revoked)
    }
}

fn link_id(link: &str) -> Result<Uuid> {
    Uuid::parse_str(link).map_err(|_| Error::UnknownLink)
}

fn moment(seconds: i64) -> Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(seconds).map_err(|_| Error::InvalidDay)
}

impl From<elea_protocol::AlbumLink> for AlbumLink {
    fn from(link: elea_protocol::AlbumLink) -> Self {
        Self {
            id: link.id.to_string(),
            label: link.label,
            created_at: link.created_at.unix_timestamp(),
            expires_at: link.expires_at.map(OffsetDateTime::unix_timestamp),
            has_password: link.has_password,
            allows_downloads: link.allow_downloads,
            gives_originals: link.originals,
            access: link.access,
        }
    }
}

#[cfg(test)]
mod tests;
