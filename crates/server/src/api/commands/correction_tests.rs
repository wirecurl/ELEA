//! Corrections of capture times and locations through the API.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::libraries::tests::leave;
use crate::api::timeline::tests::{DAY, MAY, add, get, ids_in, stack};
use crate::api::{command, move_to, shared_with};
use crate::db;
use crate::error::Error;
use crate::testing::{Session, TestApp, TestResponse, request};

/// 2024-05-15 12:00, as [`MAY`] is.
const NOON: &str = "2024-05-15T12:00:00.000000000";
const MUNICH: (f64, f64) = (48.1372, 11.5755);
const LISBON: (f64, f64) = (38.7223, -9.1393);

/// An asset of Anna's whose file says it was taken at `captured` with offset +02:00 and in Munich.
async fn photo(app: &TestApp, session: &Session, blob: u32, captured: Option<i64>) -> Uuid {
    let asset = add(app, session, "personal", blob, captured).await;
    let metadata = json!({
        "File:MIMEType": "image/jpeg", "Composite:GPSLatitude": MUNICH.0, "Composite:GPSLongitude": MUNICH.1,
    });
    app.sql(
        "UPDATE resources SET metadata = ?1, captured_local = ?2, captured_nanos = iif(?2 IS NULL, NULL, 0), \
           captured_offset = iif(?2 IS NULL, NULL, 7200), capture_source = iif(?2 IS NULL, NULL, 'offset') \
         WHERE asset_id = ?3",
        (metadata.to_string(), captured, asset.to_string()),
    )
    .await;
    asset
}

async fn shown(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    get(app, session, &format!("/api/assets/{asset}")).await
}

fn capture(local: &str, offset: Option<i32>, source: &str) -> Value {
    json!({ "local": local, "offsetSeconds": offset, "source": source })
}

async fn applied(app: &TestApp, session: &Session, change: &Value) -> Uuid {
    let response = command(app, session, change).await;
    assert_eq!(response.status, StatusCode::OK, "{change}: {:?}", response.body);
    response.json()["id"].as_str().and_then(|id| id.parse().ok()).expect("an id")
}

async fn undo(app: &TestApp, session: &Session, id: Uuid) -> TestResponse {
    command(app, session, &json!({ "type": "undoCorrection", "commandId": id })).await
}

/// The status, code and listed assets of a refusal.
fn refused(response: &TestResponse) -> (StatusCode, String, Value) {
    (response.status, response.error(), response.json()["assetIds"].clone())
}

async fn find_places(app: &TestApp) {
    crate::jobs::find_places(app.state()).await.expect("find places");
}

#[tokio::test]
async fn a_corrected_capture_time_moves_the_asset_and_says_what_the_file_says() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    assert_eq!(shown(&app, &anna, asset).await["captureCorrection"], Value::Null);
    let before = app.latest(&anna).await;

    let change = json!({
        "type": "setCaptureTime", "assetIds": [asset], "local": "1984-02-29T18:30:05.250000000", "offsetSeconds": 3600,
    });
    applied(&app, &anna, &change).await;

    let detail = shown(&app, &anna, asset).await;
    assert_eq!(detail["capture"], capture("1984-02-29T18:30:05.250000000", Some(3600), "offset"));
    assert_eq!(detail["captureCorrection"], json!({ "original": capture(NOON, Some(7200), "offset") }));
    assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=1984-02").await, [asset]);
    assert_eq!(ids_in(&app, &anna, "/api/timeline?scope=all&month=2024-05").await, Vec::<Uuid>::new());
    let page = get(&app, &anna, &format!("/api/sync?after={before}")).await;
    assert_eq!(page["assets"][0]["capture"], detail["capture"], "sync carries it");
    let memories = get(&app, &anna, "/api/memories?scope=all&date=2027-02-28").await;
    assert_eq!(memories[0]["year"], 1984, "a leap day is remembered on 28 February in a common year");
}

