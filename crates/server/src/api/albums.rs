use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use elea_protocol::{Album, AlbumItemPage, AlbumOrder, CountedAlbums, ErrorBody, Paging};
use rusqlite::Connection;
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::video::{Asker, Gets};
use super::{Window, album_links, album_members, album_rules, shown};
use crate::auth::Auth;
use crate::db;
use crate::derived::Rendition;
use crate::error::Error;
use crate::extract::{Path, Query};
use crate::jobs::Priority;
use crate::state::AppState;

/// The routes of the albums, of the criteria of smart ones, of sharing them with users and of their links.
pub(super) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(items))
        .routes(routes!(thumbnail))
        .routes(routes!(preview))
        .routes(routes!(video))
        .routes(routes!(original))
        .routes(routes!(album_members::sharing, album_members::update_sharing))
        .routes(routes!(album_members::put, album_members::remove))
        .routes(routes!(album_rules::criteria))
        .routes(routes!(album_rules::preview))
        .routes(routes!(album_rules::cameras))
        .routes(routes!(album_rules::keywords))
        .routes(routes!(album_links::list, album_links::create))
        .routes(routes!(album_links::update, album_links::revoke))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct ListQuery {
    /// All when left out.
    #[serde(default)]
    #[param(required = false)]
    counted: Option<CountedAlbums>,
}

#[utoipa::path(
    get,
    operation_id = "list_albums",
    path = "/api/albums",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(ListQuery),
    responses(
        (status = OK, description = "The user's albums and those shared with them, newest first", body = [Album]),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
    )
)]
async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ListQuery>,
) -> Result<axum::Json<Vec<Album>>, Error> {
    let store = state.store().clone();
    let only_known = query.counted == Some(CountedAlbums::Known);
    let list =
        move |conn: &Connection| Ok::<_, Error>(db::albums::list(conn, auth.user, state.album_counts(), only_known)?);
    let albums = store.read(list).await?;
    Ok(axum::Json(albums))
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct ItemsQuery {
    /// `oldest` when left out.
    #[serde(default)]
    #[param(required = false)]
    order: AlbumOrder,
    /// How many items to skip; none when left out.
    #[serde(default)]
    offset: Option<u32>,
    /// 1 to 500; 100 when left out.
    #[serde(default)]
    limit: Option<u32>,
}

#[utoipa::path(
    get,
    operation_id = "list_album_assets",
    path = "/api/albums/{id}/assets",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An album of the user's or shared with them"), ItemsQuery),
    responses(
        (status = OK, description = "What the album shows the user, without assets in the trash", body = AlbumItemPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`album_not_found`", body = ErrorBody),
    )
)]
async fn items(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<Uuid>,
    Query(ItemsQuery { order, offset, limit }): Query<ItemsQuery>,
) -> Result<axum::Json<AlbumItemPage>, Error> {
    let Window { offset, limit } = Window::of(Paging { offset, limit })?;
    let (items, has_more) = state
        .store()
        .read(move |conn| {
            db::album_access::role(conn, auth.user, id)?;
            Ok::<_, Error>(db::albums::items(conn, auth.user, id, order, offset, limit)?)
        })
        .await?;
    Ok(axum::Json(AlbumItemPage { items, has_more }))
}

#[utoipa::path(
    get,
    operation_id = "album_asset_thumbnail",
    path = "/api/albums/{id}/assets/{assetId}/thumbnail",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An album of the user's or shared with them"), ("assetId" = Uuid, Path, description = "An asset the album shows them")),
    responses(
        (status = OK, description = "A JPEG that fits 512 x 512 pixels, of an edited photo of the edited picture alone", content_type = "image/jpeg"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while it is being made; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn thumbnail(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, asset)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let visible = move |conn: &Connection| db::album_access::shows(conn, auth.user, album, asset);
    shown::image(&state, asset, Rendition::Thumbnail, Priority::Upload, request, visible).await
}

#[utoipa::path(
    get,
    operation_id = "album_asset_preview",
    path = "/api/albums/{id}/assets/{assetId}/preview",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An album of the user's or shared with them"), ("assetId" = Uuid, Path, description = "An asset the album shows them")),
    responses(
        (status = OK, description = "A JPEG that fits 2048 x 2048 pixels, of an edited photo of the edited picture alone", content_type = "image/jpeg"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` while it is being made; `rendition_unavailable` when it cannot be made", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn preview(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, asset)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    let visible = move |conn: &Connection| db::album_access::shows(conn, auth.user, album, asset);
    shown::image(&state, asset, Rendition::Preview, Priority::Upload, request, visible).await
}

#[utoipa::path(
    get,
    operation_id = "album_asset_video",
    path = "/api/albums/{id}/assets/{assetId}/video",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(
        ("id" = Uuid, Path, description = "An album of the user's or shared with them"),
        ("assetId" = Uuid, Path, description = "An asset the album shows them"),
        ("codecs" = String, Query, description = "The codecs the client decodes, as for `GET /api/assets/{id}/video`"),
        ("quality" = Option<String>, Query, description = "`light` for the light version, as for `GET /api/assets/{id}/video`"),
        ("v" = Option<String>, Query, description = "As for `GET /api/assets/{id}/video`"),
    ),
    responses(
        (status = OK, description = "The video, as for `GET /api/assets/{id}/video`, to those who may download its original. For others it is one that every client plays, whatever `codecs` and `quality` ask for, whose file tells nothing beside the picture and the sound, such as the place", content_type = "video/mp4"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = NOT_MODIFIED, description = "The video is the one the client has"),
        (status = ACCEPTED, description = "The video is being made; ask again after `Retry-After` seconds"),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`, `video_not_found`, also for an edited photo, or `rendition_unavailable`", body = ErrorBody),
        (status = INSUFFICIENT_STORAGE, description = "`insufficient_storage`: too little space is left on the server for the video, which is made once there is; or `originals_unavailable`: the directory of the originals is out of reach", body = ErrorBody),
        (status = PRECONDITION_FAILED, description = "The file is no longer the one `If-Match` names"),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
    )
)]
async fn video(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, asset)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    shown::video(&state, asset, Asker::User, request, move |conn| {
        if !db::album_access::shows(conn, auth.user, album, asset)? {
            return Ok(None);
        }
        // Whoever may have the original loses nothing to a file that tells less.
        let has_original =
            db::album_access::is_downloadable(conn, album, asset)? || db::assets::is_visible(conn, auth.user, asset)?;
        Ok(Some(if has_original { Gets::Shown } else { Gets::Bare }))
    })
    .await
}

