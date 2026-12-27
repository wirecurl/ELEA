//! Whom an album's owner shares it with. A member may read that and leave.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{AlbumMemberUpdate, AlbumSharing, AlbumSharingUpdate, ErrorBody};
use uuid::Uuid;

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "show_album_sharing",
    path = "/api/albums/{id}/sharing",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An album of the user's or shared with them")),
    responses(
        (status = OK, description = "Who the album is shared with", body = AlbumSharing),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn sharing(
    State(state): State<AppState>,
    auth: Auth,
    Path(album): Path<Uuid>,
) -> Result<axum::Json<AlbumSharing>, Error> {
    let sharing = state
        .store()
        .read(move |conn| {
            db::album_access::role(conn, auth.user, album)?;
            Ok::<_, Error>(db::album_members::sharing(conn, auth.user, album)?)
        })
        .await?;
    Ok(axum::Json(sharing))
}

#[utoipa::path(
    put,
    operation_id = "replace_album_sharing",
    path = "/api/albums/{id}/sharing",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's albums")),
    request_body = AlbumSharingUpdate,
    responses(
        (status = OK, description = "How the album is shared now", body = AlbumSharing),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn update_sharing(
    State(state): State<AppState>,
    auth: Auth,
    Path(album): Path<Uuid>,
    Json(body): Json<AlbumSharingUpdate>,
) -> Result<axum::Json<AlbumSharing>, Error> {
    let sharing = state
        .change(move |tx| {
            db::album_access::check_owner(tx, auth.user, album)?;
            db::album_members::set_downloads(tx, album, body.allow_downloads)?;
            Ok::<_, Error>(db::album_members::sharing(tx, auth.user, album)?)
        })
        .await?;
    Ok(axum::Json(sharing))
}

#[utoipa::path(
    put,
    operation_id = "put_album_member",
    path = "/api/albums/{id}/members/{userId}",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "One of the user's albums"),
        ("userId" = Uuid, Path, description = "Whom to share it with, or who has it already"),
    ),
    request_body = AlbumMemberUpdate,
    responses(
        (status = OK, description = "How the album is shared now. A new member finds it among their albums and gets a notice", body = AlbumSharing),
        (status = BAD_REQUEST, description = "`invalid_request`, also for the owner themself", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`, or `user_not_found` for unknown and disabled users", body = ErrorBody),
        (status = CONFLICT, description = "`smart_album` for a contributor of an album that fills itself, `future_photos_not_accepted` for a new member of one without `acceptsFuturePhotos`, `album_not_shareable` when its criteria leave something out", body = ErrorBody),
    )
)]
pub(super) async fn put(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, user)): Path<(Uuid, Uuid)>,
    Json(body): Json<AlbumMemberUpdate>,
) -> Result<axum::Json<AlbumSharing>, Error> {
    let now = db::now();
    let sharing = state
        .change(move |tx| {
            db::album_access::check_owner(tx, auth.user, album)?;
            db::album_members::set(tx, album, user, body, now)?;
            Ok::<_, Error>(db::album_members::sharing(tx, auth.user, album)?)
        })
        .await?;
    Ok(axum::Json(sharing))
}

#[utoipa::path(
    delete,
    operation_id = "remove_album_member",
    path = "/api/albums/{id}/members/{userId}",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "One of the user's albums, or one shared with them"),
        ("userId" = Uuid, Path, description = "A member of it; a member other than the owner names only themself, to leave"),
    ),
    responses(
        (status = NO_CONTENT, description = "The user no longer reaches the album, and what they added is no longer in it"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for another member of an album shared with the user, or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found` or `album_member_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn remove(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, user)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, Error> {
    let now = db::now();
    state
        .change(move |tx| {
            if user == auth.user {
                db::album_access::role(tx, auth.user, album)?;
            } else {
                db::album_access::check_owner(tx, auth.user, album)?;
            }
            if db::album_members::remove(tx, album, user, now)? {
                Ok(())
            } else {
                Err(Error::not_found("album_member_not_found"))
            }
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod privacy_tests;
#[cfg(test)]
pub(crate) mod tests;
