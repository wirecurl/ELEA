use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, Invitation, InvitationCreate, InvitationCreated};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::accounts::{self, DEFAULT_INVITATION_HOURS};
use crate::auth::Admin;
use crate::db;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::state::AppState;

const LONGEST_HOURS: u32 = 30 * 24;

#[utoipa::path(
    post,
    path = "/api/admin/invitations",
    operation_id = "create_invitation",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    request_body = InvitationCreate,
    responses(
        (status = CREATED, description = "The invitation and its link, shown only here", body = InvitationCreated),
        (status = BAD_REQUEST, description = "`invalid_request` or `invalid_expiry`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = CONFLICT, description = "`public_url_missing`: the server has no `ELEA_PUBLIC_URL` to build the link", body = ErrorBody),
    )
)]
pub(in crate::api) async fn create(
    State(state): State<AppState>,
    Admin(admin): Admin,
    Json(body): Json<InvitationCreate>,
) -> Result<(StatusCode, axum::Json<InvitationCreated>), Error> {
    let hours = body.expires_in_hours.unwrap_or(DEFAULT_INVITATION_HOURS);
    if !(1..=LONGEST_HOURS).contains(&hours) {
        return Err(Error::bad_request("invalid_expiry", "an invitation expires after 1 to 720 hours"));
    }
    let public_url = state.config().public_url.as_ref().ok_or_else(|| {
        Error::conflict("public_url_missing", "ELEA_PUBLIC_URL must be set to create invitation links")
    })?;
    let invitation = accounts::issue_invitation(state.store(), body.admin, Some(admin.user), hours).await?;
    let expires_at = OffsetDateTime::from_unix_timestamp(invitation.expires_at).map_err(Error::internal)?;
    let created =
        InvitationCreated { id: invitation.id, url: public_url.invitation_url(&invitation.token), expires_at };
    Ok((StatusCode::CREATED, axum::Json(created)))
}

#[utoipa::path(
    get,
    path = "/api/admin/invitations",
    operation_id = "list_invitations",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Invitations that are neither used nor expired, oldest first", body = [Invitation]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden`", body = ErrorBody),
    )
)]
pub(in crate::api) async fn list(
    State(state): State<AppState>,
    _: Admin,
) -> Result<axum::Json<Vec<Invitation>>, Error> {
    let now = db::now();
    let invitations = state.store().read(move |conn| Ok::<_, Error>(db::invitations::list_open(conn, now)?)).await?;
    Ok(axum::Json(invitations))
}

