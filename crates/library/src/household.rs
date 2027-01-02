//! The shared library of the household: who is in it, who is invited, and which of the user's new photos go into it on
//! their own. Elea only. Changes here need the server and are not queued.

use std::sync::Arc;
use std::time::Duration;

use elea_protocol::{ContributionRule, LeaveKeep};
use time::Date;
use uuid::Uuid;

use crate::backend::Backend;
use crate::model::{Household, Invitation, Person, SharingRule};
use crate::{Error, Inner, Library, Result, elea, lock, refresh};

/// How long a change waits for the library to show it before it reports success anyway.
const SHOWN_WITHIN: Duration = Duration::from_secs(5);

impl Library {
    /// The shared library as the last sync left it, with what the server last said about invitations and rules; empty
    /// on Immich.
    pub fn household(&self) -> Result<Household> {
        let Some(session) = self.session() else { return Ok(Household::default()) };
        let sharing = lock(&self.inner.notices).sharing.clone();
        let (invitations, rules) = match sharing {
            Some(sharing) => (sharing.invitations, Some(sharing.rules)),
            None => (Vec::new(), None),
        };
        let user = &session.file.user_id;
        let (received, sent) = invitations.into_iter().partition(|invitation| invitation.user.id.to_string() == *user);
        let entries = |invitations: Vec<elea_protocol::SharedLibraryInvitation>| {
            invitations.into_iter().map(Invitation::from).collect()
        };
        Ok(Household {
            library: self.inner.store.shared_library(user)?,
            received: entries(received),
            sent: entries(sent),
            rules: rules.map(|rules| rules.into_iter().map(SharingRule::from).collect()),
        })
    }

    /// The users of the server who are neither members nor invited. Blocks; call it from a worker thread.
    pub fn invitable(&self) -> Result<Vec<Person>> {
        let client = self.elea()?;
        let found = self.inner.runtime.block_on(async {
            tokio::try_join!(client.users(), client.libraries(), client.shared_library_invitations())
        });
        let (mut users, libraries, invitations) = self.inner.noting(&client, found)?;
        users.retain(|user| {
            let known = |member: &elea_protocol::LibraryMember| member.id == user.id;
            !libraries.iter().flat_map(|library| &library.members).any(known)
                && !invitations.iter().any(|invitation| known(&invitation.user))
        });
        Ok(users.into_iter().map(|user| Person { id: user.id.to_string(), name: user.name }).collect())
    }

    /// Creates the shared library with the user as its first member. Like all changes here it returns once the library
    /// shows it. Blocks; call it from a worker thread.
    pub fn create_shared_library(&self, name: &str) -> Result<()> {
        self.arrange(async |client| client.create_shared_library(name).await)
    }

    pub fn rename_shared_library(&self, name: &str) -> Result<()> {
        self.arrange(async |client| client.rename_shared_library(name).await)
    }

    /// Invites a user from [`Library::invitable`]; they join once they accept.
    pub fn invite(&self, user: &str) -> Result<()> {
        let user = Uuid::parse_str(user).map_err(|_| Error::UnknownUser)?;
        self.arrange(async |client| client.invite(user).await)
    }

    /// Joins the shared library, or turns the invitation down.
    pub fn answer_invitation(&self, invitation: &str, accept: bool) -> Result<()> {
        let invitation = Uuid::parse_str(invitation).map_err(|_| Error::UnknownInvitation)?;
        self.arrange(async |client| client.answer_invitation(invitation, accept).await)
    }

    /// Leaves the shared library with a copy of everything in it or of what the user added. With its last member the
    /// shared library is gone and everything in it theirs.
    pub fn leave_shared_library(&self, keep_everything: bool) -> Result<()> {
        let keep = if keep_everything { LeaveKeep::Everything } else { LeaveKeep::Mine };
        self.arrange(async |client| client.leave_shared_library(keep).await)
    }

    /// Replaces the rules by which the user's new photos go into the shared library.
    pub fn set_sharing_rules(&self, rules: &[SharingRule]) -> Result<()> {
        let rules = rules.iter().copied().map(ContributionRule::try_from).collect::<Result<Vec<_>>>()?;
        self.arrange(async |client| client.set_contribution_rules(rules).await)
    }

    /// Makes a change on the server and waits until the library shows it. A refusal says that what the library shows is
    /// out of date, so it is read again as well.
    pub(crate) fn arrange<T>(
        &self,
        change: impl AsyncFnOnce(&elea::Client) -> std::result::Result<T, elea::Error>,
    ) -> Result<T> {
        let client = self.elea()?;
        let inner = &self.inner;
        let changed = inner.runtime.block_on(async {
            let changed = change(&client).await;
            if changed.is_ok() {
                // What a refresh read before the change is dropped.
                lock(&inner.notices).epoch += 1;
                shown(inner).await;
            } else {
                refresh(inner);
            }
            changed
        });
        inner.noting(&client, changed)
    }

    /// The Elea server of the account.
    pub(crate) fn elea(&self) -> Result<elea::Client> {
        let session = self.session().ok_or(Error::SignedOut)?;
        match session.backend {
            Backend::Immich(_) => Err(Error::Unsupported),
            Backend::Elea(_) if session.file.expired => Err(elea::Error::SignedOut.into()),
            Backend::Elea(client) => Ok(client),
        }
    }
}

/// Waits for a refresh that began after now.
async fn shown(inner: &Arc<Inner>) {
    let Some(last) = refresh(inner) else { return };
    let mut refreshed = inner.refreshed.subscribe();
    let _ = tokio::time::timeout(SHOWN_WITHIN, refreshed.wait_for(|refreshed| refreshed.ended >= last)).await;
}

impl From<elea_protocol::SharedLibraryInvitation> for Invitation {
    fn from(invitation: elea_protocol::SharedLibraryInvitation) -> Self {
        Self {
            id: invitation.id.to_string(),
            user: invitation.user.name,
            invited_by: invitation.invited_by.name,
            created_at: invitation.created_at.unix_timestamp(),
        }
    }
}

impl From<ContributionRule> for SharingRule {
    fn from(rule: ContributionRule) -> Self {
        Self { start_day: rule.start_date.map(Date::to_julian_day), camera_only: rule.camera_only }
    }
}

impl TryFrom<SharingRule> for ContributionRule {
    type Error = Error;

    fn try_from(rule: SharingRule) -> Result<Self> {
        let start_date = rule.start_day.map(Date::from_julian_day).transpose().map_err(|_| Error::InvalidDay)?;
        Ok(Self { start_date, camera_only: rule.camera_only })
    }
}

#[cfg(test)]
mod tests;
