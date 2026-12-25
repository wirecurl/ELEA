//! Serves videos with ranges. That inside a motion photo comes from the photo's own file, so it needs no copy.

use std::io::SeekFrom;
use std::path::Path;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_media::Clip;
use futures_util::stream;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const CHUNK: usize = 64 * 1024;

/// Serves the file at `path`, or the `clip` in it, with support for conditional and range requests; `None` when it cannot
/// be read. `etag` names its bytes, so what a player has of one version never goes on with another.
pub(super) async fn serve(path: &Path, clip: Option<Clip>, etag: &str, request: &HeaderMap) -> Option<Response> {
    let file = File::open(path).await.ok()?;
    let Clip { offset, length } = match clip {
        Some(clip) => clip,
        None => Clip { offset: 0, length: file.metadata().await.ok()?.len() },
    };
    let mut response = if request.contains_key(header::IF_MATCH) && !matches(request, &header::IF_MATCH, etag) {
        StatusCode::PRECONDITION_FAILED.into_response()
    } else if matches(request, &header::IF_NONE_MATCH, etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        match range(request, length, etag) {
            Ok(None) => section(StatusCode::OK, file, offset, length).await?,
            Ok(Some((first, last))) => {
                let part = section(StatusCode::PARTIAL_CONTENT, file, offset + first, last - first + 1).await?;
                content_range(part, &format!("bytes {first}-{last}/{length}"))?
            }
            Err(Unsatisfiable) => {
                content_range(StatusCode::RANGE_NOT_SATISFIABLE.into_response(), &format!("bytes */{length}"))?
            }
        }
    };
    let headers = response.headers_mut();
    headers.insert(header::ETAG, value(etag)?);
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    Some(response)
}

fn value(text: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(text).ok()
}

/// Whether the condition `name` of the request names `etag`.
pub(super) fn matches(request: &HeaderMap, name: &HeaderName, etag: &str) -> bool {
    let tags = request.get_all(name).iter().filter_map(|value| value.to_str().ok());
    tags.flat_map(|tags| tags.split(','))
        .any(|tag| matches!(tag.trim(), "*") || tag.trim().trim_start_matches("W/") == etag)
}

pub(super) fn content_range(mut response: Response, range: &str) -> Option<Response> {
    response.headers_mut().insert(header::CONTENT_RANGE, value(range)?);
    Some(response)
}

pub(super) struct Unsatisfiable;

/// The first and last byte the request asks for, or `None` when it asks for the whole file. Several ranges at once
/// are refused, as for whole files.
pub(super) fn range(request: &HeaderMap, length: u64, etag: &str) -> Result<Option<(u64, u64)>, Unsatisfiable> {
    let Some(range) = request.get(header::RANGE) else { return Ok(None) };
    if request.get(header::IF_RANGE).is_some_and(|tag| tag != etag) {
        return Ok(None);
    }
    let ranges = range.to_str().ok().and_then(|range| http_range_header::parse_range_header(range).ok());
    let ranges = ranges.and_then(|ranges| ranges.validate(length).ok()).ok_or(Unsatisfiable)?;
    match &ranges[..] {
        [range] => Ok(Some((*range.start(), *range.end()))),
        _ => Err(Unsatisfiable),
    }
}

/// `length` bytes of `file` from `start` on. A file that ends before them breaks the response off.
async fn section(status: StatusCode, mut file: File, start: u64, length: u64) -> Option<Response> {
    file.seek(SeekFrom::Start(start)).await.ok()?;
    let chunks = stream::try_unfold(file.take(length), |mut file| async move {
        let mut chunk = Vec::with_capacity(CHUNK);
        let read = file.read_buf(&mut chunk).await?;
        Ok::<_, std::io::Error>((read > 0).then_some((chunk, file)))
    });
    let mut response = (status, Body::from_stream(chunks)).into_response();
    response.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    Some(response)
}
