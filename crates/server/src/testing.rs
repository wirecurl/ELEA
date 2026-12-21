//! Helpers for tests that drive the HTTP API through the router.

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode, request};
use http_body_util::BodyExt;
use serde_json::Value;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::router;
use crate::config::Config;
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
        Self::with(|_| {})
    }

    /// A server whose configuration `configure` adjusted.
    pub fn with(configure: impl FnOnce(&mut Config)) -> Self {
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut config = Config {
            addr: ([127, 0, 0, 1], 0).into(),
            data_dir: dir.path().join("data"),
            derived_dir: dir.path().join("derived"),
            web_dir: None,
            public_url: None,
        };
        configure(&mut config);
        config.prepare().expect("a valid configuration");
        let store = Store::open(&config.database_path()).expect("open the store");
        let state = AppState::new("1.2.3", config, store);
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