#[tokio::test]
async fn an_asset_dated_by_nothing_gets_a_time_without_offset_and_loses_it_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, None).await;

    applied(&app, &anna, &json!({ "type": "setCaptureTime", "assetIds": [asset], "local": NOON })).await;
    let detail = shown(&app, &anna, asset).await;
    assert_eq!(detail["capture"], capture(NOON, None, "local"));
    assert_eq!(detail["captureCorrection"], json!({ "original": null }));

    applied(&app, &anna, &json!({ "type": "resetCaptureTime", "assetIds": [asset] })).await;
    let detail = shown(&app, &anna, asset).await;
    assert_eq!((&detail["capture"], &detail["captureCorrection"]), (&Value::Null, &Value::Null));
}

#[tokio::test]
async fn a_reset_goes_back_to_the_time_of_the_client_when_the_file_has_none() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, None).await;
    app.sql("UPDATE resources SET client_created_at = ?1", [MAY]).await;

    applied(&app, &anna, &json!({ "type": "setCaptureTime", "assetIds": [asset], "local": NOON })).await;
    let original = capture(NOON, Some(0), "client");
    assert_eq!(shown(&app, &anna, asset).await["captureCorrection"]["original"], original);
    applied(&app, &anna, &json!({ "type": "resetCaptureTime", "assetIds": [asset] })).await;

    assert_eq!(shown(&app, &anna, asset).await["capture"], original);
}

#[tokio::test]
async fn a_shift_keeps_the_distances_and_offsets_across_a_year_and_a_leap_day() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    // 2023-12-31 23:59:58 and 2024-02-28 12:00.
    let first = photo(&app, &anna, 1, Some(1_704_067_198)).await;
    let second = photo(&app, &anna, 2, Some(1_709_121_600)).await;
    app.sql(
        "UPDATE assets SET captured_nanos = 750000000, captured_offset = NULL, capture_source = 'local' WHERE id = ?1",
        [first.to_string()],
    )
    .await;

    applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [first, second], "seconds": 86_403 })).await;

    let of = async |asset| shown(&app, &anna, asset).await["capture"].clone();
    assert_eq!(of(first).await, capture("2024-01-02T00:00:01.750000000", None, "local"));
    assert_eq!(of(second).await, capture("2024-02-29T12:00:03.000000000", Some(7200), "offset"));
    assert_eq!(app.query_i64("SELECT count(DISTINCT seq) FROM assets", []).await, 1, "one command, one number");
    applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [first, second], "seconds": -86_403 })).await;
    assert_eq!(of(first).await, capture("2023-12-31T23:59:58.750000000", None, "local"));
}

#[tokio::test]
async fn a_time_zone_leaves_the_wall_clock_alone_even_where_the_clocks_change() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    // 2024-03-31 02:30, which central Europe skipped, and 1600, which only a broken file says.
    let skipped = photo(&app, &anna, 1, Some(1_711_852_200)).await;
    let ancient = photo(&app, &anna, 2, Some(-11_676_096_000)).await;

    let change = json!({ "type": "setCaptureOffset", "assetIds": [skipped, ancient], "offsetSeconds": -12_600 });
    applied(&app, &anna, &change).await;

    let skipped = shown(&app, &anna, skipped).await;
    assert_eq!(skipped["capture"], capture("2024-03-31T02:30:00.000000000", Some(-12_600), "offset"));
    let ancient = shown(&app, &anna, ancient).await;
    assert_eq!(ancient["capture"], capture("1600-01-01T00:00:00.000000000", Some(-12_600), "offset"));
}

