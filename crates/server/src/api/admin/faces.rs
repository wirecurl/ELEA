use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, FaceRecognition, FaceRecognitionUpdate, ModelState};

use super::model_state;
use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::{self, Job, Priority};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/faces",
    operation_id = "show_face_recognition",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Whether faces are looked for, the models and how far the search has come", body = FaceRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<FaceRecognition>, Error> {
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/faces",
    operation_id = "update_face_recognition",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = FaceRecognitionUpdate,
    responses(
        (status = OK, description = "As changed. Turning it on downloads the models when they are missing; turning it \
          off stops the work and keeps the people that were found", body = FaceRecognition),
        (status = BAD_REQUEST, description = "`invalid_request`, or `licence_not_accepted` when it is turned on \
          without accepting the licence of the models", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    Admin(admin): Admin,
    Json(body): Json<FaceRecognitionUpdate>,
) -> Result<axum::Json<FaceRecognition>, Error> {
    if body.enabled && !body.accept_licence {
        return Err(Error::bad_request("licence_not_accepted", "the licence of the face models has to be accepted"));
    }
    state
        .store()
        .write(move |tx| {
            if body.enabled {
                db::settings::enable_faces(tx, admin.user, db::now())?;
                jobs::enqueue(tx, &Job::DownloadFaceModels, Priority::Upload)
            } else {
                Ok(db::settings::disable_faces(tx)?)
            }
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    delete,
    path = "/api/admin/faces",
    operation_id = "delete_faces",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Faces are turned off and everything the server found out about them is deleted, \
          in every library: the faces, what tells them apart, the groups without a name and the suggestions. What \
          users said stays: the names, the faces they gave to a person and those they refused", body = FaceRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<FaceRecognition>, Error> {
    state
        .change(|tx| {
            db::settings::disable_faces(tx)?;
            db::faces::delete_derived(tx, db::now())?;
            jobs::enqueue(tx, &Job::RemoveFaceImages, Priority::Upload)
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(describe(&state).await?))
}

#[utoipa::path(
    post,
    path = "/api/admin/faces/download",
    operation_id = "download_face_models",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = ACCEPTED, description = "The model files are checked, and those missing or damaged downloaded. Files \
          put in place by `elea-server import-models` are taken without a download", body = FaceRecognition),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`faces_disabled`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn download(
    State(state): State<AppState>,
    _: Admin,
) -> Result<(StatusCode, axum::Json<FaceRecognition>), Error> {
    state
        .store()
        .write(|tx| {
            if !db::settings::faces_enabled(tx)? {
                return Err(Error::conflict("faces_disabled", "the search for faces is turned off"));
            }
            jobs::enqueue(tx, &Job::DownloadFaceModels, Priority::Upload)
        })
        .await?;
    state.faces().models().forget_failure();
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(describe(&state).await?)))
}

async fn describe(state: &AppState) -> Result<FaceRecognition, Error> {
    let model = state.faces().set().id;
    let runtime_error = state.faces().runtime_error();
    let (mut described, download) = state
        .store()
        .read(move |conn| {
            let (scanned, total) = db::faces::progress(conn, model)?;
            let (faces, people) = db::faces::counts(conn)?;
            Ok::<_, Error>((
                FaceRecognition {
                    enabled: db::settings::faces_enabled(conn)?,
                    licence_accepted_at: db::settings::faces_licence_accepted_at(conn)?,
                    model: ModelState::Missing,
                    scanned,
                    total,
                    waiting: db::faces::pending(conn, model)?,
                    faces,
                    people,
                    runtime_error,
                },
                jobs::status(conn, &Job::DownloadFaceModels)?,
            ))
        })
        .await?;
    described.model = model_state(state.faces().models(), download);
    Ok(described)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::jobs::faces::tests::{people_of, photo, recognised};
    use crate::jobs::{Job, run_now};
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn send(app: &TestApp, session: &Session, method: Method, path: &str, body: Option<&Value>) -> TestResponse {
        let request = request(method, path).session(session);
        app.send(match body {
            Some(body) => request.json(body),
            None => request.empty(),
        })
        .await
    }

    async fn show(app: &TestApp, session: &Session) -> TestResponse {
        send(app, session, Method::GET, "/api/admin/faces", None).await
    }

    async fn patch(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        send(app, session, Method::PATCH, "/api/admin/faces", Some(body)).await
    }

    #[tokio::test]
    async fn faces_are_off_until_an_admin_accepts_the_licence() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let shown = show(&app, &admin).await;
        assert_eq!(
            (shown.status, shown.json()),
            (
                StatusCode::OK,
                json!({
                    "enabled": false, "licenceAcceptedAt": null, "model": { "state": "missing" }, "scanned": 0,
                    "total": 0, "waiting": 0, "faces": 0, "people": 0, "runtimeError": null
                })
            )
        );
        app.sql("DELETE FROM jobs", []).await;

        for body in [json!({ "enabled": true }), json!({ "enabled": true, "acceptLicence": false })] {
            let refused = patch(&app, &admin, &body).await;
            assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "licence_not_accepted".to_owned()));
        }
        let download = send(&app, &admin, Method::POST, "/api/admin/faces/download", None).await;
        assert_eq!((download.status, download.error()), (StatusCode::CONFLICT, "faces_disabled".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0, "nothing is downloaded");

        let on = patch(&app, &admin, &json!({ "enabled": true, "acceptLicence": true })).await;
        assert_eq!((on.status, &on.json()["enabled"]), (StatusCode::OK, &json!(true)));
        assert!(on.json()["licenceAcceptedAt"].is_string());
        assert_eq!(app.query_text("SELECT faces_licence_accepted_by FROM settings").await, admin.id);
        assert_eq!(app.query_text("SELECT kind || ' ' || priority FROM jobs").await, "download_face_models 0");
        let total = app.state().faces().models().download_size();
        let waiting = json!({ "state": "downloading", "done": 0, "total": total });
        assert_eq!(on.json()["model"], waiting, "nobody has to start what waits for its turn");
        let download = send(&app, &admin, Method::POST, "/api/admin/faces/download", None).await;
        assert_eq!(download.status, StatusCode::ACCEPTED);
        assert_eq!(download.json()["model"], waiting);

        let off = patch(&app, &admin, &json!({ "enabled": false })).await;
        assert_eq!((off.status, &off.json()["enabled"]), (StatusCode::OK, &json!(false)));
        let again = patch(&app, &admin, &json!({ "enabled": true })).await;
        assert_eq!(again.status, StatusCode::BAD_REQUEST, "turning it on always asks for the licence");
    }

    #[tokio::test]
    async fn deleting_turns_it_off_and_keeps_what_users_said() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let admin = app.sign_up("admin", true).await;
        let dir = tempfile::tempdir().expect("directory");
        let mut photos = Vec::new();
        for colour in ["red", "red", "red", "lime", "lime", "lime", "yellow"] {
            photos.push(photo(&app, &admin, dir.path(), &[colour]).await);
        }
        recognised(&app).await;
        let body = show(&app, &admin).await.json();
        assert_eq!(
            [&body["scanned"], &body["total"], &body["waiting"], &body["faces"], &body["people"]],
            [&json!(7), &json!(7), &json!(0), &json!(7), &json!(2)]
        );
        let named = people_of(&app, photos[0]).await;
        app.sql("UPDATE people SET name = 'Anna' WHERE id = ?1", [named[0].clone()]).await;
        app.sql("UPDATE faces SET by_hand = 1 WHERE asset_id = ?1", [photos[0].to_string()]).await;
        let cut_outs = app.state().derived().all_faces_dir();
        std::fs::create_dir_all(cut_outs.join("ab")).expect("directory");

        let deleted = send(&app, &admin, Method::DELETE, "/api/admin/faces", None).await;
        run_now(app.state(), Job::RemoveFaceImages).await.expect("removed");

        let body = deleted.json();
        assert_eq!((deleted.status, &body["enabled"], &body["scanned"]), (StatusCode::OK, &json!(false), &json!(0)));
        assert_eq!((&body["faces"], &body["people"]), (&json!(1), &json!(1)));
        assert_eq!(app.query_text("SELECT name FROM people").await, "Anna");
        assert!(!cut_outs.exists());
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'remove_face_images'", []).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE vector IS NOT NULL", []).await, 0);

        app.turn_faces_on().await;
        recognised(&app).await;
        for &photo in &photos[..3] {
            assert_eq!(people_of(&app, photo).await, named, "found again by the face a user confirmed");
        }
    }

    #[tokio::test]
    async fn only_admins_see_and_change_it() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        for (method, path, body) in [
            (Method::GET, "/api/admin/faces", None),
            (Method::PATCH, "/api/admin/faces", Some(json!({ "enabled": true, "acceptLicence": true }))),
            (Method::DELETE, "/api/admin/faces", None),
            (Method::POST, "/api/admin/faces/download", None),
        ] {
            let response = send(&app, &anna, method, path, body.as_ref()).await;
            assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        }
        assert_eq!(app.query_i64("SELECT faces_enabled FROM settings", []).await, 0);
    }
}
