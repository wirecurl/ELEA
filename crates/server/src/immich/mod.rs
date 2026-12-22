//! The import from Immich: the accounts an admin set up as sources, the guard for their addresses and the job that
//! copies what is new or changed.
//!
//! Every client is read-only, so nothing in Immich can change, and connects only to addresses [`guard`] allowed.

use axum::http::StatusCode;
use elea_immich::{Access, ApiKey, Client, User};
use elea_protocol::{ImmichImportState, ImmichSource};
use rusqlite::Connection;
use url::Url;
use uuid::Uuid;

use crate::db;
use crate::db::immich::Source;
use crate::db::jobs::Status;
use crate::error::Error;
use crate::jobs::{self, ImmichImport, Job, Priority};
use crate::secrets::{self, Secrets};

pub mod guard;
pub mod import;

/// A read-only client for the Immich at `base`, connected only to the addresses its host resolves to now.
pub async fn connect(base: Url, key: ApiKey) -> Result<Client, guard::Refused> {
    let addresses = guard::resolve(&base).await?;
    Client::pinned(base, key, Access::ReadOnly, &addresses)
        .map_err(|error| guard::Refused::Unresolved(std::io::Error::other(error)))
}

/// The address an admin typed, normalised.
pub fn address(input: &str) -> Result<Url, Error> {
    elea_immich::parse_server_address(input)
        .map_err(|error| Error::bad_request("invalid_immich_address", error.to_string()))
}

pub fn api_key(input: &str) -> Result<ApiKey, Error> {
    ApiKey::new(input).map_err(|_| Error::bad_request("invalid_immich_key", "the API key is empty or malformed"))
}

/// The API key a source stored.
pub async fn stored_key(secrets: &Secrets, source: &Source) -> Result<ApiKey, KeyError> {
    let opened = secrets.open(source.api_key.clone(), source.id.as_bytes().to_vec()).await.map_err(KeyError::Sealed)?;
    String::from_utf8(opened).ok().and_then(|key| ApiKey::new(key).ok()).ok_or(KeyError::Malformed)
}

#[derive(Debug)]
pub enum KeyError {
    Sealed(secrets::Error),
    Malformed,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sealed(error) => write!(f, "cannot open the API key: {error}"),
            Self::Malformed => f.write_str("the stored API key is malformed"),
        }
    }
}

impl std::error::Error for KeyError {}

/// Connects to the Immich at `base` with `key` and returns the account the key belongs to.
pub async fn account(base: Url, key: ApiKey) -> Result<User, Error> {
    let client = connect(base, key).await.map_err(|refused| match refused {
        guard::Refused::Blocked(_) => Error::bad_request("immich_address_blocked", refused.to_string()),
        guard::Refused::Unresolved(_) => immich_unreachable(refused.to_string()),
    })?;
    client.version().await.map_err(client_error)?;
    client.current_user().await.map_err(client_error)
}

fn client_error(error: elea_immich::Error) -> Error {
    use elea_immich::Error as E;
    match error {
        E::Unauthorized | E::Forbidden => Error::bad_request("immich_key_rejected", error.to_string()),
        E::UnsupportedVersion { .. } => Error::bad_request("immich_unsupported", error.to_string()),
        E::InvalidAddress(_) => Error::bad_request("invalid_immich_address", error.to_string()),
        E::ReadOnly => Error::internal(error),
        E::Network(_) | E::NotFound | E::Server { .. } | E::Malformed(_) => immich_unreachable(error.to_string()),
    }
}

fn immich_unreachable(message: String) -> Error {
    Error::client(StatusCode::BAD_GATEWAY, "immich_unreachable", message)
}

/// The job that imports the source.
pub fn job(source: Uuid) -> Job {
    Job::ImmichImport(ImmichImport { source })
}

/// Queues a run of the source's import unless one is queued or running already, so a source never runs twice at
/// once. Call [`crate::state::AppState::jobs_queued`] once it is committed.
pub fn request_run(conn: &Connection, source: Uuid) -> Result<(), Error> {
    let job = job(source);
    if !matches!(jobs::status(conn, &job)?, Status::Queued { .. } | Status::Running) {
        jobs::enqueue(conn, &job, Priority::Backlog)?;
    }
    Ok(())
}

/// The source as admins see it, with the state of its import.
pub fn describe(conn: &Connection, source: Uuid) -> Result<Option<ImmichSource>, Error> {
    let Some(mut summary) = db::immich::summary(conn, source)? else {
        return Ok(None);
    };
    summary.import.state = state(conn, source)?;
    Ok(Some(summary))
}

/// Every source as admins see them.
pub fn describe_all(conn: &Connection) -> Result<Vec<ImmichSource>, Error> {
    let mut sources = db::immich::summaries(conn)?;
    for source in &mut sources {
        source.import.state = state(conn, source.id)?;
    }
    Ok(sources)
}

fn state(conn: &Connection, source: Uuid) -> Result<ImmichImportState, Error> {
    Ok(match jobs::status(conn, &job(source))? {
        Status::Queued { .. } => ImmichImportState::Queued,
        Status::Running => ImmichImportState::Running,
        Status::Failed | Status::Absent => ImmichImportState::Idle,
    })
}
