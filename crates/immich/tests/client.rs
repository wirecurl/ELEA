use elea_immich::{Access, ApiKey, AssetChanges, AssetKind, BucketFilter, Client, Error, MediaSize, Visibility};
use jiff::civil::date;
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const ASSET: &str = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d";
const ALBUM: &str = "1c7d0b4f-9a3e-4b82-8d66-2f3a4b5c6d7e";

fn client(server: &MockServer, access: Access) -> Client {
    let base = elea_immich::parse_server_address(&server.uri()).expect("mock address");
    Client::new(base, ApiKey::new("test-key").expect("key"), access).expect("client")
}

fn bucket_body() -> serde_json::Value {
    json!({
        "id": [ASSET, "2d8e1c5a-0b4f-4c93-9e77-3a4b5c6d7e8f"],
        "ownerId": ["o", "o"],
        "fileCreatedAt": ["2026-11-25T23:30:00", "2026-11-24T08:00:00.5"],
        "localOffsetHours": [1, -5.5],
        "createdAt": ["2026-11-26T08:00:00.781825", "2026-11-24T09:00:00"],
        "ratio": [0.75, null],
        "thumbhash": ["AAAA", null],
        "isImage": [true, false],
        "duration": [null, 7189],
        "isFavorite": [true, false],
        "isTrashed": [false, false],
        "visibility": ["timeline", "something-new"],
        "livePhotoVideoId": [null, null],
        "status": ["active", "active"],
        "city": ["Esslingen", null],
        "country": ["Germany", null],
        "latitude": [48.74, null],
        "longitude": [9.31, null]
    })
}

#[tokio::test]
async fn sends_the_api_key_and_parses_a_month() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/timeline/bucket"))
        .and(header("x-api-key", "test-key"))
        .and(query_param("timeBucket", "2026-11-01"))
        .and(query_param("withCoordinates", "true"))
        .and(query_param("visibility", "timeline"))
        .respond_with(ResponseTemplate::new(200).set_body_json(bucket_body()))
        .expect(1)
        .mount(&server)
        .await;

    let filter = BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() };
    let assets = client(&server, Access::ReadOnly).time_bucket(&filter, date(2026, 11, 1)).await.expect("bucket");

    assert_eq!(assets.len(), 2);
    let first = &assets[0];
    assert_eq!(first.id, ASSET);
    assert_eq!(first.taken_at.to_string(), "2026-11-25T23:30:00Z");
    assert_eq!(first.utc_offset_seconds, 3600);
    assert_eq!(first.kind, AssetKind::Image);
    assert!(first.is_favorite);
    assert_eq!(first.city.as_deref(), Some("Esslingen"));
    let location = first.location.expect("location");
    assert!((location.latitude - 48.74).abs() < 1e-9);

    let second = &assets[1];
    assert_eq!(second.utc_offset_seconds, -19800);
    assert_eq!(second.kind, AssetKind::Video);
    assert_eq!(second.duration_ms, Some(7189));
    assert!((second.ratio - 1.0).abs() < f32::EPSILON);
    assert_eq!(second.visibility, Visibility::Unknown);
    assert!(second.location.is_none());
}

