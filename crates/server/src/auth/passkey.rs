//! Passkeys: the relying party the public URL defines, the ceremonies in progress and the password confirmations
//! that allow registering one.
//!
//! Ceremonies and confirmations live in memory, each single-use or short-lived and bounded in number; a restart drops
//! them, and with them nothing but a sign-in or registration the user starts again.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use base64ct::{Base64UrlUnpadded, Encoding};
use elea_protocol::{
    PasskeyAlgorithm, PasskeyAssertion, PasskeyAttestation, PasskeyAttestationConveyance, PasskeyCreationOptions,
    PasskeyCredentialProtection, PasskeyCredentialType, PasskeyDescriptor, PasskeyExtensions, PasskeyRelyingParty,
    PasskeyRequestOptions, PasskeyRequirement, PasskeySelection, PasskeyUser,
};
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{
    CreationChallengeResponse, DiscoverableAuthentication, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, RequestChallengeResponse, Webauthn, WebauthnBuilder,
};
use webauthn_rs_proto::{
    AttestationConveyancePreference, AuthenticationExtensionsClientOutputs, AuthenticatorAssertionResponseRaw,
    AuthenticatorAttestationResponseRaw, CredentialProtectionPolicy, RegistrationExtensionsClientOutputs,
    UserVerificationPolicy,
};

use crate::DISPLAY_NAME;
use crate::config::PublicUrl;
use crate::error::Error;

/// How long a challenge can be answered: the authenticator timeout WebAuthn recommends.
pub const CHALLENGE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// How long a confirmed password allows starting passkey registrations.
pub const CONFIRMATION_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// The most passkeys a user can have.
pub const MOST_PER_USER: i64 = 10;
/// Bounds the memory that sign-ins, which anyone can start, take; the oldest gives way.
const MOST_SIGN_INS: usize = 10_000;
/// Registrations and confirmations need a signed-in user, of whom a server has few.
const MOST_REGISTRATIONS: usize = 1_000;

/// The relying party, when passkeys are on, and the ceremonies in progress.
#[derive(Debug)]
pub struct Passkeys {
    relying_party: Option<Webauthn>,
    registrations: Expiring<(Uuid, PasskeyRegistration)>,
    sign_ins: Expiring<DiscoverableAuthentication>,
    confirmations: Expiring<()>,
}

impl Passkeys {
    /// Passkeys are on when `public_url` names a host that browsers allow them for.
    pub fn new(public_url: Option<&PublicUrl>) -> Self {
        let relying_party = public_url.and_then(|url| {
            relying_party(url).inspect_err(|reason| tracing::warn!("passkeys are off: ELEA_PUBLIC_URL {reason}")).ok()
        });
        Self {
            relying_party,
            registrations: Expiring::new(MOST_REGISTRATIONS, CHALLENGE_LIFETIME),
            sign_ins: Expiring::new(MOST_SIGN_INS, CHALLENGE_LIFETIME),
            confirmations: Expiring::new(MOST_REGISTRATIONS, CONFIRMATION_LIFETIME),
        }
    }

    pub fn enabled(&self) -> bool {
        self.relying_party.is_some()
    }

    /// The relying party, or `passkeys_disabled` when passkeys are off.
    pub fn relying_party(&self) -> Result<&Webauthn, Error> {
        self.relying_party.as_ref().ok_or_else(|| {
            Error::client(StatusCode::NOT_FOUND, "passkeys_disabled", "passkeys need ELEA_PUBLIC_URL to be set")
        })
    }

    /// Records that the user of `credential`, a session or device, just entered their password.
    pub fn confirm_password(&self, credential: Uuid, now: Instant) {
        self.confirmations.insert(credential, (), now);
    }

    /// Whether the user of `credential` entered their password within [`CONFIRMATION_LIFETIME`].
    pub fn password_confirmed(&self, credential: Uuid, now: Instant) -> bool {
        self.confirmations.contains(credential, now)
    }

