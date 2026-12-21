//! Helpers for tests that drive the HTTP API through the router.

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, request};
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::router;
use crate::state::AppState;
use crate::store::Store;

/// A server with an empty database in a temporary directory.
pub struct TestApp {
    _dir: TempDir,
    state: AppState,
    router: Router,
}

impl TestApp {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("temporary directory");
        let store = Store::open(&dir.path().join("elea.sqlite")).expect("open the store");
        let state = AppState::new("1.2.3", store);
        let router = router(state.clone());
        Self { _dir: dir, state, router }
    }

    pub fn store(&self) -> &Store {
        self.state.store()
    }

    pub async fn send(&self, request: Request<Body>) -> TestResponse {
        let response = self.router.clone().oneshot(request).await.expect("the router is infallible");
        let status = response.status();
        let headers = response.headers().clone();
        let body = response.into_body().collect().await.expect("body").to_bytes();
        TestResponse { status, headers, body }
    }
}

pub fn request(method: Method, uri: &str) -> TestRequest {
    TestRequest(Request::builder().method(method).uri(uri))
}

pub struct TestRequest(request::Builder);

impl TestRequest {
    pub fn empty(self) -> Request<Body> {
        self.0.body(Body::empty()).expect("valid request")
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl TestResponse {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }

    /// The `error` code of an error body.
    pub fn error(&self) -> String {
        self.json()["error"].as_str().expect("an error body").to_owned()
    }
}
