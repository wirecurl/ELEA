use axum::extract::State;
use elea_protocol::{ErrorBody, SyncPage, SyncQuery};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::SizeAbove;

use crate::auth::Auth;
use crate::db;
use crate::db::sync::Cursor;
use crate::error::Error;
use crate::extract::Query;
use crate::state::AppState;

const DEFAULT_LIMIT: u16 = 500;
const MAX_LIMIT: u16 = 1000;
/// What fits into a packet or two arrives no sooner packed.
const LEAST_PACKED: u64 = 2048;

/// Packs the pages for clients that ask for it. A page holds no secrets such as tokens, whose size beside what other
/// members wrote would give them away (BREACH).
pub(super) fn packed() -> CompressionLayer<SizeAbove> {
    CompressionLayer::new().compress_when(SizeAbove::new(LEAST_PACKED))
}

#[utoipa::path(
    get,
    operation_id = "sync",
    path = "/api/sync",
    tag = "sync",
    security(("session" = []), ("device" = [])),
    params(SyncQuery),
    responses(
        (status = OK, description = "What changed for the user after the cursor, in the order it changed", body = SyncPage),
        (status = BAD_REQUEST, description = "`invalid_request`", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = GONE, description = "`resync_required`: the cursor cannot go on; sync from the start without one", body = ErrorBody),
    )
)]
pub(super) async fn page(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<SyncQuery>,
) -> Result<axum::Json<SyncPage>, Error> {
    let limit = match query.limit {
        None => DEFAULT_LIMIT,
        Some(limit) => u16::try_from(limit)
            .ok()
            .filter(|limit| (1..=MAX_LIMIT).contains(limit))
            .ok_or_else(|| Error::invalid_request("limit is 1 to 1000"))?,
    };
    let after = query
        .after
        .map(|after| after.parse::<Cursor>())
        .transpose()
        .map_err(|_| Error::invalid_request("the cursor is malformed"))?;
    let page = state.store().read(move |conn| db::sync::page(conn, auth.user, after.as_ref(), limit)).await?;
    Ok(axum::Json(page))
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::Read;

    use axum::http::{Method, StatusCode};
    use flate2::read::GzDecoder;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::commands::tests::{command, command_with};
    use crate::api::libraries::tests::{answer, create_shared, invite, leave, shared_with};
    use crate::api::people::tests::{first, photos};
    use crate::db;
    use crate::error::Error;
    use crate::jobs::faces::tests::{photo, recognised};
    use crate::testing::{Session, TestApp, TestResponse, request};

    const DAY: i64 = 24 * 60 * 60;

    async fn get(app: &TestApp, session: &Session, query: &str) -> TestResponse {
        app.send(request(Method::GET, &format!("/api/sync{query}")).session(session).empty()).await
    }

    #[tokio::test]
    async fn packs_a_page_for_who_asks_and_not_a_small_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let sync = async |uri: &str, accepted: Option<&str>| {
            let request = request(Method::GET, uri).session(&anna);
            let request =
                if let Some(accepted) = accepted { request.header("accept-encoding", accepted) } else { request };
            app.send(request.empty()).await
        };
        let small = sync("/api/sync", Some("gzip")).await;
        assert_eq!((small.status, small.headers.get("content-encoding")), (StatusCode::OK, None));
        for _ in 0..8 {
            asset(&app, &anna).await;
        }

        let plain = sync("/api/sync", None).await;
        for accepted in ["gzip", "gzip, deflate, br, zstd", "br;q=1.0, gzip;q=0.5"] {
            let packed = sync("/api/sync", Some(accepted)).await;
            assert_eq!(packed.headers["content-encoding"], "gzip", "{accepted}");
            assert_eq!(packed.headers["vary"], "accept-encoding");
            assert!(packed.body.len() < plain.body.len() / 2);
            let mut json = Vec::new();
            GzDecoder::new(&packed.body[..]).read_to_end(&mut json).expect("gzip");
            assert_eq!(json, plain.body);
        }
        for accepted in ["identity", "gzip;q=0", "br"] {
            let answer = sync("/api/sync", Some(accepted)).await;
            assert_eq!(answer.headers.get("content-encoding"), None, "{accepted}");
            assert_eq!(answer.headers["vary"], "accept-encoding");
            assert_eq!(answer.body, plain.body);
        }
        let refused = sync("/api/sync?limit=0", Some("gzip")).await;
        assert_eq!((refused.status, refused.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }

    async fn run(app: &TestApp, session: &Session, body: &Value) {
        let response = command(app, session, body).await;
        assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
    }

    /// A visible asset in the personal library that changed just now.
    async fn fresh(app: &TestApp, session: &Session) -> Uuid {
        let id = asset(app, session).await;
        app.sql("UPDATE sequence SET value = value + 1", []).await;
        app.sql("UPDATE assets SET seq = (SELECT value FROM sequence) WHERE id = ?1", [id.to_string()]).await;
        id
    }

    async fn album(app: &TestApp, session: &Session, name: &str, assets: &[Uuid]) -> Uuid {
        let album = Uuid::now_v7();
        run(app, session, &json!({ "type": "createAlbum", "albumId": album, "name": name })).await;
        if !assets.is_empty() {
            run(app, session, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
        }
        album
    }

    async fn delete(app: &TestApp, session: &Session, assets: &[Uuid]) {
        run(app, session, &json!({ "type": "trash", "assetIds": assets })).await;
        run(app, session, &json!({ "type": "deletePermanently", "assetIds": assets })).await;
    }

    fn text(value: &Value) -> String {
        value.as_str().expect("text").to_owned()
    }

    fn ids(page: &Value, field: &str) -> Vec<String> {
        page[field].as_array().expect("rows").iter().map(|row| text(&row["id"])).collect()
    }

    /// What a client holds after applying pages as the protocol says: tombstones first, then the rows.
    #[derive(Debug, Default, PartialEq)]
    struct Mirror {
        users: BTreeMap<String, Value>,
        libraries: BTreeMap<String, Value>,
        stacks: BTreeMap<String, Value>,
        assets: BTreeMap<String, Value>,
        albums: BTreeMap<String, Value>,
        album_assets: BTreeMap<(String, String), Value>,
        people: BTreeMap<String, Value>,
        faces: BTreeMap<String, Value>,
    }

    impl Mirror {
        fn apply(&mut self, page: &Value) {
            for tombstone in page["tombstones"].as_array().expect("tombstones") {
                match tombstone["kind"].as_str().expect("kind") {
                    "library" => {
                        let id = text(&tombstone["id"]);
                        self.libraries.remove(&id);
                        self.stacks.retain(|_, stack| stack["libraryId"] != id.as_str());
                        self.people.retain(|_, person| person["libraryId"] != id.as_str());
                        let assets: Vec<String> = self
                            .assets
                            .iter()
                            .filter(|(_, asset)| asset["libraryId"] == id.as_str())
                            .map(|(asset, _)| asset.clone())
                            .collect();
                        for asset in assets {
                            self.remove_asset(&asset);
                        }
                    }
                    "asset" => self.remove_asset(&text(&tombstone["id"])),
                    "stack" => {
                        self.stacks.remove(&text(&tombstone["id"]));
                    }
                    "album" => {
                        let id = text(&tombstone["id"]);
                        self.albums.remove(&id);
                        self.album_assets.retain(|(album, _), _| *album != id);
                    }
                    "albumAsset" => {
                        self.album_assets.remove(&(text(&tombstone["albumId"]), text(&tombstone["assetId"])));
                    }
                    "person" => {
                        self.people.remove(&text(&tombstone["id"]));
                    }
                    "face" => {
                        self.faces.remove(&text(&tombstone["id"]));
                    }
                    "libraryFaces" => {
                        let assets = &self.assets;
                        let library = |asset: &Value| assets.get(&text(asset)).map(|asset| &asset["libraryId"]);
                        self.faces.retain(|_, face| library(&face["assetId"]) != Some(&tombstone["id"]));
                    }
                    other => panic!("unknown tombstone {other}"),
                }
            }
            for (field, rows) in [
                ("users", &mut self.users),
                ("libraries", &mut self.libraries),
                ("stacks", &mut self.stacks),
                ("assets", &mut self.assets),
                ("albums", &mut self.albums),
                ("people", &mut self.people),
                ("faces", &mut self.faces),
            ] {
                for row in page[field].as_array().expect("rows") {
                    rows.insert(text(&row["id"]), row.clone());
                }
            }
            for entry in page["albumAssets"].as_array().expect("entries") {
                self.album_assets.insert((text(&entry["albumId"]), text(&entry["assetId"])), entry.clone());
            }
        }

        fn remove_asset(&mut self, id: &str) {
            self.assets.remove(id);
            self.faces.retain(|_, face| face["assetId"] != id);
            self.album_assets.retain(|(_, asset), _| asset != id);
        }
    }

    /// Applies the pages after `cursor` until there are no more; returns the last cursor and how many pages it took.
    async fn sync(
        app: &TestApp,
        session: &Session,
        mirror: &mut Mirror,
        mut cursor: Option<String>,
        limit: u16,
    ) -> (String, usize) {
        for pages in 1.. {
            let query = match &cursor {
                Some(cursor) => format!("?after={cursor}&limit={limit}"),
                None => format!("?limit={limit}"),
            };
            let response = get(app, session, &query).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
            let page = response.json();
            mirror.apply(&page);
            cursor = Some(text(&page["cursor"]));
            if page["hasMore"] == false {
                return (text(&page["cursor"]), pages);
            }
        }
        unreachable!("pages never run out")
    }

    async fn everything(app: &TestApp, session: &Session) -> Mirror {
        let mut mirror = Mirror::default();
        sync(app, session, &mut mirror, None, 1000).await;
        mirror
    }

    async fn cursor(app: &TestApp, session: &Session) -> String {
        sync(app, session, &mut Mirror::default(), None, 1000).await.0
    }

    #[tokio::test]
    async fn a_client_applying_every_page_holds_what_a_fresh_sync_holds() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let mut personal = Vec::new();
        let mut shared = Vec::new();
        for _ in 0..3 {
            personal.push(fresh(&app, &anna).await);
            shared.push(fresh(&app, &anna).await);
        }
        assert_eq!(move_to(&app, &anna, &shared, "shared").await.status, StatusCode::NO_CONTENT);
        let holiday = album(&app, &anna, "Holiday", &[personal[0], personal[1], shared[0]]).await;
        album(&app, &ben, "Garden", &[shared[1], shared[2]]).await;
        let (mut anna_mirror, mut ben_mirror) = (Mirror::default(), Mirror::default());

        let (anna_cursor, pages) = sync(&app, &anna, &mut anna_mirror, None, 2).await;
        let (ben_cursor, _) = sync(&app, &ben, &mut ben_mirror, None, 2).await;

        assert!(pages > 3, "{pages} pages");
        assert_eq!(anna_mirror, everything(&app, &anna).await);
        assert_eq!(anna_mirror.assets.len(), 6);
        assert_eq!(ben_mirror, everything(&app, &ben).await);
        assert_eq!(ben_mirror.assets.len(), 3);

        let all: Vec<Uuid> = personal.iter().chain(&shared).copied().collect();
        run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": all, "favourite": true })).await;
        run(&app, &anna, &json!({ "type": "removeFromAlbum", "albumId": holiday, "assetIds": [personal[1]] })).await;
        run(&app, &anna, &json!({ "type": "renameAlbum", "albumId": holiday, "name": "Summer" })).await;
        let gone = album(&app, &anna, "Gone", &[personal[2]]).await;
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": gone })).await;
        delete(&app, &anna, &[shared[1]]).await;
        assert_eq!(move_to(&app, &anna, &[personal[2]], "shared").await.status, StatusCode::NO_CONTENT);
        assert_eq!(move_to(&app, &anna, &[shared[2]], "personal").await.status, StatusCode::NO_CONTENT);

        let (anna_cursor, _) = sync(&app, &anna, &mut anna_mirror, Some(anna_cursor), 2).await;
        let (ben_cursor, _) = sync(&app, &ben, &mut ben_mirror, Some(ben_cursor), 2).await;

        assert_eq!(anna_mirror, everything(&app, &anna).await);
        assert_eq!(ben_mirror, everything(&app, &ben).await);
        assert!(!ben_mirror.assets.contains_key(&shared[2].to_string()), "moved out of ben's sight");
        assert!(!ben_mirror.album_assets.keys().any(|(_, asset)| *asset == shared[1].to_string()));

        let first = get(&app, &anna, &format!("?after={anna_cursor}&limit=2")).await.json();
        anna_mirror.apply(&first);
        let left: Vec<Uuid> = all.iter().copied().filter(|asset| *asset != shared[1]).collect();
        run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": left, "favourite": false })).await;
        let first = get(&app, &anna, &format!("?after={}&limit=2", text(&first["cursor"]))).await.json();
        anna_mirror.apply(&first);
        run(&app, &anna, &json!({ "type": "setCaption", "assetId": personal[0], "caption": "Beach" })).await;
        delete(&app, &anna, &[shared[0]]).await;
        sync(&app, &anna, &mut anna_mirror, Some(text(&first["cursor"])), 2).await;
        sync(&app, &ben, &mut ben_mirror, Some(ben_cursor), 1).await;

        assert_eq!(anna_mirror, everything(&app, &anna).await);
        assert_eq!(anna_mirror.assets[&personal[0].to_string()]["caption"], "Beach");
        assert_eq!(ben_mirror, everything(&app, &ben).await);
    }

    #[tokio::test]
    async fn people_and_faces_follow_their_photos_through_the_libraries() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let (anna, ben) = (app.sign_up("anna", true).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red", "lime"], 4).await;
        let person = first(&app, red[0]).await.expect("a person");
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": person, "name": "Anna" })).await;
        let (mut anna_mirror, mut ben_mirror) = (Mirror::default(), Mirror::default());
        let (mut anna_cursor, _) = sync(&app, &anna, &mut anna_mirror, None, 2).await;
        let (mut ben_cursor, _) = sync(&app, &ben, &mut ben_mirror, None, 2).await;
        assert_eq!((anna_mirror.people.len(), anna_mirror.faces.len()), (2, 8));
        assert_eq!(anna_mirror.people[&person.to_string()]["name"], "Anna");
        assert_eq!((ben_mirror.people.len(), ben_mirror.faces.len()), (0, 0));

        for step in 0..7 {
            match step {
                0 => assert_eq!(move_to(&app, &anna, &red[..3], "shared").await.status, StatusCode::NO_CONTENT),
                1 | 5 => recognised(&app).await,
                2 => {
                    let split = json!({ "type": "createPerson", "personId": Uuid::now_v7(), "name": "Lina",
                        "faces": { "by": "photos", "personId": person, "assetIds": [red[3]] } });
                    run(&app, &anna, &split).await;
                }
                3 => assert_eq!(move_to(&app, &anna, &red[..1], "personal").await.status, StatusCode::NO_CONTENT),
                4 => delete(&app, &anna, &[red[1]]).await,
                _ => {
                    let request = request(Method::DELETE, "/api/admin/faces").session(&anna).empty();
                    assert_eq!(app.send(request).await.status, StatusCode::OK);
                }
            }
            anna_cursor = sync(&app, &anna, &mut anna_mirror, Some(anna_cursor), 2).await.0;
            ben_cursor = sync(&app, &ben, &mut ben_mirror, Some(ben_cursor), 1).await.0;
            assert_eq!(anna_mirror, everything(&app, &anna).await, "step {step}");
            assert_eq!(ben_mirror, everything(&app, &ben).await, "step {step}");
            if step == 1 {
                assert_eq!((ben_mirror.people.len(), ben_mirror.faces.len()), (2, 6), "anna's names stay hers");
                assert!(ben_mirror.people.values().all(|person| person["name"].is_null()));
            }
        }
        assert!(anna_mirror.faces.values().all(|face| face["personId"].is_string()), "only what users said is left");
        assert_eq!(ben_mirror.faces.len(), 0);
    }

    #[tokio::test]
    async fn what_a_user_hides_is_gone_from_their_devices_alone_and_comes_back_whole() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let (anna, ben) = (app.sign_up("anna", true).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let red = photos(&app, &anna, dir.path(), &["red"], 4).await;
        assert_eq!(move_to(&app, &anna, &red, "shared").await.status, StatusCode::NO_CONTENT);
        recognised(&app).await;
        let person = first(&app, red[0]).await.expect("a person");
        run(&app, &anna, &json!({ "type": "renamePerson", "personId": person, "name": "Eva" })).await;
        let covering = "SELECT f.asset_id FROM people p JOIN faces f ON f.id = p.cover_face_id";
        let cover: Uuid = app.query_text(covering).await.parse().expect("an id");
        crate::api::timeline::tests::stack(&app, &red[2..], red[3]).await;
        app.sql("UPDATE stacks SET seq = (SELECT value FROM sequence)", []).await;
        album(&app, &ben, "Garden", &red).await;
        let (mut anna_mirror, mut ben_mirror) = (Mirror::default(), Mirror::default());
        let (anna_cursor, _) = sync(&app, &anna, &mut anna_mirror, None, 2).await;
        let (mut ben_cursor, _) = sync(&app, &ben, &mut ben_mirror, None, 2).await;
        let whole = everything(&app, &ben).await;
        assert_eq!((whole.assets.len(), whole.stacks.len(), whole.faces.len()), (4, 1, 4));
        let annas = app.latest(&anna).await;

        let mut hidings = Vec::new();
        for (asset, left) in [(red[2], 2), (red[0], 1), (red[1], 0)] {
            let (before, hiding) = (app.latest(&ben).await, Uuid::now_v7());
            let hide = json!({ "type": "hide", "assetIds": [asset] });
            assert_eq!(command_with(&app, &ben, hiding, &hide).await.status, StatusCode::OK);
            hidings.push(hiding);
            assert!(app.latest(&ben).await > before, "Ben's devices hear of it");
            ben_cursor = sync(&app, &ben, &mut ben_mirror, Some(ben_cursor), 2).await.0;
            assert_eq!(ben_mirror, everything(&app, &ben).await);
            let held = (ben_mirror.assets.len(), ben_mirror.faces.len(), ben_mirror.album_assets.len());
            assert_eq!((held, ben_mirror.stacks.len()), ((left, left, left), 0));
            let covered = !ben_mirror.people[&person.to_string()]["coverFaceId"].is_null();
            assert_eq!(covered, ben_mirror.assets.contains_key(&cover.to_string()));
        }
        assert_eq!(app.latest(&anna).await, annas, "Anna's devices do not");
        let before = app.latest(&ben).await;
        run(&app, &anna, &json!({ "type": "setCaption", "assetId": red[0], "caption": "Beach" })).await;
        assert_eq!(app.latest(&ben).await, before, "what he hides does not change for him");
        assert_eq!(rows_of(&get(&app, &ben, &format!("?after={ben_cursor}")).await.json()), Vec::<String>::new());

        for hiding in hidings {
            let before = app.latest(&ben).await;
            run(&app, &ben, &json!({ "type": "undoHide", "commandId": hiding })).await;
            assert!(app.latest(&ben).await > before);
            ben_cursor = sync(&app, &ben, &mut ben_mirror, Some(ben_cursor), 1).await.0;
            assert_eq!(ben_mirror, everything(&app, &ben).await);
        }
        assert_eq!(ben_mirror.assets[&red[0].to_string()]["caption"], "Beach", "as it is by now");
        assert_eq!((&ben_mirror.stacks, &ben_mirror.faces), (&whole.stacks, &whole.faces));
        assert_eq!((&ben_mirror.album_assets, &ben_mirror.people), (&whole.album_assets, &whole.people));

        run(&app, &anna, &json!({ "type": "setCaption", "assetId": red[0], "caption": null })).await;
        sync(&app, &anna, &mut anna_mirror, Some(anna_cursor), 2).await;
        assert_eq!(anna_mirror, everything(&app, &anna).await);
        assert!(app.latest(&anna).await > annas);
    }

    /// The kinds of rows a page holds.
    fn rows_of(page: &Value) -> Vec<String> {
        let page = page.as_object().expect("a page");
        page.iter()
            .filter(|(_, rows)| rows.as_array().is_some_and(|rows| !rows.is_empty()))
            .map(|(kind, _)| kind.clone())
            .collect()
    }

    #[tokio::test]
    async fn a_client_that_missed_photos_being_hidden_no_more_syncs_from_the_start() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photo = fresh(&app, &anna).await;
        let hiding = Uuid::now_v7();
        command_with(&app, &anna, hiding, &json!({ "type": "hide", "assetIds": [photo] })).await;
        let old = cursor(&app, &anna).await;
        run(&app, &anna, &json!({ "type": "undoHide", "commandId": hiding })).await;
        app.sql("UPDATE unhidden_assets SET created_at = 0", []).await;
        app.store().write(move |tx| Ok::<_, Error>(db::sync::prune(tx, 1)?)).await.expect("pruned");

        let response = get(&app, &anna, &format!("?after={old}")).await;

        assert_eq!((response.status, response.error()), (StatusCode::GONE, "resync_required".to_owned()));
        assert!(everything(&app, &anna).await.assets.contains_key(&photo.to_string()));
    }

    #[tokio::test]
    async fn what_users_draw_and_dismiss_reaches_every_member() {
        let app = TestApp::new();
        let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
        shared_with(&app, &anna, &[&ben]).await;
        let dir = tempfile::tempdir().expect("directory");
        let asset = photo(&app, &anna, dir.path(), &["red"]).await;
        let private = photo(&app, &anna, dir.path(), &["red"]).await;
        move_to(&app, &anna, &[asset], "shared").await;
        let (face, own, person) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let place = |left: f64| json!({ "left": left, "top": 0.25, "width": 0.125, "height": 0.25 });
        let add =
            |id: Uuid, asset: Uuid| json!({ "type": "addFace", "faceId": id, "assetId": asset, "place": place(0.5) });
        let (mut mirror, mut undone) = (Mirror::default(), Value::Null);
        let mut cursor = sync(&app, &ben, &mut mirror, None, 1000).await.0;

        for (body, expected) in [
            (Some(add(own, private)), json!(null)),
            (Some(add(face, asset)), json!([0.5, null])),
            (
                Some(json!({ "type": "createPerson", "personId": person, "name": "Rosa",
                    "faces": { "by": "ids", "faceIds": [face] } })),
                json!([0.5, person]),
            ),
            (Some(json!({ "type": "moveFace", "faceId": face, "place": place(0.625) })), json!([0.625, person])),
            (None, json!([0.5, person])),
            (Some(json!({ "type": "dismissFace", "faceId": face })), json!(null)),
            (None, json!([0.5, person])),
        ] {
            let body = body.unwrap_or_else(|| json!({ "type": "undoPeopleEdit", "commandId": undone }));
            let applied = command(&app, &anna, &body).await;
            assert_eq!(applied.status, StatusCode::OK, "{body}");
            undone = applied.json()["id"].clone();
            cursor = sync(&app, &ben, &mut mirror, Some(cursor), 1).await.0;

            let shown = mirror.faces.get(&face.to_string());
            let shown = shown.map_or(Value::Null, |face| json!([face["left"], face["personId"]]));
            assert_eq!(shown, expected, "{body}");
            assert_eq!(mirror, everything(&app, &ben).await, "{body}");
            assert!(!mirror.faces.contains_key(&own.to_string()), "Anna's own photo is hers alone");
        }
    }

    #[tokio::test]
    async fn the_rows_of_one_change_split_across_pages_arrive_once_each() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mut assets = Vec::new();
        for _ in 0..5 {
            assets.push(fresh(&app, &anna).await);
        }
        let mut after = cursor(&app, &anna).await;
        run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": assets, "favourite": true })).await;
        let seq = app.query_i64("SELECT value FROM sequence", []).await;

        let mut seen = Vec::new();
        let mut cursors = Vec::new();
        loop {
            let page = get(&app, &anna, &format!("?after={after}&limit=2")).await.json();
            seen.extend(ids(&page, "assets"));
            after = text(&page["cursor"]);
            cursors.push(after.clone());
            if page["hasMore"] == false {
                break;
            }
        }

        assert_eq!(seen.len(), 5, "{seen:?}");
        assert_eq!(seen.into_iter().collect::<BTreeSet<_>>(), assets.iter().map(Uuid::to_string).collect());
        assert_eq!(cursors.len(), 3);
        assert!(cursors[0].starts_with(&format!("{seq}.8.")), "{}", cursors[0]);
        assert_eq!(cursors[2], seq.to_string());
    }

    #[tokio::test]
    async fn a_sync_says_how_far_it_came_and_the_list_of_albums_after_it_as_far() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let mine = fresh(&app, &anna).await;
        let lake = album(&app, &anna, "Lake", &[mine]).await;
        let remove = json!({ "type": "removeFromAlbum", "albumId": lake, "assetIds": [mine] });
        let sent = command(&app, &anna, &remove).await.json()["seq"].clone();
        assert_eq!(sent, app.query_i64("SELECT value FROM sequence", []).await);

        let mut page = get(&app, &anna, "?limit=1").await.json();
        while page["hasMore"] == true {
            page = get(&app, &anna, &format!("?limit=1&after={}", text(&page["cursor"]))).await.json();
        }
        let list = app.send(request(Method::GET, "/api/albums").session(&anna).empty()).await.json();

        assert_eq!((&page["seq"], &list[0]["asOf"]), (&sent, &sent));
        assert_eq!(list[0]["assetCount"], 0);
    }

    #[tokio::test]
    async fn tombstones_name_what_disappeared() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let library = app.query_text("SELECT id FROM libraries WHERE kind = 'shared'").await;
        let (kept, removed) = (fresh(&app, &anna).await, fresh(&app, &anna).await);
        let burst = [fresh(&app, &anna).await, fresh(&app, &anna).await];
        for id in burst {
            app.sql(
                "UPDATE assets SET burst_id = 'b', captured_local = 0, captured_nanos = 0, capture_source = 'local' \
                 WHERE id = ?1",
                [id.to_string()],
            )
            .await;
        }
        let personal = app.query_text("SELECT library_id FROM assets LIMIT 1").await;
        app.store()
            .write(move |tx| Ok::<_, Error>(db::stacks::restack_burst(tx, personal.parse().expect("id"), "b", 0)?))
            .await
            .expect("stacked");
        let stack = app.query_text("SELECT id FROM stacks").await;
        let holiday = album(&app, &anna, "Holiday", &[kept, removed]).await;
        let gone = album(&app, &anna, "Gone", &[]).await;
        let (anna_cursor, ben_cursor) = (cursor(&app, &anna).await, cursor(&app, &ben).await);

        run(&app, &anna, &json!({ "type": "removeFromAlbum", "albumId": holiday, "assetIds": [kept] })).await;
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": gone })).await;
        delete(&app, &anna, &[removed, burst[0]]).await;
        assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);

        let anna_page = get(&app, &anna, &format!("?after={anna_cursor}")).await.json();
        let ben_page = get(&app, &ben, &format!("?after={ben_cursor}")).await.json();

        let tombstones: BTreeSet<String> =
            anna_page["tombstones"].as_array().expect("tombstones").iter().map(Value::to_string).collect();
        let expected = [
            json!({ "kind": "albumAsset", "albumId": holiday, "assetId": kept }),
            json!({ "kind": "album", "id": gone }),
            json!({ "kind": "asset", "id": removed }),
            json!({ "kind": "asset", "id": burst[0] }),
            json!({ "kind": "stack", "id": stack }),
        ];
        assert_eq!(tombstones, expected.iter().map(Value::to_string).collect());
        assert_eq!(ben_page["tombstones"], json!([{ "kind": "library", "id": library }]));
        assert_eq!(anna_page["libraries"].as_array().expect("libraries").len(), 1, "the shared library lost a member");
    }

    #[tokio::test]
    async fn a_user_never_sees_the_personal_rows_of_another() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let photo = fresh(&app, &anna).await;
        let holiday = album(&app, &anna, "Holiday", &[photo]).await;
        let first = get(&app, &ben, "").await.json();

        run(&app, &anna, &json!({ "type": "setCaption", "assetId": photo, "caption": "Mine" })).await;
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": holiday })).await;
        delete(&app, &anna, &[photo]).await;
        let later = get(&app, &ben, &format!("?after={}", text(&first["cursor"]))).await.json();

        assert_eq!(ids(&first, "users").len(), 2, "names of every user");
        assert_eq!(
            ids(&first, "libraries"),
            [app.query_text("SELECT id FROM libraries WHERE owner_id = (SELECT id FROM users WHERE username = 'ben')")
                .await]
        );
        for page in [&first, &later] {
            for field in ["stacks", "assets", "albums", "albumAssets", "people", "faces", "tombstones"] {
                assert_eq!(page[field], json!([]), "{field}");
            }
        }
    }

    #[tokio::test]
    async fn joining_a_library_sends_what_it_held_before() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        assert_eq!(create_shared(&app, &anna, "Family").await.status, StatusCode::CREATED);
        let (staying, leaving) = (fresh(&app, &anna).await, fresh(&app, &anna).await);
        assert_eq!(move_to(&app, &anna, &[staying, leaving], "shared").await.status, StatusCode::NO_CONTENT);
        assert_eq!(move_to(&app, &anna, &[leaving], "personal").await.status, StatusCode::NO_CONTENT);
        let after = cursor(&app, &ben).await;

        let invitation = text(&invite(&app, &anna, &ben.id).await.json()["id"]);
        assert_eq!(answer(&app, &ben, &invitation, "accept").await.status, StatusCode::OK);
        let page = get(&app, &ben, &format!("?after={after}")).await.json();

        assert_eq!(ids(&page, "assets"), [staying.to_string()]);
        assert_eq!(page["assets"][0]["resources"].as_array().expect("resources").len(), 1);
        assert_eq!(page["libraries"][0]["name"], "Family");
        assert_eq!(page["tombstones"], json!([]), "what left before ben joined is not his to forget");
    }

    #[tokio::test]
    async fn trashed_assets_come_with_who_trashed_them_and_the_trash_days() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let photo = fresh(&app, &anna).await;
        run(&app, &anna, &json!({ "type": "trash", "assetIds": [photo] })).await;

        let page = get(&app, &anna, "").await.json();

        assert_eq!(page["assets"][0]["trashedBy"], json!(anna.id));
        assert!(page["assets"][0]["trashedAt"].is_string());
        assert_eq!(page["trashDays"], 30);
    }

    #[tokio::test]
    async fn a_cursor_past_pruned_tombstones_or_ahead_of_the_server_must_resync() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let old = cursor(&app, &anna).await;
        let gone = album(&app, &anna, "Gone", &[]).await;
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": gone })).await;
        app.sql("UPDATE album_deletions SET created_at = 0", []).await;
        let before = db::now() - 90 * DAY;
        app.store().write(move |tx| Ok::<_, Error>(db::sync::prune(tx, before)?)).await.expect("pruned");
        let current = cursor(&app, &anna).await;
        let seq = app.query_i64("SELECT value FROM sequence", []).await;

        for after in [old.clone(), format!("{current}.8.{}.{old}", Uuid::now_v7()), (seq + 1).to_string()] {
            let response = get(&app, &anna, &format!("?after={after}")).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::GONE, "resync_required".to_owned()),
                "{after}"
            );
        }
        assert_eq!(get(&app, &anna, &format!("?after={current}")).await.status, StatusCode::OK);
        assert_eq!(get(&app, &anna, "").await.status, StatusCode::OK, "a first sync starts after the horizon");
    }

    #[tokio::test]
    async fn malformed_cursors_and_limits_are_refused() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;

        for query in [
            "?after=x",
            "?after=",
            "?after=-1",
            "?after=1.2",
            "?after=1.15.ab.1",
            "?after=1.8.AB.1",
            "?after=1.8..1",
            "?limit=0",
            "?limit=1001",
            "?limit=x",
            "?other=1",
        ] {
            let response = get(&app, &anna, query).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{query}"
            );
        }
    }
}
