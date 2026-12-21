use axum::Json;
use axum::extract::State;
use elea_protocol::{ErrorBody, Me};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(
    get,
    path = "/api/me",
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

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};

    use crate::auth::SESSION_COOKIE;
    use crate::auth::token::Token;
    use crate::testing::{TestApp, TestResponse, request};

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

    #[tokio::test]
    async fn a_disabled_user_is_signed_out() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        app.sql("UPDATE users SET disabled_at = unixepoch()", []).await;

        assert_unauthenticated(&me(&app, Some(&anna.cookie)).await);
    }
}
