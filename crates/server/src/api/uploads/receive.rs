//! The wire format of resumable uploads and the bytes behind it, shared by the uploads into the library, those of
//! an import and those of guests.

use std::io;
use std::io::SeekFrom;
use std::path::PathBuf;
use std::time::Instant;

use axum::body::{Body, HttpBody};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ResourceRole, UploadProblem};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use uuid::Uuid;

use super::body::BodyReader;
use super::facts;
use crate::db;
use crate::db::uploads::Upload;
use crate::error::Error;
use crate::guests;
use crate::imports;
use crate::ingest;
use crate::originals::reach::{Away, Visit};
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

/// Where the bytes of a resumable upload collect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::api) enum Destination {
    /// An upload of a photo or video, by its id.
    Library(Uuid),
    /// An upload of an `.xmp` file, by its id.
    Sidecar(Uuid),
    /// A file an import reads.
    Import { import: Uuid, file: Uuid },
    /// What a guest sends through a link.
    Guest(Uuid),
}

/// Who sends a file, which decides how much of it is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::api) enum Sender {
    User,
    /// A user who sends an `.xmp` file, which holds nothing but text.
    UserOfSidecar,
    Guest,
}

impl Sender {
    pub(in crate::api) fn of(role: ResourceRole) -> Self {
        if role == ResourceRole::Sidecar { Self::UserOfSidecar } else { Self::User }
    }

    pub(in crate::api) fn max_bytes(self, state: &AppState) -> u64 {
        let max = state.config().max_upload_bytes;
        match self {
            Self::User => max,
            Self::UserOfSidecar => max.min(ingest::MAX_SIDECAR),
            Self::Guest => max.min(guests::MAX_FILE),
        }
    }

    async fn check_space(self, state: &AppState, bytes: u64) -> Result<(), Error> {
        match self {
            Self::User | Self::UserOfSidecar => state.space().check_upload(bytes).await,
            Self::Guest => state.space().check_guest_upload(bytes).await,
        }
    }
}

impl Destination {
    pub(in crate::api) fn of(upload: &Upload) -> Self {
        if upload.role == ResourceRole::Sidecar { Self::Sidecar(upload.id) } else { Self::Library(upload.id) }
    }

    fn path(self, state: &AppState) -> PathBuf {
        match self {
            Self::Library(id) | Self::Sidecar(id) => state.storage().upload_path(id),
            Self::Import { import, file } => state.storage().import_path(import, file),
            Self::Guest(file) => state.storage().guest_path(file),
        }
    }

    fn sender(self) -> Sender {
        match self {
            Self::Library(_) | Self::Import { .. } => Sender::User,
            Self::Sidecar(_) => Sender::UserOfSidecar,
            Self::Guest(_) => Sender::Guest,
        }
    }

    pub(in crate::api) fn not_found(self) -> Error {
        Error::not_found(match self {
            Self::Library(_) | Self::Sidecar(_) => "upload_not_found",
            Self::Import { .. } => "import_file_not_found",
            Self::Guest(_) => "guest_file_not_found",
        })
    }

    /// Waits for the upload, taking it over from an older request.
    pub(in crate::api) async fn take(self, state: &AppState) -> Result<Held, Failure> {
        let (Self::Library(id) | Self::Sidecar(id) | Self::Import { file: id, .. } | Self::Guest(id)) = self;
        state.uploads().acquire(id, true).await.map_err(|_| superseded())
    }

    async fn record(self, state: &AppState, received: u64, length: Option<u64>) -> Result<(), Error> {
        let now = db::now();
        state
            .store()
            .write(move |tx| {
                match self {
                    Self::Library(id) | Self::Sidecar(id) => {
                        db::uploads::record(tx, id, received, length, now + LIFETIME)?;
                    }
                    Self::Import { import, file } => db::imports::record_received(tx, import, file, received, now)?,
                    Self::Guest(file) => db::guests::record_received(tx, file, received, now)?,
                }
                Ok(())
            })
            .await
    }

