//! The daily import of what is new in a folder on the server, for the admin who chose it.
//!
//! It is an import like any other, but it starts by itself and only adds: a photo that is in Elea stays as it is, and
//! what was deleted or taken back stays out. Nothing remains of one that found nothing new.

use std::collections::HashMap;

use elea_protocol::LibraryKind;
use uuid::Uuid;

use super::place::Location;
use super::server_folder;
use super::sidecar::is_description;
use crate::db;
use crate::db::folder_import::Files;
use crate::error::Error;
use crate::jobs::{self, Job, Priority};
use crate::schedules::Scheduled;
use crate::state::AppState;

/// A file that changed this recently may still be on its way, in seconds, and waits for the next run.
const SETTLED: i64 = 10 * 60;

/// The files an automatic import passes over.
#[derive(Debug)]
pub struct Passed {
    files: Files,
    now: i64,
}

impl Passed {
    /// `None` for an import that its user started.
    pub async fn of(state: &AppState, import: Uuid) -> Result<Option<Self>, Error> {
        state
            .store()
            .read(move |conn| {
                if !db::imports::is_automatic(conn, import)? {
                    return Ok(None);
                }
                Ok(Some(Self { files: db::folder_import::passed(conn, import)?, now: db::now() }))
            })
            .await
    }

    /// Whether an earlier import dealt with the file as it is.
    fn knows(&self, path: &[u8], size: u64, modified_at: Option<i64>) -> bool {
        self.files.get(path).is_some_and(|&known| known == (size, modified_at))
    }

    /// Whether the file may not be all there yet.
    fn awaits(&self, modified_at: Option<i64>) -> bool {
        modified_at.is_some_and(|at| at.abs_diff(self.now) < SETTLED.unsigned_abs())
    }

    /// Whether a file is passed over that is in none of the folders in [`Described`].
    pub fn has(&self, path: &[u8], size: u64, modified_at: Option<i64>) -> bool {
        self.awaits(modified_at) || self.knows(path, size, modified_at)
    }
}

/// The folders with descriptions by Google, by [`Location::directory`]. What belongs together in them is told by the
/// names of all their files, so they are read as a whole once something in them is new, and wait as a whole.
///
/// [`Location::directory`]: super::place::Location::directory
#[derive(Debug, Default)]
pub struct Described(HashMap<String, Folder>);

#[derive(Debug, Default)]
struct Folder {
    is_described: bool,
    has_news: bool,
    is_arriving: bool,
}

impl Described {
    /// Notes a file; each is before [`Self::passes`] is asked about any.
    pub fn note(&mut self, passed: &Passed, at: Location, path: &[u8], size: u64, modified_at: Option<i64>) {
        let folder = self.0.entry(at.directory).or_default();
        folder.is_described |= is_description(&at.name);
        folder.has_news |= !passed.knows(path, size, modified_at);
        folder.is_arriving |= passed.awaits(modified_at);
    }

    /// Whether the file is passed over, `None` where its folder has no descriptions.
    pub fn passes(&self, passed: &Passed, directory: &str, modified_at: Option<i64>) -> Option<bool> {
        let folder = self.0.get(directory).filter(|folder| folder.is_described)?;
        // It may have begun to arrive since the folder was looked at.
        Some(!folder.has_news || folder.is_arriving || passed.awaits(modified_at))
    }
}

/// Starts the import, or goes on with one that ran into a problem. While its user has another import open it fails, to
/// be tried again.
pub async fn start(state: &AppState) -> Result<(), Error> {
    let target = state
        .store()
        .read(|conn| {
            let is_on = Scheduled::Folder.is_enabled(conn)?;
            Ok::<_, Error>(if is_on { db::folder_import::target(conn)? } else { None })
        })
        .await?;
    // It was turned off while the job waited.
    let Some(target) = target else { return Ok(()) };
    check_folder(state, &target.folder).await?;
    let (id, now) = (Uuid::now_v7(), db::now());
    state
        .store()
        .write(move |tx| {
            let user = db::users::get(tx, target.user)?.filter(|user| !user.disabled);
            if !user.is_some_and(|user| user.is_admin) && !db::settings::import_folder_open(tx)? {
                return Err(Error::conflict("import_folder_not_allowed", "its user may not read the server's folder"));
            }
            check_library(tx, target.user, target.library)?;
            let import = match db::imports::open(tx, target.user)? {
                Some(open) if !db::imports::is_automatic(tx, open)? => {
                    return Err(Error::conflict("import_open", "its user has another import that is not over yet"));
                }
                // It is at work, or its user paused it.
                Some(open) if !db::imports::has_problem(tx, open)? => return Ok(()),
                Some(open) if db::imports::started(tx, open)? => {
                    db::import_entries::retry(tx, open)?;
                    db::imports::resume(tx, open, now)?;
                    open
                }
                open => {
                    if let Some(open) = open {
                        db::imports::delete_unstarted(tx, open)?;
                    }
                    db::imports::create_automatic(tx, target.user, id, &target.folder, target.library, now)?;
                    id
                }
            };
            jobs::enqueue(tx, &Job::Import(jobs::Import { import }), Priority::Backlog)
        })
        .await?;
    state.jobs_queued();
    Ok(())
}

/// Refuses with `import_folder_not_found` unless the server may read the folder.
pub async fn check_folder(state: &AppState, folder: &str) -> Result<(), Error> {
    let (root, folder) = (server_folder(state)?, folder.to_owned());
    if tokio::task::spawn_blocking(move || root.has(folder.as_ref())).await.map_err(Error::internal)? {
        Ok(())
    } else {
        Err(Error::not_found("import_folder_not_found"))
    }
}

/// Refuses the shared library to who is not in it.
pub fn check_library(conn: &rusqlite::Connection, user: Uuid, library: Option<LibraryKind>) -> Result<(), Error> {
    if library == Some(LibraryKind::Shared) {
        db::libraries::shared_of_member(conn, user)?;
    }
    Ok(())
}
