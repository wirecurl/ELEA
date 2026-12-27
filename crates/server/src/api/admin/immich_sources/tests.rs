use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use wiremock::matchers::{header, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::testing::{Session, TestApp, TestResponse, captured, request};

const KEY: &str = "immich-api-key-of-anna";
const ACCOUNT: &str = "11111111-1111-4111-8111-111111111111";

/// A mock Immich that accepts `key` for `account`.
async fn immich(key: &str, account: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(path("/api/server/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 3, "minor": 4, "patch": 2 })))
        .mount(&server)
        .await;
    Mock::given(path("/api/users/me"))
        .and(header("x-api-key", key))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "id": account, "name": "Anna", "email": "anna@home" })),
        )
        .mount(&server)
        .await;
    Mock::given(path("/api/users/me")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    server
}

struct Household {
    app: TestApp,
    admin: Session,
    anna: String,
}

async fn household() -> Household {
    let app = TestApp::new();
    let admin = app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await.id;
    Household { app, admin, anna }
}

impl Household {
    async fn send(&self, method: Method, uri: &str, body: Option<Value>) -> TestResponse {
        let builder = request(method, uri).session(&self.admin);
        self.app
            .send(match body {
                Some(body) => builder.json(&body),
                None => builder.empty(),
            })
            .await
    }

    async fn create(&self, base_url: &str, key: &str, user: &str) -> TestResponse {
        let body = json!({ "baseUrl": base_url, "apiKey": key, "userId": user });
        self.send(Method::POST, "/api/admin/immich-sources", Some(body)).await
    }
}

fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!((response.status, response.error()), (status, code.to_owned()), "{:?}", response.body);
}

fn shows_no_key(response: &TestResponse) {
    assert!(!String::from_utf8_lossy(&response.body).contains(KEY), "{:?}", response.body);
}

#[tokio::test]
async fn creates_a_source_after_reading_the_account_and_never_returns_the_key() {
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;

    let created = setup.create(&format!("{}/api", immich.uri()), KEY, &setup.anna).await;

    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    shows_no_key(&created);
    let source = created.json();
    assert_eq!(source["baseUrl"], format!("{}/", immich.uri()));
    assert_eq!(source["user"], json!({ "id": setup.anna, "name": "anna" }));
    assert_eq!(source["immichUserName"], "Anna");
    assert_eq!(
        source["import"],
        json!({ "state": "idle", "startedAt": null, "finishedAt": null, "total": null, "imported": 0, "skipped": 0,
                "failed": 0, "lastError": null, "stopped": false })
    );
    let id = source["id"].as_str().expect("id");
    let shown = setup.send(Method::GET, &format!("/api/admin/immich-sources/{id}"), None).await;
    assert_eq!(shown.json(), source);
    let listed = setup.send(Method::GET, "/api/admin/immich-sources", None).await;
    assert_eq!(listed.json(), json!([source]));
    shows_no_key(&listed);

    let shown_in_store =
        setup.app.query_i64("SELECT instr(api_key, CAST(?1 AS BLOB)) FROM immich_sources", [KEY]).await;
    assert_eq!(shown_in_store, 0, "the key is stored sealed");
    assert!(setup.app.state().config().secret_key_file.is_file());
}

#[tokio::test]
async fn refuses_bad_input_unknown_users_and_a_second_source() {
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;

    for (base_url, key, code) in [
        ("ftp://nas", KEY, "invalid_immich_address"),
        ("http://photos.example.org", KEY, "invalid_immich_address"),
        (immich.uri().as_str(), " ", "invalid_immich_key"),
        (immich.uri().as_str(), "with space", "invalid_immich_key"),
    ] {
        assert_error(&setup.create(base_url, key, &setup.anna).await, StatusCode::BAD_REQUEST, code);
    }
    let unknown = uuid::Uuid::now_v7().to_string();
    assert_error(&setup.create(&immich.uri(), KEY, &unknown).await, StatusCode::NOT_FOUND, "user_not_found");
    let extra = json!({ "baseUrl": immich.uri(), "apiKey": KEY, "userId": setup.anna, "admin": true });
    let response = setup.send(Method::POST, "/api/admin/immich-sources", Some(extra)).await;
    assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");

    assert_eq!(setup.create(&immich.uri(), KEY, &setup.anna).await.status, StatusCode::CREATED);
    let again = setup.create(&immich.uri(), KEY, &setup.anna).await;
    assert_error(&again, StatusCode::CONFLICT, "immich_source_exists");
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM immich_sources", []).await, 1);
}

