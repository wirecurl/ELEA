//! Smart albums: what each criterion takes in, how the album follows its owner's library, and what others get of it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::{album, create as create_link, link};
use crate::api::album_members::tests::share;
use crate::api::albums::tests::{album_assets, albums, ids};
use crate::api::commands::tests::{command, command_with};
use crate::api::libraries::tests::{leave, shared_with};
use crate::api::timeline::tests::{DAY, MAY, add, get, set, stack};
use crate::testing::{Session, TestApp, TestResponse, request};

/// A rule of `criteria` over both libraries.
fn rule(criteria: &Value) -> Value {
    let mut rule = json!({ "version": 1, "scope": "all" });
    rule.as_object_mut().expect("an object").extend(criteria.as_object().expect("an object").clone());
    rule
}

async fn create(app: &TestApp, session: &Session, criteria: &Value) -> (Uuid, TestResponse) {
    let album = Uuid::now_v7();
    let body = json!({ "type": "createSmartAlbum", "albumId": album, "name": "Smart", "rule": rule(criteria) });
    (album, command(app, session, &body).await)
}

async fn smart(app: &TestApp, session: &Session, criteria: &Value) -> Uuid {
    let (album, response) = create(app, session, criteria).await;
    assert_eq!(response.status, StatusCode::OK, "{criteria}: {:?}", response.body);
    album
}

async fn change(app: &TestApp, session: &Session, album: Uuid, criteria: &Value, accepted: bool) -> TestResponse {
    let body = json!({
        "type": "setAlbumRule", "albumId": album, "rule": rule(criteria), "acceptsFuturePhotos": accepted,
    });
    command(app, session, &body).await
}

/// The assets the album shows the user.
async fn shown(app: &TestApp, session: &Session, album: Uuid) -> Vec<Value> {
    let page = album_assets(app, session, album, "").await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.body);
    ids(&page.json())
}

async fn criteria(app: &TestApp, session: &Session, album: Uuid) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/albums/{album}/criteria")).session(session).empty()).await
}

async fn preview(app: &TestApp, session: &Session, criteria: &Value) -> TestResponse {
    let body = json!({ "rule": rule(criteria) });
    app.send(request(Method::POST, "/api/albums/preview").session(session).json(&body)).await
}

async fn member(app: &TestApp, owner: &Session, album: Uuid, user: &Session, body: &Value) -> TestResponse {
    app.send(request(Method::PUT, &format!("/api/albums/{album}/members/{}", user.id)).session(owner).json(body)).await
}

/// Shares a smart album with somebody who looks at it.
async fn hand_out(app: &TestApp, owner: &Session, album: Uuid, user: &Session) {
    let response = member(app, owner, album, user, &json!({ "role": "viewer", "acceptsFuturePhotos": true })).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

/// A person called `name` whom each of `assets`, all of one library, shows.
pub(crate) async fn person(app: &TestApp, name: Option<&'static str>, assets: &[Uuid]) -> Uuid {
    let person = Uuid::now_v7();
    app.sql(
        "INSERT INTO people (id, library_id, name, created_at, seq) SELECT ?1, library_id, ?2, 0, 1 FROM assets WHERE id = ?3",
        (person.to_string(), name, assets[0].to_string()),
    )
    .await;
    for &asset in assets {
        appears(app, person, asset).await;
    }
    person
}

async fn appears(app: &TestApp, person: Uuid, asset: Uuid) {
    app.sql(
        "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
           person_id, by_hand, created_at, seq) \
         SELECT ?1, id, library_id, 0.1, 0.1, 0.5, 0.5, 90, 1, 20, 'm', ?2, 1, 0, 1 FROM assets WHERE id = ?3",
        [Uuid::now_v7().to_string(), person.to_string(), asset.to_string()],
    )
    .await;
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn conflict(code: &str) -> (StatusCode, String) {
    (StatusCode::CONFLICT, code.to_owned())
}

async fn run(app: &TestApp, session: &Session, body: &Value) -> Uuid {
    let id = Uuid::now_v7();
    let response = command_with(app, session, id, body).await;
    assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
    id
}

#[tokio::test]
async fn a_user_creates_a_smart_album_changes_its_criteria_renames_and_deletes_it() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (may, june) =
        (add(&app, &anna, "personal", 1, Some(MAY)).await, add(&app, &anna, "personal", 2, Some(MAY + 31 * DAY)).await);
    set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", may).await;
    add(&app, &ben, "personal", 3, Some(MAY)).await;

    let album = smart(&app, &anna, &json!({ "time": { "type": "year", "year": 2024 } })).await;

    let listed = &albums(&app, &anna).await[0];
    assert_eq!(
        (&listed["name"], &listed["smart"], &listed["assetCount"], &listed["criteriaGone"], &listed["role"]),
        (&json!("Smart"), &json!(true), &json!(2), &json!(false), &json!("owner"))
    );
    assert_eq!((&listed["coverAssetId"], &listed["coverInLibrary"]), (&json!(june), &json!(true)), "the newest");
    assert_eq!(shown(&app, &anna, album).await, [json!(may), json!(june)], "by capture time, as any album");
    let page = album_assets(&app, &anna, album, "?offset=1&limit=1").await.json();
    assert_eq!((ids(&page), &page["hasMore"]), (vec![json!(june)], &json!(false)));
    let item = &album_assets(&app, &anna, album, "").await.json()["items"][0];
    assert_eq!((&item["addedBy"]["name"], &item["canRemove"]), (&json!("anna"), &json!(false)));

    run(&app, &anna, &json!({ "type": "setAlbumCover", "albumId": album, "assetId": june })).await;
    assert_eq!(albums(&app, &anna).await[0]["coverChosen"], true);
    run(&app, &anna, &json!({ "type": "setAlbumCover", "albumId": album, "assetId": may })).await;
    assert_eq!(albums(&app, &anna).await[0]["coverAssetId"], json!(may));
    set(&app, "UPDATE assets SET archived = 1 WHERE id = ?1", may).await;
    set(&app, "UPDATE sequence SET value = value + 1 WHERE ?1 = ?1", may).await;
    assert_eq!(albums(&app, &anna).await[0]["coverAssetId"], json!(june), "what matches no more is no cover");
    set(&app, "UPDATE assets SET archived = 0 WHERE id = ?1", may).await;
    set(&app, "UPDATE sequence SET value = value + 1 WHERE ?1 = ?1", may).await;

    let favourites = json!({ "favourites": true });
    assert_eq!(change(&app, &anna, album, &favourites, false).await.status, StatusCode::OK);
    run(&app, &anna, &json!({ "type": "renameAlbum", "albumId": album, "name": "Best" })).await;

    let listed = &albums(&app, &anna).await[0];
    assert_eq!((&listed["name"], &listed["assetCount"]), (&json!("Best"), &json!(1)));
    let told = criteria(&app, &anna, album).await.json();
    assert_eq!((&told["rule"]["favourites"], &told["rule"]["time"]), (&json!(true), &Value::Null));
    assert_eq!(told["gone"], json!({ "people": [], "places": [], "albums": [] }));

    run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;
    assert_eq!(albums(&app, &anna).await, json!([]));
    let gone = (StatusCode::NOT_FOUND, "album_not_found".to_owned());
    assert_eq!(error(&criteria(&app, &anna, album).await), gone);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 3);
}

