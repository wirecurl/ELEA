use axum::Json;
use axum::extract::State;
use elea_protocol::{COPYING, EDITING, ErrorBody, Health, LINKING, SEARCHING, ServerInfo, SubjectKind};
use rusqlite::Connection;

use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(get, path = "/api/health", tag = "server", responses((status = OK, description = "The server is up", body = Health)))]
pub(super) async fn health(State(state): State<AppState>) -> Json<Health> {
    Json(Health { status: "ok".to_owned(), version: state.version().to_owned() })
}

#[utoipa::path(
    get,
    path = "/api/server",
    operation_id = "server_info",
    tag = "server",
    responses(
        (status = OK, description = "The server's version and state", body = ServerInfo),
        (status = INTERNAL_SERVER_ERROR, description = "The database failed", body = ErrorBody),
    )
)]
pub(super) async fn info(State(state): State<AppState>) -> Result<Json<ServerInfo>, Error> {
    let read = |conn: &Connection| Ok::<_, Error>((db::users::any(conn)?, db::settings::subjects_enabled(conn)?));
    let (any_user, subjects) = state.store().read(read).await?;
    let sky = subjects && state.subjects().finder(SubjectKind::Sky).ready();
    Ok(Json(ServerInfo {
        version: state.version().to_owned(),
        needs_setup: !any_user,
        passkeys: state.passkeys().enabled(),
        editing: EDITING,
        searching: SEARCHING,
        copying: COPYING,
        linking: LINKING,
        subjects,
        sky,
        // One of the models for the sky finds them.
        persons: sky,
    }))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode, header};
    use serde_json::json;

    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn health_answers_ok_with_the_version() {
        let app = TestApp::new();

        let response = app.send(request(Method::GET, "/api/health").empty()).await;

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.headers[header::CONTENT_TYPE], "application/json");
        assert_eq!(response.json(), json!({ "status": "ok", "version": "1.2.3" }));
    }

    #[tokio::test]
    async fn server_info_reports_whether_setup_is_needed() {
        let app = TestApp::new();

        let response = app.send(request(Method::GET, "/api/server").empty()).await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(
            response.json(),
            json!({ "version": "1.2.3", "needsSetup": true, "passkeys": false, "editing": 17, "searching": 1, "copying": 2, "linking": 1, "subjects": false, "sky": false, "persons": false })
        );

        app.store()
            .write(|tx| {
                tx.execute(
                    "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
                     VALUES ('u', 'u', 'U', 'hash', 1, 0, 1)",
                    [],
                )?;
                Ok::<_, crate::error::Error>(())
            })
            .await
            .expect("insert a user");
        let response = app.send(request(Method::GET, "/api/server").empty()).await;
        assert_eq!(
            response.json(),
            json!({ "version": "1.2.3", "needsSetup": false, "passkeys": false, "editing": 17, "searching": 1, "copying": 2, "linking": 1, "subjects": false, "sky": false, "persons": false })
        );
        app.sql("UPDATE settings SET subjects_enabled = 1", []).await;
        let response = app.send(request(Method::GET, "/api/server").empty()).await;
        assert_eq!(response.json()["subjects"], true);
    }
}
