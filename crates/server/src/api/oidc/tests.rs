use std::time::Instant;

use axum::http::{Method, StatusCode, header};
use base64ct::{Base64, Base64UrlUnpadded, Encoding};
use elea_protocol::ConfirmationPurpose;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use wiremock::ResponseTemplate;

use crate::api::admin::oidc_providers::tests::{add, public_app};
use crate::auth::confirmation;
use crate::oidc::testing::{CLIENT, MockProvider, SECRET, SigningKey, now, query};
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, captured, request};

/// A server with an admin, Anna and the mock provider added.
struct Setup {
    app: TestApp,
    anna: Session,
    provider: MockProvider,
    id: String,
}

async fn setup() -> Setup {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await;
    let provider = MockProvider::start().await;
    let id = add(&app, &admin, &provider).await;
    Setup { app, anna, provider, id }
}

/// A started flow: the provider's URL and the `Cookie` header that binds it to the browser.
struct Started {
    url: String,
    cookie: String,
}

impl Started {
    fn state(&self) -> String {
        query(&self.url, "state")
    }

    fn nonce(&self) -> String {
        query(&self.url, "nonce")
    }
}

fn started(response: &TestResponse) -> Started {
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let set_cookie = response
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("elea_oidc="))
        .expect("the flow cookie");
    assert!(
        set_cookie.ends_with("; Path=/api/auth/oidc/callback; HttpOnly; SameSite=Lax; Max-Age=600"),
        "{set_cookie}"
    );
    let cookie = set_cookie.split(';').next().expect("value").to_owned();
    Started { url: response.json()["url"].as_str().expect("url").to_owned(), cookie }
}

async fn start_sign_in(setup: &Setup, body: &Value) -> Started {
    started(&start_sign_in_response(setup, body).await)
}

async fn start_sign_in_response(setup: &Setup, body: &Value) -> TestResponse {
    let uri = format!("/api/auth/oidc/providers/{}/sign-in", setup.id);
    setup.app.send(request(Method::POST, &uri).json(body)).await
}

/// Starts linking after confirming the password of `session`, as linking needs.
async fn start_link(setup: &Setup, session: &Session) -> TestResponse {
    let response = confirm_password(&setup.app, session).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{:?}", response.body);
    start_link_unconfirmed(setup, session).await
}

async fn start_link_unconfirmed(setup: &Setup, session: &Session) -> TestResponse {
    let uri = format!("/api/me/oidc-identities/{}", setup.id);
    setup.app.send(request(Method::POST, &uri).session(session).empty()).await
}

async fn confirm_password(app: &TestApp, session: &Session) -> TestResponse {
    app.send(request(Method::POST, "/api/me/confirmation").session(session).json(&json!({ "password": PASSWORD })))
        .await
}

async fn start_confirmation(app: &TestApp, provider: &str, session: &Session) -> TestResponse {
    start_confirmation_back_to(app, provider, session, &json!({})).await
}

async fn start_confirmation_back_to(app: &TestApp, provider: &str, session: &Session, body: &Value) -> TestResponse {
    let uri = format!("/api/me/oidc-identities/{provider}/confirmation");
    app.send(request(Method::POST, &uri).session(session).json(body)).await
}

/// The browser coming back from the provider with `query`, sending `cookies`.
async fn callback(app: &TestApp, query: &str, cookies: &str) -> TestResponse {
    let request = request(Method::GET, &format!("/api/auth/oidc/callback?{query}"));
    let request = if cookies.is_empty() { request } else { request.header(header::COOKIE, cookies) };
    app.send(request.empty()).await
}

/// Lets the provider answer the flow with a token for `sub` and comes back with a code.
async fn come_back(setup: &Setup, flow: &Started, sub: &str, cookies: &str) -> TestResponse {
    setup.provider.issue(&setup.provider.key.sign(&setup.provider.claims(sub, &flow.nonce())));
    let cookies = if cookies.is_empty() { flow.cookie.clone() } else { format!("{}; {cookies}", flow.cookie) };
    callback(&setup.app, &format!("state={}&code=the-code", flow.state()), &cookies).await
}

fn location(response: &TestResponse) -> &str {
    assert_eq!(response.status, StatusCode::SEE_OTHER, "{:?}", response.body);
    response.headers[header::LOCATION].to_str().expect("location")
}

async fn link(setup: &Setup, session: &Session, sub: &str) {
    let flow = started(&start_link(setup, session).await);
    let response = come_back(setup, &flow, sub, &session.cookie).await;
    assert_eq!(location(&response), "/account?oidc=linked");
}

