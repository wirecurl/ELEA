//! The user's imports of Google Takeouts, folders and archives. Nobody else learns that one exists.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Import, ImportCreate, ImportOptions, ImportReport, ImportState, Imports, LibraryKind};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::{Json, Path, Query};
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;
use crate::{db, imports};

pub(super) mod files;
pub(super) mod folders;

/// How many remarks a page of the report has.
const REPORT_PAGE: u16 = 500;

/// Where a page of the report starts.
#[derive(Debug, Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub(super) struct ReportQuery {
    /// The `next` of the page before.
    after: Option<i64>,
}

#[utoipa::path(
    get,
    operation_id = "list_imports",
    path = "/api/imports",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's imports, newest first", body = Imports),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Imports>, Error> {
    let is_configured = state.config().import_dir.is_some();
    let (imports, folder_available) = state
        .store()
        .read(move |conn| {
            Ok::<_, Error>((db::imports::list(conn, auth.user)?, is_configured && folders::is_allowed(conn, auth)?))
        })
        .await?;
    let imports = imports.into_iter().map(|import| shown(&state, import)).collect();
    Ok(axum::Json(Imports { imports, folder_available }))
}

#[utoipa::path(
    post,
    operation_id = "create_import",
    path = "/api/imports",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    request_body = ImportCreate,
    responses(
        (status = CREATED, description = "The import, which takes files at `/api/imports/{id}/files`; one of a folder on the server is looked through at once instead", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `import_folder_not_allowed`: only admins import from the server's folder", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_folder_not_found`: the server offers none, or the folder is gone or closed to it", body = ErrorBody),
        (status = CONFLICT, description = "`import_open`: another import of the user is not over yet", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<ImportCreate>,
) -> Result<(StatusCode, axum::Json<Import>), Error> {
    let folder = match body.folder {
        Some(folder) => {
            state.store().read(move |conn| folders::check_allowed(conn, auth)).await?;
            let (root, folder) = (imports::server_folder(&state)?, folders::checked(&folder)?);
            let path = folder.clone();
            let is_there =
                tokio::task::spawn_blocking(move || root.has(path.as_ref())).await.map_err(Error::internal)?;
            if !is_there {
                return Err(Error::not_found("import_folder_not_found"));
            }
            Some(folder)
        }
        None => None,
    };
    let (id, now) = (Uuid::now_v7(), db::now());
    let import = state
        .store()
        .write(move |tx| {
            db::imports::create(tx, auth.user, id, folder.as_deref(), now)?;
            if folder.is_some() {
                jobs::enqueue(tx, &Job::Import(jobs::Import { import: id }), Priority::Upload)?;
            }
            Ok::<_, Error>(db::imports::get(tx, id)?)
        })
        .await?;
    state.jobs_queued();
    Ok((StatusCode::CREATED, axum::Json(shown(&state, import))))
}

#[utoipa::path(
    get,
    operation_id = "show_import",
    path = "/api/imports/{id}",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn show(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    let import = state
        .store()
        .read(move |conn| {
            db::imports::state_of(conn, auth.user, id)?;
            Ok::<_, Error>(db::imports::get(conn, id)?)
        })
        .await?;
    Ok(axum::Json(shown(&state, import)))
}

#[utoipa::path(
    delete,
    operation_id = "delete_import",
    path = "/api/imports/{id}",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = NO_CONTENT, description = "The import and its uploaded files are gone; it changed nothing"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_started`: it brought something already, so it is cancelled instead", body = ErrorBody),
    )
)]
pub(super) async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    state
        .store()
        .write(move |tx| {
            db::imports::state_of(tx, auth.user, id)?;
            db::imports::delete_unstarted(tx, id)
        })
        .await?;
    imports::remove_files(&state, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    operation_id = "scan_import",
    path = "/api/imports/{id}/scan",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import, whose files are looked through; the preview is there once it is `ready`", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `import_folder_not_allowed` any more", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_files_missing` when it has no files or some are still arriving, or `import_busy` when it is past this step", body = ErrorBody),
    )
)]
pub(super) async fn scan(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    advance(&state, auth, id, takes_files, move |tx, now| {
        check_source(tx, auth, id)?;
        db::imports::scan(tx, id, now)
    })
    .await
}

