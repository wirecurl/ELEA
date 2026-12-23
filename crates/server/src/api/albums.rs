use axum::extract::State;
use elea_protocol::{Album, AssetPage, ErrorBody, Paging};
use uuid::Uuid;

use super::Window;
use crate::auth::Auth;
use crate::db;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::state::AppState;

#[utoipa::path(
    get,
    operation_id = "list_albums",
    path = "/api/albums",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    responses(
        (status = OK, description = "The user's albums, newest first", body = [Album]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(super) async fn list(State(state): State<AppState>, auth: Auth) -> Result<axum::Json<Vec<Album>>, Error> {
    let albums = state.store().read(move |conn| Ok::<_, Error>(db::albums::list(conn, auth.user)?)).await?;
    Ok(axum::Json(albums))
}

#[utoipa::path(
    get,
    operation_id = "list_album_assets",
    path = "/api/albums/{id}/assets",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "One of the user's albums"), Paging),
    responses(
        (status = OK, description = "The album's assets by capture time, oldest first, without those in the trash", body = AssetPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
    )
)]
pub(super) async fn assets(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(paging): Query<Paging>,
) -> Result<axum::Json<AssetPage>, Error> {
    let Window { offset, limit } = Window::of(paging)?;
    let (assets, has_more) = state
        .store()
        .read(move |conn| {
            db::albums::check_owned(conn, auth.user, id)?;
            Ok::<_, Error>(db::albums::assets(conn, auth.user, id, offset, limit)?)
        })
        .await?;
    Ok(axum::Json(AssetPage { assets, has_more }))
}

