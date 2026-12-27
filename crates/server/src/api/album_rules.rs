//! The criteria of smart albums: what they may be, what they match before they are saved, and what there is to choose.

use std::collections::HashSet;
use std::hash::Hash;

use axum::extract::State;
use elea_protocol::{
    AlbumCriteria, AlbumPreview, AlbumPreviewRequest, AlbumRule, CameraSummary, ErrorBody, KeywordSummary,
    KeywordsMatch, RuleDates, RuleSpan, RuleTime, RuleYear, TimelineScope,
};
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use super::commands::keyword_of;
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::state::AppState;

/// The most entries a list of a rule holds.
const MAX_ENTRIES: usize = 10;
/// The longest make and model of a camera, in characters.
const MAX_CAMERA: usize = 200;

fn invalid(message: &'static str) -> Error {
    Error::bad_request("invalid_album_rule", message)
}

/// Checks a rule and leaves each entry of its lists there once.
pub(super) fn album_rule(mut rule: AlbumRule) -> Result<AlbumRule, Error> {
    if rule.version != rule.needed_version() {
        return Err(invalid(
            "the version of a rule is 1, 2 with a collection, 3 with a rating or keywords, or 4 for all of the keywords or no stars",
        ));
    }
    each_once(&mut rule.people)?;
    each_once(&mut rule.without_people)?;
    each_once(&mut rule.places)?;
    each_once(&mut rule.without_places)?;
    each_once(&mut rule.cameras)?;
    each_once(&mut rule.contributors)?;
    each_once(&mut rule.albums)?;
    let named = |name: &str| name.chars().count() <= MAX_CAMERA;
    if !rule.cameras.iter().all(|camera| named(&camera.model) && camera.make.as_deref().is_none_or(named)) {
        return Err(invalid("the name of a camera is too long"));
    }
    if rule.rating.is_some_and(|stars| !(1..=5).contains(&stars)) {
        return Err(invalid("a rating is 1 to 5 stars"));
    }
    if rule.rating.is_some() && rule.unrated {
        return Err(invalid("rating and unrated exclude each other"));
    }
    if rule.keywords.is_empty() && rule.keywords_match == KeywordsMatch::All {
        return Err(invalid("all of no keywords say nothing"));
    }
    let mut keys = HashSet::new();
    let mut keywords = Vec::with_capacity(rule.keywords.len());
    for name in &rule.keywords {
        let keyword = keyword_of(name).map_err(|_| invalid("a keyword has 1 to 100 characters in one line"))?;
        if keys.insert(keyword.key) {
            keywords.push(keyword.name);
        }
    }
    rule.keywords = keywords;
    each_once(&mut rule.keywords)?;
    match rule.time {
        Some(RuleTime::Year(RuleYear { year })) if !(1800..=9998).contains(&year) => {
            return Err(invalid("a year is between 1800 and 9998"));
        }
        Some(RuleTime::Dates(RuleDates { from: None, to: None })) => {
            return Err(invalid("dates have a first or a last day"));
        }
        Some(RuleTime::Dates(RuleDates { from: Some(from), to: Some(to) })) if from > to => {
            return Err(invalid("the first day comes after the last"));
        }
        Some(RuleTime::Last(RuleSpan { count, .. })) if !(1..=1000).contains(&count) => {
            return Err(invalid("a time up to today is 1 to 1000 days or months long"));
        }
        _ => {}
    }
    if rule.scope == TimelineScope::All
        && rule.people.is_empty()
        && rule.without_people.is_empty()
        && rule.time.is_none()
        && rule.places.is_empty()
        && rule.without_places.is_empty()
        && rule.kind.is_none()
        && !rule.favourites
        && rule.cameras.is_empty()
        && rule.contributors.is_empty()
        && rule.albums.is_empty()
        && rule.collection.is_none()
        && rule.rating.is_none()
        && !rule.unrated
        && rule.keywords.is_empty()
    {
        return Err(invalid("a rule has at least one criterion"));
    }
    Ok(rule)
}

fn each_once<T: Clone + Eq + Hash>(entries: &mut Vec<T>) -> Result<(), Error> {
    let mut seen = HashSet::new();
    entries.retain(|entry| seen.insert(entry.clone()));
    if entries.len() > MAX_ENTRIES { Err(invalid("a list of a rule holds at most 10 entries")) } else { Ok(()) }
}

#[utoipa::path(
    get,
    operation_id = "get_album_criteria",
    path = "/api/albums/{id}/criteria",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's smart albums")),
    responses(
        (status = OK, description = "The criteria as they stand now", body = AlbumCriteria),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`album_forbidden` for an album shared with the user, whom its criteria are not told", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`not_a_smart_album`", body = ErrorBody),
    )
)]
pub(super) async fn criteria(
    State(state): State<AppState>,
    auth: Auth,
    Path(album): Path<Uuid>,
) -> Result<axum::Json<AlbumCriteria>, Error> {
    let criteria = state
        .store()
        .read(move |conn| {
            db::album_access::check_owner(conn, auth.user, album)?;
            let rule = db::album_rules::rule(conn, album)?
                .ok_or_else(|| Error::conflict("not_a_smart_album", "the album is filled by hand"))?;
            Ok::<_, Error>(db::album_rules::criteria(conn, auth.user, rule)?)
        })
        .await?;
    Ok(axum::Json(criteria))
}

#[utoipa::path(
    post,
    operation_id = "preview_smart_album",
    path = "/api/albums/preview",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    request_body = AlbumPreviewRequest,
    responses(
        (status = OK, description = "What a smart album of the user's with this rule would show now; nothing is saved", body = AlbumPreview),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_album_rule`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
pub(super) async fn preview(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<AlbumPreviewRequest>,
) -> Result<axum::Json<AlbumPreview>, Error> {
    let rule = album_rule(body.rule)?;
    let preview =
        state.store().read(move |conn| Ok::<_, Error>(db::album_rules::preview(conn, auth.user, rule)?)).await?;
    Ok(axum::Json(preview))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct ScopeQuery {
    scope: TimelineScope,
}

#[utoipa::path(
    get,
    operation_id = "list_cameras",
    path = "/api/cameras",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(ScopeQuery),
    responses(
        (status = OK, description = "The cameras of the assets in the libraries of the scope, outside the archive and the trash, the one with the most first", body = [CameraSummary]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn cameras(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ScopeQuery>,
) -> Result<axum::Json<Vec<CameraSummary>>, Error> {
    let cameras =
        state.store().read(move |conn| Ok::<_, Error>(db::album_rules::cameras(conn, auth.user, query.scope)?)).await?;
    Ok(axum::Json(cameras))
}

#[utoipa::path(
    get,
    operation_id = "list_keywords",
    path = "/api/keywords",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(ScopeQuery),
    responses(
        (status = OK, description = "The keywords of the assets in the libraries of the scope, outside the archive and the trash, the one with the most first", body = [KeywordSummary]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn keywords(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ScopeQuery>,
) -> Result<axum::Json<Vec<KeywordSummary>>, Error> {
    let keywords =
        state.store().read(move |conn| Ok::<_, Error>(db::labels::keywords(conn, auth.user, query.scope)?)).await?;
    Ok(axum::Json(keywords))
}

#[cfg(test)]
pub(crate) mod tests;
