//! What guests send through a link that lets them add: resumable uploads as in `/api/uploads`, into a place of their
//! own. Every request goes through the link again, so one that ended takes nothing more, and no answer tells what is in
//! the library or became of a file.

use std::net::IpAddr;
use std::time::Instant;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, GuestBatchCreate, GuestBatchCreated, GuestFileReceived, UploadProblem};
use time::OffsetDateTime;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::public;
use super::uploads::receive::{self, Append, Destination, Failure, Sender};
use super::uploads::{facts, reject_content_encoding};
use crate::db::album_links::Live;
use crate::db::guests::{ARRIVAL, Arrival, NewFile};
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::guests::limits::{self, Begun};
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{auth, db, guests, ingest, validate};

#[cfg(test)]
pub(crate) mod tests;

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(begin)).routes(routes!(add)).routes(routes!(offset, append_to, cancel))
}

#[utoipa::path(
    post,
    operation_id = "begin_guest_batch",
    path = "/api/public/links/{token}/batches",
    tag = "links",
    security((), ("link" = [])),
    params(("token" = String, Path, description = "The link's token")),
    request_body = GuestBatchCreate,
    responses(
        (status = CREATED, description = "A batch to add files to", body = GuestBatchCreated),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_guest_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`adding_not_allowed` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`link_full`: the server holds as much from guests as it takes until the owner decided", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn begin(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Path(token): Path<String>,
    Json(body): Json<GuestBatchCreate>,
) -> Result<(StatusCode, axum::Json<GuestBatchCreated>), Error> {
    let link = open(&state, &token, &headers, client).await?;
    let name = validate::guest_name(&body.name)?;
    state.guests().pace.count(client, Begun::Batch, Instant::now())?;
    let (id, now) = (Uuid::new_v4(), db::now());
    state
        .store()
        .write(move |tx| {
            limits::check_batch(tx, link.id)?;
            Ok::<_, Error>(db::guests::create_batch(tx, id, &link, &name, now)?)
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(GuestBatchCreated { id })))
}

