mod backup;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use elea_protocol::{ErrorBody, InvitationAccept, InvitationInfo, Me};
use rusqlite::Connection;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::user_agent;
use crate::auth::token::{Token, TokenHash};
use crate::auth::{self, session_cookie_header};
use crate::db::invitations::State as Invitation;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;
use crate::{db, validate};

pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(show)).routes(routes!(accept)).routes(routes!(backup::show, backup::restore))
}

#[utoipa::path(
    get,
    path = "/api/invitations/{token}",
    operation_id = "show_invitation",
    tag = "invitations",
    params(("token" = String, Path, description = "The token from the invitation link")),
    responses(
        (status = OK, description = "The invitation is open", body = InvitationInfo),
        (status = NOT_FOUND, description = "`invitation_not_found`", body = ErrorBody),
        (status = GONE, description = "`invitation_expired` or `invitation_used`", body = ErrorBody),
    )
)]
async fn show(State(state): State<AppState>, Path(token): Path<String>) -> Result<axum::Json<InvitationInfo>, Error> {
    let hash = parse(&token)?.hash();
    let now = db::now();
    let (found, first) = state
        .store()
        .read(move |conn| Ok::<_, Error>((db::invitations::find(conn, hash, now)?, !db::users::any(conn)?)))
        .await?;
    let (_, admin) = open(found)?;
    Ok(axum::Json(InvitationInfo { admin, first }))
}

