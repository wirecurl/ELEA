//! The presets of a user, and the tables of imported looks that clients draw them with.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elea_protocol::{
    Adjustments, ErrorBody, Grain, Preset, PresetCreate, PresetFailure, PresetFailureReason, PresetImport, PresetMove,
    PresetNoteKind, PresetRename, PresetSelection, Vignette, settle,
};
use rusqlite::Connection;
use serde::Deserialize;
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use utoipa::IntoParams;
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;
use uuid::Uuid;

use super::uploads::filename;
use crate::auth::Auth;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::presets::{Contents, Found};
use crate::state::AppState;
use crate::{db, presets, validate};

/// The most presets of a user.
const MAX_PRESETS: u32 = 5000;
/// The most bytes the tables of a user's presets take.
const MAX_LUT_BYTES: i64 = 128 * 1024 * 1024;
/// The most presets one request names.
const MAX_NAMED: usize = 5000;
/// The largest list of presets: an id takes 39 bytes.
const SELECTION_LIMIT: usize = 256 * 1024;
/// The largest file to import, a ZIP of tables at most.
const MAX_FILE: usize = 64 * 1024 * 1024;
/// Files that are unpacked and read at once, each of which takes memory.
static READING: Semaphore = Semaphore::const_new(1);

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(rename))
        .routes(routes!(move_to_group).layer(DefaultBodyLimit::max(SELECTION_LIMIT)))
        .routes(routes!(delete).layer(DefaultBodyLimit::max(SELECTION_LIMIT)))
        .routes(routes!(import))
        .routes(routes!(lut))
}

#[utoipa::path(
    get,
    operation_id = "list_presets",
    path = "/api/presets",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's presets, by group and name, those without a group last", body = [Preset]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Preset>>, Error> {
    let presets = state.store().read(move |conn| Ok::<_, Error>(db::presets::list(conn, auth.user)?)).await?;
    Ok(axum::Json(presets))
}

#[utoipa::path(
    post,
    operation_id = "create_preset",
    path = "/api/presets",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    request_body = PresetCreate,
    responses(
        (status = CREATED, description = "The new preset", body = Preset),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_preset_name`, `invalid_preset_group`, `invalid_edit` when a number is out of range or nothing is set, or `unknown_look`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`too_many_presets`", body = ErrorBody),
    )
)]
async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(PresetCreate { name, group, mut adjustments }): Json<PresetCreate>,
) -> Result<(StatusCode, axum::Json<Preset>), Error> {
    let (name, group) = (name_of(&name)?, group_of(group.as_deref())?);
    if !adjustments.is_valid() || adjustments.is_neutral() {
        return Err(Error::bad_request("invalid_edit", "a setting is out of range, or nothing is set"));
    }
    settle(&mut adjustments, None, &[], None);
    let preset = Preset { id: Uuid::now_v7(), name, group, adjustments, notes: Vec::new(), created_at: now()? };
    let preset = state
        .store()
        .write(move |tx| {
            db::edits::check_look(tx, auth.user, &preset.adjustments)?;
            if let Some(PresetFailureReason::Full) = insert(tx, auth.user, &preset)? {
                return Err(Error::conflict("too_many_presets", "the user has as many presets as there may be"));
            }
            Ok(preset)
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(preset)))
}

#[utoipa::path(
    patch,
    operation_id = "rename_preset",
    path = "/api/presets/{id}",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's presets")),
    request_body = PresetRename,
    responses(
        (status = OK, description = "The preset as it is now", body = Preset),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_preset_name` or `invalid_preset_group`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`preset_not_found`", body = ErrorBody),
    )
)]
async fn rename(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Json(PresetRename { name, group }): Json<PresetRename>,
) -> Result<axum::Json<Preset>, Error> {
    let (name, group) = (name_of(&name)?, group_of(group.as_deref())?);
    let preset = state.store().write(move |tx| db::presets::rename(tx, auth.user, id, &name, group.as_deref())).await?;
    Ok(axum::Json(preset))
}