#[utoipa::path(
    post,
    operation_id = "start_import",
    path = "/api/imports/{id}/start",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    request_body = ImportOptions,
    responses(
        (status = OK, description = "The import, whose photos and videos come in now", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, `import_folder_not_allowed` any more, or `not_a_member` of the shared library the photos are to go to", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`, or `shared_library_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` unless its preview is there", body = ErrorBody),
    )
)]
pub(super) async fn start(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Json(options): Json<ImportOptions>,
) -> Result<axum::Json<Import>, Error> {
    if options.library == Some(LibraryKind::Shared) {
        state.store().read(move |conn| db::libraries::shared_of_member(conn, auth.user)).await?;
    }
    let ready = |current, _| current == ImportState::Ready;
    advance(&state, auth, id, ready, move |tx, now| {
        check_source(tx, auth, id)?;
        Ok(db::imports::start(tx, id, options, now)?)
    })
    .await
}

#[utoipa::path(
    post,
    operation_id = "pause_import",
    path = "/api/imports/{id}/pause",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import, which goes on where it stopped once it is resumed", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` unless it is running", body = ErrorBody),
    )
)]
pub(super) async fn pause(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    let running = |current, _| current == ImportState::Running;
    advance(&state, auth, id, running, move |tx, now| Ok(db::imports::pause(tx, id, None, now)?)).await
}

#[utoipa::path(
    post,
    operation_id = "resume_import",
    path = "/api/imports/{id}/resume",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import, which goes on and tries again what the server failed at", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`, or `import_folder_not_allowed` any more", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` unless it is paused, or failed after it was started", body = ErrorBody),
    )
)]
pub(super) async fn resume(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    advance(&state, auth, id, rests, move |tx, now| {
        check_source(tx, auth, id)?;
        db::import_entries::retry(tx, id)?;
        Ok(db::imports::resume(tx, id, now)?)
    })
    .await
}

#[utoipa::path(
    post,
    operation_id = "cancel_import",
    path = "/api/imports/{id}/cancel",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import, which is over; what it brought stays, and its uploaded files are gone", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` unless it was started and is not over", body = ErrorBody),
    )
)]
pub(super) async fn cancel(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    let started = |current, started| current == ImportState::Running || rests(current, started);
    let import = advance(&state, auth, id, started, move |tx, now| {
        Ok(db::imports::finish(tx, id, db::imports::Over::Cancelled, now)?)
    })
    .await?;
    imports::remove_files(&state, id).await?;
    Ok(import)
}