    /// Removes the upload with its bytes; the caller holds it.
    pub(in crate::api) async fn discard(self, state: &AppState) -> Result<(), Error> {
        match self {
            Self::Library(id) | Self::Sidecar(id) => uploads::discard(state, id).await,
            Self::Import { import, file } => imports::discard_file(state, import, file).await,
            Self::Guest(file) => guests::discard(state, file).await,
        }
    }

    /// Completes when a guest may not go on, because the link ended meanwhile. Others are never asked.
    async fn closed(self, state: &AppState) -> Failure {
        match self {
            Self::Library(_) | Self::Sidecar(_) | Self::Import { .. } => std::future::pending().await,
            Self::Guest(file) => Failure::Request(guests::closed(state, file).await),
        }
    }

    /// Completes when a guest sent nothing for so long that they are taken to be gone.
    async fn falls_silent(self) {
        match self.sender() {
            Sender::User | Sender::UserOfSidecar => std::future::pending().await,
            Sender::Guest => tokio::time::sleep(guests::PATIENCE).await,
        }
    }

    /// Whether bytes come so slowly that a guest only holds the connection.
    fn stalls(self, received: u64, since: Instant) -> bool {
        self.sender() == Sender::Guest && guests::stalls(received, since.elapsed())
    }
}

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

