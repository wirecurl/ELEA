//! Uploads: a plain request with the whole file as its body, and resumable uploads after the IETF draft (see
//! `docs/uploads.md`). Both read the same facts headers and end in [`ingest`].

use std::io;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, LibraryKind, UploadOutcome, Uploaded};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::ingest::{self, ClientFacts, Ingested, Outcome, Uploader};
use crate::jobs::Priority;
use crate::state::AppState;
use crate::storage::{StageError, StagedFile};
use body::BodyReader;
pub(super) use facts::filename;
use receive::{Failure, Sender};

mod body;
pub(super) mod check;
pub(super) mod confirm;
pub(super) mod facts;
pub(super) mod receive;
pub(super) mod resumable;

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
        ("Elea-Library" = Option<elea_protocol::LibraryKind>, Header, description = "Where a new asset goes, whatever the user's contribution rules say; they decide without it"),
        ("Upload-Complete" = Option<String>, Header, description = "Makes the upload resumable: `?0` creates an upload to append to, `?1` says the body is the whole file"),
        ("Upload-Length" = Option<u64>, Header, description = "With `Upload-Complete`: the whole file's size, when known"),
    ),
    request_body(content = String, content_type = "application/octet-stream", description = "The file's bytes as they are, or with `Upload-Complete: ?0` its first part (usually none); any media type is accepted"),
    responses(
        (status = CREATED, description = "The file is the first of a new asset. With `Upload-Complete: ?0` instead an empty answer: `Location` is the new upload, `Upload-Offset` how many bytes it holds", body = Uploaded),
        (status = OK, description = "The file was added to an asset, or an asset the user sees has these bytes already", body = Uploaded),
        (status = BAD_REQUEST, description = "`invalid_upload_header`, `invalid_asset_key`, `asset_key_required`, `role_mismatch`, `upload_length_mismatch` (a problem body) when lengths disagree, or `invalid_request` when the body ended early", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `not_a_member` when the shared library is asked for", body = ErrorBody),
        (status = NOT_FOUND, description = "`shared_library_not_found`", body = ErrorBody),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`: the file is larger than the server accepts, which for a sidecar is 8 MiB", body = ErrorBody),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media`: the file is no photo or video the server reads, or as a sidecar no XMP; `unsupported_media_type` for a `Content-Encoding`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; try again after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn upload(State(state): State<AppState>, auth: Auth, headers: HeaderMap, body: Body) -> Response {
    match receive::complete(&headers) {
        Err(error) => Failure::Request(error).into_response(),
        Ok(None) => plain(&state, auth, &headers, body).await.into_response(),
        Ok(Some(true)) => resumable::whole(&state, auth, &headers, body).await.into_response(),
        Ok(Some(false)) => resumable::create(&state, auth, &headers, body).await.into_response(),
    }
}

async fn plain(
    state: &AppState,
    auth: Auth,
    headers: &HeaderMap,
    body: Body,
) -> Result<(StatusCode, axum::Json<Uploaded>), Error> {
    let (facts, uploader) = prepare(state, auth, headers).await?;
    let limit = Sender::of(facts.role).max_bytes(state);
    if content_length(headers)?.is_some_and(|length| length > limit) {
        return Err(too_large());
    }
    state.space().check_upload(content_length(headers)?.unwrap_or(0)).await?;
    let staged = stage(state, body, limit).await?;
    let answer = uploaded(ingest::ingest(state, staged, uploader, facts, Priority::Upload).await?);
    Ok((status(answer.outcome), axum::Json(answer)))
}

/// Reads and checks what both upload paths need before any bytes are taken.
async fn prepare(state: &AppState, auth: Auth, headers: &HeaderMap) -> Result<(ClientFacts, Uploader), Error> {
    let facts = facts::read(headers)?;
    let uploader = Uploader { user: auth.user, device: auth.device() };
    ingest::check_facts(uploader, &facts)?;
    reject_content_encoding(headers)?;
    if facts.library == Some(LibraryKind::Shared) {
        state.store().read(move |conn| db::libraries::shared_of_member(conn, auth.user)).await?;
    }
    Ok((facts, uploader))
}

async fn stage(state: &AppState, body: Body, limit: u64) -> Result<StagedFile, Error> {
    state.storage().stage(BodyReader::new(body), limit).await.map_err(|error| match error {
        StageError::TooLarge { .. } => too_large(),
        StageError::Full => Error::InsufficientStorage,
        StageError::Io(error) => body_error(error),
    })
}

fn uploaded(ingested: Ingested) -> Uploaded {
    let outcome = match ingested.outcome {
        Outcome::Created => UploadOutcome::Created,
        Outcome::Extended => UploadOutcome::Extended,
        Outcome::AlreadyPresent => UploadOutcome::AlreadyPresent,
    };
    Uploaded { asset_id: ingested.asset, outcome }
}

/// 201 for a new asset, else 200.
fn status(outcome: UploadOutcome) -> StatusCode {
    if outcome == UploadOutcome::Created { StatusCode::CREATED } else { StatusCode::OK }
}

/// Encoded bodies are refused: the server stores the bytes it receives, and those must be the file's.
pub(super) fn reject_content_encoding(headers: &HeaderMap) -> Result<(), Error> {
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
pub(in crate::api) mod resumable_tests;
#[cfg(test)]
mod tests;
