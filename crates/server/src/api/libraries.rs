use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Library, SharedLibraryName};

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;
use crate::{db, validate};

#[utoipa::path(
    get,
    operation_id = "list_libraries",
    path = "/api/libraries",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's personal library, then the shared library if they are a member", body = [Library]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Library>>, Error> {
    let libraries = state.store().read(move |conn| Ok::<_, Error>(db::libraries::list(conn, auth.user)?)).await?;
    Ok(axum::Json(libraries))
}

#[utoipa::path(
    post,
    operation_id = "create_shared_library",
    path = "/api/libraries/shared",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = SharedLibraryName,
    responses(
        (status = CREATED, description = "The shared library, with the user as its first member", body = Library),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_library_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`shared_library_exists`: members can invite the user instead", body = ErrorBody),
    )
)]
pub(super) async fn create_shared(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<SharedLibraryName>,
) -> Result<(StatusCode, axum::Json<Library>), Error> {
    let name = validate::display_name(&body.name, "invalid_library_name")?;
    let now = db::now();
    let library = state
        .change(move |tx| {
            let id = db::libraries::create_shared(tx, auth.user, &name, now)?;
            db::libraries::get(tx, auth.user, id)
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(library)))
}

#[utoipa::path(
    patch,
    operation_id = "rename_shared_library",
    path = "/api/libraries/shared",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = SharedLibraryName,
    responses(
        (status = OK, description = "The renamed shared library", body = Library),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_library_name`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`not_a_member` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`shared_library_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn rename_shared(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<SharedLibraryName>,
) -> Result<axum::Json<Library>, Error> {
    let name = validate::display_name(&body.name, "invalid_library_name")?;
    let library = state
        .change(move |tx| {
            let id = db::libraries::shared_of_member(tx, auth.user)?;
            db::libraries::rename(tx, id, &name)?;
            db::libraries::get(tx, auth.user, id)
        })
        .await?;
    Ok(axum::Json(library))
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{Session, TestApp, TestResponse, request};

    pub async fn libraries(app: &TestApp, session: &Session) -> Value {
        let response = app.send(request(Method::GET, "/api/libraries").session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK);
        response.json()
    }

    pub async fn create_shared(app: &TestApp, session: &Session, name: &str) -> TestResponse {
        app.send(request(Method::POST, "/api/libraries/shared").session(session).json(&json!({ "name": name }))).await
    }

    async fn rename(app: &TestApp, session: &Session, name: &str) -> TestResponse {
        app.send(request(Method::PATCH, "/api/libraries/shared").session(session).json(&json!({ "name": name }))).await
    }

    #[tokio::test]
    async fn a_user_sees_their_personal_library_with_themselves_as_member() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let libraries = libraries(&app, &anna).await;

        let personal = app.query_text("SELECT id FROM libraries WHERE kind = 'personal'").await;
        assert_eq!(
            libraries,
            json!([{ "id": personal, "kind": "personal", "name": null, "members": [{ "id": anna.id, "name": "anna" }] }])
        );
    }

    #[tokio::test]
    async fn any_user_creates_the_one_shared_library_as_its_first_member() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;

        let created = create_shared(&app, &anna, "  Family  ").await;
        let second = create_shared(&app, &ben, "Other").await;

        assert_eq!(created.status, StatusCode::CREATED);
        let shared = created.json();
        assert_eq!((&shared["kind"], &shared["name"]), (&json!("shared"), &json!("Family")));
        assert_eq!(shared["members"], json!([{ "id": anna.id, "name": "anna" }]));
        assert_eq!(libraries(&app, &anna).await[1], shared);
        assert_eq!((second.status, second.error()), (StatusCode::CONFLICT, "shared_library_exists".to_owned()));
        assert_eq!(libraries(&app, &ben).await.as_array().map(Vec::len), Some(1), "Ben is not a member");
        assert_eq!(*app.state().changes().borrow(), app.query_i64("SELECT value FROM sequence", []).await);
    }

    #[tokio::test]
    async fn a_member_renames_the_shared_library_and_others_cannot() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;

        let missing = rename(&app, &anna, "Family").await;
        assert_eq!((missing.status, missing.error()), (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned()));
        create_shared(&app, &anna, "Family").await;
        let seq = app.query_i64("SELECT seq FROM libraries WHERE kind = 'shared'", []).await;

        let renamed = rename(&app, &anna, "Home").await;
        let by_other = rename(&app, &ben, "Mine").await;
        let invalid = rename(&app, &anna, " ").await;

        assert_eq!((renamed.status, &renamed.json()["name"]), (StatusCode::OK, &json!("Home")));
        assert!(app.query_i64("SELECT seq FROM libraries WHERE kind = 'shared'", []).await > seq);
        assert_eq!((by_other.status, by_other.error()), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
        assert_eq!((invalid.status, invalid.error()), (StatusCode::BAD_REQUEST, "invalid_library_name".to_owned()));
        assert_eq!(app.query_text("SELECT name FROM libraries WHERE kind = 'shared'").await, "Home");
    }

    #[tokio::test]
    async fn library_requests_need_a_session_and_valid_bodies() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        let anonymous = app.send(request(Method::GET, "/api/libraries").empty()).await;
        let unknown_field = app
            .send(request(Method::POST, "/api/libraries/shared").session(&anna).json(&json!({ "name": "A", "x": 1 })))
            .await;

        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            (unknown_field.status, unknown_field.error()),
            (StatusCode::BAD_REQUEST, "invalid_request".to_owned())
        );
    }
}