#[utoipa::path(
    post,
    operation_id = "add_guest_file",
    path = "/api/public/links/{token}/batches/{batch}/files",
    tag = "links",
    security((), ("link" = [])),
    params(
        ("token" = String, Path, description = "The link's token"),
        ("batch" = Uuid, Path, description = "The guest's batch"),
        ("Elea-Filename" = String, Header, description = "The name of the file, percent-encoded UTF-8"),
        ("Elea-Created" = Option<String>, Header, description = "When the file was last changed, RFC 3339"),
        ("Upload-Complete" = String, Header, description = "`?1` when the body is the whole file, `?0` when the rest is appended"),
        ("Upload-Length" = Option<u64>, Header, description = "The whole file's size; needed with `Upload-Complete: ?0`"),
    ),
    request_body(content = String, content_type = "application/octet-stream", description = "The file, or its first part, usually none"),
    responses(
        (status = CREATED, description = "With `Upload-Complete: ?1`: the file arrived. Otherwise an empty answer: `Location` is the file to append to, `Upload-Offset` how many bytes it holds", body = GuestFileReceived),
        (status = BAD_REQUEST, description = "`invalid_upload_header`, `upload_length_mismatch` (a problem body), or `invalid_request` when the body ended early", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`adding_not_allowed`, also when the link ends meanwhile, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found` or `guest_batch_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`link_full`: the server holds as much from guests as it takes until the owner decided", body = ErrorBody),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`: larger than `adding.maxFileBytes` of the link", body = ErrorBody),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media` when the file is not a photo or video guests can send, told from its bytes; `unsupported_media_type` for a `Content-Encoding`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; try again after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn add(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Path((token, batch)): Path<(String, Uuid)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let link = open(&state, &token, &headers, client).await?;
    check_batch(&state, &link, batch).await?;
    let complete = receive::stated_complete(&headers)?;
    let filename = ingest::filename(&validate::plain(&facts::filename(&headers)?))
        .ok_or_else(|| facts::invalid(facts::FILENAME, "names nothing"))?;
    let modified_at = facts::created(&headers)?.map(OffsetDateTime::unix_timestamp);
    reject_content_encoding(&headers)?;
    let length = receive::announced(&state, &headers, complete, Sender::Guest)
        .await?
        .ok_or_else(|| Error::bad_request("invalid_upload_header", "the size of the file is missing"))?;
    if length == 0 {
        return Err(guests::unsupported().into());
    }
    let _door = state.guests().doors.open(client)?;
    state.guests().pace.count(client, Begun::File, Instant::now())?;
    let (file, now) = (Uuid::now_v7(), db::now());
    state.storage().begin(&state.storage().guest_path(file)).await?;
    let to = Destination::Guest(file);
    let held = to.take(&state).await?;
    let added = state
        .store()
        .write(move |tx| {
            limits::check_file(tx, link.id, length)?;
            let new = NewFile { id: file, batch, filename: &filename, modified_at, length };
            Ok::<_, Error>(db::guests::add_file(tx, &new, now)?)
        })
        .await;
    if let Err(error) = added {
        guests::remove(&state, &[file]).await;
        return Err(error.into());
    }
    let received = receive::append(&state, held, to, 0, Some(length), body).await;
    if !complete {
        let (held, received) = received?;
        drop(held);
        let address = format!("/api/public/links/{token}/batches/{batch}/files/{file}");
        return receive::created(&state, Sender::Guest, &address, received, ARRIVAL);
    }
    // The client learns no address to go on at, so a file that did not arrive whole is as if it never came.
    let failure = match received {
        Ok((held, received)) if received == length => {
            guests::finish(&state, file).await?;
            drop(held);
            return Ok(receive::finished(StatusCode::CREATED, &GuestFileReceived { bytes: length }));
        }
        Ok(_) => Failure::InconsistentLength,
        Err(failure) => failure,
    };
    to.discard(&state).await?;
    Err(failure)
}

#[utoipa::path(
    head,
    operation_id = "guest_file_offset",
    path = "/api/public/links/{token}/batches/{batch}/files/{file}",
    tag = "links",
    security((), ("link" = [])),
    params(
        ("token" = String, Path, description = "The link's token"),
        ("batch" = Uuid, Path, description = "The guest's batch"),
        ("file" = Uuid, Path, description = "The file"),
    ),
    responses(
        (status = NO_CONTENT, description = "Where the upload stands", headers(
            ("Upload-Offset" = u64, description = "How many bytes arrived; the next append starts here"),
            ("Upload-Complete" = String, description = "`?1` once the file is whole"),
            ("Upload-Length" = u64, description = "The file's size"),
            ("Upload-Limit" = String, description = "`max-size` in bytes and `max-age`, the seconds the file waits for its next bytes"),
        )),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`adding_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`, `guest_batch_not_found` or `guest_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`upload_superseded`: a newer request for the file came in", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn offset(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Path((token, batch, file)): Path<(String, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let link = open(&state, &token, &headers, client).await?;
    check_batch(&state, &link, batch).await?;
    load(&state, batch, file).await?;
    drop(Destination::Guest(file).take(&state).await?);
    let Arrival { received, length, is_complete } = load(&state, batch, file).await?;
    receive::standing(&state, Sender::Guest, received, Some(length), is_complete, ARRIVAL)
}