async fn me(app: &TestApp, cookie: &str) -> TestResponse {
    app.send(request(Method::GET, "/api/me").header(header::COOKIE, cookie).empty()).await
}

#[tokio::test]
async fn links_an_identity_and_signs_in_with_it() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;

    let flow = start_sign_in(&setup, &json!({ "redirect": "/albums?x=1" })).await;
    let response = come_back(&setup, &flow, "anna-at-provider", "").await;

    assert_eq!(location(&response), "/albums?x=1");
    let session = response.session_cookie().expect("a session cookie");
    assert!(response.set_cookie().expect("cookie").contains("; HttpOnly; SameSite=Lax"));
    let cleared = response.headers.get_all(header::SET_COOKIE).iter().any(|value| {
        value.to_str().is_ok_and(|value| {
            value.starts_with("elea_oidc=; Path=/api/auth/oidc/callback") && value.contains("Max-Age=0")
        })
    });
    assert!(cleared, "the flow cookie is cleared");
    let shown = me(&setup.app, &session).await;
    assert_eq!((shown.status, &shown.json()["username"]), (StatusCode::OK, &json!("anna")));

    let methods = setup.app.send(request(Method::GET, "/api/me/sign-in-methods").session(&setup.anna).empty()).await;
    let methods = methods.json();
    assert_eq!(methods["password"], true);
    assert_eq!(methods["identities"][0]["providerId"], setup.id);
    assert_eq!(methods["identities"][0]["providerName"], "Authentik");
}

#[tokio::test]
async fn the_flow_uses_pkce_the_redirect_uri_and_the_client_secret() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let flow = start_sign_in(&setup, &json!({})).await;

    assert!(flow.url.starts_with(&format!("{}/authorize?", setup.provider.issuer())));
    for (name, value) in [
        ("response_type", "code"),
        ("client_id", CLIENT),
        ("redirect_uri", "http://photos.lan/api/auth/oidc/callback"),
        ("scope", "openid"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(query(&flow.url, name), value, "{name}");
    }
    assert_eq!(location(&come_back(&setup, &flow, "anna-at-provider", "").await), "/");

    let (authorization, form) = setup.provider.token_requests().pop().expect("a token request");
    let basic = format!("Basic {}", Base64::encode_string(b"elea:client+secret+value"));
    assert_eq!(authorization, Some(basic), "the form-encoded client id and secret");
    let form: Vec<(String, String)> = url::form_urlencoded::parse(form.as_bytes()).into_owned().collect();
    let field = |name: &str| form.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()).expect(name);
    assert_eq!(field("grant_type"), "authorization_code");
    assert_eq!(field("code"), "the-code");
    assert_eq!(field("redirect_uri"), "http://photos.lan/api/auth/oidc/callback");
    let challenge = Base64UrlUnpadded::encode_string(&Sha256::digest(field("code_verifier").as_bytes()));
    assert_eq!(challenge, query(&flow.url, "code_challenge"));
    assert!(!form.iter().any(|(key, _)| key == "client_secret"), "the secret goes in the header");
}

#[tokio::test]
async fn a_provider_without_basic_authentication_gets_the_secret_in_the_form() {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await;
    let provider =
        MockProvider::with_metadata(json!({ "token_endpoint_auth_methods_supported": ["client_secret_post"] })).await;
    let id = add(&app, &admin, &provider).await;
    let setup = Setup { app, anna, provider, id };

    link(&setup, &setup.anna, "anna-at-provider").await;

    let (authorization, form) = setup.provider.token_requests().pop().expect("a token request");
    assert_eq!(authorization, None);
    assert!(form.contains("client_id=elea") && form.contains("client_secret=client+secret+value"), "{form}");
}

#[tokio::test]
async fn refuses_a_wrong_or_replayed_state() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let flow = start_sign_in(&setup, &json!({})).await;
    let other = start_sign_in(&setup, &json!({})).await;
    setup.provider.issue(&setup.provider.key.sign(&setup.provider.claims("anna-at-provider", &flow.nonce())));
    let expired = "/sign-in?oidcError=oidc_flow_expired";

    for (query, cookie) in [
        (format!("state={}&code=c", flow.state()), String::new()),
        (format!("state={}&code=c", flow.state()), other.cookie.clone()),
        (format!("state={}&code=c", other.state()), flow.cookie.clone()),
        ("code=c".to_owned(), flow.cookie.clone()),
        ("state=&code=c".to_owned(), "elea_oidc=".to_owned()),
        ("state=made-up&code=c".to_owned(), "elea_oidc=made-up".to_owned()),
    ] {
        assert_eq!(location(&callback(&setup.app, &query, &cookie).await), expired, "{query} {cookie}");
    }

    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/");
    let replayed = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&replayed), expired);
    assert!(replayed.set_cookie().is_none(), "no session");
}

