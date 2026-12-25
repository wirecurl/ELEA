use axum::extract::State;
use elea_protocol::{ErrorBody, NavigationSettings};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "show_navigation_settings",
    path = "/api/me/navigation",
    tag = "account",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "What the user hid from the navigation", body = NavigationSettings),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn show(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<NavigationSettings>, Error> {
    let settings = state.store().read(move |conn| Ok::<_, Error>(db::navigation::settings(conn, auth.user)?)).await?;
    Ok(axum::Json(settings))
}

#[utoipa::path(
    put,
    operation_id = "replace_navigation_settings",
    path = "/api/me/navigation",
    tag = "account",
    security(("session" = []), ("device" = [])),
    request_body = NavigationSettings,
    responses(
        (status = OK, description = "The settings now in force", body = NavigationSettings),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
pub(super) async fn replace(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<NavigationSettings>,
) -> Result<axum::Json<NavigationSettings>, Error> {
    let settings = state
        .store()
        .write(move |tx| {
            db::navigation::set_settings(tx, auth.user, &body)?;
            Ok::<_, Error>(db::navigation::settings(tx, auth.user)?)
        })
        .await?;
    Ok(axum::Json(settings))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn settings(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/me/navigation").session(session).empty()).await.json()
    }

    async fn set(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PUT, "/api/me/navigation").session(session).json(body)).await
    }

    #[tokio::test]
    async fn hides_what_the_user_names_for_them_alone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        assert_eq!(settings(&app, &anna).await, json!({ "hidden": [] }));

        let hidden = set(&app, &anna, &json!({ "hidden": ["trash", "guestPhotos", "albums", "trash"] })).await;

        let expected = json!({ "hidden": ["albums", "guestPhotos", "trash"] });
        assert_eq!((hidden.status, hidden.json()), (StatusCode::OK, expected.clone()));
        assert_eq!(settings(&app, &anna).await, expected);
        assert_eq!(settings(&app, &ben).await, json!({ "hidden": [] }));

        assert_eq!(set(&app, &anna, &json!({ "hidden": ["places"] })).await.status, StatusCode::OK);
        assert_eq!(settings(&app, &anna).await, json!({ "hidden": ["places"] }), "the rest is shown again");
    }

    #[tokio::test]
    async fn keeps_every_entry() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let all = json!({ "hidden": [
            "albums", "collections", "people", "places", "favourites", "archive", "duplicates", "guestPhotos",
            "trash"
        ] });

        assert_eq!(set(&app, &anna, &all).await.json(), all);
    }

    #[tokio::test]
    async fn refuses_unknown_entries_and_strangers() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        assert_eq!(set(&app, &anna, &json!({ "hidden": ["archive"] })).await.status, StatusCode::OK);

        for body in [
            json!({}),
            json!({ "hidden": "trash" }),
            json!({ "hidden": ["trash", "photos"] }),
            json!({ "hidden": [], "shown": [] }),
            json!(null),
        ] {
            let response = set(&app, &anna, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        assert_eq!(settings(&app, &anna).await, json!({ "hidden": ["archive"] }));
        let stranger = app.send(request(Method::GET, "/api/me/navigation").empty()).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
        let stranger = app.send(request(Method::PUT, "/api/me/navigation").json(&json!({ "hidden": [] }))).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
    }
}