#[utoipa::path(
    patch,
    operation_id = "append_guest_file",
    path = "/api/public/links/{token}/batches/{batch}/files/{file}",
    tag = "links",
    security((), ("link" = [])),
    params(
        ("token" = String, Path, description = "The link's token"),
        ("batch" = Uuid, Path, description = "The guest's batch"),
        ("file" = Uuid, Path, description = "The file"),
        ("Upload-Offset" = u64, Header, description = "Where these bytes start; must be the file's offset"),
        ("Upload-Complete" = String, Header, description = "`?1` when these are the file's last bytes, else `?0`"),
        ("Upload-Length" = Option<u64>, Header, description = "The whole file's size"),
    ),
    request_body(content = String, content_type = "application/partial-upload", description = "The next bytes of the file"),
    responses(
        (status = CREATED, description = "With `Upload-Complete: ?1`: the file arrived whole", body = GuestFileReceived),
        (status = NO_CONTENT, description = "The bytes are stored; `Upload-Offset` says how many there are now"),
        (status = BAD_REQUEST, description = "`invalid_upload_header`; `upload_length_mismatch` (a problem body) when lengths disagree; `invalid_request` when the body ended early or came too slowly, which keeps the bytes that arrived", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`adding_not_allowed`, also when the link ends meanwhile, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`, `guest_batch_not_found` or `guest_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`upload_offset_mismatch` (a problem body with `expected-offset`) or `upload_superseded`: a newer request for the file came in", body = UploadProblem),
        (status = UNSUPPORTED_MEDIA_TYPE, description = "`unsupported_media` when the file is not a photo or video guests can send, told from its bytes; `unsupported_media_type` without `Content-Type: application/partial-upload` or with a `Content-Encoding`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server; what arrived is kept, go on after `Retry-After` seconds; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
pub(super) async fn append_to(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Path((token, batch, file)): Path<(String, Uuid, Uuid)>,
    headers: HeaderMap,
    body: Body,
) -> Result<Response, Failure> {
    let link = open(&state, &token, &headers, client).await?;
    check_batch(&state, &link, batch).await?;
    let append = Append::read(&headers)?;
    load(&state, batch, file).await?;
    let _door = state.guests().doors.open(client)?;
    let to = Destination::Guest(file);
    let held = to.take(&state).await?;
    let Arrival { received, length, is_complete } = load(&state, batch, file).await?;
    let answer = GuestFileReceived { bytes: length };
    if is_complete {
        append.repeats(received, &body)?;
        return Ok(receive::finished(StatusCode::CREATED, &answer));
    }
    let (held, received) = append.store(&state, held, to, received, Some(length), body).await?;
    if !append.complete {
        drop(held);
        return Ok(receive::stored(received));
    }
    guests::finish(&state, file).await?;
    drop(held);
    Ok(receive::finished(StatusCode::CREATED, &answer))
}

#[utoipa::path(
    delete,
    operation_id = "cancel_guest_file",
    path = "/api/public/links/{token}/batches/{batch}/files/{file}",
    tag = "links",
    security((), ("link" = [])),
    params(
        ("token" = String, Path, description = "The link's token"),
        ("batch" = Uuid, Path, description = "The guest's batch"),
        ("file" = Uuid, Path, description = "A file that did not arrive whole yet"),
    ),
    responses(
        (status = NO_CONTENT, description = "What arrived is deleted; a request still writing to it is stopped"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`link_password_required`", body = ErrorBody),
        (status = FORBIDDEN, description = "`adding_not_allowed` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`link_not_found`, `guest_batch_not_found` or `guest_file_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`guest_file_sent` once it arrived, or `upload_superseded`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`", body = ErrorBody),
    )
)]
pub(super) async fn cancel(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Path((token, batch, file)): Path<(String, Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let link = open(&state, &token, &headers, client).await?;
    check_batch(&state, &link, batch).await?;
    load(&state, batch, file).await?;
    let to = Destination::Guest(file);
    let held = to.take(&state).await?;
    if load(&state, batch, file).await?.is_complete {
        return Err(Error::conflict("guest_file_sent", "the file arrived and is the owner's to decide about").into());
    }
    to.discard(&state).await?;
    drop(held);
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// The link a token opens, if guests may add through it and the request comes from the page.
async fn open(state: &AppState, token: &str, headers: &HeaderMap, client: IpAddr) -> Result<Live, Error> {
    if auth::is_cross_site(headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let link = public::open(state, token, headers, client).await?;
    if link.adds { Ok(link) } else { Err(guests::not_allowed()) }
}

async fn check_batch(state: &AppState, link: &Live, batch: Uuid) -> Result<(), Error> {
    let link = link.id;
    let known = state.store().read(move |conn| Ok::<_, Error>(db::guests::is_of_link(conn, link, batch)?)).await?;
    if known { Ok(()) } else { Err(Error::not_found("guest_batch_not_found")) }
}

async fn load(state: &AppState, batch: Uuid, file: Uuid) -> Result<Arrival, Error> {
    let now = db::now();
    state
        .store()
        .read(move |conn| {
            db::guests::arrival(conn, batch, file, now)?.ok_or_else(|| Destination::Guest(file).not_found())
        })
        .await
}
