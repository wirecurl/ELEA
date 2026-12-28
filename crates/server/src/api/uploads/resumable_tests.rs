//! Resumable uploads through the HTTP API: creation, offsets, appends that break off or race, and the limits.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use axum::http::{Method, StatusCode, header};
use http_body::Frame;
use serde_json::json;
use tokio::sync::mpsc;

use super::tests::{As, LARGEST, picture, plain, tmp_entries, upload_request};
use crate::storage::Sha256;
use crate::testing::{TestApp, TestResponse, fixtures, request};

/// A body fed through a channel, so a test controls when bytes arrive and when the connection breaks.
struct Channel(mpsc::UnboundedReceiver<Result<Bytes, io::Error>>);

impl HttpBody for Channel {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
        self.0.poll_recv(cx).map(|frame| frame.map(|frame| frame.map(Frame::data)))
    }
}

pub(in crate::api) fn channel() -> (mpsc::UnboundedSender<Result<Bytes, io::Error>>, Body) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (sender, Body::new(Channel(receiver)))
}

/// A body that delivers `bytes`, then breaks like a dropped connection.
pub(in crate::api) fn broken(bytes: &[u8]) -> Body {
    let (sender, body) = channel();
    sender.send(Ok(Bytes::copy_from_slice(bytes))).expect("send");
    sender.send(Err(io::Error::new(io::ErrorKind::ConnectionReset, "gone"))).expect("send");
    body
}

fn header(response: &TestResponse, name: &str) -> String {
    response.headers.get(name).map_or_else(String::new, |value| value.to_str().expect("ASCII").to_owned())
}

/// Creates an upload with `Upload-Complete: ?0` and no bytes; returns its location.
async fn create(app: &TestApp, who: As<'_>, headers: &[(&str, &str)]) -> String {
    let response = app
        .send(
            upload_request(who, headers)
                .header("Upload-Complete", "?0")
                .header(header::CONTENT_LENGTH, "0")
                .body("image/jpeg", Body::empty()),
        )
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    header(&response, "location")
}

async fn patch(
    app: &TestApp,
    who: As<'_>,
    location: &str,
    offset: usize,
    complete: bool,
    body: impl Into<Body>,
) -> TestResponse {
    let request = who
        .on(request(Method::PATCH, location))
        .header("Upload-Offset", offset.to_string())
        .header("Upload-Complete", if complete { "?1" } else { "?0" });
    app.send(request.body("application/partial-upload", body)).await
}

async fn head(app: &TestApp, who: As<'_>, location: &str) -> TestResponse {
    app.send(who.on(request(Method::HEAD, location)).empty()).await
}

fn photo() -> [(&'static str, &'static str); 1] {
    [("Elea-Resource-Role", "photo")]
}

fn upload_files(app: &TestApp) -> usize {
    std::fs::read_dir(app.state().config().data_dir.join("uploads")).expect("uploads").count()
}

async fn stored_sha256(app: &TestApp) -> String {
    app.query_text("SELECT blob_sha256 FROM resources").await
}