#[tokio::test]
async fn each_criterion_takes_in_what_it_names_and_all_apply_together() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    app.sql(
        "INSERT INTO places (id, city, region, country, latitude, longitude) \
         VALUES (1, 'Lyss', 'Bern', 'CH', 47, 7), (2, 'Biel', 'Bern', 'CH', 47.1, 7.2)",
        [],
    )
    .await;
    let plain = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let lyss = add(&app, &anna, "personal", 2, Some(MAY + DAY)).await;
    let biel = add(&app, &ben, "shared", 3, Some(MAY + 2 * DAY)).await;
    let old = add(&app, &anna, "personal", 4, Some(MAY - 500 * DAY)).await;
    let undated = add(&app, &anna, "personal", 5, None).await;
    set(&app, "UPDATE assets SET place_id = 1, favourite = 1 WHERE id = ?1", lyss).await;
    set(&app, "UPDATE assets SET place_id = 2 WHERE id = ?1", biel).await;
    set(&app, "UPDATE assets SET kind = 'video' WHERE id = ?1", old).await;
    set(&app, "UPDATE resources SET camera_make = 'NIKON', camera_model = 'Z 6' WHERE asset_id = ?1", plain).await;
    set(&app, "UPDATE resources SET camera_model = 'Z 6' WHERE asset_id = ?1", lyss).await;
    let trip = album(&app, &anna, &[old, biel]).await;
    let other = album(&app, &anna, &[lyss]).await;

    let all = json!({ "time": { "type": "dates", "from": "1970-01-01", "to": null } });
    for (criteria, expected) in [
        (all.clone(), vec![old, plain, lyss, biel, undated]),
        (json!({ "scope": "personal" }), vec![old, plain, lyss, undated]),
        (json!({ "scope": "shared" }), vec![biel]),
        (json!({ "time": { "type": "year", "year": 2022 } }), vec![]),
        (json!({ "time": { "type": "year", "year": 2023 } }), vec![old]),
        // Without a capture time an asset is placed by when it arrived, 40 days after May 15th.
        (json!({ "time": { "type": "dates", "from": "2024-05-16", "to": "2024-06-24" } }), vec![lyss, biel, undated]),
        (json!({ "time": { "type": "dates", "to": "2024-05-15" } }), vec![old, plain]),
        (json!({ "time": { "type": "dates", "from": "2024-05-17" } }), vec![biel, undated]),
        (json!({ "places": [1] }), vec![lyss]),
        (json!({ "places": [1, 2] }), vec![lyss, biel]),
        (json!({ "withoutPlaces": [1] }), vec![old, plain, biel, undated]),
        (json!({ "kind": "video" }), vec![old]),
        (json!({ "kind": "image", "scope": "personal" }), vec![plain, lyss, undated]),
        (json!({ "favourites": true }), vec![lyss]),
        (json!({ "cameras": [{ "make": "NIKON", "model": "Z 6" }] }), vec![plain]),
        (json!({ "cameras": [{ "model": "Z 6" }] }), vec![lyss]),
        (json!({ "contributors": [ben.id] }), vec![biel]),
        (json!({ "contributors": [anna.id, ben.id] }), vec![old, plain, lyss, biel, undated]),
        (json!({ "albums": [trip] }), vec![old, biel]),
        (json!({ "albums": [trip, other] }), vec![old, lyss, biel]),
        (json!({ "albums": [trip], "kind": "image" }), vec![biel]),
        (json!({ "favourites": true, "places": [2] }), vec![]),
    ] {
        let album = smart(&app, &anna, &criteria).await;
        let expected: Vec<Value> = expected.into_iter().map(|id| json!(id)).collect();
        assert_eq!(shown(&app, &anna, album).await, expected, "{criteria}");
        let previewed = preview(&app, &anna, &criteria).await.json();
        assert_eq!(previewed["assetCount"], json!(expected.len()), "{criteria}");
        assert_eq!(previewed["assets"].as_array().map(Vec::len), Some(expected.len()), "{criteria}");
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;
    }
    assert_eq!(preview(&app, &ben, &all).await.json()["assetCount"], 1, "of Ben, who sees the shared library alone");
}