#[tokio::test]
async fn nonsense_is_refused_and_changes_nothing() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, dateless) = (photo(&app, &anna, 1, Some(MAY)).await, photo(&app, &anna, 2, None).await);
    let before = shown(&app, &anna, asset).await;
    let tomorrow = json!([asset]);
    let set = |local: &str, offset: i64| json!({ "type": "setCaptureTime", "assetIds": [asset], "local": local, "offsetSeconds": offset });
    let shift = |seconds: i64| json!({ "type": "shiftCaptureTime", "assetIds": [asset], "seconds": seconds });
    let locate = |latitude: Value, longitude: Value| json!({ "type": "setLocation", "assetIds": [asset], "latitude": latitude, "longitude": longitude });

    for (change, code) in [
        (set("0000-01-01T00:00:00.000000000", 0), "invalid_capture_time"),
        (set("1799-12-31T23:59:59.999999999", 0), "invalid_capture_time"),
        (set("9999-12-31T23:59:59.000000000", 0), "invalid_capture_time"),
        (set("2023-02-29T00:00:00.000000000", 0), "invalid_request"),
        (set("2024-05-15T12:00:00.000000000Z", 0), "invalid_request"),
        (set(NOON, 50_401), "invalid_capture_offset"),
        (set(NOON, -50_401), "invalid_capture_offset"),
        (set(NOON, i64::from(i32::MAX) + 1), "invalid_request"),
        (json!({ "type": "setCaptureOffset", "assetIds": [asset], "offsetSeconds": 50_401 }), "invalid_capture_offset"),
        (json!({ "type": "setCaptureOffset", "assetIds": [asset] }), "invalid_request"),
        (shift(-300 * 366 * DAY), "invalid_capture_time"),
        (shift(200 * 366 * DAY), "invalid_capture_time"),
        (shift(i64::MAX), "invalid_capture_time"),
        (shift(i64::MIN), "invalid_capture_time"),
        (locate(json!(90.1), json!(0)), "invalid_location"),
        (locate(json!(-91), json!(0)), "invalid_location"),
        (locate(json!(0), json!(180.5)), "invalid_location"),
        (locate(Value::Null, json!(0)), "invalid_request"),
        (json!({ "type": "setLocation", "assetIds": [], "latitude": 0, "longitude": 0 }), "invalid_request"),
        (
            json!({ "type": "resetLocation", "assetIds": vec![asset; 1].into_iter().chain((0..1000).map(|_| Uuid::now_v7())).collect::<Vec<_>>() }),
            "invalid_request",
        ),
    ] {
        let response = command(&app, &anna, &change).await;
        assert_eq!((response.status, response.error().as_str()), (StatusCode::BAD_REQUEST, code), "{change}");
    }
    assert_eq!(refused(&command(&app, &anna, &shift(i64::MAX)).await).2, tomorrow, "the assets in question are named");
    for change in [
        json!({ "type": "shiftCaptureTime", "assetIds": [asset, dateless], "seconds": 60 }),
        json!({ "type": "setCaptureOffset", "assetIds": [asset, dateless], "offsetSeconds": 0 }),
    ] {
        let response = command(&app, &anna, &change).await;
        assert_eq!(refused(&response), (StatusCode::CONFLICT, "no_capture_time".to_owned(), json!([dateless])));
    }
    assert_eq!(shown(&app, &anna, asset).await, before);
    assert_eq!(app.query_i64("SELECT count(*) FROM replaced_corrections", []).await, 0);
}

#[tokio::test]
async fn only_what_the_user_may_edit_is_corrected_and_all_or_nothing() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let (own, trashed) = (photo(&app, &anna, 1, Some(MAY)).await, photo(&app, &anna, 2, Some(MAY)).await);
    let (bens, gone) = (photo(&app, &ben, 3, Some(MAY)).await, Uuid::now_v7());
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;
    let changes = |assets: Value| {
        [
            json!({ "type": "setCaptureTime", "assetIds": assets, "local": NOON }),
            json!({ "type": "shiftCaptureTime", "assetIds": assets, "seconds": 60 }),
            json!({ "type": "setCaptureOffset", "assetIds": assets, "offsetSeconds": 0 }),
            json!({ "type": "resetCaptureTime", "assetIds": assets }),
            json!({ "type": "setLocation", "assetIds": assets, "latitude": 0, "longitude": 0 }),
            json!({ "type": "removeLocation", "assetIds": assets }),
            json!({ "type": "resetLocation", "assetIds": assets }),
        ]
    };

    for change in changes(json!([own, bens, gone])) {
        let response = command(&app, &anna, &change).await;
        assert_eq!(refused(&response), (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([bens, gone])));
    }
    for change in changes(json!([own, trashed])) {
        let response = command(&app, &anna, &change).await;
        assert_eq!(refused(&response), (StatusCode::CONFLICT, "asset_trashed".to_owned(), json!([trashed])));
    }
    let fixed = "SELECT count(*) FROM assets WHERE capture_fixed = 1 OR location_fixed = 1";
    assert_eq!(app.query_i64(fixed, []).await, 0);

    shared_with(&app, &anna, &[&ben]).await;
    move_to(&app, &anna, &[own], "shared").await;
    applied(&app, &ben, &json!({ "type": "removeLocation", "assetIds": [own] })).await;
    assert_eq!(shown(&app, &anna, own).await["location"], Value::Null, "a member corrects it for every member");
}