#[tokio::test]
async fn a_file_uploaded_in_parts_becomes_an_asset_and_the_answer_can_be_asked_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let bytes = picture(0);
    let half = bytes.len() / 2;

    let created = app
        .send(
            upload_request(browser, &photo())
                .header("Upload-Complete", "?0")
                .header("Upload-Length", bytes.len().to_string())
                .body("image/jpeg", Body::empty()),
        )
        .await;
    let location = header(&created, "location");
    assert_eq!(created.status, StatusCode::CREATED);
    assert!(location.starts_with("/api/uploads/"), "{location}");
    assert_eq!(
        (header(&created, "upload-complete"), header(&created, "upload-offset")),
        ("?0".to_owned(), "0".to_owned())
    );
    assert_eq!(header(&created, "upload-limit"), "max-size=1073741824, max-age=86400");

    let first = patch(&app, browser, &location, 0, false, bytes[..half].to_vec()).await;
    assert_eq!((first.status, header(&first, "upload-offset")), (StatusCode::NO_CONTENT, half.to_string()));
    let offset = head(&app, browser, &location).await;
    assert_eq!(offset.status, StatusCode::NO_CONTENT);
    assert_eq!(header(&offset, "upload-offset"), half.to_string());
    assert_eq!(header(&offset, "upload-complete"), "?0");
    assert_eq!(header(&offset, "upload-length"), bytes.len().to_string());
    assert_eq!(header(&offset, "cache-control"), "no-store");

    let last = patch(&app, browser, &location, half, true, bytes[half..].to_vec()).await;
    assert_eq!(
        (last.status, header(&last, "upload-complete")),
        (StatusCode::CREATED, "?1".to_owned()),
        "{:?}",
        last.body
    );
    assert_eq!(last.json()["outcome"], "created");
    assert_eq!(stored_sha256(&app).await, Sha256::of(&bytes).to_string());
    assert_eq!((upload_files(&app), tmp_entries(&app)), (0, 0));

    let done = head(&app, browser, &location).await;
    assert_eq!(
        (header(&done, "upload-complete"), header(&done, "upload-offset")),
        ("?1".to_owned(), bytes.len().to_string())
    );
    let again = patch(&app, browser, &location, bytes.len(), true, Vec::new()).await;
    assert_eq!((again.status, again.json()), (StatusCode::CREATED, last.json()), "the answer is repeated");
    let more = patch(&app, browser, &location, bytes.len(), true, b"x".to_vec()).await;
    assert_eq!((more.status, more.json()["error"].clone()), (StatusCode::BAD_REQUEST, json!("upload_length_mismatch")));
    assert_eq!(app.query_i64("SELECT count(*) FROM resources", []).await, 1);
}

#[tokio::test]
async fn an_append_that_breaks_off_keeps_its_bytes_and_the_upload_resumes() {
    let app = TestApp::new();
    app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let phone = As::App(&token);
    let bytes = picture(1);
    let location = create(&app, phone, &[("Elea-Resource-Role", "photo"), ("Elea-Local-Id", "L1")]).await;

    let dropped = patch(&app, phone, &location, 0, true, broken(&bytes[..1000])).await;
    let offset = head(&app, phone, &location).await;
    let rest = patch(&app, phone, &location, 1000, true, bytes[1000..].to_vec()).await;

    assert_eq!((dropped.status, dropped.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    assert_eq!(header(&offset, "upload-offset"), "1000");
    assert_eq!(rest.status, StatusCode::CREATED, "{:?}", rest.body);
    assert_eq!(stored_sha256(&app).await, Sha256::of(&bytes).to_string());
    assert_eq!(app.query_text("SELECT key FROM asset_keys").await, "L1");
}

#[tokio::test]
async fn an_append_at_the_wrong_offset_is_refused_with_the_right_one() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    patch(&app, browser, &location, 0, false, vec![1; 10]).await;

    for offset in [0, 5, 11] {
        let response = patch(&app, browser, &location, offset, false, vec![2; 3]).await;
        assert_eq!(response.status, StatusCode::CONFLICT);
        assert_eq!(header(&response, "content-type"), "application/problem+json");
        assert_eq!(
            (header(&response, "upload-offset"), header(&response, "upload-complete")),
            ("10".to_owned(), "?0".to_owned())
        );
        let problem = response.json();
        assert_eq!(problem["type"], "https://iana.org/assignments/http-problem-types#mismatching-upload-offset");
        assert_eq!(
            (&problem["error"], &problem["expected-offset"], &problem["provided-offset"]),
            (&json!("upload_offset_mismatch"), &json!(10), &json!(offset))
        );
    }
    assert_eq!(header(&head(&app, browser, &location).await, "upload-offset"), "10");
}

#[tokio::test]
async fn an_upload_belongs_to_the_user_and_device_that_created_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let (_, annas_phone) = app.device("anna").await;
    let (_, annas_tablet) = app.device("anna").await;
    let location = create(&app, As::App(&annas_phone), &photo()).await;
    let browser_upload = create(&app, As::Browser(&anna), &photo()).await;

    for (who, location) in [
        (As::Browser(&ben), &location),
        (As::Browser(&anna), &location),
        (As::App(&annas_tablet), &location),
        (As::App(&annas_phone), &browser_upload),
    ] {
        assert_eq!(head(&app, who, location).await.status, StatusCode::NOT_FOUND);
        let responses = [
            patch(&app, who, location, 0, false, vec![1; 3]).await,
            app.send(who.on(request(Method::DELETE, location)).empty()).await,
        ];
        for response in responses {
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "upload_not_found".to_owned()));
        }
    }
    let unknown = format!("/api/uploads/{}", uuid::Uuid::now_v7());
    assert_eq!(head(&app, As::App(&annas_phone), &unknown).await.status, StatusCode::NOT_FOUND);
    assert_eq!(head(&app, As::App(&annas_phone), "/api/uploads/nope").await.status, StatusCode::BAD_REQUEST);
    assert_eq!(header(&head(&app, As::App(&annas_phone), &location).await, "upload-offset"), "0");
    let other_session = app.sign_in("anna", crate::testing::PASSWORD).await.session_cookie().expect("cookie");
    let second_browser = crate::testing::Session { id: anna.id.clone(), cookie: other_session };
    assert_eq!(head(&app, As::Browser(&second_browser), &browser_upload).await.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn an_expired_upload_is_gone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    app.sql("UPDATE uploads SET expires_at = ?1", [crate::db::now()]).await;

    let offset = head(&app, browser, &location).await;
    let append = patch(&app, browser, &location, 0, false, vec![1; 3]).await;

    assert_eq!((offset.status, append.error()), (StatusCode::NOT_FOUND, "upload_not_found".to_owned()));
}

