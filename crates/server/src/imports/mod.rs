//! Imports of Google Takeouts, folders and archives, apart from HTTP.
//!
//! Uploaded files wait in a directory of their import, which only the server reads. It goes once the import is over
//! or was left alone for too long. Other imports read a folder on the server, which stays as it is. [`scan`] looks
//! through them and [`matching`] brings together what it found, which the user sees as a preview. Once they start it,
//! [`run`] brings the photos and videos in; [`undo`] takes them back.

use std::sync::{Mutex, PoisonError};

use elea_protocol::ImportState;
use uuid::Uuid;

use crate::db;
use crate::db::imports::Over;
use crate::error::Error;
use crate::jobs::{self, Job, JobError, Priority};
use crate::originals::reach::Away;
use crate::state::AppState;

mod archive;
pub mod automatic;
mod files;
mod fill;
pub mod folders;
mod matching;
pub mod names;
mod place;
mod run;
mod scan;
mod server_folder;
pub mod sidecar;
mod sniff;
mod tar;
#[cfg(test)]
pub mod tests;
mod undo;
pub mod xmp;

pub use archive::is_opened;
pub use files::{checked_folder, folder_error, server_folder};
pub use place::{is_litter, is_takeout};
pub use server_folder::ItemKind;

/// The largest photo or video an import takes.
const MAX_ORIGINAL: u64 = 64 << 30;
/// How long an import waits before it asks again whether it is its turn, in seconds.
const TURN: i64 = 15;

/// The import at work: one at a time on the whole server, since each keeps the disk and processors busy.
#[derive(Debug, Default)]
pub struct Turn(Mutex<Option<Uuid>>);

/// Ends the turn when it is dropped.
#[derive(Debug)]
struct Working<'a>(&'a Turn);

impl Turn {
    /// Whether another import than this one is at work.
    pub fn is_taken_from(&self, import: Uuid) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_some_and(|working| working != import)
    }

    fn take(&self, import: Uuid) -> Option<Working<'_>> {
        let mut working = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if working.is_some() {
            return None;
        }
        *working = Some(import);
        Some(Working(self))
    }
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Why the work on an import ended early.
#[derive(Debug)]
enum Stop {
    /// Its user stopped or deleted it.
    Asked,
    Failed(Error),
}

