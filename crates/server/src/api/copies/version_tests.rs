//! Copies of a photo in several of its states.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::http::{StatusCode, header};
use elea_protocol::ResourceRole;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::tests::{delete, done, error, get, not_found, order, ordered, step, stored};
use crate::api::album_links::tests::album;
use crate::api::album_members::tests::share;
use crate::api::commands::edit_tests::{self, applied, draw, edit, picture, quarters, set, turned};
use crate::api::commands::mask_tests::masks;
use crate::api::commands::retouch_tests::spots;
use crate::api::commands::subject_tests::{RIGHT, dark, dark_around, find, left};
use crate::api::downloads::tests::unzip;
use crate::api::presets::tests::{SWAP, import};
use crate::api::sensor_light::tests::{SUN, scene};
use crate::derived::Derived;
use crate::jobs::{Derive, DrawCopy, Job, JobError, run_now};
use crate::testing::{Session, TestApp, until};

const TAKEN: [&str; 4] = ["red", "green", "blue", "white"];
const TURNED: [&str; 4] = ["blue", "red", "white", "green"];
const OVER: [&str; 4] = ["white", "blue", "green", "red"];

async fn photo(app: &TestApp, session: &Session, name: &str) -> Uuid {
    let dir = tempfile::tempdir().expect("temporary directory");
    let asset = app.ingest(&session.id, &quarters(dir.path(), 0), ResourceRole::Photo, name).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    asset
}

/// Shows the edit and keeps it under a name.
async fn save(app: &TestApp, session: &Session, asset: Uuid, edit: &Value, name: &str) {
    let mut change = set(asset, edit);
    change["keep"] = json!({ "name": name });
    applied(app, session, &change).await;
}

fn of(asset: Uuid, edits: &[Value]) -> Value {
    let versions: Vec<_> = edits.iter().map(|edit| json!({ "edit": edit })).collect();
    json!({ "assetIds": [asset], "versions": versions })
}

/// Everything there is about the photo, in the database and on the disk.
async fn all_of(app: &TestApp, session: &Session, asset: Uuid) -> (Value, Value, Vec<PathBuf>) {
    let shown = get(app, session, &format!("/api/assets/{asset}")).await.json();
    let history = get(app, session, &format!("/api/assets/{asset}/edits")).await.json();
    (shown, history, below(&app.state().derived().asset_dir(asset)))
}

/// All files in a directory and those in it.
fn below(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() { files.extend(below(&path)) } else { files.push(path) }
    }
    files.sort();
    files
}

#[tokio::test]
async fn a_photo_is_copied_in_each_version_and_stays_as_it_is() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "IMG_7.HEIC.JPG").await;
    save(&app, &anna, asset, &turned(1), "Without Ben").await;
    applied(&app, &anna, &set(asset, &turned(2))).await;
    draw(&app, asset).await;
    let before = all_of(&app, &anna, asset).await;

    for (side, tag) in [(json!(2048), "-2048"), (json!(4096), "-4096"), (Value::Null, "")] {
        let mut body = of(asset, &[turned(0), turned(2), turned(1)]);
        body["longestSide"] = side;
        let id = ordered(&app, &anna, &body).await;
        for _ in 0..3 {
            step(&app, &id).await;
        }
        assert_eq!(done(&app, &anna, &id).await, json!({ "total": 3, "made": 3, "failed": [] }));

        let expected = [((320, 240), TAKEN), ((320, 240), OVER), ((240, 320), TURNED)];
        let names = ["", " (2)", " (3)"].map(|number| format!("IMG_7.HEIC{tag}{number}.jpg"));
        let files = unzip(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await.body);
        assert_eq!(files.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(), names, "in the order asked for");
        for (place, ((_, bytes), looks)) in files.iter().zip(expected).enumerate() {
            let one = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version={place}")).await;
            assert_eq!(picture(&one), looks, "{place}");
            assert_eq!(&one.body, bytes);
            let disposition = one.headers[header::CONTENT_DISPOSITION].to_str().expect("text");
            assert!(disposition.contains(&names[place]), "{disposition}");
        }
        for other in [String::new(), "?version=3".to_owned()] {
            let missing = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}{other}")).await;
            assert_eq!(error(&missing), not_found("asset_not_found"), "{other}");
        }
        assert_eq!(below(&app.state().derived().copies_dir()).len(), 3, "what was drawn for them is gone");
        delete(&app, &anna, &id).await;
    }
    assert_eq!(all_of(&app, &anna, asset).await, before);
}

