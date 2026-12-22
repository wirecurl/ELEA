//! Sign-in with an OIDC provider an admin set up: the authorization code flow with PKCE, `state` and
//! `nonce`, and the check of the ID token against the keys the provider publishes.
//!
//! Elea never creates an account from what a provider says and never matches by email: an identity, a provider and
//! the subject it names, signs in only once a user linked it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use base64ct::{Base64UrlUnpadded, Encoding};
use jsonwebtoken::jwk::JwkSet;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

use crate::auth::token::Token;
use crate::config::PublicUrl;
use crate::db::oidc::Provider;
use crate::error::Error;
use crate::outgoing;
use crate::secrets::Secrets;

pub mod flows;
mod http;
mod token;

pub use flows::{Flow, Purpose};

/// The path of the redirect URI.
pub const CALLBACK_PATH: &str = "/api/auth/oidc/callback";
/// What a provider says about itself is read again after this long.
const DISCOVERY_LIFETIME: Duration = Duration::from_secs(60 * 60);
const ISSUER_MAX_LENGTH: usize = 2048;

/// The redirect URI to register at a provider.
pub fn redirect_uri(public_url: &PublicUrl) -> String {
    format!("{}{CALLBACK_PATH}", public_url.origin())
}

/// The issuer URL an admin typed: HTTPS, or plain HTTP on the local network, without credentials, query or fragment.
/// It is kept as typed apart from surrounding spaces, since tokens name their issuer exactly.
pub fn issuer(input: &str) -> Result<String, Error> {
    let issuer = input.trim();
    let invalid = |message: &'static str| Error::bad_request("invalid_oidc_issuer", message);
    if issuer.len() > ISSUER_MAX_LENGTH {
        return Err(invalid("the issuer URL is too long"));
    }
    let url = Url::parse(issuer).map_err(|_| invalid("the issuer is not a URL"))?;
    if !matches!(url.scheme(), "https" | "http") || url.host().is_none() {
        return Err(invalid("the issuer must be an HTTPS URL"));
    }
    if !http::secure(&url) {
        return Err(invalid("plain HTTP is only allowed for providers on the local network"));
    }
    if !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err(invalid("the issuer must not contain credentials, a query or a fragment"));
    }
    Ok(issuer.to_owned())
}

#[derive(Deserialize)]
struct Metadata {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    #[serde(default)]
    response_types_supported: Vec<String>,
    #[serde(default)]
    code_challenge_methods_supported: Option<Vec<String>>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

/// How the client authenticates at the token endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientAuth {
    Basic,
    Post,
}

/// What the server knows about a provider from its discovery document and its keys.
#[derive(Debug, Clone)]
pub struct Known {
    /// The issuer as the provider names it.
    pub issuer: String,
    authorization: Url,
    token: Url,
    jwks: Url,
    client_auth: ClientAuth,
    keys: JwkSet,
    fetched: Instant,
}

/// Reads the discovery document and the keys of the provider at `issuer`, an issuer URL that passed [`issuer`].
pub async fn discover(issuer: &str) -> Result<Known, Error> {
    let unsupported = |message: &'static str| Error::bad_request("oidc_unsupported", message);
    let location = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    let location = Url::parse(&location).map_err(Error::internal)?;
    let metadata: Metadata = http::get_json(&location).await.map_err(|failure| discovery_error(&failure))?;
    // An issuer typed with or without its trailing slash is taken the way the provider names it.
    if metadata.issuer.trim_end_matches('/') != issuer.trim_end_matches('/') {
        return Err(Error::bad_request("oidc_issuer_mismatch", "the provider names another issuer"));
    }
    if !metadata.response_types_supported.is_empty() && !metadata.response_types_supported.iter().any(|t| t == "code") {
        return Err(unsupported("the provider does not offer the authorization code flow"));
    }
    if metadata.code_challenge_methods_supported.as_ref().is_some_and(|methods| !methods.iter().any(|m| m == "S256")) {
        return Err(unsupported("the provider does not offer PKCE with S256"));
    }
    let client_auth = match metadata.token_endpoint_auth_methods_supported.as_deref() {
        None => ClientAuth::Basic,
        Some(methods) if methods.iter().any(|m| m == "client_secret_basic") => ClientAuth::Basic,
        Some(methods) if methods.iter().any(|m| m == "client_secret_post") => ClientAuth::Post,
        Some(_) => return Err(unsupported("the provider accepts no client secret at its token endpoint")),
    };
    let endpoint = |url: &str| {
        Url::parse(url).ok().filter(http::secure).ok_or_else(|| {
            unsupported("an endpoint of the provider is not an HTTPS URL, or plain HTTP outside the local network")
        })
    };
    let (authorization, token, jwks) = (
        endpoint(&metadata.authorization_endpoint)?,
        endpoint(&metadata.token_endpoint)?,
        endpoint(&metadata.jwks_uri)?,
    );
    let keys = http::get_json(&jwks).await.map_err(|failure| discovery_error(&failure))?;
    Ok(Known { issuer: metadata.issuer, authorization, token, jwks, client_auth, keys, fetched: Instant::now() })
}

