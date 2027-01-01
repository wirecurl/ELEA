//! Endpoints for admins under `/api/admin`.

use elea_protocol::{ModelDownload, ModelFailure, ModelState};

use crate::db::jobs::Status;
use crate::ml::{ModelFiles, State};

pub(super) mod faces;
pub(super) mod guest_uploads;
pub(super) mod immich_sources;
pub(super) mod import_folder;
pub(super) mod integrity;
pub(super) mod invitations;
pub(super) mod jobs;
pub(super) mod oidc_providers;
pub(super) mod settings;
pub(super) mod smart_search;
pub(super) mod snapshots;
pub(super) mod storage;
pub(super) mod subjects;
pub(super) mod text_recognition;
pub(super) mod users;

/// Where the files of a model stand, as the API says it. A download that waits for its turn has begun for the admin, who
/// would otherwise ask for it once more.
fn model_state(models: &ModelFiles, download: Status) -> ModelState {
    state_of(models.state(), models.download_size(), download)
}

fn state_of(state: State, size: u64, download: Status) -> ModelState {
    match state {
        State::Missing if matches!(download, Status::Queued { .. } | Status::Running) => {
            ModelState::Downloading(ModelDownload { done: 0, total: size })
        }
        State::Missing => ModelState::Missing,
        State::Downloading { done, total } => ModelState::Downloading(ModelDownload { done, total }),
        State::Ready => ModelState::Ready,
        State::Failed(reason) => ModelState::Failed(ModelFailure { reason }),
    }
}
