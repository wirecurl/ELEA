//! The Elea server: the HTTP API under `/api`.

use std::path::Path;

mod accounts;
mod alerts;
mod api;
mod auth;
mod captions;
mod codes;
mod config;
mod copies;
mod db;
mod derived;
mod downloads;
mod duplicates;
mod error;
mod export;
mod extract;
mod faces;
mod fitting;
mod folding;
mod geocoding;
mod guest_work;
mod guests;
mod immich;
mod imports;
mod ingest;
mod jobs;
mod lock;
mod ml;
mod oidc;
mod originals;
mod outgoing;
mod presets;
mod proxies;
mod restore;
mod schedules;
mod scrub;
mod search;
mod secrets;
mod snapshots;
mod space;
mod state;
mod storage;
mod store;
mod subjects;
#[cfg(test)]
mod testing;
mod text;
mod tiles;
mod trips;
mod uploads;
mod usage;
mod validate;
mod vectors;

pub use accounts::invite_admin;
pub use alerts::run as run_alerts;
pub use api::{openapi, router};
pub use auth::password::Passwords;
pub use codes::CodeReader;
pub use config::{Config, PublicUrl};
pub use derived::Derived;
pub use export::{ExportError, Library, Summary, Target, export};
pub use faces::{BUFFALO_L, Faces};
pub use ingest::{ClientFacts, ImmichKey, Ingested, Outcome, Uploader, ingest};
pub use jobs::{Priority, run as run_jobs};
pub use lock::{DataLock, LockError, lock as lock_data_dir};
pub use ml::{FilesFailure as ModelFailure, Worker};
pub use originals::check::check as check_storage;
pub use originals::{open as open_originals, read as read_originals};
pub use restore::{
    Damaged, Progress, RestoreError, Restored, SealedKey, check_secret_key,
    remove_leftovers as remove_restore_leftovers, restore, verify,
};
pub use schedules::run as run_schedules;
pub use search::{SIGLIP2, Search};
pub use space::Space;
pub use state::AppState;
pub use storage::{InvalidSha256, Placed, Problem, Sha256, StageError, StagedFile, Storage};
pub use store::Store;
pub use subjects::{BIREFNET_LITE, EOMT_SKYSEG, Subjects};
pub use text::{PP_OCR, TextReader};

/// Puts the files of the models found in `source`, a directory that holds them under their published names, in place
/// for a server without internet: those of smart search, of text recognition, of face recognition, of the selection of
/// subjects, of that of the sky or several. Returns what they are for. Blocks.
///
/// # Errors
/// When `source` holds none of them, or a model is incomplete or not the published one.
pub fn import_models(derived: &Derived, source: &Path) -> Result<Vec<&'static str>, ModelFailure> {
    let mut imported = Vec::new();
    for (purpose, packages) in [
        ("smart search", std::slice::from_ref(&SIGLIP2.package)),
        ("text recognition", std::slice::from_ref(&PP_OCR.package)),
        ("face recognition", std::slice::from_ref(&BUFFALO_L.package)),
        ("the selection of subjects", BIREFNET_LITE.packages),
        ("the selection of the sky", EOMT_SKYSEG.packages),
    ] {
        let mut is_there = false;
        for package in packages {
            is_there |= package.found_in(source)?;
        }
        if is_there {
            // All of them, as one alone is of no use.
            for package in packages {
                package.import(source, &derived.models_dir())?;
            }
            imported.push(purpose);
        }
    }
    if imported.is_empty() { Err(ModelFailure::Nothing) } else { Ok(imported) }
}

/// The product's display name, kept in one place so a rename touches one line.
pub const DISPLAY_NAME: &str = "Elea";
