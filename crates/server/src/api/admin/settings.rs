use axum::extract::State;
use elea_protocol::{ErrorBody, Settings, SettingsUpdate};

use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/settings",
    operation_id = "show_settings",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The server's settings", body = Settings),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn show(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Settings>, Error> {
    Ok(axum::Json(state.store().read(|conn| Ok::<_, Error>(db::settings::get(conn)?)).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/settings",
    operation_id = "update_settings",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = SettingsUpdate,
    responses(
        (status = OK, description = "The changed settings", body = Settings),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_trash_days`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Json(body): Json<SettingsUpdate>,
) -> Result<axum::Json<Settings>, Error> {
    if body.trash_days.is_some_and(|days| !(1..=365).contains(&days)) {
        return Err(Error::bad_request("invalid_trash_days", "the trash keeps assets for 1 to 365 days"));
    }
    let now = db::now();
    let settings = state
        .store()
        .write(move |tx| {
            let current = db::settings::get(tx)?;
            let settings = Settings {
                snapshots_enabled: body.snapshots_enabled.unwrap_or(current.snapshots_enabled),
                trash_days: body.trash_days.unwrap_or(current.trash_days),
            };
            db::settings::set(tx, &settings, now)?;
            Ok::<_, Error>(settings)
        })
        .await?;
    Ok(axum::Json(settings))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn show(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/settings").session(session).empty()).await
    }

    async fn patch(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PATCH, "/api/admin/settings").session(session).json(body)).await
    }

    #[tokio::test]
    async fn starts_with_snapshots_on_and_thirty_days_of_trash() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        let response = show(&app, &admin).await;

        assert_eq!(
            (response.status, response.json()),
            (StatusCode::OK, json!({ "snapshotsEnabled": true, "trashDays": 30 }))
        );
    }

    #[tokio::test]
    async fn changes_only_the_fields_given() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        let response = patch(&app, &admin, &json!({ "snapshotsEnabled": false })).await;
        assert_eq!(
            (response.status, response.json()),
            (StatusCode::OK, json!({ "snapshotsEnabled": false, "trashDays": 30 }))
        );
        let response = patch(&app, &admin, &json!({ "trashDays": 365 })).await;
        assert_eq!(response.json(), json!({ "snapshotsEnabled": false, "trashDays": 365 }));
        let response = patch(&app, &admin, &json!({ "trashDays": 1 })).await;
        assert_eq!(response.json(), json!({ "snapshotsEnabled": false, "trashDays": 1 }));

        assert_eq!(show(&app, &admin).await.json(), json!({ "snapshotsEnabled": false, "trashDays": 1 }));
    }

    #[tokio::test]
    async fn rejects_trash_days_out_of_range_and_unknown_fields() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        for (body, code) in [
            (json!({ "trashDays": 0 }), "invalid_trash_days"),
            (json!({ "trashDays": 366 }), "invalid_trash_days"),
            (json!({ "trashDays": -1 }), "invalid_request"),
            (json!({ "trashDays": 70000 }), "invalid_request"),
            (json!({ "snapshots": false }), "invalid_request"),
        ] {
            let response = patch(&app, &admin, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
        }
        assert_eq!(show(&app, &admin).await.json(), json!({ "snapshotsEnabled": true, "trashDays": 30 }));
    }

    #[tokio::test]
    async fn only_admins_see_and_change_settings() {
        let app = TestApp::new();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let shown = show(&app, &anna).await;
        assert_eq!((shown.status, shown.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        let changed = patch(&app, &anna, &json!({ "trashDays": 7 })).await;
        assert_eq!((changed.status, changed.error()), (StatusCode::FORBIDDEN, "forbidden".to_owned()));
        let anonymous = app.send(request(Method::GET, "/api/admin/settings").empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }
}