#[tokio::test]
async fn a_corrected_location_wins_over_the_file_and_leaves_the_time_alone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    app.sql("UPDATE assets SET capture_source = 'gps'", []).await;
    find_places(&app).await;
    let in_munich = shown(&app, &anna, asset).await;
    assert_eq!((&in_munich["place"]["city"], &in_munich["locationCorrection"]), (&json!("Munich"), &Value::Null));

    let change = json!({
        "type": "setLocation", "assetIds": [asset], "latitude": LISBON.0, "longitude": LISBON.1,
    });
    applied(&app, &anna, &change).await;
    let moving = shown(&app, &anna, asset).await;
    assert_eq!(moving["place"], Value::Null, "not Munich while the place is looked up");
    assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'find_places' AND priority = 0", []).await, 1);
    find_places(&app).await;

    let in_lisbon = shown(&app, &anna, asset).await;
    assert_eq!(in_lisbon["location"], json!({ "latitude": LISBON.0, "longitude": LISBON.1, "altitude": null }));
    assert_eq!(in_lisbon["place"]["city"], "Lisbon");
    assert_eq!(in_lisbon["locationCorrection"]["original"], in_munich["location"]);
    assert_eq!(in_lisbon["capture"], in_munich["capture"], "neither the wall clock nor the offset moves");
    let places = get(&app, &anna, "/api/places?scope=all").await;
    assert_eq!((places.as_array().map(Vec::len), &places[0]["place"]["city"]), (Some(1), &json!("Lisbon")));

    applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;
    find_places(&app).await;
    let removed = shown(&app, &anna, asset).await;
    assert_eq!((&removed["location"], &removed["place"]), (&Value::Null, &Value::Null));
    assert_eq!(removed["locationCorrection"]["original"], in_munich["location"]);

    applied(&app, &anna, &json!({ "type": "resetLocation", "assetIds": [asset] })).await;
    find_places(&app).await;
    let reset = shown(&app, &anna, asset).await;
    for field in ["location", "place", "locationCorrection", "capture"] {
        assert_eq!(reset[field], in_munich[field], "{field}");
    }
}

#[tokio::test]
async fn a_location_removed_while_its_place_is_looked_up_gets_none() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    let batch = app.store().read(|conn| Ok::<_, Error>(db::places::unchecked(conn, 10)?)).await.expect("unchecked");
    applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;

    let munich = crate::geocoding::embedded().nearest(MUNICH.0, MUNICH.1);
    app.store()
        .write(move |tx| {
            let mut seq = db::places::Seq::default();
            Ok::<_, Error>(db::places::record(tx, &batch[0], munich.as_ref(), &mut seq)?)
        })
        .await
        .expect("recorded");

    assert_eq!(shown(&app, &anna, asset).await["place"], Value::Null);
}

#[tokio::test]
async fn reading_the_files_again_keeps_corrections_and_a_reset_then_takes_what_they_say_now() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    let refresh = async || {
        app.store().write(move |tx| Ok::<_, Error>(db::assets::refresh(tx, asset).map(drop)?)).await.expect("refresh");
    };
    applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [asset], "seconds": 3600 })).await;
    applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;
    let corrected = shown(&app, &anna, asset).await;

    app.sql("UPDATE resources SET captured_local = captured_local + 86400, captured_offset = 0", []).await;
    refresh().await;

    let read_again = shown(&app, &anna, asset).await;
    assert_eq!((&read_again["capture"], &read_again["location"]), (&corrected["capture"], &Value::Null));
    let says = capture("2024-05-16T12:00:00.000000000", Some(0), "offset");
    assert_eq!(read_again["captureCorrection"]["original"], says);
    applied(&app, &anna, &json!({ "type": "resetCaptureTime", "assetIds": [asset] })).await;
    assert_eq!(shown(&app, &anna, asset).await["capture"], says);
    app.sql("UPDATE resources SET captured_local = captured_local - 86400", []).await;
    refresh().await;
    assert_eq!(shown(&app, &anna, asset).await["capture"], capture(NOON, Some(0), "offset"), "the files decide again");
}