#[tokio::test]
async fn reports_what_stands_between_the_server_and_immich() {
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;
    let old = MockServer::start().await;
    Mock::given(path("/api/server/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 1, "minor": 99, "patch": 0 })))
        .mount(&old)
        .await;
    // Bound but not listening: a port let go of may be taken by another test at once.
    let closed = tokio::net::TcpSocket::new_v4().expect("socket");
    closed.bind("127.0.0.1:0".parse().expect("address")).expect("port");
    let gone = format!("http://{}", closed.local_addr().expect("address"));

    let rejected = setup.create(&immich.uri(), "another-key", &setup.anna).await;
    assert_error(&rejected, StatusCode::BAD_REQUEST, "immich_key_rejected");
    assert_error(&setup.create(&old.uri(), KEY, &setup.anna).await, StatusCode::BAD_REQUEST, "immich_unsupported");
    assert_error(&setup.create(&gone, KEY, &setup.anna).await, StatusCode::BAD_GATEWAY, "immich_unreachable");
    for blocked in ["http://169.254.169.254", "http://[fe80::1]:2283", "https://0.0.0.0:2283"] {
        let response = setup.create(blocked, KEY, &setup.anna).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "immich_address_blocked");
    }
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM immich_sources", []).await, 0);
}

#[tokio::test]
async fn follows_no_redirect_to_another_host() {
    let setup = household().await;
    let elsewhere = immich(KEY, ACCOUNT).await;
    let redirecting = MockServer::start().await;
    Mock::given(path("/api/server/version"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/api/server/version", elsewhere.uri())),
        )
        .mount(&redirecting)
        .await;

    let response = setup.create(&redirecting.uri(), KEY, &setup.anna).await;

    assert_error(&response, StatusCode::BAD_GATEWAY, "immich_unreachable");
    assert_eq!(elsewhere.received_requests().await.map(|requests| requests.len()), Some(0));
}

#[tokio::test]
async fn changes_the_address_or_key_of_the_same_account_only() {
    let setup = household().await;
    let first = immich(KEY, ACCOUNT).await;
    let created = setup.create(&first.uri(), KEY, &setup.anna).await.json();
    let uri = format!("/api/admin/immich-sources/{}", created["id"].as_str().expect("id"));

    let unchanged = setup.send(Method::PATCH, &uri, Some(json!({}))).await;
    assert_eq!(unchanged.json(), created);

    let moved = immich(KEY, ACCOUNT).await;
    let response = setup.send(Method::PATCH, &uri, Some(json!({ "baseUrl": moved.uri() }))).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert_eq!(response.json()["baseUrl"], format!("{}/", moved.uri()), "the stored key worked at the new address");

    let renewed = immich("renewed-key", ACCOUNT).await;
    let body = json!({ "baseUrl": renewed.uri(), "apiKey": "renewed-key" });
    let response = setup.send(Method::PATCH, &uri, Some(body)).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    assert!(!String::from_utf8_lossy(&response.body).contains("renewed-key"));
    let source: uuid::Uuid = created["id"].as_str().expect("id").parse().expect("UUID");
    let sealed =
        setup.app.store().read(move |conn| Ok::<_, crate::error::Error>(crate::db::immich::get(conn, source)?));
    let sealed = sealed.await.expect("read").expect("source").api_key;
    let opened = setup.app.state().secrets().open(sealed, source.as_bytes().to_vec()).await.expect("open");
    assert_eq!(opened, b"renewed-key");

    let other = immich("other-key", "22222222-2222-4222-8222-222222222222").await;
    let body = json!({ "baseUrl": other.uri(), "apiKey": "other-key" });
    let response = setup.send(Method::PATCH, &uri, Some(body)).await;
    assert_error(&response, StatusCode::CONFLICT, "immich_account_changed");
    assert_error(
        &setup.send(Method::PATCH, &uri, Some(json!({ "userId": setup.anna }))).await,
        StatusCode::BAD_REQUEST,
        "invalid_request",
    );
    let unknown = format!("/api/admin/immich-sources/{}", uuid::Uuid::now_v7());
    let response = setup.send(Method::PATCH, &unknown, Some(json!({ "apiKey": KEY }))).await;
    assert_error(&response, StatusCode::NOT_FOUND, "immich_source_not_found");
}

#[tokio::test]
async fn a_run_is_queued_once_and_deleting_takes_the_source_with_its_records() {
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;
    let id = setup.create(&immich.uri(), KEY, &setup.anna).await.json()["id"].as_str().expect("id").to_owned();
    let uri = format!("/api/admin/immich-sources/{id}");

    let first = setup.send(Method::POST, &format!("{uri}/run"), None).await;
    assert_eq!((first.status, &first.json()["import"]["state"]), (StatusCode::ACCEPTED, &json!("queued")));
    setup.send(Method::POST, &format!("{uri}/run"), None).await;
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'immich_import'", []).await, 1);
    setup.app.sql("UPDATE jobs SET state = 'running'", []).await;
    let running = setup.send(Method::POST, &format!("{uri}/run"), None).await;
    assert_eq!(running.json()["import"]["state"], "running");
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM jobs", []).await, 1, "no second run while one runs");
    setup.app.sql("UPDATE jobs SET state = 'queued'", []).await;

    setup
        .app
        .sql(
            "INSERT INTO immich_assets (source_id, immich_id, favourite, archived) VALUES (?1, 'x', 0, 0)",
            [id.clone()],
        )
        .await;
    let deleted = setup.send(Method::DELETE, &uri, None).await;

    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let left = "SELECT (SELECT count(*) FROM immich_sources) + (SELECT count(*) FROM immich_assets) \
                + (SELECT count(*) FROM jobs)";
    assert_eq!(setup.app.query_i64(left, []).await, 0);
    assert_error(&setup.send(Method::GET, &uri, None).await, StatusCode::NOT_FOUND, "immich_source_not_found");
    assert_error(&setup.send(Method::DELETE, &uri, None).await, StatusCode::NOT_FOUND, "immich_source_not_found");
    let run = setup.send(Method::POST, &format!("{uri}/run"), None).await;
    assert_error(&run, StatusCode::NOT_FOUND, "immich_source_not_found");
}

#[tokio::test]
async fn stopping_takes_a_queued_run_out_and_asks_a_running_one_to_end() {
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;
    let id = setup.create(&immich.uri(), KEY, &setup.anna).await.json()["id"].as_str().expect("id").to_owned();
    let (run, stop) = (format!("/api/admin/immich-sources/{id}/run"), format!("/api/admin/immich-sources/{id}/stop"));
    let jobs = "SELECT count(*) FROM jobs WHERE kind = 'immich_import'";

    let idle = setup.send(Method::POST, &stop, None).await;
    assert_eq!((idle.status, &idle.json()["import"]["state"]), (StatusCode::OK, &json!("idle")));
    assert_eq!(idle.json()["import"]["stopped"], false);

    setup.send(Method::POST, &run, None).await;
    let unqueued = setup.send(Method::POST, &stop, None).await;
    assert_eq!(unqueued.json()["import"]["state"], "idle");
    assert_eq!(setup.app.query_i64(jobs, []).await, 0, "the queued run is gone");

    setup.send(Method::POST, &run, None).await;
    setup.app.sql("UPDATE jobs SET state = 'running'", []).await;
    let stopping = setup.send(Method::POST, &stop, None).await;
    assert_eq!((stopping.status, &stopping.json()["import"]["state"]), (StatusCode::OK, &json!("stopping")));
    assert_eq!(setup.app.query_i64(jobs, []).await, 1, "a running run ends by itself");
    let again = setup.send(Method::POST, &run, None).await;
    assert_eq!(again.json()["import"]["state"], "stopping", "no new run while one stops");

    setup.app.sql("DELETE FROM jobs", []).await;
    let listed = setup.send(Method::GET, "/api/admin/immich-sources", None).await;
    assert_eq!(listed.json()[0]["import"]["state"], "idle", "a request left over from a run that ended is no state");
    setup.send(Method::POST, &run, None).await;
    setup.app.sql("UPDATE jobs SET state = 'running'", []).await;
    let fresh = setup.send(Method::GET, &format!("/api/admin/immich-sources/{id}"), None).await;
    assert_eq!(fresh.json()["import"]["state"], "running", "a new run does not inherit the old request");

    let unknown = format!("/api/admin/immich-sources/{}/stop", uuid::Uuid::now_v7());
    assert_error(&setup.send(Method::POST, &unknown, None).await, StatusCode::NOT_FOUND, "immich_source_not_found");
}

#[tokio::test]
async fn only_admins_manage_sources() {
    let setup = household().await;
    let anna = setup.app.sign_in("anna", crate::testing::PASSWORD).await.session_cookie().expect("session");
    let anna = Session { id: setup.anna.clone(), cookie: anna };
    let id = uuid::Uuid::now_v7();

    for (method, uri) in [
        (Method::GET, "/api/admin/immich-sources".to_owned()),
        (Method::POST, "/api/admin/immich-sources".to_owned()),
        (Method::GET, format!("/api/admin/immich-sources/{id}")),
        (Method::PATCH, format!("/api/admin/immich-sources/{id}")),
        (Method::DELETE, format!("/api/admin/immich-sources/{id}")),
        (Method::POST, format!("/api/admin/immich-sources/{id}/run")),
        (Method::POST, format!("/api/admin/immich-sources/{id}/stop")),
    ] {
        let response = setup.app.send(request(method.clone(), &uri).session(&anna).json(&json!({}))).await;
        assert_error(&response, StatusCode::FORBIDDEN, "forbidden");
        let anonymous = setup.app.send(request(method, &uri).json(&json!({}))).await;
        assert_error(&anonymous, StatusCode::UNAUTHORIZED, "unauthenticated");
    }
}

#[tokio::test]
async fn the_key_never_reaches_the_log() {
    let captured = captured();
    let setup = household().await;
    let immich = immich(KEY, ACCOUNT).await;
    Mock::given(path("/api/search/metadata")).respond_with(ResponseTemplate::new(500)).mount(&immich).await;

    setup.create(&immich.uri(), "wrong-key", &setup.anna).await;
    let id =
        setup.create(&immich.uri(), KEY, &setup.anna).await.json()["id"].as_str().expect("id").parse().expect("id");
    let failed = crate::immich::import::run(setup.app.state(), id).await;

    assert!(failed.is_err(), "the search failed");
    let logged = captured.text();
    assert!(logged.contains("immich-sources"), "the requests were logged: {logged}");
    assert!(!logged.contains(KEY) && !logged.contains("wrong-key"), "{logged}");
}