#[tokio::test]
async fn a_version_that_starts_from_sensor_data_is_copied_with_its_light() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, false).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    let mut darker = turned(0);
    darker["adjustments"] = json!({ "exposure": -2.0, "process": 2 });
    darker["raw"] = json!(1);
    save(&app, &anna, asset, &darker, "Evening").await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;

    let id = ordered(&app, &anna, &of(asset, &[darker])).await;
    step(&app, &id).await;
    let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
    assert_eq!(copy.status, StatusCode::OK, "{:?}", copy.body);
    let copy = image::load_from_memory(&copy.body).expect("a picture").into_rgb8();
    let [red, green, blue] = copy.get_pixel(SUN[0], SUN[1]).0;
    assert!(red > green + 15 && green > blue + 15, "the sun is grey: {red} {green} {blue}");
}

#[tokio::test]
async fn a_version_with_a_mask_of_the_subject_is_copied_only_with_its_map() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "IMG_7.JPG").await;
    let edit = dark_around(&find(&app, asset, left()).await, 0);
    save(&app, &anna, asset, &edit, "Alone").await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;

    let id = ordered(&app, &anna, &of(asset, std::slice::from_ref(&edit))).await;
    step(&app, &id).await;
    let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
    assert_eq!(dark(&copy.body), RIGHT);

    app.sql("DELETE FROM subject_findings", []).await;
    app.sql("DELETE FROM subject_maps", []).await;
    let id = ordered(&app, &anna, &of(asset, &[edit])).await;
    step(&app, &id).await;
    assert_eq!(done(&app, &anna, &id).await["made"], 0);
}

/// Nobody has looked at the data before.
#[tokio::test]
async fn a_version_that_has_no_use_for_the_sensor_data_is_copied_from_the_picture() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, true).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    let warm = |temperature: f64, raw: u8| {
        let mut edit = turned(0);
        edit["adjustments"] = json!({ "temperature": temperature });
        edit["raw"] = json!(raw);
        edit
    };
    let from_data = warm(60.0, 1);
    save(&app, &anna, asset, &from_data, "Evening").await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    let copied = async |edit: Value| {
        let id = ordered(&app, &anna, &of(asset, &[edit])).await;
        step(&app, &id).await;
        let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
        assert_eq!(copy.status, StatusCode::OK, "{:?}", copy.body);
        copy.body
    };
    let first = copied(from_data.clone()).await;
    // Now it is known, so the app that asks may still have the version as it was.
    assert_eq!(copied(from_data).await, first);

    let settings = elea_protocol::Adjustments { temperature: 60.0, ..elea_protocol::Adjustments::default() };
    let same = warm(elea_color::Base::Light.acting(&settings).temperature, 0);
    save(&app, &anna, asset, &same, "The same").await;
    assert_eq!(copied(same).await, first, "it is that of the picture");
}