#[tokio::test]
async fn an_undo_restores_what_each_asset_had_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let (corrected, plain) = (photo(&app, &anna, 1, Some(MAY)).await, photo(&app, &anna, 2, Some(MAY + DAY)).await);
    applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [corrected], "seconds": -60 })).await;
    applied(&app, &anna, &json!({ "type": "setLocation", "assetIds": [corrected], "latitude": 1.5, "longitude": 2.5 }))
        .await;
    let states = async || {
        let mut states = Vec::new();
        for asset in [corrected, plain] {
            let mut detail = shown(&app, &anna, asset).await;
            detail.as_object_mut().expect("an object").remove("place");
            states.push(detail);
        }
        states
    };
    let before = states().await;
    let both = json!([corrected, plain]);

    for change in [
        json!({ "type": "setCaptureTime", "assetIds": both, "local": "1999-12-31T23:59:59.000000000" }),
        json!({ "type": "setCaptureOffset", "assetIds": both, "offsetSeconds": 0 }),
        json!({ "type": "resetCaptureTime", "assetIds": both }),
        json!({ "type": "setLocation", "assetIds": both, "latitude": 10, "longitude": 20 }),
        json!({ "type": "removeLocation", "assetIds": both }),
        json!({ "type": "resetLocation", "assetIds": both }),
    ] {
        let id = applied(&app, &anna, &change).await;
        assert_ne!(states().await, before, "{change}");
        assert_eq!(undo(&app, &ben, id).await.error(), "correction_not_found", "someone else's command");
        assert_eq!(undo(&app, &anna, id).await.status, StatusCode::OK, "{change}");
        assert_eq!(states().await, before, "{change}");
        assert_eq!(undo(&app, &anna, id).await.error(), "correction_not_found", "only once");
    }
    assert_eq!(undo(&app, &anna, Uuid::now_v7()).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_undo_leaves_later_corrections_and_other_fields_alone() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    let first = applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [asset], "seconds": 60 })).await;
    let second = applied(&app, &anna, &json!({ "type": "shiftCaptureTime", "assetIds": [asset], "seconds": 60 })).await;
    applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;
    let of = async || shown(&app, &anna, asset).await["capture"]["local"].clone();

    assert_eq!(undo(&app, &anna, first).await.status, StatusCode::OK);
    assert_eq!(of().await, "2024-05-15T12:02:00.000000000", "the later correction stays");
    assert_eq!(undo(&app, &anna, second).await.status, StatusCode::OK);
    assert_eq!(of().await, NOON, "undoing it too leads back to the start");
    let detail = shown(&app, &anna, asset).await;
    assert_eq!((&detail["captureCorrection"], &detail["location"]), (&Value::Null, &Value::Null));
}

#[tokio::test]
async fn an_undo_reaches_the_trash_leaves_out_what_is_deleted_and_ends_with_its_command() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (kept, trashed) = (photo(&app, &anna, 1, Some(MAY)).await, photo(&app, &anna, 2, Some(MAY)).await);
    let purged = photo(&app, &anna, 3, Some(MAY)).await;
    let shift = json!({ "type": "shiftCaptureTime", "assetIds": [kept, trashed, purged], "seconds": 60 });
    let id = applied(&app, &anna, &shift).await;
    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed, purged] })).await;
    applied(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [purged] })).await;

    assert_eq!(undo(&app, &anna, id).await.status, StatusCode::OK);

    applied(&app, &anna, &json!({ "type": "restore", "assetIds": [trashed] })).await;
    for asset in [kept, trashed] {
        let detail = shown(&app, &anna, asset).await;
        assert_eq!((&detail["captureCorrection"], &detail["capture"]["local"]), (&Value::Null, &json!(NOON)));
    }

    let id = applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [kept] })).await;
    app.store().write(|tx| Ok::<_, Error>(db::commands::prune(tx, i64::MAX)?)).await.expect("pruned");
    assert_eq!(app.query_i64("SELECT count(*) FROM replaced_corrections", []).await, 0);
    assert_eq!(undo(&app, &anna, id).await.error(), "correction_not_found");
}

