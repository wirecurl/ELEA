use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::commands::tests::{command, command_with};
use crate::api::libraries::tests::{leave, shared_with};
use crate::api::timeline::tests::{DAY, MAY, add, get, ids_in, set, stack};
use crate::jobs::{Job, run_now};
use crate::testing::{Session, TestApp, request};

const BASEL: u32 = 1;
const NICE: u32 = 2;
/// 14 km from [`NICE`].
const ANTIBES: u32 = 3;
const OSLO: u32 = 4;

async fn house() -> (TestApp, Session, Session) {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    app.sql(
        "INSERT INTO places (id, city, region, country, latitude, longitude, city_de, region_de) VALUES \
           (1, 'Basel', 'Basel-City', 'CH', 47.56, 7.59, 'Basel', 'Basel-Stadt'), \
           (2, 'Nice', 'Provence', 'FR', 43.70, 7.27, 'Nizza', NULL), \
           (3, 'Antibes', 'Provence', 'FR', 43.58, 7.12, NULL, NULL), \
           (4, 'Oslo', NULL, 'NO', 59.91, 10.75, NULL, NULL)",
        [],
    )
    .await;
    (app, anna, ben)
}

/// `count` photos of `session` at `place`, one an hour from noon of the day so many days after [`MAY`].
async fn photos(app: &TestApp, session: &Session, library: &str, place: u32, day: i64, count: u32) -> Vec<Uuid> {
    let mut photos = Vec::new();
    for hour in 0..count {
        let blob = u32::try_from(app.query_i64("SELECT count(*) FROM blobs", []).await).expect("few blobs");
        let photo = add(app, session, library, blob, Some(MAY + day * DAY + i64::from(hour) * 3_600)).await;
        app.sql("UPDATE assets SET place_id = ?2 WHERE id = ?1", (photo.to_string(), place)).await;
        photos.push(photo);
    }
    photos
}

/// A photo at home in Basel on 25 days before [`MAY`].
async fn at_home(app: &TestApp, session: &Session, library: &str) {
    for day in 1..=25 {
        photos(app, session, library, BASEL, -3 * day, 1).await;
    }
}

/// Has the server look for trips after something changed.
async fn find(app: &TestApp) {
    app.sql("UPDATE sequence SET value = value + 1", []).await;
    run_now(app.state(), Job::FindTrips).await.expect("find trips");
}

async fn trips(app: &TestApp, session: &Session, scope: &str) -> Vec<Value> {
    get(app, session, &format!("/api/trips?scope={scope}")).await.as_array().expect("a list").clone()
}

/// The only trip of `session`.
async fn trip(app: &TestApp, session: &Session) -> Value {
    let trips = trips(app, session, "all").await;
    assert_eq!(trips.len(), 1, "{trips:#?}");
    trips[0].clone()
}

/// How much the timeline of a trip shows.
async fn count(app: &TestApp, session: &Session, scope: &str, trip: &Value) -> u64 {
    let id = trip["id"].as_str().expect("an id");
    let buckets = get(app, session, &format!("/api/timeline/buckets?scope={scope}&trip={id}")).await;
    buckets.as_array().expect("a list").iter().map(|month| month["count"].as_u64().expect("a count")).sum()
}

/// How much the timeline of each trip shows.
async fn counts(app: &TestApp, session: &Session, scope: &str) -> Vec<u64> {
    let mut counts = Vec::new();
    for trip in trips(app, session, scope).await {
        counts.push(count(app, session, scope, &trip).await);
    }
    counts
}

async fn run(app: &TestApp, session: &Session, body: Value) {
    let response = command(app, session, &body).await;
    assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
}

async fn pins(app: &TestApp, session: &Session) -> Value {
    get(app, session, "/api/pins").await
}

