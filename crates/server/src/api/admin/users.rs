use axum::extract::State;
use elea_protocol::{ErrorBody, User, UserUpdate};
use uuid::Uuid;

use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/admin/users",
    operation_id = "list_users",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Every account, oldest first", body = [User]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(State(state): State<AppState>, _: Admin) -> Result<axum::Json<Vec<User>>, Error> {
    Ok(axum::Json(state.store().read(|conn| Ok::<_, Error>(db::users::list(conn)?)).await?))
}

#[utoipa::path(
    patch,
    path = "/api/admin/users/{id}",
    operation_id = "update_user",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The account to change")),
    request_body = UserUpdate,
    responses(
        (status = OK, description = "The changed account. Disabling signs out its sessions and devices", body = User),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`user_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`last_admin`: the last enabled admin can be neither demoted nor disabled", body = ErrorBody),
    )
)]
pub(in crate::api) async fn update(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<UserUpdate>,
) -> Result<axum::Json<User>, Error> {
    let now = db::now();
    let user = state
        .store()
        .write(move |tx| {
            let user = db::users::get(tx, id)?.ok_or_else(|| Error::not_found("user_not_found"))?;
            let is_admin = body.is_admin.unwrap_or(user.is_admin);
            let disabled = body.disabled.unwrap_or(user.disabled);
            if (is_admin, disabled) == (user.is_admin, user.disabled) {
                return Ok(user);
            }
            let stays_active_admin = is_admin && !disabled;
            if user.is_admin && !user.disabled && !stays_active_admin && db::users::active_admins(tx)? <= 1 {
                return Err(Error::conflict(
                    "last_admin",
                    "the last enabled admin can be neither demoted nor disabled",
                ));
            }
            db::users::set_access(tx, id, is_admin, disabled, now)?;
            if disabled && !user.disabled {
                db::sessions::delete_others(tx, id, None)?;
                db::devices::revoke_all(tx, id, now)?;
            }
            db::users::get(tx, id)?.ok_or_else(|| Error::internal("the changed account disappeared"))
        })
        .await?;
    if user.disabled {
        state.signed_out();
    }
    Ok(axum::Json(user))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{PASSWORD, Session, TestApp, TestResponse, request};

    async fn patch(app: &TestApp, session: &Session, id: &str, body: &Value) -> TestResponse {
        app.send(request(Method::PATCH, &format!("/api/admin/users/{id}")).session(session).json(body)).await
    }

    async fn list(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/users").session(session).empty()).await
    }

    fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
        assert_eq!((response.status, response.error()), (status, code.to_owned()));
    }

    #[tokio::test]
    async fn lists_every_account_oldest_first() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let response = list(&app, &admin).await;

        assert_eq!(response.status, StatusCode::OK);
        let users = response.json();
        assert_eq!(users.as_array().map(Vec::len), Some(2));
        assert_eq!(users[0]["id"].as_str(), Some(admin.id.as_str()));
        assert_eq!(users[1]["id"].as_str(), Some(anna.id.as_str()));
        assert_eq!(users[1]["username"], "anna");
        assert_eq!(users[1]["isAdmin"], false);
        assert_eq!(users[1]["disabled"], false);
        assert!(users[1]["createdAt"].is_string());
        assert!(users[1].get("passwordHash").is_none());
    }

    #[tokio::test]
    async fn promotes_and_demotes_admins() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let seq = || app.query_i64("SELECT seq FROM users WHERE username = 'anna'", []);
        let before = seq().await;

        let promoted = patch(&app, &admin, &anna.id, &json!({ "isAdmin": true })).await;
        assert_eq!((promoted.status, &promoted.json()["isAdmin"]), (StatusCode::OK, &json!(true)));
        assert!(seq().await > before, "a change takes a new sequence number");
        assert_eq!(list(&app, &anna).await.status, StatusCode::OK, "anna is an admin now");

        let demoted = patch(&app, &admin, &anna.id, &json!({ "isAdmin": false })).await;
        assert_eq!(demoted.json()["isAdmin"], false);
        assert_error(&list(&app, &anna).await, StatusCode::FORBIDDEN, "forbidden");
    }

    #[tokio::test]
    async fn an_unchanged_account_keeps_its_sequence_number() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let before = app.query_i64("SELECT seq FROM users WHERE username = 'anna'", []).await;

        for body in [json!({}), json!({ "isAdmin": false, "disabled": false })] {
            let response = patch(&app, &admin, &anna.id, &body).await;
            assert_eq!(response.status, StatusCode::OK);
        }

        assert_eq!(app.query_i64("SELECT seq FROM users WHERE username = 'anna'", []).await, before);
    }

    #[tokio::test]
    async fn disabling_signs_out_everywhere_and_enabling_lets_the_user_sign_in_again() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        let disabled = patch(&app, &admin, &anna.id, &json!({ "disabled": true })).await;

        assert_eq!((disabled.status, &disabled.json()["disabled"]), (StatusCode::OK, &json!(true)));
        assert_eq!(app.query_i64("SELECT count(*) FROM sessions WHERE user_id = ?1", [anna.id.clone()]).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM devices WHERE revoked_at IS NULL", []).await, 0);
        assert_eq!(
            app.send(request(Method::GET, "/api/me").bearer(&token).empty()).await.status,
            StatusCode::UNAUTHORIZED
        );
        assert_error(&app.sign_in("anna", PASSWORD).await, StatusCode::UNAUTHORIZED, "invalid_credentials");

        let enabled = patch(&app, &admin, &anna.id, &json!({ "disabled": false })).await;
        assert_eq!(enabled.json()["disabled"], false);
        assert_eq!(app.sign_in("anna", PASSWORD).await.status, StatusCode::NO_CONTENT);
        assert_eq!(
            app.send(request(Method::GET, "/api/me").bearer(&token).empty()).await.status,
            StatusCode::UNAUTHORIZED,
            "revoked devices stay revoked"
        );
    }

    #[tokio::test]
    async fn the_last_admin_can_be_neither_demoted_nor_disabled() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let ben = app.sign_up("ben", true).await;

        for body in [json!({ "isAdmin": false }), json!({ "disabled": true })] {
            assert_eq!(patch(&app, &admin, &ben.id, &json!({ "disabled": true })).await.status, StatusCode::OK);
            let response = patch(&app, &admin, &admin.id, &body).await;
            assert_error(&response, StatusCode::CONFLICT, "last_admin");
            assert_eq!(patch(&app, &admin, &ben.id, &json!({ "disabled": false })).await.status, StatusCode::OK);
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM users WHERE is_admin = 1 AND disabled_at IS NULL", []).await, 2);
    }

    #[tokio::test]
    async fn an_admin_may_step_down_while_another_admin_remains() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        app.sign_up("ben", true).await;

        let response = patch(&app, &admin, &admin.id, &json!({ "isAdmin": false })).await;

        assert_eq!(response.json()["isAdmin"], false);
        assert_error(&list(&app, &admin).await, StatusCode::FORBIDDEN, "forbidden");
    }

    #[tokio::test]
    async fn rejects_unknown_users_bad_bodies_and_non_admins() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;

        let unknown = patch(&app, &admin, &uuid::Uuid::now_v7().to_string(), &json!({ "disabled": true })).await;
        assert_error(&unknown, StatusCode::NOT_FOUND, "user_not_found");
        assert_error(
            &patch(&app, &admin, &anna.id, &json!({ "name": "Ann" })).await,
            StatusCode::BAD_REQUEST,
            "invalid_request",
        );
        assert_error(
            &patch(&app, &admin, &anna.id, &json!({ "disabled": "yes" })).await,
            StatusCode::BAD_REQUEST,
            "invalid_request",
        );
        assert_error(
            &patch(&app, &anna, &admin.id, &json!({ "disabled": true })).await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
        assert_error(&list(&app, &anna).await, StatusCode::FORBIDDEN, "forbidden");
        let anonymous = app.send(request(Method::GET, "/api/admin/users").empty()).await;
        assert_error(&anonymous, StatusCode::UNAUTHORIZED, "unauthenticated");
    }
}
