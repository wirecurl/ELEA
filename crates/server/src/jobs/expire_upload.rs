//! Removing resumable uploads a day after their last request, finished or not.

use uuid::Uuid;

use super::{ExpireUpload, Job, JobError, Priority};
use crate::db;
use crate::error::Error;
use crate::state::AppState;
use crate::uploads::{self, LIFETIME};

pub(super) async fn run(state: &AppState, upload: Uuid) -> Result<(), JobError> {
    let Ok(held) = state.uploads().acquire(upload, false).await else {
        // A request is working on the upload and moves its expiry; look again once that can have passed.
        return Ok(again(state, upload, db::now() + LIFETIME).await?);
    };
    let row = state.store().read(move |conn| Ok::<_, Error>(db::uploads::find(conn, upload)?)).await?;
    match row {
        Some(row) if row.expires_at > db::now() => again(state, upload, row.expires_at).await?,
        _ => uploads::discard(state, upload).await?,
    }
    drop(held);
    Ok(())
}

async fn again(state: &AppState, upload: Uuid, at: i64) -> Result<(), Error> {
    let job = Job::ExpireUpload(ExpireUpload { upload });
    state.store().write(move |tx| super::enqueue_at(tx, &job, Priority::Backlog, at)).await?;
    state.jobs_queued();
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, StatusCode};
    use uuid::Uuid;

    use super::run;
    use crate::testing::{TestApp, request};

    async fn created(app: &TestApp) -> Uuid {
        let anna = app.sign_up("anna", false).await;
        let response = app
            .send(
                request(Method::POST, "/api/uploads")
                    .session(&anna)
                    .header("Elea-Resource-Role", "photo")
                    .header("Upload-Complete", "?0")
                    .body("image/jpeg", Body::from(vec![1; 10])),
            )
            .await;
        assert_eq!(response.status, StatusCode::CREATED);
        let location = response.headers["location"].to_str().expect("ASCII");
        location.trim_start_matches("/api/uploads/").parse().expect("id")
    }

    #[tokio::test]
    async fn creating_an_upload_queues_its_expiry_for_a_day_later() {
        let app = TestApp::new();
        let id = created(&app).await;

        let due = app.query_i64("SELECT run_after - created_at FROM jobs WHERE kind = 'expire_upload'", []).await;

        assert!((86_399..=86_401).contains(&due), "{due}");
        assert_eq!(app.query_text("SELECT payload FROM jobs").await, format!(r#"{{"upload":"{id}"}}"#));
    }

    #[tokio::test]
    async fn an_upload_used_meanwhile_is_looked_at_again_when_it_expires() {
        let app = TestApp::new();
        let id = created(&app).await;
        app.sql("UPDATE uploads SET expires_at = 4102444800", []).await;
        app.sql("UPDATE jobs SET state = 'running'", []).await;

        run(app.state(), id).await.expect("run");

        assert_eq!(app.query_i64("SELECT count(*) FROM uploads", []).await, 1);
        assert_eq!(app.query_i64("SELECT run_after FROM jobs WHERE state = 'queued'", []).await, 4_102_444_800);
        assert!(app.state().storage().upload_path(id).exists());
    }

    #[tokio::test]
    async fn an_expired_upload_and_its_bytes_are_removed() {
        let app = TestApp::new();
        let id = created(&app).await;
        app.sql("UPDATE uploads SET expires_at = 0", []).await;

        run(app.state(), id).await.expect("run");
        run(app.state(), id).await.expect("a second run finds nothing to do");

        assert_eq!(app.query_i64("SELECT count(*) FROM uploads", []).await, 0);
        assert!(!app.state().storage().upload_path(id).exists());
    }
}