type Change = Box<dyn Fn(&mut Value)>;

#[tokio::test]
async fn refuses_tokens_that_do_not_belong_to_the_flow() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let now = now();
    let impostor = SigningKey::es256("k1");
    let failed = "/sign-in?oidcError=oidc_failed";

    let cases: Vec<(&str, Change, bool)> = vec![
        ("wrong nonce", Box::new(|claims| claims["nonce"] = json!("another nonce")), false),
        ("expired", Box::new(move |claims| claims["exp"] = json!(now - 120)), false),
        ("not yet valid", Box::new(move |claims| claims["nbf"] = json!(now + 600)), false),
        ("issued in the future", Box::new(move |claims| claims["iat"] = json!(now + 600)), false),
        ("issued before the flow", Box::new(move |claims| claims["iat"] = json!(now - 3600)), false),
        ("wrong audience", Box::new(|claims| claims["aud"] = json!("someone-else")), false),
        ("wrong issuer", Box::new(|claims| claims["iss"] = json!("https://elsewhere.example.org")), false),
        ("bad signature", Box::new(|_| {}), true),
    ];
    for (case, change, forged) in cases {
        let flow = start_sign_in(&setup, &json!({})).await;
        let mut claims = setup.provider.claims("anna-at-provider", &flow.nonce());
        change(&mut claims);
        let key = if forged { &impostor } else { &setup.provider.key };
        setup.provider.issue(&key.sign(&claims));

        let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;

        assert_eq!(location(&response), failed, "{case}");
        assert!(response.set_cookie().is_none(), "{case}");
    }
}

#[tokio::test]
async fn reads_the_keys_again_for_an_unknown_key_id() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let fetches = setup.provider.key_fetches().await;
    let rotated = SigningKey::es256("k2");
    let flow = start_sign_in(&setup, &json!({})).await;
    setup.provider.issue(&rotated.sign(&setup.provider.claims("anna-at-provider", &flow.nonce())));
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_failed", "still unpublished");
    assert_eq!(setup.provider.key_fetches().await, fetches + 1);

    setup.provider.publish(&[&setup.provider.key, &rotated]);
    let flow = start_sign_in(&setup, &json!({})).await;
    setup.provider.issue(&rotated.sign(&setup.provider.claims("anna-at-provider", &flow.nonce())));
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;

    assert_eq!(location(&response), "/");
    assert!(response.session_cookie().is_some());
}

#[tokio::test]
async fn signs_in_with_an_rs256_token_as_authentik_and_keycloak_issue_by_default() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let rsa = SigningKey::rs256("rsa");
    setup.provider.publish(&[&rsa]);

    let flow = start_sign_in(&setup, &json!({})).await;
    setup.provider.issue(&rsa.sign(&setup.provider.claims("anna-at-provider", &flow.nonce())));
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/");
    assert!(response.session_cookie().is_some());

    let flow = start_sign_in(&setup, &json!({})).await;
    let token = rsa.sign(&setup.provider.claims("anna-at-provider", &flow.nonce()));
    let (signed, _) = token.rsplit_once('.').expect("three parts");
    let other = rsa.sign(&setup.provider.claims("someone-else", "another nonce"));
    let (_, signature) = other.rsplit_once('.').expect("three parts");
    setup.provider.issue(&format!("{signed}.{signature}"));
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_failed", "the signature of another token");
    assert!(response.session_cookie().is_none());
}

#[tokio::test]
async fn an_unlinked_identity_or_a_disabled_user_does_not_sign_in() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;

    let flow = start_sign_in(&setup, &json!({ "redirect": "/albums" })).await;
    let response = come_back(&setup, &flow, "someone-else", "").await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_identity_unknown&redirect=%2Falbums");
    assert!(response.set_cookie().is_none());

    setup.app.sql("UPDATE users SET disabled_at = unixepoch() WHERE username = 'anna'", []).await;
    let flow = start_sign_in(&setup, &json!({})).await;
    let response = come_back(&setup, &flow, "anna-at-provider", "").await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_identity_unknown");
    assert!(response.set_cookie().is_none());
}

