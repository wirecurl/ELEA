//! What a photo gets from the `.xmp` files beside it, against what is in the photo and what members set by hand.

use elea_protocol::ResourceRole::Photo;
use serde_json::{Value, json};
use uuid::Uuid;

use super::label_tests::{SHOT, keywords, labels, rating, run, seq, tagged};
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::leave;
use crate::api::timeline::tests::get;
use crate::api::{asset, move_to, shared_with, shown};
use crate::db;
use crate::db::immich::Fields;
use crate::error::Error;
use crate::ingest::Outcome;
use crate::jobs::{Job, run_now};
use crate::testing::{Session, TestApp, fixtures};

/// An `.xmp` file written on that day of 2025 with these stars, keywords and caption.
fn xmp(day: u32, stars: Option<i32>, words: &[&str], caption: Option<&str>) -> String {
    let words = words.join("</rdf:li><rdf:li>");
    let words = if words.is_empty() { words } else { format!("<rdf:li>{words}</rdf:li>") };
    let stars = stars.map_or_else(String::new, |stars| format!("<xmp:Rating>{stars}</xmp:Rating>"));
    let caption = caption.map_or_else(String::new, |caption| {
        format!("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{caption}</rdf:li></rdf:Alt></dc:description>")
    });
    fixtures::xmp(&format!(
        "<xmp:MetadataDate>2025-01-{day:02}T12:00:00Z</xmp:MetadataDate>\
         <dc:subject><rdf:Bag>{words}</rdf:Bag></dc:subject>{stars}{caption}"
    ))
}

fn caption(asset: Uuid, caption: Option<&str>) -> Value {
    json!({ "type": "setCaption", "assetId": asset, "caption": caption })
}

/// The stars, the keywords and the caption of a photo as the user is told.
async fn told(app: &TestApp, session: &Session, photo: Uuid) -> (Value, Value, Value) {
    let shown = shown(app, session, photo).await;
    (shown["rating"].clone(), shown["keywords"].clone(), shown["caption"].clone())
}

#[tokio::test]
async fn the_newest_one_counts_whenever_it_comes() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = asset(&app, &anna).await;

    let first = app.sidecar(&anna.id, photo, &xmp(10, Some(3), &["See", "Zoo"], Some("Am See"))).await;
    assert_eq!((first.outcome, first.told.news, first.told.caption_cut), (Outcome::Extended, true, false));
    assert_eq!(told(&app, &anna, photo).await, (json!(3), json!(["See", "Zoo"]), json!("Am See")));

    let older = app.sidecar(&anna.id, photo, &xmp(9, Some(5), &["Alt"], Some("Alt"))).await;
    assert_eq!((older.outcome, older.told.news), (Outcome::Extended, false));
    let before = seq(&app, photo).await;
    let again = app.sidecar(&anna.id, photo, &xmp(10, Some(3), &["See", "Zoo"], Some("Am See"))).await;
    assert_eq!((again.outcome, again.told.news), (Outcome::AlreadyPresent, false));
    assert_eq!(seq(&app, photo).await, before, "nothing to tell");
    assert_eq!(told(&app, &anna, photo).await, (json!(3), json!(["See", "Zoo"]), json!("Am See")));

    let newer = app.sidecar(&anna.id, photo, &xmp(11, Some(4), &["Zoo", "Affe"], Some("Im Zoo"))).await;
    assert!(newer.told.news);
    assert_eq!(told(&app, &anna, photo).await, (json!(4), json!(["Affe", "Zoo"]), json!("Im Zoo")));

    app.sidecar(&anna.id, photo, &xmp(12, None, &[], None)).await;
    assert_eq!(told(&app, &anna, photo).await, (Value::Null, json!([]), Value::Null));
    app.sidecar(&anna.id, photo, &xmp(13, None, &[], Some("Doch"))).await;
    assert_eq!(told(&app, &anna, photo).await.2, json!("Doch"));
    assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE role = 'sidecar'", []).await, 5, "all are kept");
}

