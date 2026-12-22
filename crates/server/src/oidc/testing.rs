//! A provider for tests: a wiremock server that publishes its discovery document and keys and answers at its token
//! endpoint with the ID token a test chose.

use std::sync::{Arc, Mutex, PoisonError};

use jsonwebtoken::jwk::JwkSet;
use serde_json::{Value, json};
use url::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub(crate) use super::token::tests::{SigningKey, now};

pub(crate) const CLIENT: &str = "elea";
pub(crate) const SECRET: &str = "client secret value";

/// What the token endpoint answers, and the forms it received.
#[derive(Default)]
struct TokenEndpoint {
    answer: Mutex<Option<ResponseTemplate>>,
    received: Mutex<Vec<(Option<String>, String)>>,
}

struct Answers(Arc<TokenEndpoint>);

impl Respond for Answers {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let authorization =
            request.headers.get("authorization").and_then(|value| value.to_str().ok()).map(str::to_owned);
        let body = String::from_utf8_lossy(&request.body).into_owned();
        self.0.received.lock().unwrap_or_else(PoisonError::into_inner).push((authorization, body));
        self.0
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| ResponseTemplate::new(400))
    }
}

struct Keys(Arc<Mutex<JwkSet>>);

impl Respond for Keys {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        ResponseTemplate::new(200).set_body_json(&*self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

pub(crate) struct MockProvider {
    server: MockServer,
    keys: Arc<Mutex<JwkSet>>,
    token: Arc<TokenEndpoint>,
    pub(crate) key: SigningKey,
}

impl MockProvider {
    /// A provider that publishes one ES256 key, `k1`, and authenticates clients with HTTP Basic.
    pub(crate) async fn start() -> Self {
        Self::with_metadata(json!({})).await
    }

    /// A provider whose discovery document has `extra` merged in.
    pub(crate) async fn with_metadata(extra: Value) -> Self {
        let server = MockServer::start().await;
        let issuer = server.uri();
        let mut metadata = json!({
            "issuer": issuer,
            "authorization_endpoint": format!("{issuer}/authorize"),
            "token_endpoint": format!("{issuer}/token"),
            "jwks_uri": format!("{issuer}/jwks"),
            "response_types_supported": ["code"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
        });
        if let (Some(metadata), Some(extra)) = (metadata.as_object_mut(), extra.as_object()) {
            metadata.extend(extra.clone());
        }
        Mock::given(method("GET"))
            .and(path("/.well-known/openid-configuration"))
            .respond_with(ResponseTemplate::new(200).set_body_json(metadata))
            .mount(&server)
            .await;
        let key = SigningKey::es256("k1");
        let keys = Arc::new(Mutex::new(JwkSet { keys: vec![key.jwk.clone()] }));
        Mock::given(method("GET")).and(path("/jwks")).respond_with(Keys(Arc::clone(&keys))).mount(&server).await;
        let token = Arc::new(TokenEndpoint::default());
        Mock::given(method("POST")).and(path("/token")).respond_with(Answers(Arc::clone(&token))).mount(&server).await;
        Self { server, keys, token, key }
    }

    pub(crate) fn issuer(&self) -> String {
        self.server.uri()
    }

    /// Publishes these keys from now on.
    pub(crate) fn publish(&self, keys: &[&SigningKey]) {
        *self.keys.lock().unwrap_or_else(PoisonError::into_inner) =
            JwkSet { keys: keys.iter().map(|key| key.jwk.clone()).collect() };
    }

    /// Answers the next token requests with `id_token`.
    pub(crate) fn issue(&self, id_token: &str) {
        self.answer(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "access",
            "token_type": "Bearer",
            "expires_in": 300,
            "id_token": id_token,
        })));
    }

    pub(crate) fn answer(&self, response: ResponseTemplate) {
        *self.token.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(response);
    }

    /// The claims this provider issues to Elea for `sub` with `nonce`, right now.
    pub(crate) fn claims(&self, sub: &str, nonce: &str) -> Value {
        let now = now();
        json!({ "iss": self.issuer(), "aud": CLIENT, "sub": sub, "nonce": nonce, "iat": now, "exp": now + 300 })
    }

    /// The `Authorization` header and form body of every token request so far.
    pub(crate) fn token_requests(&self) -> Vec<(Option<String>, String)> {
        self.token.received.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// How many times the keys were fetched.
    pub(crate) async fn key_fetches(&self) -> usize {
        let requests = self.server.received_requests().await.unwrap_or_default();
        requests.iter().filter(|request| request.url.path() == "/jwks").count()
    }
}

/// The value of query parameter `name` in `url`.
pub(crate) fn query(url: &str, name: &str) -> String {
    let url = Url::parse(url).expect("URL");
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned()).expect("query parameter")
}
