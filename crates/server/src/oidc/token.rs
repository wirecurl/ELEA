//! The check of an ID token: its signature against the provider's keys, then its claims.

use jsonwebtoken::jwk::{Jwk, JwkSet, KeyAlgorithm, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;

/// Signatures with the provider's public keys only: `none` and HMAC with the client secret are refused.
const ALGORITHMS: [Algorithm; 9] = [
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];
/// How far the clocks of the server and the provider may differ, in seconds.
pub const LEEWAY: u64 = 60;
/// OIDC Core 1.0, section 2: a subject is at most 255 ASCII characters.
const SUBJECT_MAX_LENGTH: usize = 255;

/// What the token must say.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
    /// When the flow started, in Unix seconds; a token issued before it belongs to another flow.
    pub started: u64,
    /// The person had to sign in again at the provider during the flow: an `auth_time` it sends must be after
    /// `started`.
    pub reauthenticated: bool,
    /// The current time in Unix seconds.
    pub now: u64,
}

/// Why a token was refused.
#[derive(Debug)]
pub enum Invalid {
    Malformed(jsonwebtoken::errors::Error),
    Algorithm(Algorithm),
    /// No key of the set has the token's key id; refreshing the keys may help.
    UnknownKey,
    /// Signature, issuer, audience, expiry or another claim failed.
    Rejected(jsonwebtoken::errors::Error),
    Nonce,
    IssuedAt,
    AuthorizedParty,
    Subject,
    AuthTime,
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(error) => write!(f, "the ID token is malformed: {error}"),
            Self::Algorithm(algorithm) => write!(f, "the ID token is signed with {algorithm:?}, which is not allowed"),
            Self::UnknownKey => f.write_str("the ID token is signed with a key the provider does not publish"),
            Self::Rejected(error) => write!(f, "the ID token was rejected: {error}"),
            Self::Nonce => f.write_str("the ID token belongs to another sign-in (nonce)"),
            Self::IssuedAt => f.write_str("the ID token was not issued during this sign-in"),
            Self::AuthorizedParty => f.write_str("the ID token was issued to another client (azp)"),
            Self::Subject => f.write_str("the ID token has no valid subject"),
            Self::AuthTime => f.write_str("the provider did not have the person sign in again (auth_time)"),
        }
    }
}

impl std::error::Error for Invalid {}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    #[serde(default)]
    nonce: Option<String>,
    iat: u64,
    aud: serde_json::Value,
    #[serde(default)]
    azp: Option<String>,
    #[serde(default)]
    auth_time: Option<u64>,
}

/// The subject of `token` when it is valid for `expected`.
pub fn verify(token: &str, keys: &JwkSet, expected: &Expected<'_>) -> Result<String, Invalid> {
    let header = jsonwebtoken::decode_header(token).map_err(Invalid::Malformed)?;
    if !ALGORITHMS.contains(&header.alg) {
        return Err(Invalid::Algorithm(header.alg));
    }
    let jwk = key(keys, header.kid.as_deref(), header.alg).ok_or(Invalid::UnknownKey)?;
    let key = DecodingKey::from_jwk(jwk).map_err(Invalid::Malformed)?;
    let mut validation = Validation::new(header.alg);
    validation.set_issuer(&[expected.issuer]);
    validation.set_audience(&[expected.client_id]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.validate_nbf = true;
    validation.leeway = LEEWAY;
    let claims = jsonwebtoken::decode::<Claims>(token, &key, &validation).map_err(Invalid::Rejected)?.claims;

    if claims.nonce.as_deref() != Some(expected.nonce) {
        return Err(Invalid::Nonce);
    }
    if claims.iat > expected.now + LEEWAY || claims.iat + LEEWAY < expected.started {
        return Err(Invalid::IssuedAt);
    }
    // OpenID Connect Core 1.0, 3.1.3.7: with several audiences the authorized party must be present and be us.
    let several = claims.aud.as_array().is_some_and(|audiences| audiences.len() > 1);
    if claims.azp.as_deref().map_or(several, |azp| azp != expected.client_id) {
        return Err(Invalid::AuthorizedParty);
    }
    if claims.sub.is_empty() || claims.sub.len() > SUBJECT_MAX_LENGTH || !claims.sub.is_ascii() {
        return Err(Invalid::Subject);
    }
    // Providers that ignore `max_age` may leave `auth_time` out; then only `prompt=login` asked them to.
    if expected.reauthenticated
        && claims.auth_time.is_some_and(|auth_time| auth_time.saturating_add(LEEWAY) < expected.started)
    {
        return Err(Invalid::AuthTime);
    }
    Ok(claims.sub)
}

/// The key that signed a token: the one with its key id, or without one the only signing key for its algorithm.
fn key<'a>(keys: &'a JwkSet, kid: Option<&str>, algorithm: Algorithm) -> Option<&'a Jwk> {
    let usable = |jwk: &&Jwk| {
        let signs = jwk.common.public_key_use.as_ref().is_none_or(|usage| *usage == PublicKeyUse::Signature);
        let fits = jwk.common.key_algorithm.is_none_or(|alg| alg == KeyAlgorithm::from(algorithm));
        signs && fits
    };
    let mut candidates = keys.keys.iter().filter(usable);
    if let Some(kid) = kid {
        return candidates.find(|jwk| jwk.common.key_id.as_deref() == Some(kid));
    }
    let only = candidates.next();
    if candidates.next().is_some() { None } else { only }
}

