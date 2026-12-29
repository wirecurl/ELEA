//! Links that show an album of the user's to people without an account. Elea only, and nothing here is queued: nobody
//! should believe that a link is revoked while that still waits for the server.

use elea_protocol::{AlbumLinkCreate, LinkAccess};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::backend::elea_id;
use crate::model::{AlbumLink, AlbumLinks, NewAlbumLink};
use crate::{Error, Library, Result};

impl Library {
    /// The links to an album, as the server says now. Blocks, as everything here; call it from a worker thread.
    pub fn album_links(&self, album: &str) -> Result<AlbumLinks> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let has_criteria = self.has_criteria(album)?;
        let leaves_out = async { if has_criteria { client.album_leaves_out(id).await } else { Ok(false) } };
        let found = self.inner.runtime.block_on(async { tokio::try_join!(client.album_links(id), leaves_out) });
        let (links, leaves_out) = self.inner.noting(&client, found)?;
        Ok(AlbumLinks { links: links.into_iter().map(Into::into).collect(), is_shareable: !leaves_out })
    }

    /// Makes a link and returns its address, which nobody can look up later. For a smart album the user has to have
    /// accepted that it goes on to show whatever matches it later.
    pub fn create_album_link(&self, album: &str, link: NewAlbumLink) -> Result<String> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let expires_at = link.expires_at.map(OffsetDateTime::from_unix_timestamp).transpose();
        let body = AlbumLinkCreate {
            label: link.label,
            expires_at: expires_at.map_err(|_| Error::InvalidDay)?,
            password: link.password,
            allow_downloads: link.allows_downloads,
            originals: link.gives_originals,
            accepts_future_photos: link.accepts_future_photos,
            access: LinkAccess::View,
        };
        let created = self.inner.runtime.block_on(client.create_album_link(id, &body));
        let created = self.inner.noting(&client, created)?;
        Ok(created.url.unwrap_or_else(|| client.album_link_url(&created.token)))
    }

    /// Ends a link, also for people who opened it before.
    pub fn revoke_album_link(&self, album: &str, link: &str) -> Result<()> {
        let client = self.elea()?;
        let (album, link) = (elea_id(album)?, Uuid::parse_str(link).map_err(|_| Error::UnknownLink)?);
        let revoked = self.inner.runtime.block_on(client.revoke_album_link(album, link));
        self.inner.noting(&client, revoked)
    }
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