#[utoipa::path(
    post,
    operation_id = "undo_import",
    path = "/api/imports/{id}/undo",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import")),
    responses(
        (status = OK, description = "The import, whose photos and videos go to the trash and whose albums go. Those a device or Immich has brought as well stay, and so does everything that was there before, with what the import added to it", body = Import),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_busy` unless it is over and not taken back yet, or `import_open` while the user has another import", body = ErrorBody),
    )
)]
pub(super) async fn undo(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    let over = |current, _| matches!(current, ImportState::Done | ImportState::Cancelled);
    advance(&state, auth, id, over, move |tx, now| db::imports::undo(tx, auth.user, id, now)).await
}

/// Whether a started import waits for its user.
fn rests(state: ImportState, started: bool) -> bool {
    started && matches!(state, ImportState::Paused | ImportState::Failed)
}

/// Has the user's import take a step it is `ready` for by its state and whether it was started, and lets the server
/// go on with it.
async fn advance<F>(
    state: &AppState,
    auth: Auth,
    id: Uuid,
    ready: fn(ImportState, bool) -> bool,
    step: F,
) -> Result<axum::Json<Import>, Error>
where
    F: FnOnce(&Connection, i64) -> Result<(), Error> + Send + 'static,
{
    let now = db::now();
    let import = state
        .store()
        .write(move |tx| {
            let current = db::imports::state_of(tx, auth.user, id)?;
            if !ready(current, db::imports::started(tx, id)?) {
                return Err(busy());
            }
            step(tx, now)?;
            let import = db::imports::get(tx, id)?;
            if works(import.state) {
                jobs::enqueue(tx, &Job::Import(jobs::Import { import: id }), Priority::Upload)?;
            }
            Ok::<_, Error>(import)
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(shown(state, import)))
}

#[utoipa::path(
    get,
    operation_id = "import_report",
    path = "/api/imports/{id}/report",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The import"), ReportQuery),
    responses(
        (status = OK, description = "The files that did not come in and why, and those that did with something to know about them; the next page starts after `next`", body = ImportReport),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn report(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(query): Query<ReportQuery>,
) -> Result<axum::Json<ImportReport>, Error> {
    let report = state
        .store()
        .read(move |conn| {
            db::imports::state_of(conn, auth.user, id)?;
            Ok::<_, Error>(db::import_entries::report(conn, id, query.after.unwrap_or(0), REPORT_PAGE)?)
        })
        .await?;
    Ok(axum::Json(report))
}

/// Whether the user may still read what the import does: an admin may have closed the server's folder since.
fn check_source(conn: &Connection, auth: Auth, id: Uuid) -> Result<(), Error> {
    if db::imports::folder(conn, id)?.is_some() { folders::check_allowed(conn, auth) } else { Ok(()) }
}

fn busy() -> Error {
    Error::conflict("import_busy", "the import does not take this step now")
}

/// Whether the server has something to do for an import in this state.
fn works(state: ImportState) -> bool {
    matches!(state, ImportState::Scanning | ImportState::Running | ImportState::Undoing)
}

/// The import with whether it waits for its turn.
fn shown(state: &AppState, import: Import) -> Import {
    Import { waiting: works(import.state) && state.imports().is_taken_from(import.id), ..import }
}

/// Whether files are added to and taken from an import in this state.
fn takes_files(state: ImportState, started: bool) -> bool {
    !started && matches!(state, ImportState::Collecting | ImportState::Ready | ImportState::Failed)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use crate::db;
    use crate::db::imports::{KEPT, LIFETIME};
    use crate::imports::tests::{import, show};
    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn a_user_has_one_open_import_and_can_drop_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let first = import(&app, &anna).await;
        import(&app, &ben).await;

        let second = app.send(request(Method::POST, "/api/imports").session(&anna).json(&json!({}))).await;
        assert_eq!((second.status, second.error()), (StatusCode::CONFLICT, "import_open".to_owned()));
        let dropped = app.send(request(Method::DELETE, &format!("/api/imports/{first}")).session(&anna).empty()).await;
        assert_eq!(dropped.status, StatusCode::NO_CONTENT);

        assert_eq!(show(&app, &anna, &first).await.error(), "import_not_found");
        import(&app, &anna).await;
        assert_eq!(app.query_i64("SELECT count(*) FROM imports", []).await, 2);
    }

    #[tokio::test]
    async fn imports_left_alone_go_with_their_files_and_started_ones_keep_their_report() {
        let app = TestApp::new();
        let now = db::now();
        let sessions = [app.sign_up("a", false).await, app.sign_up("b", false).await, app.sign_up("c", false).await];
        let mut imports = Vec::new();
        for session in &sessions {
            let id = import(&app, session).await;
            std::fs::create_dir(app.state().storage().imports_dir().join(&id)).expect("a directory");
            imports.push(id);
        }
        let [forgotten, started, recent] = &imports[..] else { panic!("three imports") };
        app.sql("UPDATE imports SET changed_at = ?1 WHERE id = ?2", (now - LIFETIME + 60, recent.clone())).await;
        app.sql("UPDATE imports SET changed_at = ?1 WHERE id = ?2", (now - LIFETIME, forgotten.clone())).await;
        app.sql(
            "UPDATE imports SET changed_at = ?1, started_at = 1, state = 'paused' WHERE id = ?2",
            (now - LIFETIME, started.clone()),
        )
        .await;

        crate::imports::tidy(app.state()).await.expect("tidy");

        assert_eq!(show(&app, &sessions[0], forgotten).await.error(), "import_not_found");
        let ended = show(&app, &sessions[1], started).await.json();
        assert_eq!((ended["state"].as_str(), ended["problem"].as_str()), (Some("cancelled"), Some("import_expired")));
        assert_eq!(show(&app, &sessions[2], recent).await.json()["state"], "collecting");
        let left: Vec<_> = std::fs::read_dir(app.state().storage().imports_dir()).expect("imports").collect();
        assert_eq!(left.len(), 1);

        app.sql("UPDATE imports SET changed_at = ?1 WHERE id = ?2", (now - KEPT, started.clone())).await;
        crate::imports::tidy(app.state()).await.expect("tidy");
        assert_eq!(show(&app, &sessions[1], started).await.error(), "import_not_found");
    }
}
