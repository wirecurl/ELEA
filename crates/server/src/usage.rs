//! What the server's files take up on its disks, for the storage page of administration.
//!
//! The derived directory of a large library holds a million files, which take minutes to add up on a slow disk. So a
//! request gets the last result, and one that is old starts the next measurement in the background.

use std::io;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use elea_protocol::StorageUsage;
use time::OffsetDateTime;

use crate::db;
use crate::derived::is_transcode;
use crate::error::Error;
use crate::originals::files::is_foreign;
use crate::snapshots;
use crate::state::AppState;

const FRESH_FOR: Duration = Duration::from_secs(10 * 60);

/// The last measurement and whether one is running.
#[derive(Debug, Default)]
pub struct Usage {
    last: Mutex<Last>,
}

#[derive(Debug, Default)]
struct Last {
    measured: Option<(Instant, StorageUsage)>,
    running: bool,
}

/// What was last measured, `None` before the first measurement is done.
pub fn latest(state: &AppState) -> Option<StorageUsage> {
    let mut last = state.usage().last();
    let fresh = last.measured.as_ref().is_some_and(|(at, _)| at.elapsed() < FRESH_FOR);
    if !fresh && !last.running {
        last.running = true;
        let state = state.clone();
        tokio::spawn(async move {
            let usage = measure(&state).await;
            let mut last = state.usage().last();
            last.running = false;
            match usage {
                Ok(usage) => last.measured = Some((Instant::now(), usage)),
                Err(error) => tracing::error!(%error, "cannot measure what the server's files take up"),
            }
        });
    }
    last.measured.as_ref().map(|(_, usage)| usage.clone())
}

impl Usage {
    fn last(&self) -> MutexGuard<'_, Last> {
        self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn measure(state: &AppState) -> Result<StorageUsage, Error> {
    let originals = state.store().read(|conn| Ok::<_, Error>(db::blob_checks::total_size(conn)?)).await?;
    let (uploads, copies) = beside_originals(state).await;
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let (config, derived) = (state.config(), state.derived());
        let [mut transcodes, mut thumbnails] = [0, 0];
        walk(&derived.assets_dir(), &mut |path, size| {
            *if is_transcode(path) { &mut transcodes } else { &mut thumbnails } += size;
        });
        StorageUsage {
            measured_at: OffsetDateTime::now_utc(),
            originals,
            uploads,
            snapshot_copies: copies,
            database: database(&config.database_path()),
            snapshots: size(&snapshots::dir(&config.data_dir)),
            thumbnails: thumbnails
                + size(&derived.guests_dir())
                + size(&derived.unedited_dir())
                + size(&derived.copies_dir()),
            transcodes: transcodes + size(&derived.trimmed_dir()) + size(&derived.bare_dir()),
            faces: size(&derived.all_faces_dir()),
            map_tiles: size(&derived.map_tiles_dir()),
            models: size(&derived.models_dir()),
        }
    })
    .await
    .map_err(Error::internal)
}

/// What is not in the library yet, and the copies of the snapshots when the originals are in a directory of their own,
/// or what both were before that went out of reach.
async fn beside_originals(state: &AppState) -> (u64, u64) {
    let storage = state.storage().clone();
    let sizes = tokio::task::spawn_blocking(move || {
        let uploads = storage.unfinished_dirs().iter().map(|dir| size(dir)).sum();
        let copies = storage.reach().is_watched().then(|| size(&snapshots::beside(storage.originals_dir())));
        (uploads, copies.unwrap_or(0))
    });
    let sizes = state.storage().reach().using(async { sizes.await.map_err(Error::internal) }).await;
    sizes.unwrap_or_else(|_| {
        let last = state.usage().last();
        last.measured.as_ref().map_or((0, 0), |(_, usage)| (usage.uploads, usage.snapshot_copies))
    })
}

/// The database with its journal.
fn database(path: &Path) -> u64 {
    ["", "-wal", "-shm"]
        .iter()
        .map(|suffix| {
            let mut path = path.as_os_str().to_owned();
            path.push(suffix);
            std::fs::metadata(path).map_or(0, |file| file.len())
        })
        .sum()
}

/// The size of all files below `dir`.
fn size(dir: &Path) -> u64 {
    let mut total = 0;
    walk(dir, &mut |_, size| total += size);
    total
}

/// Calls `each` with every file below `dir` and its size. Files come and go meanwhile, so what cannot be read is left
/// out, as is a directory that does not exist yet.
fn walk(dir: &Path, each: &mut impl FnMut(&Path, u64)) {
    let read = |dir: &Path| -> io::Result<Vec<std::fs::DirEntry>> { std::fs::read_dir(dir)?.collect() };
    for entry in read(dir).unwrap_or_default() {
        if is_foreign(&entry.file_name()) {
            continue;
        }
        let path = entry.path();
        match entry.metadata() {
            Ok(metadata) if metadata.is_dir() => walk(&path, each),
            Ok(metadata) => each(&path, metadata.len()),
            Err(_) => {}
        }
    }
}
