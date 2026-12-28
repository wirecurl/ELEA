//! Stars and keywords, as files bring them and as members set them, through the API.

use axum::http::{Method, StatusCode};
use elea_protocol::ResourceRole::Photo;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::leave;
use crate::api::timeline::tests::get;
use crate::api::{asset, command, command_with, move_to, shared_with, shown};
use crate::jobs::{Job, run_now};
use crate::testing::{Session, TestApp, fixtures, request};

/// What makes a RAW and a JPEG one photo.
pub(super) const SHOT: [&str; 4] =
    ["-Make=Canon", "-Model=R5", "-DateTimeOriginal=2024:05:01 12:00:00", "-SubSecTimeOriginal=42"];

pub(super) fn rating(assets: &[Uuid], stars: Option<u8>) -> Value {
    json!({ "type": "setRating", "assetIds": assets, "rating": stars })
}

pub(super) fn keywords(assets: &[Uuid], add: &[&str], remove: &[&str]) -> Value {
    json!({ "type": "changeKeywords", "assetIds": assets, "add": add, "remove": remove })
}

pub(super) async fn run(app: &TestApp, session: &Session, body: &Value) {
    let response = command(app, session, body).await;
    assert_eq!(response.status, StatusCode::OK, "{body}: {:?}", response.body);
}

/// The stars and the keywords of an asset as the user is told.
pub(super) async fn labels(app: &TestApp, session: &Session, asset: Uuid) -> (Value, Value) {
    let shown = shown(app, session, asset).await;
    (shown["rating"].clone(), shown["keywords"].clone())
}

pub(super) async fn seq(app: &TestApp, asset: Uuid) -> i64 {
    app.query_i64("SELECT seq FROM assets WHERE id = ?1", [asset.to_string()]).await
}

/// A photo whose file has these tags.
pub(super) async fn tagged(app: &TestApp, session: &Session, seed: u32, tags: &[&str]) -> Uuid {
    let dir = tempfile::tempdir().expect("directory");
    let file = fixtures::picture(dir.path(), "a.jpg", seed);
    fixtures::tag(&file, tags);
    app.ingest(&session.id, &file, Photo, "a.jpg").await
}

#[tokio::test]
async fn a_photo_arrives_with_the_stars_and_keywords_of_its_file() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = tagged(&app, &anna, 1, &["-XMP:Rating=4", "-XMP:Subject=See", "-XMP:Subject=Ausflug 2024"]).await;
    let rejected = tagged(&app, &anna, 2, &["-XMP:Rating=-1"]).await;

    assert_eq!(labels(&app, &anna, photo).await, (json!(4), json!(["Ausflug 2024", "See"])));
    assert_eq!(labels(&app, &anna, rejected).await, (Value::Null, json!([])));
    let synced = get(&app, &anna, "/api/sync").await;
    let told = synced["assets"].as_array().expect("assets").iter().find(|asset| asset["id"] == json!(photo));
    let told = told.expect("the photo");
    assert_eq!((&told["rating"], &told["keywords"]), (&json!(4), &json!(["Ausflug 2024", "See"])));
    assert_eq!(app.query_i64("SELECT count(*) FROM asset_labels_pending", []).await, 0);
}

#[tokio::test]
async fn every_member_sets_them_and_only_what_changes_something_is_told() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
    move_to(&app, &anna, &[first, second], "shared").await;

    run(&app, &anna, &rating(&[first, second], Some(5))).await;
    run(&app, &anna, &keywords(&[first], &["  Am   See ", "am see", "Käse"], &[])).await;
    run(&app, &ben, &keywords(&[first, second], &["KA\u{308}SE", "Zoo"], &["AM SEE", "unknown"])).await;
    run(&app, &ben, &rating(&[second], None)).await;

    assert_eq!(labels(&app, &anna, first).await, (json!(5), json!(["Käse", "Zoo"])), "as it was written first");
    assert_eq!(labels(&app, &ben, second).await, (Value::Null, json!(["KÄSE", "Zoo"])));
    let before = seq(&app, first).await;
    for nothing in
        [rating(&[first], Some(5)), keywords(&[first], &["zoo"], &["Am See", "unknown"]), rating(&[first], Some(5))]
    {
        run(&app, &anna, &nothing).await;
        assert_eq!(seq(&app, first).await, before, "{nothing}");
    }
    run(&app, &anna, &keywords(&[first], &["Am See"], &[])).await;
    assert!(seq(&app, first).await > before);
    assert_eq!(labels(&app, &anna, first).await.1, json!(["Am See", "Käse", "Zoo"]), "what was taken away may return");
}

