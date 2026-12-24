//! Whom an album is shared with. Elea only. Nothing here is queued: nobody should believe that an album is no longer
//! shared while that still waits for the server.

use std::collections::HashSet;

use elea_protocol::{AlbumMemberRole, AlbumMemberUpdate, AlbumSharingUpdate};
use uuid::Uuid;

use crate::backend::elea_id;
use crate::model::{AlbumMember, AlbumRole, AlbumSharing, Member, Person};
use crate::{Error, Library, Result};

impl Library {
    /// Whom an album is shared with, as the server says now. Blocks; call it from a worker thread.
    pub fn album_sharing(&self, album: &str) -> Result<AlbumSharing> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let has_criteria = self.has_criteria(album)?;
        let leaves_out = async { if has_criteria { client.album_leaves_out(id).await } else { Ok(false) } };
        let found = self.inner.runtime.block_on(async { tokio::try_join!(client.album_sharing(id), leaves_out) });
        let (sharing, leaves_out) = self.inner.noting(&client, found)?;
        let user = self.user()?;
        let owner = Member { is_user: sharing.owner.id == user, name: sharing.owner.name };
        Ok(AlbumSharing {
            is_shareable: owner.is_user && !leaves_out,
            owner,
            members: sharing
                .members
                .into_iter()
                .map(|member| AlbumMember {
                    id: member.user.id.to_string(),
                    is_user: member.user.id == user,
                    name: member.user.name,
                    can_add: member.role == AlbumMemberRole::Contributor,
                    count: member.asset_count,
                })
                .collect(),
            allows_downloads: sharing.allow_downloads,
        })
    }

    /// The users of the server who do not see the album yet. Blocks; call it from a worker thread.
    pub fn album_candidates(&self, album: &str) -> Result<Vec<Person>> {
        let client = self.elea()?;
        let id = elea_id(album)?;
        let found = self.inner.runtime.block_on(async { tokio::try_join!(client.users(), client.album_sharing(id)) });
        let (users, sharing) = self.inner.noting(&client, found)?;
        let mut taken: HashSet<Uuid> = sharing.members.iter().map(|member| member.user.id).collect();
        taken.insert(sharing.owner.id);
        let free = users.into_iter().filter(|user| !taken.contains(&user.id));
        Ok(free.map(|user| Person { id: user.id.to_string(), name: user.name }).collect())
    }

    /// Shares an album of the user's with somebody, or changes whether they may add to it. To share a smart one with
    /// somebody new the user has to have accepted that it goes on to show them whatever matches it later. Like all
    /// changes here it returns once the library shows it, and blocks.
    pub fn share_album(&self, album: &str, user: &str, can_add: bool, accepts_future_photos: bool) -> Result<()> {
        let (album, user) = (elea_id(album)?, member_id(user)?);
        let role = if can_add { AlbumMemberRole::Contributor } else { AlbumMemberRole::Viewer };
        let member = AlbumMemberUpdate { role, accepts_future_photos };
        self.arrange(async |client| client.put_album_member(album, user, member).await)
    }

    /// Ends sharing an album of the user's with somebody. What they added leaves it.
    pub fn unshare_album(&self, album: &str, user: &str) -> Result<()> {
        let (album, user) = (elea_id(album)?, member_id(user)?);
        self.arrange(async |client| client.remove_album_member(album, user).await)
    }

    /// Leaves an album of somebody else. What the user added leaves it as well.
    pub fn leave_album(&self, album: &str) -> Result<()> {
        let (album, user) = (elea_id(album)?, self.user()?);
        self.arrange(async |client| client.remove_album_member(album, user).await)
    }

    /// Lets the members of an album of the user's save originals, or no longer.
    pub fn allow_album_downloads(&self, album: &str, allow: bool) -> Result<()> {
        let album = elea_id(album)?;
        self.arrange(async |client| {
            client.set_album_sharing(album, AlbumSharingUpdate { allow_downloads: allow }).await
        })
    }

    /// Whether an album has criteria the user may read, which only its owner may.
    pub(crate) fn has_criteria(&self, album: &str) -> Result<bool> {
        let mut albums = self.albums()?.into_iter();
        Ok(albums.any(|own| own.id == album && own.is_smart && own.role == AlbumRole::Owner))
    }

    fn user(&self) -> Result<Uuid> {
        elea_id(&self.session().ok_or(Error::SignedOut)?.file.user_id)
    }
}

fn member_id(user: &str) -> Result<Uuid> {
    Uuid::parse_str(user).map_err(|_| Error::UnknownUser)
}

#[cfg(test)]
mod tests;