impl From<Away> for Failure {
    fn from(away: Away) -> Self {
        Self::Request(away.into())
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Request(Error::internal(error))
    }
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

fn too_slow() -> Failure {
    Error::invalid_request("the request body came too slowly").into()
}

fn superseded() -> Failure {
    Error::conflict("upload_superseded", "a newer request for the upload came in").into()
}

/// The `Upload-Complete` header: absent for a plain upload.
pub(in crate::api) fn complete(headers: &HeaderMap) -> Result<Option<bool>, Error> {
    facts::single(headers, UPLOAD_COMPLETE)?.map(|value| facts::boolean(UPLOAD_COMPLETE, value)).transpose()
}

/// `Upload-Complete` where the request must say it.
pub(in crate::api) fn stated_complete(headers: &HeaderMap) -> Result<bool, Error> {
    complete(headers)?.ok_or_else(|| facts::invalid(UPLOAD_COMPLETE, "is required"))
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

/// The size of a new upload's file as its request states it, checked against the limit and the free space. `whole`
/// says that the body is all of it.
pub(in crate::api) async fn announced(
    state: &AppState,
    headers: &HeaderMap,
    whole: bool,
    sender: Sender,
) -> Result<Option<u64>, Failure> {
    let declared = integer(headers, UPLOAD_LENGTH)?;
    let content_length = super::content_length(headers)?;
    if let (Some(declared), Some(content_length)) = (declared, content_length)
        && if whole { declared != content_length } else { content_length > declared }
    {
        return Err(Failure::InconsistentLength);
    }
    let least = declared.or(content_length);
    if least.is_some_and(|length| length > sender.max_bytes(state)) {
        return Err(super::too_large().into());
    }
    sender.check_space(state, least.unwrap_or(0)).await?;
    Ok(if whole { least } else { declared })
}

/// What a PATCH request says about the bytes it appends.
#[derive(Debug)]
pub(in crate::api) struct Append {
    offset: u64,
    pub(in crate::api) complete: bool,
    declared: Option<u64>,
    content_length: Option<u64>,
}

impl Append {
    pub(in crate::api) fn read(headers: &HeaderMap) -> Result<Self, Error> {
        let offset = integer(headers, UPLOAD_OFFSET)?.ok_or_else(|| facts::invalid(UPLOAD_OFFSET, "is required"))?;
        let complete = stated_complete(headers)?;
        require_partial_upload(headers)?;
        super::reject_content_encoding(headers)?;
        let declared = integer(headers, UPLOAD_LENGTH)?;
        Ok(Self { offset, complete, declared, content_length: super::content_length(headers)? })
    }

    /// Checks the request that asks for the answer of an upload finished with `received` bytes again.
    pub(in crate::api) fn repeats(&self, received: u64, body: &Body) -> Result<(), Failure> {
        if self.offset != received {
            Err(Failure::OffsetMismatch { expected: received, provided: self.offset })
        } else if self.complete
            && body.size_hint().exact() == Some(0)
            && self.declared.is_none_or(|declared| declared == received)
        {
            Ok(())
        } else {
            Err(Failure::InconsistentLength)
        }
    }

    /// Stores the body behind the `received` bytes of an upload whose `length` may be known by now. Returns how many
    /// bytes there are then.
    pub(in crate::api) async fn store(
        &self,
        state: &AppState,
        held: Held,
        to: Destination,
        received: u64,
        mut length: Option<u64>,
        body: Body,
    ) -> Result<(Held, u64), Failure> {
        let offset = self.offset;
        if offset != received {
            return Err(Failure::OffsetMismatch { expected: received, provided: offset });
        }
        let end = self.content_length.map(|content_length| offset.saturating_add(content_length));
        for stated in [self.declared, end.filter(|_| self.complete)].into_iter().flatten() {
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
        if length.or(end).is_some_and(|size| size > to.sender().max_bytes(state)) {
            to.discard(state).await?;
            return Err(super::too_large().into());
        }
        // An upload that has all its bytes takes no more space, so it is finished even on a disk short of it.
        if self.content_length != Some(0) {
            to.sender().check_space(state, length.or(end).map_or(0, |size| size - offset)).await?;
        }
        let (held, received) = append(state, held, to, offset, length, body).await?;
        if self.complete && length.is_some_and(|length| length != received) {
            return Err(Failure::InconsistentLength);
        }
        Ok((held, received))
    }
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

/// Appends the body at `from` and records how far it got, also when the client went away or a newer request took
/// over. Runs as its own task, so a request dropped with its connection still records what arrived.
pub(in crate::api) async fn append(
    state: &AppState,
    held: Held,
    to: Destination,
    from: u64,
    length: Option<u64>,
    body: Body,
) -> Result<(Held, u64), Failure> {
    let state = state.clone();
    let written = async move { state.storage().reach().using(write(&state, held, to, from, length, body)).await };
    tokio::spawn(written).await.map_err(Error::internal)?
}

async fn write(
    state: &AppState,
    mut held: Held,
    to: Destination,
    from: u64,
    length: Option<u64>,
    body: Body,
) -> Result<(Held, u64), Failure> {
    let max = to.sender().max_bytes(state);
    let reach = state.storage().reach();
    let visit = reach.visit().await?;
    let mut file = match tokio::fs::OpenOptions::new().write(true).open(to.path(state)).await {
        Ok(file) => reach.aside(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(lost(state, to, visit).await),
        Err(error) => return Err(error.into()),
    };
    if file.metadata().await?.len() < from {
        drop(file);
        return Err(lost(state, to, visit).await);
    }
    // Bytes beyond the recorded offset come from a request that stopped before it could record them.
    file.set_len(from).await?;
    file.seek(SeekFrom::Start(from)).await?;
    let mut reader = BodyReader::new(body);
    let mut buffer = vec![0; CHUNK];
    let (mut received, mut checked_at) = (from, from);
    let begun = Instant::now();
    let closed = to.closed(state);
    tokio::pin!(closed);
    let stopped = loop {
        let read = tokio::select! {
            biased;
            () = held.superseded() => break Some(superseded()),
            failure = &mut closed => {
                drop(file);
                to.discard(state).await?;
                return Err(failure);
            }
            () = to.falls_silent() => break Some(too_slow()),
            read = reader.read(&mut buffer) => read,
        };
        let count = match read {
            Ok(0) => break None,
            Ok(count) => u64::try_from(count).map_err(Error::internal)?,
            Err(error) if error.kind() == io::ErrorKind::ConnectionAborted => {
                break Some(Error::invalid_request("the request body ended early").into());
            }
            Err(error) => return Err(error.into()),
        };
        let next = received.saturating_add(count);
        if length.is_some_and(|length| next > length) || next > max {
            drop(file);
            to.discard(state).await?;
            return Err(if next > max { super::too_large().into() } else { Failure::InconsistentLength });
        }
        if next - checked_at >= RECHECK {
            checked_at = next;
            if let Err(full) = to.sender().check_space(state, 0).await {
                break Some(full.into());
            }
        }
        file.write_all(&buffer[..usize::try_from(count).map_err(Error::internal)?]).await?;
        received = next;
        if to.stalls(received - from, begun) {
            break Some(too_slow());
        }
    };
    file.flush().await?;
    file.sync_data().await?;
    to.record(state, received, length).await?;
    match stopped {
        None => Ok((held, received)),
        Some(failure) => Err(failure),
    }
}

/// The upload's file is gone, as it turned out since `visit`, so its row goes too and the client starts over.
pub(in crate::api) async fn lost(state: &AppState, to: Destination, visit: Visit) -> Failure {
    let gone = async {
        state.storage().reach().still(visit).await?;
        to.discard(state).await
    };
    match gone.await {
        Ok(()) => to.not_found().into(),
        Err(error) => error.into(),
    }
}

/// The `Upload-Limit` header: the size limit and, for an upload, the seconds until it expires.
pub(in crate::api) fn limit(state: &AppState, sender: Sender, max_age: Option<i64>) -> Result<HeaderValue, Error> {
    let max_size = sender.max_bytes(state);
    let value = match max_age {
        Some(max_age) => format!("max-size={max_size}, max-age={}", max_age.max(0)),
        None => format!("max-size={max_size}"),
    };
    HeaderValue::try_from(value).map_err(Error::internal)
}

/// The answer to creating an upload that is not whole yet; `address` is where it goes on.
pub(in crate::api) fn created(
    state: &AppState,
    sender: Sender,
    address: &str,
    received: u64,
    max_age: i64,
) -> Result<Response, Failure> {
    let mut response = StatusCode::CREATED.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_str(address).map_err(Error::internal)?);
    headers.insert(UPLOAD_COMPLETE, boolean(false));
    headers.insert(UPLOAD_OFFSET, HeaderValue::from(received));
    headers.insert(UPLOAD_LIMIT, limit(state, sender, Some(max_age))?);
    Ok(response)
}

/// The answer to an append that was not the last.
pub(in crate::api) fn stored(received: u64) -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(UPLOAD_COMPLETE, boolean(false));
    response.headers_mut().insert(UPLOAD_OFFSET, HeaderValue::from(received));
    response
}

/// The answer to HEAD: where the upload stands.
pub(in crate::api) fn standing(
    state: &AppState,
    sender: Sender,
    received: u64,
    length: Option<u64>,
    complete: bool,
    max_age: i64,
) -> Result<Response, Failure> {
    let mut response = StatusCode::NO_CONTENT.into_response();
    let headers = response.headers_mut();
    headers.insert(UPLOAD_OFFSET, HeaderValue::from(received));
    headers.insert(UPLOAD_COMPLETE, boolean(complete));
    if let Some(length) = length {
        headers.insert(UPLOAD_LENGTH, HeaderValue::from(length));
    }
    headers.insert(UPLOAD_LIMIT, limit(state, sender, Some(max_age))?);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// The answer to a finished upload, with `Upload-Complete: ?1`.
pub(in crate::api) fn finished(status: StatusCode, answer: &impl Serialize) -> Response {
    let mut response = (status, axum::Json(answer)).into_response();
    response.headers_mut().insert(UPLOAD_COMPLETE, boolean(true));
    response
}