#[tokio::test]
async fn those_of_a_selection_are_told_at_once_to_who_may_change_them() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (first, second, third) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
    run(&app, &anna, &rating(&[first, second], Some(4))).await;
    run(&app, &anna, &rating(&[second], None)).await;
    run(&app, &anna, &keywords(&[second], &["Zoo", "am See", "Boot"], &[])).await;
    run(&app, &anna, &keywords(&[second], &[], &["zoo"])).await;
    let of = async |session: &Session, assets: &[Uuid]| {
        let body = json!({ "assetIds": assets });
        app.send(request(Method::POST, "/api/assets/labels").session(session).json(&body)).await
    };

    let told = of(&anna, &[third, second, first, second]).await;
    let expected = json!([
        { "assetId": third, "rating": null, "keywords": [] },
        { "assetId": second, "rating": null, "keywords": ["am See", "Boot"] },
        { "assetId": first, "rating": 4, "keywords": [] },
    ]);
    assert_eq!((told.status, told.json()), (StatusCode::OK, expected));

    let refused = of(&ben, &[first]).await;
    assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "assets_not_found".to_owned()));
    run(&app, &anna, &json!({ "type": "trash", "assetIds": [first] })).await;
    let refused = of(&anna, &[first, second]).await;
    assert_eq!((refused.status, refused.error()), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
    assert_eq!(refused.json()["assetIds"], json!([first]));
    for wrong in [vec![], (0..1001).map(|_| Uuid::now_v7()).collect()] {
        assert_eq!(of(&anna, &wrong).await.status, StatusCode::BAD_REQUEST, "{} assets", wrong.len());
    }
}

#[tokio::test]
async fn a_command_sent_again_after_another_changes_nothing() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = asset(&app, &anna).await;
    let (stars, words) = (Uuid::now_v7(), Uuid::now_v7());
    command_with(&app, &anna, stars, &rating(&[photo], Some(2))).await;
    command_with(&app, &anna, words, &keywords(&[photo], &["Zoo"], &[])).await;
    run(&app, &anna, &rating(&[photo], Some(3))).await;
    run(&app, &anna, &keywords(&[photo], &[], &["Zoo"])).await;

    let again = command_with(&app, &anna, stars, &rating(&[photo], Some(2))).await;
    assert_eq!(again.status, StatusCode::OK);
    let again = command_with(&app, &anna, words, &keywords(&[photo], &["Zoo"], &[])).await;
    assert_eq!(again.status, StatusCode::OK);

    assert_eq!(labels(&app, &anna, photo).await, (json!(3), json!([])));
}

#[tokio::test]
async fn what_makes_no_sense_or_is_somebody_elses_or_in_the_trash_is_refused_as_a_whole() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (photo, trashed) = (asset(&app, &anna).await, asset(&app, &anna).await);
    let bens = asset(&app, &ben).await;
    run(&app, &anna, &json!({ "type": "trash", "assetIds": [trashed] })).await;

    for (asset, code) in [
        (bens, (StatusCode::NOT_FOUND, "assets_not_found")),
        (Uuid::now_v7(), (StatusCode::NOT_FOUND, "assets_not_found")),
        (trashed, (StatusCode::CONFLICT, "asset_trashed")),
    ] {
        for body in [rating(&[photo, asset], Some(1)), keywords(&[photo, asset], &["Zoo"], &[])] {
            let refused = command(&app, &anna, &body).await;
            assert_eq!((refused.status, &*refused.error()), code, "{body}");
            assert_eq!(refused.json()["assetIds"], json!([asset]));
        }
    }
    let many: Vec<String> = (0..101).map(|number| number.to_string()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let long = "ü".repeat(101);
    for (body, code) in [
        (rating(&[photo], Some(0)), "invalid_rating"),
        (rating(&[photo], Some(6)), "invalid_rating"),
        (json!({ "type": "setRating", "assetIds": [photo], "rating": -1 }), "invalid_request"),
        (rating(&[], Some(1)), "invalid_request"),
        (keywords(&[photo], &[" "], &[]), "invalid_keyword"),
        (keywords(&[photo], &["a\u{7}"], &[]), "invalid_keyword"),
        (keywords(&[photo], &[&long], &[]), "invalid_keyword"),
        (keywords(&[photo], &[], &[""]), "invalid_keyword"),
        (keywords(&[photo], &[], &[]), "invalid_request"),
        (keywords(&[photo], &many, &[]), "invalid_request"),
    ] {
        let refused = command(&app, &anna, &body).await;
        assert_eq!((refused.status, &*refused.error()), (StatusCode::BAD_REQUEST, code), "{body}");
    }
    let rows = "SELECT (SELECT count(*) FROM asset_ratings) + (SELECT count(*) FROM asset_keywords)";
    assert_eq!(app.query_i64(rows, []).await, 0);
    run(&app, &anna, &keywords(&[photo], &[&"ü".repeat(100)], &[])).await;
}

