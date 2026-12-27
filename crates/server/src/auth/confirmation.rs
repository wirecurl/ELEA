//! Fresh confirmations: the user of a session or device just proved themselves again, with their password, a passkey or
//! at a provider their account is linked to. For a few minutes that session or device may then add a lasting way to
//! sign in, so a stolen session alone cannot. In the same way it opens the area of what the user hides, which stays
//! open for as long as it is used. Neither stands in for the other, so looking through that area does not leave the
//! account open.
//!
//! Confirmations live in memory; a restart drops them, and the user confirms again.

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use elea_protocol::ConfirmationPurpose;
use uuid::Uuid;

use super::expiring::Expiring;
use crate::error::Error;

/// How long a confirmation lasts, one of the hidden area after its last use.
pub const LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Confirmations need a signed-in user, of whom a server has few.
const MOST: usize = 1_000;

/// The sessions and devices confirmed lately, by what for.
#[derive(Debug)]
pub struct Confirmations {
    account: Expiring<Uuid, ()>,
    hidden: Expiring<Uuid, ()>,
}

impl Default for Confirmations {
    fn default() -> Self {
        Self { account: Expiring::new(MOST, LIFETIME), hidden: Expiring::new(MOST, LIFETIME) }
    }
}

impl Confirmations {
    /// Records that the user of `credential`, a session or device, just proved themselves for `purpose`.
    pub fn confirm(&self, credential: Uuid, purpose: ConfirmationPurpose, now: Instant) {
        match purpose {
            ConfirmationPurpose::Account => self.account.insert(credential, (), now),
            ConfirmationPurpose::Hidden => self.hidden.insert(credential, (), now),
        }
    }

    /// `confirmation_required` unless the user of `credential` proved themselves for their account within [`LIFETIME`].
    pub fn require(&self, credential: Uuid, now: Instant) -> Result<(), Error> {
        if self.account.contains(credential, now) { Ok(()) } else { Err(required()) }
    }

    /// `confirmation_required` unless the hidden area is open for `credential`; it stays so for another [`LIFETIME`].
    pub fn keep_hidden_open(&self, credential: Uuid, now: Instant) -> Result<(), Error> {
        if self.hidden.renew(credential, now) { Ok(()) } else { Err(required()) }
    }

    /// Whether the hidden area is open for `credential`, which this does not prolong.
    pub fn is_hidden_open(&self, credential: Uuid, now: Instant) -> bool {
        self.hidden.contains(credential, now)
    }

    /// Closes the hidden area for `credential`.
    pub fn close_hidden(&self, credential: Uuid) {
        self.hidden.remove(credential);
    }
}

fn required() -> Error {
    Error::client(
        StatusCode::FORBIDDEN,
        "confirmation_required",
        "confirm with the password, a passkey or at a linked provider first",
    )
}
