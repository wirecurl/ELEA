//! One log line per request. It names the route pattern, never the path, query or headers, which can carry tokens.

use std::time::Instant;

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use tracing::Instrument;

pub(super) async fn request(request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = route(&request).to_owned();
    let span = tracing::info_span!("request", %method, route);
    let started = Instant::now();
    let response = next.run(request).instrument(span.clone()).await;
    let elapsed_ms = started.elapsed().as_millis();
    span.in_scope(|| tracing::info!(status = response.status().as_u16(), elapsed_ms, "answered"));
    response
}

/// The pattern of the route that matched, such as `/api/devices/{id}`.
fn route(request: &Request) -> &str {
    request.extensions().get::<MatchedPath>().map_or("unmatched", MatchedPath::as_str)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};

    use axum::Router;
    use axum::body::Body;
    use axum::extract::Request;
    use axum::middleware::{self, Next};
    use axum::routing::get;
    use tower::ServiceExt;

    use super::route;

    #[tokio::test]
    async fn names_the_route_pattern_instead_of_the_path() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        let router = Router::new().route("/api/invitations/{token}", get(|| async {})).layer(middleware::from_fn(
            move |request: Request, next: Next| {
                record.lock().unwrap_or_else(PoisonError::into_inner).push(route(&request).to_owned());
                next.run(request)
            },
        ));

        for uri in ["/api/invitations/secret-token?code=secret", "/invite/secret-token"] {
            let request = Request::get(uri).body(Body::empty()).expect("valid request");
            router.clone().oneshot(request).await.expect("the router is infallible");
        }

        assert_eq!(*seen.lock().unwrap_or_else(PoisonError::into_inner), ["/api/invitations/{token}", "unmatched"]);
    }
}
