use std::time::Instant;

use axum::http::{Method, StatusCode, header};
use base64ct::{Base64UrlUnpadded, Encoding};
use elea_protocol::DevicePlatform;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::auth::app_sign_in::{CODE_LIFETIME, Challenge, Grant};
use crate::config::PublicUrl;
use crate::oidc::testing::query;
use crate::proxies::TrustedProxies;
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, request};

const VERIFIER: &str = "a-code-verifier-of-the-desktop-app-0123456789";
const REDIRECT: &str = "http://127.0.0.1:49152/callback";
const STATE: &str = "the-apps-state";

fn challenge() -> String {
    Base64UrlUnpadded::encode_string(&Sha256::digest(VERIFIER))
}

fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!((response.status, response.error()), (status, code.to_owned()), "{:?}", response.body);
}

async fn start_with(app: &TestApp, body: &Value) -> TestResponse {
    app.send(request(Method::POST, "/api/auth/app-sign-ins").json(body)).await
}

/// Starts a sign-in as the desktop app does and returns the `request` of the page's URL.
async fn start(app: &TestApp) -> String {
    let response = start_with(
        app,
        &json!({
            "redirectUri": REDIRECT,
            "state": STATE,
            "codeChallenge": challenge(),
            "deviceName": " Anna's laptop ",
            "platform": "linux",
        }),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let url = response.json()["url"].as_str().expect("a URL").to_owned();
    url.strip_prefix("app-sign-in?request=").expect("the page, relative to the server").to_owned()
}

async fn show(app: &TestApp, session: &Session, id: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/auth/app-sign-ins/{id}")).session(session).empty()).await
}

async fn approve(app: &TestApp, session: &Session, id: &str) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/auth/app-sign-ins/{id}/approval")).session(session).empty()).await
}

async fn cancel(app: &TestApp, session: &Session, id: &str) -> TestResponse {
    app.send(request(Method::DELETE, &format!("/api/auth/app-sign-ins/{id}")).session(session).empty()).await
}

async fn confirm(app: &TestApp, session: &Session) {
    let response = app
        .send(request(Method::POST, "/api/me/confirmation").session(session).json(&json!({ "password": PASSWORD })))
        .await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{:?}", response.body);
}

async fn exchange(app: &TestApp, code: &str, verifier: &str) -> TestResponse {
    app.send(request(Method::POST, "/api/auth/device/code").json(&json!({ "code": code, "codeVerifier": verifier })))
        .await
}

/// Starts, confirms and approves a sign-in of `session`'s user and returns the code the browser brings the app.
async fn approved(app: &TestApp, session: &Session) -> String {
    let id = start(app).await;
    confirm(app, session).await;
    let response = approve(app, session, &id).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let url = response.json()["url"].as_str().expect("a URL").to_owned();
    assert!(url.starts_with(&format!("{REDIRECT}?code=")), "{url}");
    assert_eq!(query(&url, "state"), STATE);
    query(&url, "code")
}

async fn me(app: &TestApp, token: &str) -> TestResponse {
    app.send(request(Method::GET, "/api/me").bearer(token).empty()).await
}

#[tokio::test]
async fn an_app_signs_in_through_the_browser() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let sessions = app.query_i64("SELECT count(*) FROM sessions", []).await;
    let id = start(&app).await;

    let shown = show(&app, &anna, &id).await;
    assert_eq!(shown.status, StatusCode::OK, "{:?}", shown.body);
    assert_eq!(shown.json(), json!({ "deviceName": "Anna's laptop", "platform": "linux" }));
    assert_error(&approve(&app, &anna, &id).await, StatusCode::FORBIDDEN, "confirmation_required");
    confirm(&app, &anna).await;
    let answer = approve(&app, &anna, &id).await.json();
    let url = answer["url"].as_str().expect("a URL");
    assert_eq!(query(url, "state"), STATE);
    assert_error(&show(&app, &anna, &id).await, StatusCode::NOT_FOUND, "app_sign_in_not_found");

    let created = exchange(&app, &query(url, "code"), VERIFIER).await;

    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let token = created.json()["token"].as_str().expect("a token").to_owned();
    let me = me(&app, &token).await;
    assert_eq!((me.status, me.json()["id"].as_str()), (StatusCode::OK, Some(anna.id.as_str())));
    let devices = app.send(request(Method::GET, "/api/devices").bearer(&token).empty()).await.json();
    assert_eq!(devices[0]["id"], created.json()["deviceId"]);
    assert_eq!(devices[0]["name"], "Anna's laptop");
    assert_eq!(devices[0]["platform"], "linux");
    assert_eq!(devices[0]["current"], true);
    assert!(created.set_cookie().is_none(), "an app gets no web session");
    assert_eq!(app.query_i64("SELECT count(*) FROM sessions", []).await, sessions);
}