#[tokio::test]
async fn a_collection_is_that_of_the_owner_and_only_rules_with_one_are_of_a_newer_version() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let annas = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let bens = add(&app, &ben, "shared", 2, Some(MAY + DAY)).await;
    let selfie = add(&app, &anna, "personal", 3, Some(MAY + 2 * DAY)).await;
    set(&app, "INSERT INTO asset_traits (trait, asset_id) VALUES ('selfie', ?1)", selfie).await;
    let of = |collection: &str| json!({ "version": 2, "collection": collection });

    let own = smart(&app, &anna, &of("takenByMe")).await;
    hand_out(&app, &anna, own, &ben).await;
    for session in [&anna, &ben] {
        let shown = album_assets(&app, session, own, "").await.json();
        assert_eq!(shown["items"].as_array().map(Vec::len), Some(2), "Anna's, whoever looks: {shown}");
    }
    assert_eq!(shown(&app, &anna, own).await, [json!(annas), json!(selfie)]);
    let selfies = smart(&app, &anna, &of("selfies")).await;
    assert_eq!(shown(&app, &anna, selfies).await, [json!(selfie)]);
    let shared = json!({ "version": 2, "collection": "takenByMe", "scope": "shared" });
    assert_eq!(preview(&app, &ben, &shared).await.json()["assets"][0]["id"], json!(bens));

    let rule = criteria(&app, &anna, selfies).await.json()["rule"].clone();
    assert_eq!((&rule["version"], &rule["collection"]), (&json!(2), &json!("selfies")));
    let change = change(&app, &anna, selfies, &json!({ "favourites": true }), false).await;
    assert_eq!(change.status, StatusCode::OK, "{:?}", change.body);
    let rule = criteria(&app, &anna, selfies).await.json()["rule"].clone();
    assert_eq!((&rule["version"], rule.get("collection")), (&json!(1), None), "as clients from before know it");
}

#[tokio::test]
async fn stars_are_at_least_so_many_and_keywords_one_of_those_named() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut photos = Vec::new();
    for number in 0..4 {
        photos.push(add(&app, &anna, "personal", number, Some(MAY + i64::from(number) * DAY)).await);
    }
    let &[three, five, unrated, plain] = photos.as_slice() else { panic!("four photos") };
    let rate = |asset: Uuid, stars: Option<u8>| json!({ "type": "setRating", "assetIds": [asset], "rating": stars });
    let say = |asset: Uuid, add: &[&str], remove: &[&str]| json!({ "type": "changeKeywords", "assetIds": [asset], "add": add, "remove": remove });
    for command in [
        rate(three, Some(3)),
        rate(five, Some(5)),
        rate(unrated, Some(5)),
        rate(unrated, None),
        say(three, &["Zoo", "See"], &[]),
        say(five, &["Käse"], &[]),
        say(plain, &["Zoo"], &[]),
        say(plain, &[], &["Zoo"]),
    ] {
        run(&app, &anna, &command).await;
    }

    for (criteria, expected) in [
        (json!({ "rating": 1 }), vec![three, five]),
        (json!({ "rating": 4 }), vec![five]),
        (json!({ "keywords": ["ZOO"] }), vec![three]),
        (json!({ "keywords": ["see", "KA\u{308}SE"] }), vec![three, five]),
        (json!({ "keywords": ["Zoo", "Käse"], "rating": 5 }), vec![five]),
        (json!({ "keywords": ["nowhere"] }), vec![]),
        (json!({ "rating": 1, "collection": "selfies" }), vec![]),
        (json!({ "version": 4, "keywords": ["ZOO", "see"], "keywordsMatch": "all" }), vec![three]),
        (json!({ "version": 4, "keywords": ["Zoo", "Käse"], "keywordsMatch": "all" }), vec![]),
        (json!({ "version": 4, "unrated": true }), vec![unrated, plain]),
        (json!({ "version": 4, "unrated": true, "keywords": ["Zoo"] }), vec![]),
    ] {
        let mut criteria = criteria;
        criteria["version"] = criteria.get("version").cloned().unwrap_or(json!(3));
        let album = smart(&app, &anna, &criteria).await;
        let expected: Vec<Value> = expected.into_iter().map(|id| json!(id)).collect();
        assert_eq!(shown(&app, &anna, album).await, expected, "{criteria}");
        run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;
    }

    let album = smart(&app, &anna, &json!({ "version": 3, "keywords": [" Zoo", "zoo", "See"] })).await;
    let told = criteria(&app, &anna, album).await.json()["rule"].clone();
    assert_eq!((&told["keywords"], told.get("rating")), (&json!(["Zoo", "See"]), None));
    assert_eq!(albums(&app, &anna).await[0]["assetCount"], 1);
    run(&app, &anna, &say(five, &["zoo"], &[])).await;
    assert_eq!(albums(&app, &anna).await[0]["assetCount"], 2, "it follows the photos");
    assert_eq!(change(&app, &anna, album, &json!({ "favourites": true }), false).await.status, StatusCode::OK);
    let told = criteria(&app, &anna, album).await.json()["rule"].clone();
    assert_eq!((&told["version"], told.get("keywords")), (&json!(1), None), "as clients from before know it");
}

