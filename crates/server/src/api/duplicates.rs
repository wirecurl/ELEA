use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{DuplicatePage, ErrorBody, Paging};
use uuid::Uuid;

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "list_duplicates",
    path = "/api/duplicates",
    tag = "duplicates",
    security(("session" = []), ("device" = [])),
    params(Paging),
    responses(
        (status = OK, description = "The open groups of suggested duplicates in the user's libraries, newest first", body = DuplicatePage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<DuplicatePage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let page = state
        .store()
        .read(move |conn| {
            let (groups, has_more) = db::duplicates::list(conn, auth.user, offset, limit)?;
            let trash_days = db::settings::get(conn)?.trash_days;
            Ok::<_, Error>(DuplicatePage { groups, has_more, trash_days })
        })
        .await?;
    Ok(axum::Json(page))
}

#[utoipa::path(
    post,
    operation_id = "dismiss_duplicates",
    path = "/api/duplicates/{id}/dismiss",
    tag = "duplicates",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "A group of suggested duplicates")),
    responses(
        (status = NO_CONTENT, description = "The group is dismissed for everyone who sees it, and its assets are not suggested together again; dismissing it again changes nothing"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`origin_not_allowed`", body = ErrorBody),
        (status = NOT_FOUND, description = "`duplicate_group_not_found`: unknown, merged, or in a library the user is not a member of", body = ErrorBody),
    )
)]
pub(super) async fn dismiss(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Error> {
    let now = db::now();
    state.store().write(move |tx| db::duplicates::dismiss(tx, auth.user, id, now)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::{asset, command, move_to, shared_with};
    use crate::testing::{Session, TestApp, request};

    /// An open group of `kind` in the library of `assets[0]` holding the assets.
    pub(crate) async fn group(app: &TestApp, kind: &'static str, assets: &[Uuid]) -> Uuid {
        let id = Uuid::now_v7();
        app.sql(
            "INSERT INTO duplicate_groups (id, library_id, kind, status, created_at) \
             SELECT ?1, library_id, ?2, 'open', ?3 FROM assets WHERE id = ?4",
            (id.to_string(), kind, crate::db::now(), assets[0].to_string()),
        )
        .await;
        for asset in assets {
            app.sql(
                "INSERT INTO duplicate_members (group_id, asset_id) VALUES (?1, ?2)",
                [id.to_string(), asset.to_string()],
            )
            .await;
        }
        id
    }

    pub(crate) async fn duplicates(app: &TestApp, session: &Session) -> Value {
        let response = app.send(request(Method::GET, "/api/duplicates").session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    fn ids(page: &Value) -> Vec<Value> {
        page["groups"].as_array().expect("groups").iter().map(|group| group["id"].clone()).collect()
    }

    /// Gives the asset a file of its own with `size` bytes, `mime_type` and `width` x `height` pixels.
    pub(crate) async fn file(app: &TestApp, asset: Uuid, size: i64, mime_type: &str, pixels: (u32, u32)) {
        let sha256 = format!("{:064x}", asset.as_u128());
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, ?2, 0)", (sha256.clone(), size)).await;
        app.sql(
            "UPDATE resources SET blob_sha256 = ?1, mime_type = ?2, width = ?3, height = ?4 WHERE asset_id = ?5",
            (sha256, mime_type.to_owned(), pixels.0, pixels.1, asset.to_string()),
        )
        .await;
        app.sql("UPDATE assets SET width = ?1, height = ?2 WHERE id = ?3", (pixels.0, pixels.1, asset.to_string()))
            .await;
    }

    #[tokio::test]
    async fn lists_each_group_with_the_facts_that_tell_its_assets_apart_best_first() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (small, large) = (asset(&app, &anna).await, asset(&app, &anna).await);
        file(&app, small, 300_000, "image/jpeg", (1600, 1200)).await;
        file(&app, large, 2_000_000, "image/heic", (4032, 3024)).await;
        app.sql(
            "UPDATE assets SET caption = 'Lake', favourite = 1, captured_local = 1714564800, captured_nanos = 0, \
               captured_offset = 7200, capture_source = 'offset', thumbhash = x'0102', latitude = 47.5, longitude = 7.5 \
             WHERE id = ?1",
            [small.to_string()],
        )
        .await;
        let album = Uuid::now_v7();
        command(&app, &anna, &json!({ "type": "createAlbum", "albumId": album, "name": "Trip" })).await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [small] })).await;
        let id = group(&app, "similar", &[small, large]).await;

        let page = duplicates(&app, &anna).await;

        assert_eq!((ids(&page), &page["hasMore"], &page["trashDays"]), (vec![json!(id)], &json!(false), &json!(30)));
        let group = &page["groups"][0];
        assert_eq!((&group["kind"], &group["keepReason"]), (&json!("similar"), &json!("morePixels")));
        assert_eq!(group["assets"][0]["id"], json!(large));
        assert_eq!(group["captionChoices"], json!([]));
        assert_eq!(group["captureChoices"], json!([]));
        let library = crate::api::libraries::tests::libraries(&app, &anna).await[0]["id"].clone();
        assert_eq!(
            group["assets"][1],
            json!({
                "id": small,
                "libraryId": library,
                "kind": "image",
                "width": 1600,
                "height": 1200,
                "durationMs": null,
                "mimeType": "image/jpeg",
                "raw": false,
                "size": 300_000,
                "capture": { "local": "2024-05-01T12:00:00.000000000", "offsetSeconds": 7200, "source": "offset" },
                "caption": "Lake",
                "favourite": true,
                "albumCount": 1,
                "hasLocation": true,
                "thumbhash": "AQI=",
            })
        );
        assert_eq!(group["assets"][0]["hasLocation"], false);
    }

    #[tokio::test]
    async fn differing_captions_and_times_are_offered_as_choices() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (first, second, third) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        for (asset, caption, local) in [(first, "Lake", 1000), (second, "Sea", 1000), (third, "Lake", 2000)] {
            app.sql(
                "UPDATE assets SET caption = ?1, captured_local = ?2, captured_nanos = 0, capture_source = 'local' \
                 WHERE id = ?3",
                (caption, local, asset.to_string()),
            )
            .await;
        }
        group(&app, "similar", &[first, second, third]).await;

        let group = &duplicates(&app, &anna).await["groups"][0];

        assert_eq!(group["keepReason"], "arrivedFirst");
        assert_eq!(group["captionChoices"], json!([first, second]));
        assert_eq!(group["captureChoices"], json!([first, third]));
    }

    #[tokio::test]
    async fn every_member_sees_the_shared_librarys_groups_and_only_the_owner_a_personal_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (shared, shared_copy) = (asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[shared, shared_copy], "shared").await;
        let (personal, personal_copy) = (asset(&app, &anna).await, asset(&app, &anna).await);
        let in_shared = group(&app, "similar", &[shared, shared_copy]).await;
        let in_personal = group(&app, "similar", &[personal, personal_copy]).await;
        let copy = asset(&app, &anna).await;
        let offered = group(&app, "personal_copy", &[copy, shared]).await;

        let annas = duplicates(&app, &anna).await;
        let bens = duplicates(&app, &ben).await;

        assert_eq!(ids(&annas), [json!(offered), json!(in_personal), json!(in_shared)]);
        assert_eq!(ids(&bens), [json!(in_shared)]);
        let offer = &annas["groups"][0];
        assert_eq!((&offer["kind"], &offer["keepReason"]), (&json!("personalCopy"), &json!("sharedLibrary")));
        assert_eq!(offer["assets"][0]["id"], json!(shared));
    }

    #[tokio::test]
    async fn a_group_shows_only_members_outside_the_trash_and_in_its_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (first, second, third) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        group(&app, "similar", &[first, second, third]).await;
        let (personal, shared) = (asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[shared], "shared").await;
        group(&app, "personal_copy", &[personal, shared]).await;

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [first] })).await;
        let shown: Vec<Value> = duplicates(&app, &anna).await["groups"][1]["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|asset| asset["id"].clone())
            .collect();
        assert_eq!(shown.len(), 2);
        assert!(!shown.contains(&json!(first)));

        move_to(&app, &anna, &[second], "shared").await;
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [shared] })).await;
        assert_eq!(duplicates(&app, &anna).await["groups"], json!([]), "one member left in each");
    }

    #[tokio::test]
    async fn pages_through_the_groups() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        for _ in 0..3 {
            let pair = [asset(&app, &anna).await, asset(&app, &anna).await];
            group(&app, "similar", &pair).await;
        }

        let first = app.send(request(Method::GET, "/api/duplicates?limit=2").session(&anna).empty()).await.json();
        let rest =
            app.send(request(Method::GET, "/api/duplicates?offset=2&limit=2").session(&anna).empty()).await.json();

        assert_eq!((ids(&first).len(), &first["hasMore"]), (2, &json!(true)));
        assert_eq!((ids(&rest).len(), &rest["hasMore"]), (1, &json!(false)));
        let refused = app.send(request(Method::GET, "/api/duplicates?limit=0").session(&anna).empty()).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        let anonymous = app.send(request(Method::GET, "/api/duplicates").empty()).await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    async fn dismiss(app: &TestApp, session: &Session, id: Uuid) -> (StatusCode, Option<String>) {
        let response =
            app.send(request(Method::POST, &format!("/api/duplicates/{id}/dismiss")).session(session).empty()).await;
        let error = (response.status != StatusCode::NO_CONTENT).then(|| response.error());
        (response.status, error)
    }

    #[tokio::test]
    async fn a_dismissed_group_is_gone_for_everyone_and_only_members_dismiss_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let pair = [asset(&app, &anna).await, asset(&app, &anna).await];
        move_to(&app, &anna, &pair, "shared").await;
        let id = group(&app, "similar", &pair).await;
        let not_found = (StatusCode::NOT_FOUND, Some("duplicate_group_not_found".to_owned()));

        assert_eq!(dismiss(&app, &cleo, id).await, not_found, "not a member");
        assert_eq!(dismiss(&app, &anna, Uuid::now_v7()).await, not_found);
        assert_eq!(dismiss(&app, &ben, id).await, (StatusCode::NO_CONTENT, None));
        assert_eq!(dismiss(&app, &anna, id).await, (StatusCode::NO_CONTENT, None), "again");

        assert_eq!(duplicates(&app, &anna).await["groups"], json!([]));
        let dismissed = "SELECT count(*) FROM duplicate_groups WHERE status = 'dismissed' AND resolved_by = ?1";
        assert_eq!(app.query_i64(dismissed, [ben.id.clone()]).await, 1, "who dismissed it is kept");
        app.sql("UPDATE duplicate_groups SET status = 'merged'", []).await;
        assert_eq!(dismiss(&app, &anna, id).await, not_found, "merged");
    }
}