#[tokio::test]
async fn the_page_is_on_the_public_url_when_there_is_one() {
    let app = TestApp::with(|config| config.public_url = PublicUrl::parse("https://photos.example.org").ok());

    let response = start_with(
        &app,
        &json!({
            "redirectUri": "http://[::1]:8080/",
            "state": STATE,
            "codeChallenge": challenge(),
            "deviceName": "Laptop",
            "platform": "windows",
        }),
    )
    .await;

    let url = response.json()["url"].as_str().expect("a URL").to_owned();
    assert!(url.starts_with("https://photos.example.org/app-sign-in?request="), "{url}");
}

#[tokio::test]
async fn starting_checks_every_field() {
    let app = TestApp::new();
    let valid = json!({
        "redirectUri": REDIRECT,
        "state": STATE,
        "codeChallenge": challenge(),
        "deviceName": "Laptop",
        "platform": "linux",
    });
    let with = |field: &str, value: Value| {
        let mut body = valid.clone();
        body[field] = value;
        body
    };

    for redirect in [
        "http://localhost:49152/callback",
        "https://127.0.0.1:49152/callback",
        "http://127.0.0.1/callback",
        "http://192.168.1.10:49152/callback",
        "http://evil.example:49152/callback",
        "http://127.0.0.1:49152/callback?next=/",
        "elea://sign-in",
        "",
    ] {
        let response = start_with(&app, &with("redirectUri", json!(redirect))).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_redirect_uri");
    }
    for state in ["", "with space", &"x".repeat(257)] {
        assert_error(&start_with(&app, &with("state", json!(state))).await, StatusCode::BAD_REQUEST, "invalid_state");
    }
    for challenge in ["", "plain", &Base64UrlUnpadded::encode_string(&[0; 31])] {
        let response = start_with(&app, &with("codeChallenge", json!(challenge))).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_code_challenge");
    }
    let response = start_with(&app, &with("deviceName", json!("  "))).await;
    assert_error(&response, StatusCode::BAD_REQUEST, "invalid_device_name");
    let response = start_with(&app, &with("platform", json!("symbian"))).await;
    assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");
    let response = start_with(&app, &with("codeChallengeMethod", json!("plain"))).await;
    assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");
}

#[tokio::test]
async fn a_wrong_verifier_spends_the_code() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let code = approved(&app, &anna).await;

    assert_error(&exchange(&app, &code, &VERIFIER.replace('a', "b")).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_error(&exchange(&app, &code, VERIFIER).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_eq!(app.query_i64("SELECT count(*) FROM devices", []).await, 0);
}

#[tokio::test]
async fn a_code_works_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let code = approved(&app, &anna).await;

    assert_eq!(exchange(&app, &code, VERIFIER).await.status, StatusCode::CREATED);
    assert_error(&exchange(&app, &code, VERIFIER).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_eq!(app.query_i64("SELECT count(*) FROM devices", []).await, 1);
}

#[tokio::test]
async fn an_expired_code_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let grant = Grant {
        user: anna.id.parse().expect("an id"),
        challenge: Challenge::parse(&challenge()).expect("a challenge"),
        device_name: "Laptop".to_owned(),
        platform: DevicePlatform::Linux,
    };
    let long_ago = Instant::now().checked_sub(CODE_LIFETIME).expect("an earlier instant");
    let code = app.state().app_sign_ins().grant(grant, long_ago).expect("a code");

    assert_error(&exchange(&app, code.as_str(), VERIFIER).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_error(&exchange(&app, "not a code", VERIFIER).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_eq!(app.query_i64("SELECT count(*) FROM devices", []).await, 0);
}

#[tokio::test]
async fn a_disabled_user_neither_approves_nor_gets_a_device() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let code = approved(&app, &anna).await;
    let id = start(&app).await;

    app.sql("UPDATE users SET disabled_at = unixepoch() WHERE username = 'anna'", []).await;

    assert_error(&exchange(&app, &code, VERIFIER).await, StatusCode::BAD_REQUEST, "invalid_code");
    assert_error(&approve(&app, &anna, &id).await, StatusCode::UNAUTHORIZED, "unauthenticated");
    assert_eq!(app.query_i64("SELECT count(*) FROM devices", []).await, 0);
}

#[tokio::test]
async fn a_device_signed_in_through_the_browser_is_revoked_like_any_other() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let created = exchange(&app, &approved(&app, &anna).await, VERIFIER).await.json();
    let token = created["token"].as_str().expect("a token");
    let id = created["deviceId"].as_str().expect("an id");

    let response = app.send(request(Method::DELETE, &format!("/api/devices/{id}")).session(&anna).empty()).await;

    assert_eq!(response.status, StatusCode::NO_CONTENT);
    assert_error(&me(&app, token).await, StatusCode::UNAUTHORIZED, "unauthenticated");
}

