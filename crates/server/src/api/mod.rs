//! Routes of the HTTP API and the OpenAPI document generated from them.

use axum::Router;
use axum::http::header;
use axum::routing::get;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

mod server;

#[derive(OpenApi)]
#[openapi(info(title = "Elea", description = "The HTTP API of the Elea photo server."))]
struct ApiDoc;

fn routes() -> OpenApiRouter<&'static str> {
    OpenApiRouter::with_openapi(ApiDoc::openapi()).routes(routes!(server::health))
}

/// The OpenAPI document of the API.
#[must_use]
pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().into_openapi()
}

/// The API's routes, including the OpenAPI document at `/api/openapi.json`. The version is reported by the
/// health check.
pub fn router(version: &'static str) -> Router {
    let (router, doc) = routes().split_for_parts();
    let doc = to_json(&doc);
    router
        .route("/api/openapi.json", get(move || async move { ([(header::CONTENT_TYPE, "application/json")], doc) }))
        .with_state(version)
}

/// The document as it is served and checked in: pretty-printed, ending with a newline.
fn to_json(doc: &utoipa::openapi::OpenApi) -> String {
    match doc.to_pretty_json() {
        Ok(json) => json + "\n",
        // The document consists of strings and maps only, so serialising it cannot fail.
        Err(error) => unreachable!("the OpenAPI document does not serialise: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use super::{openapi, router, to_json};

    const CHECKED_IN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../protocol/openapi.json");

    /// Run with `ELEA_UPDATE_OPENAPI=1` (or `mise run openapi`) to rewrite the checked-in copy.
    #[test]
    fn checked_in_openapi_document_is_current() {
        let current = to_json(&openapi());
        if std::env::var_os("ELEA_UPDATE_OPENAPI").is_some() {
            std::fs::write(CHECKED_IN, &current).expect("write the OpenAPI document");
            return;
        }
        let checked_in = std::fs::read_to_string(Path::new(CHECKED_IN)).unwrap_or_default();
        assert!(checked_in == current, "crates/protocol/openapi.json is stale; regenerate it with `mise run openapi`");
    }

    #[tokio::test]
    async fn serves_the_openapi_document() {
        let request = Request::get("/api/openapi.json").body(Body::empty()).expect("valid request");
        let response = router("1.2.3").oneshot(request).await.expect("the router is infallible");

        assert_eq!(response.status(), StatusCode::OK);
        let body = response.into_body().collect().await.expect("body").to_bytes();
        assert_eq!(body, to_json(&openapi()));
    }
}