#[tokio::test]
async fn a_trip_tells_where_and_when_it_was_and_the_timeline_shows_what_was_taken() {
    let (app, anna, ben) = house().await;
    at_home(&app, &anna, "personal").await;
    let mut taken = photos(&app, &anna, "personal", NICE, 0, 7).await;
    taken.extend(photos(&app, &anna, "personal", ANTIBES, 2, 5).await);
    assert_eq!(trips(&app, &anna, "all").await, [Value::Null; 0], "nobody looked yet");

    find(&app).await;

    let trip = trip(&app, &anna).await;
    let id = trip["id"].as_str().expect("an id");
    assert_eq!(
        trip,
        json!({
            "id": id,
            "name": null,
            "hidden": false,
            "destination": { "kind": "city", "name": "Nice", "de": "Nizza" },
            "parts": [{ "contributorId": anna.id, "from": "2024-05-15T12:00:00.000000000", "to": "2024-05-17T16:00:00.000000000" }],
            "coverAssetId": taken[11],
            "coverThumbhash": null,
        })
    );
    assert_eq!(trips(&app, &anna, "shared").await, [Value::Null; 0]);
    assert_eq!(trips(&app, &ben, "all").await, [Value::Null; 0]);
    taken.reverse();
    let month = format!("/api/timeline?scope=all&month=2024-05&trip={id}");
    assert_eq!(ids_in(&app, &anna, &month).await, taken);
    let buckets = get(&app, &anna, &format!("/api/timeline/buckets?scope=all&trip={id}")).await;
    assert_eq!((buckets.as_array().map(Vec::len), &buckets[0]["count"]), (Some(1), &json!(12)));
    let position = |asset: Uuid| format!("/api/timeline/positions/{asset}?scope=all&trip={id}");
    assert_eq!(get(&app, &anna, &position(taken[1])).await["index"], 1);
    assert!(ids_in(&app, &ben, &month).await.is_empty(), "of no use to somebody else");
    let unknown = format!("/api/timeline?scope=all&month=2024-05&trip={}", Uuid::nil());
    assert_eq!(ids_in(&app, &anna, &unknown).await, [] as [Uuid; 0]);
}

#[tokio::test]
async fn only_what_somebody_took_themselves_and_did_not_put_away_belongs_to_a_trip() {
    let (app, anna, _) = house().await;
    at_home(&app, &anna, "personal").await;
    photos(&app, &anna, "personal", NICE, 0, 8).await;
    photos(&app, &anna, "personal", NICE, 1, 8).await;
    find(&app).await;
    let id = trip(&app, &anna).await["id"].clone();
    let others = photos(&app, &anna, "personal", NICE, 0, 5).await;
    for (sql, asset) in [
        ("UPDATE assets SET archived = 1 WHERE id = ?1", others[0]),
        ("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", others[1]),
        ("UPDATE assets SET camera_photo = 0 WHERE id = ?1", others[2]),
        ("UPDATE assets SET guest_name = 'Guest' WHERE id = ?1", others[3]),
        ("INSERT INTO asset_traits (asset_id, trait) VALUES (?1, 'taken_over')", others[4]),
    ] {
        set(&app, sql, asset).await;
    }

    find(&app).await;

    let trip = trip(&app, &anna).await;
    assert_eq!((&trip["id"], count(&app, &anna, "all", &trip).await), (&id, 16));
}

#[tokio::test]
async fn a_trip_that_grows_stays_the_same_with_its_name_and_out_of_sight() {
    let (app, anna, ben) = house().await;
    at_home(&app, &anna, "personal").await;
    photos(&app, &anna, "personal", NICE, 0, 5).await;
    photos(&app, &anna, "personal", NICE, 2, 5).await;
    find(&app).await;
    let first = trip(&app, &anna).await;
    let id = &first["id"];
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": id, "name": "  By the sea " })).await;
    run(&app, &anna, json!({ "type": "setTripHidden", "tripId": id, "hidden": true })).await;

    photos(&app, &anna, "personal", NICE, 5, 3).await;
    photos(&app, &anna, "personal", OSLO, 20, 5).await;
    photos(&app, &anna, "personal", OSLO, 21, 5).await;
    find(&app).await;

    assert_eq!(counts(&app, &anna, "all").await, [10, 13], "the latest first");
    let trips = trips(&app, &anna, "all").await;
    assert_eq!((&trips[1]["id"], &trips[1]["name"], &trips[1]["hidden"]), (id, &json!("By the sea"), &json!(true)));
    assert_eq!((&trips[0]["name"], &trips[0]["hidden"]), (&Value::Null, &json!(false)));
    assert_eq!(trips[0]["destination"], json!({ "kind": "city", "name": "Oslo" }));
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": id })).await;
    run(&app, &anna, json!({ "type": "setTripHidden", "tripId": id, "hidden": false })).await;
    let trip = get(&app, &anna, "/api/trips?scope=all").await[1].clone();
    assert_eq!((&trip["name"], &trip["hidden"]), (&Value::Null, &json!(false)));

    for refused in [
        json!({ "type": "renameTrip", "tripId": id, "name": "Mine" }),
        json!({ "type": "setTripHidden", "tripId": id, "hidden": true }),
        json!({ "type": "pin", "pin": { "kind": "trip", "tripId": id } }),
    ] {
        let response = command(&app, &ben, &refused).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "trip_not_found".to_owned()));
    }
    let blank = command(&app, &anna, &json!({ "type": "renameTrip", "tripId": id, "name": " " })).await;
    assert_eq!((blank.status, blank.error()), (StatusCode::BAD_REQUEST, "invalid_trip_name".to_owned()));
}

