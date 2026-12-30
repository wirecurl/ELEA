use std::collections::HashSet;
use std::path::{Path as FilePath, PathBuf};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{
    Asset, AssetLabels, AssetMove, AssetResource, AssetSelection, EditHistory, ErrorBody, LibraryKind,
};
use rusqlite::Connection;
use serde::Deserialize;
use tower::ServiceExt;
use tower_http::services::ServeFile;
use utoipa::IntoParams;
use uuid::Uuid;

use super::clip::matches;
use super::commands::asset_ids_of;
use super::originals::lend;
use crate::auth::Auth;
use crate::db;
use crate::db::assets::ShownPhoto;
use crate::derived::{Derived, Rendition};
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::jobs::{self, CutVideo, Derive, DrawEdit, DrawUnedited, Job, PreviewResource, Priority};
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "show_asset",
    path = "/api/assets/{id}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "The asset with its resources and the user's own keys", body = Asset),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Asset>, Error> {
    let asset = state.store().read(move |conn| Ok::<_, Error>(db::assets::detail(conn, auth.user, id)?)).await?;
    asset.map(axum::Json).ok_or_else(|| Error::not_found("asset_not_found"))
}

#[utoipa::path(
    get,
    operation_id = "list_photo_edits",
    path = "/api/assets/{id}/edits",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "Every edit the photo ever had, by everyone in its library. To go back to one, save it again with `setPhotoEdit`", body = EditHistory),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn edits(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<EditHistory>, Error> {
    let history = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, id)? {
                return Err(Error::not_found("asset_not_found"));
            }
            Ok(db::edits::history::of_asset(conn, id)?)
        })
        .await?;
    Ok(axum::Json(history))
}

#[utoipa::path(
    post,
    operation_id = "list_asset_labels",
    path = "/api/assets/labels",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    request_body = AssetSelection,
    responses(
        (status = OK, description = "The stars and keywords of the assets, in the order they were asked for and each once", body = [AssetLabels]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`assets_not_found` lists in `assetIds` the assets the user does not see", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed` lists in `assetIds` the assets in the trash", body = ErrorBody),
    )
)]
pub(super) async fn labels(
    State(state): State<AppState>,
    auth: Auth,
    Json(AssetSelection { asset_ids }): Json<AssetSelection>,
) -> Result<axum::Json<Vec<AssetLabels>>, Error> {
    let assets = asset_ids_of(asset_ids)?;
    state.store().read(move |conn| db::labels::of_assets(conn, auth.user, &assets)).await.map(axum::Json)
}

