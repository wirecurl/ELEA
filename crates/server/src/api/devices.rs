use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{BackupReport, BackupReported, Device, DeviceCreate, DeviceCreated, DeviceUse, ErrorBody};
use uuid::Uuid;

use super::session::check_password;
use crate::auth::Auth;
use crate::auth::token::Token;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{db, validate};

#[utoipa::path(
    post,
    path = "/api/auth/device",
    operation_id = "create_device",
    tag = "auth",
    request_body = DeviceCreate,
    responses(
        (status = CREATED, description = "The app install is signed in; the token is shown only here", body = DeviceCreated),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_device_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`invalid_credentials`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    Json(body): Json<DeviceCreate>,
) -> Result<(StatusCode, axum::Json<DeviceCreated>), Error> {
    let name = validate::display_name(&body.device_name, "invalid_device_name")?;
    let user = check_password(&state, &body.username, body.password, client).await?;
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let now = db::now();
    let device_id = state
        .store()
        .write(move |tx| Ok::<_, Error>(db::devices::create(tx, hash, user, &name, body.platform, now)?))
        .await?;
    Ok((StatusCode::CREATED, axum::Json(DeviceCreated { device_id, token: token.as_str().to_owned() })))
}

#[utoipa::path(
    get,
    path = "/api/devices",
    operation_id = "list_devices",
    tag = "devices",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's signed-in app installs, oldest first", body = [Device]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Device>>, Error> {
    let devices =
        state.store().read(move |conn| Ok::<_, Error>(db::devices::list(conn, auth.user, auth.device())?)).await?;
    Ok(axum::Json(devices))
}