#[tokio::test]
async fn the_size_limit_holds_on_creation_and_across_appends() {
    let app = TestApp::with(|config| config.max_upload_bytes = 1000);
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);

    let announced = app
        .send(
            upload_request(browser, &photo())
                .header("Upload-Complete", "?0")
                .header("Upload-Length", "1001")
                .body("image/jpeg", Body::empty()),
        )
        .await;
    let location = create(&app, browser, &photo()).await;
    let fits = patch(&app, browser, &location, 0, false, vec![1; 600]).await;
    let streamed = patch(&app, browser, &location, 600, false, vec![2; 600]).await;

    assert_eq!((announced.status, announced.error()), (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned()));
    assert_eq!(fits.status, StatusCode::NO_CONTENT);
    assert_eq!((streamed.status, streamed.error()), (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned()));
    assert_eq!(head(&app, browser, &location).await.status, StatusCode::NOT_FOUND, "the upload is gone");
    assert_eq!(upload_files(&app), 0);
    let options = app.send(request(Method::OPTIONS, "/api/uploads").empty()).await;
    assert_eq!(
        (options.status, header(&options, "upload-limit")),
        (StatusCode::NO_CONTENT, "max-size=1000".to_owned())
    );
}

#[tokio::test]
async fn a_sidecar_sent_in_parts_is_held_to_its_own_limit_and_to_be_xmp() {
    let app = TestApp::new();
    app.sign_up("anna", false).await;
    let (_, token) = app.device("anna").await;
    let device = As::App(&token);
    let headers = [("Elea-Resource-Role", "sidecar"), ("Elea-Local-Id", "L1/001")];
    let too_large = (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned());

    let announced = app
        .send(
            upload_request(device, &headers)
                .header("Upload-Complete", "?0")
                .header("Upload-Length", (LARGEST + 1).to_string())
                .body("text/xml", Body::empty()),
        )
        .await;
    let whole = app
        .send(
            upload_request(device, &headers).header("Upload-Complete", "?1").body("text/xml", vec![b' '; LARGEST + 1]),
        )
        .await;
    assert_eq!((announced.status, announced.error()), too_large);
    assert_eq!((whole.status, whole.error()), too_large);

    let location = create(&app, device, &headers).await;
    let standing = head(&app, device, &location).await;
    assert!(header(&standing, "upload-limit").starts_with("max-size=8388608,"), "{:?}", standing.headers);
    patch(&app, device, &location, 0, false, vec![b' '; LARGEST]).await;
    let streamed = patch(&app, device, &location, LARGEST, false, vec![b' ']).await;
    assert_eq!((streamed.status, streamed.error()), too_large);
    assert_eq!(head(&app, device, &location).await.status, StatusCode::NOT_FOUND, "the upload is gone");

    let location = create(&app, device, &headers).await;
    let other = patch(&app, device, &location, 0, true, b"just text".to_vec()).await;
    assert_eq!((other.status, other.error()), (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media".to_owned()));

    let location = create(&app, device, &headers).await;
    let xmp = fixtures::xmp("<xmp:Rating>4</xmp:Rating>").into_bytes();
    let accepted = patch(&app, device, &location, 0, true, xmp).await;
    assert_eq!(accepted.status, StatusCode::CREATED, "{:?}", accepted.body);
    assert_eq!((upload_files(&app), tmp_entries(&app)), (0, 0));
}

#[tokio::test]
async fn malformed_requests_are_refused_and_leave_the_upload_as_it_was() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    let append = |headers: &[(&str, &str)], content_type: &str| {
        let request = headers
            .iter()
            .fold(browser.on(request(Method::PATCH, &location)), |request, (name, value)| request.header(name, value));
        request.body(content_type, vec![1; 3])
    };
    let partial = "application/partial-upload";

    for (request, status, code) in [
        (append(&[("Upload-Complete", "?0")], partial), StatusCode::BAD_REQUEST, "invalid_upload_header"),
        (append(&[("Upload-Offset", "0")], partial), StatusCode::BAD_REQUEST, "invalid_upload_header"),
        (
            append(&[("Upload-Offset", "-1"), ("Upload-Complete", "?0")], partial),
            StatusCode::BAD_REQUEST,
            "invalid_upload_header",
        ),
        (
            append(&[("Upload-Offset", "1e3"), ("Upload-Complete", "?0")], partial),
            StatusCode::BAD_REQUEST,
            "invalid_upload_header",
        ),
        (
            append(&[("Upload-Offset", "0"), ("Upload-Complete", "yes")], partial),
            StatusCode::BAD_REQUEST,
            "invalid_upload_header",
        ),
        (
            append(&[("Upload-Offset", "0"), ("Upload-Complete", "?0")], "application/octet-stream"),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
        (
            append(&[("Upload-Offset", "0"), ("Upload-Complete", "?0"), ("Content-Encoding", "gzip")], partial),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
    ] {
        let response = app.send(request).await;
        assert_eq!((response.status, response.error()), (status, code.to_owned()));
        assert_eq!(header(&response, "upload-complete"), "?0");
    }
    let creation = app
        .send(upload_request(browser, &photo()).header("Upload-Complete", "maybe").body("image/jpeg", Body::empty()))
        .await;
    assert_eq!((creation.status, creation.error()), (StatusCode::BAD_REQUEST, "invalid_upload_header".to_owned()));
    assert_eq!(header(&head(&app, browser, &location).await, "upload-offset"), "0");
    assert_eq!(app.query_i64("SELECT count(*) FROM uploads", []).await, 1);
}

#[tokio::test]
async fn lengths_that_disagree_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    let with_length = |offset: usize, length: &str, complete: &str| {
        browser
            .on(request(Method::PATCH, &location))
            .header("Upload-Offset", offset.to_string())
            .header("Upload-Complete", complete)
            .header("Upload-Length", length)
            .header(header::CONTENT_LENGTH, "4")
            .body("application/partial-upload", vec![1; 4])
    };

    let stated = app.send(with_length(0, "10", "?0")).await;
    let changed = app.send(with_length(4, "12", "?0")).await;
    let short = app.send(with_length(4, "10", "?1")).await;
    let whole = app
        .send(
            upload_request(browser, &photo())
                .header("Upload-Complete", "?1")
                .header("Upload-Length", "5")
                .header(header::CONTENT_LENGTH, "4")
                .body("image/jpeg", vec![1; 4]),
        )
        .await;

    assert_eq!(stated.status, StatusCode::NO_CONTENT);
    for response in [changed, short, whole] {
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
        let problem = response.json();
        assert_eq!(problem["type"], "https://iana.org/assignments/http-problem-types#inconsistent-upload-length");
        assert_eq!(problem["error"], "upload_length_mismatch");
    }
    assert_eq!(header(&head(&app, browser, &location).await, "upload-offset"), "4");
}

#[tokio::test]
async fn a_whole_file_in_one_request_is_a_plain_upload_that_says_it_is_complete() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let bytes = picture(2);

    let first = app
        .send(upload_request(browser, &photo()).header("Upload-Complete", "?1").body("image/jpeg", bytes.clone()))
        .await;
    let location = create(&app, browser, &photo()).await;
    let again = patch(&app, browser, &location, 0, true, bytes).await;

    assert_eq!((first.status, header(&first, "upload-complete")), (StatusCode::CREATED, "?1".to_owned()));
    assert_eq!(header(&first, "location"), "");
    assert_eq!((again.status, again.json()["outcome"].clone()), (StatusCode::OK, json!("alreadyPresent")));
    assert_eq!(again.json()["assetId"], first.json()["assetId"]);
}

#[tokio::test]
async fn a_file_that_cannot_be_added_ends_the_upload() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;

    let response = patch(&app, browser, &location, 0, true, b"not a photo".to_vec()).await;

    assert_eq!(
        (response.status, response.error()),
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media".to_owned())
    );
    assert_eq!(header(&response, "upload-complete"), "?1", "resuming cannot help");
    assert_eq!(head(&app, browser, &location).await.status, StatusCode::NOT_FOUND);
    assert_eq!((upload_files(&app), tmp_entries(&app)), (0, 0));
}

