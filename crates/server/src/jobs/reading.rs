//! Having `elea-ml` read the previews of photos one by one, so that none keeps those after it from being read.

use std::path::PathBuf;
use std::time::Duration;

use uuid::Uuid;

use super::JobError;
use crate::derived::Rendition;
use crate::ml::Failure;
use crate::state::AppState;

/// After every so many failures in a row the run asks whether it is the photos.
const FAILURES: usize = 2;
/// Gives `elea-ml` the time to start again after as many crashes.
const PAUSE: Duration = Duration::from_millis(1500);

/// What became of a photo.
#[derive(Debug)]
pub(super) enum Outcome<T> {
    Read(T),
    Unreadable,
    /// Its preview is missing and has to be rendered again.
    Missing,
}

impl<T> Outcome<T> {
    pub(super) fn read(&self) -> Option<&T> {
        if let Self::Read(content) = self { Some(content) } else { None }
    }
}

/// Photos nobody has read, each with the thumbhash of what it shows.
pub(super) struct Batch {
    pub photos: Vec<(Uuid, Vec<u8>)>,
    /// A photo that could be read before.
    pub readable: Option<Uuid>,
}

pub(super) struct Run<T> {
    pub outcomes: Vec<(Uuid, Vec<u8>, Outcome<T>)>,
    /// Why the rest was not read: not for the photos.
    pub failure: Option<Failure>,
}

/// Has `read` read the preview of each photo. One it fails at twice while it can read another is given up.
pub(super) async fn read_batch<T, F>(
    state: &AppState,
    batch: Batch,
    read: impl Fn(PathBuf) -> F,
) -> Result<Run<T>, JobError>
where
    F: Future<Output = Result<T, Failure>>,
{
    let mut run = Run { outcomes: Vec::with_capacity(batch.photos.len()), failure: None };
    let mut readable = batch.readable;
    let mut suspects = Vec::new();
    let mut in_a_row = 0;
    for (asset, thumbhash) in batch.photos {
        match read_one(state, asset, &read).await? {
            Ok(outcome) => {
                in_a_row = 0;
                if outcome.read().is_some() {
                    readable = Some(asset);
                }
                run.outcomes.push((asset, thumbhash, outcome));
            }
            Err(failure @ Failure::Interrupted(_)) => {
                run.failure = Some(failure);
                return Ok(run);
            }
            Err(failure) => {
                tracing::warn!(%asset, error = %failure, "a photo could not be read");
                let damaged = matches!(failure, Failure::ModelDamaged(_));
                in_a_row += 1;
                tokio::time::sleep(PAUSE).await;
                if damaged || (in_a_row % FAILURES == 0 && reads(state, readable, &read).await? == Some(false)) {
                    run.failure = Some(failure);
                    return Ok(run);
                }
                suspects.push((asset, thumbhash, failure));
            }
        }
    }
    for (asset, thumbhash, failure) in suspects {
        if reads(state, readable, &read).await? != Some(true) {
            run.failure = Some(failure);
            return Ok(run);
        }
        let outcome = match read_one(state, asset, &read).await? {
            Ok(outcome) => outcome,
            Err(failure @ Failure::Interrupted(_)) => {
                run.failure = Some(failure);
                return Ok(run);
            }
            Err(failure) => {
                tracing::error!(%asset, error = %failure, "a photo cannot be read and is left out");
                tokio::time::sleep(PAUSE).await;
                Outcome::Unreadable
            }
        };
        run.outcomes.push((asset, thumbhash, outcome));
    }
    Ok(run)
}

async fn read_one<T, F>(
    state: &AppState,
    asset: Uuid,
    read: &impl Fn(PathBuf) -> F,
) -> Result<Result<Outcome<T>, Failure>, JobError>
where
    F: Future<Output = Result<T, Failure>>,
{
    let preview = state.derived().path(asset, Rendition::Preview);
    Ok(match read(preview.clone()).await {
        Ok(content) => Ok(Outcome::Read(content)),
        Err(Failure::ImageUnreadable(message)) => {
            tracing::warn!(%asset, error = message, "the preview cannot be read");
            Ok(if tokio::fs::try_exists(&preview).await? { Outcome::Unreadable } else { Outcome::Missing })
        }
        Err(failure) => Err(failure),
    })
}

/// Whether the photo that could be read before can be read now, `None` when there is none.
async fn reads<T, F>(
    state: &AppState,
    readable: Option<Uuid>,
    read: &impl Fn(PathBuf) -> F,
) -> Result<Option<bool>, JobError>
where
    F: Future<Output = Result<T, Failure>>,
{
    let Some(readable) = readable else { return Ok(None) };
    Ok(Some(matches!(read_one(state, readable, read).await?, Ok(Outcome::Read(_)))))
}
