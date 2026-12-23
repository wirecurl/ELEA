use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Snapshot};
use time::OffsetDateTime;

use crate::auth::Admin;
use crate::error::Error;
use crate::snapshots;
use crate::state::AppState;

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
pub(in crate::api) async fn list(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Vec<Snapshot>>, Error> {
    let dir = snapshots::dir(&state.config().data_dir);
    let snapshots = tokio::task::spawn_blocking(move || snapshots::list(&dir))
        .await
        .map_err(Error::internal)?
        .map_err(Error::internal)?;
    Ok(axum::Json(snapshots.into_iter().map(to_api).collect::<Result<_, _>>()?))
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
pub(in crate::api) async fn create(
    State(state): State<AppState>,
    _: Admin,
) -> Result<(StatusCode, axum::Json<Snapshot>), Error> {
    let snapshot = snapshots::make(&state).await?;
    Ok((StatusCode::CREATED, axum::Json(to_api(snapshot)?)))
}

fn to_api(snapshot: snapshots::Snapshot) -> Result<Snapshot, Error> {
    Ok(Snapshot {
        name: snapshot.name,
        created_at: OffsetDateTime::from_unix_timestamp(snapshot.created_at).map_err(Error::internal)?,
        size: snapshot.size,
    })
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
