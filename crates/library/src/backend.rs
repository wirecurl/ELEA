//! The server an account is on: Immich through its API key, or Elea through a device token.

use elea_immich::{Access, ApiKey};
use uuid::Uuid;

use crate::account::AccountFile;
use crate::elea;
use crate::error::{Error, Result};
use crate::model::ServerKind;

#[derive(Debug, Clone)]
pub(crate) enum Backend {
    Immich(elea_immich::Client),
    Elea(elea::Client),
}

impl Backend {
    /// The client of the account's server with its stored secret.
    pub fn connect(file: &AccountFile, secret: &str) -> Result<Self> {
        let base = elea_immich::parse_server_address(&file.server)?;
        Ok(match file.kind {
            ServerKind::Immich => {
                let access = if file.read_only { Access::ReadOnly } else { Access::ReadWrite };
                Self::Immich(elea_immich::Client::new(base, ApiKey::new(secret)?, access)?)
            }
            ServerKind::Elea => Self::Elea(elea::Client::new(base, secret)?),
        })
    }
}

/// A file arriving from the server in parts.
#[derive(Debug)]
pub(crate) enum Download {
    Immich(elea_immich::Download),
    Elea(reqwest::Response),
}

impl Download {
    /// The next part, `None` at the end.
    pub async fn chunk(&mut self) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Immich(download) => Ok(download.chunk().await?),
            Self::Elea(response) => {
                let chunk = response.chunk().await.map_err(elea::Error::Network)?;
                Ok(chunk.map(|bytes| bytes.to_vec()))
            }
        }
    }
}

/// An Elea id as the store holds it; anything else cannot name something on an Elea server.
pub(crate) fn elea_id(id: &str) -> Result<Uuid> {
    Uuid::parse_str(id).map_err(|_| Error::UnknownAsset)
}
