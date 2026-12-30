//! What guests send through links, apart from HTTP. Strangers write here, so nothing of it is trusted: [`limits`]
//! bounds how much there may be, [`sniff`] decides by the bytes whether a file is opened at all, [`check`] opens it
//! with confined tools, and only what the owner takes in reaches the library.
//!
//! The bytes are in `guests/` of the data directory, one file per row of `guest_files`, and what is made of them in
//! `guests/` of the derived directory.

use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

use axum::http::StatusCode;
use elea_media::Metadata;
use uuid::Uuid;

use crate::db;
use crate::db::guests::Taking;
use crate::error::Error;
use crate::ingest::{self, FromGuest, Outcome};
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

mod check;
pub mod limits;
mod sniff;
#[cfg(test)]
mod tests;

pub use check::run as check_next;
pub use limits::{MAX_FILE, PATIENCE, stalls};

/// How often a request that sends bytes asks whether its link still takes them.
#[cfg(not(test))]
const ASK_AGAIN: Duration = Duration::from_secs(5);
#[cfg(test)]
const ASK_AGAIN: Duration = Duration::from_millis(20);
/// How long the tidying waits for a file that a request works on.
const WAIT: Duration = Duration::from_secs(1);
/// A file without a row is removed once it is this old; one that just begins to arrive gets its row in a moment.
const UNCLAIMED: Duration = Duration::from_secs(60 * 60);

/// What the server keeps in memory about guests.
#[derive(Debug, Default)]
pub struct Guests {
    pub pace: limits::Pace,
    pub doors: limits::Doors,
    /// Held while files are taken in, so none is taken in twice, and while lost ones are looked for.
    taking: tokio::sync::Mutex<()>,
}

pub fn not_allowed() -> Error {
    Error::client(StatusCode::FORBIDDEN, "adding_not_allowed", "nothing can be added through this link")
}

/// Completes with the reason once the link that `file` arrives through takes nothing any more.
pub async fn closed(state: &AppState, file: Uuid) -> Error {
    loop {
        tokio::time::sleep(ASK_AGAIN).await;
        let now = db::now();
        // When the database does not answer, recording the bytes says so.
        if let Ok(false) = state.store().read(move |conn| Ok::<_, Error>(db::guests::is_open(conn, file, now)?)).await {
            return not_allowed();
        }
    }
}

/// Removes a file that did not arrive whole, or is nothing the server opens; the caller holds it.
pub async fn discard(state: &AppState, file: Uuid) -> Result<(), Error> {
    // The bytes go first: a row without its file is noticed and removed, a file without its row only by `tidy`.
    state.storage().discard(&state.storage().guest_path(file)).await.map_err(Error::internal)?;
    state.store().write(move |tx| Ok::<_, Error>(db::guests::forget_arriving(tx, file)?)).await
}

/// Keeps a file that arrived whole for the owner, unless it is nothing the server opens or the link ended; the caller
/// holds it.
pub async fn finish(state: &AppState, file: Uuid) -> Result<(), Error> {
    let path = state.storage().guest_path(file);
    let kind = state.storage().reach().judging(sniff::file(&path)).await.map_err(Error::internal)?;
    let refusal = if kind.is_none() {
        unsupported()
    } else {
        let now = db::now();
        let kept = state
            .store()
            .write(move |tx| {
                if !db::guests::is_open(tx, file, now)? {
                    return Ok(false);
                }
                db::guests::complete(tx, file, now)?;
                jobs::enqueue(tx, &Job::CheckGuestFiles, Priority::Backlog)?;
                Ok::<_, Error>(true)
            })
            .await?;
        if kept {
            state.jobs_queued();
            return Ok(());
        }
        not_allowed()
    };
    discard(state, file).await?;
    Err(refusal)
}