impl From<Away> for Stop {
    fn from(away: Away) -> Self {
        Self::Failed(away.into())
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

/// Does what the import's state asks for. A failure is kept with the import, for its user to see and try again.
pub async fn work(state: &AppState, import: Uuid) -> Result<(), JobError> {
    let Some(_working) = state.imports().take(import) else {
        let later = db::now() + TURN;
        state
            .store()
            .write(move |tx| {
                let is_automatic =
                    db::imports::current(tx, import)?.is_some() && db::imports::is_automatic(tx, import)?;
                let priority = if is_automatic { Priority::Backlog } else { Priority::Upload };
                jobs::enqueue_at(tx, &Job::Import(jobs::Import { import }), priority, later)
            })
            .await?;
        state.jobs_queued();
        return Ok(());
    };
    let current = state.store().read(move |conn| Ok::<_, Error>(db::imports::current(conn, import)?)).await?;
    let work = async {
        match current {
            Some((user, ImportState::Scanning)) => look_through(state, import, user).await,
            Some((user, ImportState::Running)) => bring_in(state, import, user).await,
            Some((user, ImportState::Undoing)) => undo::run(state, import, user).await,
            _ => Ok(()),
        }
    };
    let error = match state.storage().reach().using(work).await {
        Ok(()) | Err(Stop::Asked) => return Ok(()),
        Err(Stop::Failed(error)) => error,
    };
    let problem = match &error {
        Error::Client { code, .. } | Error::Assets { code, .. } => code,
        Error::InsufficientStorage => "insufficient_storage",
        // It goes on by itself once they are back.
        Error::OriginalsAway => return Err(error.into()),
        Error::TooManyAttempts { .. } | Error::TooManyFiles | Error::Internal(_) => "internal",
    };
    tracing::error!(%import, %error, "an import could not go on");
    let now = db::now();
    let is_full = matches!(error, Error::InsufficientStorage);
    state
        .store()
        .write(move |tx| {
            if is_full {
                db::imports::pause(tx, import, Some(problem), now)?;
            }
            // Only a run can pause.
            Ok::<_, Error>(db::imports::fail(tx, import, problem, now)?)
        })
        .await?;
    Ok(())
}

async fn bring_in(state: &AppState, import: Uuid, user: Uuid) -> Result<(), Stop> {
    let all_through = run::run(state, import, user).await?;
    let now = db::now();
    let done = state
        .store()
        .write(move |tx| {
            if !db::imports::is(tx, import, ImportState::Running)? {
                return Ok(false);
            }
            let is_automatic = db::imports::is_automatic(tx, import)?;
            if is_automatic {
                db::folder_import::record_passed(tx, import)?;
            }
            if all_through {
                db::imports::finish(tx, import, Over::Done, now)?;
                if is_automatic {
                    db::imports::forget_empty(tx, import)?;
                }
            } else {
                db::imports::fail(tx, import, "import_incomplete", now)?;
            }
            Ok::<_, Error>(all_through)
        })
        .await?;
    if done {
        remove_files(state, import).await?;
    }
    Ok(())
}

async fn look_through(state: &AppState, import: Uuid, user: Uuid) -> Result<(), Stop> {
    scan::run(state, import).await?;
    let preview = matching::run(state, import, user).await?;
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            db::imports::preview(tx, import, &preview, now)?;
            if db::imports::is(tx, import, ImportState::Ready)? && db::imports::is_automatic(tx, import)? {
                db::imports::start(tx, import, db::imports::options(tx, import)?, now)?;
                jobs::enqueue(tx, &Job::Import(jobs::Import { import }), Priority::Backlog)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

/// Removes an uploaded file and its bytes; the caller holds it.
pub async fn discard_file(state: &AppState, import: Uuid, file: Uuid) -> Result<(), Error> {
    // The bytes go first: a row without its file is noticed and removed, a file without its row only by `tidy`.
    state.storage().discard(&state.storage().import_path(import, file)).await.map_err(Error::internal)?;
    let now = db::now();
    state.store().write(move |tx| Ok::<_, Error>(db::imports::delete_file(tx, import, file, now)?)).await
}

/// Removes every uploaded file of an import.
pub async fn remove_files(state: &AppState, import: Uuid) -> Result<(), Error> {
    state.storage().discard_import(import).await.map_err(Error::internal)
}

/// Forgets imports that expired and removes files no import needs any more. An import whose job was given up, as when
/// the server crashed over it again and again, fails, so that its user can go on.
pub async fn tidy(state: &AppState) -> Result<(), Error> {
    let now = db::now();
    state
        .store()
        .write(move |tx| {
            for import in db::imports::working(tx)? {
                let status = jobs::status(tx, &Job::Import(jobs::Import { import }))?;
                if matches!(status, db::jobs::Status::Failed | db::jobs::Status::Absent) {
                    db::imports::fail(tx, import, "internal", now)?;
                }
            }
            Ok::<_, Error>(db::imports::expire(tx, now)?)
        })
        .await?;
    let read = async { tokio::fs::read_dir(state.storage().imports_dir()).await.map_err(Error::internal) };
    let mut entries = state.storage().reach().using(read).await?;
    while let Some(entry) = entries.next_entry().await.map_err(Error::internal)? {
        let Some(import) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else {
            continue;
        };
        if !state.store().read(move |conn| Ok::<_, Error>(db::imports::needs_files(conn, import)?)).await? {
            remove_files(state, import).await?;
        }
    }
    Ok(())
}
