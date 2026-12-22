use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{
    ErrorBody, Library, SharedLibraryInvitation, SharedLibraryInvitationCreate, SharedLibraryLeave, SharedLibraryName,
};
use uuid::Uuid;

use crate::auth::Auth;
use crate::error::Error;
use crate::extract::{Json, Path};
use crate::jobs::{self, Derive, Job, Priority};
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

#[utoipa::path(
    post,
    operation_id = "invite_to_shared_library",
    path = "/api/libraries/shared/invitations",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = SharedLibraryInvitationCreate,
    responses(
        (status = CREATED, description = "The invitation; the user joins once they accept it", body = SharedLibraryInvitation),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`not_a_member` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`shared_library_not_found`, or `user_not_found` for unknown and disabled users", body = ErrorBody),
        (status = CONFLICT, description = "`already_member` or `already_invited`", body = ErrorBody),
    )
)]
pub(super) async fn invite(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<SharedLibraryInvitationCreate>,
) -> Result<(StatusCode, axum::Json<SharedLibraryInvitation>), Error> {
    let now = db::now();
    let invitation = state
        .change(move |tx| {
            let library = db::libraries::shared_of_member(tx, auth.user)?;
            let id = db::libraries::invite(tx, library, body.user_id, auth.user, now)?;
            db::libraries::invitation_of(tx, id)?.ok_or_else(|| Error::internal("the invitation vanished"))
        })
        .await?;
    Ok((StatusCode::CREATED, axum::Json(invitation)))
}

#[utoipa::path(
    get,
    operation_id = "list_shared_library_invitations",
    path = "/api/libraries/shared/invitations",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Pending invitations the user received and, for members, those they and others sent; oldest first", body = [SharedLibraryInvitation]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn invitations(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<axum::Json<Vec<SharedLibraryInvitation>>, Error> {
    let invitations =
        state.store().read(move |conn| Ok::<_, Error>(db::libraries::invitations(conn, auth.user)?)).await?;
    Ok(axum::Json(invitations))
}

