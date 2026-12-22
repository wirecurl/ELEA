//! Uploads: a plain request with the whole file as its body, and resumable uploads after the IETF draft (see
//! `docs/uploads.md`). Both read the same facts headers and end in [`ingest`].

use std::io;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use elea_protocol::{ErrorBody, UploadOutcome, Uploaded};

use crate::auth::Auth;
use crate::error::Error;
use crate::ingest::{self, Ingested, Outcome, Uploader};
use crate::jobs::Priority;
use crate::state::AppState;
use crate::storage::StageError;
use body::BodyReader;

mod body;
pub(super) mod check;
mod facts;

#[utoipa::path(
    post,
    operation_id = "upload",
    path = "/api/uploads",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    params(
        ("Elea-Resource-Role" = elea_protocol::ResourceRole, Header, description = "What the file is to its asset"),
        ("Elea-Local-Id" = Option<String>, Header, description = "The asset's id on the device; needs a device token"),
        ("Elea-Cloud-Id" = Option<String>, Header, description = "The asset's id in the user's cloud library"),
        ("Elea-Filename" = Option<String>, Header, description = "The file name, percent-encoded UTF-8"),
        ("Elea-Created" = Option<String>, Header, description = "When the device created the file, RFC 3339"),
        ("Elea-Camera-Photo" = Option<String>, Header, description = "`?1` when the device's camera took it, `?0` when not"),
    ),
    request_body(content = String, content_type = "application/octet-stream", description = "The file's bytes as they are; any media type is accepted"),
    responses(
        (status = CREATED, description = "The file is the first of a new asset", body = Uploaded),
        (status = OK, description = "The file was added to an asset, or an asset the user sees has these bytes already", body = Uploaded),
        (status = BAD_REQUEST, description = "`invalid_upload_header`, `invalid_asset_key`, `asset_key_required`, `role_mismatch`, or `invalid_request` when the body ended early", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`: the file is larger than the server accepts", body = ErrorBody),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media`: the file is no photo or video the server reads; `unsupported_media_type` for a `Content-Encoding`", body = ErrorBody),
    )
)]
pub(super) async fn upload(
    State(state): State<AppState>,
    auth: Auth,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, axum::Json<Uploaded>), Error> {
    let facts = facts::read(&headers)?;
    let uploader = Uploader { user: auth.user, device: auth.device() };
    ingest::check_facts(uploader, &facts)?;
    reject_content_encoding(&headers)?;
    let limit = state.config().max_upload_bytes;
    if content_length(&headers)?.is_some_and(|length| length > limit) {
        return Err(too_large());
    }
    let staged = state.storage().stage(BodyReader::new(body), limit).await.map_err(|error| match error {
        StageError::TooLarge { .. } => too_large(),
        StageError::Io(error) => body_error(error),
    })?;
    let ingested = ingest::ingest(&state, staged, uploader, facts, Priority::Upload).await?;
    Ok(answer(ingested))
}

/// The answer to a finished upload: 201 for a new asset, else 200.
fn answer(ingested: Ingested) -> (StatusCode, axum::Json<Uploaded>) {
    let (status, outcome) = match ingested.outcome {
        Outcome::Created => (StatusCode::CREATED, UploadOutcome::Created),
        Outcome::Extended => (StatusCode::OK, UploadOutcome::Extended),
        Outcome::AlreadyPresent => (StatusCode::OK, UploadOutcome::AlreadyPresent),
    };
    (status, axum::Json(Uploaded { asset_id: ingested.asset, outcome }))
}

/// Encoded bodies are refused: the server stores the bytes it receives, and those must be the file's.
fn reject_content_encoding(headers: &HeaderMap) -> Result<(), Error> {
    let identity = headers
        .get_all(header::CONTENT_ENCODING)
        .iter()
        .all(|value| value.as_bytes().eq_ignore_ascii_case(b"identity"));
    if identity {
        Ok(())
    } else {
        Err(Error::client(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "uploads must not be content-encoded",
        ))
    }
}

/// The declared body length; hyper has already rejected a malformed one.
fn content_length(headers: &HeaderMap) -> Result<Option<u64>, Error> {
    headers
        .get(header::CONTENT_LENGTH)
        .map(|value| {
            value
                .to_str()
                .ok()
                .and_then(|value| value.parse().ok())
                .ok_or_else(|| Error::invalid_request("the Content-Length is malformed"))
        })
        .transpose()
}

fn too_large() -> Error {
    Error::client(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", "the file is larger than the server accepts")
}

/// A body that ended early is the client's failure; anything else is the server's.
fn body_error(error: io::Error) -> Error {
    if error.kind() == io::ErrorKind::ConnectionAborted {
        Error::invalid_request("the request body ended early")
    } else {
        Error::internal(error)
    }
}

#[cfg(test)]
mod tests;