#[tokio::test]
async fn it_stands_above_the_photo_where_it_speaks_of_the_same() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = tagged(&app, &anna, 1, &["-XMP:Rating=4", "-XMP:Subject=See"]).await;

    for (day, stars, expected) in [
        (1, Some(2), json!(2)),
        (2, None, json!(4)),
        (3, Some(0), Value::Null),
        (4, None, json!(4)),
        (5, Some(-1), Value::Null),
    ] {
        app.sidecar(&anna.id, photo, &xmp(day, stars, &["Zoo"], None)).await;
        assert_eq!(labels(&app, &anna, photo).await, (expected, json!(["See", "Zoo"])), "{stars:?}");
    }
    app.sidecar(&anna.id, photo, &xmp(6, Some(1), &["SEE"], None)).await;
    assert_eq!(labels(&app, &anna, photo).await, (json!(1), json!(["See"])), "as it was written first");
}

#[tokio::test]
async fn a_photo_that_joins_later_does_not_outdo_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let jpeg = fixtures::picture(dir.path(), "IMG_1.jpg", 1);
    fixtures::tag(&jpeg, &SHOT);
    let photo = app.ingest(&anna.id, &jpeg, Photo, "IMG_1.jpg").await;
    app.sidecar(&anna.id, photo, &xmp(1, Some(0), &["Zoo"], None)).await;

    let raw = fixtures::raw(dir.path(), "IMG_1.dng", 1, &[&SHOT[..], &["-XMP:Rating=3", "-XMP:Subject=Raw"]].concat());
    assert_eq!(app.ingest(&anna.id, &raw, Photo, "IMG_1.dng").await, photo, "one photo");

    assert_eq!(labels(&app, &anna, photo).await, (Value::Null, json!(["Raw", "Zoo"])));
}

/// What somebody set or cleared by hand neither the same file brings back nor a newer one.
#[tokio::test]
async fn what_was_set_or_cleared_by_hand_stays() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let first = xmp(1, Some(3), &["See", "Zoo"], Some("Am See"));
    let newer = xmp(2, Some(5), &["See", "Neu"], Some("Neuer"));
    let from_newer = (json!(5), json!(["Neu", "See"]), json!("Neuer"));
    for (name, by_hand, expected) in [
        (
            "stars set",
            rating as fn(&[Uuid], Option<u8>) -> Value,
            (json!(2), from_newer.1.clone(), from_newer.2.clone()),
        ),
        ("stars cleared", |assets, _| rating(assets, None), (Value::Null, from_newer.1.clone(), from_newer.2.clone())),
        (
            "the same stars set",
            |assets, _| rating(assets, Some(3)),
            (json!(3), from_newer.1.clone(), from_newer.2.clone()),
        ),
        (
            "a caption written",
            |assets, _| caption(assets[0], Some("Mein")),
            (json!(5), from_newer.1.clone(), json!("Mein")),
        ),
        ("the caption cleared", |assets, _| caption(assets[0], None), (json!(5), from_newer.1.clone(), Value::Null)),
        (
            "a keyword removed",
            |assets, _| keywords(assets, &[], &["See"]),
            (json!(5), json!(["Neu"]), from_newer.2.clone()),
        ),
        (
            "a keyword given again",
            |assets, _| keywords(assets, &["zoo"], &[]),
            (json!(5), json!(["Neu", "See", "Zoo"]), from_newer.2.clone()),
        ),
    ] {
        let photo = asset(&app, &anna).await;
        app.sidecar(&anna.id, photo, &first).await;
        run(&app, &anna, &by_hand(&[photo], Some(2))).await;
        let set = told(&app, &anna, photo).await;

        let again = app.sidecar(&anna.id, photo, &first).await;
        assert_eq!((again.outcome, told(&app, &anna, photo).await), (Outcome::AlreadyPresent, set), "{name}");
        app.sidecar(&anna.id, photo, &newer).await;
        assert_eq!(told(&app, &anna, photo).await, expected, "{name}");
    }
}

