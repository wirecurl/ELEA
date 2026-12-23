use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, TextRecognition, TextRecognitionUpdate};

use super::model_state;
use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/text-recognition",
    operation_id = "show_text_recognition",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether the text in photos is read, the models and how far it has come",
          body = TextRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<TextRecognition>, Error> {
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/text-recognition",
    operation_id = "update_text_recognition",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = TextRecognitionUpdate,
    responses(
        (status = OK, description = "Text recognition as changed. Turning it on downloads the models when they are \
          missing; turning it off stops reading photos, searching their text and showing it, and keeps what was read",
          body = TextRecognition),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<TextRecognitionUpdate>,
) -> Result<axum::Json<TextRecognition>, Error> {
    state
        .store()
        .write(move |tx| {
            db::settings::set_text_recognition_enabled(tx, body.enabled)?;
            if body.enabled {
                jobs::enqueue(tx, &Job::DownloadTextModels, Priority::Upload)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    delete,
    path = "/api/admin/text-recognition",
    operation_id = "delete_recognised_text",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Text recognition is turned off and what it read is deleted, in every library",
          body = TextRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<TextRecognition>, Error> {
    state
        .store()
        .write(|tx| {
            db::settings::set_text_recognition_enabled(tx, false)?;
            Ok::<_, Error>(db::texts::forget_all(tx)?)
        })
        .await?;
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/text-recognition/download",
    operation_id = "download_text_models",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = ACCEPTED, description = "The model files are checked, and those missing or damaged downloaded. Files \
          put in place by `elea-server import-models` are taken without a download", body = TextRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`text_recognition_disabled`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn download(
    State(state): State<AppState>,
    _: Admin,
) -> Result<(StatusCode, axum::Json<TextRecognition>), Error> {
    state
        .store()
        .write(|tx| {
            if !db::settings::text_recognition_enabled(tx)? {
                return Err(Error::conflict("text_recognition_disabled", "text recognition is turned off"));
            }
            jobs::enqueue(tx, &Job::DownloadTextModels, Priority::Upload)
        })
        .await?;
    state.texts().models().forget_failure();
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(describe(&state).await?)))
}

async fn describe(state: &AppState) -> Result<TextRecognition, Error> {
    let texts = state.texts();
    let model = texts.set().id;
    let (enabled, progress, with_text, download) = state
        .store()
        .read(move |conn| {
            Ok::<_, Error>((
                db::settings::text_recognition_enabled(conn)?,
                db::texts::progress(conn, model)?,
                db::texts::count(conn)?,
                jobs::status(conn, &Job::DownloadTextModels)?,
            ))
        })
        .await?;
    Ok(TextRecognition {
        enabled,
        model: model_state(texts.models(), download),
        read: progress.read,
        total: progress.total,
        with_text,
        runtime_error: texts.runtime_error(),
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::jobs::texts::tests::{page, recognised};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const URI: &str = "/api/admin/text-recognition";

    async fn show(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, URI).session(session).empty()).await
    }

    async fn patch(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PATCH, URI).session(session).json(body)).await
    }

    async fn delete(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::DELETE, URI).session(session).empty()).await
    }

    async fn download(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::POST, &format!("{URI}/download")).session(session).empty()).await
    }

    #[tokio::test]
    async fn shows_the_models_and_how_far_reading_has_come() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let dir = tempfile::tempdir().expect("directory");
        let nothing = json!({
            "enabled": true, "model": { "state": "missing" }, "read": 0, "total": 0, "withText": 0, "runtimeError": null,
        });
        let response = show(&app, &admin).await;
        assert_eq!((response.status, response.json()), (StatusCode::OK, nothing));

        app.install_text_models();
        page(&app, &admin, dir.path(), &["LATTE"]).await;
        page(&app, &admin, dir.path(), &[]).await;
        recognised(&app).await;
        page(&app, &admin, dir.path(), &["TANNE"]).await;

        let body = show(&app, &admin).await.json();
        assert_eq!(body["model"], json!({ "state": "ready" }));
        assert_eq!((&body["read"], &body["total"], &body["withText"]), (&json!(2), &json!(3), &json!(1)));
    }

    #[tokio::test]
    async fn turning_it_off_keeps_the_text_and_deleting_takes_it_out_of_the_index() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.install_text_models();
        let dir = tempfile::tempdir().expect("directory");
        page(&app, &admin, dir.path(), &["LATTE"]).await;
        recognised(&app).await;
        app.sql("DELETE FROM jobs", []).await;

        let response = patch(&app, &admin, &json!({ "enabled": false })).await;
        assert_eq!((response.status, &response.json()["enabled"]), (StatusCode::OK, &json!(false)));
        assert_eq!(response.json()["withText"], 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
        let refused = download(&app, &admin).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::CONFLICT, "text_recognition_disabled".to_owned()));

        let response = patch(&app, &admin, &json!({ "enabled": true })).await;
        assert_eq!((response.status, &response.json()["enabled"]), (StatusCode::OK, &json!(true)));
        assert_eq!(app.query_text("SELECT kind FROM jobs").await, "download_text_models");
        app.sql("DELETE FROM jobs", []).await;
        assert_eq!(download(&app, &admin).await.status, StatusCode::ACCEPTED);
        assert_eq!(app.query_text("SELECT kind || ' ' || priority FROM jobs").await, "download_text_models 0");

        let body = delete(&app, &admin).await.json();
        assert_eq!((&body["enabled"], &body["read"], &body["withText"]), (&json!(false), &json!(0), &json!(0)));
        let left = "SELECT (SELECT count(*) FROM photo_texts) \
                    + (SELECT count(*) FROM search_index WHERE search_index MATCH 'latte')";
        assert_eq!(app.query_i64(left, []).await, 0);
    }

    #[tokio::test]
    async fn a_new_download_drops_the_last_failure() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.state().texts().models().download().await.expect_err("no network");
        assert_eq!(show(&app, &admin).await.json()["model"]["state"], "failed");
        assert_eq!(download(&app, &admin).await.json()["model"]["state"], "downloading");
    }

    #[tokio::test]
    async fn only_admins_see_and_change_it() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        assert_eq!(show(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(patch(&app, &anna, &json!({ "enabled": false })).await.status, StatusCode::FORBIDDEN);
        assert_eq!(delete(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(download(&app, &anna).await.status, StatusCode::FORBIDDEN);
        let unknown = patch(&app, &admin, &json!({ "enabled": true, "model": "other" })).await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
}