#[tokio::test]
async fn people_are_all_or_any_of_those_named_and_not_those_left_out() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let mut photos = Vec::new();
    for number in 0..4 {
        photos.push(add(&app, &anna, "personal", number, Some(MAY + i64::from(number) * DAY)).await);
    }
    let &[mia, both, tom, nobody] = photos.as_slice() else { panic!("four photos") };
    let shared = add(&app, &ben, "shared", 9, Some(MAY + 9 * DAY)).await;
    let mias = person(&app, Some("Mia"), &[mia, both]).await;
    let toms = person(&app, Some("Tom"), &[both, tom]).await;
    appears(&app, mias, mia).await;
    person(&app, Some("Mia"), &[shared]).await;
    let hide = json!({ "type": "setPersonHidden", "personId": toms, "hidden": true });
    run(&app, &anna, &hide).await;

    for (criteria, expected) in [
        (json!({ "people": [mias] }), vec![mia, both, shared]),
        (json!({ "people": [mias], "scope": "personal" }), vec![mia, both]),
        (json!({ "people": [toms] }), vec![both, tom]),
        (json!({ "people": [mias, toms] }), vec![both]),
        (json!({ "people": [mias, toms], "peopleMatch": "any" }), vec![mia, both, tom, shared]),
        (json!({ "people": [mias], "withoutPeople": [toms] }), vec![mia, shared]),
        (json!({ "withoutPeople": [mias] }), vec![tom, nobody]),
    ] {
        let album = smart(&app, &anna, &criteria).await;
        let expected: Vec<Value> = expected.into_iter().map(|id| json!(id)).collect();
        assert_eq!(shown(&app, &anna, album).await, expected, "{criteria}");
    }
}

#[tokio::test]
async fn an_album_goes_on_with_people_who_are_renamed_or_merged_and_back() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (first, second) =
        (add(&app, &anna, "personal", 1, Some(MAY)).await, add(&app, &anna, "personal", 2, Some(MAY + DAY)).await);
    let third = add(&app, &anna, "personal", 3, Some(MAY + 2 * DAY)).await;
    let (mia, twin, other) = (
        person(&app, Some("Mia"), &[first]).await,
        person(&app, None, &[second]).await,
        person(&app, Some("Max"), &[third]).await,
    );
    let album = smart(&app, &anna, &json!({ "people": [mia] })).await;
    let without = smart(&app, &anna, &json!({ "withoutPeople": [mia] })).await;
    run(&app, &anna, &json!({ "type": "renamePerson", "personId": mia, "name": "Maria" })).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(first)]);

    let merge = |person: Uuid, other: Uuid| json!({ "type": "mergePeople", "personId": person, "otherIds": [other] });
    let into_twin = run(&app, &anna, &merge(twin, mia)).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(first), json!(second)]);
    assert_eq!(shown(&app, &anna, without).await, [json!(third)]);
    let into_other = run(&app, &anna, &merge(other, twin)).await;

    assert_eq!(shown(&app, &anna, album).await, [json!(first), json!(second), json!(third)], "over two steps");
    assert_eq!(shown(&app, &anna, without).await, [Value::Null; 0]);
    let told = criteria(&app, &anna, album).await.json();
    assert_eq!((&told["rule"]["people"], &told["gone"]["people"]), (&json!([other]), &json!([])));
    assert_eq!(albums(&app, &anna).await[1]["criteriaGone"], false);

    for edit in [into_other, into_twin] {
        run(&app, &anna, &json!({ "type": "undoPeopleEdit", "commandId": edit })).await;
    }
    assert_eq!(shown(&app, &anna, album).await, [json!(first)]);
    assert_eq!(criteria(&app, &anna, album).await.json()["rule"]["people"], json!([mia]));
    assert_eq!(app.query_i64("SELECT count(*) FROM person_successors", []).await, 0);
}