#[tokio::test]
async fn rejects_a_month_whose_columns_do_not_line_up() {
    let server = MockServer::start().await;
    let mut body = bucket_body();
    body["ratio"] = json!([0.75]);
    Mock::given(path("/api/timeline/bucket"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;

    let result = client(&server, Access::ReadOnly).time_bucket(&BucketFilter::default(), date(2026, 11, 1)).await;
    assert!(matches!(result, Err(Error::Malformed(message)) if message.contains("ratio")));
}

#[tokio::test]
async fn read_only_refuses_changes_before_sending_them() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any()).respond_with(ResponseTemplate::new(204)).expect(0).mount(&server).await;
    let client = client(&server, Access::ReadOnly);
    let ids = vec![ASSET.to_owned()];

    let changes = AssetChanges { is_favorite: Some(true), ..AssetChanges::default() };
    assert!(matches!(client.update_assets(&ids, &changes).await, Err(Error::ReadOnly)));
    assert!(matches!(client.trash_assets(&ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.delete_assets_permanently(&ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.restore_assets(&ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.empty_trash().await, Err(Error::ReadOnly)));
    assert!(matches!(client.create_album("Trip", &ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.rename_album(ALBUM, "Trip").await, Err(Error::ReadOnly)));
    assert!(matches!(client.delete_album(ALBUM).await, Err(Error::ReadOnly)));
    assert!(matches!(client.add_to_album(ALBUM, &ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.remove_from_album(ALBUM, &ids).await, Err(Error::ReadOnly)));
    assert!(matches!(client.rename_person(ALBUM, "Ada").await, Err(Error::ReadOnly)));
}

#[tokio::test]
async fn read_only_still_searches() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/search/smart"))
        .and(header("x-api-key", "test-key"))
        .and(body_json(json!({ "query": "Strand", "language": "de", "size": 250, "withDeleted": false })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "albums": { "items": [], "count": 0, "total": 0 },
            "assets": { "items": [{ "id": ASSET }, { "id": ALBUM }], "count": 2, "total": 2, "nextPage": "2" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let ids = client(&server, Access::ReadOnly).smart_search("Strand", "de").await.expect("search");
    assert_eq!(ids, [ASSET, ALBUM]);
}

#[tokio::test]
async fn sends_changes_when_writes_are_allowed() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path("/api/assets"))
        .and(body_json(json!({ "ids": [ASSET], "isFavorite": true })))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/assets"))
        .and(body_json(json!({ "ids": [ASSET], "force": false })))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = client(&server, Access::ReadWrite);
    let ids = vec![ASSET.to_owned()];
    let changes = AssetChanges { is_favorite: Some(true), ..AssetChanges::default() };
    client.update_assets(&ids, &changes).await.expect("update");
    client.trash_assets(&ids).await.expect("trash");
}

#[tokio::test]
async fn album_changes_tolerate_assets_that_are_already_there() {
    let server = MockServer::start().await;
    Mock::given(method("PUT"))
        .and(path(format!("/api/albums/{ALBUM}/assets")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": ASSET, "success": false, "error": "duplicate" }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path(format!("/api/albums/{ALBUM}/assets")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": ASSET, "success": false, "error": "no_permission" }
        ])))
        .mount(&server)
        .await;

    let client = client(&server, Access::ReadWrite);
    let ids = vec![ASSET.to_owned()];
    client.add_to_album(ALBUM, &ids).await.expect("duplicates are fine");
    assert!(client.remove_from_album(ALBUM, &ids).await.is_err());
}

#[tokio::test]
async fn maps_error_statuses() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users/me")).respond_with(ResponseTemplate::new(401)).mount(&server).await;
    Mock::given(path(format!("/api/assets/{ASSET}"))).respond_with(ResponseTemplate::new(404)).mount(&server).await;
    Mock::given(path("/api/albums"))
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({ "message": "database is down" })))
        .mount(&server)
        .await;

    let client = client(&server, Access::ReadOnly);
    assert!(matches!(client.current_user().await, Err(Error::Unauthorized)));
    assert!(matches!(client.asset(ASSET).await, Err(Error::NotFound)));
    match client.albums().await {
        Err(error @ Error::Server { status: 500, .. }) => {
            assert!(error.is_transient());
            assert!(error.to_string().contains("database is down"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn refuses_servers_older_than_supported() {
    let server = MockServer::start().await;
    Mock::given(path("/api/server/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 1, "minor": 140, "patch": 0 })))
        .mount(&server)
        .await;

    let result = client(&server, Access::ReadOnly).version().await;
    assert!(matches!(result, Err(Error::UnsupportedVersion { .. })));
}

#[tokio::test]
async fn reads_whether_the_server_keeps_a_trash() {
    let server = MockServer::start().await;
    Mock::given(path("/api/server/features"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "trash": false, "search": true })))
        .mount(&server)
        .await;

    let features = client(&server, Access::ReadOnly).features().await.expect("features");
    assert!(!features.trash);
}

#[tokio::test]
async fn refuses_features_without_the_trash() {
    let server = MockServer::start().await;
    Mock::given(path("/api/server/features"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "search": true })))
        .mount(&server)
        .await;

    let result = client(&server, Access::ReadOnly).features().await;
    assert!(matches!(result, Err(Error::Malformed(_))));
}

#[tokio::test]
async fn does_not_follow_redirects_to_another_origin() {
    let server = MockServer::start().await;
    let elsewhere = MockServer::start().await;
    Mock::given(path("/api/users/me"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", format!("{}/steal", elsewhere.uri())))
        .mount(&server)
        .await;
    Mock::given(wiremock::matchers::any()).respond_with(ResponseTemplate::new(200)).expect(0).mount(&elsewhere).await;

    let result = client(&server, Access::ReadOnly).current_user().await;
    assert!(matches!(result, Err(Error::Server { status: 302, .. })));
}

#[tokio::test]
async fn reads_every_page_of_people() {
    let server = MockServer::start().await;
    let person = |id: &str, name: &str| {
        json!({ "id": id, "name": name, "isHidden": false, "birthDate": null, "thumbnailPath": "",
                "otherPeople": [], "sharedBy": [], "sharedWith": [] })
    };
    Mock::given(path("/api/people"))
        .and(query_param("page", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "people": [person(ASSET, "Ada")], "hasNextPage": true, "hidden": 0, "total": 2
        })))
        .mount(&server)
        .await;
    Mock::given(path("/api/people"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "people": [person(ALBUM, "Grace")], "hasNextPage": false, "hidden": 0, "total": 2
        })))
        .mount(&server)
        .await;

    let people = client(&server, Access::ReadOnly).people().await.expect("people");
    let names: Vec<_> = people.iter().map(|person| person.name.as_str()).collect();
    assert_eq!(names, ["Ada", "Grace"]);
}