    /// Keeps a registration of `user` and returns the id that finishes it.
    pub fn open_registration(&self, user: Uuid, state: PasskeyRegistration, now: Instant) -> Uuid {
        let id = Uuid::now_v7();
        self.registrations.insert(id, (user, state), now);
        id
    }

    /// The registration `id` of `user`, once: it is gone afterwards whether it succeeds or not.
    pub fn take_registration(&self, id: Uuid, user: Uuid, now: Instant) -> Option<PasskeyRegistration> {
        self.registrations.take(id, now).filter(|(owner, _)| *owner == user).map(|(_, state)| state)
    }

    /// Keeps a sign-in and returns the id that finishes it.
    pub fn open_sign_in(&self, state: DiscoverableAuthentication, now: Instant) -> Uuid {
        let id = Uuid::now_v7();
        self.sign_ins.insert(id, state, now);
        id
    }

    /// The sign-in `id`, once.
    pub fn take_sign_in(&self, id: Uuid, now: Instant) -> Option<DiscoverableAuthentication> {
        self.sign_ins.take(id, now)
    }
}

/// The relying party of `public_url`, or why it cannot be one.
fn relying_party(public_url: &PublicUrl) -> Result<Webauthn, &'static str> {
    let origin = Url::parse(public_url.origin()).map_err(|_| "is not a URL")?;
    let host = origin.domain().ok_or("names an IP address, and passkeys need a domain")?;
    // Browsers offer WebAuthn only in secure contexts, which plain HTTP is only on localhost.
    if !public_url.is_secure() && host != "localhost" && !host.ends_with(".localhost") {
        return Err("uses plain HTTP, and passkeys need HTTPS outside localhost");
    }
    WebauthnBuilder::new(host, &origin)
        .and_then(|builder| builder.rp_name(DISPLAY_NAME).build())
        .map_err(|_| "is not a valid relying party")
}

/// Entries that count for a fixed time after they were added, at most `capacity` of them.
#[derive(Debug)]
struct Expiring<V> {
    entries: Mutex<HashMap<Uuid, (Instant, V)>>,
    capacity: usize,
    lifetime: Duration,
}

impl<V> Expiring<V> {
    fn new(capacity: usize, lifetime: Duration) -> Self {
        Self { entries: Mutex::new(HashMap::new()), capacity, lifetime }
    }

    fn live(&self, added: Instant, now: Instant) -> bool {
        now.saturating_duration_since(added) < self.lifetime
    }

    /// Adds or renews an entry. When full, expired entries go first, then the oldest.
    fn insert(&self, key: Uuid, value: V, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        if !entries.contains_key(&key) && entries.len() >= self.capacity {
            entries.retain(|_, (added, _)| self.live(*added, now));
            if entries.len() >= self.capacity {
                let oldest = entries.iter().min_by_key(|(_, (added, _))| *added).map(|(key, _)| *key);
                if let Some(oldest) = oldest {
                    entries.remove(&oldest);
                }
            }
        }
        entries.insert(key, (now, value));
    }

    /// Removes an entry and returns it unless it expired.
    fn take(&self, key: Uuid, now: Instant) -> Option<V> {
        let (added, value) = self.entries.lock().unwrap_or_else(PoisonError::into_inner).remove(&key)?;
        self.live(added, now).then_some(value)
    }

    fn contains(&self, key: Uuid, now: Instant) -> bool {
        let entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        entries.get(&key).is_some_and(|(added, _)| self.live(*added, now))
    }
}

fn requirement(policy: UserVerificationPolicy) -> PasskeyRequirement {
    match policy {
        UserVerificationPolicy::Required => PasskeyRequirement::Required,
        UserVerificationPolicy::Preferred => PasskeyRequirement::Preferred,
        UserVerificationPolicy::Discouraged_DO_NOT_USE => PasskeyRequirement::Discouraged,
    }
}

