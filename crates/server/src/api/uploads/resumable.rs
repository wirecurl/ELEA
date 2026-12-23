//! Resumable uploads after draft-ietf-httpbis-resumable-upload, in its wire format since `Upload-Complete` and
//! `application/partial-upload`: creation through `POST /api/uploads` with `Upload-Complete`, the offset with HEAD,
//! appending with PATCH and cancelling with DELETE. hyper cannot send the interim `104 (Upload Resumption Supported)`,
//! so a client learns an upload's address only from creating it with `Upload-Complete: ?0` (see `docs/uploads.md`).

use std::io;
use std::io::SeekFrom;

use axum::body::{Body, HttpBody};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, UploadProblem, Uploaded};
use time::OffsetDateTime;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use uuid::Uuid;

use super::body::BodyReader;
use super::facts;
use crate::auth::Auth;
use crate::db;
use crate::db::uploads::Upload;
use crate::error::Error;
use crate::extract::Path;
use crate::ingest::{self, ClientFacts, Uploader};
use crate::jobs::{self, ExpireUpload, Job, Priority};
use crate::space::RECHECK;
use crate::state::AppState;
use crate::uploads::{self, Held, LIFETIME};

const UPLOAD_COMPLETE: &str = "upload-complete";
const UPLOAD_OFFSET: &str = "upload-offset";
const UPLOAD_LENGTH: &str = "upload-length";
const UPLOAD_LIMIT: &str = "upload-limit";
const PARTIAL_UPLOAD: &str = "application/partial-upload";
const MISMATCHING_OFFSET: &str = "https://iana.org/assignments/http-problem-types#mismatching-upload-offset";
const INCONSISTENT_LENGTH: &str = "https://iana.org/assignments/http-problem-types#inconsistent-upload-length";
const CHUNK: usize = 256 * 1024;
/// The largest structured-field integer (RFC 9651) has 15 digits.
const MAX_INTEGER_DIGITS: usize = 15;

/// How a resumable upload request failed; each carries the `Upload-Complete` the draft asks for.
#[derive(Debug)]
pub(in crate::api) enum Failure {
    /// The request failed; the upload, if there is one, can go on.
    Request(Error),
    OffsetMismatch {
        expected: u64,
        provided: u64,
    },
    InconsistentLength,
    /// The file arrived whole, but adding it failed; resuming cannot help.
    Processing(Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Request(error)
    }
}

fn internal(error: io::Error) -> Failure {
    Failure::Request(Error::internal(error))
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (mut response, complete) = match self {
            Self::Request(error) => (error.into_response(), false),
            Self::Processing(error) => (error.into_response(), true),
            Self::OffsetMismatch { expected, provided } => {
                let problem = UploadProblem {
                    problem_type: MISMATCHING_OFFSET.to_owned(),
                    title: "offset from request does not match offset of resource".to_owned(),
                    error: "upload_offset_mismatch".to_owned(),
                    message: format!("the upload is at offset {expected}, the request said {provided}"),
                    expected_offset: Some(expected),
                    provided_offset: Some(provided),
                };
                let mut response = problem_response(StatusCode::CONFLICT, &problem);
                response.headers_mut().insert(UPLOAD_OFFSET, HeaderValue::from(expected));
                (response, false)
            }
            Self::InconsistentLength => {
                let problem = UploadProblem {
                    problem_type: INCONSISTENT_LENGTH.to_owned(),
                    title: "inconsistent length values for upload".to_owned(),
                    error: "upload_length_mismatch".to_owned(),
                    message: "the lengths the requests gave do not agree with each other or with the bytes".to_owned(),
                    expected_offset: None,
                    provided_offset: None,
                };
                (problem_response(StatusCode::BAD_REQUEST, &problem), false)
            }
        };
        response.headers_mut().insert(UPLOAD_COMPLETE, boolean(complete));
        response
    }
}

fn problem_response(status: StatusCode, problem: &UploadProblem) -> Response {
    let mut response = (status, axum::Json(problem)).into_response();
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/problem+json"));
    response
}

fn boolean(value: bool) -> HeaderValue {
    HeaderValue::from_static(if value { "?1" } else { "?0" })
}

/// The `Upload-Complete` header: absent for a plain upload.
pub(super) fn complete(headers: &HeaderMap) -> Result<Option<bool>, Error> {
    facts::single(headers, UPLOAD_COMPLETE)?.map(|value| facts::boolean(UPLOAD_COMPLETE, value)).transpose()
}