#[utoipa::path(
    post,
    operation_id = "move_presets",
    path = "/api/presets/move",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    request_body = PresetMove,
    responses(
        (status = NO_CONTENT, description = "All of them are in the group"),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_preset_group`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`preset_not_found` when one is not the user's. Nothing changed", body = ErrorBody),
    )
)]
async fn move_to_group(
    State(state): State<AppState>,
    auth: Auth,
    Json(PresetMove { preset_ids, group }): Json<PresetMove>,
) -> Result<StatusCode, Error> {
    let (ids, group) = (ids_of(preset_ids)?, group_of(group.as_deref())?);
    state.store().write(move |tx| db::presets::set_group(tx, auth.user, &ids, group.as_deref())).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    operation_id = "delete_presets",
    path = "/api/presets/delete",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    request_body = PresetSelection,
    responses(
        (status = NO_CONTENT, description = "None of them is there any more. Photos they were applied to stay as they are"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Json(PresetSelection { preset_ids }): Json<PresetSelection>,
) -> Result<StatusCode, Error> {
    let ids = ids_of(preset_ids)?;
    state.store().write(move |tx| Ok::<_, Error>(db::presets::delete(tx, auth.user, &ids)?)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
struct ImportQuery {
    /// The language of names that a file has in several, such as `de`.
    language: Option<String>,
}

#[utoipa::path(
    post,
    operation_id = "import_presets",
    path = "/api/presets/import",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    params(
        ("Elea-Filename" = String, Header, description = "The file name, percent-encoded UTF-8. Its ending says what the file is"),
        ImportQuery,
    ),
    request_body(content = Vec<u8>, content_type = "application/octet-stream", description = "A Lightroom preset (`.xmp`, `.lrtemplate`, or `.dng` with one in it), a `.cube` table, or a `.zip` of them; at most 64 MiB"),
    responses(
        (status = OK, description = "What the file gave. Files that gave nothing are listed with the reason", body = PresetImport),
        (status = BAD_REQUEST, description = "`invalid_request`, or `invalid_upload_header` when the file name is missing or malformed", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = PAYLOAD_TOO_LARGE, description = "`payload_too_large`", body = ErrorBody),
    )
)]
async fn import(
    State(state): State<AppState>,
    auth: Auth,
    Query(ImportQuery { language }): Query<ImportQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<axum::Json<PresetImport>, Error> {
    let file = filename(&headers)?;
    let bytes = axum::body::to_bytes(body, MAX_FILE).await.map_err(|_| {
        Error::client(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", "the file is larger than the server accepts")
    })?;
    let _turn = READING.acquire().await.map_err(Error::internal)?;
    let contents = tokio::task::spawn_blocking(move || presets::read(&file, &bytes, language.as_deref()))
        .await
        .map_err(Error::internal)?;
    let created_at = now()?;
    Ok(axum::Json(state.store().write(move |tx| store(tx, auth.user, contents, created_at)).await?))
}

fn store(conn: &Connection, user: Uuid, contents: Contents, created_at: OffsetDateTime) -> Result<PresetImport, Error> {
    let Contents { found, failed, ignored } = contents;
    let mut import = PresetImport { presets: Vec::new(), existing: 0, updated: 0, failed, ignored };
    for (file, Found { name, group, mut adjustments, notes, cube }) in found {
        if let (Some(cube), Some(look)) = (&cube, &mut adjustments.look) {
            look.lut = Some(db::luts::insert(conn, cube)?);
        }
        // The exposure of one imported before 12 goes on changing light as it did.
        let before = Adjustments { process: None, ..adjustments.clone() };
        let is_there = |adjustments: &Adjustments| {
            Ok::<_, rusqlite::Error>(!db::presets::same(conn, user, &name, group.as_deref(), adjustments)?.is_empty())
        };
        if is_there(&adjustments)? || is_there(&before)? {
            import.existing += 1;
            continue;
        }
        if let Some(id) = imported_before(conn, user, &name, group.as_deref(), &before)? {
            db::presets::replace(conn, user, id, &before, &notes)?;
            import.updated += 1;
            continue;
        }
        let preset = Preset { id: Uuid::now_v7(), name, group, adjustments, notes, created_at };
        match insert(conn, user, &preset)? {
            None => import.presets.push(preset),
            Some(reason) => import.failed.push(PresetFailure { file, reason, notes: preset.notes }),
        }
    }
    db::luts::prune(conn)?;
    Ok(import)
}

/// The preset that the same file gave when some of its settings could only be noted. Without a note on each of them the
/// preset has another origin.
fn imported_before(
    conn: &Connection,
    user: Uuid,
    name: &str,
    group: Option<&str>,
    adjustments: &Adjustments,
) -> rusqlite::Result<Option<Uuid>> {
    // The import may be from before sharpness and noise were drawn, from before grain was, or from before any of these was.
    let old = adjustments.without_detail();
    let older = Adjustments { grain: Grain::default(), ..old.clone() };
    let oldest =
        Adjustments { texture: 0.0, clarity: 0.0, dehaze: 0.0, vignette: Vignette::default(), ..older.clone() };
    let drawn = [
        (adjustments.sharpness.amount, PresetNoteKind::Sharpening),
        (adjustments.noise, PresetNoteKind::NoiseReduction),
        (adjustments.color_noise, PresetNoteKind::NoiseReduction),
        (adjustments.grain.amount, PresetNoteKind::Grain),
        (adjustments.texture, PresetNoteKind::Texture),
        (adjustments.clarity, PresetNoteKind::Clarity),
        (adjustments.dehaze, PresetNoteKind::Dehaze),
        (adjustments.vignette.amount, PresetNoteKind::Vignette),
    ];
    for (before, drawn_since) in [(old, &drawn[..3]), (older, &drawn[..4]), (oldest, &drawn[..])] {
        let missing: Vec<_> =
            drawn_since.iter().filter_map(|(amount, kind)| (*amount != 0.0).then_some(*kind)).collect();
        let is_noted = |preset: &Preset| missing.iter().all(|kind| preset.notes.iter().any(|note| note.kind == *kind));
        let same = db::presets::same(conn, user, name, group, &before)?;
        if let Some(preset) = same.into_iter().find(|preset| !missing.is_empty() && is_noted(preset)) {
            return Ok(Some(preset.id));
        }
    }
    Ok(None)
}

/// Adds the preset unless the user would have too much, and says so then.
fn insert(conn: &Connection, user: Uuid, preset: &Preset) -> rusqlite::Result<Option<PresetFailureReason>> {
    if db::presets::count(conn, user)? >= MAX_PRESETS {
        return Ok(Some(PresetFailureReason::Full));
    }
    db::presets::insert(conn, user, preset)?;
    if db::luts::size_of_presets(conn, user)? > MAX_LUT_BYTES {
        db::presets::delete(conn, user, &[preset.id])?;
        return Ok(Some(PresetFailureReason::Full));
    }
    Ok(None)
}

#[utoipa::path(
    get,
    operation_id = "show_lut",
    path = "/api/luts/{sha256}",
    tag = "presets",
    security(("session" = []), ("device" = [])),
    params(("sha256" = String, Path, description = "The `lut` of a look")),
    responses(
        (status = OK, description = "The table of an imported look: the bytes `ELUT`, its dimensions (1 or 3) and steps per side as `u32`, the first and the last colour of its domain and then its colours, red fastest, each as three `f32`; all little-endian. It never changes", content_type = "application/octet-stream"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`lut_not_found` when neither a preset of the user nor a photo they see has or had it", body = ErrorBody),
    )
)]
async fn lut(State(state): State<AppState>, auth: Auth, Path(sha256): Path<String>) -> Result<Response, Error> {
    let content = state
        .store()
        .read(move |conn| {
            let visible = db::luts::is_visible(conn, auth.user, &sha256)?;
            Ok::<_, Error>(if visible { db::luts::find(conn, &sha256)? } else { None })
        })
        .await?
        .ok_or_else(|| Error::not_found("lut_not_found"))?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream")),
        (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=31536000, immutable")),
    ];
    Ok((headers, content).into_response())
}

fn now() -> Result<OffsetDateTime, Error> {
    OffsetDateTime::now_utc().replace_nanosecond(0).map_err(Error::internal)
}

fn name_of(name: &str) -> Result<String, Error> {
    validate::display_name(name, "invalid_preset_name")
}

fn group_of(group: Option<&str>) -> Result<Option<String>, Error> {
    group.map(|group| validate::display_name(group, "invalid_preset_group")).transpose()
}

fn ids_of(ids: Vec<Uuid>) -> Result<Vec<Uuid>, Error> {
    if ids.is_empty() || ids.len() > MAX_NAMED {
        return Err(Error::invalid_request("presetIds holds 1 to 5000 presets"));
    }
    Ok(ids)
}

#[cfg(test)]
pub(super) mod tests;