/// The options of a registration as the browser takes them.
pub fn creation_options(challenge: CreationChallengeResponse) -> PasskeyCreationOptions {
    let options = challenge.public_key;
    let user_verification = options
        .authenticator_selection
        .map_or(PasskeyRequirement::Required, |selection| requirement(selection.user_verification));
    let extensions = options.extensions.unwrap_or_default();
    let protection = extensions.cred_protect;
    PasskeyCreationOptions {
        rp: PasskeyRelyingParty { id: options.rp.id, name: options.rp.name },
        user: PasskeyUser {
            id: Base64UrlUnpadded::encode_string(&options.user.id),
            name: options.user.name,
            display_name: options.user.display_name,
        },
        challenge: Base64UrlUnpadded::encode_string(&options.challenge),
        pub_key_cred_params: options
            .pub_key_cred_params
            .into_iter()
            .map(|param| PasskeyAlgorithm { kind: PasskeyCredentialType::PublicKey, alg: param.alg })
            .collect(),
        timeout: options.timeout,
        exclude_credentials: options
            .exclude_credentials
            .unwrap_or_default()
            .into_iter()
            .map(|credential| PasskeyDescriptor {
                kind: PasskeyCredentialType::PublicKey,
                id: Base64UrlUnpadded::encode_string(&credential.id),
            })
            .collect(),
        // webauthn-rs discourages resident keys for passkeys; signing in without a username needs one, so the
        // server asks for it wherever the authenticator can make it.
        authenticator_selection: PasskeySelection {
            resident_key: PasskeyRequirement::Preferred,
            require_resident_key: false,
            user_verification,
        },
        attestation: match options.attestation.unwrap_or_default() {
            AttestationConveyancePreference::None => PasskeyAttestationConveyance::None,
            AttestationConveyancePreference::Indirect => PasskeyAttestationConveyance::Indirect,
            AttestationConveyancePreference::Direct => PasskeyAttestationConveyance::Direct,
        },
        extensions: PasskeyExtensions {
            cred_props: extensions.cred_props,
            credential_protection_policy: protection.as_ref().map(|protection| {
                match protection.credential_protection_policy {
                    CredentialProtectionPolicy::UserVerificationOptional => {
                        PasskeyCredentialProtection::UserVerificationOptional
                    }
                    CredentialProtectionPolicy::UserVerificationOptionalWithCredentialIDList => {
                        PasskeyCredentialProtection::UserVerificationOptionalWithCredentialIdList
                    }
                    CredentialProtectionPolicy::UserVerificationRequired => {
                        PasskeyCredentialProtection::UserVerificationRequired
                    }
                }
            }),
            enforce_credential_protection_policy: protection
                .and_then(|protection| protection.enforce_credential_protection_policy),
        },
    }
}

/// The options of a sign-in as the browser takes them.
pub fn request_options(challenge: RequestChallengeResponse) -> PasskeyRequestOptions {
    let options = challenge.public_key;
    PasskeyRequestOptions {
        challenge: Base64UrlUnpadded::encode_string(&options.challenge),
        timeout: options.timeout,
        rp_id: options.rp_id,
        user_verification: requirement(options.user_verification),
    }
}

fn decode(value: &str) -> Result<Vec<u8>, Error> {
    Base64UrlUnpadded::decode_vec(value).map_err(|_| Error::invalid_request("a credential field is not base64url"))
}

/// What the browser sent at registration, as the relying party checks it.
pub fn attestation(credential: &PasskeyAttestation) -> Result<RegisterPublicKeyCredential, Error> {
    Ok(RegisterPublicKeyCredential {
        id: credential.id.clone(),
        raw_id: decode(&credential.id)?,
        response: AuthenticatorAttestationResponseRaw {
            attestation_object: decode(&credential.attestation_object)?,
            client_data_json: decode(&credential.client_data_json)?,
            transports: None,
        },
        type_: "public-key".to_owned(),
        extensions: RegistrationExtensionsClientOutputs::default(),
    })
}

