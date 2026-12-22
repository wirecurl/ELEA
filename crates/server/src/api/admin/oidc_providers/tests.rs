use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use crate::config::PublicUrl;
use crate::oidc::testing::{CLIENT, MockProvider, SECRET};
use crate::testing::{Session, TestApp, TestResponse, request};

pub(crate) fn public_app() -> TestApp {
    TestApp::with(|config| config.public_url = Some(PublicUrl::parse("http://photos.lan").expect("URL")))
}

pub(crate) fn body(issuer: &str) -> Value {
    json!({ "name": " Authentik ", "issuer": issuer, "clientId": CLIENT, "clientSecret": SECRET, "enabled": true })
}

pub(crate) async fn create(app: &TestApp, admin: &Session, body: &Value) -> TestResponse {
    app.send(request(Method::POST, "/api/admin/oidc-providers").session(admin).json(body)).await
}

/// Adds the mock provider and returns its id.
pub(crate) async fn add(app: &TestApp, admin: &Session, provider: &MockProvider) -> String {
    let response = create(app, admin, &body(&provider.issuer())).await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    response.json()["id"].as_str().expect("id").to_owned()
}

async fn update(app: &TestApp, admin: &Session, id: &str, body: &Value) -> TestResponse {
    app.send(request(Method::PATCH, &format!("/api/admin/oidc-providers/{id}")).session(admin).json(body)).await
}

async fn delete(app: &TestApp, admin: &Session, id: &str) -> TestResponse {
    app.send(request(Method::DELETE, &format!("/api/admin/oidc-providers/{id}")).session(admin).empty()).await
}

async fn list(app: &TestApp, admin: &Session) -> TestResponse {
    app.send(request(Method::GET, "/api/admin/oidc-providers").session(admin).empty()).await
}

fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!((response.status, response.error()), (status, code.to_owned()), "{:?}", response.body);
}

#[tokio::test]
async fn adds_a_provider_after_reading_its_discovery_document() {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let provider = MockProvider::start().await;

    let response = create(&app, &admin, &body(&format!("{}/", provider.issuer()))).await;

    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    let created = response.json();
    assert_eq!(created["name"], "Authentik");
    assert_eq!(created["issuer"], provider.issuer(), "the issuer as the provider names it");
    assert_eq!(
        (&created["clientId"], &created["enabled"], &created["linkedUsers"]),
        (&json!(CLIENT), &json!(true), &json!(0))
    );
    assert!(!response.body.windows(SECRET.len()).any(|window| window == SECRET.as_bytes()));

    let listed = list(&app, &admin).await.json();
    assert_eq!(listed["redirectUri"], "http://photos.lan/api/auth/oidc/callback");
    assert_eq!(listed["providers"], json!([created]));
    let stored = app.query_i64("SELECT instr(client_secret, CAST(?1 AS BLOB)) FROM oidc_providers", [SECRET]).await;
    assert_eq!(stored, 0, "the secret is sealed at rest");
}

