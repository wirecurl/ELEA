use axum::extract::State;
use elea_protocol::{ErrorBody, LibraryMember};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "list_user_names",
    path = "/api/users",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Every enabled user by name, such as for inviting them into the shared library; ordered by name", body = [LibraryMember]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, _auth: Auth) -> Result<axum::Json<Vec<LibraryMember>>, Error> {
    let users = state.store().read(|conn| Ok::<_, Error>(db::users::names(conn)?)).await?;
    Ok(axum::Json(users))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::json;

    use crate::testing::{TestApp, request};

    #[tokio::test]
    async fn lists_enabled_users_by_name_to_every_user() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", true).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        app.sql("UPDATE users SET name = 'Zoe' WHERE username = 'anna'", []).await;
        app.sql("UPDATE users SET disabled_at = unixepoch() WHERE username = 'cleo'", []).await;

        let response = app.send(request(Method::GET, "/api/users").session(&ben).empty()).await;

        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.json(), json!([{ "id": ben.id, "name": "ben" }, { "id": anna.id, "name": "Zoe" }]));
        assert!(!response.json().to_string().contains(&cleo.id));
    }

    #[tokio::test]
    async fn refuses_anonymous_requests() {
        let app = TestApp::new();
        app.sign_up("anna", false).await;

        let response = app.send(request(Method::GET, "/api/users").empty()).await;

        assert_eq!((response.status, response.error()), (StatusCode::UNAUTHORIZED, "unauthenticated".to_owned()));
    }
}
