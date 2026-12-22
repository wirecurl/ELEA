use axum::extract::State;
use elea_protocol::{ContributionRules, ErrorBody};

use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::Json;
use crate::state::AppState;

const MAX_RULES: usize = 16;

#[utoipa::path(
    get,
    operation_id = "show_contribution_rules",
    path = "/api/me/contribution-rules",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's contribution rules; leaving the shared library removes them", body = ContributionRules),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn show(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<ContributionRules>, Error> {
    let rules = state.store().read(move |conn| Ok::<_, Error>(db::rules::list(conn, auth.user)?)).await?;
    Ok(axum::Json(ContributionRules { rules }))
}

#[utoipa::path(
    put,
    operation_id = "replace_contribution_rules",
    path = "/api/me/contribution-rules",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = ContributionRules,
    responses(
        (status = OK, description = "The rules now in force; they apply to assets that arrive from now on", body = ContributionRules),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_contribution_rules`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`not_a_member` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`shared_library_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn replace(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<ContributionRules>,
) -> Result<axum::Json<ContributionRules>, Error> {
    if body.rules.len() > MAX_RULES {
        return Err(Error::bad_request("invalid_contribution_rules", "at most 16 contribution rules"));
    }
    if body.rules.iter().filter_map(|rule| rule.start_date).any(|date| date.year() < 1) {
        return Err(Error::bad_request("invalid_contribution_rules", "start dates lie in the years 1 to 9999"));
    }
    let now = db::now();
    let rules = state
        .store()
        .write(move |tx| {
            db::libraries::shared_of_member(tx, auth.user)?;
            db::rules::replace(tx, auth.user, &body.rules, now)?;
            Ok::<_, Error>(db::rules::list(tx, auth.user)?)
        })
        .await?;
    Ok(axum::Json(ContributionRules { rules }))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};

    use crate::api::libraries::tests::create_shared;
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn rules(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/me/contribution-rules").session(session).empty()).await
    }

    async fn put(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PUT, "/api/me/contribution-rules").session(session).json(body)).await
    }

    #[tokio::test]
    async fn a_member_replaces_their_rules_and_reads_them_back_in_order() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        create_shared(&app, &anna, "Family").await;
        assert_eq!(rules(&app, &anna).await.json(), json!({ "rules": [] }));
        let set = json!({ "rules": [
            { "startDate": "2024-02-29", "cameraOnly": false },
            { "startDate": null, "cameraOnly": true },
            { "startDate": "0001-01-01", "cameraOnly": false },
        ] });

        let first = put(&app, &anna, &set).await;
        let second = put(&app, &anna, &json!({ "rules": [{ "cameraOnly": true }] })).await;

        assert_eq!((first.status, first.json()), (StatusCode::OK, set));
        let only = json!({ "rules": [{ "startDate": null, "cameraOnly": true }] });
        assert_eq!((second.status, second.json()), (StatusCode::OK, only.clone()));
        assert_eq!(rules(&app, &anna).await.json(), only);
        assert_eq!(rules(&app, &ben).await.json(), json!({ "rules": [] }), "rules are per user");
        assert_eq!(put(&app, &anna, &json!({ "rules": [] })).await.json(), json!({ "rules": [] }));
    }

    #[tokio::test]
    async fn only_members_set_rules() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let body = json!({ "rules": [{ "cameraOnly": false }] });

        let without_library = put(&app, &anna, &body).await;
        create_shared(&app, &anna, "Family").await;
        let not_member = put(&app, &ben, &body).await;

        assert_eq!(
            (without_library.status, without_library.error()),
            (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned())
        );
        assert_eq!((not_member.status, not_member.error()), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
        assert_eq!(rules(&app, &ben).await.json(), json!({ "rules": [] }));
    }

    #[tokio::test]
    async fn rejects_malformed_and_too_many_rules_and_keeps_the_old_ones() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        create_shared(&app, &anna, "Family").await;
        let kept = json!({ "rules": [{ "startDate": "2020-01-01", "cameraOnly": false }] });
        put(&app, &anna, &kept).await;
        let rule = json!({ "cameraOnly": false });
        let cases = [
            (json!({ "rules": vec![rule.clone(); 17] }), "invalid_contribution_rules"),
            (json!({ "rules": [{ "startDate": "0000-12-31", "cameraOnly": false }] }), "invalid_contribution_rules"),
            (json!({ "rules": [{ "startDate": "2023-02-29", "cameraOnly": false }] }), "invalid_request"),
            (json!({ "rules": [{ "startDate": "2024-01-01T00:00:00Z", "cameraOnly": false }] }), "invalid_request"),
            (json!({ "rules": [{ "startDate": "2024-01-01" }] }), "invalid_request"),
            (json!({ "rules": [{ "cameraOnly": false, "person": "x" }] }), "invalid_request"),
            (json!({ "rules": null }), "invalid_request"),
        ];

        for (body, code) in cases {
            let response = put(&app, &anna, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
        }
        assert_eq!(rules(&app, &anna).await.json(), kept);
        assert_eq!(put(&app, &anna, &json!({ "rules": vec![rule; 16] })).await.status, StatusCode::OK);
    }
}