#[tokio::test]
async fn a_criterion_that_lost_its_meaning_says_so_and_never_shows_more() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    app.sql("INSERT INTO places (id, city, country, latitude, longitude) VALUES (1, 'Lyss', 'CH', 47, 7)", []).await;
    let (first, second) =
        (add(&app, &anna, "personal", 1, Some(MAY)).await, add(&app, &anna, "personal", 2, Some(MAY + DAY)).await);
    set(&app, "UPDATE assets SET place_id = 1 WHERE id = ?1", first).await;
    let (mia, tom) = (person(&app, Some("Mia"), &[first]).await, person(&app, Some("Tom"), &[second]).await);
    let trip = album(&app, &anna, &[first]).await;
    let bens = album(&app, &ben, &[]).await;
    share(&app, &ben, bens, &anna, "contributor").await;
    let add_first = json!({ "type": "addToAlbum", "albumId": bens, "assetIds": [first] });
    run(&app, &anna, &add_first).await;
    let mut named = Vec::new();
    for (criteria, gone, left) in [
        (json!({ "people": [mia] }), json!({ "people": [mia], "places": [], "albums": [] }), vec![]),
        (json!({ "people": [mia, tom] }), json!({ "people": [mia], "places": [], "albums": [] }), vec![]),
        (
            json!({ "people": [mia, tom], "peopleMatch": "any" }),
            json!({ "people": [mia], "places": [], "albums": [] }),
            vec![json!(second)],
        ),
        (json!({ "withoutPeople": [mia] }), json!({ "people": [mia], "places": [], "albums": [] }), vec![]),
        (json!({ "places": [1] }), json!({ "people": [], "places": [1], "albums": [] }), vec![]),
        (json!({ "albums": [trip, bens] }), json!({ "people": [], "places": [], "albums": [trip, bens] }), vec![]),
    ] {
        named.push((smart(&app, &anna, &criteria).await, criteria, gone, left));
    }

    app.sql("DELETE FROM faces WHERE person_id = ?1", [mia.to_string()]).await;
    app.sql("DELETE FROM people WHERE id = ?1", [mia.to_string()]).await;
    app.sql("UPDATE assets SET place_id = NULL", []).await;
    app.sql("DELETE FROM places", []).await;
    run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": trip })).await;
    let uri = format!("/api/albums/{bens}/members/{}", anna.id);
    let left_album = app.send(request(Method::DELETE, &uri).session(&anna).empty()).await;
    assert_eq!(left_album.status, StatusCode::NO_CONTENT);

    for (album, rule, gone, left) in named {
        assert_eq!(shown(&app, &anna, album).await, left, "{rule}");
        assert_eq!(criteria(&app, &anna, album).await.json()["gone"], gone, "{rule}");
        assert_eq!(preview(&app, &anna, &rule).await.json()["gone"], gone, "{rule}");
        // What is gone is taken out of the criteria before they are saved again.
        assert_eq!(error(&change(&app, &anna, album, &rule, false).await), conflict("criteria_gone"));
        assert_eq!(error(&create(&app, &anna, &rule).await.1), conflict("criteria_gone"));
    }
    let listed = albums(&app, &anna).await;
    assert!(listed.as_array().expect("albums").iter().all(|album| album["criteriaGone"] == true), "{listed}");
}

#[tokio::test]
async fn trash_archive_stacks_and_copies_are_as_in_the_library() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let first = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let second = add(&app, &anna, "personal", 2, Some(MAY + DAY)).await;
    let third = add(&app, &anna, "personal", 3, Some(MAY + 2 * DAY)).await;
    let album = smart(&app, &anna, &json!({ "time": { "type": "year", "year": 2024 } })).await;
    let videos = smart(&app, &anna, &json!({ "kind": "video" })).await;

    run(&app, &anna, &json!({ "type": "trash", "assetIds": [third] })).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(first), json!(second)]);
    run(&app, &anna, &json!({ "type": "restore", "assetIds": [third] })).await;
    run(&app, &anna, &json!({ "type": "setArchived", "assetIds": [third], "archived": true })).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(first), json!(second)]);

    stack(&app, &[first, second], second).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(second)]);
    set(&app, "UPDATE assets SET kind = 'video' WHERE id = ?1", first).await;
    assert_eq!(shown(&app, &anna, videos).await, [json!(first)], "a photo of a stack that matches alone stands for it");

    let copy = add(&app, &ben, "shared", 2, Some(MAY + DAY)).await;
    assert_eq!(shown(&app, &anna, album).await, [json!(first), json!(copy)], "the shared copy stands for both");
    assert_eq!(albums(&app, &anna).await[1]["assetCount"], 2);
}