#[cfg(test)]
pub(crate) mod tests {
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, Ed25519KeyPair};
    use base64ct::{Base64, Base64UrlUnpadded, Encoding};
    use jsonwebtoken::jwk::{Jwk, JwkSet, PublicKeyUse};
    use jsonwebtoken::{Algorithm, EncodingKey, Header};
    use serde_json::{Value, json};

    use super::{Expected, Invalid, LEEWAY, verify};

    pub(crate) const ISSUER: &str = "https://auth.example.org/application/o/elea/";
    pub(crate) const CLIENT: &str = "elea";
    pub(crate) const NONCE: &str = "the nonce";

    /// A provider's signing key with its key id.
    pub(crate) struct SigningKey {
        pub(crate) kid: String,
        algorithm: Algorithm,
        key: EncodingKey,
        pub(crate) jwk: Jwk,
    }

    impl SigningKey {
        pub(crate) fn es256(kid: &str) -> Self {
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
                .expect("generated key");
            Self::new(kid, Algorithm::ES256, EncodingKey::from_ec_der(pkcs8.as_ref()))
        }

        /// RS256 with the checked-in test key, since the crypto backend cannot generate the PKCS#1 keys
        /// jsonwebtoken reads.
        pub(crate) fn rs256(kid: &str) -> Self {
            let pem = include_str!("test-only-rsa-key.pem");
            let (_, body) = pem.split_once("-----BEGIN RSA PRIVATE KEY-----").expect("PEM");
            let (body, _) = body.split_once("-----END RSA PRIVATE KEY-----").expect("PEM");
            let body: String = body.split_whitespace().collect();
            let der = Base64::decode_vec(&body).expect("base64");
            Self::new(kid, Algorithm::RS256, EncodingKey::from_rsa_der(&der))
        }

        pub(crate) fn ed25519(kid: &str) -> Self {
            // jsonwebtoken reads the public key only out of a PKCS#8 v1 document.
            let pkcs8 = Ed25519KeyPair::generate_pkcs8v1(&SystemRandom::new()).expect("generated key");
            Self::new(kid, Algorithm::EdDSA, EncodingKey::from_ed_der(pkcs8.as_ref()))
        }

        fn new(kid: &str, algorithm: Algorithm, key: EncodingKey) -> Self {
            let mut jwk = Jwk::from_encoding_key(&key, algorithm).expect("public key");
            jwk.common.key_id = Some(kid.to_owned());
            jwk.common.public_key_use = Some(PublicKeyUse::Signature);
            Self { kid: kid.to_owned(), algorithm, key, jwk }
        }

        /// `claims` signed with this key and its key id in the header.
        pub(crate) fn sign(&self, claims: &Value) -> String {
            let mut header = Header::new(self.algorithm);
            header.kid = Some(self.kid.clone());
            jsonwebtoken::encode(&header, claims, &self.key).expect("signed token")
        }
    }

    pub(crate) fn now() -> u64 {
        jsonwebtoken::get_current_timestamp()
    }

    /// The claims a provider issues for `sub` right now.
    pub(crate) fn claims(sub: &str, nonce: &str) -> Value {
        let now = now();
        json!({ "iss": ISSUER, "aud": CLIENT, "sub": sub, "nonce": nonce, "iat": now, "exp": now + 300 })
    }

    fn expected(started: u64) -> Expected<'static> {
        Expected { issuer: ISSUER, client_id: CLIENT, nonce: NONCE, started, reauthenticated: false, now: now() }
    }

    fn set(keys: &[&SigningKey]) -> JwkSet {
        JwkSet { keys: keys.iter().map(|key| key.jwk.clone()).collect() }
    }

    fn with(changes: &[(&str, Value)]) -> Value {
        let mut claims = claims("user-1", NONCE);
        for (name, value) in changes {
            if value.is_null() {
                claims.as_object_mut().expect("object").remove(*name);
            } else {
                claims[*name] = value.clone();
            }
        }
        claims
    }

    #[test]
    fn accepts_a_valid_token_and_returns_its_subject() {
        let key = SigningKey::es256("k1");
        let others = [SigningKey::ed25519("k2"), SigningKey::rs256("k3")];
        let keys = set(&[&key, &others[0], &others[1]]);

        for signer in [&key, &others[0], &others[1]] {
            assert_eq!(verify(&signer.sign(&with(&[])), &keys, &expected(now())).expect("valid"), "user-1");
        }
        let several = with(&[("aud", json!([CLIENT, "other"])), ("azp", json!(CLIENT))]);
        assert_eq!(verify(&key.sign(&several), &keys, &expected(now())).expect("valid"), "user-1");
    }

    #[test]
    fn refuses_a_bad_signature_and_unknown_keys() {
        let key = SigningKey::es256("k1");
        let impostor = SigningKey::es256("k1");
        let keys = set(&[&key]);

        let result = verify(&impostor.sign(&with(&[])), &keys, &expected(now()));
        assert!(matches!(result, Err(Invalid::Rejected(_))), "{result:?}");
        let result = verify(&SigningKey::es256("k9").sign(&with(&[])), &keys, &expected(now()));
        assert!(matches!(result, Err(Invalid::UnknownKey)), "{result:?}");
        let token = key.sign(&with(&[]));
        let (signed, _) = token.rsplit_once('.').expect("three parts");
        let result = verify(&format!("{signed}.AAAA"), &keys, &expected(now()));
        assert!(matches!(result, Err(Invalid::Rejected(_))), "{result:?}");
    }

    #[test]
    fn refuses_an_rs256_token_whose_signature_does_not_match() {
        let key = SigningKey::rs256("k1");
        let keys = set(&[&key]);
        let token = key.sign(&with(&[]));
        let (_, signature) = token.rsplit_once('.').expect("three parts");
        let forged = key.sign(&with(&[("sub", json!("someone-else"))]));
        let (forged, _) = forged.rsplit_once('.').expect("three parts");

        let result = verify(&format!("{forged}.{signature}"), &keys, &expected(now()));
        assert!(matches!(result, Err(Invalid::Rejected(_))), "{result:?}");
        let es256 = SigningKey::es256("k1").sign(&with(&[]));
        let result = verify(&es256, &keys, &expected(now()));
        assert!(result.is_err(), "an ES256 token under the key id of an RS256 key: {result:?}");
    }

    #[test]
    fn refuses_unsigned_and_symmetric_tokens() {
        let keys = set(&[&SigningKey::es256("k1")]);
        let payload = Base64UrlUnpadded::encode_string(with(&[]).to_string().as_bytes());
        let none = format!("{}.{payload}.", Base64UrlUnpadded::encode_string(br#"{"alg":"none"}"#));
        assert!(verify(&none, &keys, &expected(now())).is_err());

        let hmac = jsonwebtoken::encode(
            &Header::new(Algorithm::HS256),
            &with(&[]),
            &EncodingKey::from_secret(b"x").expect("key"),
        )
        .expect("token");
        assert!(matches!(verify(&hmac, &keys, &expected(now())), Err(Invalid::Algorithm(Algorithm::HS256))));
        assert!(matches!(verify("not a token", &keys, &expected(now())), Err(Invalid::Malformed(_))));
    }

    #[test]
    fn refuses_expired_and_not_yet_valid_tokens_beyond_the_leeway() {
        let key = SigningKey::es256("k1");
        let keys = set(&[&key]);
        let now = now();
        let leeway = LEEWAY - 5;
        let started = now - 600;

        let late = with(&[("exp", json!(now - leeway))]);
        assert!(verify(&key.sign(&late), &keys, &expected(started)).is_ok(), "within the leeway");
        for claims in [
            with(&[("exp", json!(now - LEEWAY - 5))]),
            with(&[("exp", Value::Null)]),
            with(&[("nbf", json!(now + LEEWAY + 5))]),
            with(&[("iat", json!(now + LEEWAY + 5))]),
            with(&[("iat", json!(started - LEEWAY - 5))]),
            with(&[("iat", Value::Null)]),
        ] {
            assert!(verify(&key.sign(&claims), &keys, &expected(started)).is_err(), "{claims}");
        }
    }

    #[test]
    fn refuses_other_issuers_audiences_nonces_and_subjects() {
        let key = SigningKey::es256("k1");
        let keys = set(&[&key]);

        for (claims, refused) in [
            (with(&[("iss", json!("https://auth.example.org/application/o/other/"))]), "issuer"),
            (with(&[("iss", Value::Null)]), "missing issuer"),
            (with(&[("aud", json!("someone-else"))]), "audience"),
            (with(&[("aud", Value::Null)]), "missing audience"),
            (with(&[("aud", json!([CLIENT, "other"]))]), "several audiences without azp"),
            (with(&[("azp", json!("other"))]), "authorized party"),
            (with(&[("nonce", json!("another nonce"))]), "nonce"),
            (with(&[("nonce", Value::Null)]), "missing nonce"),
            (with(&[("sub", json!(""))]), "empty subject"),
            (with(&[("sub", json!("x".repeat(256)))]), "long subject"),
            (with(&[("sub", Value::Null)]), "missing subject"),
        ] {
            assert!(verify(&key.sign(&claims), &keys, &expected(now())).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_reauthentication_needs_an_auth_time_after_the_flow_started_when_there_is_one() {
        let key = SigningKey::es256("k1");
        let keys = set(&[&key]);
        let started = now() - 120;
        let again = Expected { reauthenticated: true, ..expected(started) };

        for (claims, accepted) in [
            (with(&[("auth_time", json!(started + 30))]), true),
            (with(&[("auth_time", json!(started - LEEWAY + 5))]), true),
            (with(&[]), true),
            (with(&[("auth_time", json!(started - LEEWAY - 5))]), false),
            (with(&[("auth_time", json!(started - 86_400))]), false),
        ] {
            let result = verify(&key.sign(&claims), &keys, &again);
            assert_eq!(result.is_ok(), accepted, "{claims}: {result:?}");
            if !accepted {
                assert!(matches!(result, Err(Invalid::AuthTime)), "{result:?}");
            }
        }
        let old = with(&[("auth_time", json!(started - 86_400))]);
        assert!(verify(&key.sign(&old), &keys, &expected(started)).is_ok(), "a sign-in takes an earlier login");
    }

    #[test]
    fn without_a_key_id_only_a_single_fitting_key_is_used() {
        let key = SigningKey::es256("k1");
        let mut header = Header::new(Algorithm::ES256);
        header.kid = None;
        let token = jsonwebtoken::encode(&header, &with(&[]), &key.key).expect("token");

        assert!(verify(&token, &set(&[&key, &SigningKey::ed25519("k2")]), &expected(now())).is_ok());
        let result = verify(&token, &set(&[&key, &SigningKey::es256("k3")]), &expected(now()));
        assert!(matches!(result, Err(Invalid::UnknownKey)), "{result:?}");
    }
}