#[utoipa::path(
    delete,
    path = "/api/devices/{id}",
    operation_id = "revoke_device",
    tag = "devices",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The device to revoke")),
    responses(
        (status = NO_CONTENT, description = "The device's token no longer works"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`device_not_found`: no such device of this user, or already revoked", body = ErrorBody),
    )
)]
pub(super) async fn revoke(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    // Admins may revoke any device; others only their own.
    let owner = (!auth.is_admin).then_some(auth.user);
    let now = db::now();
    let revoked = state
        .change(move |tx| {
            let revoked = db::devices::revoke(tx, id, owner, now)?;
            if revoked {
                db::alerts::end_silent(tx, id)?;
            }
            Ok(revoked)
        })
        .await?;
    if !revoked {
        return Err(Error::not_found("device_not_found"));
    }
    state.signed_out();
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/api/devices/current/backup",
    operation_id = "report_backup",
    tag = "devices",
    security(("device" = [])),
    request_body = BackupReport,
    responses(
        (status = OK, description = "Noted; the user sees it with the device", body = BackupReported),
        (status = BAD_REQUEST, description = "`invalid_request`, also without a device token", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn report_backup(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<BackupReport>,
) -> Result<axum::Json<BackupReported>, Error> {
    let Some(device) = auth.device() else {
        return Err(Error::invalid_request("only a device reports its backup"));
    };
    let now = db::now();
    let deleted_files_forgotten_at = state
        .change(move |tx| {
            db::device_backups::report(tx, device, &body, now)?;
            db::alerts::end_silent(tx, device)?;
            Ok(db::deleted_files::forgotten_at(tx, auth.user)?)
        })
        .await?;
    Ok(axum::Json(BackupReported { deleted_files_forgotten_at }))
}

#[utoipa::path(
    put,
    path = "/api/devices/{id}/use",
    operation_id = "set_device_use",
    tag = "devices",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A device of the user that backed up")),
    request_body = DeviceUse,
    responses(
        (status = NO_CONTENT, description = "Noted; nobody is told that an unused device is silent"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`device_not_found`: no such device of this user, or it never backed up", body = ErrorBody),
    )
)]
pub(super) async fn set_use(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Json(body): Json<DeviceUse>,
) -> Result<StatusCode, Error> {
    let now = db::now();
    state
        .change(move |tx| {
            if !db::device_backups::set_unused(tx, auth.user, id, body.unused, now)? {
                return Err(Error::not_found("device_not_found"));
            }
            if body.unused {
                db::alerts::end_silent(tx, id)?;
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{PASSWORD, Session, TestApp, TestResponse, request};

    async fn sign_in_device(app: &TestApp, username: &str, password: &str) -> TestResponse {
        app.send(request(Method::POST, "/api/auth/device").json(&json!({
            "username": username,
            "password": password,
            "deviceName": " Anna's iPhone ",
            "platform": "ios",
        })))
        .await
    }

    async fn with_bearer(app: &TestApp, method: Method, uri: &str, token: &str) -> TestResponse {
        app.send(request(method, uri).bearer(token).empty()).await
    }

    async fn list(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/devices").session(session).empty()).await.json()
    }

    fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
        assert_eq!((response.status, response.error()), (status, code.to_owned()));
    }

    #[tokio::test]
    async fn a_device_signs_in_with_its_own_token() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let (id, token) = app.device("anna").await;

        let me = with_bearer(&app, Method::GET, "/api/me", &token).await;
        assert_eq!((me.status, me.json()["id"].as_str()), (StatusCode::OK, Some(anna.id.as_str())));
        let listed = with_bearer(&app, Method::GET, "/api/devices", &token).await.json();
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        assert_eq!(listed[0]["id"], id.as_str());
        assert_eq!(listed[0]["name"], "Anna's iPhone");
        assert_eq!(listed[0]["platform"], "ios");
        assert_eq!(listed[0]["current"], true);
        assert!(listed[0]["createdAt"].as_str().is_some_and(|time| time.ends_with('Z')));
        assert_eq!(list(&app, &anna).await[0]["current"], false);
        assert_eq!(app.query_i64("SELECT count(*) FROM devices WHERE token_hash = CAST(?1 AS BLOB)", [token]).await, 0);
    }

    #[tokio::test]
    async fn device_sign_in_checks_the_password_and_the_fields() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;

        assert_error(
            &sign_in_device(&app, "anna", "wrong password").await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        );
        let blank = json!({ "username": "anna", "password": PASSWORD, "deviceName": " ", "platform": "ios" });
        let response = app.send(request(Method::POST, "/api/auth/device").json(&blank)).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_device_name");
        let unknown = json!({ "username": "anna", "password": PASSWORD, "deviceName": "Phone", "platform": "symbian" });
        let response = app.send(request(Method::POST, "/api/auth/device").json(&unknown)).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");
        assert_eq!(app.query_i64("SELECT count(*) FROM devices", []).await, 0);
    }

    #[tokio::test]
    async fn device_sign_in_shares_the_throttle() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        for _ in 0..6 {
            sign_in_device(&app, "anna", "wrong password").await;
        }

        assert_error(&sign_in_device(&app, "anna", PASSWORD).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    }

    #[tokio::test]
    async fn rejects_malformed_and_unknown_tokens() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        for authorization in [
            "Bearer garbage".to_owned(),
            format!("Basic {token}"),
            format!("Bearer{token}"),
            format!("Bearer {}", crate::auth::token::Token::generate().expect("token").as_str()),
        ] {
            let response =
                app.send(request(Method::GET, "/api/me").header("authorization", &authorization).empty()).await;
            assert_error(&response, StatusCode::UNAUTHORIZED, "unauthenticated");
        }
        let response = app
            .send(request(Method::GET, "/api/me").header("authorization", "Bearer garbage").session(&anna).empty())
            .await;
        assert_error(&response, StatusCode::UNAUTHORIZED, "unauthenticated");
        let lower =
            app.send(request(Method::GET, "/api/me").header("authorization", format!("bearer {token}")).empty()).await;
        assert_eq!(lower.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_disabled_users_devices_stop_working() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        app.sql("UPDATE users SET disabled_at = unixepoch()", []).await;

        assert_error(
            &with_bearer(&app, Method::GET, "/api/me", &token).await,
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
        );
    }

    #[tokio::test]
    async fn last_seen_is_written_at_most_every_fifteen_minutes() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let age = || app.query_i64("SELECT unixepoch() - last_seen_at FROM devices", []);

        app.sql("UPDATE devices SET last_seen_at = unixepoch() - 600", []).await;
        with_bearer(&app, Method::GET, "/api/me", &token).await;
        assert!(age().await >= 600);

        app.sql("UPDATE devices SET last_seen_at = unixepoch() - 900", []).await;
        with_bearer(&app, Method::GET, "/api/me", &token).await;
        assert!(age().await < 5);
    }

    async fn report(app: &TestApp, token: &str, report: &Value) -> TestResponse {
        app.send(request(Method::PUT, "/api/devices/current/backup").bearer(token).json(report)).await
    }

    #[tokio::test]
    async fn a_device_reports_its_backup() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        assert_eq!(list(&app, &anna).await[0]["backup"], Value::Null);

        for state in
            [json!({ "waiting": 5, "failed": 1, "leftOut": 0 }), json!({ "waiting": 0, "failed": 1, "leftOut": 7 })]
        {
            assert_eq!(report(&app, &token, &state).await.status, StatusCode::OK);
            let backup = list(&app, &anna).await[0]["backup"].clone();
            assert_eq!(backup["report"], state);
            assert_eq!((&backup["silent"], &backup["unused"]), (&json!(false), &json!(false)));
            assert!(backup["activeAt"].is_string());
        }

        let forgotten = app.send(request(Method::DELETE, "/api/me/deleted-files").session(&anna).empty()).await;
        assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
        let answer = report(&app, &token, &json!({ "waiting": 0, "failed": 0, "leftOut": 0 })).await.json();
        assert!(answer["deletedFilesForgottenAt"].is_string(), "so that it asks again: {answer}");

        let invalid = report(&app, &token, &json!({ "waiting": -1, "failed": 0, "leftOut": 0 })).await;
        assert_error(&invalid, StatusCode::BAD_REQUEST, "invalid_request");
        let session = app
            .send(
                request(Method::PUT, "/api/devices/current/backup")
                    .session(&anna)
                    .json(&json!({ "waiting": 0, "failed": 0, "leftOut": 0 })),
            )
            .await;
        assert_error(&session, StatusCode::BAD_REQUEST, "invalid_request");
    }

    #[tokio::test]
    async fn asking_what_to_upload_counts_as_backing_up_once_a_day() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;
        let ask = async || {
            let body = json!({ "items": [{ "localId": "1", "role": "photo", "sha256": "a".repeat(64) }] });
            let response = app.send(request(Method::POST, "/api/uploads/check").bearer(&token).json(&body)).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        };
        let days = || app.query_i64("SELECT active_days FROM device_backups", []);

        ask().await;
        ask().await;
        assert_eq!(days().await, 1);
        assert_eq!(list(&app, &anna).await[0]["backup"]["report"], Value::Null, "an app that does not report");
        app.sql("UPDATE device_backups SET first_at = first_at - 86400, last_at = last_at - 86400", []).await;
        ask().await;
        assert_eq!(days().await, 2);
        app.sql("UPDATE device_backups SET unused_since = 1", []).await;
        ask().await;
        assert_eq!(list(&app, &anna).await[0]["backup"]["unused"], json!(false), "it is used after all");
    }

    #[tokio::test]
    async fn a_user_revokes_their_own_device() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (id, token) = app.device("anna").await;
        let uri = format!("/api/devices/{id}");

        let response = app.send(request(Method::DELETE, &uri).session(&anna).empty()).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_error(
            &with_bearer(&app, Method::GET, "/api/me", &token).await,
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
        );
        assert_eq!(list(&app, &anna).await, json!([]));
        let again = app.send(request(Method::DELETE, &uri).session(&anna).empty()).await;
        assert_error(&again, StatusCode::NOT_FOUND, "device_not_found");
    }

    #[tokio::test]
    async fn a_device_revokes_itself_without_an_origin() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let (id, token) = app.device("anna").await;

        let response = with_bearer(&app, Method::DELETE, &format!("/api/devices/{id}"), &token).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_eq!(with_bearer(&app, Method::GET, "/api/me", &token).await.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn only_admins_revoke_devices_of_others() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;
        let ben = app.sign_up("ben", false).await;
        app.sign_up("anna", false).await;
        let (id, token) = app.device("anna").await;
        let uri = format!("/api/devices/{id}");

        let response = app.send(request(Method::DELETE, &uri).session(&ben).empty()).await;
        assert_error(&response, StatusCode::NOT_FOUND, "device_not_found");
        assert_eq!(with_bearer(&app, Method::GET, "/api/me", &token).await.status, StatusCode::OK);

        let response = app.send(request(Method::DELETE, &uri).session(&admin).empty()).await;
        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_eq!(with_bearer(&app, Method::GET, "/api/me", &token).await.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn revoking_checks_the_id_and_the_origin() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (id, token) = app.device("anna").await;

        let response = app.send(request(Method::DELETE, "/api/devices/not-a-uuid").session(&anna).empty()).await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");
        let unknown = format!("/api/devices/{}", uuid::Uuid::now_v7());
        assert_error(
            &app.send(request(Method::DELETE, &unknown).session(&anna).empty()).await,
            StatusCode::NOT_FOUND,
            "device_not_found",
        );

        let cross_site = app
            .send(
                request(Method::DELETE, &format!("/api/devices/{id}"))
                    .header("cookie", &anna.cookie)
                    .header("origin", "https://evil.example")
                    .header("host", "localhost")
                    .empty(),
            )
            .await;
        assert_error(&cross_site, StatusCode::FORBIDDEN, "origin_not_allowed");
        let no_origin = app
            .send(request(Method::DELETE, &format!("/api/devices/{id}")).header("cookie", &anna.cookie).empty())
            .await;
        assert_error(&no_origin, StatusCode::FORBIDDEN, "origin_not_allowed");
        assert_eq!(with_bearer(&app, Method::GET, "/api/me", &token).await.status, StatusCode::OK);
    }
}