pub fn unsupported() -> Error {
    Error::client(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media", "not a photo or video guests can send")
}

/// Has a file looked into again whose thumbnail or preview is missing.
pub async fn look_again(state: &AppState, file: Uuid) -> Result<(), Error> {
    state
        .change(move |tx| {
            db::guests::look_again(tx, file)?;
            jobs::enqueue(tx, &Job::CheckGuestFiles, Priority::Backlog)
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

/// Takes files into the library and albums of `user` and returns the assets. It goes on when the client goes away; if a
/// file fails, those before it are in.
pub async fn take_in(state: &AppState, user: Uuid, files: Vec<Uuid>) -> Result<Vec<Uuid>, Error> {
    let state = state.clone();
    let all = async move {
        let _taking = state.guests().taking.lock().await;
        let files = state.store().read(move |conn| db::guests::to_take(conn, user, &files)).await?;
        let mut assets = Vec::with_capacity(files.len());
        for file in files {
            assets.push(take(&state, user, file).await?);
        }
        Ok(assets)
    };
    tokio::spawn(all).await.map_err(Error::internal)?
}

async fn take(state: &AppState, user: Uuid, taking: Taking) -> Result<Uuid, Error> {
    let Taking { file, guest_name, filename, modified_at, sha256, size, metadata } = taking;
    let raw = serde_json::from_str(&metadata).map_err(Error::internal)?;
    let parsed = elea_media::parse(&raw).map_err(Error::internal)?;
    let sent = FromGuest { guest_name, filename, modified_at, metadata: Metadata { raw, parsed } };
    let staged =
        state.storage().stage_known(&state.storage().guest_path(file), sha256, size).await.map_err(Error::internal)?;
    let now = db::now();
    let taken = ingest::ingest_from_guest(state, staged, user, sent, move |tx, ingested| {
        let album = db::guests::taken(tx, user, file)?;
        if ingested.outcome == Outcome::AlreadyPresent && db::guests::is_trashed(tx, ingested.asset)? {
            db::trash::restore(tx, user, &[ingested.asset], now)?;
        }
        if let Some(album) = album {
            db::albums::add(tx, user, None, album, &[ingested.asset], now)?;
        }
        Ok(())
    })
    .await?;
    remove(state, &[file]).await;
    Ok(taken.asset)
}

/// Removes what is on the disk of files the database let go. What cannot be removed now is by [`tidy`].
pub async fn remove(state: &AppState, files: &[Uuid]) {
    for &file in files {
        let removed = async {
            state.storage().discard(&state.storage().guest_path(file)).await?;
            match tokio::fs::remove_dir_all(state.derived().guest_dir(file)).await {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        };
        if let Err(error) = removed.await {
            tracing::warn!(%file, %error, "cannot remove a guest's file");
        }
    }
}

/// Lets go files that stopped arriving and those whose time ran out, and brings rows and files back together.
pub async fn tidy(state: &AppState) -> Result<(), Error> {
    forget_stuck(state).await?;
    let now = db::now();
    let expired = state.change(move |tx| Ok(db::guests::expire(tx, now)?)).await?;
    remove(state, &expired).await;
    {
        let _taking = state.guests().taking.lock().await;
        let kept = state.store().read(|conn| Ok::<_, Error>(db::guests::kept(conn)?)).await?;
        let missing = async {
            let mut lost = Vec::new();
            for &file in &kept {
                if !tokio::fs::try_exists(state.storage().guest_path(file)).await.map_err(Error::internal)? {
                    lost.push(file);
                }
            }
            Ok::<_, Error>(lost)
        };
        let lost = state.storage().reach().judging(missing).await?;
        remove(state, &lost).await;
        if !lost.is_empty() {
            state.change(move |tx| Ok(db::guests::lost(tx, &lost)?)).await?;
        }
        let sent = unclaimed(state.storage().guests_dir(), &kept);
        remove(state, &state.storage().reach().using(sent).await?).await;
        remove(state, &unclaimed(&state.derived().guests_dir(), &kept).await?).await;
    }
    let queued = state
        .store()
        .write(|tx| {
            let any = db::guests::any_unchecked(tx)?;
            if any {
                jobs::enqueue(tx, &Job::CheckGuestFiles, Priority::Backlog)?;
            }
            Ok::<_, Error>(any)
        })
        .await?;
    if queued {
        state.jobs_queued();
    }
    Ok(())
}

async fn forget_stuck(state: &AppState) -> Result<(), Error> {
    let stuck = || {
        let now = db::now();
        state.store().read(move |conn| Ok::<_, Error>(db::guests::stuck(conn, now)?))
    };
    for file in stuck().await? {
        // A request that writes to it is on its own way to an end.
        let Ok(Ok(_held)) = tokio::time::timeout(WAIT, state.uploads().acquire(file, false)).await else {
            continue;
        };
        if stuck().await?.contains(&file) {
            discard(state, file).await?;
        }
    }
    Ok(())
}

/// The files in `dir`, named by their ids, that are not among `kept` and are not new.
async fn unclaimed(dir: &Path, kept: &HashSet<Uuid>) -> Result<Vec<Uuid>, Error> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::internal(error)),
    };
    let mut unclaimed = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(Error::internal)? {
        let Some(file) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else {
            continue;
        };
        let modified = entry.metadata().await.and_then(|metadata| metadata.modified()).map_err(Error::internal)?;
        let is_old = SystemTime::now().duration_since(modified).is_ok_and(|age| age >= UNCLAIMED);
        if is_old && !kept.contains(&file) {
            unclaimed.push(file);
        }
    }
    Ok(unclaimed)
}