#[tokio::test]
async fn reports_what_the_provider_refused_and_answers_it_cannot_use() {
    let setup = setup().await;

    let flow = start_sign_in(&setup, &json!({})).await;
    let response = callback(&setup.app, &format!("state={}&error=access_denied", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_denied");

    let flow = started(&start_link(&setup, &setup.anna).await);
    let cookies = format!("{}; {}", flow.cookie, setup.anna.cookie);
    let response = callback(&setup.app, &format!("state={}&error=access_denied", flow.state()), &cookies).await;
    assert_eq!(location(&response), "/account?oidcError=oidc_denied");

    let flow = start_sign_in(&setup, &json!({})).await;
    let query = format!("state={}&code=c&iss=https%3A%2F%2Felsewhere.example.org", flow.state());
    assert_eq!(location(&callback(&setup.app, &query, &flow.cookie).await), "/sign-in?oidcError=oidc_failed");

    let flow = start_sign_in(&setup, &json!({})).await;
    setup.provider.answer(ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_grant" })));
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    assert_eq!(location(&response), "/sign-in?oidcError=oidc_failed");
}

#[tokio::test]
async fn linking_needs_the_session_that_started_it_and_an_identity_of_no_one_else() {
    let setup = setup().await;
    let ben = setup.app.sign_up("ben", false).await;
    link(&setup, &ben, "ben-at-provider").await;

    let flow = started(&start_link(&setup, &setup.anna).await);
    let response = come_back(&setup, &flow, "anna-at-provider", &ben.cookie).await;
    assert_eq!(location(&response), "/account?oidcError=unauthenticated");

    let flow = started(&start_link(&setup, &setup.anna).await);
    let response = come_back(&setup, &flow, "ben-at-provider", &setup.anna.cookie).await;
    assert_eq!(location(&response), "/account?oidcError=oidc_identity_taken");

    link(&setup, &setup.anna, "anna-at-provider").await;
    let response = start_link(&setup, &setup.anna).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "oidc_already_linked".to_owned()));
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM oidc_identities", []).await, 2);

    let (_, token) = setup.app.device("anna").await;
    let uri = format!("/api/me/oidc-identities/{}", setup.id);
    let response = setup.app.send(request(Method::POST, &uri).bearer(&token).empty()).await;
    assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "session_required".to_owned()));
}

#[tokio::test]
async fn unlinking_the_last_way_to_sign_in_is_refused() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let uri = format!("/api/me/oidc-identities/{}", setup.id);
    let unlink = || setup.app.send(request(Method::DELETE, &uri).session(&setup.anna).empty());
    setup.app.sql("UPDATE users SET password_hash = NULL WHERE username = 'anna'", []).await;

    let response = unlink().await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "last_sign_in_method".to_owned()));

    let set = setup
        .app
        .send(request(Method::POST, "/api/me/password").session(&setup.anna).json(&json!({ "newPassword": PASSWORD })))
        .await;
    assert_eq!(set.status, StatusCode::NO_CONTENT, "{:?}", set.body);
    assert_eq!(unlink().await.status, StatusCode::NO_CONTENT);
    let response = unlink().await;
    assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "oidc_identity_not_found".to_owned()));
    assert_eq!(setup.app.sign_in("anna", PASSWORD).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_identity_at_a_disabled_provider_does_not_count_as_a_way_to_sign_in() {
    let setup = setup().await;
    let second = MockProvider::start().await;
    let admin = setup.app.sign_in("admin", PASSWORD).await.session_cookie().expect("cookie");
    let admin = Session { id: String::new(), cookie: admin };
    let second_id = add(&setup.app, &admin, &second).await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    setup
        .app
        .sql(
            "INSERT INTO oidc_identities (provider_id, subject, user_id, created_at) VALUES (?1, 'x', ?2, 0)",
            [second_id.clone(), setup.anna.id.clone()],
        )
        .await;
    setup.app.sql("UPDATE users SET password_hash = NULL WHERE username = 'anna'", []).await;
    setup.app.sql("UPDATE oidc_providers SET enabled = 0 WHERE id = ?1", [second_id]).await;

    let uri = format!("/api/me/oidc-identities/{}", setup.id);
    let response = setup.app.send(request(Method::DELETE, &uri).session(&setup.anna).empty()).await;

    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "last_sign_in_method".to_owned()));
}

