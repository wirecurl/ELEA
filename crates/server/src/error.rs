//! The error type of the HTTP API. Every error answers with its status and an [`ErrorBody`]; internal errors are
//! logged with their cause and reach the client only as `internal`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elea_protocol::ErrorBody;

use crate::store;

/// A failed request.
#[derive(Debug)]
pub enum Error {
    /// The route or the named thing does not exist; the code names what is missing.
    NotFound(&'static str),
    MethodNotAllowed,
    /// Something failed on the server. The cause is logged, never sent.
    Internal(Box<dyn std::error::Error + Send + Sync>),
}

impl Error {
    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::NotFound(code) => (StatusCode::NOT_FOUND, code),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"),
            Self::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }

    fn message(&self) -> String {
        match self {
            Self::NotFound(_) => "not found".to_owned(),
            Self::MethodNotAllowed => "method not allowed".to_owned(),
            Self::Internal(_) => "internal error".to_owned(),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Self::Internal(cause) = &self {
            tracing::error!(error = %cause, "internal error");
        }
        let (status, code) = self.status_and_code();
        (status, Json(ErrorBody { error: code.to_owned(), message: self.message() })).into_response()
    }
}

impl From<store::Error> for Error {
    fn from(error: store::Error) -> Self {
        Self::Internal(Box::new(error))
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Internal(Box::new(store::Error::from(error)))
    }
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};

    use super::Error;

    async fn body(error: Error) -> (StatusCode, Value) {
        let response = error.into_response();
        let status = response.status();
        let bytes = response.into_body().collect().await.expect("body").to_bytes();
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn answers_with_status_code_and_message() {
        assert_eq!(
            body(Error::NotFound("device_not_found")).await,
            (StatusCode::NOT_FOUND, json!({ "error": "device_not_found", "message": "not found" }))
        );
    }

    #[tokio::test]
    async fn hides_the_cause_of_internal_errors() {
        let cause = rusqlite::Error::InvalidColumnName("password_hash = secret".to_owned());

        let (status, body) = body(Error::from(cause)).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({ "error": "internal", "message": "internal error" }));
    }
}
