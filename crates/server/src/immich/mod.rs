//! The import from Immich: the accounts an admin set up as sources and the guard for their addresses.
//!
//! Every client is read-only, so nothing in Immich can change, and connects only to addresses [`guard`] allowed.

use axum::http::StatusCode;
use elea_immich::{Access, ApiKey, Client, User};
use url::Url;

use crate::db::immich::Source;
use crate::error::Error;
use crate::secrets::{self, Secrets};

pub mod guard;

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
