use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, FolderImportUpdate, JobQueue, JobQueueName, JobQueueUpdate};
use jiff::civil::Time;

use crate::auth::Admin;
use crate::config::parse_time;
use crate::db;
use crate::db::folder_import::Target;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::imports::{automatic, checked_folder};
use crate::jobs::queues;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/jobs",
    operation_id = "list_job_queues",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The background work of the server by what it is for, always every queue", body = [JobQueue]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Vec<JobQueue>>, Error> {
    Ok(axum::Json(queues::describe(&state).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/jobs/{queue}",
    operation_id = "update_job_queue",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("queue" = JobQueueName, Path, description = "The queue")),
    request_body = JobQueueUpdate,
    responses(
        (status = OK, description = "Every queue after the change. While one is paused, what runs finishes and only what \
          a member waits for starts", body = [JobQueue]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`, or `not_a_member` of the shared library the photos are to go to", body = ErrorBody),
        (status = NOT_FOUND, description = "`import_folder_not_found`: the server offers none, or the folder is gone or closed to it; or `shared_library_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`jobs_not_pausable`, `jobs_not_scheduled`, or `import_folder_not_chosen` before the import of a folder is turned on", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    Admin(admin): Admin,
    Path(queue): Path<JobQueueName>,
    Json(body): Json<JobQueueUpdate>,
) -> Result<axum::Json<Vec<JobQueue>>, Error> {
    let mut schedule = body.schedule;
    let at = schedule.as_ref().and_then(|schedule| schedule.at.as_deref()).map(checked_time).transpose()?;
    let folder = match schedule.as_mut().and_then(|schedule| schedule.folder.take()) {
        Some(_) if queue != JobQueueName::Folder => {
            return Err(Error::invalid_request("only the import of a folder reads one"));
        }
        Some(FolderImportUpdate { folder, library }) => {
            let folder = checked_folder(&folder)
                .ok_or_else(|| Error::invalid_request("the folder is not a path below the import folder"))?;
            automatic::check_folder(&state, &folder).await?;
            Some(Target { user: admin.user, folder, library })
        }
        None => None,
    };
    state
        .store()
        .write(move |tx| {
            if let Some(paused) = body.paused {
                queues::set_paused(tx, queue, paused)?;
            }
            if let Some(target) = &folder {
                automatic::check_library(tx, target.user, target.library)?;
                db::folder_import::set_target(tx, target)?;
            }
            if let Some(schedule) = schedule {
                queues::scheduled(queue)?.change(tx, schedule.enabled, at)?;
            }
            Ok::<_, Error>(())
        })
        .await?;
    state.jobs_queued();
    state.schedules_changed();
    Ok(axum::Json(queues::describe(&state).await?))
}

fn checked_time(at: &str) -> Result<Time, Error> {
    parse_time(at).ok_or_else(|| Error::invalid_request("the time is not HH:MM"))
}

#[utoipa::path(
    post,
    path = "/api/admin/jobs/{queue}/run",
    operation_id = "run_job_queue",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("queue" = JobQueueName, Path, description = "The queue")),
    responses(
        (status = ACCEPTED, description = "It looks for what there is to do now, unless it is about to already", body = [JobQueue]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`jobs_not_startable`, `jobs_disabled` or `jobs_paused`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn run(
    State(state): State<AppState>,
    _: Admin,
    Path(queue): Path<JobQueueName>,
) -> Result<(StatusCode, axum::Json<Vec<JobQueue>>), Error> {
    state.store().write(move |tx| queues::run(tx, queue)).await?;
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(queues::describe(&state).await?)))
}

#[utoipa::path(
    post,
    path = "/api/admin/jobs/{queue}/retry",
    operation_id = "retry_job_queue",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("queue" = JobQueueName, Path, description = "The queue")),
    responses(
        (status = ACCEPTED, description = "The jobs that ran out of attempts are queued as if they were new", body = [JobQueue]),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`jobs_not_startable`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn retry(
    State(state): State<AppState>,
    _: Admin,
    Path(queue): Path<JobQueueName>,
) -> Result<(StatusCode, axum::Json<Vec<JobQueue>>), Error> {
    state.store().write(move |tx| queues::retry(tx, queue)).await?;
    state.jobs_queued();
    Ok((StatusCode::ACCEPTED, axum::Json(queues::describe(&state).await?)))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{NOTICED, Session, TestApp, TestResponse, request, until};

    const URL: &str = "/api/admin/jobs";

    /// Adds a job of `kind` with `state`, whose payload only tells it from others.
    async fn job(app: &TestApp, kind: &'static str, state: &'static str, number: i64) {
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, attempts, run_after, last_error, created_at, updated_at) \
             VALUES (?1 || ?2 || ?3, ?1, ?3, 10, ?2, 5, 0, 'error ' || ?3, 0, 1766372400 + ?3)",
            (kind, state, number),
        )
        .await;
    }

    async fn post(app: &TestApp, admin: &Session, path: &str) -> TestResponse {
        app.send(request(Method::POST, &format!("{URL}/{path}")).session(admin).empty()).await
    }

    async fn pause(app: &TestApp, admin: &Session, queue: &str, paused: bool) -> TestResponse {
        let body = json!({ "paused": paused });
        app.send(request(Method::PATCH, &format!("{URL}/{queue}")).session(admin).json(&body)).await
    }

    fn queue<'a>(queues: &'a Value, name: &str) -> &'a Value {
        queues.as_array().expect("a list").iter().find(|queue| queue["name"] == name).expect("the queue")
    }

    async fn shown(app: &TestApp, admin: &Session, name: &str) -> Value {
        let response = app.send(request(Method::GET, URL).session(admin).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        queue(&response.json(), name).clone()
    }

    #[tokio::test]
    async fn tells_how_each_queue_stands() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        job(&app, "derive", "running", 1).await;
        job(&app, "derive", "queued", 2).await;
        job(&app, "draw_edit", "queued", 3).await;
        job(&app, "derive", "failed", 4).await;
        job(&app, "draw_edit", "failed", 6).await;
        job(&app, "derive", "failed", 5).await;

        assert_eq!(
            shown(&app, &admin, "pictures").await,
            json!({
                "name": "pictures",
                "enabled": true,
                "paused": false,
                "running": 1,
                "waiting": 2,
                "failed": 3,
                "lastFailure": { "message": "error 6", "failedAt": "2025-12-22T03:00:06Z" },
                "obstacle": null,
                "actions": ["retry"],
                "schedule": null,
            })
        );
        assert_eq!(
            shown(&app, &admin, "duplicates").await,
            json!({
                "name": "duplicates",
                "enabled": true,
                "paused": false,
                "running": 0,
                "waiting": 0,
                "failed": 0,
                "lastFailure": null,
                "obstacle": null,
                "actions": ["run", "pause"],
                "schedule": null,
            })
        );
    }

    #[tokio::test]
    async fn uploads_that_expire_later_do_not_wait_yet() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        job(&app, "expire_upload", "queued", 1).await;
        job(&app, "expire_upload", "queued", 2).await;
        app.sql("UPDATE jobs SET run_after = ?1 WHERE payload = '2'", [crate::db::now() + 3600]).await;

        assert_eq!(shown(&app, &admin, "maintenance").await["waiting"], 1);
    }

    #[tokio::test]
    async fn running_a_queue_has_it_look_for_work_once() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        for _ in 0..2 {
            let response = post(&app, &admin, "places/run").await;
            assert_eq!(response.status, StatusCode::ACCEPTED);
            assert_eq!(queue(&response.json(), "places")["waiting"], 2);
        }

        assert_eq!(
            app.query_text("SELECT group_concat(kind, ' ' ORDER BY kind) FROM jobs").await,
            "find_places find_trips"
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE priority = 10", []).await, 2);
    }

    #[tokio::test]
    async fn what_cannot_run_is_refused() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.sql("UPDATE settings SET faces_enabled = 0", []).await;
        assert_eq!(pause(&app, &admin, "places", true).await.status, StatusCode::OK);

        for (path, code) in [
            ("imports/run", "jobs_not_startable"),
            ("imports/retry", "jobs_not_startable"),
            ("pictures/run", "jobs_not_startable"),
            ("faces/run", "jobs_disabled"),
            ("places/run", "jobs_paused"),
        ] {
            let response = post(&app, &admin, path).await;
            assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, code.to_owned()), "{path}");
        }
        let response = pause(&app, &admin, "pictures", true).await;
        assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "jobs_not_pausable".to_owned()));
        let response = post(&app, &admin, "everything/run").await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);

        let faces = shown(&app, &admin, "faces").await;
        assert_eq!((&faces["enabled"], &faces["actions"]), (&json!(false), &json!(["pause"])));
    }

    #[tokio::test]
    async fn a_queue_is_paused_until_it_is_resumed() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        for _ in 0..2 {
            let paused = pause(&app, &admin, "duplicates", true).await.json();
            let duplicates = queue(&paused, "duplicates");
            assert_eq!((&duplicates["paused"], &duplicates["actions"]), (&json!(true), &json!(["resume"])));
            assert_eq!(queue(&paused, "places")["paused"], false);
        }

        let resumed = pause(&app, &admin, "duplicates", false).await.json();
        assert_eq!(queue(&resumed, "duplicates")["paused"], false);
        assert_eq!(app.query_i64("SELECT count(*) FROM paused_jobs", []).await, 0);
    }

    #[tokio::test]
    async fn failed_jobs_start_anew_once_each() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        job(&app, "derive", "failed", 1).await;
        job(&app, "derive", "failed", 2).await;
        job(&app, "derive", "queued", 2).await;
        job(&app, "transcode", "failed", 3).await;

        let response = post(&app, &admin, "pictures/retry").await;

        assert_eq!(response.status, StatusCode::ACCEPTED);
        let after = response.json();
        let pictures = queue(&after, "pictures");
        assert_eq!((&pictures["waiting"], &pictures["failed"]), (&json!(2), &json!(0)));
        assert_eq!(app.query_i64("SELECT attempts FROM jobs WHERE kind = 'derive' AND payload = '1'", []).await, 0);
        assert_eq!(queue(&after, "videos")["failed"], 1, "other queues are left alone");
    }

    #[tokio::test]
    async fn says_that_jobs_wait_for_the_originals() {
        let (app, nas) = TestApp::with_nas(NOTICED);
        let admin = app.sign_up("admin", true).await;
        job(&app, "derive", "queued", 1).await;
        assert_eq!(shown(&app, &admin, "pictures").await["obstacle"], Value::Null);

        nas.unmount();
        until(|| !app.state().storage().reach().is_here()).await;

        assert_eq!(shown(&app, &admin, "pictures").await["obstacle"], "originals");
        assert_eq!(shown(&app, &admin, "videos").await["obstacle"], Value::Null, "nothing waits there");
    }

    #[tokio::test]
    async fn only_admins_see_and_change_them() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let list = app.send(request(Method::GET, URL).session(&anna).empty()).await;
        for response in [
            list,
            pause(&app, &anna, "duplicates", true).await,
            post(&app, &anna, "duplicates/run").await,
            post(&app, &anna, "pictures/retry").await,
        ] {
            assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM paused_jobs", []).await, 0);
        let anonymous = app.send(request(Method::GET, URL).empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    async fn schedule(app: &TestApp, admin: &Session, queue: &str, change: Value) -> TestResponse {
        let body = json!({ "schedule": change });
        app.send(request(Method::PATCH, &format!("{URL}/{queue}")).session(admin).json(&body)).await
    }

    #[tokio::test]
    async fn an_admin_sets_when_a_queue_starts_every_day() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let before = shown(&app, &admin, "integrity").await["schedule"].clone();
        assert_eq!((&before["enabled"], &before["at"]), (&json!(true), &json!("03:00")));
        assert!(before["nextAt"].is_string(), "{before}");

        let changed = schedule(&app, &admin, "integrity", json!({ "at": "23:45" })).await;
        assert_eq!(changed.status, StatusCode::OK, "{:?}", changed.body);
        let off = schedule(&app, &admin, "integrity", json!({ "enabled": false })).await.json();
        let schedule = &queue(&off, "integrity")["schedule"];
        assert!(schedule["offsetSeconds"].is_i64(), "{schedule}");
        assert_eq!(
            [&schedule["enabled"], &schedule["at"], &schedule["nextAt"], &schedule["folder"]],
            [&json!(false), &json!("23:45"), &Value::Null, &Value::Null]
        );
        // It can still be started by hand.
        assert_eq!(queue(&off, "integrity")["actions"], json!(["run", "pause"]));
        for name in ["imports", "snapshots"] {
            assert_eq!(queue(&off, name)["schedule"]["at"], "03:00", "{name}");
        }
    }

    #[tokio::test]
    async fn snapshots_are_turned_off_in_both_places_at_once() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        schedule(&app, &admin, "snapshots", json!({ "enabled": false })).await;

        let settings = app.send(request(Method::GET, "/api/admin/settings").session(&admin).empty()).await.json();
        assert_eq!(settings, json!({ "snapshotsEnabled": false, "trashDays": 30 }));
        let snapshots = shown(&app, &admin, "snapshots").await;
        assert_eq!((&snapshots["enabled"], &snapshots["schedule"]["enabled"]), (&json!(false), &json!(false)));
    }

    #[tokio::test]
    async fn refuses_times_there_are_not_and_queues_without_one() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let ben = app.sign_up("ben", false).await;

        for at in ["24:00", "3:00", "03:60", "03:00:00", ""] {
            let refused = schedule(&app, &admin, "integrity", json!({ "at": at })).await;
            assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "invalid_request".into()), "{at}");
        }
        let refused = schedule(&app, &admin, "faces", json!({ "enabled": false })).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::CONFLICT, "jobs_not_scheduled".into()));
        assert_eq!(schedule(&app, &ben, "integrity", json!({ "enabled": false })).await.status, StatusCode::FORBIDDEN);
        // Nothing of a change that is refused stays.
        let both = json!({ "paused": true, "schedule": { "enabled": true } });
        app.send(request(Method::PATCH, &format!("{URL}/faces")).session(&admin).json(&both)).await;
        assert_eq!(shown(&app, &admin, "faces").await["paused"], json!(false));
    }
}