#[tokio::test]
async fn criteria_that_make_no_sense_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let trip = album(&app, &anna, &[]).await;
    let many: Vec<Uuid> = (0..11).map(|_| Uuid::now_v7()).collect();
    let invalid = |code: &str| (StatusCode::BAD_REQUEST, code.to_owned());

    for (criteria, code) in [
        (json!({}), "invalid_album_rule"),
        (json!({ "peopleMatch": "any" }), "invalid_album_rule"),
        (json!({ "version": 2, "favourites": true }), "invalid_album_rule"),
        (json!({ "version": 1, "collection": "selfies" }), "invalid_album_rule"),
        (json!({ "version": 3, "collection": "selfies" }), "invalid_album_rule"),
        (json!({ "version": 1, "rating": 3 }), "invalid_album_rule"),
        (json!({ "version": 2, "collection": "selfies", "keywords": ["Zoo"] }), "invalid_album_rule"),
        (json!({ "version": 3, "rating": 0 }), "invalid_album_rule"),
        (json!({ "version": 3, "rating": 6 }), "invalid_album_rule"),
        (json!({ "version": 3, "keywords": [] }), "invalid_album_rule"),
        (json!({ "version": 3, "keywords": [" "] }), "invalid_album_rule"),
        (json!({ "version": 3, "keywords": ["x".repeat(101)] }), "invalid_album_rule"),
        (json!({ "version": 3, "keywords": (0..11).map(|n| n.to_string()).collect::<Vec<_>>() }), "invalid_album_rule"),
        (json!({ "version": 2, "collection": "pets" }), "invalid_request"),
        (json!({ "people": many }), "invalid_album_rule"),
        (json!({ "time": { "type": "dates" } }), "invalid_album_rule"),
        (json!({ "time": { "type": "dates", "from": "2024-02-01", "to": "2024-01-31" } }), "invalid_album_rule"),
        (json!({ "time": { "type": "year", "year": 1799 } }), "invalid_album_rule"),
        (json!({ "time": { "type": "year", "year": 9999 } }), "invalid_album_rule"),
        (json!({ "time": { "type": "last", "count": 0, "unit": "days" } }), "invalid_album_rule"),
        (json!({ "time": { "type": "last", "count": 1001, "unit": "months" } }), "invalid_album_rule"),
        (json!({ "cameras": [{ "model": "x".repeat(201) }] }), "invalid_album_rule"),
        (json!({ "time": { "type": "dates", "from": "2024-02-30" } }), "invalid_request"),
        (json!({ "text": "beach" }), "invalid_request"),
    ] {
        assert_eq!(error(&create(&app, &anna, &criteria).await.1), invalid(code), "{criteria}");
        assert_eq!(error(&preview(&app, &anna, &criteria).await), invalid(code), "{criteria}");
    }
    let unknown = json!({ "contributors": [Uuid::now_v7()] });
    assert_eq!(error(&create(&app, &anna, &unknown).await.1), (StatusCode::NOT_FOUND, "user_not_found".to_owned()));
    let nested = smart(&app, &anna, &json!({ "favourites": true })).await;
    let of_smart = json!({ "albums": [nested] });
    assert_eq!(error(&create(&app, &anna, &of_smart).await.1), conflict("criteria_gone"), "no album of itself");
    let twice = json!({ "contributors": [anna.id, anna.id] });
    let album = smart(&app, &anna, &twice).await;
    assert_eq!(criteria(&app, &anna, album).await.json()["rule"]["contributors"], json!([anna.id]));
    let favourites = json!({ "favourites": true });
    assert_eq!(error(&change(&app, &anna, trip, &favourites, false).await), conflict("not_a_smart_album"));
    assert_eq!(error(&criteria(&app, &anna, trip).await), conflict("not_a_smart_album"));
    let not_v7 = json!({ "type": "createSmartAlbum", "albumId": Uuid::nil(), "name": "A", "rule": rule(&favourites) });
    assert_eq!(error(&command(&app, &anna, &not_v7).await), invalid("invalid_request"));
}

#[tokio::test]
async fn nobody_puts_photos_into_a_smart_album_or_takes_them_out() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let photo = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let album = smart(&app, &anna, &json!({ "kind": "image" })).await;

    for kind in ["addToAlbum", "removeFromAlbum"] {
        let body = json!({ "type": kind, "albumId": album, "assetIds": [photo] });
        assert_eq!(error(&command(&app, &anna, &body).await), conflict("smart_album"), "{kind}");
        let expected = (StatusCode::NOT_FOUND, "album_not_found".to_owned());
        assert_eq!(error(&command(&app, &ben, &body).await), expected, "{kind}");
    }
    let contributor = json!({ "role": "contributor", "acceptsFuturePhotos": true });
    assert_eq!(error(&member(&app, &anna, album, &ben, &contributor).await), conflict("smart_album"));
    assert_eq!(shown(&app, &anna, album).await, [json!(photo)]);
}

#[tokio::test]
async fn a_smart_album_is_shared_only_by_somebody_told_that_it_hands_out_later_photos() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let first = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let mia = person(&app, Some("Mia"), &[first]).await;
    let album = smart(&app, &anna, &json!({ "people": [mia] })).await;
    let viewer = json!({ "role": "viewer" });

    assert_eq!(error(&member(&app, &anna, album, &ben, &viewer).await), conflict("future_photos_not_accepted"));
    assert_eq!(error(&create_link(&app, &anna, album, &json!({})).await), conflict("future_photos_not_accepted"));
    assert_eq!(albums(&app, &ben).await, json!([]));
    let left_out = smart(&app, &anna, &json!({ "withoutPeople": [mia] })).await;
    let accepted = json!({ "role": "viewer", "acceptsFuturePhotos": true });
    assert_eq!(error(&member(&app, &anna, left_out, &ben, &accepted).await), conflict("album_not_shareable"));
    let accepted_link = json!({ "acceptsFuturePhotos": true });
    assert_eq!(error(&create_link(&app, &anna, left_out, &accepted_link).await), conflict("album_not_shareable"));

    hand_out(&app, &anna, album, &ben).await;
    assert_eq!(member(&app, &anna, album, &ben, &viewer).await.status, StatusCode::OK, "it is already so");
    let wider = json!({ "kind": "image" });
    assert_eq!(error(&change(&app, &anna, album, &wider, false).await), conflict("future_photos_not_accepted"));
    let excluding = json!({ "kind": "image", "withoutPeople": [mia] });
    assert_eq!(error(&change(&app, &anna, album, &excluding, true).await), conflict("album_not_shareable"));
    assert_eq!(change(&app, &anna, album, &wider, true).await.status, StatusCode::OK);
    let forbidden = (StatusCode::FORBIDDEN, "album_forbidden".to_owned());
    assert_eq!(error(&change(&app, &ben, album, &wider, true).await), forbidden);
    assert_eq!(error(&criteria(&app, &ben, album).await), forbidden, "criteria name people and places");

    let linked = smart(&app, &anna, &json!({ "favourites": true })).await;
    link(&app, &anna, linked, &accepted_link).await;
    assert_eq!(error(&change(&app, &anna, linked, &wider, false).await), conflict("future_photos_not_accepted"));
}

