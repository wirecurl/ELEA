//! Secrets kept in the database, such as Immich API keys, sealed with XChaCha20-Poly1305 under the server's key.
//!
//! The key is 32 random bytes in a file of its own (`ELEA_SECRET_KEY_FILE`). It is created with mode 0600 when the
//! first secret is sealed and never created to open one, so a missing file shows up as an error, not as a new key
//! that silently cannot open the old secrets.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;

/// Seals and opens secrets; cheap to clone.
#[derive(Clone)]
pub struct Secrets {
    inner: Arc<Inner>,
}

struct Inner {
    path: PathBuf,
    cipher: Mutex<Option<XChaCha20Poly1305>>,
}

impl fmt::Debug for Secrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Secrets").field("path", &self.inner.path).finish_non_exhaustive()
    }
}

impl Secrets {
    /// Secrets under the key in `path`, which is read when first needed.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { inner: Arc::new(Inner { path, cipher: Mutex::new(None) }) }
    }

    /// Seals `plaintext` as a random nonce followed by the ciphertext. `context` is authenticated with it, so the
    /// result opens only with the same context, such as the id of the row it is stored in.
    pub async fn seal(&self, plaintext: Vec<u8>, context: Vec<u8>) -> Result<Vec<u8>, Error> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let cipher = inner.cipher(true)?;
            let mut nonce = [0; NONCE_LEN];
            getrandom::fill(&mut nonce).map_err(|error| Error::Io(io::Error::other(error)))?;
            let sealed = cipher
                .encrypt(&XNonce::from(nonce), Payload { msg: &plaintext, aad: &context })
                .map_err(|_| Error::Corrupt)?;
            Ok([nonce.as_slice(), &sealed].concat())
        })
        .await
        .map_err(|_| Error::Io(io::Error::other("sealing panicked")))?
    }

    /// Opens what [`Secrets::seal`] made with the same `context`.
    pub async fn open(&self, sealed: Vec<u8>, context: Vec<u8>) -> Result<Vec<u8>, Error> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let cipher = inner.cipher(false)?;
            let (nonce, ciphertext) = sealed.split_at_checked(NONCE_LEN).ok_or(Error::Corrupt)?;
            let nonce = XNonce::try_from(nonce).map_err(|_| Error::Corrupt)?;
            cipher.decrypt(&nonce, Payload { msg: ciphertext, aad: &context }).map_err(|_| Error::Corrupt)
        })
        .await
        .map_err(|_| Error::Io(io::Error::other("opening panicked")))?
    }
}

impl Inner {
    fn cipher(&self, create: bool) -> Result<XChaCha20Poly1305, Error> {
        let mut cipher = self.cipher.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cipher) = cipher.as_ref() {
            return Ok(cipher.clone());
        }
        let key = match read_key(&self.path) {
            Err(Error::Io(error)) if create && error.kind() == io::ErrorKind::NotFound => create_key(&self.path)?,
            Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                return Err(Error::Missing(self.path.clone()));
            }
            key => key?,
        };
        let created = XChaCha20Poly1305::new(&Key::from(key));
        *cipher = Some(created.clone());
        Ok(created)
    }
}

fn read_key(path: &Path) -> Result<[u8; KEY_LEN], Error> {
    let mut file = File::open(path)?;
    // The length is checked first, so a path that names some large file by mistake is not read whole.
    if usize::try_from(file.metadata()?.len()).ok() != Some(KEY_LEN) {
        return Err(Error::InvalidKey(path.to_owned()));
    }
    let mut key = [0; KEY_LEN];
    file.read_exact(&mut key)?;
    Ok(key)
}

/// Writes a new key that only the server's user can read, durably, unless another call was faster.
fn create_key(path: &Path) -> Result<[u8; KEY_LEN], Error> {
    let mut key = [0; KEY_LEN];
    getrandom::fill(&mut key).map_err(|error| Error::Io(io::Error::other(error)))?;
    let mut file = match OpenOptions::new().write(true).create_new(true).mode(0o600).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return read_key(path),
        Err(error) => return Err(error.into()),
    };
    file.write_all(&key)?;
    file.sync_all()?;
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        File::open(parent)?.sync_all()?;
    }
    tracing::info!(path = %path.display(), "created the secret key");
    Ok(key)
}

