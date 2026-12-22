use std::net::IpAddr;
use std::time::Instant;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use elea_protocol::{ErrorBody, SessionCreate};
use uuid::Uuid;

use super::user_agent;
use crate::auth::throttle::Key;
use crate::auth::token::Token;
use crate::auth::{self, cleared_session_cookie_header, session_cookie_header};
use crate::error::Error;
use crate::extract::Json;
use crate::proxies::ClientAddress;
use crate::state::AppState;
use crate::{db, validate};

type WithCookie = (StatusCode, [(HeaderName, HeaderValue); 1]);

#[utoipa::path(
    post,
    path = "/api/auth/session",
    operation_id = "create_session",
    tag = "auth",
    request_body = SessionCreate,
    responses(
        (status = NO_CONTENT, description = "Signed in; the session cookie is set"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`invalid_credentials`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = TOO_MANY_REQUESTS, description = "`too_many_attempts`; `Retry-After` says when to try again", body = ErrorBody),
    )
)]
pub(super) async fn create(
    State(state): State<AppState>,
    ClientAddress(client): ClientAddress,
    headers: HeaderMap,
    Json(body): Json<SessionCreate>,
) -> Result<WithCookie, Error> {
    if auth::is_cross_site(&headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let user = check_password(&state, &body.username, body.password, client).await?;
    let token = Token::generate().map_err(Error::internal)?;
    let hash = token.hash();
    let user_agent = user_agent(&headers);
    let now = db::now();
    state
        .store()
        .write(move |tx| Ok::<_, Error>(db::sessions::create(tx, hash, user, user_agent.as_deref(), now)?))
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session_cookie_header(&token, state.config().public_url.as_ref()))],
    ))
}

#[utoipa::path(
    delete,
    path = "/api/auth/session",
    operation_id = "delete_session",
    tag = "auth",
    responses(
        (status = NO_CONTENT, description = "Signed out; the session ended and the cookie is cleared"),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
pub(super) async fn delete(State(state): State<AppState>, headers: HeaderMap) -> Result<WithCookie, Error> {
    let public_url = state.config().public_url.as_ref();
    if let Some(token) = auth::session_cookie(&headers) {
        if !auth::is_same_origin(&headers, public_url) {
            return Err(Error::origin_not_allowed());
        }
        let hash = token.hash();
        state.store().write(move |tx| Ok::<_, Error>(db::sessions::delete(tx, hash)?)).await?;
        state.signed_out();
    }
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cleared_session_cookie_header(public_url))]))
}