#[tokio::test]
async fn members_see_what_the_owner_sees_of_it_and_nothing_of_the_criteria() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    shared_with(&app, &anna, &[&cleo]).await;
    let first = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let shared = add(&app, &cleo, "shared", 2, Some(MAY + DAY)).await;
    let bens = add(&app, &ben, "personal", 3, Some(MAY + 2 * DAY)).await;
    let album = smart(&app, &anna, &json!({ "kind": "image", "scope": "all" })).await;
    hand_out(&app, &anna, album, &ben).await;
    hand_out(&app, &anna, album, &cleo).await;

    assert_eq!(shown(&app, &ben, album).await, [json!(first), json!(shared)], "none of his own");
    let listed = &albums(&app, &ben).await[0];
    assert_eq!(
        (&listed["smart"], &listed["assetCount"], &listed["role"], &listed["coverInLibrary"]),
        (&json!(true), &json!(2), &json!("viewer"), &json!(false))
    );
    let items = album_assets(&app, &cleo, album, "").await.json();
    let sources: Vec<&Value> =
        items["items"].as_array().expect("items").iter().map(|item| &item["asset"]["source"]).collect();
    assert_eq!(sources, ["album", "library"], "each as they see it themselves");

    let later = add(&app, &anna, "personal", 4, Some(MAY + 3 * DAY)).await;
    assert_eq!(shown(&app, &ben, album).await, [json!(first), json!(shared), json!(later)]);
    let original = format!("/api/albums/{album}/assets/{later}/original");
    let bens_original = async || app.send(request(Method::GET, &original).session(&ben).empty()).await;
    assert_eq!(bens_original().await.error(), "downloads_not_allowed");
    let allow = request(Method::PUT, &format!("/api/albums/{album}/sharing"));
    let allowed = app.send(allow.session(&anna).json(&json!({ "allowDownloads": true }))).await;
    assert_eq!(allowed.status, StatusCode::OK);
    assert_ne!(bens_original().await.error(), "downloads_not_allowed", "only the made-up file is missing");
    let outside = format!("/api/albums/{album}/assets/{bens}/preview");
    let refused = app.send(request(Method::GET, &outside).session(&anna).empty()).await;
    assert_eq!(refused.error(), "asset_not_found");

    // Anna leaves the shared library and takes none of the others' photos along.
    assert_eq!(leave(&app, &anna, "mine").await.status, StatusCode::NO_CONTENT);
    assert_eq!(shown(&app, &ben, album).await, [json!(first), json!(later)]);
    app.sql("UPDATE users SET disabled_at = 1 WHERE id = ?1", [anna.id.clone()]).await;
    assert_eq!(album_assets(&app, &ben, album, "").await.error(), "album_not_found");
}

#[tokio::test]
async fn a_link_shows_what_matches_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let second = add(&app, &anna, "personal", 2, Some(MAY + DAY)).await;
    set(&app, "UPDATE assets SET favourite = 1 WHERE id = ?1", first).await;
    let album = smart(&app, &anna, &json!({ "favourites": true })).await;
    let (_, token) = link(&app, &anna, album, &json!({ "acceptsFuturePhotos": true })).await;
    let public =
        async |tail: &str| app.send(request(Method::GET, &format!("/api/public/links/{token}{tail}")).empty()).await;
    let shown = async || {
        let assets = public("/assets").await.json()["assets"].clone();
        assets.as_array().expect("assets").iter().map(|asset| asset["id"].clone()).collect::<Vec<_>>()
    };

    assert_eq!(shown().await, [json!(first)]);
    let hidden = public(&format!("/assets/{second}/thumbnail")).await;
    assert_eq!(hidden.error(), "asset_not_found");
    run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [second], "favourite": true })).await;
    run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [first], "favourite": false })).await;

    assert_eq!(shown().await, [json!(second)]);
    let told = public("").await.json();
    assert_eq!((&told["title"], &told["assetCount"]), (&json!("Smart"), &json!(1)));
}

#[tokio::test]
async fn apps_that_mirror_the_library_are_not_given_albums_they_cannot_fill() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    add(&app, &anna, "personal", 1, Some(MAY)).await;
    let trip = album(&app, &anna, &[]).await;
    let album = smart(&app, &anna, &json!({ "kind": "image" })).await;

    let page = get(&app, &anna, "/api/sync").await;
    let synced: Vec<&Value> = page["albums"].as_array().expect("albums").iter().map(|album| &album["id"]).collect();
    assert_eq!(synced, [&json!(trip)]);
    run(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": album })).await;
    let after = page["cursor"].as_str().expect("a cursor");
    let page = get(&app, &anna, &format!("/api/sync?after={after}")).await;
    assert_eq!(page["tombstones"], json!([]));
}

