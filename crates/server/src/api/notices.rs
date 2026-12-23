//! What the user is told about: assets they contributed to the shared library that another member put in the trash, and
//! what needs their attention, such as a full disk or a phone that stopped backing up.

use std::collections::HashSet;

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{ErrorBody, NoticePage, NoticeSettings, NoticesSeen, Paging};

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Json, Query};
use crate::state::AppState;

/// The most notices one request marks as seen.
const MAX_SEEN: usize = 500;

#[utoipa::path(
    get,
    operation_id = "list_notices",
    path = "/api/me/notices",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    params(Paging),
    responses(
        (status = OK, description = "The user's notices, newest first, how many ask for attention, and the user's alerts", body = NoticePage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<NoticePage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let page =
        state.store().read(move |conn| Ok::<_, Error>(db::notices::list(conn, auth.user, offset, limit)?)).await?;
    Ok(axum::Json(page))
}

#[utoipa::path(
    post,
    operation_id = "mark_notices_seen",
    path = "/api/me/notices/seen",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = NoticesSeen,
    responses(
        (status = NO_CONTENT, description = "The notices and alerts are seen; those seen before keep when"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`notice_not_found` when one is not the user's or is gone; nothing changed", body = ErrorBody),
    )
)]
pub(super) async fn mark_seen(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<NoticesSeen>,
) -> Result<StatusCode, Error> {
    let mut ids = body.notice_ids;
    let mut unique = HashSet::new();
    ids.retain(|id| unique.insert(*id));
    if ids.is_empty() || ids.len() > MAX_SEEN {
        return Err(Error::invalid_request("noticeIds holds 1 to 500 notices"));
    }
    let now = db::now();
    state.change(move |tx| db::notices::mark_seen(tx, auth.user, &ids, now)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    operation_id = "show_notice_settings",
    path = "/api/me/notice-settings",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "Which kinds of notice the user gets", body = NoticeSettings),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn show_settings(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<axum::Json<NoticeSettings>, Error> {
    let settings = state.store().read(move |conn| Ok::<_, Error>(db::notices::settings(conn, auth.user)?)).await?;
    Ok(axum::Json(settings))
}

#[utoipa::path(
    put,
    operation_id = "replace_notice_settings",
    path = "/api/me/notice-settings",
    tag = "libraries",
    security(("session" = []), ("device" = [])),
    request_body = NoticeSettings,
    responses(
        (status = OK, description = "The settings now in force", body = NoticeSettings),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
    )
)]
pub(super) async fn replace_settings(
    State(state): State<AppState>,
    auth: Auth,
    Json(body): Json<NoticeSettings>,
) -> Result<axum::Json<NoticeSettings>, Error> {
    let now = db::now();
    let settings = state
        .change(move |tx| {
            db::notices::set_settings(tx, auth.user, body, now)?;
            Ok::<_, Error>(db::notices::settings(tx, auth.user)?)
        })
        .await?;
    Ok(axum::Json(settings))
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::{leave, shared_with};
    use crate::testing::{Session, TestApp, TestResponse, request};

    pub(crate) async fn notices(app: &TestApp, session: &Session) -> Value {
        let response = app.send(request(Method::GET, "/api/me/notices").session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    pub(crate) async fn mark_seen(app: &TestApp, session: &Session, ids: &[&str]) -> TestResponse {
        let body = json!({ "noticeIds": ids });
        app.send(request(Method::POST, "/api/me/notices/seen").session(session).json(&body)).await
    }

    /// `contributor`'s assets, moved into the shared library.
    pub(crate) async fn shared_assets(app: &TestApp, contributor: &Session, count: usize) -> Vec<Uuid> {
        let mut ids = Vec::new();
        for _ in 0..count {
            ids.push(asset(app, contributor).await);
        }
        assert_eq!(move_to(app, contributor, &ids, "shared").await.status, StatusCode::NO_CONTENT);
        ids
    }

    async fn trash(app: &TestApp, session: &Session, assets: &[Uuid]) {
        let response = command(app, session, &json!({ "type": "trash", "assetIds": assets })).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    async fn restore(app: &TestApp, session: &Session, assets: &[Uuid]) {
        let response = command(app, session, &json!({ "type": "restore", "assetIds": assets })).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    }

    fn id_of(page: &Value, index: usize) -> String {
        page["notices"][index]["id"].as_str().expect("an id").to_owned()
    }

    fn ids(values: &Value) -> Vec<String> {
        values
            .as_array()
            .expect("an array")
            .iter()
            .map(|value| value["id"].as_str().expect("an id").to_owned())
            .collect()
    }

    fn strings(ids: &[Uuid]) -> Vec<String> {
        ids.iter().map(Uuid::to_string).collect()
    }

    /// Moves every notice and its entries `seconds` into the past.
    async fn age(app: &TestApp, seconds: i64) {
        app.sql("UPDATE trash_notices SET updated_at = updated_at - ?1", [seconds]).await;
        app.sql("UPDATE trash_notice_assets SET trashed_at = trashed_at - ?1", [seconds]).await;
    }

    #[tokio::test]
    async fn the_contributor_is_told_and_the_one_who_trashed_is_not() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 5).await;
        let bens = shared_assets(&app, &ben, 1).await;
        let personal = asset(&app, &ben).await;

        trash(&app, &ben, &[annas[0], annas[1], annas[2], annas[3], annas[4], bens[0], personal]).await;

        let page = notices(&app, &anna).await;
        assert_eq!((&page["unseen"], &page["hasMore"]), (&json!(1), &json!(false)));
        assert_eq!(page["notices"].as_array().map(Vec::len), Some(1), "one command, one notice");
        let notice = &page["notices"][0];
        assert_eq!(notice["trashedBy"], json!([{ "id": ben.id, "name": "ben" }]));
        assert_eq!((&notice["count"], &notice["deleted"], &notice["seenAt"]), (&json!(5), &json!(0), &Value::Null));
        assert_eq!(notice["assetIds"], json!(annas));
        assert_eq!(ids(&notice["previews"]), strings(&annas[..4]), "a few of them");
        assert_eq!(notice["previews"][0]["resources"].as_array().map(Vec::len), Some(1));
        let bens_page = notices(&app, &ben).await;
        assert_eq!((&bens_page["notices"], &bens_page["unseen"]), (&json!([]), &json!(0)), "not for what ben trashed");
    }

    #[tokio::test]
    async fn the_contributors_own_trashing_and_assets_already_in_the_trash_tell_nobody() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 2).await;
        let own = asset(&app, &anna).await;

        trash(&app, &anna, &[annas[0], own]).await;
        trash(&app, &ben, &[annas[0]]).await;

        assert_eq!(notices(&app, &anna).await["notices"], json!([]));
        trash(&app, &ben, &[annas[0], annas[1]]).await;
        assert_eq!(notices(&app, &anna).await["notices"][0]["assetIds"], json!([annas[1]]));
    }

    #[tokio::test]
    async fn notices_and_alerts_are_seen_together_or_not_at_all() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", true).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        trash(&app, &ben, &annas).await;
        let alert = Uuid::now_v7().to_string();
        app.sql(
            "INSERT INTO alerts (id, kind, subject, level, told_level, created_at) VALUES (?1, 'damage', '', 1, 1, 0)",
            [alert.clone()],
        )
        .await;
        let page = notices(&app, &anna).await;
        assert_eq!(page["unseen"], 1, "of the notices");
        let notice = id_of(&page, 0);

        let gone = Uuid::now_v7().to_string();
        let refused = mark_seen(&app, &anna, &[&notice, &alert, &gone]).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "notice_not_found".to_owned()));
        let page = notices(&app, &anna).await;
        assert_eq!((&page["unseen"], &page["alerts"][0]["seenAt"]), (&json!(1), &Value::Null));

        assert_eq!(mark_seen(&app, &anna, &[&notice, &alert]).await.status, StatusCode::NO_CONTENT);
        let page = notices(&app, &anna).await;
        assert_eq!((&page["unseen"], page["alerts"][0]["seenAt"].is_string()), (&json!(0), true));
        assert_eq!(mark_seen(&app, &ben, &[&alert]).await.status, StatusCode::NOT_FOUND, "only admins");
    }

    #[tokio::test]
    async fn each_contributor_gets_their_own_notice() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        let cleos = shared_assets(&app, &cleo, 2).await;

        trash(&app, &ben, &[cleos[0], annas[0], cleos[1]]).await;

        assert_eq!(notices(&app, &anna).await["notices"][0]["assetIds"], json!(annas));
        let page = notices(&app, &cleo).await;
        assert_eq!(page["notices"][0]["assetIds"], json!(cleos));
        assert_eq!(page["notices"][0]["count"], 2);
    }

    #[tokio::test]
    async fn trashing_across_commands_members_and_hours_joins_the_unseen_notice_and_once_seen_starts_a_new_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        let annas = shared_assets(&app, &anna, 5).await;

        trash(&app, &ben, &[annas[0]]).await;
        age(&app, 2 * 3600).await;
        trash(&app, &cleo, &[annas[1], annas[2]]).await;
        age(&app, 3600).await;
        let before = notices(&app, &anna).await["notices"][0]["updatedAt"].clone();
        trash(&app, &ben, &[annas[3]]).await;

        let page = notices(&app, &anna).await;
        assert_eq!(page["notices"].as_array().map(Vec::len), Some(1));
        assert_eq!(page["unseen"], 1, "the badge counts notices, not photos");
        let notice = &page["notices"][0];
        let (ben_member, cleo_member) =
            (json!({ "id": ben.id, "name": "ben" }), json!({ "id": cleo.id, "name": "cleo" }));
        assert_eq!(notice["trashedBy"], json!([ben_member, cleo_member]), "the latest first");
        assert_eq!(notice["count"], 4);
        assert_eq!(ids(&notice["previews"]), strings(&[annas[3], annas[1], annas[2], annas[0]]), "the latest first");
        assert!(notice["updatedAt"].as_str() > before.as_str(), "the latest trashing moves it up");

        let first = id_of(&page, 0);
        assert_eq!(mark_seen(&app, &anna, &[&first]).await.status, StatusCode::NO_CONTENT);
        trash(&app, &cleo, &[annas[4]]).await;

        let page = notices(&app, &anna).await;
        assert_eq!(page["unseen"], 1);
        assert_eq!(page["notices"][0]["assetIds"], json!([annas[4]]));
        assert_eq!(page["notices"][0]["trashedBy"], json!([cleo_member]));
        assert_eq!((id_of(&page, 1), &page["notices"][1]["count"]), (first, &json!(4)), "the seen one stays as it was");
    }

    #[tokio::test]
    async fn restoring_takes_assets_out_and_a_notice_left_empty_goes() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 3).await;
        trash(&app, &ben, &annas[..2]).await;

        restore(&app, &ben, &[annas[0]]).await;
        let page = notices(&app, &anna).await;
        assert_eq!((&page["notices"][0]["assetIds"], &page["notices"][0]["count"]), (&json!([annas[1]]), &json!(1)));
        assert_eq!(page["unseen"], 1);

        restore(&app, &anna, &[annas[1]]).await;
        assert_eq!(
            notices(&app, &anna).await,
            json!({ "notices": [], "unseen": 0, "alerts": [], "albums": [], "guests": [], "hasMore": false })
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notices", []).await, 0);

        trash(&app, &ben, &[annas[0], annas[2]]).await;
        let seen = id_of(&notices(&app, &anna).await, 0);
        assert_eq!(mark_seen(&app, &anna, &[&seen]).await.status, StatusCode::NO_CONTENT);
        restore(&app, &ben, &[annas[0]]).await;
        let page = notices(&app, &anna).await;
        assert_eq!(
            (&page["notices"][0]["assetIds"], &page["unseen"]),
            (&json!([annas[2]]), &json!(0)),
            "seen shrinks too"
        );
        restore(&app, &ben, &[annas[2]]).await;
        assert_eq!(notices(&app, &anna).await["notices"], json!([]));
    }

    #[tokio::test]
    async fn a_notice_is_seen_once_and_only_by_its_user() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        trash(&app, &ben, &annas).await;
        let notice = id_of(&notices(&app, &anna).await, 0);

        let refused = mark_seen(&app, &ben, &[&notice]).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "notice_not_found".to_owned()));
        let unknown = Uuid::now_v7().to_string();
        let refused = mark_seen(&app, &anna, &[&notice, &unknown]).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "notice_not_found".to_owned()));
        assert_eq!(notices(&app, &anna).await["unseen"], 1, "a refused request changes nothing");

        assert_eq!(mark_seen(&app, &anna, &[&notice, &notice]).await.status, StatusCode::NO_CONTENT);
        let page = notices(&app, &anna).await;
        let seen_at = page["notices"][0]["seenAt"].clone();
        assert!(seen_at.is_string());
        assert_eq!(page["unseen"], 0);
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        app.sql("UPDATE trash_notices SET seen_at = seen_at - 60", []).await;
        assert_eq!(mark_seen(&app, &anna, &[&notice]).await.status, StatusCode::NO_CONTENT);
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq, "seen again changes nothing");

        for body in [json!({ "noticeIds": [] }), json!({ "noticeIds": [notice], "all": true }), json!({})] {
            let response = app.send(request(Method::POST, "/api/me/notices/seen").session(&anna).json(&body)).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        let many: Vec<String> = (0..501).map(|_| Uuid::now_v7().to_string()).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(mark_seen(&app, &anna, &many).await.status, StatusCode::BAD_REQUEST);
        let stranger = app.send(request(Method::GET, "/api/me/notices").empty()).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn pages_through_the_notices_latest_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 3).await;
        for &asset in &annas {
            app.sql("UPDATE trash_notices SET seen_at = 1 WHERE seen_at IS NULL", []).await;
            trash(&app, &ben, &[asset]).await;
            age(&app, 60).await;
        }

        let get = |query: &'static str| app.send(request(Method::GET, query).session(&anna).empty());
        let first = get("/api/me/notices?limit=2").await.json();
        let rest = get("/api/me/notices?offset=2&limit=2").await.json();

        assert_eq!(first["notices"][0]["assetIds"], json!([annas[2]]));
        assert_eq!((first["notices"].as_array().map(Vec::len), &first["hasMore"]), (Some(2), &json!(true)));
        assert_eq!(rest["notices"][0]["assetIds"], json!([annas[0]]));
        assert_eq!((rest["notices"].as_array().map(Vec::len), &rest["hasMore"]), (Some(1), &json!(false)));
        assert_eq!((&first["unseen"], &rest["unseen"]), (&json!(1), &json!(1)), "the count is of all notices");
        for query in ["/api/me/notices?limit=0", "/api/me/notices?limit=501", "/api/me/notices?page=2"] {
            assert_eq!(get(query).await.status, StatusCode::BAD_REQUEST, "{query}");
        }
    }

    #[tokio::test]
    async fn deleting_for_good_keeps_telling_of_the_asset() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 2).await;
        trash(&app, &ben, &annas).await;

        let deleted = command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [annas[0]] })).await;
        assert_eq!(deleted.status, StatusCode::OK);

        let page = notices(&app, &anna).await;
        let notice = &page["notices"][0];
        assert_eq!(
            (&notice["assetIds"], &notice["count"], &notice["deleted"]),
            (&json!([annas[1]]), &json!(2), &json!(1))
        );
        assert_eq!(ids(&notice["previews"]), strings(&annas[1..]));
        restore(&app, &ben, &[annas[1]]).await;
        let page = notices(&app, &anna).await;
        assert_eq!((&page["notices"][0]["count"], &page["notices"][0]["deleted"]), (&json!(1), &json!(1)));
        assert_eq!(page["unseen"], 1, "it still tells of the deletion");
    }

    #[tokio::test]
    async fn a_leaver_loses_their_notices_of_the_library_and_others_keep_theirs() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        let cleos = shared_assets(&app, &cleo, 1).await;
        trash(&app, &ben, &[annas[0], cleos[0]]).await;
        let before = app.latest(&anna).await;

        assert_eq!(leave(&app, &anna, "everything").await.status, StatusCode::NO_CONTENT);

        assert_eq!(
            notices(&app, &anna).await,
            json!({ "notices": [], "unseen": 0, "alerts": [], "albums": [], "guests": [], "hasMore": false })
        );
        assert!(app.latest(&anna).await > before);
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notices WHERE user_id = ?1", [anna.id.clone()]).await, 0);
        assert_eq!(notices(&app, &cleo).await["unseen"], 1);

        let annas_trashed_again = command(&app, &cleo, &json!({ "type": "restore", "assetIds": annas })).await;
        assert_eq!(annas_trashed_again.status, StatusCode::OK);
        trash(&app, &cleo, &annas).await;
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notices WHERE user_id = ?1", [anna.id.clone()]).await, 0);
        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);
        let page = notices(&app, &cleo).await;
        assert_eq!(
            page["notices"][0]["trashedBy"][0]["name"], "ben",
            "a notice outlasts the membership of who trashed"
        );
    }

    #[tokio::test]
    async fn dissolving_the_library_deletes_its_notices() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        trash(&app, &ben, &annas).await;
        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);
        let before = app.latest(&anna).await;

        assert_eq!(leave(&app, &anna, "everything").await.status, StatusCode::NO_CONTENT);

        assert_eq!(notices(&app, &anna).await["notices"], json!([]));
        assert!(app.latest(&anna).await > before);
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notices", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notice_assets", []).await, 0);
        let trashed = "SELECT count(*) FROM assets WHERE id = ?1 AND trashed_at IS NOT NULL";
        assert_eq!(app.query_i64(trashed, [annas[0].to_string()]).await, 1, "still in the trash, now anna's own");
    }

    #[tokio::test]
    async fn a_former_member_who_contributed_is_not_told() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben, &cleo]).await;
        let annas = shared_assets(&app, &anna, 1).await;
        assert_eq!(leave(&app, &anna, "mine").await.status, StatusCode::NO_CONTENT);

        trash(&app, &ben, &annas).await;

        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notices", []).await, 0);
    }

    async fn settings(app: &TestApp, session: &Session) -> Value {
        app.send(request(Method::GET, "/api/me/notice-settings").session(session).empty()).await.json()
    }

    async fn set(app: &TestApp, session: &Session, body: &Value) -> TestResponse {
        app.send(request(Method::PUT, "/api/me/notice-settings").session(session).json(body)).await
    }

    async fn notices_seq(app: &TestApp, user: &Session) -> i64 {
        app.query_i64("SELECT notices_seq FROM users WHERE id = ?1", [user.id.clone()]).await
    }

    #[tokio::test]
    async fn notices_are_on_until_turned_off_and_then_nothing_is_recorded_or_heard() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 3).await;
        assert_eq!(settings(&app, &anna).await, json!({ "trashed": true }));
        trash(&app, &ben, &[annas[0]]).await;
        let before = notices_seq(&app, &anna).await;

        let off = set(&app, &anna, &json!({ "trashed": false })).await;

        assert_eq!((off.status, off.json()), (StatusCode::OK, json!({ "trashed": false })));
        assert_eq!(settings(&app, &anna).await, json!({ "trashed": false }));
        assert_eq!(settings(&app, &ben).await, json!({ "trashed": true }), "settings are per user");
        let page = notices(&app, &anna).await;
        assert_eq!(page["unseen"], 0, "turning off leaves no badge");
        assert!(page["notices"][0]["seenAt"].is_string());
        let turned_off = notices_seq(&app, &anna).await;
        assert!(turned_off > before, "anna's other clients hear of it");

        trash(&app, &ben, &[annas[1]]).await;

        assert_eq!(app.query_i64("SELECT count(*) FROM trash_notice_assets", []).await, 1, "nothing recorded");
        assert_eq!(notices_seq(&app, &anna).await, turned_off, "nothing to hear of");
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        assert_eq!(set(&app, &anna, &json!({ "trashed": false })).await.status, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq, "the same setting changes nothing");
    }

    #[tokio::test]
    async fn turning_notices_on_again_tells_only_of_what_follows() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let annas = shared_assets(&app, &anna, 2).await;
        set(&app, &anna, &json!({ "trashed": false })).await;
        trash(&app, &ben, &[annas[0]]).await;
        let before = notices_seq(&app, &anna).await;

        let on = set(&app, &anna, &json!({ "trashed": true })).await;

        assert_eq!((on.status, on.json()), (StatusCode::OK, json!({ "trashed": true })));
        assert!(notices_seq(&app, &anna).await > before);
        assert_eq!(notices(&app, &anna).await["notices"], json!([]), "no backfill");
        trash(&app, &ben, &[annas[1]]).await;
        assert_eq!(notices(&app, &anna).await["notices"][0]["assetIds"], json!([annas[1]]));
    }

    #[tokio::test]
    async fn refuses_malformed_settings_and_strangers() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        for body in [json!({}), json!({ "trashed": "no" }), json!({ "trashed": true, "albums": true }), json!(null)] {
            let response = set(&app, &anna, &body).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        assert_eq!(settings(&app, &anna).await, json!({ "trashed": true }));
        let stranger = app.send(request(Method::GET, "/api/me/notice-settings").empty()).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
        let stranger =
            app.send(request(Method::PUT, "/api/me/notice-settings").json(&json!({ "trashed": true }))).await;
        assert_eq!(stranger.status, StatusCode::UNAUTHORIZED);
    }
}