#[tokio::test]
async fn failed_answers_count_against_the_address() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    for _ in 0..21 {
        callback(&setup.app, "state=made-up&code=c", "elea_oidc=made-up").await;
    }

    let flow = start_sign_in(&setup, &json!({})).await;
    let response = come_back(&setup, &flow, "anna-at-provider", "").await;

    assert_eq!(location(&response), "/sign-in?oidcError=too_many_attempts");
}

#[tokio::test]
async fn starting_checks_the_provider_the_redirect_and_the_origin() {
    let setup = setup().await;

    for redirect in ["https://evil.example/", "//evil.example", "/api/me", "/\\evil", "relative"] {
        let response = start_sign_in_response(&setup, &json!({ "redirect": redirect })).await;
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
            "{redirect}"
        );
    }
    let uri = format!("/api/auth/oidc/providers/{}/sign-in", setup.id);
    let response =
        setup.app.send(request(Method::POST, &uri).header("sec-fetch-site", "cross-site").json(&json!({}))).await;
    assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));

    setup.app.sql("UPDATE oidc_providers SET enabled = 0", []).await;
    let response = start_sign_in_response(&setup, &json!({})).await;
    assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "oidc_provider_not_found".to_owned()));
    let listed = setup.app.send(request(Method::GET, "/api/auth/oidc/providers").empty()).await;
    assert_eq!(listed.json(), json!([]));
}

#[tokio::test]
async fn lists_enabled_providers_only_with_a_public_url() {
    let setup = setup().await;
    let listed = setup.app.send(request(Method::GET, "/api/auth/oidc/providers").empty()).await;
    assert_eq!(listed.json(), json!([{ "id": setup.id, "name": "Authentik" }]));

    let app = TestApp::new();
    app.sql(
        "INSERT INTO oidc_providers (id, name, issuer, client_id, client_secret, enabled, created_at, updated_at) \
         VALUES ('p', 'Authentik', 'https://auth.example.org', 'elea', x'00', 1, 0, 0)",
        [],
    )
    .await;
    let listed = app.send(request(Method::GET, "/api/auth/oidc/providers").empty()).await;
    assert_eq!(listed.json(), json!([]));
    let response = app.send(request(Method::POST, "/api/auth/oidc/providers/p/sign-in").json(&json!({}))).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST, "not a provider id");
}

#[tokio::test]
async fn the_client_secret_never_shows_up_in_answers_or_logs() {
    let captured = captured();
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let flow = start_sign_in(&setup, &json!({})).await;
    setup.provider.answer(ResponseTemplate::new(401).set_body_string(format!("bad client {SECRET}")));
    callback(&setup.app, &format!("state={}&code=c", flow.state()), &flow.cookie).await;
    let admin = setup.app.sign_in("admin", PASSWORD).await.session_cookie().expect("cookie");
    let listed = setup
        .app
        .send(
            request(Method::GET, "/api/admin/oidc-providers")
                .session(&Session { id: String::new(), cookie: admin })
                .empty(),
        )
        .await;

    assert!(!String::from_utf8_lossy(&listed.body).contains(SECRET));
    let logged = captured.text();
    assert!(logged.contains("a sign-in with an OIDC provider failed"), "the log was captured: {logged}");
    assert!(!logged.contains(SECRET), "{logged}");
    assert!(!logged.contains(&Base64::encode_string(SECRET.as_bytes())), "{logged}");
}

async fn start_invitation(setup: &Setup, token: &str, username: &str) -> TestResponse {
    let body = json!({ "providerId": setup.id, "username": username, "name": " Carla Müller " });
    setup.app.send(request(Method::POST, &format!("/api/invitations/{token}/oidc")).json(&body)).await
}

#[tokio::test]
async fn accepts_an_invitation_with_an_identity_and_no_password() {
    let setup = setup().await;
    let token = setup.app.invite(true).await;

    let flow = started(&start_invitation(&setup, &token, "Carla").await);
    let response = come_back(&setup, &flow, "carla-at-provider", "").await;

    assert_eq!(location(&response), "/");
    let session = response.session_cookie().expect("a session cookie");
    let shown = me(&setup.app, &session).await.json();
    assert_eq!(
        (&shown["username"], &shown["name"], &shown["isAdmin"]),
        (&json!("carla"), &json!("Carla Müller"), &json!(true))
    );
    let methods =
        setup.app.send(request(Method::GET, "/api/me/sign-in-methods").header(header::COOKIE, &session).empty()).await;
    assert_eq!(methods.json()["password"], false);
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM invitations WHERE used_at IS NOT NULL", []).await, 3);
    assert_eq!(setup.app.sign_in("carla", PASSWORD).await.status, StatusCode::UNAUTHORIZED);

    let flow = start_sign_in(&setup, &json!({})).await;
    let response = come_back(&setup, &flow, "carla-at-provider", "").await;
    assert_eq!(location(&response), "/");
    assert_eq!(me(&setup.app, &response.session_cookie().expect("cookie")).await.json()["username"], "carla");
}

