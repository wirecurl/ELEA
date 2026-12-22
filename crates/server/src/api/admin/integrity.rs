use axum::extract::State;
use elea_protocol::{ErrorBody, Integrity};
use time::OffsetDateTime;

use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/integrity",
    operation_id = "show_integrity",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "What the scrub found when it last read each original", body = Integrity),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Integrity>, Error> {
    let (counts, problems) = state
        .store()
        .read(|conn| Ok::<_, Error>((db::blob_checks::counts(conn)?, db::blob_checks::problems(conn)?)))
        .await?;
    let (originals, checked, last) = counts;
    let last_checked_at = last.map(OffsetDateTime::from_unix_timestamp).transpose().map_err(Error::internal)?;
    Ok(axum::Json(Integrity { originals, checked, last_checked_at, problems }))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use crate::db;
    use crate::error::Error;
    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn lists_what_the_scrub_found() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let url = "/api/admin/integrity";
        let before = app.send(request(Method::GET, url).session(&admin).empty()).await;
        assert_eq!(
            (before.status, before.json()),
            (StatusCode::OK, json!({ "originals": 0, "checked": 0, "lastCheckedAt": null, "problems": [] }))
        );
        let mut stored = Vec::new();
        for bytes in [&b"intact"[..], b"gone"] {
            let staged = app.state().storage().stage(bytes, 100).await.expect("stage");
            let placed = app.state().storage().place(staged).await.expect("place");
            app.store()
                .write(move |tx| Ok::<_, Error>(db::assets::insert_blob(tx, placed.sha256, placed.size, 0)?))
                .await
                .expect("blob");
            stored.push(placed.sha256);
        }
        std::fs::remove_file(app.state().storage().original_path(stored[1])).expect("remove");

        crate::scrub::run(app.state()).await.expect("scrub");
        app.sql("UPDATE blob_checks SET checked_at = 1766372400", []).await;
        let after = app.send(request(Method::GET, url).session(&admin).empty()).await;

        assert_eq!(
            (after.status, after.json()),
            (
                StatusCode::OK,
                json!({
                    "originals": 2,
                    "checked": 2,
                    "lastCheckedAt": "2025-12-22T03:00:00Z",
                    "problems": [{
                        "sha256": stored[1].to_string(),
                        "size": 4,
                        "problem": "missing",
                        "checkedAt": "2025-12-22T03:00:00Z",
                        "verifiedAt": null,
                    }],
                })
            )
        );
    }

    #[tokio::test]
    async fn only_admins_see_it() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let response = app.send(request(Method::GET, "/api/admin/integrity").session(&anna).empty()).await;
        assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        let anonymous = app.send(request(Method::GET, "/api/admin/integrity").empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }
}