#[tokio::test]
async fn a_version_is_drawn_for_a_copy_as_it_is_for_the_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    let imported = import(&app, &anna, "Swap.cube", SWAP).await.json();
    let with = |key: &str, value: Value| {
        let mut edit = edit(1, (0.1, 0.1, 0.7, 0.6));
        edit[key] = value;
        edit
    };
    let edits = [
        with("adjustments", json!({ "look": imported["presets"][0]["adjustments"]["look"] })),
        with("adjustments", json!({ "exposure": -0.5, "sharpness": { "amount": 60.0 } })),
        with("masks", masks()),
        with("retouch", spots()),
    ];
    let pixels = async |body: Value, file: &str| {
        let id = ordered(&app, &anna, &body).await;
        step(&app, &id).await;
        let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}{file}")).await;
        assert_eq!(copy.status, StatusCode::OK, "{:?}", copy.body);
        delete(&app, &anna, &id).await;
        image::load_from_memory(&copy.body).expect("a picture").into_rgb8()
    };
    for (number, edit) in edits.iter().enumerate() {
        // An edit does not lose what it does not mention, so each begins with the photo as it was taken.
        applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
        save(&app, &anna, asset, edit, &format!("Version {number}")).await;
        draw(&app, asset).await;
        let shown = pixels(json!({ "assetIds": [asset] }), "").await;
        applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
        draw(&app, asset).await;

        let version = pixels(of(asset, std::slice::from_ref(edit)), "?version=0").await;

        assert!(shown == version, "{edit}");
    }
}

#[tokio::test]
async fn only_what_the_photo_has_can_be_ordered() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (asset, other) = (photo(&app, &anna, "a.jpg").await, edit_tests::photo(&app, &anna, 1).await);
    let small = |place: u32| edit(1, (0.0, 0.0, 1.0, 1.0 - f64::from(place) / 100.0));
    for place in 1..=20 {
        save(&app, &anna, asset, &small(place), &format!("Version {place}")).await;
    }
    save(&app, &anna, other, &turned(3), "Other").await;
    applied(&app, &anna, &set(asset, &turned(2))).await;

    let invalid = (StatusCode::BAD_REQUEST, "invalid_request".to_owned());
    let mut all: Vec<_> = (1..=20).map(small).chain([turned(0), turned(2)]).collect();
    let id = ordered(&app, &anna, &of(asset, &all)).await;
    assert_eq!(get(&app, &anna, &format!("/api/copies/{id}")).await.json()["total"], 22);
    all.push(turned(2));
    let mut two = of(asset, &[turned(0)]);
    two["assetIds"] = json!([asset, other]);
    let mut named = of(asset, &[turned(0)]);
    named["versions"][0]["name"] = json!("Version 1");
    let mut later = turned(0);
    later["later"] = json!(1);
    for body in [of(asset, &all), of(asset, &[turned(2), turned(2)]), two, named, of(asset, &[later])] {
        assert_eq!(error(&order(&app, &anna, &body).await), invalid, "{body}");
    }
    for unknown in [turned(3), turned(1), small(21)] {
        let refused = order(&app, &anna, &of(asset, &[turned(0), unknown.clone()])).await;
        assert_eq!(error(&refused), not_found("version_not_found"), "{unknown}");
    }
    assert_eq!(stored(&app).len(), 1, "one that is refused leaves nothing");
}

#[tokio::test]
async fn what_was_cropped_away_stays_so_once_the_version_that_shows_it_is_dropped() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    let (wide, narrow) = (turned(1), edit(0, (0.0, 0.0, 0.5, 0.5)));
    save(&app, &anna, asset, &wide, "Wide").await;
    save(&app, &anna, asset, &narrow, "Narrow").await;
    draw(&app, asset).await;
    let both = of(asset, &[wide.clone(), narrow.clone()]);
    let early = ordered(&app, &anna, &both).await;

    applied(&app, &anna, &json!({ "type": "dropPhotoVersion", "assetId": asset, "name": "Wide" })).await;

    assert_eq!(error(&order(&app, &anna, &both).await), not_found("version_not_found"));
    // Nor does it come back under a name that is another state's now, though that is ordered by what it was.
    applied(
        &app,
        &anna,
        &json!({ "type": "keepPhotoVersion", "assetId": asset, "name": "Wide", "edit": narrow.clone() }),
    )
    .await;
    assert_eq!(error(&order(&app, &anna, &both).await), not_found("version_not_found"));
    let id = ordered(&app, &anna, &of(asset, &[narrow])).await;
    step(&app, &id).await;
    let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
    assert_eq!(picture(&copy), ((160, 120), ["red"; 4]));

    for _ in 0..2 {
        step(&app, &early).await;
    }
    assert_eq!(done(&app, &anna, &early).await["made"], 2, "what was ordered before is still made");
}

