use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, SmartSearch, SmartSearchUpdate};

use super::model_state;
use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/smart-search",
    operation_id = "show_smart_search",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether smart search is on, its model and how far indexing has come", body = SmartSearch),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<SmartSearch>, Error> {
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/smart-search",
    operation_id = "update_smart_search",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = SmartSearchUpdate,
    responses(
        (status = OK, description = "Smart search as changed. Turning it on downloads the model when it is missing; \
          turning it off stops indexing and searching and keeps what was indexed", body = SmartSearch),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<SmartSearchUpdate>,
) -> Result<axum::Json<SmartSearch>, Error> {
    state
        .store()
        .write(move |tx| {
            db::settings::set_smart_search_enabled(tx, body.enabled)?;
            if body.enabled {
                jobs::enqueue(tx, &Job::DownloadModels, Priority::Upload)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/smart-search/download",
    operation_id = "download_search_model",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = ACCEPTED, description = "The model files are checked, and those missing or damaged downloaded. Files \
          put in place by `elea-server import-models` are taken without a download", body = SmartSearch),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`search_disabled`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn download(
    State(state): State<AppState>,
    _: Admin,
) -> Result<(StatusCode, axum::Json<SmartSearch>), Error> {
    state
        .store()
        .write(|tx| {
            if !db::settings::smart_search_enabled(tx)? {
                return Err(crate::api::search::disabled());
            }
            jobs::enqueue(tx, &Job::DownloadModels, Priority::Upload)
        })
        .await?;
    state.search().models().forget_failure();
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(describe(&state).await?)))
}

async fn describe(state: &AppState) -> Result<SmartSearch, Error> {
    let search = state.search();
    let model = search.set().id;
    let (enabled, (indexed, total), download) = state
        .store()
        .read(move |conn| {
            Ok::<_, Error>((
                db::settings::smart_search_enabled(conn)?,
                db::embeddings::progress(conn, model)?,
                jobs::status(conn, &Job::DownloadModels)?,
            ))
        })
        .await?;
    Ok(SmartSearch {
        enabled,
        model: model_state(search.models(), download),
        indexed,
        total,
        runtime_error: search.runtime_error(),
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::jobs::search::tests::{derived, indexed};
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn show(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/smart-search").session(session).empty()).await
    }

    async fn patch(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PATCH, "/api/admin/smart-search").session(session).json(body)).await
    }

    async fn download(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::POST, "/api/admin/smart-search/download").session(session).empty()).await
    }

    #[tokio::test]
    async fn shows_the_model_and_how_far_indexing_has_come() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let dir = tempfile::tempdir().expect("directory");

        let response = show(&app, &admin).await;
        assert_eq!(
            (response.status, response.json()),
            (
                StatusCode::OK,
                json!({ "enabled": true, "model": { "state": "missing" }, "indexed": 0, "total": 0, "runtimeError": null })
            )
        );

        app.install_models();
        indexed(&app, &admin, dir.path(), "red").await;
        derived(&app, &admin, dir.path(), "blue").await;
        let body = show(&app, &admin).await.json();
        assert_eq!(
            (&body["model"], &body["indexed"], &body["total"]),
            (&json!({ "state": "ready" }), &json!(1), &json!(2))
        );
    }

    #[tokio::test]
    async fn turning_it_on_downloads_the_model_and_off_keeps_what_was_indexed() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.install_models();
        let dir = tempfile::tempdir().expect("directory");
        indexed(&app, &admin, dir.path(), "red").await;
        app.sql("DELETE FROM jobs", []).await;

        let response = patch(&app, &admin, &json!({ "enabled": false })).await;
        assert_eq!((response.status, &response.json()["enabled"]), (StatusCode::OK, &json!(false)));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM embeddings", []).await, 1);
        let refused = download(&app, &admin).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::CONFLICT, "search_disabled".to_owned()));

        let response = patch(&app, &admin, &json!({ "enabled": true })).await;
        assert_eq!((response.status, &response.json()["enabled"]), (StatusCode::OK, &json!(true)));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_models");
        app.sql("DELETE FROM jobs", []).await;
        let response = download(&app, &admin).await;
        assert_eq!(response.status, StatusCode::ACCEPTED);
        assert_eq!(app.query_text("SELECT kind || ' ' || priority FROM jobs").await, "download_models 0");
    }

    #[tokio::test]
    async fn a_download_that_waits_counts_as_begun_and_drops_the_last_failure() {
        // Nothing listens on the discard port.
        let app = TestApp::with(|config| config.models_url = Some("http://127.0.0.1:9/m/".parse().expect("a URL")));
        let admin = app.sign_up("admin", true).await;
        app.state().search().models().download().await.expect_err("no network");
        assert_eq!(show(&app, &admin).await.json()["model"]["state"], "failed");

        let total = app.state().search().models().download_size();
        let waiting = json!({ "state": "downloading", "done": 0, "total": total });
        assert_eq!(download(&app, &admin).await.json()["model"], waiting);
        app.sql("UPDATE jobs SET state = 'running'", []).await;
        assert_eq!(show(&app, &admin).await.json()["model"], waiting, "while it looks at the files in place");
        app.sql("DELETE FROM jobs", []).await;
        assert_eq!(show(&app, &admin).await.json()["model"], json!({ "state": "missing" }));
    }

    #[tokio::test]
    async fn only_admins_see_and_change_it() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        assert_eq!(show(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(patch(&app, &anna, &json!({ "enabled": false })).await.status, StatusCode::FORBIDDEN);
        assert_eq!(download(&app, &anna).await.status, StatusCode::FORBIDDEN);
        let unknown = patch(&app, &admin, &json!({ "enabled": true, "model": "other" })).await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
}