#[tokio::test]
async fn a_file_that_joins_the_photo_later_adds_only_what_nobody_decided() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let jpeg = fixtures::picture(dir.path(), "IMG_1.jpg", 1);
    fixtures::tag(&jpeg, &[&SHOT[..], &["-XMP:Subject=See", "-XMP:Subject=Zoo"]].concat());
    let photo = app.ingest(&anna.id, &jpeg, Photo, "IMG_1.jpg").await;
    run(&app, &anna, &rating(&[photo], None)).await;
    run(&app, &anna, &keywords(&[photo], &[], &["Zoo"])).await;

    let raw = ["-XMP:Subject=ZOO", "-XMP:Subject=Raw", "-XMP:Rating=3"];
    let raw = fixtures::raw(dir.path(), "IMG_1.dng", 1, &[&SHOT[..], &raw].concat());
    assert_eq!(app.ingest(&anna.id, &raw, Photo, "IMG_1.dng").await, photo, "one photo");

    assert_eq!(labels(&app, &anna, photo).await, (Value::Null, json!(["Raw", "See"])));
}

#[tokio::test]
async fn photos_from_before_get_theirs_later_and_only_those_with_some_are_told() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let with = tagged(&app, &anna, 1, &["-XMP:Rating=2", "-XMP:Subject=Zoo"]).await;
    let without = tagged(&app, &anna, 2, &["-Artist=x"]).await;
    let decided = tagged(&app, &anna, 3, &["-XMP:Rating=2", "-XMP:Subject=Zoo"]).await;
    app.sql("DELETE FROM asset_ratings", []).await;
    app.sql("DELETE FROM asset_keywords", []).await;
    app.sql("INSERT INTO asset_labels_pending (asset_id) SELECT id FROM assets", []).await;
    run(&app, &anna, &rating(&[decided], Some(5))).await;
    let before = (seq(&app, with).await, seq(&app, without).await);

    run_now(app.state(), Job::ReadLabels).await.expect("read");

    assert_eq!(labels(&app, &anna, with).await, (json!(2), json!(["Zoo"])));
    assert_eq!(labels(&app, &anna, decided).await, (json!(5), json!(["Zoo"])));
    assert!(seq(&app, with).await > before.0);
    assert_eq!(seq(&app, without).await, before.1);
    assert!(*app.state().changes().borrow() >= app.latest(&anna).await, "event streams wake");
    let left = "SELECT (SELECT count(*) FROM asset_labels_pending) \
                + (SELECT count(*) FROM jobs WHERE kind = 'read_labels')";
    assert_eq!(app.query_i64(left, []).await, 0);
    run_now(app.state(), Job::ReadLabels).await.expect("nothing left to do");
}

#[tokio::test]
async fn a_full_batch_is_followed_by_the_next() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = asset(&app, &anna).await;
    app.sql(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200) \
         INSERT INTO assets (id, library_id, contributor_id, kind, camera_photo, created_at, seq) \
         SELECT 'ffffffff-ffff-7fff-bfff-' || printf('%012x', i), library_id, contributor_id, kind, 1, 0, 1 \
         FROM n, assets a WHERE a.id = ?1",
        [photo.to_string()],
    )
    .await;
    app.sql("INSERT INTO asset_labels_pending (asset_id) SELECT id FROM assets", []).await;
    let left = async || {
        let queued = app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'read_labels'", []).await;
        (app.query_i64("SELECT count(*) FROM asset_labels_pending", []).await, queued)
    };

    run_now(app.state(), Job::ReadLabels).await.expect("read");
    assert_eq!(left().await, (1, 1));
}

#[tokio::test]
async fn they_go_with_the_copies_of_a_member_who_leaves() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let photo = tagged(&app, &anna, 1, &["-XMP:Subject=See", "-XMP:Subject=Zoo"]).await;
    move_to(&app, &anna, &[photo], "shared").await;
    run(&app, &ben, &rating(&[photo], Some(4))).await;
    run(&app, &ben, &keywords(&[photo], &[], &["Zoo"])).await;

    assert!(leave(&app, &ben, "everything").await.status.is_success());

    let kept = get(&app, &ben, "/api/sync").await["assets"][0].clone();
    assert_ne!(kept["id"], json!(photo), "a copy");
    assert_eq!((&kept["rating"], &kept["keywords"]), (&json!(4), &json!(["See"])));
    let removed = "SELECT count(*) FROM asset_keywords WHERE key = 'zoo' AND belongs = 0";
    assert_eq!(app.query_i64(removed, []).await, 2, "nor does a file bring it back there");
}