#[tokio::test]
async fn refuses_ids_that_are_not_uuids_without_sending() {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::any()).respond_with(ResponseTemplate::new(200)).expect(0).mount(&server).await;
    let result = client(&server, Access::ReadOnly).media("../server/config", MediaSize::Thumbnail).await;
    assert!(matches!(result, Err(Error::Malformed(_))));
}

#[tokio::test]
async fn reads_the_avatar_of_the_user() {
    let server = MockServer::start().await;
    Mock::given(path("/api/users/me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": ASSET, "name": "Ada", "email": "ada@example.com", "avatarColor": "purple",
            "profileImagePath": "/data/profile/ada.webp", "profileChangedAt": "2026-09-17T07:22:23.913Z"
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/api/users/me"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": ASSET, "name": "Ada", "email": "ada@example.com", "profileImagePath": "",
            "profileChangedAt": "2026-09-17T07:22:23.913Z"
        })))
        .mount(&server)
        .await;
    Mock::given(path(format!("/api/users/{ASSET}/profile-image")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"picture".to_vec()))
        .mount(&server)
        .await;
    let client = client(&server, Access::ReadOnly);

    let user = client.current_user().await.expect("user");
    assert_eq!(user.avatar_color, "purple");
    assert_eq!(user.picture.as_deref(), Some("2026-09-17T07:22:23.913Z"));
    assert_eq!(client.profile_picture(&user.id).await.expect("picture"), b"picture");

    let without = client.current_user().await.expect("user");
    assert_eq!((without.avatar_color.as_str(), without.picture), ("", None));
    assert!(matches!(client.profile_picture("../users/me").await, Err(Error::Malformed(_))));
}

fn owned_asset(id: &str, kind: &str, description: Option<&str>) -> serde_json::Value {
    json!({
        "id": id, "ownerId": "o", "type": kind, "checksum": "fUbtpy5ZKA/vbhSqffH/hcyiMeo=",
        "originalFileName": "IMG_0001.HEIC", "fileCreatedAt": "2026-08-01T12:00:00.000Z",
        "updatedAt": "2026-12-22T01:04:48.067Z", "isFavorite": true, "isArchived": false, "isTrashed": false,
        "visibility": "archive", "livePhotoVideoId": null,
        "exifInfo": description.map(|text| json!({ "description": text, "make": null })),
    })
}

#[tokio::test]
async fn pages_through_the_assets_of_the_account() {
    let server = MockServer::start().await;
    let search = |page: u32| {
        body_json(json!({ "page": page, "size": 1000, "withExif": true, "withDeleted": false, "order": "asc" }))
    };
    let mut live = owned_asset(ASSET, "IMAGE", Some("Snow"));
    live["livePhotoVideoId"] = json!(ALBUM);
    Mock::given(method("POST"))
        .and(path("/api/search/metadata"))
        .and(search(1))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "assets": { "items": [live, owned_asset("v", "VIDEO", Some("  "))], "nextPage": "2", "total": 2, "count": 2 }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/search/metadata"))
        .and(search(2))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "assets": { "items": [owned_asset("a", "AUDIO", None)], "nextPage": null, "total": 1, "count": 1 }
        })))
        .mount(&server)
        .await;
    let client = client(&server, Access::ReadOnly);

    let first = client.assets_page(1).await.expect("first page");
    assert_eq!(first.next, Some(2));
    let photo = &first.assets[0];
    assert_eq!(
        (photo.id.as_str(), photo.kind, photo.description.as_deref(), photo.live_video_id.as_deref()),
        (ASSET, Some(AssetKind::Image), Some("Snow"), Some(ALBUM))
    );
    assert_eq!(photo.checksum, "fUbtpy5ZKA/vbhSqffH/hcyiMeo=");
    assert_eq!(photo.file_name, "IMG_0001.HEIC");
    assert_eq!(photo.file_created_at.to_string(), "2026-08-01T12:00:00Z");
    assert!(photo.is_favorite);
    assert_eq!(photo.visibility, Visibility::Archive);
    assert_eq!((first.assets[1].kind, first.assets[1].description.as_deref()), (Some(AssetKind::Video), None));

    let last = client.assets_page(2).await.expect("last page");
    assert_eq!(last.next, None);
    assert_eq!((last.assets[0].kind, last.assets[0].description.as_deref()), (None, None));
}