#[utoipa::path(
    delete,
    path = "/api/admin/invitations/{id}",
    operation_id = "withdraw_invitation",
    tag = "admin",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "The invitation to withdraw")),
    responses(
        (status = NO_CONTENT, description = "The link no longer works"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`forbidden` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`invitation_not_found`: unknown or already used", body = ErrorBody),
    )
)]
pub(in crate::api) async fn delete(
    State(state): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    let deleted = state.store().write(move |tx| Ok::<_, Error>(db::invitations::delete_unused(tx, id)?)).await?;
    if deleted { Ok(StatusCode::NO_CONTENT) } else { Err(Error::not_found("invitation_not_found")) }
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use time::OffsetDateTime;
    use time::format_description::well_known::Rfc3339;

    use crate::config::PublicUrl;
    use crate::testing::{Session, TestApp, TestResponse, request};

    fn app() -> TestApp {
        TestApp::with(|config| config.public_url = Some(PublicUrl::parse("https://photos.example.org").expect("URL")))
    }

    async fn create(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::POST, "/api/admin/invitations").session(session).json(body)).await
    }

    async fn list(app: &TestApp, session: &Session) -> TestResponse {
        app.send(request(Method::GET, "/api/admin/invitations").session(session).empty()).await
    }

    fn hours_from_now(time: &Value) -> i64 {
        let time = OffsetDateTime::parse(time.as_str().expect("a time"), &Rfc3339).expect("RFC 3339");
        (time - OffsetDateTime::now_utc()).whole_minutes().div_euclid(60) + 1
    }

    fn assert_error(response: &TestResponse, status: StatusCode, code: &str) {
        assert_eq!((response.status, response.error()), (status, code.to_owned()));
    }

    #[tokio::test]
    async fn an_admin_creates_an_invitation_link() {
        let app = app();
        let admin = app.sign_up("admin", true).await;

        let response = create(&app, &admin, &json!({ "admin": false })).await;

        assert_eq!(response.status, StatusCode::CREATED);
        let created = response.json();
        let url = created["url"].as_str().expect("url");
        let token = url.strip_prefix("https://photos.example.org/invite/").expect("the link's prefix");
        assert_eq!(hours_from_now(&created["expiresAt"]), 168);
        let shown = app.send(request(Method::GET, &format!("/api/invitations/{token}")).empty()).await;
        assert_eq!(shown.json(), json!({ "admin": false, "first": false }));

        let listed = list(&app, &admin).await.json();
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        assert_eq!(listed[0]["id"], created["id"]);
        assert_eq!(listed[0]["admin"], false);
        assert_eq!(listed[0]["createdBy"].as_str(), Some(admin.id.as_str()));
        assert_eq!(listed[0]["expiresAt"], created["expiresAt"]);
        assert!(listed[0].get("url").is_none() && listed[0].get("token").is_none());
    }

    #[tokio::test]
    async fn the_lifetime_is_chosen_within_thirty_days() {
        let app = app();
        let admin = app.sign_up("admin", true).await;

        let short = create(&app, &admin, &json!({ "admin": true, "expiresInHours": 1 })).await;
        assert_eq!(hours_from_now(&short.json()["expiresAt"]), 1);
        let long = create(&app, &admin, &json!({ "admin": true, "expiresInHours": 720 })).await;
        assert_eq!(hours_from_now(&long.json()["expiresAt"]), 720);

        for hours in [json!(0), json!(721), json!(-1), json!("24")] {
            let response = create(&app, &admin, &json!({ "admin": true, "expiresInHours": hours })).await;
            assert_eq!(response.status, StatusCode::BAD_REQUEST, "{hours}");
        }
        assert_error(
            &create(&app, &admin, &json!({ "admin": true, "expiresInHours": 0 })).await,
            StatusCode::BAD_REQUEST,
            "invalid_expiry",
        );
        assert_error(&create(&app, &admin, &json!({})).await, StatusCode::BAD_REQUEST, "invalid_request");
    }

    #[tokio::test]
    async fn the_list_leaves_out_used_and_expired_invitations() {
        let app = app();
        let admin = app.sign_up("admin", true).await;
        let expired = create(&app, &admin, &json!({ "admin": false })).await.json();
        app.sql(
            "UPDATE invitations SET expires_at = unixepoch() - 1 WHERE id = ?1",
            [expired["id"].as_str().expect("id").to_owned()],
        )
        .await;
        let open = create(&app, &admin, &json!({ "admin": false })).await.json();

        let listed = list(&app, &admin).await.json();

        assert_eq!(
            listed.as_array().map(|list| list.iter().map(|item| item["id"].clone()).collect()),
            Some(vec![open["id"].clone()])
        );
    }

    #[tokio::test]
    async fn withdrawing_an_invitation_disables_its_link() {
        let app = app();
        let admin = app.sign_up("admin", true).await;
        let created = create(&app, &admin, &json!({ "admin": false })).await.json();
        let token = created["url"].as_str().expect("url").rsplit('/').next().expect("token").to_owned();
        let uri = format!("/api/admin/invitations/{}", created["id"].as_str().expect("id"));

        let response = app.send(request(Method::DELETE, &uri).session(&admin).empty()).await;

        assert_eq!(response.status, StatusCode::NO_CONTENT);
        let shown = app.send(request(Method::GET, &format!("/api/invitations/{token}")).empty()).await;
        assert_error(&shown, StatusCode::NOT_FOUND, "invitation_not_found");
        let again = app.send(request(Method::DELETE, &uri).session(&admin).empty()).await;
        assert_error(&again, StatusCode::NOT_FOUND, "invitation_not_found");
    }

    #[tokio::test]
    async fn a_used_invitation_cannot_be_withdrawn() {
        let app = app();
        let admin = app.sign_up("admin", true).await;
        let id = app.query_text("SELECT id FROM invitations").await;

        let response =
            app.send(request(Method::DELETE, &format!("/api/admin/invitations/{id}")).session(&admin).empty()).await;

        assert_error(&response, StatusCode::NOT_FOUND, "invitation_not_found");
    }

    #[tokio::test]
    async fn needs_a_public_url() {
        let app = TestApp::new();
        let admin = app.sign_up("admin", true).await;

        let response = create(&app, &admin, &json!({ "admin": false })).await;

        assert_error(&response, StatusCode::CONFLICT, "public_url_missing");
        assert_eq!(app.query_i64("SELECT count(*) FROM invitations WHERE used_at IS NULL", []).await, 0);
    }

    #[tokio::test]
    async fn only_admins_manage_invitations() {
        let app = app();
        app.sign_up("admin", true).await;
        let anna = app.sign_up("anna", false).await;
        let id = uuid::Uuid::now_v7();

        assert_error(&create(&app, &anna, &json!({ "admin": true })).await, StatusCode::FORBIDDEN, "forbidden");
        assert_error(&list(&app, &anna).await, StatusCode::FORBIDDEN, "forbidden");
        let delete =
            app.send(request(Method::DELETE, &format!("/api/admin/invitations/{id}")).session(&anna).empty()).await;
        assert_error(&delete, StatusCode::FORBIDDEN, "forbidden");
        let anonymous = app.send(request(Method::GET, "/api/admin/invitations").empty()).await;
        assert_error(&anonymous, StatusCode::UNAUTHORIZED, "unauthenticated");
    }
}