#[tokio::test]
async fn members_hear_when_photos_come_into_the_album_and_others_do_not() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let photo = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let mia = person(&app, Some("Mia"), &[photo]).await;
    let trip = album(&app, &anna, &[]).await;
    let by_album = smart(&app, &anna, &json!({ "albums": [trip] })).await;
    hand_out(&app, &anna, by_album, &ben).await;
    let cleos = app.latest(&cleo).await;
    let seq = async || app.query_i64("SELECT value FROM sequence", []).await;

    run(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [photo], "favourite": true })).await;
    assert_eq!(app.latest(&ben).await, seq().await);
    run(&app, &anna, &json!({ "type": "addToAlbum", "albumId": trip, "assetIds": [photo] })).await;
    assert_eq!(app.latest(&ben).await, seq().await);
    let before = app.latest(&ben).await;
    run(&app, &anna, &json!({ "type": "renamePerson", "personId": mia, "name": "Maria" })).await;
    assert_eq!(app.latest(&ben).await, before, "no criterion names people");

    assert_eq!(change(&app, &anna, by_album, &json!({ "people": [mia] }), true).await.status, StatusCode::OK);
    let changed = seq().await;
    assert_eq!(app.latest(&ben).await, changed);
    run(&app, &anna, &json!({ "type": "renamePerson", "personId": mia, "name": "Mia" })).await;
    assert!(app.latest(&ben).await > changed);
    assert_eq!(app.latest(&cleo).await, cleos);
}

#[tokio::test]
async fn criteria_follow_people_out_of_the_shared_library() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let annas = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let bens = add(&app, &ben, "shared", 2, Some(MAY + DAY)).await;
    let (mia, tom) = (person(&app, None, &[annas]).await, person(&app, None, &[bens]).await);
    let twin = person(&app, None, &[annas]).await;
    let kept = smart(&app, &anna, &json!({ "people": [twin] })).await;
    let lost = smart(&app, &anna, &json!({ "people": [tom] })).await;
    let of_ben = smart(&app, &ben, &json!({ "people": [mia] })).await;
    run(&app, &anna, &json!({ "type": "mergePeople", "personId": mia, "otherIds": [twin] })).await;

    assert_eq!(leave(&app, &anna, "mine").await.status, StatusCode::NO_CONTENT);

    let copies = shown(&app, &anna, kept).await;
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0], json!(annas), "her copy");
    assert_eq!(criteria(&app, &anna, kept).await.json()["gone"]["people"], json!([]));
    assert_eq!(shown(&app, &anna, lost).await, [Value::Null; 0]);
    assert_eq!(criteria(&app, &anna, lost).await.json()["gone"]["people"], json!([tom]));
    assert_eq!(shown(&app, &ben, of_ben).await, [json!(annas)]);
}

#[tokio::test]
async fn the_preview_shows_the_newest_photos_and_counts_all() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut photos = Vec::new();
    for number in 0..14 {
        photos.push(add(&app, &anna, "personal", number, Some(MAY + i64::from(number) * DAY)).await);
    }

    let previewed = preview(&app, &anna, &json!({ "kind": "image" })).await.json();

    assert_eq!(previewed["assetCount"], 14);
    let newest: Vec<Value> = photos.iter().rev().take(12).map(|id| json!(id)).collect();
    let given: Vec<&Value> = previewed["assets"].as_array().expect("assets").iter().map(|asset| &asset["id"]).collect();
    assert_eq!(given, newest.iter().collect::<Vec<_>>());
    assert_eq!(app.query_i64("SELECT count(*) FROM albums", []).await, 0);
    let nothing = preview(&app, &anna, &json!({ "kind": "video" })).await.json();
    assert_eq!((&nothing["assetCount"], &nothing["assets"]), (&json!(0), &json!([])));
}

#[tokio::test]
async fn cameras_are_those_of_the_photos_the_user_sees() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    for (number, model) in [(1, "Z 6"), (2, "Z 6"), (3, "X-T5"), (4, "trashed"), (5, "archived")] {
        let asset = add(&app, &anna, "personal", number, Some(MAY)).await;
        app.sql(
            "UPDATE resources SET camera_make = 'Maker', camera_model = ?1 WHERE asset_id = ?2",
            [model.to_owned(), asset.to_string()],
        )
        .await;
        let hide = match model {
            "trashed" => "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1",
            "archived" => "UPDATE assets SET archived = 1 WHERE id = ?1",
            _ => continue,
        };
        set(&app, hide, asset).await;
    }
    add(&app, &anna, "personal", 6, Some(MAY)).await;

    assert_eq!(
        get(&app, &anna, "/api/cameras?scope=all").await,
        json!([
            { "camera": { "make": "Maker", "model": "Z 6" }, "assetCount": 2 },
            { "camera": { "make": "Maker", "model": "X-T5" }, "assetCount": 1 },
        ])
    );
    assert_eq!(get(&app, &anna, "/api/cameras?scope=shared").await, json!([]));
    assert_eq!(get(&app, &ben, "/api/cameras?scope=all").await, json!([]));
}
