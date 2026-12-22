//! Requests to a provider: its discovery document, its keys and its token endpoint.
//!
//! Every request goes only to addresses [`outgoing`] allowed, over HTTPS or, on the local network, plain HTTP. It
//! follows no redirect, since the client secret may travel along, and reads at most [`MOST_BYTES`] of the answer.

use std::time::Duration;

use reqwest::{StatusCode, redirect};
use serde::de::DeserializeOwned;
use url::{Host, Url};

use crate::outgoing;

const TIMEOUT: Duration = Duration::from_secs(10);
/// Far above any discovery document, key set or token answer.
const MOST_BYTES: usize = 512 * 1024;

/// Why a request to a provider failed.
#[derive(Debug)]
pub enum Failure {
    Refused(outgoing::Refused),
    /// Plain HTTP to an address outside the local network, or a scheme other than HTTP(S).
    Insecure,
    Network(reqwest::Error),
    Status(StatusCode),
    TooLarge,
    Malformed(serde_json::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(refused) => refused.fmt(f),
            Self::Insecure => f.write_str("plain HTTP is only allowed on the local network"),
            Self::Network(error) => write!(f, "the request failed: {error}"),
            Self::Status(status) => write!(f, "the provider answered with {status}"),
            Self::TooLarge => f.write_str("the answer is too large"),
            Self::Malformed(error) => write!(f, "the answer is malformed: {error}"),
        }
    }
}

impl std::error::Error for Failure {}

/// Whether the server may send requests to `url`, as far as its scheme goes.
pub fn secure(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => elea_immich::is_local(url),
        _ => false,
    }
}

pub async fn get_json<T: DeserializeOwned>(url: &Url) -> Result<T, Failure> {
    let client = client(url).await?;
    read_json(client.get(url.clone()).send().await.map_err(Failure::Network)?).await
}

/// Posts `form` URL-encoded, authenticated with HTTP Basic when `basic` names a client id and secret.
pub async fn post_form<T: DeserializeOwned>(
    url: &Url,
    form: &[(&str, &str)],
    basic: Option<(&str, &str)>,
) -> Result<T, Failure> {
    let client = client(url).await?;
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
    let mut request = client
        .post(url.clone())
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .header(reqwest::header::ACCEPT, "application/json")
        .body(body);
    if let Some((id, secret)) = basic {
        // RFC 6749 2.3.1: both are form-encoded before they go into the header.
        let encode = |value: &str| url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>();
        request = request.basic_auth(encode(id), Some(encode(secret)));
    }
    read_json(request.send().await.map_err(Failure::Network)?).await
}

async fn client(url: &Url) -> Result<reqwest::Client, Failure> {
    if !secure(url) {
        return Err(Failure::Insecure);
    }
    let addresses = outgoing::resolve(url).await.map_err(Failure::Refused)?;
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .connect_timeout(TIMEOUT)
        .timeout(TIMEOUT)
        .user_agent(concat!("elea/", env!("CARGO_PKG_VERSION")));
    if let Some(Host::Domain(domain)) = url.host() {
        builder = builder.resolve_to_addrs(domain, &addresses);
    }
    builder.build().map_err(Failure::Network)
}

async fn read_json<T: DeserializeOwned>(mut response: reqwest::Response) -> Result<T, Failure> {
    let status = response.status();
    if !status.is_success() {
        return Err(Failure::Status(status));
    }
    if response
        .content_length()
        .is_some_and(|length| usize::try_from(length).map_or(true, |length| length > MOST_BYTES))
    {
        return Err(Failure::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(Failure::Network)? {
        if body.len() + chunk.len() > MOST_BYTES {
            return Err(Failure::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(Failure::Malformed)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use url::Url;
    use wiremock::matchers::{body_string, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::{Failure, MOST_BYTES, get_json, post_form, secure};

    fn url(text: &str) -> Url {
        Url::parse(text).expect("URL")
    }

    #[test]
    fn plain_http_only_on_the_local_network() {
        assert!(secure(&url("https://auth.example.org/")));
        assert!(secure(&url("http://192.168.1.5:9000/")));
        assert!(secure(&url("http://auth.lan/")));
        assert!(!secure(&url("http://auth.example.org/")));
        assert!(!secure(&url("ftp://192.168.1.5/")));
    }

    #[tokio::test]
    async fn reads_json_and_refuses_what_it_should_not_read() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/ok"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "a": 1 })))
            .mount(&server)
            .await;
        Mock::given(path("/moved"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/ok"))
            .mount(&server)
            .await;
        Mock::given(path("/large"))
            .respond_with(ResponseTemplate::new(200).set_body_string(" ".repeat(MOST_BYTES + 1)))
            .mount(&server)
            .await;
        Mock::given(path("/text"))
            .respond_with(ResponseTemplate::new(200).set_body_string("hello"))
            .mount(&server)
            .await;
        let at = |p: &str| url(&format!("{}{p}", server.uri()));

        assert_eq!(get_json::<Value>(&at("/ok")).await.expect("JSON"), json!({ "a": 1 }));
        assert!(matches!(get_json::<Value>(&at("/moved")).await, Err(Failure::Status(status)) if status == 302));
        assert!(matches!(get_json::<Value>(&at("/large")).await, Err(Failure::TooLarge)));
        assert!(matches!(get_json::<Value>(&at("/text")).await, Err(Failure::Malformed(_))));
        assert!(matches!(get_json::<Value>(&at("/missing")).await, Err(Failure::Status(status)) if status == 404));
        assert!(matches!(get_json::<Value>(&url("http://169.254.169.254/")).await, Err(Failure::Refused(_))));
        assert!(matches!(get_json::<Value>(&url("http://auth.example.org/")).await, Err(Failure::Insecure)));
    }

    #[tokio::test]
    async fn posts_a_form_with_the_client_in_basic_authentication() {
        let server = MockServer::start().await;
        // "elea app" and "s3cret:+" form-encoded, then base64: `elea+app:s3cret%3A%2B`.
        Mock::given(method("POST"))
            .and(path("/token"))
            .and(header("authorization", "Basic ZWxlYSthcHA6czNjcmV0JTNBJTJC"))
            .and(header("content-type", "application/x-www-form-urlencoded"))
            .and(body_string("grant_type=authorization_code&code=a+b%26c"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "id_token": "x" })))
            .mount(&server)
            .await;
        let token = url(&format!("{}/token", server.uri()));

        let answer: Value = post_form(
            &token,
            &[("grant_type", "authorization_code"), ("code", "a b&c")],
            Some(("elea app", "s3cret:+")),
        )
        .await
        .expect("answer");

        assert_eq!(answer, json!({ "id_token": "x" }));
    }
}