#[tokio::test]
async fn whoever_does_not_see_the_photo_is_told_what_an_unknown_one_gets() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (asset, hidden) = (photo(&app, &anna, "a.jpg").await, photo(&app, &ben, "b.jpg").await);
    for (session, asset) in [(&anna, asset), (&ben, hidden)] {
        save(&app, session, asset, &turned(1), "Kept").await;
    }
    let film = tempfile::tempdir().expect("temporary directory");
    let film = crate::testing::fixtures::video(film.path(), "a.mp4");
    let film = app.ingest(&ben.id, &film, ResourceRole::Video, "a.mp4").await;
    applied(&app, &ben, &json!({ "type": "hide", "assetIds": [hidden] })).await;
    let shared = album(&app, &anna, &[asset]).await;
    share(&app, &anna, shared, &ben, "viewer").await;

    let unknown = order(&app, &ben, &of(Uuid::now_v7(), &[turned(1)])).await;
    assert_eq!(error(&unknown), not_found("version_not_found"));
    for photo in [asset, hidden, film] {
        for state in [turned(0), turned(1), turned(2)] {
            let refused = order(&app, &ben, &of(photo, &[state])).await;
            assert_eq!((refused.status, &refused.body), (unknown.status, &unknown.body));
        }
    }
    assert_eq!(stored(&app).len(), 0);
}

#[tokio::test]
async fn versions_of_a_photo_hidden_meanwhile_are_not_copied_and_not_handed_out() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    save(&app, &anna, asset, &turned(1), "Kept").await;
    let id = ordered(&app, &anna, &of(asset, &[turned(0), turned(1)])).await;
    step(&app, &id).await;
    applied(&app, &anna, &json!({ "type": "hide", "assetIds": [asset] })).await;
    step(&app, &id).await;

    let progress = done(&app, &anna, &id).await;
    assert_eq!(progress, json!({ "total": 2, "made": 0, "failed": [], "failedVersions": [1, 0] }));
    for place in 0..2 {
        let gone = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version={place}")).await;
        assert_eq!(error(&gone), not_found("asset_not_found"));
    }
    assert_eq!(error(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await), not_found("copy_not_found"));
}

#[tokio::test]
async fn one_that_cannot_be_drawn_holds_up_no_other() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    save(&app, &anna, asset, &turned(1), "Kept").await;
    // Fits the photo no more once that shows a file of another shape.
    save(&app, &anna, asset, &edit(0, (0.0, 0.0, 0.3, 0.3)), "Tiny").await;
    applied(&app, &anna, &set(asset, &turned(2))).await;
    draw(&app, asset).await;
    let id = ordered(&app, &anna, &of(asset, &[edit(0, (0.0, 0.0, 0.3, 0.3)), turned(1), turned(2)])).await;
    app.sql("UPDATE resources SET width = 40, height = 30", []).await;
    for _ in 0..3 {
        step(&app, &id).await;
    }

    let progress = done(&app, &anna, &id).await;
    assert_eq!(progress, json!({ "total": 3, "made": 2, "failed": [], "failedVersions": [0] }));
    let files = unzip(&get(&app, &anna, &format!("/api/copies/{id}/archive")).await.body);
    assert_eq!(files.into_iter().map(|(name, _)| name).collect::<Vec<_>>(), ["a.jpg", "a (2).jpg"]);
    let gone = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
    assert_eq!(error(&gone), not_found("asset_not_found"));
}

