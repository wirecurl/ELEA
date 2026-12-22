//! Plain uploads through the HTTP API, with real files.

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::testing::{Session, TestApp, TestRequest, TestResponse, fixtures, request};

/// Who sends a request: a browser session or an app's device token.
#[derive(Clone, Copy)]
pub(super) enum As<'a> {
    Browser(&'a Session),
    App(&'a str),
}

impl As<'_> {
    pub(super) fn on(self, request: TestRequest) -> TestRequest {
        match self {
            Self::Browser(session) => request.session(session),
            Self::App(token) => request.bearer(token),
        }
    }
}

pub(super) fn upload_request(who: As<'_>, headers: &[(&str, &str)]) -> TestRequest {
    headers
        .iter()
        .fold(who.on(request(Method::POST, "/api/uploads")), |request, (name, value)| request.header(name, value))
}

pub(super) async fn plain(app: &TestApp, who: As<'_>, headers: &[(&str, &str)], bytes: Vec<u8>) -> TestResponse {
    let length = bytes.len().to_string();
    app.send(upload_request(who, headers).header(header::CONTENT_LENGTH, length).body("image/jpeg", bytes)).await
}

pub(super) fn picture(seed: u32) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("temporary directory");
    std::fs::read(fixtures::picture(dir.path(), "a.jpg", seed)).expect("picture")
}

pub(super) fn video() -> Vec<u8> {
    let dir = tempfile::tempdir().expect("temporary directory");
    std::fs::read(fixtures::video(dir.path(), "a.mp4")).expect("video")
}

pub(super) fn tmp_entries(app: &TestApp) -> usize {
    std::fs::read_dir(app.state().config().data_dir.join("tmp")).expect("tmp").count()
}

fn answer(response: &TestResponse) -> (StatusCode, Value) {
    let body = response.json();
    (response.status, body["outcome"].clone())
}

#[tokio::test]
async fn a_new_file_creates_an_asset_and_the_same_bytes_return_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let bytes = picture(0);
    let headers = [("Elea-Resource-Role", "photo"), ("Elea-Filename", "Ferien%20S%C3%BCd.jpg")];

    let first = plain(&app, As::Browser(&anna), &headers, bytes.clone()).await;
    let again = plain(&app, As::Browser(&anna), &headers, bytes).await;

    assert_eq!(answer(&first), (StatusCode::CREATED, json!("created")), "{:?}", first.body);
    assert_eq!(answer(&again), (StatusCode::OK, json!("alreadyPresent")));
    let asset = first.json()["assetId"].as_str().expect("asset id").to_owned();
    assert_eq!(again.json()["assetId"], asset);
    assert_eq!(app.query_text("SELECT original_filename FROM resources").await, "Ferien Süd.jpg");
    assert_eq!(app.query_i64("SELECT count(*) FROM blobs", []).await, 1);
    assert_eq!(tmp_entries(&app), 0);
}

#[tokio::test]
async fn a_live_photo_arriving_video_first_becomes_one_asset_by_its_local_id() {
    let app = TestApp::new();
    app.sign_up("anna", false).await;
    let (device, token) = app.device("anna").await;
    let app_as = As::App(&token);

    let motion =
        plain(&app, app_as, &[("Elea-Resource-Role", "pairedVideo"), ("Elea-Local-Id", "L1/001")], video()).await;
    let still = plain(
        &app,
        app_as,
        &[("Elea-Resource-Role", "photo"), ("Elea-Local-Id", "L1/001"), ("Elea-Camera-Photo", "?1")],
        picture(0),
    )
    .await;

    assert_eq!(answer(&motion), (StatusCode::CREATED, json!("created")), "{:?}", motion.body);
    assert_eq!(answer(&still), (StatusCode::OK, json!("extended")), "{:?}", still.body);
    assert_eq!(still.json()["assetId"], motion.json()["assetId"]);
    assert_eq!(app.query_text("SELECT scope || ' ' || key FROM asset_keys").await, format!("{device} L1/001"));
    assert_eq!(
        app.query_i64("SELECT count(*) FROM assets WHERE primary_resource_id IS NOT NULL AND kind = 'image'", []).await,
        1
    );
}

