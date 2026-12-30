//! Resumable uploads after draft-ietf-httpbis-resumable-upload, in its wire format since `Upload-Complete` and
//! `application/partial-upload`: creation through `POST /api/uploads` with `Upload-Complete`, the offset with HEAD,
//! appending with PATCH and cancelling with DELETE. hyper cannot send the interim `104 (Upload Resumption Supported)`,
//! so a client learns an upload's address only from creating it with `Upload-Complete: ?0` (see `docs/uploads.md`).

use std::io;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, UploadProblem, Uploaded};
use time::OffsetDateTime;
use uuid::Uuid;

use super::receive::{self, Append, Destination, Failure, Sender};
use crate::auth::Auth;
use crate::db;
use crate::db::uploads::Upload;
use crate::error::Error;
use crate::extract::Path;
use crate::ingest::{self, ClientFacts, Uploader};
use crate::jobs::{self, ExpireUpload, Job, Priority};
use crate::state::AppState;
use crate::uploads::{Held, LIFETIME};

/// Uploading a whole file in one request that says so: a plain upload that answers with `Upload-Complete: ?1`.
pub(super) async fn whole(state: &AppState, auth: Auth, headers: &HeaderMap, body: Body) -> Result<Response, Failure> {
    let (facts, uploader) = super::prepare(state, auth, headers).await?;
    let sender = Sender::of(facts.role);
    let length = receive::announced(state, headers, true, sender).await?;
    let staged = super::stage(state, body, sender.max_bytes(state)).await?;
    if length.is_some_and(|length| length != staged.size()) {
        return Err(Failure::InconsistentLength);
    }
    let ingested =
        ingest::ingest(state, staged, uploader, facts, Priority::Upload).await.map_err(Failure::Processing)?;
    Ok(finished(super::uploaded(ingested)))
}

/// Creating an upload with `Upload-Complete: ?0`: the body, often empty, is its first part.
pub(super) async fn create(state: &AppState, auth: Auth, headers: &HeaderMap, body: Body) -> Result<Response, Failure> {
    let (facts, uploader) = super::prepare(state, auth, headers).await?;
    let sender = Sender::of(facts.role);
    let length = receive::announced(state, headers, false, sender).await?;
    state.storage().reach().visit().await?;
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
        length,
        finished: None,
        expires_at: now + LIFETIME,
    };
    let (to, expires_at) = (Destination::of(&upload), upload.expires_at);
    state
        .store()
        .write(move |tx| {
            db::uploads::create(tx, &upload, now)?;
            jobs::enqueue_at(tx, &Job::ExpireUpload(ExpireUpload { upload: id }), Priority::Backlog, expires_at)
        })
        .await?;
    state.jobs_queued();
    if let Err(error) = state.storage().begin(&state.storage().upload_path(id)).await {
        state.store().write(move |tx| Ok::<_, Error>(db::uploads::delete(tx, id)?)).await?;
        return Err(error.into());
    }
    let held = to.take(state).await?;
    let (held, received) = receive::append(state, held, to, 0, length, body).await?;
    drop(held);
    receive::created(state, sender, &format!("/api/uploads/{id}"), received, LIFETIME)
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
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(in crate::api) async fn offset(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<Response, Failure> {
    let held = Destination::Library(id).take(&state).await?;
    let upload = load(&state, auth, id).await?;
    drop(held);
    let max_age = upload.expires_at - db::now();
    receive::standing(
        &state,
        Sender::of(upload.role),
        upload.received,
        upload.length,
        upload.finished.is_some(),
        max_age,
    )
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
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; what arrived is kept, go on after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(in crate::api) async fn append_to(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let append = Append::read(&headers)?;
    let held = Destination::Library(id).take(&state).await?;
    let upload = load(&state, auth, id).await?;
    if let Some(answer) = upload.finished {
        append.repeats(upload.received, &body)?;
        return Ok(finished(answer));
    }
    let (held, received) =
        append.store(&state, held, Destination::of(&upload), upload.received, upload.length, body).await?;
    if !append.complete {
        drop(held);
        return Ok(receive::stored(received));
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
    let to = Destination::Library(id);
    let held = to.take(&state).await?;
    load(&state, auth, id).await?;
    to.discard(&state).await?;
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
    response.headers_mut().insert("upload-limit", receive::limit(&state, Sender::User, None)?);
    Ok(response)
}

/// The upload, if it is the requester's own and has not expired.
async fn load(state: &AppState, auth: Auth, id: Uuid) -> Result<Upload, Error> {
    let upload = state.store().read(move |conn| Ok::<_, Error>(db::uploads::find(conn, id)?)).await?;
    upload
        .filter(|upload| upload.user == auth.user && upload.device == auth.device() && upload.expires_at > db::now())
        .ok_or_else(|| Destination::Library(id).not_found())
}

/// Adds the complete file to the library and keeps the answer for a client that asks again.
async fn finish(state: &AppState, held: Held, upload: Upload) -> Result<Response, Failure> {
    let path = state.storage().upload_path(upload.id);
    let visit = state.storage().reach().visit().await?;
    let staged = match state.storage().adopt(&path).await {
        Ok(staged) => staged,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(receive::lost(state, Destination::Library(upload.id), visit).await);
        }
        Err(error) => return Err(error.into()),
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

/// The answer to a finished upload, as a plain upload gives it.
fn finished(answer: Uploaded) -> Response {
    receive::finished(super::status(answer.outcome), &answer)
}