/// What the browser sent at sign-in, as the relying party checks it.
pub fn assertion(credential: &PasskeyAssertion) -> Result<PublicKeyCredential, Error> {
    Ok(PublicKeyCredential {
        id: credential.id.clone(),
        raw_id: decode(&credential.id)?,
        response: AuthenticatorAssertionResponseRaw {
            authenticator_data: decode(&credential.authenticator_data)?,
            client_data_json: decode(&credential.client_data_json)?,
            signature: decode(&credential.signature)?,
            user_handle: credential.user_handle.as_deref().map(decode).transpose()?,
        },
        extensions: AuthenticationExtensionsClientOutputs::default(),
        type_: "public-key".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use uuid::Uuid;

    use super::{Expiring, Passkeys};
    use crate::config::PublicUrl;

    fn passkeys(url: &str) -> Passkeys {
        Passkeys::new(Some(&PublicUrl::parse(url).expect("a valid URL")))
    }

    #[test]
    fn passkeys_need_a_domain_behind_https_or_localhost() {
        for url in ["https://photos.example.org", "https://photos.example.org:8443", "http://localhost:5470"] {
            assert!(passkeys(url).enabled(), "{url}");
        }
        assert!(passkeys("http://photos.localhost").enabled());
        for url in ["http://photos.example.org", "https://192.168.1.10", "https://[::1]:8470", "http://127.0.0.1"] {
            assert!(!passkeys(url).enabled(), "{url}");
        }
        assert!(!Passkeys::new(None).enabled());
    }

    #[test]
    fn the_relying_party_is_the_public_host() {
        let passkeys = passkeys("https://Photos.Example.org:8443/");
        let (challenge, _) =
            passkeys.relying_party().expect("on").start_discoverable_authentication().expect("a challenge");

        assert_eq!(challenge.public_key.rp_id, "photos.example.org");
    }

    #[test]
    fn entries_are_taken_once_and_expire() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        expiring.insert(a, "a", now);
        expiring.insert(b, "b", now);

        assert_eq!(expiring.take(a, now + Duration::from_secs(59)), Some("a"));
        assert_eq!(expiring.take(a, now), None, "taken already");
        assert_eq!(expiring.take(b, now + Duration::from_secs(60)), None, "expired");
        assert_eq!(expiring.take(Uuid::now_v7(), now), None);
    }

    #[test]
    fn a_renewed_entry_counts_from_its_renewal() {
        let expiring = Expiring::new(10, Duration::from_secs(60));
        let now = Instant::now();
        let key = Uuid::now_v7();
        expiring.insert(key, (), now);
        expiring.insert(key, (), now + Duration::from_secs(50));

        assert!(expiring.contains(key, now + Duration::from_secs(100)));
        assert!(!expiring.contains(key, now + Duration::from_secs(110)));
    }

    #[test]
    fn when_full_expired_entries_go_first_then_the_oldest() {
        let expiring = Expiring::new(3, Duration::from_secs(60));
        let start = Instant::now();
        let keys: Vec<Uuid> = (0..3).map(|_| Uuid::now_v7()).collect();
        expiring.insert(keys[0], 0, start);
        expiring.insert(keys[1], 1, start + Duration::from_secs(30));
        expiring.insert(keys[2], 2, start + Duration::from_secs(40));

        let later = start + Duration::from_secs(60);
        expiring.insert(Uuid::now_v7(), 3, later);
        assert!(expiring.contains(keys[1], later) && expiring.contains(keys[2], later), "only the expired one went");

        expiring.insert(Uuid::now_v7(), 4, later);
        assert!(!expiring.contains(keys[1], later), "the oldest gave way");
        assert!(expiring.contains(keys[2], later));
        assert_eq!(expiring.entries.lock().expect("lock").len(), 3);
    }
}