#[tokio::test]
async fn starting_with_an_invitation_checks_it_and_the_new_account() {
    let setup = setup().await;
    let token = setup.app.invite(false).await;

    for (token, username, status, code) in [
        ("garbage", "carla", StatusCode::NOT_FOUND, "invitation_not_found"),
        (token.as_str(), "no spaces", StatusCode::BAD_REQUEST, "invalid_username"),
        (token.as_str(), "anna", StatusCode::CONFLICT, "username_taken"),
    ] {
        let response = start_invitation(&setup, token, username).await;
        assert_eq!((response.status, response.error()), (status, code.to_owned()), "{username}");
    }
    let uri = format!("/api/invitations/{token}/oidc");
    let wrong_name = json!({ "providerId": setup.id, "username": "carla", "name": "" });
    let response = setup.app.send(request(Method::POST, &uri).json(&wrong_name)).await;
    assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_name".to_owned()));
    let body = json!({ "providerId": setup.id, "username": "carla", "name": "Carla" });
    let response = setup.app.send(request(Method::POST, &uri).header("sec-fetch-site", "cross-site").json(&body)).await;
    assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));

    setup.app.sql("UPDATE oidc_providers SET enabled = 0", []).await;
    let response = start_invitation(&setup, &token, "carla").await;
    assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "oidc_provider_not_found".to_owned()));
    setup.app.sql("UPDATE invitations SET expires_at = unixepoch() - 1", []).await;
    let response = start_invitation(&setup, &token, "carla").await;
    assert_eq!((response.status, response.error()), (StatusCode::GONE, "invitation_expired".to_owned()));
}

#[tokio::test]
async fn a_failed_invitation_goes_back_to_the_filled_in_form_and_creates_nothing() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let token = setup.app.invite(false).await;
    let back = |code: &str| format!("/invite/{token}?oidcError={code}&username=carla&name=Carla+M%C3%BCller");
    let users = setup.app.query_i64("SELECT count(*) FROM users", []).await;

    let flow = started(&start_invitation(&setup, &token, "carla").await);
    let response = come_back(&setup, &flow, "anna-at-provider", "").await;
    assert_eq!(location(&response), back("oidc_identity_taken"));

    let flow = started(&start_invitation(&setup, &token, "carla").await);
    let later = started(&start_invitation(&setup, &token, "carla").await);
    setup.app.sign_up("carla", false).await;
    let response = come_back(&setup, &flow, "carla-at-provider", "").await;
    assert_eq!(location(&response), back("username_taken"));

    let accept = json!({ "username": "dora", "name": "Dora", "password": PASSWORD });
    let accepted =
        setup.app.send(request(Method::POST, &format!("/api/invitations/{token}/accept")).json(&accept)).await;
    assert_eq!(accepted.status, StatusCode::CREATED);
    let response = come_back(&setup, &later, "carla-at-provider", "").await;
    assert_eq!(location(&response), back("invitation_used"));

    assert!(response.set_cookie().is_none());
    assert_eq!(
        setup.app.query_i64("SELECT count(*) FROM users", []).await,
        users + 2,
        "only those who signed up with a password"
    );
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM oidc_identities", []).await, 1);
}

#[tokio::test]
async fn a_passkey_is_a_way_to_sign_in_and_its_last_one_stays_too() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    setup.app.sql("UPDATE users SET password_hash = NULL WHERE username = 'anna'", []).await;
    setup
        .app
        .sql(
            "INSERT INTO passkeys (id, user_id, credential_id, credential, name, created_at) \
             VALUES ('0190c0de-0000-7000-8000-000000000001', ?1, x'01', '{}', 'Laptop', 0)",
            [setup.anna.id.clone()],
        )
        .await;
    let passkey = request(Method::DELETE, "/api/me/passkeys/0190c0de-0000-7000-8000-000000000001");

    setup.app.sql("UPDATE oidc_providers SET enabled = 0", []).await;
    let response = setup.app.send(passkey.session(&setup.anna).empty()).await;
    assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "last_sign_in_method".to_owned()));
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM passkeys", []).await, 1, "rolled back");

    setup.app.sql("UPDATE oidc_providers SET enabled = 1", []).await;
    let uri = format!("/api/me/oidc-identities/{}", setup.id);
    let response = setup.app.send(request(Method::DELETE, &uri).session(&setup.anna).empty()).await;
    assert_eq!(response.status, StatusCode::NO_CONTENT, "{:?}", response.body);
}