/// Why a secret could not be sealed or opened.
#[derive(Debug)]
pub enum Error {
    /// There is no key file to open secrets with.
    Missing(PathBuf),
    /// The key file does not hold exactly 32 bytes.
    InvalidKey(PathBuf),
    /// The sealed bytes were changed, belong to another context or were sealed under another key.
    Corrupt,
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(f, "the secret key file {} is missing", path.display()),
            Self::InvalidKey(path) => write!(f, "the secret key file {} does not hold 32 bytes", path.display()),
            Self::Corrupt => f.write_str("a sealed secret cannot be opened with the secret key"),
            Self::Io(error) => write!(f, "cannot read or write the secret key: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::{Error, Secrets};

    fn secrets() -> (tempfile::TempDir, Secrets) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let secrets = Secrets::new(dir.path().join("secret.key"));
        (dir, secrets)
    }

    async fn seal(secrets: &Secrets, plaintext: &str, context: &str) -> Vec<u8> {
        secrets.seal(plaintext.into(), context.into()).await.expect("seal")
    }

    #[tokio::test]
    async fn seals_with_a_new_key_that_only_the_server_can_read() {
        let (dir, secrets) = secrets();

        let sealed = seal(&secrets, "api key", "row 1").await;

        let path = dir.path().join("secret.key");
        assert_eq!(std::fs::metadata(&path).expect("key file").permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(&path).expect("key").len(), 32);
        assert!(!sealed.windows(7).any(|window| window == b"api key"), "the plaintext does not show");
        assert_eq!(secrets.open(sealed, "row 1".into()).await.expect("open"), b"api key");
    }

    #[tokio::test]
    async fn sealing_twice_gives_different_bytes_and_a_reopened_key_opens_both() {
        let (dir, secrets) = secrets();
        let first = seal(&secrets, "same", "row").await;
        let second = seal(&secrets, "same", "row").await;
        assert_ne!(first, second, "every seal has its own nonce");

        let reopened = Secrets::new(dir.path().join("secret.key"));
        assert_eq!(reopened.open(first, "row".into()).await.expect("open"), b"same");
        assert_eq!(reopened.open(second, "row".into()).await.expect("open"), b"same");
    }

    #[tokio::test]
    async fn refuses_another_context_changed_bytes_and_another_key() {
        let (_dir, secrets) = secrets();
        let sealed = seal(&secrets, "api key", "row 1").await;

        assert!(matches!(secrets.open(sealed.clone(), "row 2".into()).await, Err(Error::Corrupt)));
        let mut changed = sealed.clone();
        if let Some(last) = changed.last_mut() {
            *last ^= 1;
        }
        assert!(matches!(secrets.open(changed, "row 1".into()).await, Err(Error::Corrupt)));
        assert!(matches!(secrets.open(sealed[..20].to_vec(), "row 1".into()).await, Err(Error::Corrupt)));
        let (_other_dir, other) = self::secrets();
        seal(&other, "x", "y").await;
        assert!(matches!(other.open(sealed, "row 1".into()).await, Err(Error::Corrupt)));
    }

    #[tokio::test]
    async fn opening_never_creates_a_key() {
        let (dir, secrets) = secrets();

        let result = secrets.open(vec![0; 64], "row".into()).await;

        assert!(matches!(result, Err(Error::Missing(_))));
        assert!(!dir.path().join("secret.key").exists());
    }

    #[tokio::test]
    async fn refuses_a_key_file_of_the_wrong_length_and_keeps_it() {
        let (dir, secrets) = secrets();
        let path = dir.path().join("secret.key");
        std::fs::write(&path, [7; 33]).expect("key file");

        assert!(matches!(secrets.seal(b"x".to_vec(), b"y".to_vec()).await, Err(Error::InvalidKey(_))));
        assert_eq!(std::fs::read(&path).expect("key"), [7; 33]);
    }

    #[tokio::test]
    async fn uses_a_key_file_put_in_place_by_hand() {
        let (dir, secrets) = secrets();
        std::fs::write(dir.path().join("secret.key"), [9; 32]).expect("key file");
        let sealed = seal(&secrets, "api key", "row").await;

        let same_key = Secrets::new(dir.path().join("secret.key"));
        assert_eq!(same_key.open(sealed, "row".into()).await.expect("open"), b"api key");
    }
}