#[tokio::test]
async fn cancelling_removes_the_upload_and_its_bytes() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    patch(&app, browser, &location, 0, false, vec![1; 10]).await;

    let cancelled = app.send(browser.on(request(Method::DELETE, &location)).empty()).await;

    assert_eq!(cancelled.status, StatusCode::NO_CONTENT);
    assert_eq!(head(&app, browser, &location).await.status, StatusCode::NOT_FOUND);
    assert_eq!((upload_files(&app), app.query_i64("SELECT count(*) FROM uploads", []).await), (0, 0));
}

#[tokio::test]
async fn an_upload_whose_bytes_are_lost_is_gone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let location = create(&app, browser, &photo()).await;
    patch(&app, browser, &location, 0, false, vec![1; 10]).await;
    let id: uuid::Uuid = location.trim_start_matches("/api/uploads/").parse().expect("id");
    std::fs::write(app.state().storage().upload_path(id), [1; 4]).expect("shortened");

    let response = patch(&app, browser, &location, 10, false, vec![2; 3]).await;

    assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "upload_not_found".to_owned()));
    assert_eq!(app.query_i64("SELECT count(*) FROM uploads", []).await, 0);
}

#[tokio::test]
async fn a_newer_request_takes_over_from_an_append_that_hangs() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let bytes = picture(3);
    let location = create(&app, browser, &photo()).await;
    let id: uuid::Uuid = location.trim_start_matches("/api/uploads/").parse().expect("id");
    let (sender, body) = channel();
    sender.send(Ok(Bytes::copy_from_slice(&bytes[..700]))).expect("send");
    let hanging = {
        let request = browser
            .on(request(Method::PATCH, &location))
            .header("Upload-Offset", "0")
            .header("Upload-Complete", "?1")
            .body("application/partial-upload", body);
        let app_ref = &app;
        async move { app_ref.send(request).await }
    };
    let newer = async {
        let path = app.state().storage().upload_path(id);
        for _ in 0..500 {
            if std::fs::metadata(&path).is_ok_and(|file| file.len() == 700) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        patch(&app, browser, &location, 0, false, vec![9; 50]).await
    };

    let (hanging, newer) = tokio::join!(hanging, newer);
    drop(sender);

    assert_eq!((hanging.status, hanging.error()), (StatusCode::CONFLICT, "upload_superseded".to_owned()));
    assert_eq!((newer.status, header(&newer, "upload-offset")), (StatusCode::CONFLICT, "700".to_owned()));
    let rest = patch(&app, browser, &location, 700, true, bytes[700..].to_vec()).await;
    assert_eq!(rest.status, StatusCode::CREATED, "{:?}", rest.body);
    assert_eq!(stored_sha256(&app).await, Sha256::of(&bytes).to_string());
}

