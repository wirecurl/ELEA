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
    state.change(move |tx| db::duplicates::dismiss(tx, auth.user, id, now)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::commands::tests::shown;
    use crate::api::libraries::tests::leave;
    use crate::api::people::tests::photos;
    use crate::api::{asset, command, move_to, shared_with};
    use crate::jobs::contents::tests::{sorted, traits_of};
    use crate::jobs::faces::tests::recognised;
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
               captured_offset = 7200, capture_source = 'offset', thumbhash = x'0102', latitude = 47.5, longitude = 7.5, \
               location_fixed = 1, created_at = 1714600000 \
             WHERE id = ?1",
            [small.to_string()],
        )
        .await;
        app.sql(
            "UPDATE resources SET original_filename = 'IMG_0001.JPG', metadata = ?1 WHERE asset_id = ?2",
            (
                json!({
                    "File:MIMEType": "image/jpeg",
                    "IFD0:Make": "Apple",
                    "IFD0:Model": "iPhone 15 Pro",
                    "ExifIFD:LensModel": "back camera",
                    "ExifIFD:ISO": 64,
                    "ExifIFD:FNumber": 1.78,
                    "ExifIFD:ExposureTime": 0.01,
                })
                .to_string(),
                small.to_string(),
            ),
        )
        .await;
        let album = Uuid::now_v7();
        command(&app, &anna, &json!({ "type": "createAlbum", "albumId": album, "name": "Trip" })).await;
        command(&app, &anna, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [small] })).await;
        command(&app, &anna, &json!({ "type": "setRating", "assetIds": [small], "rating": 4 })).await;
        let words = json!({ "type": "changeKeywords", "assetIds": [small], "add": ["Zoo", "am See"] });
        command(&app, &anna, &words).await;
        let id = group(&app, "similar", &[small, large]).await;
        let resource = shown(&app, &anna, small).await["primaryResourceId"].clone();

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
                "contributor": { "id": anna.id, "name": "anna" },
                "createdAt": "2024-05-01T21:46:40Z",
                "kind": "image",
                "filename": "IMG_0001.JPG",
                "width": 1600,
                "height": 1200,
                "durationMs": null,
                "mimeType": "image/jpeg",
                "codec": null,
                "raw": false,
                "size": 300_000,
                "metadataTags": 7,
                "capture": { "local": "2024-05-01T12:00:00.000000000", "offsetSeconds": 7200, "source": "offset" },
                "camera": { "make": "Apple", "model": "iPhone 15 Pro", "lens": "back camera" },
                "exposure": { "iso": 64, "fNumber": 1.78, "exposureTime": 0.01, "focalLength": null },
                "location": { "latitude": 47.5, "longitude": 7.5, "altitude": null },
                "place": null,
                "edited": false,
                "caption": "Lake",
                "favourite": true,
                "rating": 4,
                "keywords": ["am See", "Zoo"],
                "albumCount": 1,
                "livePhoto": false,
                "stackId": null,
                "shown": { "resourceId": resource, "mimeType": "image/jpeg", "width": 1600, "height": 1200 },
                "thumbhash": "AQI=",
            })
        );
        let large = &group["assets"][0];
        assert_eq!(
            (&large["camera"], &large["exposure"], &large["location"], &large["metadataTags"], &large["filename"]),
            (&json!(null), &json!(null), &json!(null), &json!(0), &json!(null)),
            "an empty metadata object tells nothing"
        );
        assert_eq!((&large["rating"], &large["keywords"]), (&json!(null), &json!([])));
    }

    #[tokio::test]
    async fn a_member_tells_the_file_it_shows_and_whether_it_is_a_live_photo_in_a_stack() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (edited, plain) = (asset(&app, &anna).await, asset(&app, &anna).await);
        file(&app, edited, 300_000, "image/jpeg", (1600, 1200)).await;
        file(&app, plain, 300_000, "image/jpeg", (1600, 1200)).await;
        let (edit, motion) = (Uuid::now_v7(), Uuid::now_v7());
        app.sql(
            "INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 9, 0), (?2, 9, 0)",
            ["e".repeat(64), "f".repeat(64)],
        )
        .await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, mime_type, \
               width, height, created_at) \
             VALUES (?1, ?3, ?4, 'full_size_photo', '{}', 1, 'image', 'image/png', 1200, 900, 0), \
               (?2, ?3, ?5, 'paired_video', '{}', 1, 'video', 'video/quicktime', 1200, 900, 0)",
            (edit.to_string(), motion.to_string(), edited.to_string(), "e".repeat(64), "f".repeat(64)),
        )
        .await;
        let stack = Uuid::now_v7();
        app.sql(
            "INSERT INTO stacks (id, library_id, kind, burst_id, key_asset_id, created_at, seq) \
             SELECT ?1, library_id, 'burst', 'b', id, 0, 1 FROM assets WHERE id = ?2",
            (stack.to_string(), edited.to_string()),
        )
        .await;
        app.sql("UPDATE assets SET stack_id = ?1 WHERE id = ?2", (stack.to_string(), edited.to_string())).await;
        app.sql(
            "UPDATE resources SET metadata = ?1 WHERE asset_id = ?2",
            (
                json!({ "File:MIMEType": "image/jpeg", "Composite:GPSLatitude": 47.5, "Composite:GPSLongitude": 7.5 })
                    .to_string(),
                plain.to_string(),
            ),
        )
        .await;
        group(&app, "similar", &[edited, plain]).await;

        let page = duplicates(&app, &anna).await;
        let assets = page["groups"][0]["assets"].as_array().expect("assets");
        let member = |id: Uuid| assets.iter().find(|asset| asset["id"] == json!(id)).expect("member");

        let edited = member(edited);
        assert_eq!(
            edited["shown"],
            json!({ "resourceId": edit, "mimeType": "image/png", "width": 1200, "height": 900 })
        );
        assert_eq!((&edited["livePhoto"], &edited["stackId"]), (&json!(true), &json!(stack)));
        assert_eq!((&edited["width"], &edited["mimeType"]), (&json!(1600), &json!("image/jpeg")), "the primary file's");
        let plain = member(plain);
        assert_eq!((&plain["livePhoto"], &plain["stackId"]), (&json!(false), &json!(null)));
        assert_eq!(plain["location"], json!({ "latitude": 47.5, "longitude": 7.5, "altitude": null }), "from the GPS");

        app.sql(
            "UPDATE assets SET latitude = 10.0, longitude = 20.0, location_fixed = 1 WHERE id = ?1",
            [plain["id"].as_str().expect("id").to_owned()],
        )
        .await;
        let page = duplicates(&app, &anna).await;
        let stored = page["groups"][0]["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .find(|asset| asset["id"] == plain["id"])
            .expect("member")
            .clone();
        assert_eq!(
            stored["location"],
            json!({ "latitude": 10.0, "longitude": 20.0, "altitude": null }),
            "a stored one wins"
        );
        assert_eq!(stored["place"], json!(null), "not looked up yet");

        app.sql(
            "INSERT INTO places (id, city, region, country, latitude, longitude) \
             VALUES (2661604, 'Basel', 'Basel-City', 'CH', 47.56, 7.57)",
            [],
        )
        .await;
        app.sql(
            "UPDATE assets SET place_id = 2661604, place_checked = 1 WHERE id = ?1",
            [stored["id"].as_str().expect("id").to_owned()],
        )
        .await;
        let page = duplicates(&app, &anna).await;
        let places: Vec<&Value> =
            page["groups"][0]["assets"].as_array().expect("assets").iter().map(|asset| &asset["place"]).collect();
        assert_eq!(
            places
                .iter()
                .filter(|place| **place
                    == &json!({
                        "id": 2_661_604,
                        "city": "Basel",
                        "region": "Basel-City",
                        "countryCode": "CH",
                        "latitude": 47.56,
                        "longitude": 7.57,
                    }))
                .count(),
            1,
            "only the member taken there names the place"
        );
    }

    #[tokio::test]
    async fn a_member_counts_only_the_viewers_own_albums() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let pair = [asset(&app, &anna).await, asset(&app, &anna).await];
        move_to(&app, &anna, &pair, "shared").await;
        let album = Uuid::now_v7();
        command(&app, &ben, &json!({ "type": "createAlbum", "albumId": album, "name": "Ben's" })).await;
        command(&app, &ben, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [pair[0]] })).await;
        group(&app, "similar", &pair).await;

        let counts = |page: Value| -> Vec<(Value, Value)> {
            page["groups"][0]["assets"]
                .as_array()
                .expect("assets")
                .iter()
                .map(|asset| (asset["albumCount"].clone(), asset["contributor"]["name"].clone()))
                .collect()
        };

        let annas = counts(duplicates(&app, &anna).await);
        let bens = counts(duplicates(&app, &ben).await);
        assert!(annas.iter().all(|(albums, contributor)| albums == &json!(0) && contributor == "anna"), "{annas:?}");
        assert_eq!(bens.iter().filter(|(albums, _)| albums == &json!(1)).count(), 1, "{bens:?}");
        assert!(bens.iter().all(|(_, contributor)| contributor == "anna"));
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

    #[tokio::test]
    async fn every_member_hears_of_a_dismissal_and_nobody_else_does() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let cleo = app.sign_up("cleo", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let pair = [asset(&app, &anna).await, asset(&app, &anna).await];
        move_to(&app, &anna, &pair, "shared").await;
        let id = group(&app, "similar", &pair).await;
        let cleos = app.latest(&cleo).await;
        let current = "SELECT value FROM sequence";

        assert_eq!(dismiss(&app, &anna, id).await, (StatusCode::NO_CONTENT, None));
        let dismissed = app.query_i64(current, []).await;
        assert_eq!(app.latest(&ben).await, dismissed);
        assert_eq!(*app.state().changes().borrow(), dismissed);
        assert_eq!(app.latest(&cleo).await, cleos);

        assert_eq!(dismiss(&app, &ben, id).await, (StatusCode::NO_CONTENT, None));
        assert_eq!(app.query_i64(current, []).await, dismissed, "dismissing again changes nothing");
    }

    async fn merge(app: &TestApp, session: &Session, merge: Value) -> (StatusCode, Option<String>) {
        let mut merge = merge;
        merge["type"] = json!("mergeDuplicates");
        let response = command(app, session, &merge).await;
        let error = (response.status != StatusCode::OK).then(|| response.error());
        (response.status, error)
    }

    async fn in_album(app: &TestApp, album: Uuid, asset: Uuid) -> bool {
        let sql = "SELECT count(*) FROM album_assets WHERE album_id = ?1 AND asset_id = ?2";
        app.query_i64(sql, [album.to_string(), asset.to_string()]).await == 1
    }

    async fn album(app: &TestApp, session: &Session, assets: &[Uuid]) -> Uuid {
        let album = Uuid::now_v7();
        command(app, session, &json!({ "type": "createAlbum", "albumId": album, "name": "Trip" })).await;
        command(app, session, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": assets })).await;
        album
    }

    #[tokio::test]
    async fn a_merge_keeps_the_best_asset_with_what_the_others_add_and_trashes_them() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (best, small, other) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        file(&app, best, 2_000_000, "image/heic", (4032, 3024)).await;
        file(&app, small, 300_000, "image/jpeg", (1600, 1200)).await;
        app.sql(
            "UPDATE assets SET caption = 'Lake', favourite = 1, captured_local = 1714564800, captured_nanos = 0, \
               captured_offset = 7200, capture_source = 'offset', latitude = 47.5, longitude = 7.5, altitude = 260.0, \
               location_fixed = 1 \
             WHERE id = ?1",
            [small.to_string()],
        )
        .await;
        let (trip, hike) = (album(&app, &anna, &[small]).await, album(&app, &anna, &[other]).await);
        let id = group(&app, "similar", &[best, small, other]).await;

        assert_eq!(
            merge(&app, &anna, json!({ "groupId": id, "assetIds": [other, small, best] })).await.0,
            StatusCode::OK
        );

        let kept = shown(&app, &anna, best).await;
        assert_eq!(
            (&kept["caption"], &kept["favourite"], &kept["trashedAt"]),
            (&json!("Lake"), &json!(true), &json!(null))
        );
        assert_eq!(
            kept["capture"],
            json!({ "local": "2024-05-01T12:00:00.000000000", "offsetSeconds": 7200, "source": "offset" })
        );
        assert_eq!(kept["location"], json!({ "latitude": 47.5, "longitude": 7.5, "altitude": 260.0 }));
        let lookup = "SELECT count(*) FROM assets a JOIN jobs j ON j.kind = 'find_places' \
                      WHERE a.id = ?1 AND a.place_checked = 0";
        assert_eq!(app.query_i64(lookup, [best.to_string()]).await, 1, "the location's place is looked up");
        assert!(in_album(&app, trip, best).await && in_album(&app, hike, best).await);
        for trashed in [small, other] {
            assert_ne!(shown(&app, &anna, trashed).await["trashedAt"], json!(null));
        }
        let merged = "SELECT count(*) FROM duplicate_groups WHERE status = 'merged' AND resolved_by = ?1";
        assert_eq!(app.query_i64(merged, [anna.id.clone()]).await, 1);
        assert_eq!(duplicates(&app, &anna).await["groups"], json!([]));

        app.store()
            .write(move |tx| Ok::<_, crate::error::Error>(crate::db::assets::refresh(tx, best).map(drop)?))
            .await
            .expect("refreshed");
        assert_eq!(shown(&app, &anna, best).await["capture"]["source"], "offset", "the files do not undo the time");
        command(&app, &anna, &json!({ "type": "restore", "assetIds": [small] })).await;
        assert_eq!(shown(&app, &anna, small).await["trashedAt"], json!(null));
        assert_eq!(shown(&app, &anna, best).await["caption"], "Lake", "what the kept asset took over stays");
        assert!(in_album(&app, trip, small).await);
    }

    #[tokio::test]
    async fn a_merge_keeps_what_users_said_the_photos_show() {
        let app = TestApp::new();
        app.install_models();
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let (copy, kept) = (sorted(&app, &anna, dir.path(), "red").await, sorted(&app, &anna, dir.path(), "red").await);
        for (asset, content, belongs) in
            [(copy, "document", false), (copy, "handwriting", true), (copy, "receipt", true), (kept, "receipt", false)]
        {
            let said = json!({ "type": "setContent", "assetIds": [asset], "content": content, "belongs": belongs });
            assert_eq!(command(&app, &anna, &said).await.status, StatusCode::OK);
        }
        file(&app, kept, 2_000_000, "image/heic", (4032, 3024)).await;
        let id = group(&app, "similar", &[copy, kept]).await;

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [copy, kept] })).await.0, StatusCode::OK);

        assert_eq!(traits_of(&app, kept).await, "handwriting", "what was said about itself counts first");
    }

    #[tokio::test]
    async fn a_merge_keeps_who_users_said_the_faces_are() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let copy = photos(&app, &anna, dir.path(), &["red", "lime"], 1).await[0];
        let kept = photos(&app, &anna, dir.path(), &["red", "lime"], 1).await[0];
        let faces = shown(&app, &anna, copy).await["faces"].clone();
        let person = Uuid::now_v7();
        let named = json!({ "type": "createPerson", "personId": person, "name": "Anna",
            "faces": { "by": "ids", "faceIds": [faces[0]["id"]] } });
        assert_eq!(command(&app, &anna, &named).await.status, StatusCode::OK);
        let anna_face = "SELECT count(*) FROM faces WHERE asset_id = ?1 AND person_id = ?2 AND by_hand = 1";
        assert_eq!(app.query_i64(anna_face, [kept.to_string(), person.to_string()]).await, 0);
        file(&app, kept, 2_000_000, "image/heic", (4032, 3024)).await;
        let id = group(&app, "similar", &[copy, kept]).await;

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [copy, kept] })).await.0, StatusCode::OK);

        assert_eq!(app.query_i64(anna_face, [kept.to_string(), person.to_string()]).await, 1);
        let faces = shown(&app, &anna, kept).await["faces"].clone();
        assert_eq!((&faces[0]["person"]["name"], &faces[1]["person"]), (&json!("Anna"), &json!(null)));
        let cover = app.query_text("SELECT cover_face_id FROM people").await;
        assert_eq!(json!(cover), faces[0]["id"], "the copy is in the trash");
    }

    #[tokio::test]
    async fn a_merge_keeps_the_frames_users_drew_and_what_they_said_is_no_face() {
        let app = TestApp::new();
        app.turn_faces_on().await;
        let anna = app.sign_up("anna", false).await;
        let dir = tempfile::tempdir().expect("directory");
        let copy = photos(&app, &anna, dir.path(), &["red", "lime", "yellow"], 1).await[0];
        let kept = photos(&app, &anna, dir.path(), &["red", "lime", "yellow"], 1).await[0];
        let run = async |body: Value| assert_eq!(command(&app, &anna, &body).await.status, StatusCode::OK, "{body}");
        let add = |face: Uuid, asset: Uuid, place: &Value| json!({ "type": "addFace", "faceId": face, "assetId": asset, "place": place });
        let name = |face: &Value, name: &str| {
            json!({ "type": "createPerson", "personId": Uuid::now_v7(), "name": name,
            "faces": { "by": "ids", "faceIds": [face] } })
        };
        let faces = shown(&app, &anna, copy).await["faces"].clone();
        let own = shown(&app, &anna, kept).await["faces"].clone();
        for face in [&faces[0], &faces[1]] {
            run(json!({ "type": "dismissFace", "faceId": face["id"] })).await;
        }
        run(name(&own[1]["id"], "Lea")).await;
        let (ben, carl, nobody) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        run(add(ben, copy, &json!({ "left": 0.7, "top": 0.1, "width": 0.1, "height": 0.2 }))).await;
        run(name(&json!(ben), "Ben")).await;
        run(add(nobody, copy, &json!({ "left": 0.85, "top": 0.1, "width": 0.1, "height": 0.2 }))).await;
        // The whole head around the third face, which the kept photo shows as well.
        let (left, width) = (faces[2]["left"].as_f64().expect("left"), faces[2]["width"].as_f64().expect("width"));
        let head = json!({ "left": left - width * 0.2, "top": 0.2, "width": width * 1.4, "height": 0.42 });
        run(add(carl, copy, &head)).await;
        run(name(&json!(carl), "Carl")).await;
        file(&app, kept, 2_000_000, "image/heic", (4032, 3024)).await;
        let id = group(&app, "similar", &[copy, kept]).await;

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [copy, kept] })).await.0, StatusCode::OK);

        let after = shown(&app, &anna, kept).await["faces"].clone();
        let after: Vec<(&Value, &Value)> =
            after.as_array().expect("faces").iter().map(|face| (&face["person"]["name"], &face["drawn"])).collect();
        assert_eq!(
            after,
            [
                (&json!("Lea"), &json!(false)),
                (&json!("Carl"), &json!(false)),
                (&json!("Ben"), &json!(true)),
                (&json!(null), &json!(true))
            ],
            "the red face goes, and what was said about the kept photo stays"
        );
        app.sql("DELETE FROM face_scans", []).await;
        recognised(&app).await;
        assert_eq!(shown(&app, &anna, kept).await["faces"].as_array().map(Vec::len), Some(4), "nor is it found again");
    }

    #[tokio::test]
    async fn a_merge_prefers_a_corrected_location_and_respects_the_one_of_the_kept_asset() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let gps = |latitude: f64| json!({ "File:MIMEType": "image/jpeg", "Composite:GPSLatitude": latitude, "Composite:GPSLongitude": 7.5 });
        let in_file = json!({ "latitude": 1.0, "longitude": 7.5, "altitude": null });
        let corrected = json!({ "latitude": 3.0, "longitude": 4.0, "altitude": null });
        let locate = |id| json!({ "type": "setLocation", "assetIds": [id], "latitude": 3, "longitude": 4 });
        let remove = |id| json!({ "type": "removeLocation", "assetIds": [id] });
        for (keep, other, taken) in [
            (None, None, &in_file),
            (None, Some(locate as fn(Uuid) -> serde_json::Value), &corrected),
            (None, Some(remove as fn(Uuid) -> serde_json::Value), &in_file),
            (
                Some(remove as fn(Uuid) -> serde_json::Value),
                Some(locate as fn(Uuid) -> serde_json::Value),
                &json!(null),
            ),
            (Some(locate as fn(Uuid) -> serde_json::Value), Some(remove as fn(Uuid) -> serde_json::Value), &corrected),
        ] {
            let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
            for (id, latitude, change) in [(first, 1.0, keep), (second, 2.0, other)] {
                app.sql(
                    "UPDATE resources SET metadata = ?1 WHERE asset_id = ?2",
                    [gps(latitude).to_string(), id.to_string()],
                )
                .await;
                if let Some(change) = change {
                    assert_eq!(command(&app, &anna, &change(id)).await.status, StatusCode::OK);
                }
            }
            let id = group(&app, "similar", &[first, second]).await;

            let request = json!({ "groupId": id, "assetIds": [first, second], "keepAssetId": first });
            assert_eq!(merge(&app, &anna, request).await.0, StatusCode::OK);

            assert_eq!(shown(&app, &anna, first).await["location"], *taken);
        }
    }

    #[tokio::test]
    async fn a_correction_is_not_undone_after_a_merge_replaced_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
        let time = |id: Uuid, day: u8| json!({ "type": "setCaptureTime", "assetIds": [id], "local": format!("2024-05-0{day}T00:00:00.000000000") });
        let correction = command(&app, &anna, &time(first, 1)).await.json()["id"].clone();
        command(&app, &anna, &time(second, 2)).await;
        let id = group(&app, "similar", &[first, second]).await;
        let request =
            json!({ "groupId": id, "assetIds": [first, second], "keepAssetId": first, "captureFrom": second });
        assert_eq!(merge(&app, &anna, request).await.0, StatusCode::OK);

        let undo = command(&app, &anna, &json!({ "type": "undoCorrection", "commandId": correction })).await;

        assert_eq!((undo.status, undo.error()), (StatusCode::NOT_FOUND, "correction_not_found".to_owned()));
        assert_eq!(shown(&app, &anna, first).await["capture"]["local"], "2024-05-02T00:00:00.000000000");
    }

    #[tokio::test]
    async fn differing_captions_and_times_are_merged_only_with_a_choice() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let (first, second, third) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        for (asset, caption, local) in [(first, Some("Lake"), 1000), (second, Some("Sea"), 1000), (third, None, 2000)] {
            app.sql(
                "UPDATE assets SET caption = ?1, captured_local = ?2, captured_nanos = 0, capture_source = 'local' \
                 WHERE id = ?3",
                (caption, local, asset.to_string()),
            )
            .await;
        }
        let id = group(&app, "similar", &[first, second, third]).await;
        let assets = json!([first, second, third]);
        let refused = |code: &str| (StatusCode::CONFLICT, Some(code.to_owned()));
        let invalid = (StatusCode::BAD_REQUEST, Some("invalid_request".to_owned()));

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": assets })).await, refused("caption_conflict"));
        let with_caption = json!({ "groupId": id, "assetIds": assets, "captionFrom": second });
        assert_eq!(merge(&app, &anna, with_caption).await, refused("capture_conflict"));
        let without_caption = json!({ "groupId": id, "assetIds": assets, "captionFrom": third, "captureFrom": third });
        assert_eq!(merge(&app, &anna, without_caption).await, invalid);
        let stranger =
            json!({ "groupId": id, "assetIds": assets, "captionFrom": second, "captureFrom": Uuid::now_v7() });
        assert_eq!(merge(&app, &anna, stranger).await, invalid);
        assert_eq!(shown(&app, &anna, second).await["trashedAt"], json!(null), "a refused merge changes nothing");

        let chosen = json!({ "groupId": id, "assetIds": assets, "keepAssetId": first, "captionFrom": second, "captureFrom": third });
        assert_eq!(merge(&app, &anna, chosen).await.0, StatusCode::OK);
        let kept = shown(&app, &anna, first).await;
        assert_eq!(
            (&kept["caption"], &kept["capture"]["local"]),
            (&json!("Sea"), &json!("1970-01-01T00:33:20.000000000"))
        );
    }

    #[tokio::test]
    async fn a_merge_is_refused_when_the_group_is_not_the_one_reviewed() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let (first, second, third) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        let id = group(&app, "similar", &[first, second, third]).await;
        let not_found = (StatusCode::NOT_FOUND, Some("duplicate_group_not_found".to_owned()));
        let changed = (StatusCode::CONFLICT, Some("duplicates_changed".to_owned()));

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [first, second] })).await, changed);
        let more = json!({ "groupId": id, "assetIds": [first, second, third, Uuid::now_v7()] });
        assert_eq!(merge(&app, &anna, more).await, changed);
        let all = json!({ "groupId": id, "assetIds": [first, second, third] });
        assert_eq!(merge(&app, &ben, all.clone()).await, not_found, "not shown to ben");
        let stranger = json!({ "groupId": id, "assetIds": [first, second, third], "keepAssetId": Uuid::now_v7() });
        assert_eq!(merge(&app, &anna, stranger).await, (StatusCode::BAD_REQUEST, Some("invalid_request".to_owned())));
        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [] })).await.0, StatusCode::BAD_REQUEST);

        command(&app, &anna, &json!({ "type": "trash", "assetIds": [third] })).await;
        assert_eq!(merge(&app, &anna, all).await, changed, "one went to the trash");
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [second] })).await;
        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [first] })).await, not_found, "one left");
        command(&app, &anna, &json!({ "type": "restore", "assetIds": [second] })).await;
        let pair = json!({ "groupId": id, "assetIds": [first, second] });
        assert_eq!(merge(&app, &anna, pair.clone()).await.0, StatusCode::OK);
        assert_eq!(merge(&app, &anna, pair).await, not_found, "merged already");
        assert!(!shown(&app, &anna, third).await["trashedAt"].is_null());
        assert_eq!(dismiss(&app, &anna, id).await, not_found);
    }

    #[tokio::test]
    async fn a_personal_copy_is_merged_into_the_shared_asset_for_everyone() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (shared, copy) = (asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[shared], "shared").await;
        command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [copy], "favourite": true })).await;
        let annas = album(&app, &anna, &[copy]).await;
        let id = group(&app, "personal_copy", &[copy, shared]).await;
        let assets = json!([copy, shared]);

        let personal = json!({ "groupId": id, "assetIds": assets, "keepAssetId": copy });
        assert_eq!(merge(&app, &anna, personal).await, (StatusCode::BAD_REQUEST, Some("invalid_request".to_owned())));
        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": assets })).await.0, StatusCode::OK);

        assert_eq!(shown(&app, &ben, shared).await["favourite"], true);
        assert!(in_album(&app, annas, shared).await);
        assert_ne!(shown(&app, &anna, copy).await["trashedAt"], json!(null));
    }

    #[tokio::test]
    async fn merging_in_the_shared_library_extends_the_albums_of_every_member() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (best, other) = (asset(&app, &anna).await, asset(&app, &anna).await);
        file(&app, best, 2_000_000, "image/jpeg", (4032, 3024)).await;
        app.sql(
            "UPDATE assets SET captured_local = 1000, captured_nanos = 0, capture_source = 'local', latitude = 47.5, \
               longitude = 7.5, location_fixed = 1 WHERE id = ?1",
            [other.to_string()],
        )
        .await;
        move_to(&app, &anna, &[best, other], "shared").await;
        let bens = album(&app, &ben, &[other]).await;
        let id = group(&app, "similar", &[best, other]).await;

        assert_eq!(merge(&app, &anna, json!({ "groupId": id, "assetIds": [best, other] })).await.0, StatusCode::OK);

        assert!(in_album(&app, bens, best).await);
        assert!(!shown(&app, &ben, other).await["trashedAt"].is_null());
        assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
        let copied = "SELECT count(*) FROM assets a JOIN libraries l ON l.id = a.library_id AND l.owner_id = ?1 \
                      WHERE a.latitude = 47.5 AND a.capture_fixed = 1 AND a.captured_local = 1000";
        assert_eq!(app.query_i64(copied, [ben.id.clone()]).await, 1, "ben's copy keeps what the merge took over");
    }
}
