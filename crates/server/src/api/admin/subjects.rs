use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, SubjectSelection, SubjectSelectionUpdate};

use super::model_state;
use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/subjects",
    operation_id = "show_subject_selection",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether the server finds the subjects of photos, and its model", body = SubjectSelection),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<SubjectSelection>, Error> {
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/subjects",
    operation_id = "update_subject_selection",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = SubjectSelectionUpdate,
    responses(
        (status = OK, description = "As changed. Turning it on downloads the model when it is missing; turning it off \
          keeps the maps, and the edits with them stay as they are", body = SubjectSelection),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<SubjectSelectionUpdate>,
) -> Result<axum::Json<SubjectSelection>, Error> {
    state
        .store()
        .write(move |tx| {
            db::settings::set_subjects_enabled(tx, body.enabled)?;
            if body.enabled {
                jobs::enqueue(tx, &Job::DownloadSubjectModel, Priority::Upload)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/subjects/download",
    operation_id = "download_subject_model",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = ACCEPTED, description = "The model file is checked, and downloaded if it is missing or damaged. One \
          put in place by `elea-server import-models` is taken without a download", body = SubjectSelection),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`subjects_disabled`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn download(
    State(state): State<AppState>,
    _: Admin,
) -> Result<(StatusCode, axum::Json<SubjectSelection>), Error> {
    state
        .store()
        .write(|tx| {
            if !db::settings::subjects_enabled(tx)? {
                return Err(Error::conflict("subjects_disabled", "finding subjects is turned off"));
            }
            jobs::enqueue(tx, &Job::DownloadSubjectModel, Priority::Upload)
        })
        .await?;
    state.subjects().models().forget_failure();
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(describe(&state).await?)))
}

async fn describe(state: &AppState) -> Result<SubjectSelection, Error> {
    let subjects = state.subjects();
    let (enabled, download) = state
        .store()
        .read(|conn| {
            Ok::<_, Error>((db::settings::subjects_enabled(conn)?, jobs::status(conn, &Job::DownloadSubjectModel)?))
        })
        .await?;
    Ok(SubjectSelection {
        enabled,
        model: model_state(subjects.models(), download),
        runtime_error: subjects.runtime_error(),
    })
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::jobs::{Job, run_now};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const URI: &str = "/api/admin/subjects";

    async fn show(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, URI).session(session).empty()).await
    }

    async fn patch(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PATCH, URI).session(session).json(body)).await
    }

    async fn download(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::POST, &format!("{URI}/download")).session(session).empty()).await
    }

    #[tokio::test]
    async fn it_is_off_until_an_admin_turns_it_on_which_downloads_the_model() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.sql("DELETE FROM jobs", []).await;
        let off = json!({ "enabled": false, "model": { "state": "missing" }, "runtimeError": null });
        let shown = show(&app, &admin).await;
        assert_eq!((shown.status, shown.json()), (StatusCode::OK, off.clone()));
        let refused = download(&app, &admin).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::CONFLICT, "subjects_disabled".to_owned()));

        let on = patch(&app, &admin, &json!({ "enabled": true })).await;
        let total = app.state().subjects().models().download_size();
        let waiting = json!({ "state": "downloading", "done": 0, "total": total });
        assert_eq!(
            (on.status, on.json()["enabled"].clone(), on.json()["model"].clone()),
            (StatusCode::OK, json!(true), waiting)
        );
        assert_eq!(app.query_text("SELECT kind || ' ' || priority FROM jobs").await, "download_subject_model 0");

        app.sql("DELETE FROM jobs", []).await;
        run_now(app.state(), Job::DownloadSubjectModel).await.expect_err("no network");
        assert_eq!(show(&app, &admin).await.json()["model"]["state"], "failed");
        let again = download(&app, &admin).await;
        assert_eq!(
            (again.status, again.json()["model"]["state"].clone()),
            (StatusCode::ACCEPTED, json!("downloading"))
        );

        assert_eq!(patch(&app, &admin, &json!({ "enabled": false })).await.json()["enabled"], false);
        app.sql("DELETE FROM jobs", []).await;
        run_now(app.state(), Job::DownloadSubjectModel).await.expect("nothing to do");
        assert_eq!(show(&app, &admin).await.json(), off, "nothing was tried");
    }

    #[tokio::test]
    async fn a_model_that_does_not_fit_on_the_disk_is_not_begun() {
        let app = TestApp::with_free_space(std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)));
        let admin = app.sign_up("admin", true).await;
        app.sql("UPDATE settings SET subjects_enabled = 1", []).await;

        run_now(app.state(), Job::DownloadSubjectModel).await.expect_err("no space");

        let model = show(&app, &admin).await.json()["model"].clone();
        assert_eq!(model["state"], "failed");
        assert!(model["reason"].as_str().is_some_and(|reason| reason.contains("space")), "{model}");
        app.turn_subjects_on().await;
        run_now(app.state(), Job::DownloadSubjectModel).await.expect("it is there already");
    }

    #[tokio::test]
    async fn only_admins_see_and_change_it() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        assert_eq!(show(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(patch(&app, &anna, &json!({ "enabled": true })).await.status, StatusCode::FORBIDDEN);
        assert_eq!(download(&app, &anna).await.status, StatusCode::FORBIDDEN);
        assert_eq!(app.query_i64("SELECT subjects_enabled FROM settings", []).await, 0);
        let unknown = patch(&app, &admin, &json!({ "enabled": true, "model": "other" })).await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
}