#[tokio::test]
async fn the_kept_duplicate_takes_over_what_nobody_took_from_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (kept, good, better) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
    run(&app, &anna, &keywords(&[kept], &["Zoo", "See"], &[])).await;
    run(&app, &anna, &keywords(&[kept], &[], &["Zoo"])).await;
    run(&app, &anna, &keywords(&[good], &["zoo", "Affe"], &[])).await;
    run(&app, &anna, &keywords(&[better], &["AFFE", "Bär"], &["See"])).await;
    run(&app, &anna, &rating(&[good], Some(3))).await;
    run(&app, &anna, &rating(&[better], Some(4))).await;
    let merge = |group: Uuid, assets: [Uuid; 3]| json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": assets, "keepAssetId": kept });

    let first = group(&app, "similar", &[kept, good, better]).await;
    run(&app, &anna, &merge(first, [kept, good, better])).await;

    let (stars, words) = labels(&app, &anna, kept).await;
    assert_eq!(stars, json!(4));
    assert_eq!(words, json!(["Affe", "Bär", "See"]));

    let (none, starred) = (asset(&app, &anna).await, asset(&app, &anna).await);
    run(&app, &anna, &rating(&[none], None)).await;
    run(&app, &anna, &rating(&[starred], Some(5))).await;
    let second = group(&app, "similar", &[none, starred]).await;
    let body =
        json!({ "type": "mergeDuplicates", "groupId": second, "assetIds": [none, starred], "keepAssetId": none });
    run(&app, &anna, &body).await;
    assert_eq!(labels(&app, &anna, none).await.0, Value::Null, "somebody took them away");
}

#[tokio::test]
async fn a_search_finds_keywords_and_says_which() {
    let app = TestApp::new();
    app.install_models();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (both, beach, bens) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &ben).await);
    run(&app, &anna, &json!({ "type": "setCaption", "assetId": both, "caption": "Am Strand" })).await;
    run(&app, &anna, &keywords(&[both, beach], &["Käse", "Langer Strand"], &[])).await;
    run(&app, &ben, &keywords(&[bens], &["Strand"], &[])).await;
    let search = async |text: &str| {
        let body = json!({ "text": text, "scope": "all" });
        app.send(request(Method::POST, "/api/search").session(&anna).json(&body)).await.json()
    };
    let part = |text: &str, found: bool| json!({ "text": text, "found": found });

    let found = search("strand").await;

    assert_eq!(found["total"], 2);
    let of = |asset: Uuid| {
        let texts = found["texts"].as_array().expect("texts");
        texts.iter().find(|text| text["assetId"] == json!(asset)).expect("found by its text").clone()
    };
    assert_eq!(of(beach)["rows"], json!([]));
    assert_eq!(of(beach)["keyword"], json!([part("Langer ", false), part("Strand", true)]));
    assert_eq!(of(both)["rows"], json!([{ "source": "caption", "parts": [part("Am ", false), part("Strand", true)] }]));
    assert_eq!(of(both)["keyword"], json!([part("Langer ", false), part("Strand", true)]));
    assert_eq!(search("kase").await["total"], search("käse").await["total"]);

    run(&app, &anna, &keywords(&[both, beach], &[], &["langer strand"])).await;
    let found = search("strand").await;
    assert_eq!((&found["total"], &found["assets"][0]["id"]), (&json!(1), &json!(both)), "by its caption");
    assert_eq!(found["texts"][0].get("keyword"), None);
    run(&app, &anna, &json!({ "type": "setCaption", "assetId": both, "caption": null })).await;
    assert_eq!(search("strand").await["total"], 0);
    assert_eq!(search("käse").await["total"], 2, "the caption did not take them along");
}

#[tokio::test]
async fn the_keywords_are_those_of_the_photos_the_user_sees() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let mut photos = Vec::new();
    for _ in 0..5 {
        photos.push(asset(&app, &anna).await);
    }
    let bens = asset(&app, &ben).await;
    run(&app, &anna, &keywords(&photos[..1], &["Zoo", "Gone"], &[])).await;
    run(&app, &anna, &keywords(&photos[..1], &[], &["Gone"])).await;
    run(&app, &anna, &keywords(&photos[1..3], &["ZOO", "See"], &[])).await;
    run(&app, &anna, &keywords(&photos[3..], &["Zoo", "Hidden"], &[])).await;
    run(&app, &anna, &json!({ "type": "setArchived", "assetIds": [photos[3]], "archived": true })).await;
    run(&app, &anna, &json!({ "type": "trash", "assetIds": [photos[4]] })).await;
    run(&app, &ben, &keywords(&[bens], &["Ben"], &[])).await;

    assert_eq!(
        get(&app, &anna, "/api/keywords?scope=all").await,
        json!([{ "name": "Zoo", "assetCount": 3 }, { "name": "See", "assetCount": 2 }]),
        "as the oldest photo spells it"
    );
    assert_eq!(get(&app, &anna, "/api/keywords?scope=shared").await, json!([]));
    assert_eq!(get(&app, &ben, "/api/keywords?scope=personal").await, json!([{ "name": "Ben", "assetCount": 1 }]));
}