#[utoipa::path(
    post,
    operation_id = "accept_shared_library_invitation",
    path = "/api/libraries/shared/invitations/{id}/accept",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An invitation the user received")),
    responses(
        (status = OK, description = "The user is a member; the shared library as they now see it", body = Library),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`library_invitation_not_found`: unknown, answered or not addressed to the user", body = ErrorBody),
    )
)]
pub(super) async fn accept(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<axum::Json<Library>, Error> {
    let now = db::now();
    let library = state
        .change(move |tx| {
            let library = db::libraries::take_invitation(tx, id, auth.user)?;
            db::libraries::add_member(tx, library, auth.user, now)?;
            db::duplicates::recheck_personal(tx, auth.user)?;
            jobs::enqueue(tx, &Job::FindDuplicates, Priority::Backlog)?;
            db::libraries::get(tx, auth.user, library)
        })
        .await?;
    state.jobs_queued();
    Ok(axum::Json(library))
}

#[utoipa::path(
    post,
    operation_id = "decline_shared_library_invitation",
    path = "/api/libraries/shared/invitations/{id}/decline",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An invitation the user received")),
    responses(
        (status = NO_CONTENT, description = "The invitation is gone; a member may invite the user again"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`library_invitation_not_found`: unknown, answered or not addressed to the user", body = ErrorBody),
    )
)]
pub(super) async fn decline(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    state.change(move |tx| db::libraries::take_invitation(tx, id, auth.user)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    operation_id = "leave_shared_library",
    path = "/api/libraries/shared/leave",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = SharedLibraryLeave,
    responses(
        (status = NO_CONTENT, description = "The user left. Their personal library holds copies of what they chose to keep, except what is in the trash; the copies share the originals. When they were the last member, every asset of the shared library moved into their personal library instead and the shared library and all contribution rules are gone"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`not_a_member` or `origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`shared_library_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn leave(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<SharedLibraryLeave>,
) -> Result<StatusCode, Error> {
    let (user, now) = (auth.user, db::now());
    let queued = state
        .change(move |tx| {
            let library = db::libraries::shared_of_member(tx, user)?;
            if db::libraries::member_count(tx, library)? == 1 {
                db::libraries::dissolve(tx, library, user, now)?;
                return Ok(false);
            }
            let copies = db::libraries::leave(tx, library, user, body.keep, now)?;
            for &asset in &copies {
                jobs::enqueue(tx, &Job::Derive(Derive { asset }), Priority::Backlog)?;
            }
            Ok::<_, Error>(!copies.is_empty())
        })
        .await?;
    if queued {
        state.jobs_queued();
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, library_kind, move_to, sees};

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

    pub async fn invite(app: &TestApp, session: &Session, user: &str) -> TestResponse {
        app.send(
            request(Method::POST, "/api/libraries/shared/invitations")
                .session(session)
                .json(&json!({ "userId": user })),
        )
        .await
    }

    pub async fn answer(app: &TestApp, session: &Session, invitation: &str, answer: &str) -> TestResponse {
        let uri = format!("/api/libraries/shared/invitations/{invitation}/{answer}");
        app.send(request(Method::POST, &uri).session(session).empty()).await
    }

    async fn invitations(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/libraries/shared/invitations").session(session).empty()).await.json()
    }

    /// Anna's shared library with `others` invited and accepted.
    pub async fn shared_with(app: &TestApp, anna: &Session, others: &[&Session]) {
        assert_eq!(create_shared(app, anna, "Family").await.status, StatusCode::CREATED);
        for other in others {
            let invitation = invite(app, anna, &other.id).await.json()["id"].as_str().expect("id").to_owned();
            assert_eq!(answer(app, other, &invitation, "accept").await.status, StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn an_invited_user_joins_only_by_accepting() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        create_shared(&app, &anna, "Family").await;

        let invited = invite(&app, &anna, &ben.id).await;

        assert_eq!(invited.status, StatusCode::CREATED);
        let invitation = invited.json();
        assert_eq!(invitation["user"], json!({ "id": ben.id, "name": "ben" }));
        assert_eq!(invitation["invitedBy"], json!({ "id": anna.id, "name": "anna" }));
        assert_eq!(libraries(&app, &ben).await.as_array().map(Vec::len), Some(1), "not a member before accepting");
        assert_eq!(invitations(&app, &ben).await, json!([invitation.clone()]));
        assert_eq!(invitations(&app, &anna).await, json!([invitation.clone()]), "members see what is pending");

        let id = invitation["id"].as_str().expect("id");
        let accepted = answer(&app, &ben, id, "accept").await;

        assert_eq!(accepted.status, StatusCode::OK);
        assert_eq!(
            accepted.json()["members"],
            json!([{ "id": anna.id, "name": "anna" }, { "id": ben.id, "name": "ben" }])
        );
        assert_eq!(libraries(&app, &ben).await[1], accepted.json());
        assert_eq!(invitations(&app, &ben).await, json!([]));
        let again = answer(&app, &ben, id, "accept").await;
        assert_eq!((again.status, again.error()), (StatusCode::NOT_FOUND, "library_invitation_not_found".to_owned()));
    }

    #[tokio::test]
    async fn a_declined_invitation_is_gone_and_can_be_sent_again() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        create_shared(&app, &anna, "Family").await;
        let id = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("id").to_owned();

        let by_inviter = answer(&app, &anna, &id, "decline").await;
        let declined = answer(&app, &ben, &id, "decline").await;

        assert_eq!(
            (by_inviter.status, by_inviter.error()),
            (StatusCode::NOT_FOUND, "library_invitation_not_found".to_owned())
        );
        assert_eq!(declined.status, StatusCode::NO_CONTENT);
        assert_eq!(libraries(&app, &ben).await.as_array().map(Vec::len), Some(1));
        assert_eq!(invite(&app, &anna, &ben.id).await.status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn only_members_invite_and_only_enabled_non_members_once() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        let dora = app.sign_up("dora", false).await;
        let error = |response: TestResponse| (response.status, response.error());

        assert_eq!(
            error(invite(&app, &anna, &ben.id).await),
            (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned())
        );
        create_shared(&app, &anna, "Family").await;
        app.sql("UPDATE users SET disabled_at = 1 WHERE id = ?1", [dora.id.clone()]).await;

        assert_eq!(error(invite(&app, &ben, &cleo.id).await), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
        assert_eq!(error(invite(&app, &anna, &anna.id).await), (StatusCode::CONFLICT, "already_member".to_owned()));
        assert_eq!(error(invite(&app, &anna, &dora.id).await), (StatusCode::NOT_FOUND, "user_not_found".to_owned()));
        let unknown = uuid::Uuid::now_v7().to_string();
        assert_eq!(error(invite(&app, &anna, &unknown).await), (StatusCode::NOT_FOUND, "user_not_found".to_owned()));
        assert_eq!(invite(&app, &anna, &ben.id).await.status, StatusCode::CREATED);
        assert_eq!(error(invite(&app, &anna, &ben.id).await), (StatusCode::CONFLICT, "already_invited".to_owned()));
        assert_eq!(invitations(&app, &cleo).await, json!([]), "others see nothing");
    }

    pub(crate) async fn leave(app: &TestApp, session: &Session, keep: &str) -> TestResponse {
        let body = json!({ "keep": keep });
        app.send(request(Method::POST, "/api/libraries/shared/leave").session(session).json(&body)).await
    }

    /// Assets of `library_kind` contributed by `contributor`, oldest first.
    async fn assets_in(app: &TestApp, kind: &'static str, owner: &Session) -> Vec<(String, String, Option<String>)> {
        let owner = owner.id.clone();
        app.store()
            .read(move |conn| {
                let mut statement = conn.prepare(
                    "SELECT a.id, a.contributor_id, a.caption FROM assets a JOIN libraries l ON l.id = a.library_id \
                     WHERE l.kind = ?1 AND (?1 = 'shared' OR l.owner_id = ?2) ORDER BY a.id",
                )?;
                let rows = statement
                    .query_map((kind, owner), |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok::<_, crate::store::Error>(rows)
            })
            .await
            .expect("assets")
    }

    /// Anna's and Ben's asset in the shared library, one burst with Anna's first, and a trashed asset of Anna's.
    async fn shared_assets(app: &TestApp, anna: &Session, ben: &Session) -> (Uuid, Uuid, Uuid) {
        let (annas, bens, trashed) = (asset(app, anna).await, asset(app, ben).await, asset(app, anna).await);
        for (index, id) in [annas, bens].iter().enumerate() {
            app.sql(
                "UPDATE assets SET burst_id = 'b', captured_local = ?1, captured_nanos = 0, capture_source = 'local', \
                 caption = 'Lake', favourite = 1 WHERE id = ?2",
                (i64::try_from(index).expect("small"), id.to_string()),
            )
            .await;
        }
        assert_eq!(move_to(app, anna, &[annas, trashed], "shared").await.status, StatusCode::NO_CONTENT);
        assert_eq!(move_to(app, ben, &[bens], "shared").await.status, StatusCode::NO_CONTENT);
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;
        (annas, bens, trashed)
    }

    async fn put_rules(app: &TestApp, session: &Session) {
        let body = json!({ "rules": [{ "cameraOnly": false }] });
        let response = app.send(request(Method::PUT, "/api/me/contribution-rules").session(session).json(&body)).await;
        assert_eq!(response.status, StatusCode::OK);
    }

    async fn key_owner(app: &TestApp, kind: &'static str, scope: String) -> String {
        app.store()
            .read(move |conn| {
                let asset = conn.query_row(
                    "SELECT asset_id FROM asset_keys WHERE kind = ?1 AND scope = ?2",
                    (kind, scope),
                    |row| row.get(0),
                )?;
                Ok::<_, crate::store::Error>(asset)
            })
            .await
            .expect("key")
    }

    #[tokio::test]
    async fn a_member_who_leaves_keeps_copies_and_the_others_keep_the_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (annas, bens, trashed) = shared_assets(&app, &anna, &ben).await;
        let (device, _) = app.device("ben").await;
        let keys = "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) VALUES \
                    ('device_local', ?1, 'k1', ?3, 0), ('cloud', ?2, 'k2', ?4, 0), ('cloud', ?5, 'k3', ?4, 0), \
                    ('immich', 'source', 'k4', ?3, 0)";
        app.sql(keys, [device.clone(), ben.id.clone(), bens.to_string(), annas.to_string(), anna.id.clone()]).await;
        app.sql("INSERT INTO places (id, city, country, latitude, longitude) VALUES (1, 'Basel', 'CH', 47.5, 7.5)", [])
            .await;
        app.sql("UPDATE assets SET place_id = 1, place_checked = 1 WHERE id = ?1", [annas.to_string()]).await;
        put_rules(&app, &anna).await;
        put_rules(&app, &ben).await;
        let changes = app.state().changes();
        let before = *changes.borrow();

        let left = leave(&app, &ben, "everything").await;

        assert_eq!(left.status, StatusCode::NO_CONTENT);
        assert!(*changes.borrow() > before);
        let backlog = "SELECT count(*) FROM jobs WHERE kind = 'derive' AND priority = 10";
        assert_eq!(app.query_i64(backlog, []).await, 2, "the copies' renditions are made when nothing else waits");
        let copies = assets_in(&app, "personal", &ben).await;
        let lake = Some("Lake".to_owned());
        assert_eq!(copies.iter().map(|(_, by, caption)| (by, caption)).collect::<Vec<_>>(), [(&ben.id, &lake); 2]);
        let (annas_copy, bens_copy) =
            (copies[0].0.parse::<Uuid>().expect("id"), copies[1].0.parse::<Uuid>().expect("id"));
        assert!(![annas, bens, trashed].contains(&annas_copy) && ![annas, bens, trashed].contains(&bens_copy));
        let placed = "SELECT count(*) FROM assets WHERE id = ?1 AND place_id = 1 AND place_checked = 1";
        assert_eq!(app.query_i64(placed, [annas_copy.to_string()]).await, 1, "a copy keeps the place");
        let shared: Vec<String> = assets_in(&app, "shared", &anna).await.into_iter().map(|(id, ..)| id).collect();
        assert_eq!(shared, [annas, bens, trashed].map(|id| id.to_string()), "the shared library keeps everything");
        assert!(sees(&app, &ben, annas_copy).await && !sees(&app, &ben, annas).await && sees(&app, &anna, bens).await);
        let blobs = "SELECT count(DISTINCT blob_sha256) || ' ' || count(*) FROM resources";
        assert_eq!(app.query_text(blobs).await, "1 5", "the copies share the original");
        let stacked = "SELECT count(DISTINCT s.id) FROM assets a JOIN stacks s ON s.id = a.stack_id \
                       JOIN libraries l ON l.id = a.library_id AND l.owner_id = ?1";
        assert_eq!(app.query_i64(stacked, [ben.id.clone()]).await, 1, "the burst is stacked among the copies");

        assert_eq!(
            key_owner(&app, "device_local", device).await,
            bens_copy.to_string(),
            "Ben's keys follow his copies"
        );
        assert_eq!(key_owner(&app, "cloud", ben.id.clone()).await, annas_copy.to_string());
        assert_eq!(key_owner(&app, "cloud", anna.id.clone()).await, annas.to_string());
        assert_eq!(key_owner(&app, "immich", "source".to_owned()).await, bens.to_string());

        assert_eq!(libraries(&app, &ben).await.as_array().map(Vec::len), Some(1));
        assert_eq!(libraries(&app, &anna).await[1]["members"], json!([{ "id": anna.id, "name": "anna" }]));
        assert_eq!(
            app.query_i64("SELECT count(*) FROM contribution_rules WHERE user_id = ?1", [ben.id.clone()]).await,
            0
        );
        assert_eq!(
            app.query_i64("SELECT count(*) FROM contribution_rules WHERE user_id = ?1", [anna.id.clone()]).await,
            1
        );
        assert_eq!(
            app.query_i64("SELECT count(*) FROM member_departures WHERE user_id = ?1", [ben.id.clone()]).await,
            1
        );
    }

    #[tokio::test]
    async fn leaving_with_what_one_contributed_copies_only_that() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        shared_assets(&app, &anna, &ben).await;

        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);
        assert_eq!(leave(&app, &cleo, "mine").await.status, StatusCode::NO_CONTENT);

        assert_eq!(assets_in(&app, "personal", &ben).await.len(), 1);
        assert_eq!(assets_in(&app, "personal", &cleo).await.len(), 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM stacks", []).await, 1, "one copy is no stack");
        assert_eq!(assets_in(&app, "shared", &anna).await.len(), 3);
    }

    #[tokio::test]
    async fn the_last_member_leaving_dissolves_the_library_into_their_personal_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (annas, bens, trashed) = shared_assets(&app, &anna, &ben).await;
        let hidden = asset(&app, &anna).await;
        move_to(&app, &anna, &[hidden], "shared").await;
        app.sql("UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", [hidden.to_string()]).await;
        invite(&app, &anna, &cleo.id).await;
        put_rules(&app, &anna).await;
        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);

        let dissolved = leave(&app, &anna, "mine").await;

        assert_eq!(dissolved.status, StatusCode::NO_CONTENT);
        let kept: Vec<String> = assets_in(&app, "personal", &anna).await.into_iter().map(|(id, ..)| id).collect();
        assert_eq!(kept, [annas, bens, trashed, hidden].map(|id| id.to_string()), "everything, the same assets");
        assert_eq!(library_kind(&app, bens).await, "personal");
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE trashed_at IS NOT NULL", []).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM stacks", []).await, 1, "the burst came along");
        assert_eq!(libraries(&app, &anna).await.as_array().map(Vec::len), Some(1));
        assert_eq!(invitations(&app, &cleo).await, json!([]));
        for table in ["libraries WHERE kind = 'shared'", "contribution_rules", "library_invitations"] {
            let count = app
                .store()
                .read(move |conn| {
                    Ok::<i64, crate::store::Error>(conn.query_row(
                        &format!("SELECT count(*) FROM {table}"),
                        [],
                        |row| row.get(0),
                    )?)
                })
                .await
                .expect("count");
            assert_eq!(count, 0, "{table}");
        }
        assert_eq!(app.query_i64("SELECT count(*) FROM member_departures", []).await, 2);
        assert_eq!(
            app.query_i64("SELECT count(*) FROM jobs WHERE priority = 10 AND kind = 'derive'", []).await,
            1,
            "only Ben's copy"
        );
        assert_eq!(create_shared(&app, &cleo, "Again").await.status, StatusCode::CREATED);
    }

    #[tokio::test]
    async fn only_members_leave_and_say_what_to_keep() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let error = |response: TestResponse| (response.status, response.error());

        assert_eq!(
            error(leave(&app, &anna, "mine").await),
            (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned())
        );
        create_shared(&app, &anna, "Family").await;
        assert_eq!(error(leave(&app, &ben, "mine").await), (StatusCode::FORBIDDEN, "not_a_member".to_owned()));
        for body in [json!({ "keep": "nothing" }), json!({}), json!({ "keep": "mine", "delete": true })] {
            let response =
                app.send(request(Method::POST, "/api/libraries/shared/leave").session(&anna).json(&body)).await;
            assert_eq!(error(response), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        assert_eq!(libraries(&app, &anna).await.as_array().map(Vec::len), Some(2));
    }
}