#[tokio::test]
async fn what_was_cleared_before_any_file_came_stays_so_too() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = tagged(&app, &anna, 1, &["-XMP:Subject=Zoo", "-XMP:Rating=4"]).await;
    run(&app, &anna, &rating(&[photo], None)).await;
    run(&app, &anna, &keywords(&[photo], &[], &["Zoo"])).await;
    run(&app, &anna, &caption(photo, Some("Mein"))).await;
    run(&app, &anna, &caption(photo, None)).await;

    let came = app.sidecar(&anna.id, photo, &xmp(1, Some(3), &["zoo"], Some("Am See"))).await;

    assert!(!came.told.news);
    assert_eq!(told(&app, &anna, photo).await, (Value::Null, json!([]), Value::Null));
}

/// A client undoes a removal by giving the keyword again, to all photos of the selection at once.
#[tokio::test]
async fn keywords_of_a_selection_and_undone_ones_count_as_given_by_hand() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (named, other) = (asset(&app, &anna).await, asset(&app, &anna).await);
    app.sidecar(&anna.id, named, &xmp(1, None, &["See", "Zoo", "Alt"], None)).await;
    run(&app, &anna, &keywords(&[named, other], &["See"], &[])).await;
    run(&app, &anna, &keywords(&[named], &[], &["Zoo"])).await;
    run(&app, &anna, &keywords(&[named], &["Zoo"], &[])).await;

    for photo in [named, other] {
        app.sidecar(&anna.id, photo, &xmp(2, None, &["Neu"], None)).await;
    }

    assert_eq!(labels(&app, &anna, named).await.1, json!(["Neu", "See", "Zoo"]));
    assert_eq!(labels(&app, &anna, other).await.1, json!(["Neu", "See"]));
}

#[tokio::test]
async fn what_a_duplicate_took_over_stays_when_its_file_changes() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (kept, other) = (asset(&app, &anna).await, asset(&app, &anna).await);
    app.sidecar(&anna.id, kept, &xmp(1, None, &["Beide", "Eigen", "Hand"], None)).await;
    app.sidecar(&anna.id, other, &xmp(1, Some(4), &["Beide", "Fremd"], Some("Am See"))).await;
    run(&app, &anna, &keywords(&[other], &["Hand"], &[])).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    run(&app, &anna, &merge).await;
    let all = json!(["Beide", "Eigen", "Fremd", "Hand"]);
    assert_eq!(told(&app, &anna, kept).await, (json!(4), all, json!("Am See")));

    app.sidecar(&anna.id, kept, &xmp(2, Some(2), &["Neu"], Some("Neuer"))).await;

    assert_eq!(told(&app, &anna, kept).await, (json!(4), json!(["Fremd", "Hand", "Neu"]), json!("Am See")));
}

#[tokio::test]
async fn a_merge_leaves_the_caption_of_the_kept_photo_to_its_file() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (kept, other) = (asset(&app, &anna).await, asset(&app, &anna).await);
    app.sidecar(&anna.id, kept, &xmp(1, None, &[], Some("Am See"))).await;
    let group = group(&app, "similar", &[kept, other]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept });
    run(&app, &anna, &merge).await;

    app.sidecar(&anna.id, kept, &xmp(2, None, &[], Some("Neuer"))).await;

    assert_eq!(told(&app, &anna, kept).await.2, json!("Neuer"));
}

#[tokio::test]
async fn it_goes_with_the_copies_of_a_member_who_leaves() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let photo = asset(&app, &anna).await;
    move_to(&app, &anna, &[photo], "shared").await;
    app.sidecar(&ben.id, photo, &xmp(5, Some(3), &["See", "Zoo", "Alt"], Some("Am See"))).await;
    run(&app, &ben, &keywords(&[photo], &["See"], &["Zoo"])).await;

    assert!(leave(&app, &ben, "everything").await.status.is_success());

    let copy = get(&app, &ben, "/api/sync").await["assets"][0]["id"].as_str().and_then(|id| id.parse().ok());
    let copy: Uuid = copy.expect("a copy");
    assert_ne!(copy, photo);
    app.sidecar(&ben.id, copy, &xmp(4, Some(1), &["Älter"], Some("Älter"))).await;
    assert_eq!(told(&app, &ben, copy).await, (json!(3), json!(["Alt", "See"]), json!("Am See")));
    app.sidecar(&ben.id, copy, &xmp(6, Some(5), &["Neu", "Zoo"], Some("Neuer"))).await;
    assert_eq!(told(&app, &ben, copy).await, (json!(5), json!(["Neu", "See"]), json!("Neuer")));
    assert_eq!(told(&app, &anna, photo).await, (json!(3), json!(["Alt", "See"]), json!("Am See")), "the other stays");
}