#[tokio::test]
async fn rejects_invalid_fields_and_providers_it_cannot_use() {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let provider = MockProvider::start().await;
    let other_issuer = MockProvider::with_metadata(json!({ "issuer": "https://elsewhere.example.org" })).await;
    let no_pkce = MockProvider::with_metadata(json!({ "code_challenge_methods_supported": ["plain"] })).await;
    let no_code = MockProvider::with_metadata(json!({ "response_types_supported": ["id_token"] })).await;
    let no_secret =
        MockProvider::with_metadata(json!({ "token_endpoint_auth_methods_supported": ["private_key_jwt"] })).await;
    let insecure = MockProvider::with_metadata(json!({ "token_endpoint": "http://auth.example.org/token" })).await;
    let issuer = provider.issuer();

    for (body, status, code) in [
        (
            json!({ "name": " ", "issuer": issuer, "clientId": CLIENT, "clientSecret": SECRET, "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_name",
        ),
        (
            json!({ "name": "A", "issuer": "auth.example.org", "clientId": CLIENT, "clientSecret": SECRET, "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_issuer",
        ),
        (
            json!({ "name": "A", "issuer": "http://auth.example.org", "clientId": CLIENT, "clientSecret": SECRET, "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_issuer",
        ),
        (
            json!({ "name": "A", "issuer": issuer, "clientId": " ", "clientSecret": SECRET, "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_client",
        ),
        (
            json!({ "name": "A", "issuer": issuer, "clientId": CLIENT, "clientSecret": "", "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_client",
        ),
        (
            json!({ "name": "A", "issuer": issuer, "clientId": CLIENT, "clientSecret": "x".repeat(1025), "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_oidc_client",
        ),
        (
            json!({ "name": "A", "issuer": issuer, "clientId": CLIENT, "enabled": true }),
            StatusCode::BAD_REQUEST,
            "invalid_request",
        ),
        (body("http://169.254.169.254/"), StatusCode::BAD_REQUEST, "oidc_issuer_blocked"),
        (body("http://[fe80::1]:9000/"), StatusCode::BAD_REQUEST, "oidc_issuer_blocked"),
        (body(&other_issuer.issuer()), StatusCode::BAD_REQUEST, "oidc_issuer_mismatch"),
        (body(&no_pkce.issuer()), StatusCode::BAD_REQUEST, "oidc_unsupported"),
        (body(&no_code.issuer()), StatusCode::BAD_REQUEST, "oidc_unsupported"),
        (body(&no_secret.issuer()), StatusCode::BAD_REQUEST, "oidc_unsupported"),
        (body(&insecure.issuer()), StatusCode::BAD_REQUEST, "oidc_unsupported"),
        (body(&format!("{issuer}/nothing-here")), StatusCode::BAD_GATEWAY, "oidc_unreachable"),
        (body("http://127.0.0.1:1"), StatusCode::BAD_GATEWAY, "oidc_unreachable"),
    ] {
        assert_error(&create(&app, &admin, &body).await, status, code);
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM oidc_providers", []).await, 0);

    add(&app, &admin, &provider).await;
    assert_error(&create(&app, &admin, &body(&issuer)).await, StatusCode::CONFLICT, "oidc_provider_exists");
}

#[tokio::test]
async fn enabling_needs_the_public_url() {
    let app = TestApp::new();
    let admin = app.sign_up("admin", true).await;
    let provider = MockProvider::start().await;

    assert_error(
        &create(&app, &admin, &body(&provider.issuer())).await,
        StatusCode::CONFLICT,
        "oidc_public_url_missing",
    );
    let mut disabled = body(&provider.issuer());
    disabled["enabled"] = json!(false);
    let response = create(&app, &admin, &disabled).await;
    assert_eq!(response.status, StatusCode::CREATED);
    let id = response.json()["id"].as_str().expect("id").to_owned();

    assert_error(
        &update(&app, &admin, &id, &json!({ "enabled": true })).await,
        StatusCode::CONFLICT,
        "oidc_public_url_missing",
    );
    assert_eq!(list(&app, &admin).await.json()["redirectUri"], Value::Null);
}

#[tokio::test]
async fn changes_name_client_secret_and_state_but_never_the_issuer() {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let provider = MockProvider::start().await;
    let id = add(&app, &admin, &provider).await;
    let sealed = app.query_text("SELECT hex(client_secret) FROM oidc_providers").await;

    let response =
        update(&app, &admin, &id, &json!({ "name": "Pocket ID", "clientId": "other", "enabled": false })).await;

    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    let changed = response.json();
    assert_eq!(
        (&changed["name"], &changed["clientId"], &changed["enabled"]),
        (&json!("Pocket ID"), &json!("other"), &json!(false))
    );
    assert_eq!(app.query_text("SELECT hex(client_secret) FROM oidc_providers").await, sealed, "the secret stays");

    let response = update(&app, &admin, &id, &json!({ "clientSecret": "a new secret" })).await;
    assert_eq!(response.status, StatusCode::OK);
    assert_ne!(app.query_text("SELECT hex(client_secret) FROM oidc_providers").await, sealed);

    for (body, code) in [
        (json!({ "issuer": "https://elsewhere.example.org" }), "invalid_request"),
        (json!({ "name": "" }), "invalid_oidc_name"),
        (json!({ "clientId": "" }), "invalid_oidc_client"),
        (json!({ "clientSecret": " " }), "invalid_oidc_client"),
    ] {
        assert_error(&update(&app, &admin, &id, &body).await, StatusCode::BAD_REQUEST, code);
    }
    let unknown = uuid::Uuid::now_v7().to_string();
    assert_error(
        &update(&app, &admin, &unknown, &json!({ "name": "X" })).await,
        StatusCode::NOT_FOUND,
        "oidc_provider_not_found",
    );
}

#[tokio::test]
async fn deleting_removes_identities_unless_an_account_would_be_locked_out() {
    let app = public_app();
    let admin = app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await;
    let provider = MockProvider::start().await;
    let id = add(&app, &admin, &provider).await;
    app.sql(
        "INSERT INTO oidc_identities (provider_id, subject, user_id, created_at) VALUES (?1, 'sub', ?2, 0)",
        [id.clone(), anna.id.clone()],
    )
    .await;
    app.sql("UPDATE users SET password_hash = NULL WHERE id = ?1", [anna.id.clone()]).await;

    assert_error(&delete(&app, &admin, &id).await, StatusCode::CONFLICT, "oidc_provider_in_use");

    app.sql(
        "INSERT INTO passkeys (id, user_id, credential_id, credential, name, created_at) \
         VALUES ('k', ?1, x'01', '{}', 'Laptop', 0)",
        [anna.id.clone()],
    )
    .await;
    assert_eq!(delete(&app, &admin, &id).await.status, StatusCode::NO_CONTENT, "a passkey signs in");
    assert_eq!(app.query_i64("SELECT count(*) FROM oidc_identities", []).await, 0);
    assert_error(&delete(&app, &admin, &id).await, StatusCode::NOT_FOUND, "oidc_provider_not_found");
}

#[tokio::test]
async fn only_admins_manage_providers() {
    let app = public_app();
    app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await;
    let provider = MockProvider::start().await;

    assert_error(&list(&app, &anna).await, StatusCode::FORBIDDEN, "forbidden");
    assert_error(&create(&app, &anna, &body(&provider.issuer())).await, StatusCode::FORBIDDEN, "forbidden");
    let unauthenticated = app.send(request(Method::GET, "/api/admin/oidc-providers").empty()).await;
    assert_error(&unauthenticated, StatusCode::UNAUTHORIZED, "unauthenticated");
}