#[utoipa::path(
    post,
    path = "/api/invitations/{token}/accept",
    operation_id = "accept_invitation",
    tag = "invitations",
    params(("token" = String, Path, description = "The token from the invitation link")),
    request_body = InvitationAccept,
    responses(
        (status = CREATED, description = "The account exists and is signed in with a session cookie", body = Me),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_username`, `invalid_name` or `invalid_password`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`invitation_not_found`", body = ErrorBody),
        (status = CONFLICT, description = "`username_taken`", body = ErrorBody),
        (status = GONE, description = "`invitation_expired` or `invitation_used`", body = ErrorBody),
    )
)]
async fn accept(
    State(state): State<AppState>,
    Path(token): Path<String>,
    headers: HeaderMap,
    Json(body): Json<InvitationAccept>,
) -> Result<(StatusCode, [(header::HeaderName, HeaderValue); 1], axum::Json<Me>), Error> {
    if auth::is_cross_site(&headers, state.config().public_url.as_ref()) {
        return Err(Error::origin_not_allowed());
    }
    let hash = parse(&token)?.hash();
    let now = db::now();
    open(state.store().read(move |conn| Ok::<_, Error>(db::invitations::find(conn, hash, now)?)).await?)?;
    let username = validate::username(&body.username)?;
    let name = validate::display_name(&body.name, "invalid_name")?;
    validate::password(&body.password)?;

    let password_hash = state.passwords().hash(body.password).await?;
    let session = Token::generate().map_err(Error::internal)?;
    let session_hash = session.hash();
    let user_agent = user_agent(&headers);
    let now = db::now();
    let me = state
        .store()
        .write(move |tx| {
            let id = create_account(tx, hash, &username, &name, Some(&password_hash), now)?;
            db::sessions::create(tx, session_hash, id, user_agent.as_deref(), now)?;
            db::users::me(tx, id)?.ok_or_else(|| Error::internal("the new account has no personal library"))
        })
        .await?;
    let cookie = session_cookie_header(&session, state.config().public_url.as_ref());
    Ok((StatusCode::CREATED, [(header::SET_COOKIE, cookie)], axum::Json(me)))
}

pub(super) fn parse(token: &str) -> Result<Token, Error> {
    Token::parse(token).ok_or_else(|| Error::not_found("invitation_not_found"))
}

/// Creates the account an open invitation grants and uses the invitation up.
pub(super) fn create_account(
    conn: &Connection,
    invitation: TokenHash,
    username: &str,
    name: &str,
    password_hash: Option<&str>,
    now: i64,
) -> Result<Uuid, Error> {
    let (id, is_admin) = open(db::invitations::find(conn, invitation, now)?)?;
    let user = db::users::create(conn, &db::users::NewUser { username, name, password_hash, is_admin }, now)?;
    db::invitations::consume(conn, id, user, now)?;
    Ok(user)
}

/// The id and admin flag of an open invitation, or the error for any other state.
pub(super) fn open(found: Option<Invitation>) -> Result<(Uuid, bool), Error> {
    match found {
        Some(Invitation::Open { id, is_admin }) => Ok((id, is_admin)),
        Some(Invitation::Expired) => Err(Error::gone("invitation_expired", "the invitation has expired")),
        Some(Invitation::Used) => Err(Error::gone("invitation_used", "the invitation has been used")),
        None => Err(Error::not_found("invitation_not_found")),
    }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::auth::token::Token;
    use crate::testing::{PASSWORD, TestApp, TestResponse, request};

    async fn show(app: &TestApp, token: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/invitations/{token}")).empty()).await
    }

    async fn accept(app: &TestApp, token: &str, body: &Value) -> TestResponse {
        app.send(request(Method::POST, &format!("/api/invitations/{token}/accept")).json(body)).await
    }

    fn body(username: &str) -> Value {
        json!({ "username": username, "name": " Anna Müller ", "password": PASSWORD })
    }

    #[tokio::test]
    async fn shows_what_an_open_invitation_grants() {
        let app = TestApp::new();

        let admin = show(&app, &app.invite(true).await).await;
        assert_eq!((admin.status, admin.json()), (StatusCode::OK, json!({ "admin": true, "first": true })));

        let member = show(&app, &app.invite(false).await).await;
        assert_eq!(member.json(), json!({ "admin": false, "first": true }));
    }

    #[tokio::test]
    async fn unknown_and_malformed_tokens_are_not_found() {
        let app = TestApp::new();
        let unknown = Token::generate().expect("token");

        for token in [unknown.as_str(), "garbage"] {
            let response = show(&app, token).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "invitation_not_found".to_owned()));
            let response = accept(&app, token, &body("anna")).await;
            assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "invitation_not_found".to_owned()));
        }
    }

    #[tokio::test]
    async fn expired_invitations_are_gone() {
        let app = TestApp::new();
        let token = app.invite(false).await;
        app.sql("UPDATE invitations SET expires_at = unixepoch() - 1", []).await;

        let response = show(&app, &token).await;
        assert_eq!((response.status, response.error()), (StatusCode::GONE, "invitation_expired".to_owned()));
        let response = accept(&app, &token, &body("anna")).await;
        assert_eq!((response.status, response.error()), (StatusCode::GONE, "invitation_expired".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM users", []).await, 0);
    }

    #[tokio::test]
    async fn accepting_creates_the_account_with_its_library_and_signs_in() {
        let app = TestApp::new();
        let token = app.invite(true).await;

        let response = accept(&app, &token, &body("Anna")).await;

        assert_eq!(response.status, StatusCode::CREATED);
        let me = response.json();
        assert_eq!(me["username"], "anna");
        assert_eq!(me["name"], "Anna Müller");
        assert_eq!(me["isAdmin"], true);
        let cookie = response.set_cookie().expect("a session cookie");
        assert!(cookie.contains("; HttpOnly; SameSite=Lax"), "{cookie}");

        let shown = app
            .send(request(Method::GET, "/api/me").header("cookie", response.session_cookie().expect("cookie")).empty())
            .await;
        assert_eq!((shown.status, shown.json()), (StatusCode::OK, me.clone()));

        let id = me["id"].as_str().expect("id").to_owned();
        let library = me["personalLibraryId"].as_str().expect("library").to_owned();
        assert_eq!(
            app.query_i64(
                "SELECT count(*) FROM libraries l JOIN library_members m ON m.library_id = l.id \
                 WHERE l.id = ?1 AND l.kind = 'personal' AND l.owner_id = ?2 AND m.user_id = ?2",
                [library, id.clone()],
            )
            .await,
            1
        );
        assert_eq!(
            app.query_i64("SELECT count(*) FROM invitations WHERE used_by = ?1 AND used_at IS NOT NULL", [id]).await,
            1
        );
        let server = app.send(request(Method::GET, "/api/server").empty()).await;
        assert_eq!(server.json()["needsSetup"], false);
    }

    #[tokio::test]
    async fn every_new_row_takes_the_next_sequence_number() {
        let app = TestApp::new();

        app.sign_up("anna", false).await;
        app.sign_up("ben", false).await;

        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, 6);
        assert_eq!(
            app.query_i64(
                "SELECT count(DISTINCT seq) FROM (SELECT seq FROM users UNION ALL SELECT seq FROM libraries \
                 UNION ALL SELECT seq FROM library_members)",
                [],
            )
            .await,
            6
        );
    }

    #[tokio::test]
    async fn the_admin_flag_comes_from_the_invitation() {
        let app = TestApp::new();

        let response = accept(&app, &app.invite(false).await, &body("anna")).await;

        assert_eq!(response.json()["isAdmin"], false);
    }

    #[tokio::test]
    async fn an_invitation_works_once() {
        let app = TestApp::new();
        let token = app.invite(false).await;
        assert_eq!(accept(&app, &token, &body("anna")).await.status, StatusCode::CREATED);

        let response = accept(&app, &token, &body("ben")).await;
        assert_eq!((response.status, response.error()), (StatusCode::GONE, "invitation_used".to_owned()));
        let response = show(&app, &token).await;
        assert_eq!((response.status, response.error()), (StatusCode::GONE, "invitation_used".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM users", []).await, 1);
    }

    #[tokio::test]
    async fn a_taken_username_keeps_the_invitation_open() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;
        let token = app.invite(false).await;

        let response = accept(&app, &token, &body("ANNA")).await;
        assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "username_taken".to_owned()));

        assert_eq!(accept(&app, &token, &body("anna2")).await.status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn rejects_invalid_fields_without_using_the_invitation() {
        let app = TestApp::new();
        let token = app.invite(false).await;

        for (body, code) in [
            (json!({ "username": "an na", "name": "Anna", "password": PASSWORD }), "invalid_username"),
            (json!({ "username": "anna", "name": "  ", "password": PASSWORD }), "invalid_name"),
            (json!({ "username": "anna", "name": "Anna", "password": "short" }), "invalid_password"),
            (json!({ "username": "anna", "name": "Anna" }), "invalid_request"),
            (json!({ "username": "anna", "name": "Anna", "password": PASSWORD, "isAdmin": true }), "invalid_request"),
            (json!({ "username": 1, "name": "Anna", "password": PASSWORD }), "invalid_request"),
        ] {
            let response = accept(&app, &token, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
        }
        assert_eq!(show(&app, &token).await.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn rejects_bodies_that_are_not_json_or_too_large() {
        let app = TestApp::new();
        let uri = format!("/api/invitations/{}/accept", app.invite(false).await);

        let response = app.send(request(Method::POST, &uri).body("text/plain", body("anna").to_string())).await;
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_media_type".to_owned())
        );

        let response = app.send(request(Method::POST, &uri).body("application/json", "{")).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));

        let large = json!({ "username": "anna", "name": "Anna", "password": "x".repeat(70 * 1024) });
        let response = app.send(request(Method::POST, &uri).json(&large)).await;
        assert_eq!(
            (response.status, response.error()),
            (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned())
        );
    }

    #[tokio::test]
    async fn refuses_an_accept_started_by_another_site() {
        let app = TestApp::new();
        let token = app.invite(false).await;

        let response = app
            .send(
                request(Method::POST, &format!("/api/invitations/{token}/accept"))
                    .header("origin", "https://evil.example")
                    .header("host", "localhost")
                    .json(&body("anna")),
            )
            .await;

        assert_eq!((response.status, response.error()), (StatusCode::FORBIDDEN, "origin_not_allowed".to_owned()));
        assert_eq!(show(&app, &token).await.status, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_cookie_is_secure_behind_https() {
        let app = TestApp::with(|config| {
            config.public_url = Some(crate::config::PublicUrl::parse("https://photos.example.org").expect("URL"));
        });

        let response = accept(&app, &app.invite(false).await, &body("anna")).await;

        assert!(response.set_cookie().expect("cookie").ends_with("; Secure"));
    }
}
