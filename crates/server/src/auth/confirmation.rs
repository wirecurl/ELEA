//! Fresh confirmations: the user of a session or device just proved themselves again, with their password, a passkey
//! or at a provider their account is linked to. For a few minutes that session or device may then add a lasting way to sign
//! in, so a stolen session alone cannot.
//!
//! Confirmations live in memory; a restart drops them, and the user confirms again.

use std::time::{Duration, Instant};

use axum::http::StatusCode;
use uuid::Uuid;

use super::expiring::Expiring;
use crate::error::Error;

/// How long a confirmation lasts.
pub const LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Confirmations need a signed-in user, of whom a server has few.
const MOST: usize = 1_000;

/// The sessions and devices confirmed lately.
#[derive(Debug)]
pub struct Confirmations(Expiring<Uuid, ()>);

impl Default for Confirmations {
    fn default() -> Self {
        Self(Expiring::new(MOST, LIFETIME))
    }
}

impl Confirmations {
    /// Records that the user of `credential`, a session or device, just proved themselves.
    pub fn confirm(&self, credential: Uuid, now: Instant) {
        self.0.insert(credential, (), now);
    }

    /// `confirmation_required` unless the user of `credential` proved themselves within [`LIFETIME`].
    pub fn require(&self, credential: Uuid, now: Instant) -> Result<(), Error> {
        if self.0.contains(credential, now) {
            return Ok(());
        }
        Err(Error::client(
            StatusCode::FORBIDDEN,
            "confirmation_required",
            "confirm with the password, a passkey or at a linked provider first",
        ))
    }
}