/// Anna's web session, the one `setup` signed her up with.
const ANNAS_SESSION: &str =
    "SELECT id FROM sessions WHERE user_id = (SELECT id FROM users WHERE username = 'anna') ORDER BY id LIMIT 1";

/// Sets a first password for the user of `session`, which needs a fresh confirmation.
async fn set_first_password(app: &TestApp, session: &Session) -> TestResponse {
    app.send(
        request(Method::POST, "/api/me/password").session(session).json(&json!({ "newPassword": "a new password" })),
    )
    .await
}

/// Another web session of Anna's, signed in with her password and not confirmed.
async fn unconfirmed_session(setup: &Setup) -> Session {
    let cookie = setup.app.sign_in("anna", PASSWORD).await.session_cookie().expect("cookie");
    Session { cookie, ..setup.anna.clone() }
}

fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!((response.status, response.error()), (status, code.to_owned()), "{:?}", response.body);
}

#[tokio::test]
async fn linking_needs_a_fresh_confirmation_of_this_session() {
    let setup = setup().await;
    let other = Session {
        cookie: setup.app.sign_in("anna", PASSWORD).await.session_cookie().expect("cookie"),
        ..setup.anna.clone()
    };

    assert_error(&start_link_unconfirmed(&setup, &setup.anna).await, StatusCode::FORBIDDEN, "confirmation_required");
    let session = setup.app.query_text(ANNAS_SESSION).await.parse().expect("an id");
    let expired = Instant::now().checked_sub(confirmation::LIFETIME).expect("an earlier instant");
    setup.app.state().confirmations().confirm(session, ConfirmationPurpose::Account, expired);
    assert_error(&start_link_unconfirmed(&setup, &setup.anna).await, StatusCode::FORBIDDEN, "confirmation_required");
    assert_eq!(confirm_password(&setup.app, &other).await.status, StatusCode::NO_CONTENT);
    assert_error(&start_link_unconfirmed(&setup, &setup.anna).await, StatusCode::FORBIDDEN, "confirmation_required");

    assert_eq!(confirm_password(&setup.app, &setup.anna).await.status, StatusCode::NO_CONTENT);
    started(&start_link_unconfirmed(&setup, &setup.anna).await);
}