#[tokio::test]
async fn a_duplicate_of_a_plain_upload_is_already_present() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let browser = As::Browser(&anna);
    let bytes = picture(4);
    let first = plain(&app, browser, &photo(), bytes.clone()).await;
    let location = create(&app, browser, &photo()).await;

    let resumed = patch(&app, browser, &location, 0, true, bytes).await;

    assert_eq!((resumed.status, resumed.json()["outcome"].clone()), (StatusCode::OK, json!("alreadyPresent")));
    assert_eq!(resumed.json()["assetId"], first.json()["assetId"]);
}

#[tokio::test]
async fn an_upload_goes_to_the_library_asked_for_when_it_was_created() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let library = json!({ "name": "Us" });
    let created = app.send(request(Method::POST, "/api/libraries/shared").session(&anna).json(&library)).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let headers = [("Elea-Resource-Role", "photo"), ("Elea-Library", "shared")];

    let location = create(&app, As::Browser(&anna), &headers).await;
    let done = patch(&app, As::Browser(&anna), &location, 0, true, picture(0)).await;
    assert_eq!(done.status, StatusCode::CREATED, "{:?}", done.body);
    let kind = "SELECT l.kind FROM assets a JOIN libraries l ON l.id = a.library_id";
    assert_eq!(app.query_text(kind).await, "shared");

    let stranger = app
        .send(
            upload_request(As::Browser(&ben), &headers)
                .header("Upload-Complete", "?0")
                .body("image/jpeg", Body::empty()),
        )
        .await;
    assert_eq!((stranger.status, stranger.error()), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
    assert_eq!(upload_files(&app), 0);
}