#[tokio::test]
async fn looking_again_tells_nobody_unless_something_is_different() {
    let (app, anna, ben) = house().await;
    at_home(&app, &anna, "personal").await;
    photos(&app, &anna, "personal", NICE, 0, 5).await;
    photos(&app, &anna, "personal", NICE, 1, 5).await;
    let before = (app.latest(&anna).await, app.latest(&ben).await);

    find(&app).await;
    let found = (app.latest(&anna).await, app.latest(&ben).await);
    assert!(found.0 > before.0);
    assert_eq!(found.1, before.1, "of no concern to him");
    find(&app).await;

    assert_eq!((app.latest(&anna).await, app.latest(&ben).await), found);
    let looked = "SELECT trips_found_at - (SELECT value FROM sequence) FROM users WHERE id = ?1";
    assert_eq!(app.query_i64(looked, [anna.id.clone()]).await, 0);
}

#[tokio::test]
async fn a_trip_that_is_none_any_more_goes_with_its_pin_unless_the_user_named_it() {
    let (app, anna, _) = house().await;
    at_home(&app, &anna, "personal").await;
    let mut losing = Vec::new();
    for day in [0, 10] {
        losing.push(photos(&app, &anna, "personal", NICE, day, 5).await[0]);
        photos(&app, &anna, "personal", NICE, day + 1, 5).await;
    }
    find(&app).await;
    let found = trips(&app, &anna, "all").await;
    for trip in &found {
        run(&app, &anna, json!({ "type": "pin", "pin": { "kind": "trip", "tripId": trip["id"] } })).await;
    }
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": found[0]["id"], "name": "Kept" })).await;

    run(&app, &anna, json!({ "type": "trash", "assetIds": losing })).await;
    find(&app).await;

    let kept = trip(&app, &anna).await;
    assert_eq!((&kept["id"], &kept["name"]), (&found[0]["id"], &json!("Kept")));
    assert_eq!(count(&app, &anna, "all", &kept).await, 9);
    assert_eq!(pins(&app, &anna).await, json!([{ "kind": "trip", "tripId": found[0]["id"] }]));
    assert_eq!(app.query_i64("SELECT count(*) FROM pins", []).await, 1);

    let rest = format!("/api/timeline?scope=all&month=2024-05&trip={}", found[0]["id"].as_str().expect("an id"));
    let rest = ids_in(&app, &anna, &rest).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": rest })).await;
    assert_eq!(trips(&app, &anna, "all").await, [Value::Null; 0], "nothing of it is left to show");
    assert_eq!(pins(&app, &anna).await, json!([]));
    run(&app, &anna, json!({ "type": "restore", "assetIds": rest })).await;
    find(&app).await;
    assert_eq!(trip(&app, &anna).await["name"], "Kept");
    assert_eq!(pins(&app, &anna).await.as_array().map(Vec::len), Some(1), "back with it");
}