#[tokio::test]
async fn counts_the_assets_on_the_timeline_and_in_the_archive() {
    let server = MockServer::start().await;
    for (visibility, total) in [("timeline", 1200), ("archive", 34)] {
        Mock::given(method("GET"))
            .and(path("/api/assets/statistics"))
            .and(query_param("visibility", visibility))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "images": total - 4, "videos": 4, "total": total })),
            )
            .expect(1)
            .mount(&server)
            .await;
    }

    assert_eq!(client(&server, Access::ReadOnly).visible_asset_count().await.expect("count"), 1234);
}

#[tokio::test]
async fn a_count_without_its_total_is_malformed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/assets/statistics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "images": 1, "videos": 0, "total": -1 })))
        .mount(&server)
        .await;

    let counted = client(&server, Access::ReadOnly).visible_asset_count().await;
    assert!(matches!(counted, Err(Error::Malformed(_))), "{counted:?}");
}

#[tokio::test]
async fn rejects_a_page_that_does_not_say_where_to_go_on() {
    let server = MockServer::start().await;
    Mock::given(path("/api/search/metadata"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "assets": { "items": [], "nextPage": "two" } })))
        .mount(&server)
        .await;

    let result = client(&server, Access::ReadOnly).assets_page(1).await;
    assert!(matches!(result, Err(Error::Malformed(_))));
}

#[tokio::test]
async fn a_pinned_client_connects_to_the_given_address_whatever_the_name() {
    let server = MockServer::start().await;
    Mock::given(path("/api/server/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 3, "minor": 4, "patch": 2 })))
        .expect(1)
        .mount(&server)
        .await;
    let address = *server.address();
    let base = url::Url::parse(&format!("http://photos.invalid:{}/", address.port())).expect("URL");

    let pinned =
        Client::pinned(base.clone(), ApiKey::new("k").expect("key"), Access::ReadOnly, &[address]).expect("client");
    assert!(pinned.version().await.is_ok(), "the name is never looked up");
    let unpinned = Client::new(base, ApiKey::new("k").expect("key"), Access::ReadOnly).expect("client");
    assert!(matches!(unpinned.version().await, Err(Error::Network(_))));
}

#[tokio::test]
async fn lists_albums_with_their_owner_and_pages_through_one() {
    let server = MockServer::start().await;
    let member = |id: &str, role: &str| json!({ "user": { "id": id, "name": id, "email": "e" }, "role": role });
    let album = |id: &str, members: Vec<serde_json::Value>| {
        json!({
            "id": id, "albumName": "Trip", "description": "", "albumThumbnailAssetId": null, "assetCount": 1,
            "startDate": null, "endDate": null, "updatedAt": "2026-08-01T12:00:00.000Z", "shared": members.len() > 1,
            "albumUsers": members,
        })
    };
    Mock::given(method("GET"))
        .and(path("/api/albums"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            album(ALBUM, vec![member("ben", "owner")]),
            album(ASSET, vec![member("ada", "owner"), member("ben", "viewer")]),
            album("2d8e1c5a-0b4f-4c93-9e77-3a4b5c6d7e8f", vec![]),
        ])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/search/metadata"))
        .and(body_json(json!({
            "albumIds": [ALBUM], "page": 2, "size": 1000, "withExif": true, "withDeleted": false, "order": "asc",
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "assets": { "items": [owned_asset(ASSET, "IMAGE", None)], "nextPage": null, "total": 1, "count": 1 }
        })))
        .mount(&server)
        .await;
    let client = client(&server, Access::ReadOnly);

    let owners: Vec<_> = client.albums().await.expect("albums").into_iter().map(|album| album.owner_id).collect();
    assert_eq!(owners, [Some("ben".to_owned()), Some("ada".to_owned()), None]);
    let page = client.album_assets_page(ALBUM, 2).await.expect("page");
    assert_eq!((page.assets[0].id.as_str(), page.next), (ASSET, None));
    assert!(matches!(client.album_assets_page("../albums", 1).await, Err(Error::Malformed(_))));
}