const GIB: u64 = 1 << 30;

/// A photo of `size` bytes: what follows the end of a JPEG does not matter to it.
fn large_picture(size: usize) -> Vec<u8> {
    let mut bytes = picture(1);
    bytes.resize(size, 7);
    bytes
}

#[tokio::test]
async fn an_upload_is_refused_before_a_byte_when_it_would_take_the_space_the_server_needs() {
    let free = Arc::new(AtomicU64::new(3 * GIB));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let who = As::Browser(&anna);
    let size = GIB.to_string();
    let announce = |complete| {
        let headers = [("Elea-Resource-Role", "photo"), ("Upload-Complete", complete), ("Upload-Length", &size)];
        app.send(upload_request(who, &headers).body("image/jpeg", Body::empty()))
    };

    let created = announce("?0").await;
    let whole = announce("?1").await;

    for refused in [created, whole] {
        assert_eq!(
            (refused.status, refused.error(), header(&refused, "retry-after"), header(&refused, "upload-complete")),
            (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into(), "600".into(), "?0".into())
        );
    }
    assert_eq!((upload_files(&app), tmp_entries(&app)), (0, 0));
    assert_eq!(app.query_i64("SELECT count(*) FROM uploads", []).await, 0);
    assert_eq!(plain(&app, who, &photo(), picture(1)).await.status, StatusCode::CREATED, "a small one still fits");

    free.store(GIB, Ordering::SeqCst);
    let refused = plain(&app, who, &photo(), picture(2)).await;
    assert_eq!((refused.status, refused.error()), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into()));
}

