//! Finding the subject of a photo, its sky or the persons in it for an edit of it alone or of what is around it.

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{ErrorBody, PhotoPersons, SubjectKind, SubjectMap};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::assets::render;
use crate::auth::Auth;
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::jobs::{Derive, Job, Priority};
use crate::state::AppState;
use crate::subjects::{Found, TooMany, Trouble, file_hash, look};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(find)).routes(routes!(persons)).routes(routes!(map))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct SubjectQuery {
    /// What to look for. Left out for what the photo is of. Not `person` or `everyone`: those have a request of their own.
    #[serde(default)]
    #[param(inline = false)]
    kind: SubjectKind,
}

#[utoipa::path(
    post,
    operation_id = "find_subject",
    path = "/api/assets/{id}/subject",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A photo"), SubjectQuery),
    responses(
        (status = OK, description = "The map of the subject or the sky, for `subject` of a mask of this kind, or `null` when the photo has no clear one. What is known comes at once, else it takes from some seconds up to a minute. Whoever gives up may ask again: the server goes on with what it has begun and remembers it, and drops what nobody waits for any more before its turn", body = SubjectMap),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while the preview of the photo is being made, ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed` or `not_a_photo`; `subjects_disabled` when admins turned it off; `model_not_ready` until the models for this kind are downloaded", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_subjects`: too many photos wait, of the user or of all", body = ErrorBody),
        (status = SERVICE_UNAVAILABLE, description = "`not_enough_memory` when the server has too little free for the model now, or `subject_failed`", body = ErrorBody),
    )
)]
async fn find(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
    Query(SubjectQuery { kind }): Query<SubjectQuery>,
) -> Result<axum::Json<SubjectMap>, Error> {
    if matches!(kind, SubjectKind::Person | SubjectKind::Everyone) {
        return Err(Error::invalid_request("the persons of a photo are found together"));
    }
    match look_for(&state, auth.user, asset, kind).await? {
        Found::Map(map) => Ok(axum::Json(SubjectMap { map })),
        Found::Persons(_) => Err(failed()),
    }
}

#[utoipa::path(
    post,
    operation_id = "find_persons",
    path = "/api/assets/{id}/persons",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A photo")),
    responses(
        (status = OK, description = "The persons in the photo, each with the map for `subject` of a mask of a `person`, and where there are at least two the map for one of `everyone`. They are told apart and not recognised: this knows no faces and no names. What is known comes at once, else it takes some seconds. Whoever gives up may ask again: the server goes on with what it has begun and remembers it, and drops what nobody waits for any more before its turn", body = PhotoPersons),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while the preview of the photo is being made, ask again later; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = CONFLICT, description = "`asset_trashed` or `not_a_photo`; `subjects_disabled` when admins turned it off; `model_not_ready` until the models for the sky are downloaded, one of which finds persons as well", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_subjects`: too many photos wait, of the user or of all", body = ErrorBody),
        (status = SERVICE_UNAVAILABLE, description = "`not_enough_memory` when the server has too little free for the model now, or `subject_failed`", body = ErrorBody),
    )
)]
async fn persons(
    State(state): State<AppState>,
    auth: Auth,
    Path(asset): Path<Uuid>,
) -> Result<axum::Json<PhotoPersons>, Error> {
    match look_for(&state, auth.user, asset, SubjectKind::Person).await? {
        Found::Persons(persons) => Ok(axum::Json(persons)),
        Found::Map(_) => Err(failed()),
    }
}

/// What of this kind is in a photo that `user` may edit, as it is remembered or once a model looked.
async fn look_for(state: &AppState, user: Uuid, asset: Uuid, kind: SubjectKind) -> Result<Found, Error> {
    let subjects = state.subjects();
    state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            db::assets::check_editable(conn, user, &[asset])?;
            db::edits::check_photos(conn, &[asset])?;
            if !db::settings::subjects_enabled(conn)? {
                return Err(Error::conflict("subjects_disabled", "finding subjects is turned off"));
            }
            Ok(())
        })
        .await?;
    let Some(source) = file_hash(&state.derived().path(asset, Rendition::Preview)).await? else {
        return Err(missing_preview(state, asset).await?);
    };
    let model = subjects.model_of(kind);
    let known = move |conn: &Connection| {
        Ok::<_, Error>(match kind {
            SubjectKind::Person => db::subjects::persons(conn, asset, model, &source)?.map(Found::Persons),
            _ => db::subjects::found(conn, asset, kind, model, &source)?.map(Found::Map),
        })
    };
    if let Some(found) = state.store().read(known).await? {
        return Ok(found);
    }
    if !subjects.finder(kind).ready() {
        return Err(not_ready());
    }
    let (mut answer, place) = subjects.ask(asset, kind, user).map_err(|TooMany| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_subjects", "too many photos wait for their subject")
    })?;
    if let Some(place) = place {
        // On its own, so that what has begun goes on when the client gives up.
        tokio::spawn(look(state.clone(), place));
    }
    let answer = tokio::select! {
        answer = answer.wait_for(Option::is_some) => answer.ok().and_then(|answer| answer.clone()),
        () = state.stopped() => None,
    };
    match answer.unwrap_or(Err(Trouble::Failed)) {
        Ok(found) => Ok(found),
        Err(Trouble::NotEnoughMemory) => {
            Err(unavailable("not_enough_memory", "the server has too little free memory for the model"))
        }
        Err(Trouble::ModelDamaged) => Err(not_ready()),
        Err(Trouble::PreviewMissing) => Err(missing_preview(state, asset).await?),
        Err(Trouble::Gone) => Err(Error::not_found("asset_not_found")),
        Err(Trouble::Failed) => Err(failed()),
    }
}

async fn missing_preview(state: &AppState, asset: Uuid) -> Result<Error, Error> {
    render(state, Job::Derive(Derive { asset }), Priority::Upload).await
}

fn not_ready() -> Error {
    Error::conflict("model_not_ready", "the model is not downloaded yet")
}

fn failed() -> Error {
    unavailable("subject_failed", "the subject could not be looked for")
}

fn unavailable(code: &'static str, message: &'static str) -> Error {
    Error::client(StatusCode::SERVICE_UNAVAILABLE, code, message)
}

#[utoipa::path(
    get,
    operation_id = "subject_map",
    path = "/api/assets/{id}/subject/{map}",
    tag = "assets",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "A photo"),
        ("map" = String, Path, description = "The `map` of its subject, its sky or a person, or of a mask of one of its edits"),
    ),
    responses(
        (status = OK, description = "Where the subject, the sky or the person is: a PNG in 8-bit grey of the shape of the photo as its file is displayed, before any turn or crop, and up to 512 pixels long. 255 is all subject, 0 is none. It never changes and stays as long as the photo", content_type = "image/png"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found` or `map_not_found`", body = ErrorBody),
    )
)]
async fn map(
    State(state): State<AppState>,
    auth: Auth,
    Path((asset, map)): Path<(Uuid, String)>,
) -> Result<Response, Error> {
    let png = state
        .store()
        .read(move |conn| {
            if !db::assets::is_visible(conn, auth.user, asset)? {
                return Err(Error::not_found("asset_not_found"));
            }
            db::subjects::map(conn, asset, &map)?.ok_or_else(|| Error::not_found("map_not_found"))
        })
        .await?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("image/png")),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable")),
    ];
    Ok((headers, png).into_response())
}

#[cfg(test)]
mod tests;
