use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use elea_immich::{ServerFeatures, User};
use elea_protocol::{Me, ServerInfo};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::copies::LastCopies;
use crate::error::{Error, Result};
use crate::model::{Account, ServerKind};

/// Where API keys and device tokens are kept. The library never writes one to a file.
pub trait Secrets: Send + Sync + std::fmt::Debug {
    fn load(&self, account: &str) -> Result<Option<String>>;
    fn save(&self, account: &str, secret: &str) -> Result<()>;
    fn delete(&self, account: &str) -> Result<()>;
}

/// The account settings that are not secret, stored next to the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the account")]
pub(crate) struct AccountFile {
    #[serde(default)]
    pub kind: ServerKind,
    pub server: String,
    pub user_id: String,
    pub user_name: String,
    /// The email address on Immich, the username on Elea.
    #[serde(alias = "email")]
    pub login: String,
    pub read_only: bool,
    #[serde(default)]
    pub avatar_color: String,
    #[serde(default)]
    pub picture: Option<String>,
    /// Whether the user looks after an Elea server.
    #[serde(default)]
    pub is_admin: bool,
    /// Until the server says it does, trashing counts as deleting for good.
    #[serde(default)]
    pub keeps_trash: bool,
    /// What an Elea server draws of an edit, as `ServerInfo::editing` counts it.
    #[serde(default)]
    pub editing: u32,
    /// What a search on an Elea server knows, as `ServerInfo::searching` counts it.
    #[serde(default)]
    pub searching: u32,
    /// What the links to albums on an Elea server can do, as `ServerInfo::linking` counts it.
    #[serde(default)]
    pub linking: u32,
    /// Whether an Elea server makes copies to pass on, as `ServerInfo::copying` counts it.
    #[serde(default)]
    pub copying: u32,
    /// Whether an Elea server looks for the subjects of photos now.
    #[serde(default)]
    pub subjects: bool,
    /// Whether it also looks for the sky.
    #[serde(default)]
    pub sky: bool,
    /// And for the persons.
    #[serde(default)]
    pub persons: bool,
    /// How the user wanted copies last.
    #[serde(default)]
    pub copies: LastCopies,
    /// The install's device on an Elea server, revoked when signing out.
    #[serde(default)]
    pub device_id: Option<Uuid>,
    /// The server signed the device out; the local copy stays until the user signs in again.
    #[serde(default)]
    pub expired: bool,
}

impl AccountFile {
    pub fn immich(server: String, user: User, features: ServerFeatures, read_only: bool) -> Self {
        Self {
            kind: ServerKind::Immich,
            server,
            user_id: user.id,
            user_name: user.name,
            login: user.email,
            read_only,
            avatar_color: user.avatar_color,
            picture: user.picture,
            is_admin: false,
            keeps_trash: features.trash,
            editing: 0,
            searching: 0,
            linking: 0,
            copying: 0,
            subjects: false,
            sky: false,
            persons: false,
            copies: LastCopies::default(),
            device_id: None,
            expired: false,
        }
    }

    pub fn elea(server: String, me: Me, device_id: Uuid) -> Self {
        Self {
            kind: ServerKind::Elea,
            server,
            user_id: me.id.to_string(),
            user_name: me.name,
            login: me.username,
            read_only: false,
            avatar_color: String::new(),
            picture: None,
            is_admin: me.is_admin,
            keeps_trash: true,
            editing: 0,
            searching: 0,
            linking: 0,
            copying: 0,
            subjects: false,
            sky: false,
            persons: false,
            copies: LastCopies::default(),
            device_id: Some(device_id),
            expired: false,
        }
    }

    /// Takes on what changed on an Immich server; false if nothing did.
    pub fn update(&mut self, user: User, features: ServerFeatures) -> bool {
        let before = self.clone();
        self.keeps_trash = features.trash;
        self.user_name = user.name;
        self.login = user.email;
        self.avatar_color = user.avatar_color;
        self.picture = user.picture;
        *self != before
    }

    /// Takes on what changed on an Elea server; false if nothing did.
    pub fn update_elea(&mut self, me: Me, server: &ServerInfo) -> bool {
        let before = self.clone();
        self.user_name = me.name;
        self.login = me.username;
        self.is_admin = me.is_admin;
        self.editing = server.editing;
        self.searching = server.searching;
        self.linking = server.linking;
        self.copying = server.copying;
        self.subjects = server.subjects;
        self.sky = server.sky;
        self.persons = server.persons;
        *self != before
    }

    /// The name the key is stored under in [`Secrets`].
    pub fn secret_name(&self) -> String {
        format!("{}@{}", self.user_id, self.server)
    }

