//! The Elea server: the HTTP API under `/api`.

mod accounts;
mod api;
mod auth;
mod config;
mod db;
mod derived;
mod downloads;
mod duplicates;
mod error;
mod export;
mod extract;
mod geocoding;
mod immich;
mod ingest;
mod jobs;
mod lock;
mod ml;
mod nightly;
mod oidc;
mod outgoing;
mod proxies;
mod restore;
mod scrub;
mod search;
mod secrets;
mod snapshots;
mod state;
mod storage;
mod store;
#[cfg(test)]
mod testing;
mod tiles;
mod uploads;
mod validate;

pub use accounts::invite_admin;
pub use api::{openapi, router};
pub use auth::password::Passwords;
pub use config::{Config, PublicUrl};
pub use derived::Derived;
pub use export::{ExportError, Library, Summary, export};
pub use ingest::{ClientFacts, ImmichKey, Ingested, Outcome, Uploader, ingest};
pub use jobs::{Priority, run as run_jobs};
pub use lock::{DataLock, LockError, lock as lock_data_dir};
pub use ml::{FilesFailure as ModelFailure, Worker};
pub use nightly::run as run_nightly;
pub use restore::{Damaged, Progress, RestoreError, Restored, SealedKey, check_secret_key, restore, verify};
pub use search::{SIGLIP2, Search, import as import_models};
pub use state::AppState;
pub use storage::{InvalidSha256, Placed, Problem, Sha256, StageError, StagedFile, Storage};
pub use store::Store;

/// The product's display name, kept in one place so a rename touches one line.
pub const DISPLAY_NAME: &str = "Elea";