#[tokio::test]
async fn cancelling_tells_the_app_and_ends_the_request() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = start(&app).await;

    let response = cancel(&app, &anna, &id).await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(
        response.json()["url"],
        format!("{REDIRECT}?error=access_denied&state={STATE}"),
        "the app learns it was cancelled"
    );
    confirm(&app, &anna).await;
    assert_error(&approve(&app, &anna, &id).await, StatusCode::NOT_FOUND, "app_sign_in_not_found");
    assert_error(&cancel(&app, &anna, &id).await, StatusCode::NOT_FOUND, "app_sign_in_not_found");
}

#[tokio::test]
async fn only_a_web_session_on_the_servers_own_page_answers() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, device) = app.device("anna").await;
    let id = start(&app).await;
    confirm(&app, &anna).await;
    let uri = format!("/api/auth/app-sign-ins/{id}/approval");

    let response = app.send(request(Method::POST, &uri).bearer(&device).empty()).await;
    assert_error(&response, StatusCode::FORBIDDEN, "session_required");
    let response = app
        .send(
            request(Method::POST, &uri)
                .header(header::COOKIE, &anna.cookie)
                .header(header::ORIGIN, "https://evil.example")
                .header(header::HOST, "localhost")
                .empty(),
        )
        .await;
    assert_error(&response, StatusCode::FORBIDDEN, "origin_not_allowed");
    let response = app.send(request(Method::POST, &uri).empty()).await;
    assert_error(&response, StatusCode::UNAUTHORIZED, "unauthenticated");

    assert_eq!(approve(&app, &anna, &id).await.status, StatusCode::OK, "the request still waits");
}

#[tokio::test]
async fn unknown_requests_and_codes_count_against_the_address() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = start(&app).await;
    for _ in 0..21 {
        let unknown = crate::auth::token::Token::generate().expect("a token");
        show(&app, &anna, unknown.as_str()).await;
    }

    assert_error(&show(&app, &anna, &id).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    let elsewhere = app
        .send(request(Method::GET, &format!("/api/auth/app-sign-ins/{id}")).session(&anna).from([10, 0, 0, 1]).empty())
        .await;
    assert_eq!(elsewhere.status, StatusCode::OK);

    let guesses = |from: [u8; 4]| {
        request(Method::POST, "/api/auth/device/code")
            .from(from)
            .json(&json!({ "code": "not a code", "codeVerifier": VERIFIER }))
    };
    for _ in 0..21 {
        assert_error(&app.send(guesses([10, 0, 0, 2])).await, StatusCode::BAD_REQUEST, "invalid_code");
    }
    assert_error(&app.send(guesses([10, 0, 0, 2])).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
}

#[tokio::test]
async fn behind_a_trusted_proxy_codes_count_against_the_client() {
    let app = TestApp::with(|config| {
        config.trusted_proxies = TrustedProxies::parse("10.0.0.1").expect("a proxy");
    });
    let guesses = |client: &str| {
        request(Method::POST, "/api/auth/device/code")
            .from([10, 0, 0, 1])
            .header("x-forwarded-for", client)
            .json(&json!({ "code": "not a code", "codeVerifier": VERIFIER }))
    };
    for _ in 0..21 {
        assert_error(&app.send(guesses("192.0.2.7")).await, StatusCode::BAD_REQUEST, "invalid_code");
    }

    assert_error(&app.send(guesses("192.0.2.7")).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    assert_error(&app.send(guesses("192.0.2.8")).await, StatusCode::BAD_REQUEST, "invalid_code");
}
