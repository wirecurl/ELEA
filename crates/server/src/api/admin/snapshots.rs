use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Restore, RestoreRequest, Snapshot, SnapshotChanges};
use time::OffsetDateTime;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::Admin;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::restore::runs;
use crate::state::AppState;
use crate::{snapshots, validate};

pub(in crate::api) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list, create))
        .routes(routes!(changes))
        .routes(routes!(restore))
        .routes(routes!(restore_state))
}

#[utoipa::path(
    get,
    path = "/api/admin/snapshots",
    operation_id = "list_snapshots",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The snapshots of the database, newest first", body = [Snapshot]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
async fn list(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Vec<Snapshot>>, Error> {
    Ok(axum::Json(all(&state).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/snapshots",
    operation_id = "create_snapshot",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = CREATED, description = "The new snapshot; the oldest beyond the newest 14 were deleted", body = Snapshot),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left for a copy of the database", body = ErrorBody),
    )
)]
async fn create(State(state): State<AppState>, _: Admin) -> Result<(StatusCode, axum::Json<Snapshot>), Error> {
    let name = snapshots::make(&state).await?.name;
    let made = all(&state).await?.into_iter().find(|snapshot| snapshot.name == name);
    Ok((StatusCode::CREATED, axum::Json(made.ok_or_else(|| Error::internal("the new snapshot is gone"))?)))
}

#[utoipa::path(
    get,
    path = "/api/admin/snapshots/{name}/changes",
    operation_id = "show_snapshot_changes",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("name" = String, Path, description = "The file name of the snapshot")),
    responses(
        (status = OK, description = "What going back to the snapshot would change now", body = SnapshotChanges),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
        (status = NOT_FOUND, description = "`snapshot_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`snapshot_unreadable`; `snapshot_too_new`: a newer version of the server \
          made it; or `snapshot_of_other_library`: it holds other accounts", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left for a copy of \
          the snapshot; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
    )
)]
async fn changes(
    State(state): State<AppState>,
    _: Admin,
    Path(name): Path<String>,
) -> Result<axum::Json<SnapshotChanges>, Error> {
    Ok(axum::Json(runs::compare(&state, &name).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/snapshots/{name}/restore",
    operation_id = "restore_snapshot",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("name" = String, Path, description = "The file name of the snapshot")),
    request_body = RestoreRequest,
    responses(
        (status = ACCEPTED, description = "Going back started; `GET /api/admin/restore` says how far it is", body = Restore),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_album_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`; `confirmation_required`: confirm with the password, a passkey \
          or at a linked provider first; or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`snapshot_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`restore_running`", body = ErrorBody),
    )
)]
async fn restore(
    State(state): State<AppState>,
    Admin(auth): Admin,
    Path(name): Path<String>,
    Json(body): Json<RestoreRequest>,
) -> Result<(StatusCode, axum::Json<Restore>), Error> {
    let album_name = validate::display_name(&body.album_name, "invalid_album_name")?;
    state.confirmations().require(auth.credential_id(), Instant::now())?;
    Ok((StatusCode::ACCEPTED, axum::Json(runs::go_back(&state, &name, album_name).await?)))
}

#[utoipa::path(
    get,
    path = "/api/admin/restore",
    operation_id = "show_restore",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The restore that runs, or ran last since the server started", body = Restore),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
async fn restore_state(State(state): State<AppState>, _: Admin) -> axum::Json<Restore> {
    axum::Json(state.restores().last())
}

/// Every snapshot, newest first.
pub(in crate::api) async fn all(state: &AppState) -> Result<Vec<Snapshot>, Error> {
    runs::list(state)
        .await?
        .into_iter()
        .map(|(snapshot, contents)| {
            Ok(Snapshot {
                name: snapshot.name,
                created_at: OffsetDateTime::from_unix_timestamp(snapshot.created_at).map_err(Error::internal)?,
                size: snapshot.size,
                before_restore: snapshot.kind == snapshots::Kind::BeforeRestore,
                before_update: snapshot.kind == snapshots::Kind::BeforeUpdate,
                contents,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::http::{Method, StatusCode};

    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn list(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/snapshots").session(session).empty()).await
    }

    async fn create(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::POST, "/api/admin/snapshots").session(session).empty()).await
    }

    #[tokio::test]
    async fn makes_a_snapshot_on_request_and_lists_it() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        assert_eq!(list(&app, &admin).await.json(), serde_json::json!([]));

        let created = create(&app, &admin).await;

        assert_eq!(created.status, StatusCode::CREATED);
        let snapshot = created.json();
        let name = snapshot["name"].as_str().expect("a name");
        assert!(name.starts_with("elea-") && name.ends_with("Z.sqlite"), "{name}");
        assert!(snapshot["size"].as_u64().expect("a size") > 0);
        let path = app.state().config().data_dir.join("snapshots").join(name);
        let copy = rusqlite::Connection::open(path).expect("open the snapshot");
        let users: i64 = copy.query_row("SELECT count(*) FROM users", [], |row| row.get(0)).expect("count");
        assert_eq!(users, 1);
        assert_eq!(list(&app, &admin).await.json(), serde_json::json!([snapshot]));
    }

    #[tokio::test]
    async fn two_snapshots_in_a_row_get_their_own_names() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        let (first, second) = tokio::join!(create(&app, &admin), create(&app, &admin));

        assert_eq!((first.status, second.status), (StatusCode::CREATED, StatusCode::CREATED));
        assert_ne!(first.json()["name"], second.json()["name"]);
        assert_eq!(list(&app, &admin).await.json().as_array().map(Vec::len), Some(2));
    }

    #[tokio::test]
    async fn a_snapshot_that_would_fill_the_disk_is_refused_and_the_others_stay() {
        let free = Arc::new(AtomicU64::new(1 << 40));
        let app = TestApp::with_free_space(Arc::clone(&free));
        let admin = app.sign_up("admin", true).await;
        create(&app, &admin).await;
        free.store(1 << 30, Ordering::SeqCst);

        let refused = create(&app, &admin).await;

        assert_eq!(
            (refused.status, refused.error()),
            (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".into())
        );
        assert_eq!(list(&app, &admin).await.json().as_array().map(Vec::len), Some(1));
    }

    #[tokio::test]
    async fn a_snapshot_directory_that_cannot_be_created_is_an_internal_error() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        std::fs::write(app.state().config().data_dir.join("snapshots"), "in the way").expect("file");

        let created = create(&app, &admin).await;
        let listed = list(&app, &admin).await;

        assert_eq!((created.status, created.error()), (StatusCode::INTERNAL_SERVER_ERROR, "internal".to_owned()));
        assert_eq!(listed.status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn only_admins_see_and_make_snapshots() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        assert_eq!(list(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(create(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(
            app.send(request(Method::GET, "/api/admin/snapshots").empty()).await.status,
            StatusCode::UNAUTHORIZED
        );
        assert!(!app.state().config().data_dir.join("snapshots").exists());
    }
}