#[tokio::test]
async fn a_caption_cleared_by_hand_stays_so_with_the_copy_of_a_member_who_leaves() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let photo = asset(&app, &anna).await;
    move_to(&app, &anna, &[photo], "shared").await;
    app.sidecar(&ben.id, photo, &xmp(5, None, &[], Some("Am See"))).await;
    run(&app, &ben, &caption(photo, None)).await;

    assert!(leave(&app, &ben, "everything").await.status.is_success());

    let copy = get(&app, &ben, "/api/sync").await["assets"][0]["id"].as_str().and_then(|id| id.parse().ok());
    let copy: Uuid = copy.expect("a copy");
    app.sidecar(&ben.id, copy, &xmp(6, None, &["Neu"], Some("Neuer"))).await;
    assert_eq!(told(&app, &ben, copy).await, (Value::Null, json!(["Neu"]), Value::Null));
}

#[tokio::test]
async fn a_caption_from_immich_counts_as_decided() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = asset(&app, &anna).await;
    app.sidecar(&anna.id, photo, &xmp(1, None, &[], Some("Am See"))).await;
    app.store()
        .write(move |tx| {
            let current = db::immich::fields(tx, photo)?;
            let fields = Fields { caption: Some("Immich".to_owned()), ..current.clone() };
            Ok::<_, Error>(db::immich::set_fields(tx, photo, &current, &fields)?)
        })
        .await
        .expect("set");

    app.sidecar(&anna.id, photo, &xmp(2, None, &[], Some("Neuer"))).await;

    assert_eq!(told(&app, &anna, photo).await.2, json!("Immich"));
}

/// Photos from before stars and keywords were read are read later, which must not outdo a file that came meanwhile.
#[tokio::test]
async fn photos_read_later_leave_it_above_them() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = tagged(&app, &anna, 1, &["-XMP:Rating=4", "-XMP:Subject=See"]).await;
    app.sql("DELETE FROM asset_ratings", []).await;
    app.sql("DELETE FROM asset_keywords", []).await;
    app.sql("INSERT INTO asset_labels_pending (asset_id) SELECT id FROM assets", []).await;
    app.sidecar(&anna.id, photo, &xmp(1, Some(0), &["Zoo"], None)).await;

    run_now(app.state(), Job::ReadLabels).await.expect("read");

    assert_eq!(labels(&app, &anna, photo).await, (Value::Null, json!(["See", "Zoo"])));
}

#[tokio::test]
async fn a_time_in_the_future_counts_as_now_and_a_long_caption_is_cut() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photo = asset(&app, &anna).await;
    let long = "ä".repeat(2001);
    let future = xmp(1, Some(3), &[], Some(&long)).replace("2025-01-01", "2999-01-01");

    let came = app.sidecar(&anna.id, photo, &future).await;

    assert!(came.told.news && came.told.caption_cut);
    assert_eq!(told(&app, &anna, photo).await.2, json!("ä".repeat(2000)));
    let written = "SELECT written_at <= CAST(strftime('%s') AS INTEGER) FROM sidecars";
    assert_eq!(app.query_i64(written, []).await, 1);
    let undated = fixtures::xmp("<xmp:Rating>5</xmp:Rating>");
    app.sidecar(&anna.id, photo, &undated).await;
    assert_eq!(labels(&app, &anna, photo).await.0, json!(5), "it came later");
}