#[cfg(test)]
mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::shared_with;
    use crate::testing::{Session, TestApp, TestResponse, request};

    async fn albums(app: &TestApp, session: &Session) -> Value {
        let response = app.send(request(Method::GET, "/api/albums").session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK);
        response.json()
    }

    async fn album_assets(app: &TestApp, session: &Session, album: Uuid, query: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/albums/{album}/assets{query}")).session(session).empty()).await
    }

    fn ids(page: &Value) -> Vec<Value> {
        page["assets"].as_array().expect("assets").iter().map(|asset| asset["id"].clone()).collect()
    }

    async fn create(app: &TestApp, session: &Session, name: &str) -> Uuid {
        let album = Uuid::now_v7();
        let response = command(app, session, &json!({ "type": "createAlbum", "albumId": album, "name": name })).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        album
    }

    #[tokio::test]
    async fn a_user_creates_fills_renames_and_deletes_an_album() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
        app.sql(
            "UPDATE assets SET captured_local = 2, captured_nanos = 0, capture_source = 'local' WHERE id = ?1",
            [first.to_string()],
        )
        .await;
        app.sql(
            "UPDATE assets SET captured_local = 1, captured_nanos = 0, capture_source = 'local' WHERE id = ?1",
            [second.to_string()],
        )
        .await;
        let album = create(&app, &anna, "  Summer ").await;

        let add =
            command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [first, second] })).await;
        let again = command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [first] })).await;
        let rename =
            command(&app, &anna, &json!({ "type": "renameAlbum", "albumId": album, "name": "Summer 2024" })).await;

        assert_eq!((add.status, again.status, rename.status), (StatusCode::OK, StatusCode::OK, StatusCode::OK));
        app.sql("UPDATE assets SET thumbhash = x'0102' WHERE id = ?1", [second.to_string()]).await;
        let listed = albums(&app, &anna).await;
        assert_eq!(listed[0]["name"], "Summer 2024");
        assert_eq!(listed[0]["id"], json!(album));
        assert_eq!(listed[0]["assetCount"], 2);
        assert_eq!(listed[0]["coverAssetId"], json!(second), "the asset added last");
        assert_eq!(listed[0]["coverThumbhash"], "AQI=");
        let page = album_assets(&app, &anna, album, "").await.json();
        assert_eq!(ids(&page), [json!(second), json!(first)], "by capture time");
        assert_eq!(page["assets"][0]["resources"].as_array().map(Vec::len), Some(1));

        let remove = command(
            &app,
            &anna,
            &json!({ "type": "removeFromAlbum", "albumId": album, "assetIds": [second, Uuid::now_v7()] }),
        )
        .await;
        assert_eq!(remove.status, StatusCode::OK);
        assert_eq!(ids(&album_assets(&app, &anna, album, "").await.json()), [json!(first)]);
        assert_eq!(app.query_i64("SELECT count(*) FROM album_departures", []).await, 1, "sync learns what left");

        let delete = command(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;
        assert_eq!(delete.status, StatusCode::OK);
        assert_eq!(albums(&app, &anna).await, json!([]));
        assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 0);
        assert_eq!(app.query_i64("SELECT count(*) FROM album_deletions", []).await, 1);
        assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 2, "the assets stay");
    }

    #[tokio::test]
    async fn an_album_holds_any_asset_the_user_sees_and_hides_what_is_trashed_or_gone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (shared, trashed) = (asset(&app, &anna).await, asset(&app, &ben).await);
        move_to(&app, &anna, &[shared], "shared").await;
        let album = create(&app, &ben, "Family").await;
        command(&app, &ben, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [shared, trashed] })).await;

        command(&app, &ben, &json!({ "type": "trash", "assetIds": [trashed] })).await;
        assert_eq!(ids(&album_assets(&app, &ben, album, "").await.json()), [json!(shared)]);
        move_to(&app, &anna, &[shared], "personal").await;
        assert_eq!(albums(&app, &ben).await[0]["assetCount"], 0);
        assert_eq!(albums(&app, &ben).await[0]["coverAssetId"], Value::Null);

        move_to(&app, &anna, &[shared], "shared").await;
        assert_eq!(albums(&app, &ben).await[0]["assetCount"], 1, "back in the album once it is visible again");
    }

    #[tokio::test]
    async fn albums_of_other_users_and_assets_they_cannot_add_are_refused() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let annas = asset(&app, &anna).await;
        let bens = asset(&app, &ben).await;
        let trashed = asset(&app, &ben).await;
        command(&app, &ben, &json!({ "type": "trash", "assetIds": [trashed] })).await;
        let album = create(&app, &anna, "Mine").await;
        let error = |response: TestResponse| (response.status, response.error());
        let not_found = (StatusCode::NOT_FOUND, "album_not_found".to_owned());

        for command_body in [
            json!({ "type": "renameAlbum", "albumId": album, "name": "Ours" }),
            json!({ "type": "deleteAlbum", "albumId": album }),
            json!({ "type": "addToAlbum", "albumId": album, "assetIds": [bens] }),
            json!({ "type": "removeFromAlbum", "albumId": album, "assetIds": [annas] }),
            json!({ "type": "deleteAlbum", "albumId": Uuid::now_v7() }),
        ] {
            assert_eq!(error(command(&app, &ben, &command_body).await), not_found, "{command_body}");
        }
        assert_eq!(error(album_assets(&app, &ben, album, "").await), not_found);
        assert_eq!(albums(&app, &ben).await, json!([]));

        let foreign =
            command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [annas, bens] })).await;
        assert_eq!(
            (foreign.status, foreign.error(), foreign.json()["assetIds"].clone()),
            (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([bens]))
        );
        let ben_album = create(&app, &ben, "Ben's").await;
        let in_trash =
            command(&app, &ben, &json!({ "type": "addToAlbum", "albumId": ben_album, "assetIds": [trashed] })).await;
        assert_eq!(error(in_trash), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
        let taken = command(&app, &ben, &json!({ "type": "createAlbum", "albumId": album, "name": "Taken" })).await;
        assert_eq!(error(taken), (StatusCode::CONFLICT, "album_exists".to_owned()));
        assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 0);
        assert_eq!(app.query_text("SELECT name FROM albums WHERE id = (SELECT min(id) FROM albums)").await, "Mine");
    }

    #[tokio::test]
    async fn rejects_malformed_album_commands() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let album = create(&app, &anna, "Mine").await;
        let invalid = |response: TestResponse| (response.status, response.error());

        for name in ["", "   ", &"a".repeat(101), "line\nbreak"] {
            let created =
                command(&app, &anna, &json!({ "type": "createAlbum", "albumId": Uuid::now_v7(), "name": name })).await;
            let renamed = command(&app, &anna, &json!({ "type": "renameAlbum", "albumId": album, "name": name })).await;
            for response in [created, renamed] {
                assert_eq!(invalid(response), (StatusCode::BAD_REQUEST, "invalid_album_name".to_owned()), "{name:?}");
            }
        }
        let v4 = command(
            &app,
            &anna,
            &json!({ "type": "createAlbum", "albumId": "6ba7b810-9dad-41d1-80b4-00c04fd430c8", "name": "A" }),
        )
        .await;
        let empty = command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [] })).await;
        for response in [v4, empty] {
            assert_eq!(invalid(response), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
        }
        assert_eq!(
            invalid(album_assets(&app, &anna, album, "?limit=0").await),
            (StatusCode::BAD_REQUEST, "invalid_request".to_owned())
        );
    }

    #[tokio::test]
    async fn pages_through_an_album() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut assets = Vec::new();
        for _ in 0..3 {
            assets.push(asset(&app, &anna).await);
        }
        let album = create(&app, &anna, "Many").await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;

        let first = album_assets(&app, &anna, album, "?limit=2").await.json();
        let rest = album_assets(&app, &anna, album, "?offset=2&limit=2").await.json();

        assert_eq!((ids(&first), &first["hasMore"]), (vec![json!(assets[0]), json!(assets[1])], &json!(true)));
        assert_eq!((ids(&rest), &rest["hasMore"]), (vec![json!(assets[2])], &json!(false)));
    }

    #[tokio::test]
    async fn a_member_who_leaves_finds_the_copies_in_their_albums() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (annas, bens) = (asset(&app, &anna).await, asset(&app, &ben).await);
        move_to(&app, &anna, &[annas], "shared").await;
        move_to(&app, &ben, &[bens], "shared").await;
        let album = create(&app, &ben, "Family").await;
        command(&app, &ben, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [annas, bens] })).await;

        let left = app
            .send(request(Method::POST, "/api/libraries/shared/leave").session(&ben).json(&json!({ "keep": "mine" })))
            .await;

        assert_eq!(left.status, StatusCode::NO_CONTENT);
        let page = album_assets(&app, &ben, album, "").await.json();
        let copy = &ids(&page)[0];
        assert_eq!(ids(&page).len(), 1, "only the copy of what Ben contributed");
        assert_ne!(*copy, json!(bens));
        assert_eq!(page["assets"][0]["contributorId"], json!(ben.id));
        assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 1);
    }
}