#[utoipa::path(
    get,
    operation_id = "album_asset_original",
    path = "/api/albums/{id}/assets/{assetId}/original",
    tag = "albums",
    security(("session" = []), ("device" = [])),
    params(("id" = Uuid, Path, description = "An album of the user's or shared with them"), ("assetId" = Uuid, Path, description = "An asset the album shows them")),
    responses(
        (status = OK, description = "The original of the file the asset shows, unchanged with all its metadata, or an edited photo in full size as a JPEG without them, as a download named after the asset", content_type = "application/octet-stream"),
        (status = PARTIAL_CONTENT, description = "The requested range"),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`downloads_not_allowed` by the owner of the album, or by the member who added the asset while they were not", body = ErrorBody),
        (status = NOT_FOUND, description = "`asset_not_found`; `not_ready` or `rendition_unavailable` when an edit is not drawn", body = ErrorBody),
        (status = RANGE_NOT_SATISFIABLE, description = "The range lies outside the file"),
        (status = INSUFFICIENT_STORAGE, description = "`originals_unavailable`: the directory of the originals is out of reach; try again after `Retry-After` seconds", body = ErrorBody),
    )
)]
async fn original(
    State(state): State<AppState>,
    auth: Auth,
    Path((album, asset)): Path<(Uuid, Uuid)>,
    request: Request,
) -> Result<Response, Error> {
    shown::original(&state, asset, Priority::Upload, request, move |conn| {
        if !db::album_access::shows(conn, auth.user, album, asset)? {
            return Err(Error::not_found("asset_not_found"));
        }
        if !db::album_access::is_downloadable(conn, album, asset)? {
            return Err(Error::client(
                StatusCode::FORBIDDEN,
                "downloads_not_allowed",
                "this album allows no downloads",
            ));
        }
        Ok(asset.to_string())
    })
    .await
}

