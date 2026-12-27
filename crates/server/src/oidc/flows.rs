//! Sign-ins at a provider that have started and wait for its answer, in memory.
//!
//! Each is found by its `state`, taken out on the first answer whatever its outcome, so it works once, and forgotten
//! after [`LIFETIME`]. The table is bounded; when it is full the oldest flow goes.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use elea_protocol::ConfirmationPurpose;
use uuid::Uuid;

use crate::auth::token::Token;

/// How long a person has at the provider before the flow is forgotten.
pub const LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Bounds the memory that starting flows without finishing them can take.
const MOST_FLOWS: usize = 1000;

/// What the person wants to do once the provider answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// Sign in, then open `redirect`, a path of the web app.
    SignIn { redirect: Option<String> },
    /// Link the identity to the user of the web session that started the flow.
    Link { user: Uuid, session: Uuid },
    /// Accept the invitation with `token` as a new account with the identity and no password.
    Invitation { token: Token, username: String, name: String },
    /// Confirm the web session of `user` that started the flow, for `purpose`: the person signed in again with the
    /// identity linked to the account. Then open `redirect`, a path of the web app, or the account page.
    Confirm { user: Uuid, session: Uuid, purpose: ConfirmationPurpose, redirect: Option<String> },
}

impl Purpose {
    /// Whether the provider must have the person sign in again, even with a session of its own.
    pub fn reauthenticates(&self) -> bool {
        matches!(self, Self::Confirm { .. })
    }
}

/// A started flow.
#[derive(Clone, PartialEq, Eq)]
pub struct Flow {
    pub provider: Uuid,
    pub nonce: String,
    /// The PKCE code verifier; the provider saw only its SHA-256.
    pub verifier: String,
    pub purpose: Purpose,
    pub started: Instant,
}

impl std::fmt::Debug for Flow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flow").field("provider", &self.provider).field("purpose", &self.purpose).finish_non_exhaustive()
    }
}

/// The flows waiting for an answer, by `state`.
#[derive(Debug, Default)]
pub struct Flows {
    waiting: Mutex<HashMap<String, Flow>>,
}

impl Flows {
    pub fn insert(&self, state: String, flow: Flow) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let now = flow.started;
        waiting.retain(|_, flow| !expired(flow, now));
        if waiting.len() >= MOST_FLOWS {
            let oldest = waiting.iter().min_by_key(|(_, flow)| flow.started).map(|(state, _)| state.clone());
            if let Some(oldest) = oldest {
                waiting.remove(&oldest);
            }
        }
        waiting.insert(state, flow);
    }

    /// Takes the flow of `state` out, unless it is unknown, was taken already or ran out.
    pub fn take(&self, state: &str, now: Instant) -> Option<Flow> {
        let flow = self.waiting.lock().unwrap_or_else(PoisonError::into_inner).remove(state)?;
        (!expired(&flow, now)).then_some(flow)
    }
}

fn expired(flow: &Flow, now: Instant) -> bool {
    now.saturating_duration_since(flow.started) >= LIFETIME
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use uuid::Uuid;

    use super::{Flow, Flows, LIFETIME, MOST_FLOWS, Purpose};

    fn flow(started: Instant) -> Flow {
        Flow {
            provider: Uuid::now_v7(),
            nonce: "nonce".to_owned(),
            verifier: "verifier".to_owned(),
            purpose: Purpose::SignIn { redirect: None },
            started,
        }
    }

    #[test]
    fn a_flow_is_taken_once() {
        let flows = Flows::default();
        let now = Instant::now();
        let started = flow(now);
        flows.insert("state".to_owned(), started.clone());

        assert_eq!(flows.take("other", now), None);
        assert_eq!(flows.take("state", now), Some(started));
        assert_eq!(flows.take("state", now), None, "replayed");
    }

    #[test]
    fn a_flow_runs_out() {
        let flows = Flows::default();
        let now = Instant::now();
        flows.insert("fresh".to_owned(), flow(now));
        flows.insert("old".to_owned(), flow(now));

        assert!(flows.take("fresh", now + LIFETIME.saturating_sub(Duration::from_secs(1))).is_some());
        assert_eq!(flows.take("old", now + LIFETIME), None);
    }

    #[test]
    fn the_oldest_flow_goes_when_the_table_is_full() {
        let flows = Flows::default();
        let now = Instant::now();
        for n in 0..MOST_FLOWS {
            let offset = u64::try_from(n).expect("small");
            flows.insert(format!("state {n}"), flow(now + Duration::from_millis(offset)));
        }

        let later = now + Duration::from_secs(5);
        flows.insert("newest".to_owned(), flow(later));

        assert_eq!(flows.take("state 0", later), None);
        assert!(flows.take("state 1", later).is_some());
        assert!(flows.take("newest", later).is_some());
    }

    #[test]
    fn expired_flows_make_room_first() {
        let flows = Flows::default();
        let now = Instant::now();
        for n in 0..MOST_FLOWS {
            flows.insert(format!("state {n}"), flow(now));
        }
        let later = now + LIFETIME;
        flows.insert("kept".to_owned(), flow(now + LIFETIME.saturating_sub(Duration::from_secs(1))));
        flows.insert("newest".to_owned(), flow(later));

        assert!(flows.take("kept", later).is_some(), "only expired flows were removed");
        assert!(flows.take("newest", later).is_some());
    }
}