#[tokio::test]
async fn people_who_share_a_library_have_a_trip_of_what_each_of_them_sees() {
    let (app, anna, ben) = house().await;
    shared_with(&app, &anna, &[&ben]).await;
    at_home(&app, &anna, "personal").await;
    at_home(&app, &ben, "shared").await;
    photos(&app, &anna, "personal", NICE, 0, 5).await;
    photos(&app, &anna, "shared", NICE, 1, 5).await;
    photos(&app, &ben, "shared", ANTIBES, 1, 8).await;
    photos(&app, &ben, "shared", ANTIBES, 3, 8).await;
    photos(&app, &ben, "personal", OSLO, 3, 20).await;

    find(&app).await;

    let annas = trip(&app, &anna).await;
    assert_eq!(count(&app, &anna, "all", &annas).await, 26);
    assert_eq!(annas["destination"]["name"], "Antibes", "nothing of what only he sees");
    let people: Vec<_> = annas["parts"].as_array().expect("parts").iter().map(|part| &part["contributorId"]).collect();
    assert_eq!(people, [&json!(anna.id), &json!(ben.id)]);
    assert_eq!(counts(&app, &anna, "personal").await, [5]);
    assert_eq!(counts(&app, &anna, "shared").await, [21]);
    assert_ne!(trip(&app, &ben).await["id"], annas["id"], "his are his own");
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": annas["id"], "name": "Secret" })).await;
    assert_eq!(trip(&app, &ben).await["name"], Value::Null);

    assert_eq!(leave(&app, &anna, "mine").await.status, StatusCode::NO_CONTENT);

    let alone = trip(&app, &anna).await;
    assert_eq!(
        (count(&app, &anna, "all", &alone).await, &alone["destination"]["name"]),
        (10, &json!("Nice")),
        "at once"
    );
    let part = json!({
        "contributorId": anna.id, "from": "2024-05-15T12:00:00.000000000", "to": "2024-05-16T16:00:00.000000000",
    });
    assert_eq!(alone["parts"], json!([part]), "nor when Ben was there");
}

#[tokio::test]
async fn a_trip_does_not_tell_when_what_the_user_no_longer_sees_was_taken() {
    let (app, anna, _) = house().await;
    at_home(&app, &anna, "personal").await;
    let first = photos(&app, &anna, "personal", NICE, 0, 5).await;
    photos(&app, &anna, "personal", NICE, 1, 5).await;
    let last = photos(&app, &anna, "personal", NICE, 3, 2).await;
    find(&app).await;
    let id = trip(&app, &anna).await["id"].clone();
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": id, "name": "Kept" })).await;

    let put_away =
        json!({ "type": "setArchived", "assetIds": [first[0], first[1], last[0], last[1]], "archived": true });
    run(&app, &anna, put_away).await;

    let expected = json!([{
        "contributorId": anna.id, "from": "2024-05-15T14:00:00.000000000", "to": "2024-05-16T16:00:00.000000000",
    }]);
    assert_eq!(trip(&app, &anna).await["parts"], expected, "at once");
    let rest = format!("/api/timeline?scope=all&month=2024-05&trip={}", id.as_str().expect("an id"));
    let rest = ids_in(&app, &anna, &rest).await;
    run(&app, &anna, json!({ "type": "trash", "assetIds": rest[2..] })).await;
    find(&app).await;
    let few = trip(&app, &anna).await;
    let expected = json!([{
        "contributorId": anna.id, "from": "2024-05-16T15:00:00.000000000", "to": "2024-05-16T16:00:00.000000000",
    }]);
    assert_eq!((&few["name"], &few["parts"]), (&json!("Kept"), &expected), "though it is none any more");
}