/// The id of the enabled account `username` and `password` belong to. Unknown users, wrong passwords and disabled
/// accounts get the same answer after the same work; attempts are throttled per username and client address.
pub(super) async fn check_password(
    state: &AppState,
    username: &str,
    password: String,
    client: IpAddr,
) -> Result<Uuid, Error> {
    let username = validate::username(username).ok();
    let mut keys = vec![Key::address(client)];
    keys.extend(username.clone().map(Key::Username));
    state.throttle().attempt(&keys, Instant::now()).map_err(|retry_after| Error::TooManyAttempts { retry_after })?;
    let Some(username) = username.filter(|_| validate::password(&password).is_ok()) else {
        return Err(Error::invalid_credentials());
    };
    let found = state.store().read(move |conn| Ok::<_, Error>(db::users::credentials(conn, &username)?)).await?;
    let matches =
        state.passwords().verify(password, found.as_ref().and_then(|user| user.password_hash.clone())).await?;
    match found {
        Some(user) if matches && !user.disabled => {
            state.throttle().succeeded(&keys);
            Ok(user.id)
        }
        _ => Err(Error::invalid_credentials()),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode, header};
    use serde_json::json;

    use crate::testing::{PASSWORD, Session, TestApp, TestResponse, request};

    /// Signs in from the given address.
    async fn sign_in(app: &TestApp, username: &str, password: &str, from: [u8; 4]) -> TestResponse {
        app.send(
            request(Method::POST, "/api/auth/session")
                .from(from)
                .json(&json!({ "username": username, "password": password })),
        )
        .await
    }

    async fn me(app: &TestApp, cookie: &str) -> StatusCode {
        app.send(request(Method::GET, "/api/me").header("cookie", cookie).empty()).await.status
    }

    fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
        assert_eq!((response.status, response.error()), (status, code.to_owned()));
    }

    const HOME: [u8; 4] = [192, 168, 1, 10];

    #[tokio::test]
    async fn signs_in_with_a_session_cookie() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;

        let response = sign_in(&app, " Anna ", PASSWORD, HOME).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert!(response.set_cookie().expect("cookie").contains("; HttpOnly; SameSite=Lax; Max-Age="));
        assert_eq!(me(&app, &response.session_cookie().expect("cookie")).await, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT count(*) FROM sessions", []).await, 2);
    }

    #[tokio::test]
    async fn the_same_answer_for_every_wrong_sign_in() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        app.sign_up("ben", false).await;
        app.sql("UPDATE users SET disabled_at = unixepoch() WHERE username = 'ben'", []).await;

        for (username, password) in [
            ("anna", "wrong password"),
            ("nobody", PASSWORD),
            ("ben", PASSWORD),
            ("not a username", PASSWORD),
            ("anna", "short"),
            ("anna", &"x".repeat(1025)),
        ] {
            let response = sign_in(&app, username, password, HOME).await;
            assert_error(&response, StatusCode::UNAUTHORIZED, "invalid_credentials");
            assert!(response.set_cookie().is_none());
        }
    }

    #[tokio::test]
    async fn throttles_guessing_a_username() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        for _ in 0..6 {
            assert_error(
                &sign_in(&app, "anna", "wrong password", HOME).await,
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
            );
        }

        let response = sign_in(&app, "anna", PASSWORD, [10, 0, 0, 1]).await;

        assert_error(&response, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
        assert_eq!(response.headers[header::RETRY_AFTER], "1");
    }

    #[tokio::test]
    async fn throttles_guessing_from_one_address() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        for n in 0..21 {
            sign_in(&app, &format!("user{n}"), "wrong password", HOME).await;
        }

        assert_error(&sign_in(&app, "anna", PASSWORD, HOME).await, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
        assert_eq!(sign_in(&app, "anna", PASSWORD, [10, 0, 0, 1]).await.status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn a_successful_sign_in_resets_the_username() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        for _ in 0..5 {
            sign_in(&app, "anna", "wrong password", HOME).await;
        }
        assert_eq!(sign_in(&app, "anna", PASSWORD, HOME).await.status, StatusCode::NO_CONTENT);

        for _ in 0..5 {
            assert_error(
                &sign_in(&app, "anna", "wrong password", HOME).await,
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
            );
        }
    }

    #[tokio::test]
    async fn rejects_malformed_bodies_and_other_sites() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;

        let response = app
            .send(
                request(Method::POST, "/api/auth/session")
                    .json(&json!({ "username": "anna", "password": PASSWORD, "remember": true })),
            )
            .await;
        assert_error(&response, StatusCode::BAD_REQUEST, "invalid_request");

        let response = app
            .send(
                request(Method::POST, "/api/auth/session")
                    .header("sec-fetch-site", "cross-site")
                    .json(&json!({ "username": "anna", "password": PASSWORD })),
            )
            .await;
        assert_error(&response, StatusCode::FORBIDDEN, "origin_not_allowed");
    }

    async fn sign_out(app: &TestApp, anna: &Session) -> TestResponse {
        app.send(request(Method::DELETE, "/api/auth/session").session(anna).empty()).await
    }

    #[tokio::test]
    async fn signing_out_ends_the_session_and_clears_the_cookie() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let response = sign_out(&app, &anna).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert!(
            response
                .set_cookie()
                .expect("cookie")
                .starts_with("elea_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM sessions", []).await, 0);
        assert_eq!(me(&app, &anna.cookie).await, StatusCode::UNAUTHORIZED);
        assert_eq!(sign_out(&app, &anna).await.status, StatusCode::NO_CONTENT, "signing out twice is fine");
    }

    #[tokio::test]
    async fn signing_out_without_a_session_still_clears_the_cookie() {
        let app = TestApp::new();

        let response = app.send(request(Method::DELETE, "/api/auth/session").empty()).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        assert!(response.set_cookie().is_some());
    }

    #[tokio::test]
    async fn another_site_cannot_sign_a_visitor_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let response = app
            .send(
                request(Method::DELETE, "/api/auth/session")
                    .header("cookie", &anna.cookie)
                    .header("origin", "https://evil.example")
                    .header("host", "localhost")
                    .empty(),
            )
            .await;

        assert_error(&response, StatusCode::FORBIDDEN, "origin_not_allowed");
        assert_eq!(me(&app, &anna.cookie).await, StatusCode::OK);
    }
}