/// A non-negative structured-field integer header.
fn integer(headers: &HeaderMap, name: &'static str) -> Result<Option<u64>, Error> {
    let Some(value) = facts::single(headers, name)? else {
        return Ok(None);
    };
    let digits = value.trim();
    if (1..=MAX_INTEGER_DIGITS).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        digits.parse().map(Some).map_err(|_| facts::invalid(name, "is not a number"))
    } else {
        Err(facts::invalid(name, "is not a non-negative integer"))
    }
}

/// Uploading a whole file in one request that says so: a plain upload that answers with `Upload-Complete: ?1`.
pub(super) async fn whole(state: &AppState, auth: Auth, headers: &HeaderMap, body: Body) -> Result<Response, Failure> {
    let (facts, uploader) = super::prepare(state, auth, headers).await?;
    let max = state.config().max_upload_bytes;
    let declared = integer(headers, UPLOAD_LENGTH)?;
    let content_length = super::content_length(headers)?;
    if let (Some(declared), Some(content_length)) = (declared, content_length)
        && declared != content_length
    {
        return Err(Failure::InconsistentLength);
    }
    if declared.or(content_length).is_some_and(|length| length > max) {
        return Err(super::too_large().into());
    }
    state.space().check_upload(declared.or(content_length).unwrap_or(0)).await?;
    let staged = super::stage(state, body, max).await?;
    if declared.is_some_and(|declared| declared != staged.size()) {
        return Err(Failure::InconsistentLength);
    }
    let ingested =
        ingest::ingest(state, staged, uploader, facts, Priority::Upload).await.map_err(Failure::Processing)?;
    Ok(finished(super::uploaded(ingested)))
}

/// Creating an upload with `Upload-Complete: ?0`: the body, often empty, is its first part.
pub(super) async fn create(state: &AppState, auth: Auth, headers: &HeaderMap, body: Body) -> Result<Response, Failure> {
    let (facts, uploader) = super::prepare(state, auth, headers).await?;
    let max = state.config().max_upload_bytes;
    let declared = integer(headers, UPLOAD_LENGTH)?;
    let content_length = super::content_length(headers)?;
    if let (Some(declared), Some(content_length)) = (declared, content_length)
        && content_length > declared
    {
        return Err(Failure::InconsistentLength);
    }
    if declared.or(content_length).is_some_and(|length| length > max) {
        return Err(super::too_large().into());
    }
    state.space().check_upload(declared.or(content_length).unwrap_or(0)).await?;
    let (id, now) = (Uuid::now_v7(), db::now());
    let upload = Upload {
        id,
        user: uploader.user,
        device: uploader.device,
        role: facts.role,
        original_filename: facts.original_filename,
        client_created_at: facts.created_at.map(OffsetDateTime::unix_timestamp),
        local_id: facts.device_local_id,
        cloud_id: facts.cloud_id,
        camera_photo: facts.camera_photo,
        library: facts.library,
        received: 0,
        length: declared,
        finished: None,
        expires_at: now + LIFETIME,
    };
    let expires_at = upload.expires_at;
    state
        .store()
        .write(move |tx| {
            db::uploads::create(tx, &upload, now)?;
            jobs::enqueue_at(tx, &Job::ExpireUpload(ExpireUpload { upload: id }), Priority::Backlog, expires_at)
        })
        .await?;
    state.jobs_queued();
    if let Err(error) = tokio::fs::File::create_new(state.storage().upload_path(id)).await {
        state.store().write(move |tx| Ok::<_, Error>(db::uploads::delete(tx, id)?)).await?;
        return Err(internal(error));
    }
    let held = state.uploads().acquire(id, true).await.map_err(|_| superseded())?;
    let (held, received) = append(state, held, id, 0, declared, body).await?;
    drop(held);
    let mut response = StatusCode::CREATED.into_response();
    let headers = response.headers_mut();
    let location = HeaderValue::try_from(format!("/api/uploads/{id}")).map_err(Error::internal)?;
    headers.insert(header::LOCATION, location);
    headers.insert(UPLOAD_COMPLETE, boolean(false));
    headers.insert(UPLOAD_OFFSET, HeaderValue::from(received));
    headers.insert(UPLOAD_LIMIT, limit(state, Some(LIFETIME))?);
    Ok(response)
}

