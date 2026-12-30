//! The error type of the HTTP API. Every error answers with its status and an [`ErrorBody`]; internal errors are
//! logged with their cause and reach the client only as `internal`.

use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::ErrorBody;
use uuid::Uuid;

use crate::originals::reach::{self, Away};
use crate::{space, store};

/// Somebody has to make room first, which takes a while.
const FULL_RETRY_AFTER: &str = "600";
/// A NAS that restarts is back within minutes.
const AWAY_RETRY_AFTER: &str = "60";
/// The next of the files that wait is made before long.
const FILES_RETRY_AFTER: &str = "5";

/// A failed request.
#[derive(Debug)]
pub enum Error {
    /// The client's request cannot be served; `message` is English for logs, `code` is what clients translate.
    Client { status: StatusCode, code: &'static str, message: Cow<'static, str> },
    /// Like `Client`, about the assets of the request listed in `asset_ids`.
    Assets { status: StatusCode, code: &'static str, message: &'static str, asset_ids: Vec<Uuid> },
    /// Too many failed sign-ins; the client may try again after the given time.
    TooManyAttempts { retry_after: Duration },
    /// Too many files are being made for guests of album links; the client asks again after a while.
    TooManyFiles,
    /// Too little space is left on the server's disk; the client waits and tries again.
    InsufficientStorage,
    /// The share with the originals is out of reach. Clients wait as when there is too little space, and lose nothing.
    OriginalsAway,
    /// Something failed on the server. The cause is logged, never sent.
    Internal(Box<dyn std::error::Error + Send + Sync>),
}

impl Error {
    pub fn client(status: StatusCode, code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::Client { status, code, message: message.into() }
    }

    /// A malformed request, or a field that fails validation when `code` names it.
    pub fn bad_request(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::client(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn invalid_request(message: impl Into<Cow<'static, str>>) -> Self {
        Self::bad_request("invalid_request", message)
    }

    pub fn unauthenticated() -> Self {
        Self::client(StatusCode::UNAUTHORIZED, "unauthenticated", "sign in first")
    }

    /// The same answer for an unknown user, a wrong password and a disabled account.
    pub fn invalid_credentials() -> Self {
        Self::client(StatusCode::UNAUTHORIZED, "invalid_credentials", "the username or password is wrong")
    }

    pub fn forbidden() -> Self {
        Self::client(StatusCode::FORBIDDEN, "forbidden", "only admins may do this")
    }

    pub fn origin_not_allowed() -> Self {
        Self::client(StatusCode::FORBIDDEN, "origin_not_allowed", "the request does not come from this server's origin")
    }

    pub fn not_found(code: &'static str) -> Self {
        Self::client(StatusCode::NOT_FOUND, code, "not found")
    }

    pub fn conflict(code: &'static str, message: &'static str) -> Self {
        Self::client(StatusCode::CONFLICT, code, message)
    }

    pub fn gone(code: &'static str, message: &'static str) -> Self {
        Self::client(StatusCode::GONE, code, message)
    }

    /// A disk that ran full or a share that is away is no fault of the server's and told apart.
    pub fn internal(cause: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        let cause = cause.into();
        if space::ran_out(&*cause) {
            Self::InsufficientStorage
        } else if reach::is_away(&*cause) {
            Self::OriginalsAway
        } else {
            Self::Internal(cause)
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Client { code, message, .. } => write!(f, "{code}: {message}"),
            Self::Assets { code, message, asset_ids, .. } => {
                write!(f, "{code}: {message} ({} assets)", asset_ids.len())
            }
            Self::TooManyAttempts { retry_after } => write!(f, "too many attempts, retry after {retry_after:?}"),
            Self::TooManyFiles => f.write_str("too many files are being made"),
            Self::InsufficientStorage => f.write_str("too little space is left on the server's disk"),
            Self::OriginalsAway => Away.fmt(f),
            Self::Internal(cause) => write!(f, "internal error: {cause}"),
        }
    }
}

impl std::error::Error for Error {}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Client { status, code, message } => (status, code, message.into_owned()),
            Self::Assets { status, code, message, asset_ids } => {
                let body = ErrorBody { error: code.to_owned(), message: message.to_owned(), asset_ids };
                return (status, Json(body)).into_response();
            }
            Self::TooManyAttempts { retry_after } => {
                let body = ErrorBody {
                    error: "too_many_attempts".to_owned(),
                    message: "too many attempts".to_owned(),
                    asset_ids: Vec::new(),
                };
                // Whole seconds, rounded up, so a client that waits exactly this long is let through.
                let seconds = retry_after.as_secs() + u64::from(retry_after.subsec_nanos() > 0);
                return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, seconds.to_string())], Json(body))
                    .into_response();
            }
            Self::TooManyFiles => {
                let body =
                    ErrorBody { error: "too_many_files".to_owned(), message: self.to_string(), asset_ids: Vec::new() };
                return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, FILES_RETRY_AFTER)], Json(body))
                    .into_response();
            }
            Self::InsufficientStorage => {
                tracing::warn!("refused a request because too little space is left");
                let body = ErrorBody {
                    error: "insufficient_storage".to_owned(),
                    message: self.to_string(),
                    asset_ids: Vec::new(),
                };
                return (StatusCode::INSUFFICIENT_STORAGE, [(header::RETRY_AFTER, FULL_RETRY_AFTER)], Json(body))
                    .into_response();
            }
            Self::OriginalsAway => {
                let body = ErrorBody {
                    error: "originals_unavailable".to_owned(),
                    message: self.to_string(),
                    asset_ids: Vec::new(),
                };
                return (StatusCode::INSUFFICIENT_STORAGE, [(header::RETRY_AFTER, AWAY_RETRY_AFTER)], Json(body))
                    .into_response();
            }
            Self::Internal(cause) => {
                tracing::error!(error = %cause, "internal error");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal", "internal error".to_owned())
            }
        };
        (status, Json(ErrorBody { error: code.to_owned(), message, asset_ids: Vec::new() })).into_response()
    }
}

