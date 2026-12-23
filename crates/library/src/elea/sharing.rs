//! What the server tells the user about sharing outside the sync: the open invitations into the shared library and the
//! user's rules for sharing automatically. Fetched and held in memory like the [notices](super::notices).

use elea_protocol::{ContributionRule, SharedLibraryInvitation};

use super::{Client, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sharing {
    /// Those the user received and, for a member, all that wait for an answer.
    pub invitations: Vec<SharedLibraryInvitation>,
    pub rules: Vec<ContributionRule>,
}

pub(crate) async fn fetch(client: &Client) -> Result<Sharing> {
    let (invitations, rules) = tokio::try_join!(client.shared_library_invitations(), client.contribution_rules())?;
    Ok(Sharing { invitations, rules })
}