fn discovery_error(failure: &http::Failure) -> Error {
    match failure {
        http::Failure::Refused(outgoing::Refused::Blocked(_)) => {
            Error::bad_request("oidc_issuer_blocked", failure.to_string())
        }
        http::Failure::Insecure | http::Failure::Malformed(_) => {
            Error::bad_request("oidc_unsupported", failure.to_string())
        }
        http::Failure::Refused(outgoing::Refused::Unresolved(_))
        | http::Failure::Network(_)
        | http::Failure::Status(_)
        | http::Failure::TooLarge => Error::client(StatusCode::BAD_GATEWAY, "oidc_unreachable", failure.to_string()),
    }
}

/// The flows waiting for a provider's answer and what is known about each provider.
#[derive(Debug, Default)]
pub struct Oidc {
    flows: flows::Flows,
    known: Mutex<HashMap<Uuid, Arc<Known>>>,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
}

impl Oidc {
    pub fn flows(&self) -> &flows::Flows {
        &self.flows
    }

    /// Forgets what is known about `provider`, after an admin changed or deleted it.
    pub fn forget(&self, provider: Uuid) {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).remove(&provider);
    }

    /// Remembers what discovery found, after an admin saved the provider.
    pub fn remember(&self, provider: Uuid, known: Known) {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(provider, Arc::new(known));
    }

    async fn known(&self, provider: &Provider) -> Result<Arc<Known>, Error> {
        let cached = self.known.lock().unwrap_or_else(PoisonError::into_inner).get(&provider.id).cloned();
        if let Some(known) = cached.filter(|known| known.fetched.elapsed() < DISCOVERY_LIFETIME) {
            return Ok(known);
        }
        let known = discover(&provider.issuer).await?;
        if known.issuer != provider.issuer {
            return Err(Error::bad_request("oidc_issuer_mismatch", "the provider names another issuer"));
        }
        let known = Arc::new(known);
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(provider.id, Arc::clone(&known));
        Ok(known)
    }

    /// Reads the provider's keys again, as when a token names a key the server has not seen yet.
    async fn refresh_keys(&self, provider: Uuid, known: &Known) -> Result<Arc<Known>, Error> {
        let keys = http::get_json(&known.jwks).await.map_err(|failure| discovery_error(&failure))?;
        let fresh = Arc::new(Known { keys, ..known.clone() });
        self.known.lock().unwrap_or_else(PoisonError::into_inner).insert(provider, Arc::clone(&fresh));
        Ok(fresh)
    }

    /// Starts a flow at `provider` for `purpose`. Returns the provider's page to open and the `state` naming the flow.
    pub async fn start(
        &self,
        provider: &Provider,
        public_url: &PublicUrl,
        purpose: Purpose,
    ) -> Result<(Url, Token), Error> {
        let known = self.known(provider).await?;
        let state = Token::generate().map_err(Error::internal)?;
        let nonce = Token::generate().map_err(Error::internal)?;
        let verifier = Token::generate().map_err(Error::internal)?;
        let challenge = Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_str().as_bytes()));
        let mut url = known.authorization.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &provider.client_id)
            .append_pair("redirect_uri", &redirect_uri(public_url))
            .append_pair("scope", "openid")
            .append_pair("state", state.as_str())
            .append_pair("nonce", nonce.as_str())
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        if purpose.reauthenticates() {
            url.query_pairs_mut().append_pair("prompt", "login").append_pair("max_age", "0");
        }
        let flow = Flow {
            provider: provider.id,
            nonce: nonce.as_str().to_owned(),
            verifier: verifier.as_str().to_owned(),
            purpose,
            started: Instant::now(),
        };
        self.flows.insert(state.as_str().to_owned(), flow);
        Ok((url, state))
    }

    /// Redeems `code` at the provider and returns the subject of the identity its ID token names.
    pub async fn finish(
        &self,
        provider: &Provider,
        secrets: &Secrets,
        public_url: &PublicUrl,
        flow: &Flow,
        code: &str,
    ) -> Result<String, Error> {
        let known = self.known(provider).await?;
        let secret = secrets
            .open(provider.client_secret.clone(), provider.id.as_bytes().to_vec())
            .await
            .map_err(Error::internal)?;
        let secret = String::from_utf8(secret).map_err(Error::internal)?;
        let redirect_uri = redirect_uri(public_url);
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", flow.verifier.as_str()),
        ];
        let basic = match known.client_auth {
            ClientAuth::Basic => Some((provider.client_id.as_str(), secret.as_str())),
            ClientAuth::Post => {
                form.extend([("client_id", provider.client_id.as_str()), ("client_secret", secret.as_str())]);
                None
            }
        };
        let tokens: Tokens = http::post_form(&known.token, &form, basic)
            .await
            .map_err(|failure| Error::client(StatusCode::BAD_GATEWAY, "oidc_failed", failure.to_string()))?;

        let now = jsonwebtoken::get_current_timestamp();
        let expected = token::Expected {
            issuer: &provider.issuer,
            client_id: &provider.client_id,
            nonce: &flow.nonce,
            started: now.saturating_sub(flow.started.elapsed().as_secs()),
            reauthenticated: flow.purpose.reauthenticates(),
            now,
        };
        let verified = match token::verify(&tokens.id_token, &known.keys, &expected) {
            Err(token::Invalid::UnknownKey) => {
                let fresh = self.refresh_keys(provider.id, &known).await?;
                token::verify(&tokens.id_token, &fresh.keys, &expected)
            }
            verified => verified,
        };
        verified.map_err(|invalid| Error::client(StatusCode::UNAUTHORIZED, "oidc_failed", invalid.to_string()))
    }
}

#[cfg(test)]
pub(crate) mod testing;

#[cfg(test)]
mod tests {
    use super::{issuer, redirect_uri};
    use crate::config::PublicUrl;

    #[test]
    fn an_issuer_is_an_https_url_or_plain_http_on_the_local_network() {
        for valid in [
            "https://auth.example.org/application/o/elea/",
            " https://id.example.org ",
            "http://192.168.1.5:9000/realms/home",
            "http://authelia.lan",
        ] {
            assert_eq!(issuer(valid).ok().as_deref(), Some(valid.trim()), "{valid}");
        }
        for invalid in [
            "",
            "auth.example.org",
            "http://auth.example.org/",
            "ftp://192.168.1.5/",
            "https://user:pass@auth.example.org/",
            "https://auth.example.org/?tenant=1",
            "https://auth.example.org/#x",
            &format!("https://auth.example.org/{}", "a".repeat(2048)),
        ] {
            assert!(issuer(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn the_redirect_uri_is_the_callback_under_the_public_url() {
        let public_url = PublicUrl::parse("https://photos.example.org/").expect("URL");

        assert_eq!(redirect_uri(&public_url), "https://photos.example.org/api/auth/oidc/callback");
    }
}