#[tokio::test]
async fn an_upload_that_runs_out_of_space_keeps_what_arrived_and_goes_on_later() {
    let free = Arc::new(AtomicU64::new(100 * GIB));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let who = As::Browser(&anna);
    let bytes = large_picture(150 << 20);
    let location = create(&app, who, &photo()).await;
    let (sender, body) = channel();
    sender.send(Ok(Bytes::copy_from_slice(&bytes[..1 << 20]))).expect("send");
    let sending = patch(&app, who, &location, 0, true, body);
    let filling = async {
        // Others fill the disk while the upload is under way.
        while std::fs::metadata(app.state().config().data_dir.join("uploads").join(&location[13..]))
            .is_ok_and(|file| file.len() == 0)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        free.store(GIB, Ordering::SeqCst);
        sender.send(Ok(Bytes::copy_from_slice(&bytes[1 << 20..]))).expect("send");
        drop(sender);
    };

    let (stopped, ()) = tokio::join!(sending, filling);

    assert_eq!(
        (stopped.status, stopped.error(), header(&stopped, "upload-complete")),
        (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into(), "?0".into())
    );
    let offset: usize = header(&head(&app, who, &location).await, "upload-offset").parse().expect("an offset");
    assert!((1 << 20..=64 << 20).contains(&offset), "{offset}");

    let refused = patch(&app, who, &location, offset, true, bytes[offset..].to_vec()).await;
    assert_eq!(refused.status, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(header(&head(&app, who, &location).await, "upload-offset"), offset.to_string());

    free.store(100 * GIB, Ordering::SeqCst);
    let finished = patch(&app, who, &location, offset, true, bytes[offset..].to_vec()).await;
    assert_eq!(finished.status, StatusCode::CREATED, "{:?}", finished.body);
    assert_eq!(stored_sha256(&app).await, Sha256::of(&bytes).to_string());
}

#[tokio::test]
async fn an_upload_with_all_its_bytes_is_finished_on_a_full_disk() {
    let free = Arc::new(AtomicU64::new(100 * GIB));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let who = As::Browser(&anna);
    let bytes = picture(1);
    let location = create(&app, who, &photo()).await;
    assert_eq!(patch(&app, who, &location, 0, false, bytes.clone()).await.status, StatusCode::NO_CONTENT);
    free.store(0, Ordering::SeqCst);

    let last = who
        .on(request(Method::PATCH, &location))
        .header("Upload-Offset", bytes.len().to_string())
        .header("Upload-Complete", "?1")
        .header(header::CONTENT_LENGTH, "0");
    let finished = app.send(last.body("application/partial-upload", Body::empty())).await;

    assert_eq!(finished.status, StatusCode::CREATED, "{:?}", finished.body);
}

#[tokio::test]
async fn a_plain_upload_without_a_length_stops_once_the_space_is_gone() {
    let free = Arc::new(AtomicU64::new(100 * GIB));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let bytes = large_picture(150 << 20);
    let (sender, body) = channel();
    sender.send(Ok(Bytes::copy_from_slice(&bytes[..1 << 20]))).expect("send");
    let sending = app.send(upload_request(As::Browser(&anna), &photo()).body("image/jpeg", body));
    let filling = async {
        while tmp_entries(&app) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        free.store(GIB, Ordering::SeqCst);
        sender.send(Ok(Bytes::copy_from_slice(&bytes[1 << 20..]))).expect("send");
        drop(sender);
    };

    let (stopped, ()) = tokio::join!(sending, filling);

    assert_eq!((stopped.status, stopped.error()), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into()));
    assert_eq!(tmp_entries(&app), 0);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
}
