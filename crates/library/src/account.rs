use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use elea_immich::{ServerFeatures, User};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Account;

/// Where API keys are kept. The library never writes a key to a file.
pub trait Secrets: Send + Sync + std::fmt::Debug {
    fn load(&self, account: &str) -> Result<Option<String>>;
    fn save(&self, account: &str, secret: &str) -> Result<()>;
    fn delete(&self, account: &str) -> Result<()>;
}

/// The account settings that are not secret, stored next to the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AccountFile {
    pub server: String,
    pub user_id: String,
    pub user_name: String,
    pub email: String,
    pub read_only: bool,
    #[serde(default)]
    pub avatar_color: String,
    #[serde(default)]
    pub picture: Option<String>,
    /// Until the server says it does, trashing counts as deleting for good.
    #[serde(default)]
    pub keeps_trash: bool,
}

impl AccountFile {
    pub fn new(server: String, user: User, features: ServerFeatures, read_only: bool) -> Self {
        Self {
            server,
            user_id: user.id,
            user_name: user.name,
            email: user.email,
            read_only,
            avatar_color: user.avatar_color,
            picture: user.picture,
            keeps_trash: features.trash,
        }
    }

    /// Takes on what changed on the server; false if nothing did.
    pub fn update(&mut self, user: User, features: ServerFeatures) -> bool {
        let before = self.clone();
        self.keeps_trash = features.trash;
        self.user_name = user.name;
        self.email = user.email;
        self.avatar_color = user.avatar_color;
        self.picture = user.picture;
        *self != before
    }

    /// The name the key is stored under in [`Secrets`].
    pub fn secret_name(&self) -> String {
        format!("{}@{}", self.user_id, self.server)
    }

    pub fn account(&self) -> Account {
        Account {
            server: self.server.clone(),
            user_name: self.user_name.clone(),
            email: self.email.clone(),
            read_only: self.read_only,
            avatar_color: self.avatar_color.clone(),
            picture: self.picture.clone(),
            keeps_trash: self.keeps_trash,
        }
    }

    pub fn load(path: &Path) -> Result<Option<Self>> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| Error::Io(io::Error::other(error))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        let temporary: PathBuf = path.with_extension("tmp");
        fs::write(&temporary, bytes)?;
        fs::rename(temporary, path)?;
        Ok(())
    }

    pub fn remove(path: &Path) -> Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

/// Keys in the desktop's Secret Service, such as the GNOME keyring.
#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
pub struct SystemSecrets;

#[cfg(target_os = "linux")]
impl SystemSecrets {
    fn run<T>(future: impl Future<Output = std::result::Result<T, oo7::Error>>) -> Result<T> {
        // Called rarely and never from the library's own runtime, so a short-lived one is enough.
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        runtime.block_on(future).map_err(|error| Error::Keyring(error.to_string()))
    }

    fn attributes(account: &str) -> [(&'static str, &str); 2] {
        [("application", "elea"), ("account", account)]
    }
}

#[cfg(target_os = "linux")]
impl Secrets for SystemSecrets {
    fn load(&self, account: &str) -> Result<Option<String>> {
        Self::run(async {
            let keyring = oo7::Keyring::new().await?;
            keyring.unlock().await?;
            let items = keyring.search_items(&Self::attributes(account)).await?;
            match items.first() {
                Some(item) => {
                    let secret = item.secret().await?;
                    Ok(Some(String::from_utf8_lossy(secret.as_bytes()).into_owned()))
                }
                None => Ok(None),
            }
        })
    }

    fn save(&self, account: &str, secret: &str) -> Result<()> {
        Self::run(async {
            let keyring = oo7::Keyring::new().await?;
            keyring.unlock().await?;
            keyring.create_item("Immich API key", &Self::attributes(account), secret, true).await
        })
    }

    fn delete(&self, account: &str) -> Result<()> {
        Self::run(async {
            let keyring = oo7::Keyring::new().await?;
            keyring.delete(&Self::attributes(account)).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_from_before_the_trash_was_known_assumes_none() {
        let file: AccountFile = serde_json::from_str(
            r#"{ "server": "https://photos.example/api/", "user_id": "u", "user_name": "Ada",
                 "email": "ada@example.com", "read_only": false }"#,
        )
        .expect("account file");
        assert!(!file.keeps_trash);
        assert!(!file.account().keeps_trash);
    }
}
