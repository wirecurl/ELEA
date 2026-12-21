//! Password hashing with Argon2id.

use std::sync::Arc;

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{self, PasswordHasher, PasswordVerifier};
use argon2::{Algorithm, Argon2, Params, Version};
use tokio::sync::Semaphore;

use crate::error::Error;

/// Hashes and verifies passwords on the blocking pool.
#[derive(Clone)]
pub struct Passwords {
    inner: Arc<Inner>,
}

struct Inner {
    argon2: Argon2<'static>,
    // Each hash holds its memory cost (19 MiB) until it finishes; this bounds the total on a 4 GB machine.
    permits: Semaphore,
    /// Verified against when the account does not exist, so the answer takes as long as for a real one.
    dummy_hash: String,
}

impl std::fmt::Debug for Passwords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Passwords").finish_non_exhaustive()
    }
}

impl Passwords {
    /// Argon2id with OWASP's recommended parameters: 19 MiB, two passes, one lane.
    pub fn recommended() -> Result<Self, password_hash::Error> {
        Self::new(Params::DEFAULT)
    }

    /// Argon2id with the given parameters; tests use the cheapest ones. Blocks for one hash.
    pub fn new(params: Params) -> Result<Self, password_hash::Error> {
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let dummy_hash = argon2.hash_password(b"elea dummy password")?;
        let permits = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Ok(Self {
            inner: Arc::new(Inner { argon2, permits: Semaphore::new(permits), dummy_hash: dummy_hash.to_string() }),
        })
    }

    /// The PHC string of `password` with a fresh salt.
    pub async fn hash(&self, password: String) -> Result<String, Error> {
        self.run(move |inner| inner.argon2.hash_password(password.as_bytes()).map(|hash| hash.to_string()))
            .await?
            .map_err(|error| Error::internal(format!("hashing a password failed: {error}")))
    }

    /// Whether `password` matches `hash`. Without a hash it checks against a dummy and answers `false`, taking the
    /// same time, so callers cannot tell unknown accounts apart by timing.
    pub async fn verify(&self, password: String, hash: Option<String>) -> Result<bool, Error> {
        self.run(move |inner| {
            let known = hash.is_some();
            let hash = hash.unwrap_or_else(|| inner.dummy_hash.clone());
            let parsed =
                PasswordHash::new(&hash).map_err(|error| format!("a stored password hash is invalid: {error}"))?;
            Ok::<_, String>(known && inner.argon2.verify_password(password.as_bytes(), &parsed).is_ok())
        })
        .await?
        .map_err(Error::internal)
    }

    async fn run<T: Send + 'static>(&self, f: impl FnOnce(&Inner) -> T + Send + 'static) -> Result<T, Error> {
        let _permit = self.inner.permits.acquire().await.map_err(Error::internal)?;
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || f(&inner)).await.map_err(Error::internal)
    }
}

#[cfg(test)]
pub(crate) fn cheap() -> Passwords {
    match Params::new(Params::MIN_M_COST, Params::MIN_T_COST, Params::MIN_P_COST, None) {
        Ok(params) => Passwords::new(params).expect("hasher"),
        Err(error) => panic!("invalid parameters: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::cheap;

    #[tokio::test]
    async fn verifies_the_right_password_only() {
        let passwords = cheap();

        let hash = passwords.hash("correct horse".to_owned()).await.expect("hash");

        assert!(hash.starts_with("$argon2id$v=19$"));
        assert!(passwords.verify("correct horse".to_owned(), Some(hash.clone())).await.expect("verify"));
        assert!(!passwords.verify("wrong horse".to_owned(), Some(hash.clone())).await.expect("verify"));
        assert_ne!(passwords.hash("correct horse".to_owned()).await.expect("hash"), hash, "a fresh salt each time");
    }

    #[tokio::test]
    async fn without_a_hash_nothing_matches() {
        let passwords = cheap();

        assert!(!passwords.verify("elea dummy password".to_owned(), None).await.expect("verify"));
    }

    #[tokio::test]
    async fn a_corrupt_stored_hash_is_an_internal_error() {
        let passwords = cheap();

        assert!(passwords.verify("password".to_owned(), Some("not a hash".to_owned())).await.is_err());
    }

    #[test]
    fn recommended_parameters_follow_owasp() {
        let params = argon2::Params::DEFAULT;

        assert_eq!((params.m_cost(), params.t_cost(), params.p_cost()), (19 * 1024, 2, 1));
    }
}