    pub fn account(&self) -> Account {
        Account {
            kind: self.kind,
            server: self.server.clone(),
            user_name: self.user_name.clone(),
            login: self.login.clone(),
            read_only: self.read_only,
            avatar_color: self.avatar_color.clone(),
            picture: self.picture.clone(),
            is_admin: self.is_admin,
            keeps_trash: self.keeps_trash,
            editing: self.editing,
            searching: self.searching,
            linking: self.linking,
            copying: self.copying,
            subjects: self.subjects,
            sky: self.sky,
            persons: self.persons,
            expired: self.expired,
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

/// Secrets in the desktop's Secret Service, such as the GNOME keyring.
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
            keyring.create_item(&format!("Elea sign-in for {account}"), &Self::attributes(account), secret, true).await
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
        assert_eq!(file.account().editing, 0, "nor is it known what the server draws");
        assert!(!file.account().filters_labels(), "nor what it searches by");
        assert!(!file.account().chooses_link_files(), "nor what its links give");
        let account = file.account();
        let finds = [account.finds_subjects(), account.finds_sky(), account.finds_persons()];
        assert_eq!(finds, [false; 3], "nor that it finds anything");
        assert!(!file.account().is_admin, "nor who looks after it");
        assert_eq!(file.kind, ServerKind::Immich, "files from before Elea servers are Immich accounts");
        assert_eq!(file.login, "ada@example.com");
        assert!(!file.expired);
    }

    #[test]
    fn an_elea_account_keeps_its_device_and_expiry() {
        let me = Me {
            id: Uuid::now_v7(),
            username: "ada".to_owned(),
            name: "Ada".to_owned(),
            is_admin: false,
            personal_library_id: Uuid::now_v7(),
        };
        let device = Uuid::now_v7();
        let mut file = AccountFile::elea("https://photos.example/".to_owned(), me.clone(), device);
        file.expired = true;
        let read: AccountFile = serde_json::from_slice(&serde_json::to_vec(&file).expect("json")).expect("parsed");
        assert_eq!(read, file);
        assert_eq!(read.secret_name(), format!("{}@https://photos.example/", me.id));
        let mut server = ServerInfo {
            version: "1".to_owned(),
            needs_setup: false,
            passkeys: true,
            editing: file.editing,
            searching: 0,
            copying: 0,
            linking: 0,
            subjects: false,
            sky: false,
            persons: false,
        };
        assert!(!file.update_elea(me.clone(), &server), "nothing changed");
        assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
        assert_eq!(file.account().user_name, "Ada L.");
        server.searching = 1;
        assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
        assert!(file.account().filters_labels());
        server.linking = 1;
        assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
        assert!(file.account().chooses_link_files());
        let known = [[false; 3], [false; 3], [true, false, false], [true, true, false], [true; 3]];
        for (editing, expected) in (1..).zip(known) {
            server.editing = editing;
            assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
            let account = file.account();
            let draws = [account.draws_perspective(), account.draws_masks(), account.draws_spots()];
            assert_eq!((account.editing, draws), (editing, expected));
        }
        for (editing, versions, eyes) in [(8, false, false), (9, true, false), (10, true, false), (11, true, true)] {
            server.editing = editing;
            assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
            let account = file.account();
            assert_eq!((account.keeps_versions(), account.draws_eyes()), (versions, eyes));
        }
        for (editing, subjects) in [(13, true), (14, false), (14, true)] {
            (server.editing, server.subjects) = (editing, subjects);
            assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
            assert_eq!(file.account().finds_subjects(), editing == 14 && subjects);
        }
        for (editing, sky) in [(14, true), (15, false), (15, true)] {
            (server.editing, server.sky) = (editing, sky);
            assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
            let account = file.account();
            let draws = (account.draws_subjects(), account.draws_sky());
            assert_eq!((draws, account.finds_sky()), ((true, editing == 15), editing == 15 && sky));
        }
        for (editing, persons) in [(15, true), (16, false), (16, true)] {
            (server.editing, server.persons) = (editing, persons);
            assert!(file.update_elea(Me { name: "Ada L.".to_owned(), ..me.clone() }, &server));
            let account = file.account();
            let draws = (account.draws_sky(), account.draws_persons());
            assert_eq!((draws, account.finds_persons()), ((true, editing == 16), editing == 16 && persons));
        }
        let admin = Me { name: "Ada L.".to_owned(), is_admin: true, ..me.clone() };
        // Of the subject, the sky and the persons.
        for (editing, finds, misses) in [
            (13, [false; 3], [false; 3]),
            (14, [false; 3], [true, false, false]),
            (14, [true, false, false], [false; 3]),
            (15, [false; 3], [true, false, false]),
            (15, [true, false, false], [false, true, false]),
            (15, [true, true, false], [false; 3]),
            (16, [false; 3], [true, false, false]),
            (16, [true, true, false], [false, false, true]),
            (16, [true; 3], [false; 3]),
        ] {
            server.editing = editing;
            [server.subjects, server.sky, server.persons] = finds;
            for (who, misses) in [(&me, [false; 3]), (&admin, misses)] {
                file.update_elea(who.clone(), &server);
                let account = file.account();
                let missing = [account.misses_subjects(), account.misses_sky(), account.misses_persons()];
                assert_eq!(missing, misses, "{editing} {finds:?}");
            }
        }
    }
}