impl From<Away> for Error {
    fn from(_: Away) -> Self {
        Self::OriginalsAway
    }
}

impl From<store::Error> for Error {
    fn from(error: store::Error) -> Self {
        Self::internal(error)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(store::Error::from(error))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::http::{StatusCode, header};
    use axum::response::IntoResponse;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};

    use super::Error;
    use crate::originals::reach::Away;

    async fn body(error: Error) -> (StatusCode, Value) {
        let response = error.into_response();
        let status = response.status();
        let bytes = response.into_body().collect().await.expect("body").to_bytes();
        (status, serde_json::from_slice(&bytes).expect("JSON"))
    }

    #[tokio::test]
    async fn answers_with_status_code_and_message() {
        assert_eq!(
            body(Error::invalid_request("missing field `username`")).await,
            (StatusCode::BAD_REQUEST, json!({ "error": "invalid_request", "message": "missing field `username`" }))
        );
        assert_eq!(
            body(Error::not_found("device_not_found")).await,
            (StatusCode::NOT_FOUND, json!({ "error": "device_not_found", "message": "not found" }))
        );
        let asset = uuid::Uuid::now_v7();
        let refused = Error::Assets {
            status: StatusCode::FORBIDDEN,
            code: "move_forbidden",
            message: "not movable",
            asset_ids: vec![asset],
        };
        assert_eq!(
            body(refused).await,
            (
                StatusCode::FORBIDDEN,
                json!({ "error": "move_forbidden", "message": "not movable", "assetIds": [asset] })
            )
        );
    }

    #[tokio::test]
    async fn too_many_attempts_says_when_to_retry_in_whole_seconds() {
        let response = Error::TooManyAttempts { retry_after: Duration::from_millis(1500) }.into_response();

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()[header::RETRY_AFTER], "2");
        let bytes = response.into_body().collect().await.expect("body").to_bytes();
        let body: Value = serde_json::from_slice(&bytes).expect("JSON");
        assert_eq!(body["error"], "too_many_attempts");
    }

    #[tokio::test]
    async fn originals_out_of_reach_are_no_loss_and_no_fault() {
        let away = Error::internal(std::io::Error::other(std::io::Error::from(Away)));

        let response = away.into_response();

        assert_eq!(response.status(), StatusCode::INSUFFICIENT_STORAGE);
        assert_eq!(response.headers()[header::RETRY_AFTER], "60");
        let bytes = response.into_body().collect().await.expect("body").to_bytes();
        let body: Value = serde_json::from_slice(&bytes).expect("JSON");
        assert_eq!(body["error"], "originals_unavailable");
    }

    #[tokio::test]
    async fn hides_the_cause_of_internal_errors() {
        let cause = rusqlite::Error::InvalidColumnName("password_hash = secret".to_owned());

        let (status, body) = body(Error::from(cause)).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, json!({ "error": "internal", "message": "internal error" }));
    }
}