#[tokio::test]
async fn an_account_without_a_password_confirms_by_signing_in_again_at_its_provider() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let anna = unconfirmed_session(&setup).await;
    setup.app.sql("UPDATE users SET password_hash = NULL WHERE username = 'anna'", []).await;
    assert_error(&set_first_password(&setup.app, &anna).await, StatusCode::FORBIDDEN, "confirmation_required");

    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    assert_eq!(query(&flow.url, "prompt"), "login");
    assert_eq!(query(&flow.url, "max_age"), "0");
    let mut claims = setup.provider.claims("anna-at-provider", &flow.nonce());
    claims["auth_time"] = json!(now());
    setup.provider.issue(&setup.provider.key.sign(&claims));
    let cookies = format!("{}; {}", flow.cookie, anna.cookie);
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &cookies).await;

    assert_eq!(location(&response), "/account?oidc=confirmed");
    assert!(response.session_cookie().is_none(), "confirming signs no one in");
    assert_eq!(set_first_password(&setup.app, &anna).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_confirmation_needs_the_linked_identity_this_session_and_a_fresh_sign_in() {
    let setup = setup().await;
    let ben = setup.app.sign_up("ben", false).await;
    link(&setup, &ben, "ben-at-provider").await;
    assert_error(
        &start_confirmation(&setup.app, &setup.id, &setup.anna).await,
        StatusCode::NOT_FOUND,
        "oidc_identity_not_found",
    );
    link(&setup, &setup.anna, "anna-at-provider").await;
    let anna = unconfirmed_session(&setup).await;
    let (_, device) = setup.app.device("anna").await;
    setup.app.sql("UPDATE users SET password_hash = NULL WHERE username = 'anna'", []).await;
    let failed = |response: &TestResponse, code: &str| {
        assert_eq!(location(response), format!("/account?oidcError={code}"));
    };

    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    failed(&come_back(&setup, &flow, "ben-at-provider", &anna.cookie).await, "oidc_identity_mismatch");
    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    failed(&come_back(&setup, &flow, "someone-unknown", &anna.cookie).await, "oidc_identity_mismatch");
    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    failed(&come_back(&setup, &flow, "anna-at-provider", &ben.cookie).await, "unauthenticated");
    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    failed(&come_back(&setup, &flow, "anna-at-provider", "").await, "unauthenticated");

    let flow = started(&start_confirmation(&setup.app, &setup.id, &anna).await);
    let mut claims = setup.provider.claims("anna-at-provider", &flow.nonce());
    claims["auth_time"] = json!(now() - 3600);
    setup.provider.issue(&setup.provider.key.sign(&claims));
    let cookies = format!("{}; {}", flow.cookie, anna.cookie);
    failed(&callback(&setup.app, &format!("state={}&code=c", flow.state()), &cookies).await, "oidc_failed");

    assert_error(&set_first_password(&setup.app, &anna).await, StatusCode::FORBIDDEN, "confirmation_required");
    let uri = format!("/api/me/oidc-identities/{}/confirmation", setup.id);
    let response = setup.app.send(request(Method::POST, &uri).bearer(&device).json(&json!({}))).await;
    assert_error(&response, StatusCode::FORBIDDEN, "session_required");
}

#[tokio::test]
async fn a_confirmation_goes_back_to_the_page_it_came_from() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let anna = unconfirmed_session(&setup).await;
    let back = json!({ "redirect": "/app-sign-in?request=abc" });

    let flow = started(&start_confirmation_back_to(&setup.app, &setup.id, &anna, &back).await);
    let response = come_back(&setup, &flow, "ben-at-provider", &anna.cookie).await;
    assert_eq!(location(&response), "/app-sign-in?request=abc&oidcError=oidc_identity_mismatch");

    let flow = started(&start_confirmation_back_to(&setup.app, &setup.id, &anna, &back).await);
    let mut claims = setup.provider.claims("anna-at-provider", &flow.nonce());
    claims["auth_time"] = json!(now());
    setup.provider.issue(&setup.provider.key.sign(&claims));
    let cookies = format!("{}; {}", flow.cookie, anna.cookie);
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &cookies).await;
    assert_eq!(location(&response), "/app-sign-in?request=abc&oidc=confirmed");

    for redirect in ["https://evil.example/", "//evil.example", "/api/me"] {
        let response = start_confirmation_back_to(&setup.app, &setup.id, &anna, &json!({ "redirect": redirect })).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");
    }
}

#[tokio::test]
async fn a_provider_opens_the_hidden_area_and_not_the_account_when_that_is_asked() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let anna = unconfirmed_session(&setup).await;
    let body = json!({ "redirect": "/hidden", "purpose": "hidden" });

    let flow = started(&start_confirmation_back_to(&setup.app, &setup.id, &anna, &body).await);
    let mut claims = setup.provider.claims("anna-at-provider", &flow.nonce());
    claims["auth_time"] = json!(now());
    setup.provider.issue(&setup.provider.key.sign(&claims));
    let cookies = format!("{}; {}", flow.cookie, anna.cookie);
    let response = callback(&setup.app, &format!("state={}&code=c", flow.state()), &cookies).await;

    assert_eq!(location(&response), "/hidden?oidc=confirmed");
    let area = setup.app.send(request(Method::GET, "/api/hidden/assets").session(&anna).empty()).await;
    assert_eq!(area.status, StatusCode::OK);
    assert_error(&start_link_unconfirmed(&setup, &anna).await, StatusCode::FORBIDDEN, "confirmation_required");
}

#[tokio::test]
async fn a_confirmation_runs_through_a_provider_the_account_is_linked_to() {
    let setup = setup().await;
    link(&setup, &setup.anna, "anna-at-provider").await;
    let other = MockProvider::start().await;
    let admin = setup.app.sign_in("admin", PASSWORD).await.session_cookie().expect("cookie");
    let other_id = add(&setup.app, &Session { id: String::new(), cookie: admin }, &other).await;

    let response = start_confirmation(&setup.app, &other_id, &setup.anna).await;

    assert_error(&response, StatusCode::NOT_FOUND, "oidc_identity_not_found");
    assert_error(
        &start_confirmation(&setup.app, &uuid::Uuid::now_v7().to_string(), &setup.anna).await,
        StatusCode::NOT_FOUND,
        "oidc_identity_not_found",
    );
}
