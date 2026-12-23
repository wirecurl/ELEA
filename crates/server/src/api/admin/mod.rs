//! Endpoints for admins under `/api/admin`.

use elea_protocol::{ModelDownload, ModelFailure, ModelState};

use crate::ml::State;

pub(super) mod faces;
pub(super) mod immich_sources;
pub(super) mod integrity;
pub(super) mod invitations;
pub(super) mod oidc_providers;
pub(super) mod settings;
pub(super) mod smart_search;
pub(super) mod snapshots;
pub(super) mod storage;
pub(super) mod users;

/// Where the files of a model stand, as the API says it.
fn model_state(state: State) -> ModelState {
    match state {
        State::Missing => ModelState::Missing,
        State::Downloading { done, total } => ModelState::Downloading(ModelDownload { done, total }),
        State::Ready => ModelState::Ready,
        State::Failed(reason) => ModelState::Failed(ModelFailure { reason }),
    }
}