#[tokio::test]
async fn the_newest_of_a_trip_that_the_libraries_show_stands_for_it() {
    let (app, anna, _) = house().await;
    shared_with(&app, &anna, &[]).await;
    at_home(&app, &anna, "personal").await;
    photos(&app, &anna, "personal", NICE, 0, 5).await;
    let taken = photos(&app, &anna, "personal", NICE, 1, 6).await;
    find(&app).await;
    let cover = async |scope: &str| trips(&app, &anna, scope).await[0]["coverAssetId"].clone();
    assert_eq!(cover("all").await, json!(taken[5]));

    // The two newest are in the shared library as well, one of them in the trash there.
    let copies = photos(&app, &anna, "shared", NICE, 1, 2).await;
    for (copy, original) in copies.iter().zip([taken[4], taken[5]]) {
        app.sql(
            "UPDATE assets SET captured_local = (SELECT captured_local FROM assets WHERE id = ?2) WHERE id = ?1",
            [copy.to_string(), original.to_string()],
        )
        .await;
        app.sql(
            "UPDATE resources SET blob_sha256 = (SELECT blob_sha256 FROM resources WHERE asset_id = ?2) WHERE asset_id = ?1",
            [copy.to_string(), original.to_string()],
        )
        .await;
    }
    set(&app, "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", copies[1]).await;
    app.sql("UPDATE sequence SET value = value + 1", []).await;
    assert_eq!(cover("all").await, json!(taken[5]), "the copy in the trash hides nothing");
    run(&app, &anna, json!({ "type": "restore", "assetIds": [copies[1]] })).await;
    assert_eq!(cover("all").await, json!(copies[1]), "as the timeline of both shows the copy");
    assert_eq!(cover("personal").await, json!(taken[5]));

    run(&app, &anna, json!({ "type": "trash", "assetIds": [copies[0], copies[1], taken[5], taken[4]] })).await;
    assert_eq!(cover("all").await, json!(taken[3]));
    assert_eq!(trips(&app, &anna, "shared").await, [Value::Null; 0]);
    stack(&app, &[taken[1], taken[2], taken[3]], taken[1]).await;
    app.sql("UPDATE sequence SET value = value + 1", []).await;
    assert_eq!(cover("all").await, json!(taken[1]), "a stack shows as its key");
}

#[tokio::test]
async fn a_trip_tells_nothing_of_what_the_user_hides() {
    let (app, anna, ben) = house().await;
    shared_with(&app, &anna, &[&ben]).await;
    at_home(&app, &anna, "shared").await;
    let taken = photos(&app, &anna, "shared", NICE, 0, 12).await;
    let last = photos(&app, &anna, "shared", ANTIBES, 3, 1).await[0];
    find(&app).await;
    let id = trip(&app, &anna).await["id"].clone();
    for change in [
        json!({ "type": "renameTrip", "tripId": id, "name": "Kept" }),
        json!({ "type": "pin", "pin": { "kind": "trip", "tripId": id } }),
    ] {
        run(&app, &anna, change).await;
    }
    let (whole, bens) = (trip(&app, &anna).await, trip(&app, &ben).await);
    assert_eq!(whole["coverAssetId"], json!(last));
    let hide = async |assets: &[Uuid]| {
        let command = Uuid::now_v7();
        let body = json!({ "type": "hide", "assetIds": assets });
        assert_eq!(command_with(&app, &anna, command, &body).await.status, StatusCode::OK);
        json!({ "type": "undoHide", "commandId": command })
    };
    // The change alone has the server look again.
    let look = async || run_now(app.state(), Job::FindTrips).await.expect("looked");

    let first = hide(&[taken[0], last]).await;

    for when in ["at once", "and when looked for again"] {
        let left = trip(&app, &anna).await;
        assert_eq!((&left["name"], count(&app, &anna, "all", &left).await), (&json!("Kept"), 11), "{when}");
        assert_eq!(left["coverAssetId"], json!(taken[11]), "{when}");
        let part = json!({
            "contributorId": anna.id, "from": "2024-05-15T13:00:00.000000000", "to": "2024-05-15T23:00:00.000000000",
        });
        assert_eq!(left["parts"], json!([part]), "{when}");
        look().await;
    }
    let rest = hide(&taken[1..]).await;
    for when in ["at once", "and when looked for again"] {
        assert_eq!(trips(&app, &anna, "all").await, [Value::Null; 0], "{when}");
        assert_eq!(pins(&app, &anna).await, json!([]), "{when}");
        look().await;
    }
    assert_eq!(trip(&app, &ben).await, bens, "Ben's is as it was");

    run(&app, &anna, rest).await;
    run(&app, &anna, first).await;
    look().await;

    assert_eq!(trip(&app, &anna).await, whole);
    assert_eq!(pins(&app, &anna).await.as_array().map(Vec::len), Some(1));
}