#[cfg(test)]
mod count_tests;

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::command;
    use crate::api::libraries::tests::shared_with;
    use crate::testing::{Session, TestApp, TestResponse, request};

    pub(crate) async fn albums(app: &TestApp, session: &Session) -> Value {
        let response = app.send(request(Method::GET, "/api/albums").session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK);
        response.json()
    }

    pub(crate) async fn album_assets(app: &TestApp, session: &Session, album: Uuid, query: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/albums/{album}/assets{query}")).session(session).empty()).await
    }

    /// The id of the asset behind an item, seen through a library or the album.
    pub(crate) fn id(item: &Value) -> Value {
        let asset = &item["asset"];
        if asset["source"] == "library" { asset["id"].clone() } else { asset["picture"]["id"].clone() }
    }

    pub(crate) fn ids(page: &Value) -> Vec<Value> {
        page["items"].as_array().expect("items").iter().map(id).collect()
    }

    pub(crate) async fn create(app: &TestApp, session: &Session, name: &str) -> Uuid {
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
        assert_eq!(listed[0]["newestLocal"], "1970-01-01T00:00:02.000000000");
        let page = album_assets(&app, &anna, album, "").await.json();
        assert_eq!(ids(&page), [json!(second), json!(first)], "by capture time");
        assert_eq!(page["items"][0]["asset"]["resources"].as_array().map(Vec::len), Some(1));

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
        assert_eq!(albums(&app, &ben).await[0]["newestLocal"], Value::Null);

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
    async fn an_album_goes_by_capture_time_either_way_or_by_what_was_added_last() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut assets = Vec::new();
        for captured in [Some(20), Some(10), None, Some(30)] {
            let id = asset(&app, &anna).await;
            app.sql(
                "UPDATE assets SET captured_local = ?1, captured_nanos = iif(?1 IS NULL, NULL, 0), \
                   capture_source = iif(?1 IS NULL, NULL, 'local'), created_at = 100 - ifnull(?1, 0) WHERE id = ?2",
                (captured, id.to_string()),
            )
            .await;
            assets.push(id);
        }
        let [twenty, ten, undated, thirty] = assets[..] else { panic!("four assets") };
        let by_hand = create(&app, &anna, "By hand").await;
        for (at, ids) in [(1, vec![thirty]), (2, vec![twenty, undated]), (3, vec![ten])] {
            command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": by_hand, "assetIds": ids })).await;
            app.sql("UPDATE album_assets SET added_at = ?1 WHERE added_at > 9", [at]).await;
        }
        let smart = Uuid::now_v7();
        let rule = json!({ "version": 1, "scope": "personal" });
        let created = command(
            &app,
            &anna,
            &json!({ "type": "createSmartAlbum", "albumId": smart, "name": "Smart", "rule": rule }),
        )
        .await;
        assert_eq!(created.status, StatusCode::OK, "{:?}", created.body);

        for (album, order, expected) in [
            (by_hand, "", [ten, twenty, thirty, undated]),
            (by_hand, "?order=oldest", [ten, twenty, thirty, undated]),
            (by_hand, "?order=newest", [thirty, twenty, ten, undated]),
            (by_hand, "?order=added", [ten, twenty, undated, thirty]),
            (smart, "?order=newest", [thirty, twenty, ten, undated]),
            (smart, "?order=added", [undated, ten, twenty, thirty]),
        ] {
            let page = album_assets(&app, &anna, album, order).await.json();
            assert_eq!(ids(&page), expected.map(|id| json!(id)), "{order}");
        }
        let second = album_assets(&app, &anna, by_hand, "?order=newest&offset=1&limit=2").await.json();
        assert_eq!((ids(&second), &second["hasMore"]), (vec![json!(twenty), json!(ten)], &json!(true)));
        let unknown = album_assets(&app, &anna, by_hand, "?order=name").await;
        assert_eq!((unknown.status, unknown.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }

    /// The asset the user sees for their first album, and whether its owner chose it.
    async fn cover(app: &TestApp, session: &Session) -> (Value, Value) {
        let listed = &albums(app, session).await[0];
        (listed["coverAssetId"].clone(), listed["coverChosen"].clone())
    }

    #[tokio::test]
    async fn an_album_is_shown_by_what_its_owner_chose_while_that_is_in_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (first, last, outside) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        let album = create(&app, &anna, "Trip").await;
        for photo in [first, last] {
            let add = json!({ "type": "addToAlbum", "albumId": album, "assetIds": [photo] });
            assert_eq!(command(&app, &anna, &add).await.status, StatusCode::OK);
        }
        let choose = |asset: Option<Uuid>| {
            let body = json!({ "type": "setAlbumCover", "albumId": album, "assetId": asset });
            let (app, anna) = (&app, &anna);
            async move { command(app, anna, &body).await }
        };
        let (chosen, automatic) = ((json!(first), json!(true)), (json!(last), json!(false)));
        assert_eq!(cover(&app, &anna).await, automatic);

        assert_eq!(choose(Some(first)).await.status, StatusCode::OK);
        assert_eq!(cover(&app, &anna).await, chosen);
        let refused = choose(Some(outside)).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "asset_not_in_album".to_owned()));
        assert_eq!(choose(Some(Uuid::now_v7())).await.status, StatusCode::NOT_FOUND);
        assert_eq!(cover(&app, &anna).await, chosen);

        for (away, back) in [("trash", "restore"), ("removeFromAlbum", "addToAlbum")] {
            let change = |kind: &str| {
                let mut body = json!({ "type": kind, "assetIds": [first] });
                if kind.ends_with("Album") {
                    body["albumId"] = json!(album);
                }
                body
            };
            assert_eq!(command(&app, &anna, &change(away)).await.status, StatusCode::OK);
            assert_eq!(cover(&app, &anna).await, automatic, "{away}");
            assert_eq!(command(&app, &anna, &change(back)).await.status, StatusCode::OK);
            assert_eq!(cover(&app, &anna).await, chosen, "{back}");
        }

        assert_eq!(choose(None).await.status, StatusCode::OK);
        assert_eq!(cover(&app, &anna).await.1, json!(false));

        assert_eq!(choose(Some(last)).await.status, StatusCode::OK);
        for kind in ["trash", "deletePermanently"] {
            let body = json!({ "type": kind, "assetIds": [last] });
            assert_eq!(command(&app, &anna, &body).await.status, StatusCode::OK);
        }
        assert_eq!(cover(&app, &anna).await, (json!(first), json!(false)));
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
        assert_eq!(page["items"][0]["asset"]["contributorId"], json!(ben.id));
        assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 1);
    }
}