#[utoipa::path(
    head,
    operation_id = "upload_offset",
    path = "/api/uploads/{id}",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The upload, from the `Location` of its creation")),
    responses(
        (status = NO_CONTENT, description = "Where the upload stands", headers(
            ("Upload-Offset" = u64, description = "How many bytes arrived; the next append starts here"),
            ("Upload-Complete" = String, description = "`?1` once the upload is finished"),
            ("Upload-Length" = u64, description = "The file's size, once a request gave it"),
            ("Upload-Limit" = String, description = "`max-size` in bytes and `max-age`, the seconds until the upload expires"),
        )),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`upload_not_found`: no such upload of this user and device, or it expired", body = ErrorBody),
        (status = CONFLICT, description = "`upload_superseded`: a newer request for the upload came in", body = ErrorBody),
    )
)]
pub(in crate::api) async fn offset(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    let held = take(&state, id).await?;
    let upload = load(&state, auth, id).await?;
    drop(held);
    let mut response = StatusCode::NO_CONTENT.into_response();
    let headers = response.headers_mut();
    headers.insert(UPLOAD_OFFSET, HeaderValue::from(upload.received));
    headers.insert(UPLOAD_COMPLETE, boolean(upload.finished.is_some()));
    if let Some(length) = upload.length {
        headers.insert(UPLOAD_LENGTH, HeaderValue::from(length));
    }
    headers.insert(UPLOAD_LIMIT, limit(&state, Some((upload.expires_at - db::now()).max(0)))?);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

#[utoipa::path(
    patch,
    operation_id = "append_upload",
    path = "/api/uploads/{id}",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The upload, from the `Location` of its creation"),
        ("Upload-Offset" = u64, Header, description = "Where these bytes start; must be the upload's offset"),
        ("Upload-Complete" = String, Header, description = "`?1` when these are the file's last bytes, else `?0`"),
        ("Upload-Length" = Option<u64>, Header, description = "The whole file's size, when known"),
    ),
    request_body(content = String, content_type = "application/partial-upload", description = "The next bytes of the file"),
    responses(
        (status = CREATED, description = "With `Upload-Complete: ?1`: the file is the first of a new asset", body = Uploaded),
        (status = OK, description = "With `Upload-Complete: ?1`: the file was added to an asset, or an asset the user sees has these bytes already", body = Uploaded),
        (status = NO_CONTENT, description = "The bytes are stored; `Upload-Offset` says how many there are now"),
        (status = BAD_REQUEST, description = "`invalid_upload_header`; `upload_length_mismatch` (a problem body) when lengths disagree; `invalid_request` when the body ended early, which keeps the bytes that arrived; with `Upload-Complete: ?1` also `invalid_asset_key`, `asset_key_required` or `role_mismatch`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`upload_not_found`: no such upload of this user and device, or it expired", body = ErrorBody),
        (status = CONFLICT, description = "`upload_offset_mismatch` (a problem body with `expected-offset`) or `upload_superseded`: a newer request for the upload came in", body = UploadProblem),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`: the file is larger than the server accepts; the upload is gone", body = ErrorBody),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media_type` without `Content-Type: application/partial-upload` or with a `Content-Encoding`; with `Upload-Complete: ?1` also `unsupported_media`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; what arrived is kept, go on after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(in crate::api) async fn append_to(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let offset = integer(&headers, UPLOAD_OFFSET)?.ok_or_else(|| facts::invalid(UPLOAD_OFFSET, "is required"))?;
    let complete = complete(&headers)?.ok_or_else(|| facts::invalid(UPLOAD_COMPLETE, "is required"))?;
    require_partial_upload(&headers)?;
    super::reject_content_encoding(&headers)?;
    let declared = integer(&headers, UPLOAD_LENGTH)?;
    let content_length = super::content_length(&headers)?;
    let held = take(&state, id).await?;
    let upload = load(&state, auth, id).await?;
    if let Some(answer) = upload.finished {
        return if offset != upload.received {
            Err(Failure::OffsetMismatch { expected: upload.received, provided: offset })
        } else if complete
            && body.size_hint().exact() == Some(0)
            && declared.is_none_or(|declared| declared == upload.received)
        {
            Ok(finished(answer))
        } else {
            Err(Failure::InconsistentLength)
        };
    }
    if offset != upload.received {
        return Err(Failure::OffsetMismatch { expected: upload.received, provided: offset });
    }
    let end = content_length.map(|content_length| offset.saturating_add(content_length));
    let mut length = upload.length;
    for stated in [declared, end.filter(|_| complete)].into_iter().flatten() {
        match length {
            Some(known) if known != stated => return Err(Failure::InconsistentLength),
            _ => length = Some(stated),
        }
    }
    if let (Some(length), Some(end)) = (length, end)
        && end > length
    {
        return Err(Failure::InconsistentLength);
    }
    if length.or(end).is_some_and(|size| size > state.config().max_upload_bytes) {
        discard(&state, id).await?;
        return Err(super::too_large().into());
    }
    // An upload that has all its bytes takes no more space, so it is finished even on a disk short of it.
    if content_length != Some(0) {
        state.space().check_upload(length.or(end).map_or(0, |size| size - offset)).await?;
    }
    let (held, received) = append(&state, held, id, offset, length, body).await?;
    if !complete {
        drop(held);
        let mut response = StatusCode::NO_CONTENT.into_response();
        response.headers_mut().insert(UPLOAD_COMPLETE, boolean(false));
        response.headers_mut().insert(UPLOAD_OFFSET, HeaderValue::from(received));
        return Ok(response);
    }
    if length.is_some_and(|length| length != received) {
        return Err(Failure::InconsistentLength);
    }
    finish(&state, held, upload).await
}

#[utoipa::path(
    delete,
    operation_id = "cancel_upload",
    path = "/api/uploads/{id}",
    tag = "uploads",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The upload")),
    responses(
        (status = NO_CONTENT, description = "The upload and its bytes are gone; a request still writing to it is stopped"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`upload_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`upload_superseded`: a newer request for the upload came in", body = ErrorBody),
    )
)]
pub(in crate::api) async fn cancel(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    let held = take(&state, id).await?;
    load(&state, auth, id).await?;
    discard(&state, id).await?;
    drop(held);
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[utoipa::path(
    options,
    operation_id = "upload_options",
    path = "/api/uploads",
    tag = "uploads",
    responses(
        (status = NO_CONTENT, description = "Uploads can be resumed; needs no sign-in", headers(
            ("Upload-Limit" = String, description = "`max-size`: the largest file in bytes"),
        )),
    )
)]
pub(in crate::api) async fn options(State(state): State<AppState>) -> Result<Response, Failure> {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(header::ALLOW, HeaderValue::from_static("OPTIONS, POST"));
    response.headers_mut().insert(UPLOAD_LIMIT, limit(&state, None)?);
    Ok(response)
}

/// The `Upload-Limit` header: the size limit and, for an upload, the seconds until it expires.
fn limit(state: &AppState, max_age: Option<i64>) -> Result<HeaderValue, Error> {
    let max_size = state.config().max_upload_bytes;
    let value = match max_age {
        Some(max_age) => format!("max-size={max_size}, max-age={max_age}"),
        None => format!("max-size={max_size}"),
    };
    HeaderValue::try_from(value).map_err(Error::internal)
}

fn require_partial_upload(headers: &HeaderMap) -> Result<(), Error> {
    let content_type = facts::single(headers, header::CONTENT_TYPE.as_str())?.map(str::trim);
    if content_type.is_some_and(|content_type| content_type.eq_ignore_ascii_case(PARTIAL_UPLOAD)) {
        Ok(())
    } else {
        Err(Error::client(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
            "an append is sent as application/partial-upload",
        ))
    }
}

fn superseded() -> Failure {
    Error::conflict("upload_superseded", "a newer request for the upload came in").into()
}

fn not_found() -> Error {
    Error::not_found("upload_not_found")
}

/// Waits for the upload, taking it over from an older request.
async fn take(state: &AppState, id: Uuid) -> Result<Held, Failure> {
    state.uploads().acquire(id, true).await.map_err(|_| superseded())
}

/// The upload, if it is the requester's own and has not expired.
async fn load(state: &AppState, auth: Auth, id: Uuid) -> Result<Upload, Error> {
    let upload = state.store().read(move |conn| Ok::<_, Error>(db::uploads::find(conn, id)?)).await?;
    upload
        .filter(|upload| upload.user == auth.user && upload.device == auth.device() && upload.expires_at > db::now())
        .ok_or_else(not_found)
}

async fn discard(state: &AppState, id: Uuid) -> Result<(), Failure> {
    Ok(uploads::discard(state, id).await?)
}

/// Appends the body at `from` and records how far it got, also when the client went away or a newer request took
/// over. Runs as its own task, so a request dropped with its connection still records what arrived.
async fn append(
    state: &AppState,
    held: Held,
    id: Uuid,
    from: u64,
    length: Option<u64>,
    body: Body,
) -> Result<(Held, u64), Failure> {
    tokio::spawn(write(state.clone(), held, id, from, length, body)).await.map_err(Error::internal)?
}

async fn write(
    state: AppState,
    mut held: Held,
    id: Uuid,
    from: u64,
    length: Option<u64>,
    body: Body,
) -> Result<(Held, u64), Failure> {
    let max = state.config().max_upload_bytes;
    let mut file = match tokio::fs::OpenOptions::new().write(true).open(state.storage().upload_path(id)).await {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(lost(&state, id).await),
        Err(error) => return Err(internal(error)),
    };
    if file.metadata().await.map_err(internal)?.len() < from {
        drop(file);
        return Err(lost(&state, id).await);
    }
    // Bytes beyond the recorded offset come from a request that stopped before it could record them.
    file.set_len(from).await.map_err(internal)?;
    file.seek(SeekFrom::Start(from)).await.map_err(internal)?;
    let mut reader = BodyReader::new(body);
    let mut buffer = vec![0; CHUNK];
    let (mut received, mut checked_at) = (from, from);
    let stopped = loop {
        let read = tokio::select! {
            biased;
            () = held.superseded() => break Some(superseded()),
            read = reader.read(&mut buffer) => read,
        };
        let count = match read {
            Ok(0) => break None,
            Ok(count) => u64::try_from(count).map_err(Error::internal)?,
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                break Some(Error::invalid_request("the request body ended early").into());
            }
            Err(error) => return Err(internal(error)),
        };
        let next = received.saturating_add(count);
        if length.is_some_and(|length| next > length) || next > max {
            drop(file);
            discard(&state, id).await?;
            return Err(if next > max { super::too_large().into() } else { Failure::InconsistentLength });
        }
        if next - checked_at >= RECHECK {
            checked_at = next;
            if let Err(full) = state.space().check_upload(0).await {
                break Some(full.into());
            }
        }
        file.write_all(&buffer[..usize::try_from(count).map_err(Error::internal)?]).await.map_err(internal)?;
        received = next;
    };
    file.flush().await.map_err(internal)?;
    file.sync_data().await.map_err(internal)?;
    let expires_at = db::now() + LIFETIME;
    state.store().write(move |tx| Ok::<_, Error>(db::uploads::record(tx, id, received, length, expires_at)?)).await?;
    match stopped {
        None => Ok((held, received)),
        Some(failure) => Err(failure),
    }
}

/// The upload's file is gone, so its row goes too and the client starts over.
async fn lost(state: &AppState, id: Uuid) -> Failure {
    match state.store().write(move |tx| Ok::<_, Error>(db::uploads::delete(tx, id)?)).await {
        Ok(()) => not_found().into(),
        Err(error) => error.into(),
    }
}

/// Adds the complete file to the library and keeps the answer for a client that asks again.
async fn finish(state: &AppState, held: Held, upload: Upload) -> Result<Response, Failure> {
    let path = state.storage().upload_path(upload.id);
    let staged = match state.storage().adopt(&path).await {
        Ok(staged) => staged,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(lost(state, upload.id).await),
        Err(error) => return Err(internal(error)),
    };
    let id = upload.id;
    let uploader = Uploader { user: upload.user, device: upload.device };
    let facts = client_facts(upload)?;
    match ingest::ingest(state, staged, uploader, facts, Priority::Upload).await {
        Ok(ingested) => {
            let answer = super::uploaded(ingested);
            let expires_at = db::now() + LIFETIME;
            state.store().write(move |tx| Ok::<_, Error>(db::uploads::finish(tx, id, answer, expires_at)?)).await?;
            drop(held);
            Ok(finished(answer))
        }
        Err(error) => {
            state.store().write(move |tx| Ok::<_, Error>(db::uploads::delete(tx, id)?)).await?;
            Err(Failure::Processing(error))
        }
    }
}

fn client_facts(upload: Upload) -> Result<ClientFacts, Error> {
    Ok(ClientFacts {
        role: upload.role,
        original_filename: upload.original_filename,
        created_at: upload
            .client_created_at
            .map(OffsetDateTime::from_unix_timestamp)
            .transpose()
            .map_err(Error::internal)?,
        device_local_id: upload.local_id,
        cloud_id: upload.cloud_id,
        immich: None,
        camera_photo: upload.camera_photo,
        library: upload.library,
    })
}

/// The answer to a finished upload, as a plain upload gives it, with `Upload-Complete: ?1`.
fn finished(answer: Uploaded) -> Response {
    let mut response = (super::status(answer.outcome), axum::Json(answer)).into_response();
    response.headers_mut().insert(UPLOAD_COMPLETE, boolean(true));
    response
}