/// Hides all of a trip that may have a name, by which it outlasts its photos.
async fn hides_all_of_a_trip(name: Option<&str>) {
    let (app, anna, _) = house().await;
    at_home(&app, &anna, "personal").await;
    let mut taken = photos(&app, &anna, "personal", NICE, 0, 5).await;
    taken.extend(photos(&app, &anna, "personal", NICE, 1, 5).await);
    for day in [20, 21] {
        photos(&app, &anna, "personal", OSLO, day, 5).await;
    }
    find(&app).await;
    let id = trips(&app, &anna, "all").await[1]["id"].as_str().expect("an id").to_owned();
    if name.is_some() {
        run(&app, &anna, json!({ "type": "renameTrip", "tripId": id, "name": name })).await;
    }
    let before = trips(&app, &anna, "all").await;
    let [_, nice] = before.as_slice() else { panic!("{before:#?}") };
    assert_eq!((&nice["name"], count(&app, &anna, "all", nice).await), (&json!(name), 10));
    let (never, hiding) = (Uuid::now_v7().to_string(), Uuid::now_v7());

    let body = json!({ "type": "hide", "assetIds": taken });
    assert_eq!(command_with(&app, &anna, hiding, &body).await.status, StatusCode::OK);

    for when in ["at once", "and when looked for again"] {
        for scope in ["all", "personal"] {
            assert_eq!(trips(&app, &anna, scope).await, before[..1], "{scope} {when}");
        }
        for uri in ["/api/timeline/buckets?scope=all", "/api/timeline?scope=all&month=2024-05"] {
            let [told, expected] =
                [&id, &never].map(async |trip| get(&app, &anna, &format!("{uri}&trip={trip}")).await);
            assert_eq!(told.await, expected.await, "{uri} {when}");
        }
        for body in [
            json!({ "type": "renameTrip", "tripId": id, "name": "Mine" }),
            json!({ "type": "setTripHidden", "tripId": id, "hidden": true }),
            json!({ "type": "pin", "pin": { "kind": "trip", "tripId": id } }),
        ] {
            assert_eq!(command(&app, &anna, &body).await.status, StatusCode::NOT_FOUND, "{body} {when}");
        }
        run_now(app.state(), Job::FindTrips).await.expect("looked");
    }

    run(&app, &anna, json!({ "type": "undoHide", "commandId": hiding })).await;
    run_now(app.state(), Job::FindTrips).await.expect("looked");
    let after = trips(&app, &anna, "all").await;
    assert_eq!(after.len(), 2);
    for told in ["name", "hidden", "destination", "parts", "coverAssetId"] {
        assert_eq!(after[1][told], nice[told], "{told}");
    }
}

#[tokio::test]
async fn a_trip_the_user_hides_all_of_is_as_one_there_never_was() {
    hides_all_of_a_trip(None).await;
}

#[tokio::test]
async fn a_named_trip_the_user_hides_all_of_is_as_one_there_never_was() {
    hides_all_of_a_trip(Some("By the sea")).await;
}

#[tokio::test]
async fn a_trip_named_before_is_the_one_that_goes_on_when_two_become_one() {
    let (app, anna, _) = house().await;
    at_home(&app, &anna, "personal").await;
    photos(&app, &anna, "personal", NICE, 0, 5).await;
    photos(&app, &anna, "personal", NICE, 1, 5).await;
    photos(&app, &anna, "personal", NICE, 7, 5).await;
    photos(&app, &anna, "personal", NICE, 11, 5).await;
    find(&app).await;
    let found = trips(&app, &anna, "all").await;
    assert_eq!(counts(&app, &anna, "all").await, [10, 10]);
    run(&app, &anna, json!({ "type": "renameTrip", "tripId": found[1]["id"], "name": "Short" })).await;

    photos(&app, &anna, "personal", NICE, 4, 1).await;
    find(&app).await;

    let one = trip(&app, &anna).await;
    assert_eq!((&one["id"], &one["name"]), (&found[1]["id"], &json!("Short")));
    assert_eq!(count(&app, &anna, "all", &one).await, 21);
}

#[tokio::test]
async fn a_scope_is_needed_and_a_session() {
    let (app, anna, _) = house().await;
    for uri in ["/api/trips", "/api/trips?scope=all&more=1"] {
        let response = app.send(request(Method::GET, uri).session(&anna).empty()).await;
        assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));
    }
    let response = app.send(request(Method::GET, "/api/trips?scope=all").empty()).await;
    assert_eq!(response.status, StatusCode::UNAUTHORIZED);
}
