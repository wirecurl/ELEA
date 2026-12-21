use axum::Json;
use axum::extract::State;
use elea_protocol::Health;

#[utoipa::path(get, path = "/api/health", tag = "server", responses((status = OK, description = "The server is up", body = Health)))]
pub(super) async fn health(State(version): State<&'static str>) -> Json<Health> {
    Json(Health { status: "ok".to_owned(), version: version.to_owned() })
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode, header};
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::router;

    async fn send(method: Method, uri: &str) -> axum::response::Response {
        let request = Request::builder().method(method).uri(uri).body(Body::empty()).expect("valid request");
        router("1.2.3").oneshot(request).await.expect("the router is infallible")
    }

    #[tokio::test]
    async fn health_answers_ok_with_the_version() {
        let response = send(Method::GET, "/api/health").await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let body = response.into_body().collect().await.expect("body").to_bytes();
        let body: Value = serde_json::from_slice(&body).expect("JSON body");
        assert_eq!(body, json!({ "status": "ok", "version": "1.2.3" }));
    }

    #[tokio::test]
    async fn health_rejects_other_methods() {
        assert_eq!(send(Method::POST, "/api/health").await.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn unknown_route_is_not_found() {
        assert_eq!(send(Method::GET, "/api/nothing-here").await.status(), StatusCode::NOT_FOUND);
    }
}
