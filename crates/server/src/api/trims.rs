//! What a trimmed video leaves and how it was trimmed.

use axum::extract::{Request, State};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use elea_media::CopyFormat;
use elea_protocol::{ErrorBody, TrimHistory};
use rusqlite::Connection;
use uuid::Uuid;

use super::assets::{content_disposition, render, serve};
use crate::auth::Auth;
use crate::db;
use crate::db::trims::Download;
use crate::error::Error;
use crate::extract::Path;
use crate::jobs::{CopyPart, CutVideo, Job, Priority};
use crate::state::AppState;

/// The part that a trimmed video shows, as a download.
pub(super) enum Part {
    Made(Box<Download>),
    /// The server is still at it, or could not make it.
    Missing,
}

impl Part {
    /// `None` when the asset shows all it has.
    pub fn of(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Self>> {
        if db::trims::current(conn, asset)?.is_none() {
            return Ok(None);
        }
        Ok(Some(db::trims::download(conn, asset)?.map_or(Self::Missing, |download| Self::Made(Box::new(download)))))
    }

    pub fn format(&self) -> CopyFormat {
        match self {
            Self::Made(download) => download.format(),
            Self::Missing => CopyFormat::Mp4,
        }
    }

    /// Serves the file once it is made and has it made before, at `priority`.
    pub async fn serve(
        &self,
        state: &AppState,
        asset: Uuid,
        priority: Priority,
        request: Request,
    ) -> Result<Response, Error> {
        let Self::Made(download) = self else {
            return Err(render(state, Job::CutVideo(CutVideo { asset }), priority).await?);
        };
        match serve(&download.path(state.derived(), asset), request).await {
            Some(served) => Ok(served),
            None => Err(render(state, Job::CopyPart(CopyPart { asset }), priority).await?),
        }
    }
}

#[utoipa::path(
    get,
    operation_id = "asset_trimmed",
    path = "/api/assets/{id}/trimmed",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "The part a trimmed video shows, as it was recorded from the next key frame on, as `downloadDelayMs` of its trim tells, or else in the size it plays in. The file tells when it was recorded, without the offset from UTC, and neither where nor by what. Its name ends in `-trimmed`. `Range` and conditional requests are supported", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_trimmed` when the asset shows all it has; `not_ready` while the file is made, for the first download after a trim and for one after a week; `rendition_unavailable` when it cannot be", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
pub(super) async fn download(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let part = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            Part::of(conn, asset)?.ok_or_else(|| Error::not_found("not_trimmed"))
        })
        .await?;
    let mut response = part.serve(&state, asset, Priority::Upload, request).await?;
    let filename = match &part {
        Part::Made(download) => Some(download.filename()),
        Part::Missing => None,
    };
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(part.format().mime_type()));
    headers.insert(header::CONTENT_DISPOSITION, content_disposition(filename.as_deref())?);
    // Another trim gives another file under the same address.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

#[utoipa::path(
    get,
    operation_id = "asset_trims",
    path = "/api/assets/{id}/trims",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "Every trim the video ever had, the oldest first; none for a photo", body = TrimHistory),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn history(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<TrimHistory>, Error> {
    let history = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, id)? {
                return Err(Error::not_found("asset_not_found"));
            }
            Ok(db::trims::history(conn, id)?)
        })
        .await?;
    Ok(axum::Json(history))
}
