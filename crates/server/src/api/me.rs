use std::net::IpAddr;
use std::time::Instant;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Me, PasswordChange, PasswordConfirmation};
use uuid::Uuid;

use super::session::check_password;
use crate::auth::Auth;
use crate::error::Error;
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{db, extract, validate};

#[utoipa::path(
    get,
    path = "/api/me",
    operation_id = "show_me",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The signed-in user", body = Me),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn show(State(state): State<AppState>, auth: Auth) -> Result<Json<Me>, Error> {
    let me = state.store().read(move |conn| Ok::<_, Error>(db::users::me(conn, auth.user)?)).await?;
    me.map(Json).ok_or_else(Error::unauthenticated)
}

#[utoipa::path(
    post,
    path = "/api/me/confirmation",
    operation_id = "confirm_password",
    tag = "account",
    security(("session" = []), ("device" = [])),
    request_body = PasswordConfirmation,
    responses(
        (status = NO_CONTENT, description = "Confirmed; for five minutes this session or device may add a passkey, link \
          an identity or set a first password, or with the purpose `hidden` it is in the area of what the user hides"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`wrong_password`, also for an account without one; or \
          `origin_not_allowed`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn confirm(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    auth: Auth,
    extract::Json(body): extract::Json<PasswordConfirmation>,
) -> Result<StatusCode, Error> {
    check_current_password(&state, auth.user, body.password, client).await?;
    state.confirmations().confirm(auth.credential_id(), body.purpose, Instant::now());
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/me/password",
    tag = "account",
    security(("session" = []), ("device" = [])),
    request_body = PasswordChange,
    responses(
        (status = NO_CONTENT, description = "Changed, or set for an account that had none; the user's other web \
          sessions are signed out, devices stay"),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_password`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`wrong_password`; `confirmation_required`: an account without a password \
          confirms with a passkey or at a linked provider before setting one; or `origin_not_allowed`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn change_password(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    auth: Auth,
    extract::Json(body): extract::Json<PasswordChange>,
) -> Result<StatusCode, Error> {
    validate::password(&body.new_password)?;
    let user = auth.user;
    let has_password = state
        .store()
        .read(move |conn| Ok::<_, Error>(db::users::has_password(conn, user)?))
        .await?
        .ok_or_else(Error::unauthenticated)?;
    match (has_password, body.current_password) {
        (true, Some(current)) => check_current_password(&state, user, current, client).await?,
        (true, None) => return Err(wrong_password()),
        // Without a password to give, the user proves themselves with a passkey or at a linked provider instead.
        (false, None) => state.confirmations().require(auth.credential_id(), Instant::now())?,
        (false, Some(_)) => return Err(Error::invalid_request("the account has no password to give")),
    }
    let password_hash = state.passwords().hash(body.new_password).await?;
    let keep = auth.session();
    state
        .store()
        .write(move |tx| {
            db::users::set_password_hash(tx, user, &password_hash)?;
            // Web sessions cannot be listed or revoked one by one, so a new password signs out all but this one.
            db::sessions::delete_others(tx, user, keep)?;
            Ok::<_, Error>(())
        })
        .await?;
    state.signed_out();
    Ok(StatusCode::NO_CONTENT)
}

/// Checks the password of the signed-in `user`, answering `wrong_password` when it is not theirs.
pub(super) async fn check_current_password(
    state: &AppState,
    user: Uuid,
    password: String,
    client: IpAddr,
) -> Result<(), Error> {
    let username = state
        .store()
        .read(move |conn| Ok::<_, Error>(db::users::username(conn, user)?))
        .await?
        .ok_or_else(Error::unauthenticated)?;
    // Sign-in's check, throttle included, so a stolen session cannot be used to guess the password.
    match check_password(state, &username, password, client).await {
        Ok(id) if id == user => Ok(()),
        Ok(_) | Err(Error::Client { code: "invalid_credentials", .. }) => Err(wrong_password()),
        Err(error) => Err(error),
    }
}

/// Refuses a change that would leave the account without a way to sign in; the transaction rolls it back.
pub(super) fn last_sign_in_method() -> Error {
    Error::conflict("last_sign_in_method", "the account could not sign in without it")
}

fn wrong_password() -> Error {
    Error::client(StatusCode::FORBIDDEN, "wrong_password", "the current password is wrong")
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use axum::http::{Method, StatusCode};
    use elea_protocol::ConfirmationPurpose;
    use serde_json::json;

    use crate::auth::token::Token;
    use crate::auth::{SESSION_COOKIE, confirmation};
    use crate::testing::{PASSWORD, Session, TestApp, TestRequest, TestResponse, request};

    async fn me(app: &TestApp, cookie: Option<&str>) -> TestResponse {
        let request = request(Method::GET, "/api/me");
        let request = match cookie {
            Some(cookie) => request.header("cookie", cookie),
            None => request,
        };
        app.send(request.empty()).await
    }

    fn assert_unauthenticated(response: &TestResponse) {
        assert_eq!((response.status, response.error()), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
    }

    #[tokio::test]
    async fn shows_the_signed_in_user() {
        let app = TestApp::new();
        app.sign_up("anna", true).await;
        let ben = app.sign_up("ben", false).await;

        let response = app.send(request(Method::GET, "/api/me").session(&ben).empty()).await;

        assert_eq!(response.status, StatusCode::OK);
        let me = response.json();
        assert_eq!(
            (me["id"].as_str(), &me["username"], &me["isAdmin"]),
            (Some(ben.id.as_str()), &"ben".into(), &false.into())
        );
    }

    #[tokio::test]
    async fn needs_a_valid_session() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let unknown = format!("{SESSION_COOKIE}={}", Token::generate().expect("token").as_str());

        assert_unauthenticated(&me(&app, None).await);
        assert_unauthenticated(&me(&app, Some(&unknown)).await);
        assert_unauthenticated(&me(&app, Some(&format!("{SESSION_COOKIE}=garbage"))).await);
    }

    #[tokio::test]
    async fn a_session_ends_after_thirty_idle_days() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        app.sql("UPDATE sessions SET last_used_at = unixepoch() - 30 * 86400 + 60", []).await;
        assert_eq!(me(&app, Some(&anna.cookie)).await.status, StatusCode::OK);

        app.sql("UPDATE sessions SET last_used_at = unixepoch() - 30 * 86400", []).await;
        assert_unauthenticated(&me(&app, Some(&anna.cookie)).await);
    }

    #[tokio::test]
    async fn use_extends_a_session_but_writes_at_most_every_fifteen_minutes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let last_used = || app.query_i64("SELECT unixepoch() - last_used_at FROM sessions", []);

        app.sql("UPDATE sessions SET last_used_at = unixepoch() - 600", []).await;
        me(&app, Some(&anna.cookie)).await;
        assert!(last_used().await >= 600, "not written within fifteen minutes");

        app.sql("UPDATE sessions SET last_used_at = unixepoch() - 900", []).await;
        me(&app, Some(&anna.cookie)).await;
        assert!(last_used().await < 5, "written after fifteen minutes");
    }

    async fn change(app: &TestApp, request: TestRequest, current: &str, new: &str) -> TestResponse {
        app.send(request.json(&json!({ "currentPassword": current, "newPassword": new }))).await
    }

    fn post() -> TestRequest {
        request(Method::POST, "/api/me/password")
    }

    const NEW: &str = "a new password";

    #[tokio::test]
    async fn changing_the_password_keeps_this_session_and_devices_and_ends_other_sessions() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let other = app.sign_in("anna", PASSWORD).await.session_cookie().expect("cookie");
        let (_, token) = app.device("anna").await;

        let response = change(&app, post().session(&anna), PASSWORD, NEW).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_eq!(me(&app, Some(&anna.cookie)).await.status, StatusCode::OK);
        assert_unauthenticated(&me(&app, Some(&other)).await);
        assert_eq!(app.send(request(Method::GET, "/api/me").bearer(&token).empty()).await.status, StatusCode::OK);
        assert_eq!(app.sign_in("anna", PASSWORD).await.status, StatusCode::UNAUTHORIZED);
        assert_eq!(app.sign_in("anna", NEW).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn a_device_changing_the_password_ends_all_sessions() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (_, token) = app.device("anna").await;

        let response = change(&app, post().bearer(&token), PASSWORD, NEW).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert_unauthenticated(&me(&app, Some(&anna.cookie)).await);
        assert_eq!(app.send(request(Method::GET, "/api/me").bearer(&token).empty()).await.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn changing_the_password_needs_the_current_one_and_a_valid_new_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let wrong = change(&app, post().session(&anna), "wrong password", NEW).await;
        assert_eq!((wrong.status, wrong.error()), (StatusCode::FORBIDDEN, "wrong_password".to_owned()));
        let short = change(&app, post().session(&anna), PASSWORD, "short").await;
        assert_eq!((short.status, short.error()), (StatusCode::BAD_REQUEST, "invalid_password".to_owned()));
        assert_unauthenticated(&change(&app, post(), PASSWORD, NEW).await);
        let cross_site =
            change(&app, post().header("cookie", &anna.cookie).header("origin", "https://evil.example"), PASSWORD, NEW)
                .await;
        assert_eq!((cross_site.status, cross_site.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));

        assert_eq!(app.sign_in("anna", PASSWORD).await.status, StatusCode::NO_CONTENT);
    }

    /// Confirms the session `sql` selects at `when`, as the password or a provider would.
    async fn confirm_at(app: &TestApp, sql: &'static str, when: Instant) {
        let session = app.query_text(sql).await;
        app.state().confirmations().confirm(session.parse().expect("an id"), ConfirmationPurpose::Account, when);
    }

    const FIRST_SESSION: &str = "SELECT id FROM sessions ORDER BY id LIMIT 1";
    const SECOND_SESSION: &str = "SELECT id FROM sessions ORDER BY id DESC LIMIT 1";

    #[tokio::test]
    async fn an_account_without_a_password_sets_one_with_a_fresh_confirmation_of_this_session() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let other =
            Session { cookie: app.sign_in("anna", PASSWORD).await.session_cookie().expect("cookie"), ..anna.clone() };
        let set = |request: TestRequest| app.send(request.json(&json!({ "newPassword": NEW })));
        let missing = set(post().session(&anna)).await;
        assert_eq!((missing.status, missing.error()), (StatusCode::FORBIDDEN, "wrong_password".to_owned()));
        app.sql("UPDATE users SET password_hash = NULL", []).await;
        let required = |response: TestResponse| {
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::FORBIDDEN, "confirmation_required".to_owned())
            );
        };

        let given = change(&app, post().session(&anna), PASSWORD, NEW).await;
        assert_eq!((given.status, given.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        required(set(post().session(&anna)).await);
        let expired = Instant::now().checked_sub(confirmation::LIFETIME).expect("an earlier instant");
        confirm_at(&app, FIRST_SESSION, expired).await;
        required(set(post().session(&anna)).await);
        confirm_at(&app, SECOND_SESSION, Instant::now()).await;
        required(set(post().session(&anna)).await);
        assert_eq!(set(post().session(&other)).await.status, StatusCode::NO_CONTENT, "the confirmed session");

        assert_eq!(app.sign_in("anna", NEW).await.status, StatusCode::NO_CONTENT);
        let again = set(post().session(&other)).await;
        assert_eq!((again.status, again.error()), (StatusCode::FORBIDDEN, "wrong_password".to_owned()));
    }

    #[tokio::test]
    async fn confirming_the_password_confirms_only_this_session() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let confirm = |password: &'static str| {
            app.send(
                request(Method::POST, "/api/me/confirmation").session(&anna).json(&json!({ "password": password })),
            )
        };

        let wrong = confirm("wrong password").await;
        assert_eq!((wrong.status, wrong.error()), (StatusCode::FORBIDDEN, "wrong_password".to_owned()));
        let session = app.query_text(FIRST_SESSION).await.parse().expect("an id");
        assert!(app.state().confirmations().require(session, Instant::now()).is_err());

        assert_eq!(confirm(PASSWORD).await.status, StatusCode::NO_CONTENT);
        assert!(app.state().confirmations().require(session, Instant::now()).is_ok());
        let later = Instant::now() + confirmation::LIFETIME;
        assert!(app.state().confirmations().require(session, later).is_err(), "runs out");
    }

    #[tokio::test]
    async fn guessing_the_current_password_is_throttled() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for _ in 0..6 {
            change(&app, post().session(&anna), "wrong password", NEW).await;
        }

        let response = change(&app, post().session(&anna), PASSWORD, NEW).await;

        assert_eq!(
            (response.status, response.error()),
            (StatusCode::TOO_MANY_REQUESTS, "too_many_attempts".to_owned())
        );
    }

    #[tokio::test]
    async fn a_disabled_user_is_signed_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        app.sql("UPDATE users SET disabled_at = unixepoch()", []).await;

        assert_unauthenticated(&me(&app, Some(&anna.cookie)).await);
    }
}