#[tokio::test]
async fn rejects_bad_facts_before_reading_the_body() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);

    for (headers, status, code) in [
        (&[][..], StatusCode::BAD_REQUEST, "invalid_upload_header"),
        (&[("Elea-Resource-Role", "selfie")], StatusCode::BAD_REQUEST, "invalid_upload_header"),
        (
            &[("Elea-Resource-Role", "photo"), ("Elea-Created", "yesterday")],
            StatusCode::BAD_REQUEST,
            "invalid_upload_header",
        ),
        (&[("Elea-Resource-Role", "photo"), ("Elea-Local-Id", "L1")], StatusCode::BAD_REQUEST, "invalid_asset_key"),
        (
            &[("Elea-Resource-Role", "photo"), ("Content-Encoding", "gzip")],
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
    ] {
        let response = plain(&app, browser, headers, b"not even read".to_vec()).await;
        assert_eq!((response.status, response.error()), (status, code.to_owned()), "{headers:?}");
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM blobs", []).await, 0);
}

#[tokio::test]
async fn rejects_files_the_server_cannot_place() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);

    let text = plain(&app, browser, &[("Elea-Resource-Role", "photo")], b"just text".to_vec()).await;
    let wrong_role = plain(&app, browser, &[("Elea-Resource-Role", "video")], picture(0)).await;
    let keyless = plain(&app, browser, &[("Elea-Resource-Role", "pairedVideo")], video()).await;

    assert_eq!((text.status, text.error()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media".to_owned()));
    assert_eq!((wrong_role.status, wrong_role.error()), (StatusCode::BAD_REQUEST, "role_mismatch".to_owned()));
    assert_eq!((keyless.status, keyless.error()), (StatusCode::BAD_REQUEST, "asset_key_required".to_owned()));
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
    assert_eq!(tmp_entries(&app), 0);
}

#[tokio::test]
async fn refuses_a_file_over_the_limit_whether_announced_or_streamed() {
    let app = TestApp::with(|config| config.max_upload_bytes = 1000);
    let anna = app.sign_up("anna", false).await;
    let headers = [("Elea-Resource-Role", "photo")];

    let announced = plain(&app, As::Browser(&anna), &headers, vec![0; 1001]).await;
    let streamed = app.send(upload_request(As::Browser(&anna), &headers).body("image/jpeg", vec![0; 1001])).await;

    for response in [announced, streamed] {
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned())
        );
    }
    assert_eq!(tmp_entries(&app), 0);
}

#[tokio::test]
async fn needs_a_signed_in_user_from_the_servers_own_page() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;

    let anonymous = app
        .send(
            request(Method::POST, "/api/uploads").header("Elea-Resource-Role", "photo").body("image/jpeg", picture(0)),
        )
        .await;
    let foreign = app
        .send(
            request(Method::POST, "/api/uploads")
                .header(header::COOKIE, &anna.cookie)
                .header(header::ORIGIN, "https://evil.example")
                .header("Elea-Resource-Role", "photo")
                .body("image/jpeg", picture(0)),
        )
        .await;

    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert_eq!((foreign.status, foreign.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));
}

async fn check(app: &TestApp, who: As<'_>, items: Value) -> TestResponse {
    app.send(who.on(request(Method::POST, "/api/uploads/check")).json(&json!({ "items": items }))).await
}

fn found(response: &TestResponse) -> Vec<Value> {
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    response.json()["items"].as_array().expect("items").iter().map(|item| item["found"].clone()).collect()
}

#[tokio::test]
async fn the_check_finds_a_devices_keys_by_role_and_visible_bytes() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    app.sign_up("ben", false).await;
    let (_, annas_phone) = app.device("anna").await;
    let (_, annas_tablet) = app.device("anna").await;
    let (_, bens_phone) = app.device("ben").await;
    let bytes = picture(0);
    let sha256 = crate::storage::Sha256::of(&bytes).to_string();
    let uploaded =
        plain(&app, As::App(&annas_phone), &[("Elea-Resource-Role", "photo"), ("Elea-Local-Id", "L1")], bytes).await;
    assert_eq!(uploaded.status, StatusCode::CREATED);
    let unknown = "0".repeat(64);
    let items = json!([
        { "localId": "L1", "role": "photo" },
        { "localId": "L1", "role": "pairedVideo" },
        { "localId": "L2", "role": "photo", "sha256": sha256 },
        { "localId": "L3", "role": "video", "sha256": unknown },
    ]);

    let phone = check(&app, As::App(&annas_phone), items.clone()).await;
    let tablet = check(&app, As::App(&annas_tablet), items.clone()).await;
    let browser = check(&app, As::Browser(&anna), items.clone()).await;
    let other_user = check(&app, As::App(&bens_phone), items).await;

    assert_eq!(found(&phone), [json!("key"), Value::Null, json!("sha256"), Value::Null]);
    assert_eq!(phone.json()["items"][1], json!({ "localId": "L1", "role": "pairedVideo", "found": null }));
    assert_eq!(
        found(&tablet),
        [Value::Null, Value::Null, json!("sha256"), Value::Null],
        "local ids belong to one device"
    );
    assert_eq!(found(&browser), [Value::Null, Value::Null, json!("sha256"), Value::Null], "a browser has no local ids");
    assert_eq!(found(&other_user), [const { Value::Null }; 4], "another user's bytes stay unknown");
}

#[tokio::test]
async fn the_check_rejects_malformed_batches() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let too_many: Vec<Value> =
        (0..201).map(|index| json!({ "localId": format!("L{index}"), "role": "photo" })).collect();

    for (items, code) in [
        (json!([]), "invalid_request"),
        (json!(too_many), "invalid_request"),
        (json!([{ "localId": "L1", "role": "photo", "sha256": "A".repeat(64) }]), "invalid_request"),
        (json!([{ "localId": "L1", "role": "photo", "sha256": "ab" }]), "invalid_request"),
        (json!([{ "localId": "L1", "role": "selfie" }]), "invalid_request"),
        (json!([{ "localId": "L1", "role": "photo", "device": "x" }]), "invalid_request"),
        (json!([{ "localId": "", "role": "photo" }]), "invalid_asset_key"),
        (json!([{ "localId": "a\nb", "role": "photo" }]), "invalid_asset_key"),
    ] {
        let response = check(&app, As::Browser(&anna), items.clone()).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{items}");
    }
    let exactly_200 = check(&app, As::Browser(&anna), json!(&too_many[..200])).await;
    assert_eq!(found(&exactly_200).len(), 200);
}
