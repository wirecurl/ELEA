//! The user's imports of Google Takeouts, folders and archives. Nobody else learns that one exists.

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Import, ImportState, Imports};
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::Path;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;
use crate::{db, imports};

pub(super) mod files;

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
    let imports = state.store().read(move |conn| Ok::<_, Error>(db::imports::list(conn, auth.user)?)).await?;
    let imports = imports.into_iter().map(|import| shown(&state, import)).collect();
    Ok(axum::Json(Imports { imports, folder_available: false }))
}

#[utoipa::path(
    post,
    operation_id = "create_import",
    path = "/api/imports",
    tag = "imports",
    security(("session" = []), ("device" = [])),
    responses(
        (status = CREATED, description = "The import, which takes files at `/api/imports/{id}/files`", body = Import),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`import_open`: another import of the user is not over yet", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<(StatusCode, axum::Json<Import>), Error> {
    let (id, now) = (Uuid::now_v7(), db::now());
    let import = state
        .store()
        .write(move |tx| {
            db::imports::create(tx, auth.user, id, now)?;
            Ok::<_, Error>(db::imports::get(tx, id)?)
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(import)))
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
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`import_files_missing` when it has no files or some are still arriving, or `import_busy` when it is past this step", body = ErrorBody),
    )
)]
pub(super) async fn scan(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Import>, Error> {
    let now = db::now();
    let import = state
        .store()
        .write(move |tx| {
            let current = db::imports::state_of(tx, auth.user, id)?;
            if !takes_files(current, db::imports::started(tx, id)?) {
                return Err(busy());
            }
            db::imports::scan(tx, id, now)?;
            jobs::enqueue(tx, &Job::Import(jobs::Import { import: id }), Priority::Upload)?;
            Ok::<_, Error>(db::imports::get(tx, id)?)
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(shown(&state, import)))
}

fn busy() -> Error {
    Error::conflict("import_busy", "the import does not take this step now")
}

/// The import with whether it waits for its turn.
fn shown(state: &AppState, import: Import) -> Import {
    let works = matches!(import.state, ImportState::Scanning);
    Import { waiting: works && state.imports().is_taken_from(import.id), ..import }
}

/// Whether files are added to and taken from an import in this state.
fn takes_files(state: ImportState, started: bool) -> bool {
    !started && matches!(state, ImportState::Collecting | ImportState::Ready | ImportState::Failed)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};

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

        let second = app.send(request(Method::POST, "/api/imports").session(&anna).empty()).await;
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