#[tokio::test]
async fn a_picture_of_the_photo_that_is_gone_is_drawn_for_the_copy() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    // Neither one that is not drawn yet nor one that was lost.
    for _ in 0..2 {
        let id = ordered(&app, &anna, &of(asset, &[turned(1)])).await;
        step(&app, &id).await;
        let copy = get(&app, &anna, &format!("/api/copies/{id}/files/{asset}?version=0")).await;
        assert_eq!(picture(&copy), ((240, 320), TURNED));
        draw(&app, asset).await;
        for file in below(&app.state().derived().asset_dir(asset)) {
            if file.file_name().is_some_and(|name| name.to_string_lossy().starts_with("edited")) {
                std::fs::remove_file(file).expect("removed");
            }
        }
    }
}

#[tokio::test]
async fn versions_end_and_their_files_go_when_the_space_runs_short() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    save(&app, &anna, asset, &turned(1), "Kept").await;
    let id = ordered(&app, &anna, &of(asset, &[turned(0), turned(1)])).await;
    step(&app, &id).await;
    free.store(4 << 30, Ordering::SeqCst);
    step(&app, &id).await;

    let ended = get(&app, &anna, &format!("/api/copies/{id}")).await;
    assert_eq!(error(&ended), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()));
    assert_eq!(stored(&app).len(), 0);
}

/// An order whose version is being drawn, which takes long enough to be ended on the way.
async fn at_work(app: &TestApp, anna: &Session) -> (String, JoinHandle<Result<(), JobError>>) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let large = dir.path().join("large.jpg");
    image::RgbImage::from_fn(6000, 4000, |x, y| image::Rgb([x, y, x * y].map(|value| value.to_le_bytes()[0])))
        .save(&large)
        .expect("saved");
    let asset = app.ingest(&anna.id, &large, ResourceRole::Photo, "a.jpg").await;
    save(app, anna, asset, &turned(1), "Kept").await;
    let id = ordered(app, anna, &of(asset, &[turned(1)])).await;
    let (state, copy) = (app.state().clone(), id.parse().expect("an id"));
    let job = tokio::spawn(async move { run_now(&state, Job::DrawCopy(DrawCopy { copy })).await });
    let [files] = stored(app).try_into().expect("one order");
    until(|| std::fs::read_dir(&files).expect("the order").count() > 0).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!job.is_finished(), "it is at work");
    (id, job)
}

#[tokio::test]
async fn an_order_given_up_while_a_version_is_drawn_leaves_no_file() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (id, job) = at_work(&app, &anna).await;

    assert_eq!(delete(&app, &anna, &id).await.status, StatusCode::NO_CONTENT);

    let ended = tokio::time::timeout(Duration::from_millis(500), job).await.expect("at once");
    ended.expect("no panic").expect("and that is no failure");
    assert_eq!(stored(&app).len(), 0);
    assert_eq!(below(&app.state().derived().tmp_dir()), [""; 0].map(PathBuf::from));
}

#[tokio::test]
async fn a_server_that_starts_anew_clears_what_was_being_drawn() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (_, job) = at_work(&app, &anna).await;
    let root = app.state().derived().copies_dir().parent().expect("its directory").to_owned();

    Derived::open(&root).expect("opened as at a start");

    assert_eq!(stored(&app).len(), 0);
    job.await.expect("no panic").expect("the order fails alone");
    assert_eq!(stored(&app).len(), 0, "nor does it come back");
}

#[tokio::test]
async fn versions_may_be_long() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = photo(&app, &anna, "a.jpg").await;
    let mut painted = turned(0);
    let points: Vec<_> = (0..3000).map(|at| json!([f64::from(at) / 3001.0, 0.123_456_789])).collect();
    let stroke = json!({ "radius": 0.05, "softness": 50.0, "points": points });
    painted["masks"] = json!([{ "strokes": [stroke], "adjustments": { "exposure": 1.0 } }]);
    save(&app, &anna, asset, &painted, "Painted").await;
    let body = of(asset, &[painted]);
    assert!(body.to_string().len() > 64 * 1024, "{}", body.to_string().len());

    ordered(&app, &anna, &body).await;
}