#[tokio::test]
async fn an_undo_leaves_out_what_its_user_no_longer_sees() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (stays, leaves) = (photo(&app, &anna, 1, Some(MAY)).await, photo(&app, &anna, 2, Some(MAY)).await);
    move_to(&app, &anna, &[stays, leaves], "shared").await;
    let location = json!({ "type": "setLocation", "assetIds": [stays, leaves], "latitude": 1.5, "longitude": 2.5 });
    let id = applied(&app, &ben, &location).await;
    move_to(&app, &anna, &[leaves], "personal").await;

    assert_eq!(undo(&app, &ben, id).await.status, StatusCode::OK);

    assert_eq!(shown(&app, &ben, stays).await["locationCorrection"], Value::Null);
    assert_eq!(shown(&app, &anna, leaves).await["location"]["latitude"], 1.5, "nobody else's asset changes");
    assert_eq!(undo(&app, &ben, id).await.error(), "correction_not_found", "nothing left that they see");
    move_to(&app, &anna, &[leaves], "shared").await;
    assert_eq!(undo(&app, &ben, id).await.status, StatusCode::OK, "seen again, it can still be undone");
    assert_eq!(shown(&app, &anna, leaves).await["locationCorrection"], Value::Null);
}

#[tokio::test]
async fn a_retry_corrects_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, 1, Some(MAY)).await;
    let body = json!({
        "id": Uuid::now_v7(), "command": { "type": "shiftCaptureTime", "assetIds": [asset], "seconds": 3600 },
    });

    for _ in 0..2 {
        let response = app.send(request(Method::POST, "/api/commands").session(&anna).json(&body)).await;
        assert_eq!(response.status, StatusCode::OK);
    }

    assert_eq!(shown(&app, &anna, asset).await["capture"]["local"], "2024-05-15T13:00:00.000000000");
}

#[tokio::test]
async fn a_corrected_asset_stays_in_its_library_its_stack_and_its_copies_follow_only_on_leaving() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    app.sql(
        "INSERT INTO contribution_rules (id, user_id, start_date, camera_only, created_at) \
         SELECT 'r', id, '2020-01-01', 0, 0 FROM users WHERE username = 'anna'",
        [],
    )
    .await;
    // The same file, once in each library.
    let personal = photo(&app, &anna, 1, Some(MAY - 20 * 365 * DAY)).await;
    let shared = photo(&app, &anna, 1, Some(MAY)).await;
    let other = photo(&app, &anna, 2, Some(MAY + 1)).await;
    move_to(&app, &anna, &[shared, other], "shared").await;
    let burst = stack(&app, &[shared, other], other).await;
    let library = |asset: Uuid| {
        let app = &app;
        let anna = &anna;
        async move { shown(app, anna, asset).await["libraryId"].clone() }
    };
    let (personal_library, shared_library) = (library(personal).await, library(shared).await);

    applied(&app, &anna, &json!({ "type": "setCaptureTime", "assetIds": [personal], "local": NOON })).await;
    applied(
        &app,
        &anna,
        &json!({ "type": "setCaptureTime", "assetIds": [shared], "local": "1990-01-01T00:00:00.000000000" }),
    )
    .await;

    assert_eq!(library(personal).await, personal_library, "a rule that matches now shares nothing");
    assert_eq!(library(shared).await, shared_library, "one that no longer matches withdraws nothing");
    assert_eq!(shown(&app, &anna, personal).await["capture"]["local"], NOON, "each copy has its own correction");
    let stacked = get(&app, &anna, &format!("/api/timeline/stacks/{burst}?scope=shared")).await;
    assert_eq!(stacked["assets"].as_array().map(Vec::len), Some(2), "the stack holds");

    applied(&app, &anna, &json!({ "type": "removeLocation", "assetIds": [shared] })).await;
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let copied = "SELECT count(*) FROM assets a JOIN libraries l ON l.id = a.library_id AND l.owner_id = ?1 \
                  WHERE a.capture_fixed = 1 AND a.captured_local = 631152000 AND a.location_fixed = 1 \
                    AND a.latitude IS NULL";
    assert_eq!(app.query_i64(copied, [ben.id.clone()]).await, 1, "a copy taken along keeps the corrections");
}