#[utoipa::path(
    get,
    operation_id = "asset_thumbnail",
    path = "/api/assets/{id}/thumbnail",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset"), RenditionQuery),
    responses(
        (status = OK, description = "A JPEG that fits 512 x 512 pixels, of an edited photo as edited once that is drawn. Revalidate with `If-None-Match`, or ask with the thumbhash in a parameter of its own, such as `v`, which is ignored: it changes with the picture", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while it is being made, show a placeholder and ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn thumbnail(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(asked): Query<RenditionQuery>,
    request: Request,
) -> Result<Response, Error> {
    let visible = move |conn: &Connection| db::assets::is_visible(conn, auth.user, id);
    rendition(&state, id, Rendition::Thumbnail, asked.picture(), Priority::Upload, request, visible).await
}

#[utoipa::path(
    get,
    operation_id = "asset_preview",
    path = "/api/assets/{id}/preview",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset"), RenditionQuery),
    responses(
        (status = OK, description = "A JPEG that fits 2048 x 2048 pixels, of an edited photo as edited once that is drawn. Revalidate with `If-None-Match`, or ask with the thumbhash in a parameter of its own, such as `v`, which is ignored: it changes with the picture", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while it is being made, show a placeholder and ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn preview(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(asked): Query<RenditionQuery>,
    request: Request,
) -> Result<Response, Error> {
    let visible = move |conn: &Connection| db::assets::is_visible(conn, auth.user, id);
    rendition(&state, id, Rendition::Preview, asked.picture(), Priority::Upload, request, visible).await
}

/// What to serve of a photo that may be edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Picture {
    /// The edit once it is drawn, until then what the photo showed before.
    Shown,
    /// The photo as its file is.
    Unedited,
    /// For somebody who may not see what an edit or a trim took away: what is left alone, however long it takes.
    EditedOnly,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct RenditionQuery {
    /// Give an edited photo as its file is.
    #[serde(default)]
    #[param(required = false)]
    unedited: bool,
}

impl RenditionQuery {
    fn picture(&self) -> Picture {
        if self.unedited { Picture::Unedited } else { Picture::Shown }
    }
}

/// The path of a photo's drawn edit, or of its full-size picture without a `rendition`, and the job that draws it;
/// `None` where `picture` is the photo as its file is. Without a path there is nothing to give until the job is done.
pub(super) fn edited(
    conn: &Connection,
    derived: &Derived,
    asset: Uuid,
    rendition: Option<Rendition>,
    picture: Picture,
) -> rusqlite::Result<Option<(Option<PathBuf>, Job)>> {
    if picture == Picture::Unedited {
        return Ok(None);
    }
    let path = db::edits::rendering(conn, asset)?.map(|drawn| derived.edited_path(asset, drawn.id, rendition));
    let job = Job::DrawEdit(DrawEdit { asset });
    if let Some(rendition) = rendition
        && db::trims::current(conn, asset)?.is_some()
    {
        let made = if picture == Picture::EditedOnly {
            db::trims::ready(conn, asset)?
        } else {
            db::trims::rendering(conn, asset)?
        };
        let path = made.map(|made| derived.trimmed_path(asset, made.id, Some(rendition)));
        let is_shown = path.is_some() || picture == Picture::EditedOnly;
        return Ok(is_shown.then_some((path, Job::CutVideo(CutVideo { asset }))));
    }
    if picture == Picture::EditedOnly && db::edits::settings(conn, asset)?.is_some() {
        let drawn = db::edits::is_drawn(conn, asset)?;
        return Ok(Some((path.filter(|_| drawn), job)));
    }
    Ok(path.map(|path| (Some(path), job)))
}

/// Serves a derived image of an asset the requester may see by `visible`. A missing one is queued, so deleted derived
/// files come back as clients ask for them.
pub(super) async fn rendition(
    state: &AppState,
    asset: Uuid,
    rendition: Rendition,
    picture: Picture,
    priority: Priority,
    request: Request,
    visible: impl Fn(&Connection) -> rusqlite::Result<bool> + Clone + Send + 'static,
) -> Result<Response, Error> {
    let derived = state.derived().clone();
    let find = move |conn: &Connection| {
        if !visible(conn)? {
            return Err(Error::not_found("asset_not_found"));
        }
        Ok(edited(conn, &derived, asset, Some(rendition), picture)?
            .unwrap_or_else(|| (Some(derived.path(asset, rendition)), Job::Derive(Derive { asset }))))
    };
    let (mut path, mut job) = state.store().read(find.clone()).await?;
    // The picture before is removed as soon as the next one is shown.
    if let Some(missing) = &path
        && !tokio::fs::try_exists(missing).await.map_err(Error::internal)?
    {
        (path, job) = state.store().read(find).await?;
    }
    if let Some(path) = path
        && let Some(response) = serve_derived(&path, request).await
    {
        return Ok(response);
    }
    Err(render(state, job, priority).await?)
}

/// Serves a derived file, which clients keep and ask about again, as it may be made anew.
///
/// An asset goes back to an older file when its edit is removed, so only the very time of the file means that the
/// client has it. Files made in the same second are told apart by their names and the `ETag`.
pub(super) async fn serve_derived(path: &FilePath, mut request: Request) -> Option<Response> {
    let modified = tokio::fs::metadata(path).await.ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let etag = format!("\"{}-{:x}\"", path.file_stem()?.to_str()?, modified.as_nanos());
    let asked = request.headers().contains_key(header::IF_NONE_MATCH);
    let mut known = matches(request.headers(), &header::IF_NONE_MATCH, &etag);
    let had = request.headers_mut().remove(header::IF_MODIFIED_SINCE);
    let mut response = serve(path, request).await?;
    known |= !asked && had.is_some() && response.headers().get(header::LAST_MODIFIED) == had.as_ref();
    response.headers_mut().insert(header::ETAG, HeaderValue::from_str(&etag).ok()?);
    if response.status() == StatusCode::OK && known {
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        *response.body_mut() = Body::empty();
        response.headers_mut().remove(header::CONTENT_LENGTH);
    }
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    Some(response)
}

/// Has the missing files made that `job` makes, at `priority`, and returns what to answer meanwhile.
pub(super) async fn render(state: &AppState, job: Job, priority: Priority) -> Result<Error, Error> {
    Ok(if jobs::is_coming(state, job, priority).await? {
        not_ready()
    } else {
        Error::not_found("rendition_unavailable")
    })
}

pub(super) fn not_ready() -> Error {
    Error::client(StatusCode::NOT_FOUND, "not_ready", "the rendition is not made yet")
}

/// Serves a file with support for conditional and range requests; `None` when the file does not exist.
pub(super) async fn serve(path: &FilePath, request: Request) -> Option<Response> {
    let response = match ServeFile::new(path).oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    (response.status() != StatusCode::NOT_FOUND).then(|| response.map(Body::new))
}

#[utoipa::path(
    get,
    operation_id = "asset_original",
    path = "/api/assets/{id}/resources/{resourceId}/original",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The asset"),
        ("resourceId" = Uuid, Path, description = "One of its resources, or the rendering of its edit"),
    ),
    responses(
        (status = OK, description = "The file as it arrived, or an edited photo in full size as a JPEG, whose name ends in `-edited`; neither changes under its id. Photos, videos and audio come with their media type, anything else as `application/octet-stream`. `Range` and conditional requests are supported", content_type = "application/octet-stream"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found` or `resource_not_found`; `not_ready` or `rendition_unavailable` when the picture of an edit has to be drawn again", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn original(
    State(state): State<AppState>,
    auth: Auth,
    Path((asset, resource)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let user = auth.user;
    let full = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            if let Some(original) = db::resources::original(conn, asset, resource)? {
                return Ok(Full::Original(original));
            }
            let edited = db::edits::resource(conn, asset)?.filter(|edited| edited.id == resource);
            edited.map(Full::Edited).ok_or_else(|| Error::not_found("resource_not_found"))
        })
        .await?;
    let (served, mime_type, filename) = match full {
        Full::Original(original) => {
            let path = state.storage().original_path(original.sha256);
            let missing = Error::internal(format!("the original {} is missing", original.sha256));
            let served = lend(&state, missing, async move { serve(&path, request).await }).await?;
            (served, original.mime_type, original.filename)
        }
        Full::Edited(edited) => {
            let Some(served) = serve(&state.derived().edited_path(asset, edited.id, None), request).await else {
                return Err(render(&state, Job::DrawEdit(DrawEdit { asset }), Priority::Upload).await?);
            };
            (served, edited.mime_type, edited.original_filename)
        }
    };
    let mut response = served;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type(mime_type.as_deref()));
    headers.insert(header::CONTENT_DISPOSITION, content_disposition(filename.as_deref())?);
    // The file never changes, but the user may stop seeing it, so what a client kept is asked about each time.
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // An original opened in the browser must not run as a page of this origin, whatever it holds.
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    Ok(response)
}

#[utoipa::path(
    get,
    operation_id = "asset_resource_preview",
    path = "/api/assets/{id}/resources/{resourceId}/preview",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "The asset"),
        ("resourceId" = Uuid, Path, description = "A photo among its resources, such as the untouched one of a photo edited on a phone"),
    ),
    responses(
        (status = OK, description = "A JPEG of the file that fits 2048 x 2048 pixels, for clients that cannot show it. Revalidate with `If-None-Match`", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `resource_not_found`, also when it is no photo; `not_ready` while it is being made, ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn resource_preview(
    State(state): State<AppState>,
    auth: Auth,
    Path((asset, resource)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let picture = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            db::resources::picture(conn, asset, resource)?.ok_or_else(|| Error::not_found("resource_not_found"))
        })
        .await?;
    let path = state.derived().resource_preview_path(asset, resource, picture.raw);
    match serve_derived(&path, request).await {
        Some(response) => Ok(response),
        None => Err(render(&state, Job::PreviewResource(PreviewResource { asset, resource }), Priority::Upload).await?),
    }
}

#[utoipa::path(
    get,
    operation_id = "asset_unedited",
    path = "/api/assets/{id}/unedited",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "The photo without its edit as an upright JPEG in full size, for clients that cannot read the file it shows: with the colour profile of that file and no other metadata. It is made when it is asked for and kept for a week. Revalidate with `If-None-Match`, or ask with the id of the file in a parameter of its own, such as `v`, which is ignored", content_type = "image/jpeg"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `resource_not_found` when it shows no photo; `not_ready` while it is being made, ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn unedited(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let ShownPhoto { resource, raw } = shown_photo(&state, auth, asset).await?;
    let path = state.derived().unedited_path(asset, resource, raw);
    match serve_derived(&path, request).await {
        Some(response) => Ok(response),
        None => {
            Err(render(&state, Job::DrawUnedited(DrawUnedited { asset, resource, preview: false }), Priority::Upload)
                .await?)
        }
    }
}

/// The file that the photo shows, or would without its edit.
async fn shown_photo(state: &AppState, auth: Auth, asset: Uuid) -> Result<ShownPhoto, Error> {
    let find = move |conn: &Connection| {
        if !db::assets::is_visible(conn, auth.user, asset)? {
            return Err(Error::not_found("asset_not_found"));
        }
        db::assets::shown_photo(conn, asset)?.ok_or_else(|| Error::not_found("resource_not_found"))
    };
    state.store().read(find).await
}

#[utoipa::path(
    get,
    operation_id = "asset_unedited_preview",
    path = "/api/assets/{id}/unedited/preview",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The asset")),
    responses(
        (status = OK, description = "The photo without its edit as an upright JPEG that fits 2048 x 2048 pixels, in Display P3 with its profile, for editors: the server draws an edit from these colours. It is made when it is asked for and kept for a week. Revalidate with `If-None-Match`, or ask with the id of the file in a parameter of its own, such as `v`, which is ignored", content_type = "image/jpeg"),
        (status = NO_CONTENT, description = "The photo is edited in sRGB, so `GET /api/assets/{id}/preview?unedited=true` has all its colours"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `resource_not_found` when it shows no photo; `not_ready` while it is being made, ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
pub(super) async fn unedited_preview(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    request: Request,
) -> Result<Response, Error> {
    let ShownPhoto { resource, raw } = shown_photo(&state, auth, asset).await?;
    let path = state.derived().wide_preview_path(asset, resource, raw);
    if tokio::fs::metadata(&path).await.is_ok_and(|file| file.len() == 0) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    match serve_derived(&path, request).await {
        Some(response) => Ok(response),
        None => {
            Err(render(&state, Job::DrawUnedited(DrawUnedited { asset, resource, preview: true }), Priority::Upload)
                .await?)
        }
    }
}

/// What a file id of an asset names.
enum Full {
    Original(db::resources::Original),
    /// The full-size picture drawn of an edit, whose id is another one each time it is drawn.
    Edited(AssetResource),
}

/// The stored media type of photos, videos and audio; anything else goes out as plain bytes.
pub(super) fn media_type(mime_type: Option<&str>) -> HeaderValue {
    mime_type
        .filter(|mime_type| ["image/", "video/", "audio/"].iter().any(|prefix| mime_type.starts_with(prefix)))
        .and_then(|mime_type| HeaderValue::from_str(mime_type).ok())
        .unwrap_or(HeaderValue::from_static("application/octet-stream"))
}

/// `inline` with the file name: plain ASCII in `filename` for old clients, in full as RFC 8187 `filename*`.
pub(super) fn content_disposition(filename: Option<&str>) -> Result<HeaderValue, Error> {
    let Some(filename) = filename else {
        return Ok(HeaderValue::from_static("inline"));
    };
    let ascii: String = filename
        .chars()
        .map(|c| if c == ' ' || (c.is_ascii_graphic() && c != '"' && c != '\\') { c } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in filename.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.extend(['%', char::from(HEX[usize::from(byte >> 4)]), char::from(HEX[usize::from(byte & 15)])]);
        }
    }
    HeaderValue::from_str(&format!("inline; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")).map_err(Error::internal)
}

const MAX_MOVED: usize = 1000;

#[utoipa::path(
    post,
    operation_id = "move_assets",
    path = "/api/assets/move",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    request_body = AssetMove,
    responses(
        (status = NO_CONTENT, description = "Every asset is in the target library; those that were there already are unchanged"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "Nothing was moved. `move_forbidden` lists in `assetIds` the assets somebody else contributed to the shared library, which only they take back; also `not_a_member` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "Nothing was moved. `assets_not_found` lists in `assetIds` the assets the user does not see; also `shared_library_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "Nothing was moved. `asset_trashed` lists in `assetIds` the assets in the trash", body = ErrorBody),
    )
)]
pub(super) async fn move_assets(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<AssetMove>,
) -> Result<StatusCode, Error> {
    let mut ids = body.asset_ids;
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    if ids.is_empty() || ids.len() > MAX_MOVED {
        return Err(Error::invalid_request("assetIds holds 1 to 1000 assets"));
    }
    let (user, now) = (auth.user, db::now());
    state
        .change(move |tx| {
            let target = match body.target {
                LibraryKind::Personal => db::libraries::personal(tx, user)?,
                LibraryKind::Shared => db::libraries::shared_of_member(tx, user)?,
            };
            let (mut elsewhere, mut refused) = (Vec::new(), Vec::new());
            for &id in &ids {
                let location = db::assets::location(tx, user, id)?;
                if location.as_ref().is_some_and(|location| location.library == target) {
                    continue;
                }
                elsewhere.push(id);
                // Only the contributor takes an asset back out of the shared library.
                if body.target == LibraryKind::Personal && location.is_some_and(|location| location.contributor != user)
                {
                    refused.push(id);
                }
            }
            db::assets::check_editable(tx, user, &elsewhere)?;
            if !refused.is_empty() {
                return Err(Error::Assets {
                    status: StatusCode::FORBIDDEN,
                    code: "move_forbidden",
                    message: "some assets cannot be moved there",
                    asset_ids: refused,
                });
            }
            db::assets::move_into(tx, &ids, target, now)?;
            jobs::enqueue(tx, &Job::FindDuplicates, Priority::Backlog)?;
            jobs::enqueue(tx, &Job::FindFaces, Priority::Backlog)
        })
        .await?;
    state.jobs_queued();
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod unedited_tests;

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::{Method, StatusCode, header};
    use rusqlite::Connection;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::{Picture, rendition};
    use crate::api::libraries::tests::{create_shared, libraries, shared_with};
    use crate::derived::Rendition;
    use crate::jobs::{self, Derive, Job, PreviewResource, Priority, run_now};
    use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

    /// A visible image asset in `session`'s personal library, without any derived files.
    pub(crate) async fn asset(app: &TestApp, session: &Session) -> Uuid {
        let asset = Uuid::now_v7();
        let resource = Uuid::now_v7();
        app.sql(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0) ON CONFLICT DO NOTHING",
            ["a".repeat(64)],
        )
        .await;
        app.sql(
            "INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
             SELECT ?1, l.id, ?2, 'image', 1, 0, 1 FROM libraries l WHERE l.owner_id = ?2",
            [asset.to_string(), session.id.clone()],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
             VALUES (?1, ?2, ?3, 'photo', '{}', 1, 'image', 0)",
            [resource.to_string(), asset.to_string(), "a".repeat(64)],
        )
        .await;
        app.sql("UPDATE assets SET primary_resource_id = ?1 WHERE id = ?2", [resource.to_string(), asset.to_string()])
            .await;
        asset
    }

    fn get(uri: &str, session: &Session) -> axum::http::Request<axum::body::Body> {
        request(Method::GET, uri).session(session).empty()
    }

    #[tokio::test]
    async fn serves_a_derived_image_for_revalidation() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let path = app.state().derived().path(id, Rendition::Preview);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"jpeg bytes").expect("preview");

        let response = app.send(get(&format!("/api/assets/{id}/preview"), &anna)).await;

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.body, "jpeg bytes");
        assert_eq!(response.headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
        let modified = response.headers[header::LAST_MODIFIED].to_str().expect("date").to_owned();
        let again = app
            .send(
                request(Method::GET, &format!("/api/assets/{id}/preview"))
                    .session(&anna)
                    .header(header::IF_MODIFIED_SINCE, modified)
                    .empty(),
            )
            .await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED);
    }

    #[tokio::test]
    async fn a_picture_replaced_while_it_is_asked_for_is_looked_up_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let path = app.state().derived().path(id, Rendition::Preview);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        let looked = Arc::new(AtomicUsize::new(0));
        let visible = move |_: &Connection| {
            if looked.fetch_add(1, Ordering::SeqCst) == 1 {
                std::fs::write(&path, b"the next one").expect("preview");
            }
            Ok(true)
        };

        let asked = get(&format!("/api/assets/{id}/preview"), &anna);
        let response =
            rendition(app.state(), id, Rendition::Preview, Picture::Shown, Priority::Upload, asked, visible).await;

        assert_eq!(response.expect("found").status(), StatusCode::OK);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
    }

    #[tokio::test]
    async fn a_missing_rendition_is_queued_once_and_reported_as_not_ready() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;

        for _ in 0..2 {
            let response = app.send(get(&format!("/api/assets/{id}/thumbnail"), &anna)).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_ready".to_owned()));
        }

        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'derive' AND priority = 0", []).await, 1);
    }

    #[tokio::test]
    async fn a_rendition_that_failed_for_good_is_unavailable_and_not_queued_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, attempts, run_after, created_at, updated_at) \
             VALUES ('j', 'derive', ?1, 0, 'failed', 5, 0, 0, 0)",
            [format!(r#"{{"asset":"{id}"}}"#)],
        )
        .await;

        let response = app.send(get(&format!("/api/assets/{id}/thumbnail"), &anna)).await;

        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 1);
    }

    #[tokio::test]
    async fn a_rendition_waiting_in_the_backlog_moves_up_when_asked_for() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let job = Job::Derive(Derive { asset: id });
        app.store().write(move |tx| jobs::enqueue(tx, &job, Priority::Backlog)).await.expect("queued");

        let response = app.send(get(&format!("/api/assets/{id}/thumbnail"), &anna)).await;

        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_ready".to_owned()));
        assert_eq!(app.query_i64("SELECT priority FROM jobs WHERE state = 'queued'", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 1);
    }

    #[tokio::test]
    async fn other_users_and_unknown_assets_get_not_found() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        let path = app.state().derived().path(id, Rendition::Thumbnail);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, b"jpeg bytes").expect("thumbnail");

        for uri in [format!("/api/assets/{id}/thumbnail"), format!("/api/assets/{}/thumbnail", Uuid::now_v7())] {
            let response = app.send(get(&uri, &ben)).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        }
        let anonymous = app.send(request(Method::GET, &format!("/api/assets/{id}/thumbnail")).empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
    }

    #[tokio::test]
    async fn an_asset_without_its_primary_resource_is_not_found() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        app.sql("UPDATE assets SET primary_resource_id = NULL", []).await;

        let response = app.send(get(&format!("/api/assets/{id}/thumbnail"), &anna)).await;

        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }

    pub(crate) async fn move_to(app: &TestApp, session: &Session, assets: &[Uuid], target: &str) -> TestResponse {
        let body = json!({ "assetIds": assets, "target": target });
        app.send(request(Method::POST, "/api/assets/move").session(session).json(&body)).await
    }

    pub(crate) async fn library_kind(app: &TestApp, asset: Uuid) -> String {
        app.store()
            .read(move |conn| {
                let kind = conn.query_row(
                    "SELECT l.kind FROM assets a JOIN libraries l ON l.id = a.library_id WHERE a.id = ?1",
                    [asset.to_string()],
                    |row| row.get(0),
                )?;
                Ok::<_, crate::store::Error>(kind)
            })
            .await
            .expect("library")
    }

    pub(crate) async fn sees(app: &TestApp, session: &Session, asset: Uuid) -> bool {
        let response = app.send(get(&format!("/api/assets/{asset}/thumbnail"), session)).await;
        response.error() != "asset_not_found"
    }

    fn refused(response: &TestResponse) -> (StatusCode, String, Value) {
        (response.status, response.error(), response.json()["assetIds"].clone())
    }

    #[tokio::test]
    async fn the_contributor_moves_assets_into_the_shared_library_and_back() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
        let changes = app.state().changes();
        let before = *changes.borrow();

        let shared = move_to(&app, &anna, &[first, second, first], "shared").await;

        assert_eq!(shared.status, StatusCode::NO_CONTENT);
        assert_eq!(
            (library_kind(&app, first).await, library_kind(&app, second).await),
            ("shared".into(), "shared".into())
        );
        assert!(sees(&app, &ben, first).await && sees(&app, &anna, first).await);
        assert!(*changes.borrow() > before, "the change is signalled");
        let departures = "SELECT count(*) FROM asset_departures d JOIN libraries l ON l.id = d.library_id \
                          WHERE l.kind = 'personal' AND d.seq = (SELECT seq FROM assets WHERE id = d.asset_id)";
        assert_eq!(app.query_i64(departures, []).await, 2);

        let seq = app.query_i64("SELECT max(seq) FROM assets", []).await;
        assert_eq!(move_to(&app, &anna, &[first], "shared").await.status, StatusCode::NO_CONTENT);
        assert_eq!(app.query_i64("SELECT max(seq) FROM assets", []).await, seq, "already there: unchanged");

        let back = move_to(&app, &anna, &[first], "personal").await;

        assert_eq!(back.status, StatusCode::NO_CONTENT);
        assert_eq!(library_kind(&app, first).await, "personal");
        assert!(!sees(&app, &ben, first).await && sees(&app, &anna, first).await);
        assert_eq!(app.query_i64("SELECT count(*) FROM asset_departures", []).await, 3);
    }

    #[tokio::test]
    async fn nothing_moves_when_one_asset_cannot() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = asset(&app, &anna).await;
        let bens = asset(&app, &ben).await;
        let trashed = asset(&app, &anna).await;
        let hidden = asset(&app, &anna).await;
        move_to(&app, &anna, &[annas], "shared").await;
        move_to(&app, &ben, &[bens], "shared").await;
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;
        app.sql("UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", [hidden.to_string()]).await;
        let mine = asset(&app, &ben).await;
        let unknown = Uuid::now_v7();
        let seq = app.query_i64("SELECT max(seq) FROM assets", []).await;

        let unseen = move_to(&app, &anna, &[trashed, mine, hidden, bens, unknown], "shared").await;
        let binned = move_to(&app, &anna, &[annas, trashed, bens], "shared").await;
        let out = move_to(&app, &ben, &[bens, annas], "personal").await;

        assert_eq!(
            refused(&unseen),
            (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([mine, hidden, unknown])),
            "before anything is said about the others"
        );
        assert_eq!(refused(&binned), (StatusCode::CONFLICT, "asset_trashed".to_owned(), json!([trashed])));
        assert_eq!(
            refused(&out),
            (StatusCode::FORBIDDEN, "move_forbidden".to_owned(), json!([annas])),
            "only the contributor takes it back"
        );
        assert_eq!(app.query_i64("SELECT max(seq) FROM assets", []).await, seq, "nothing moved");
        assert_eq!(library_kind(&app, bens).await, "shared");
    }

    #[tokio::test]
    async fn an_asset_the_user_does_not_see_moves_like_one_that_never_existed() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let (kept, trashed) = (asset(&app, &anna).await, asset(&app, &anna).await);
        app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", [trashed.to_string()])
            .await;

        for target in ["personal", "shared"] {
            for id in [kept, trashed, Uuid::now_v7()] {
                let response = move_to(&app, &ben, &[id], target).await;
                let message = response.json()["message"].clone();
                assert_eq!(
                    (refused(&response), message),
                    (
                        (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([id])),
                        json!("some assets do not exist or are not visible")
                    )
                );
            }
        }
    }

    #[tokio::test]
    async fn an_asset_in_the_trash_of_the_library_it_is_to_go_to_is_there_already() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let trashed = asset(&app, &anna).await;
        app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", [trashed.to_string()])
            .await;

        assert_eq!(move_to(&app, &anna, &[trashed], "personal").await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn moving_into_the_shared_library_needs_membership() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let bens = asset(&app, &ben).await;

        let without_library = move_to(&app, &ben, &[bens], "shared").await;
        create_shared(&app, &anna, "Family").await;
        let not_member = move_to(&app, &ben, &[bens], "shared").await;

        assert_eq!(
            (without_library.status, without_library.error()),
            (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned())
        );
        assert_eq!((not_member.status, not_member.error()), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
        assert_eq!(library_kind(&app, bens).await, "personal");
    }

    #[tokio::test]
    async fn rejects_malformed_moves() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let too_many: Vec<Uuid> = (0..1001).map(|_| Uuid::now_v7()).collect();
        let bodies = [
            json!({ "assetIds": [], "target": "personal" }),
            json!({ "assetIds": too_many, "target": "personal" }),
            json!({ "assetIds": [id], "target": "album" }),
            json!({ "assetIds": ["not-a-uuid"], "target": "personal" }),
            json!({ "assetIds": [id], "target": "personal", "copy": true }),
            json!({ "assetIds": [id] }),
        ];

        for body in bodies {
            let response = app.send(request(Method::POST, "/api/assets/move").session(&anna).json(&body)).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        let repeated: Vec<Uuid> = std::iter::repeat_n(id, 1001).collect();
        assert_eq!(move_to(&app, &anna, &repeated, "personal").await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn moved_bursts_are_restacked_in_both_libraries() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        shared_with(&app, &anna, &[]).await;
        let burst = [asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await];
        for (index, id) in burst.iter().enumerate() {
            app.sql(
                "UPDATE assets SET burst_id = 'b', captured_local = ?1, captured_nanos = 0, capture_source = 'local' \
                 WHERE id = ?2",
                (i64::try_from(index).expect("small"), id.to_string()),
            )
            .await;
        }
        let stacks = "SELECT count(*) FROM stacks s JOIN libraries l ON l.id = s.library_id WHERE l.kind = ?1";
        let stacked = "SELECT count(*) FROM assets a JOIN libraries l ON l.id = a.library_id \
                       JOIN stacks s ON s.id = a.stack_id AND s.library_id = a.library_id WHERE l.kind = ?1";

        move_to(&app, &anna, &burst, "shared").await;
        assert_eq!((app.query_i64(stacks, ["shared"]).await, app.query_i64(stacked, ["shared"]).await), (1, 3));
        let key = "SELECT key_asset_id FROM stacks";
        assert_eq!(app.query_text(key).await, burst[0].to_string());

        move_to(&app, &anna, &burst[..1], "personal").await;
        assert_eq!((app.query_i64(stacks, ["shared"]).await, app.query_i64(stacked, ["shared"]).await), (1, 2));
        assert_eq!(app.query_text(key).await, burst[1].to_string(), "the key photo left, the earliest takes over");
        assert_eq!(app.query_i64(stacks, ["personal"]).await, 0, "one photo is no stack");

        move_to(&app, &anna, &burst[1..2], "personal").await;
        assert_eq!((app.query_i64(stacks, ["shared"]).await, app.query_i64(stacked, ["shared"]).await), (0, 0));
        assert_eq!((app.query_i64(stacks, ["personal"]).await, app.query_i64(stacked, ["personal"]).await), (1, 2));
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE stack_id IS NOT NULL", []).await, 2);
    }

    #[tokio::test]
    async fn shows_an_asset_with_its_resources_and_only_the_users_own_keys() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let id = asset(&app, &anna).await;
        move_to(&app, &anna, &[id], "shared").await;
        let (annas_device, _) = app.device("anna").await;
        let (bens_device, _) = app.device("ben").await;
        app.sql(
            "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES \
             ('device_local', ?1, 'local-a', ?5, 0), ('device_local', ?2, 'local-b', ?5, 0), \
             ('cloud', ?3, 'cloud-a', ?5, 0), ('cloud', ?4, 'cloud-b', ?5, 0), ('immich', 'source', 'i', ?5, 0)",
            [annas_device.clone(), bens_device.clone(), anna.id.clone(), ben.id.clone(), id.to_string()],
        )
        .await;
        app.sql(
            "UPDATE assets SET captured_local = 1714566896, captured_nanos = 500000000, captured_offset = 7200, \
             capture_source = 'offset', width = 4032, height = 3024, thumbhash = x'0102', caption = 'Lake', \
             favourite = 1 WHERE id = ?1",
            [id.to_string()],
        )
        .await;
        app.sql(
            "UPDATE resources SET original_filename = 'IMG_0001.HEIC', mime_type = 'image/heic', width = 4032, \
             height = 3024 WHERE asset_id = ?1",
            [id.to_string()],
        )
        .await;

        let response = app.send(get(&format!("/api/assets/{id}"), &ben)).await;

        assert_eq!(response.status, StatusCode::OK);
        let mut asset = response.json();
        // Apart from the rest, for which `json!` has no more room.
        let rest = asset.as_object_mut().map(|asset| ["rating", "keywords", "trim"].map(|key| asset.remove(key)));
        assert_eq!(rest, Some([Some(json!(null)), Some(json!([])), Some(json!(null))]));
        let resource = &asset["resources"][0];
        assert_eq!(
            asset,
            json!({
                "id": id,
                "libraryId": libraries(&app, &ben).await[1]["id"],
                "contributor": { "id": anna.id, "name": "anna" },
                "kind": "image",
                "capture": { "local": "2024-05-01T12:34:56.500000000", "offsetSeconds": 7200, "source": "offset" },
                "camera": null,
                "location": null,
                "edit": null,
                "guestName": null,
                "place": null,
                "width": 4032,
                "height": 3024,
                "thumbhash": "AQI=",
                "durationMs": null,
                "livePhoto": false,
                "cameraPhoto": true,
                "favourite": true,
                "archived": false,
                "captureCorrection": null,
                "locationCorrection": null,
                "caption": "Lake",
                "trashedAt": null,
                "display": "processed",
                "primaryResourceId": resource["id"],
                "stackId": null,
                "createdAt": "1970-01-01T00:00:00Z",
                "resources": [{
                    "id": resource["id"],
                    "role": "photo",
                    "sha256": "a".repeat(64),
                    "size": 3,
                    "originalFilename": "IMG_0001.HEIC",
                    "mimeType": "image/heic",
                    "width": 4032,
                    "height": 3024,
                    "durationMs": null,
                    "cameraRaw": false,
                    "createdAt": "1970-01-01T00:00:00Z",
                }],
                "faces": [],
                "traits": {
                    "selfie": false,
                    "panorama": false,
                    "screenshot": false,
                    "document": false,
                    "receipt": false,
                    "handwriting": false,
                    "illustration": false,
                    "qrCode": false,
                },
                "keys": [
                    { "kind": "cloud", "deviceId": null, "key": "cloud-b" },
                    { "kind": "deviceLocal", "deviceId": bens_device, "key": "local-b" },
                ],
            })
        );
    }

    #[tokio::test]
    async fn shows_the_camera_and_location_from_the_metadata_of_the_primary_resource() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let metadata = json!({
            "File:MIMEType": "image/jpeg",
            "IFD0:Make": "FUJIFILM",
            "IFD0:Model": "X-T5",
            "ExifIFD:LensModel": "XF16-55mmF2.8 R LM WR",
            "Composite:GPSLatitude": 47.5596,
            "Composite:GPSLongitude": -7.5886,
        });
        app.sql("UPDATE resources SET metadata = ?1 WHERE asset_id = ?2", [metadata.to_string(), id.to_string()]).await;

        let asset = app.send(get(&format!("/api/assets/{id}"), &anna)).await.json();

        assert_eq!(asset["camera"], json!({ "make": "FUJIFILM", "model": "X-T5", "lens": "XF16-55mmF2.8 R LM WR" }));
        assert_eq!(asset["location"], json!({ "latitude": 47.5596, "longitude": -7.5886, "altitude": null }));

        app.sql(
            "UPDATE resources SET metadata = '{\"File:MIMEType\": \"image/png\"}' WHERE asset_id = ?1",
            [id.to_string()],
        )
        .await;
        let plain = app.send(get(&format!("/api/assets/{id}"), &anna)).await.json();
        assert_eq!((&plain["camera"], &plain["location"]), (&Value::Null, &Value::Null));
    }

    #[tokio::test]
    async fn an_asset_the_user_cannot_see_is_not_found() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        let hidden = asset(&app, &anna).await;
        app.sql("UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", [hidden.to_string()]).await;

        for (session, uri) in [
            (&ben, format!("/api/assets/{id}")),
            (&anna, format!("/api/assets/{hidden}")),
            (&anna, format!("/api/assets/{}", Uuid::now_v7())),
        ] {
            let response = app.send(get(&uri, session)).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        }
        assert_eq!(app.send(get("/api/assets/nope", &anna)).await.error(), "invalid_request");
        let own = app.send(get(&format!("/api/assets/{id}"), &anna)).await.json();
        assert_eq!((&own["capture"], &own["keys"]), (&Value::Null, &json!([])));
    }

    /// Stores `bytes` as the original of the asset's only resource, with the given name and media type.
    async fn original_of(app: &TestApp, asset: Uuid, bytes: &[u8], name: Option<&str>, mime: Option<&str>) -> String {
        let sha = "a".repeat(64);
        let path = app.state().storage().original_path(sha.parse().expect("hash"));
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, bytes).expect("original");
        app.sql(
            "UPDATE resources SET original_filename = ?1, mime_type = ?2 WHERE asset_id = ?3",
            (name.map(str::to_owned), mime.map(str::to_owned), asset.to_string()),
        )
        .await;
        let uri = format!("/api/assets/{asset}/resources/{{}}/original");
        let resource = app.query_text("SELECT id FROM resources").await;
        uri.replace("{}", &resource)
    }

    #[tokio::test]
    async fn serves_an_original_with_its_type_name_and_ranges() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let uri = original_of(&app, id, b"original bytes", Some("Ferien \"Süd\".heic"), Some("image/heic")).await;

        let whole = app.send(get(&uri, &anna)).await;
        let part = app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=9-").empty()).await;
        let outside =
            app.send(request(Method::GET, &uri).session(&anna).header(header::RANGE, "bytes=99-").empty()).await;

        assert_eq!((whole.status, &whole.body[..]), (StatusCode::OK, &b"original bytes"[..]));
        let headers = &whole.headers;
        assert_eq!(headers[header::CONTENT_TYPE], "image/heic");
        assert_eq!(
            headers[header::CONTENT_DISPOSITION],
            "inline; filename=\"Ferien _S_d_.heic\"; filename*=UTF-8''Ferien%20%22S%C3%BCd%22.heic"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], "default-src 'none'; sandbox");
        assert_eq!((part.status, &part.body[..]), (StatusCode::PARTIAL_CONTENT, &b"bytes"[..]));
        assert_eq!(part.headers[header::CONTENT_RANGE], "bytes 9-13/14");
        assert_eq!(outside.status, StatusCode::RANGE_NOT_SATISFIABLE);

        let kept = headers[header::LAST_MODIFIED].to_str().expect("a date");
        let ask_again =
            || app.send(request(Method::GET, &uri).session(&anna).header(header::IF_MODIFIED_SINCE, kept).empty());
        assert_eq!(ask_again().await.status, StatusCode::NOT_MODIFIED);
        app.sql("INSERT INTO hidden_assets SELECT user_id, ?1, 'c', 1, 1 FROM sessions", [id.to_string()]).await;
        assert_eq!(ask_again().await.status, StatusCode::NOT_FOUND, "what was kept is not shown any more");
    }

    #[tokio::test]
    async fn anything_but_media_goes_out_as_plain_bytes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;

        for (mime, name, expected_type, expected_name) in [
            (
                Some("text/html"),
                Some("page.html"),
                "application/octet-stream",
                r#"inline; filename="page.html"; filename*=UTF-8''page.html"#,
            ),
            (None, None, "application/octet-stream", "inline"),
            (
                Some("video/quicktime"),
                Some("a\\b"),
                "video/quicktime",
                "inline; filename=\"a_b\"; filename*=UTF-8''a%5Cb",
            ),
        ] {
            let uri = original_of(&app, id, b"<script>", name, mime).await;
            let response = app.send(get(&uri, &anna)).await;
            assert_eq!(response.headers[header::CONTENT_TYPE], expected_type);
            assert_eq!(response.headers[header::CONTENT_DISPOSITION], expected_name);
        }
    }

    #[tokio::test]
    async fn an_original_is_found_only_through_a_visible_asset_it_belongs_to() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        let uri = original_of(&app, id, b"bytes", None, None).await;
        let other = asset(&app, &anna).await;
        let resource = app.query_text("SELECT id FROM resources ORDER BY id LIMIT 1").await;
        let error = |response: TestResponse| (response.status, response.error());

        assert_eq!(error(app.send(get(&uri, &ben)).await), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
        let wrong_asset = format!("/api/assets/{other}/resources/{resource}/original");
        assert_eq!(
            error(app.send(get(&wrong_asset, &anna)).await),
            (StatusCode::NOT_FOUND, "resource_not_found".to_owned())
        );
        let malformed = format!("/api/assets/{id}/resources/nope/original");
        assert_eq!(
            error(app.send(get(&malformed, &anna)).await),
            (StatusCode::BAD_REQUEST, "invalid_request".to_owned())
        );
        std::fs::remove_file(app.state().storage().original_path("a".repeat(64).parse().expect("hash")))
            .expect("removed");
        assert_eq!(error(app.send(get(&uri, &anna)).await), (StatusCode::INTERNAL_SERVER_ERROR, "internal".to_owned()));
    }

    /// Adds a resource of the given kind, whose original is `file` and which could be read, to the asset.
    async fn add_resource(app: &TestApp, asset: Uuid, file: &std::path::Path, kind: &str) -> Uuid {
        let staged =
            app.state().storage().stage(&std::fs::read(file).expect("file")[..], u64::MAX).await.expect("stage");
        let sha256 = app.state().storage().place(staged).await.expect("place").sha256.to_string();
        let metadata = app.state().media().read(file).await.expect("metadata").raw;
        let resource = Uuid::now_v7();
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)", [sha256.clone()]).await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
             VALUES (?1, ?2, ?3, 'photo', ?4, 1, ?5, 0)",
            [
                resource.to_string(),
                asset.to_string(),
                sha256,
                serde_json::Value::Object(metadata).to_string(),
                kind.to_owned(),
            ],
        )
        .await;
        resource
    }

    #[tokio::test]
    async fn the_preview_of_a_resource_is_made_when_it_is_asked_for() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let resource = add_resource(&app, id, &fixtures::picture(dir.path(), "a.png", 0), "image").await;
        let uri = format!("/api/assets/{id}/resources/{resource}/preview");

        for _ in 0..2 {
            let response = app.send(get(&uri, &anna)).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "not_ready".to_owned()));
        }
        assert_eq!(
            app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'preview_resource' AND priority = 0", []).await,
            1
        );
        run_now(app.state(), Job::PreviewResource(PreviewResource { asset: id, resource })).await.expect("made");

        let response = app.send(get(&uri, &anna)).await;
        assert_eq!((response.status, &response.body[..2]), (StatusCode::OK, &[0xff, 0xd8][..]), "a JPEG");
        assert_eq!(response.headers[header::CONTENT_TYPE], "image/jpeg");
        assert_eq!(response.headers[header::CACHE_CONTROL], "private, no-cache");
        let known = request(Method::GET, &uri)
            .session(&anna)
            .header(header::IF_NONE_MATCH, response.headers[header::ETAG].to_str().expect("ASCII"))
            .empty();
        assert_eq!(app.send(known).await.status, StatusCode::NOT_MODIFIED);
        assert!(!app.state().derived().path(id, Rendition::Preview).exists(), "the preview of the asset is another");
    }

    #[tokio::test]
    async fn the_preview_of_a_resource_that_failed_for_good_is_unavailable() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let resource = app.query_text("SELECT id FROM resources").await;
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, attempts, run_after, created_at, updated_at) \
             VALUES ('j', 'preview_resource', ?1, 0, 'failed', 5, 0, 0, 0)",
            [format!(r#"{{"asset":"{id}","resource":"{resource}"}}"#)],
        )
        .await;

        let response = app.send(get(&format!("/api/assets/{id}/resources/{resource}/preview"), &anna)).await;

        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "rendition_unavailable".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 1);
    }

    #[tokio::test]
    async fn the_preview_of_a_resource_has_the_rights_of_its_original() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        let other = asset(&app, &anna).await;
        let dir = tempfile::tempdir().expect("temporary directory");
        let photo = add_resource(&app, id, &fixtures::picture(dir.path(), "a.jpg", 0), "image").await;
        let video = add_resource(&app, id, &fixtures::video(dir.path(), "a.mp4"), "video").await;
        let of = |asset: Uuid, resource: Uuid| format!("/api/assets/{asset}/resources/{resource}/preview");

        for (uri, session, error) in [
            (of(id, photo), &ben, "asset_not_found"),
            (of(Uuid::now_v7(), photo), &anna, "asset_not_found"),
            (of(other, photo), &anna, "resource_not_found"),
            (of(id, video), &anna, "resource_not_found"),
        ] {
            let response = app.send(get(&uri, session)).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, error.to_owned()), "{uri}");
        }
        assert_eq!(app.send(request(Method::GET, &of(id, photo)).empty()).await.status, StatusCode::UNAUTHORIZED);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing is made for them");
    }
}
