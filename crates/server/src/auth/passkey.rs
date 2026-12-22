//! Passkeys: the relying party the public URL defines and the ceremonies in progress.
//!
//! Ceremonies live in memory, each single-use and bounded in number; a restart drops them, and with them nothing but
//! a sign-in or registration the user starts again.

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
    CreationChallengeResponse, DiscoverableAuthentication, PasskeyAuthentication, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, RequestChallengeResponse, Webauthn, WebauthnBuilder,
};
use webauthn_rs_proto::{
    AttestationConveyancePreference, AuthenticationExtensionsClientOutputs, AuthenticatorAssertionResponseRaw,
    AuthenticatorAttestationResponseRaw, CredentialProtectionPolicy, RegistrationExtensionsClientOutputs,
    UserVerificationPolicy,
};

use super::expiring::Expiring;
use crate::DISPLAY_NAME;
use crate::config::PublicUrl;
use crate::error::Error;

/// How long a challenge can be answered: the authenticator timeout WebAuthn recommends.
pub const CHALLENGE_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// The most passkeys a user can have.
pub const MOST_PER_USER: i64 = 10;
/// Bounds the memory that sign-ins, which anyone can start, and confirmations take; the oldest gives way.
const MOST_ASSERTIONS: usize = 10_000;
/// Registrations need a signed-in user, of whom a server has few.
const MOST_REGISTRATIONS: usize = 1_000;

/// The relying party, when passkeys are on, and the ceremonies in progress.
#[derive(Debug)]
pub struct Passkeys {
    relying_party: Option<Webauthn>,
    registrations: Expiring<Uuid, (Uuid, PasskeyRegistration)>,
    assertions: Expiring<Uuid, Assertion>,
}

/// A ceremony in which a passkey answers a challenge.
#[derive(Debug)]
enum Assertion {
    SignIn(DiscoverableAuthentication),
    /// Confirming the user of a session or device, with one of their passkeys.
    Confirmation {
        credential: Uuid,
        state: PasskeyAuthentication,
    },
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
            assertions: Expiring::new(MOST_ASSERTIONS, CHALLENGE_LIFETIME),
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
        self.assertions.insert(id, Assertion::SignIn(state), now);
        id
    }

    /// The sign-in `id`, once.
    pub fn take_sign_in(&self, id: Uuid, now: Instant) -> Option<DiscoverableAuthentication> {
        match self.assertions.take(id, now)? {
            Assertion::SignIn(state) => Some(state),
            Assertion::Confirmation { .. } => None,
        }
    }

    /// Keeps a confirmation of `credential`, a session or device, and returns the id that finishes it.
    pub fn open_confirmation(&self, credential: Uuid, state: PasskeyAuthentication, now: Instant) -> Uuid {
        let id = Uuid::now_v7();
        self.assertions.insert(id, Assertion::Confirmation { credential, state }, now);
        id
    }

    /// The confirmation `id` of `credential`, once.
    pub fn take_confirmation(&self, id: Uuid, credential: Uuid, now: Instant) -> Option<PasskeyAuthentication> {
        match self.assertions.take(id, now)? {
            Assertion::Confirmation { credential: started_by, state } if started_by == credential => Some(state),
            Assertion::Confirmation { .. } | Assertion::SignIn(_) => None,
        }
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

/// The options of a sign-in or confirmation as the browser takes them.
pub fn request_options(challenge: RequestChallengeResponse) -> PasskeyRequestOptions {
    let options = challenge.public_key;
    PasskeyRequestOptions {
        challenge: Base64UrlUnpadded::encode_string(&options.challenge),
        timeout: options.timeout,
        rp_id: options.rp_id,
        allow_credentials: options
            .allow_credentials
            .into_iter()
            .map(|credential| PasskeyDescriptor {
                kind: PasskeyCredentialType::PublicKey,
                id: Base64UrlUnpadded::encode_string(&credential.id),
            })
            .collect(),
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

/// What the browser sent at sign-in or confirmation, as the relying party checks it.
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
    use super::Passkeys;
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
}
