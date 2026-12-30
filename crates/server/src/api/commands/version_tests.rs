//! States of a photo that are kept under names.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::edit_tests::{adjust, applied, draw, photo, set, turned};
use super::tests::{command, command_with, shown};
use crate::api::assets::tests::move_to;
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::testing::{Session, TestApp, TestResponse, request};

/// Saves an edit under a name, and what the photo showed before under another.
fn save(asset: Uuid, edit: &Value, name: &str, earlier: Option<&str>) -> Value {
    let mut change = set(asset, edit);
    change["keep"] = json!({ "name": name });
    if let Some(earlier) = earlier {
        change["keep"]["earlier"] = json!(earlier);
    }
    change
}

fn keep(asset: Uuid, edit: &Value, name: &str) -> Value {
    json!({ "type": "keepPhotoVersion", "assetId": asset, "name": name, "edit": edit })
}

fn rename(asset: Uuid, from: &str, to: &str) -> Value {
    json!({ "type": "renamePhotoVersion", "assetId": asset, "from": from, "to": to })
}

fn drop(asset: Uuid, name: &str) -> Value {
    json!({ "type": "dropPhotoVersion", "assetId": asset, "name": name })
}

async fn undo(app: &TestApp, session: &Session, id: Uuid) {
    applied(app, session, &json!({ "type": "undoPhotoEdit", "commandId": id })).await;
}

/// The names of the photo's versions with the quarters each is turned by.
async fn versions(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let shown = shown(app, session, asset).await;
    let Some(versions) = shown.get("versions") else { return json!([]) };
    assert_ne!(versions, &json!([]), "left out when there are none");
    brief(versions)
}

fn brief(versions: &Value) -> Value {
    let brief = |version: &Value| json!([version["name"], version["edit"]["quarterTurns"]]);
    versions.as_array().expect("versions").iter().map(brief).collect()
}

async fn turns(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    shown(app, session, asset).await["edit"]["settings"]["quarterTurns"].clone()
}

async fn history(app: &TestApp, session: &Session, asset: Uuid) -> Vec<Value> {
    let uri = format!("/api/assets/{asset}/edits");
    let response = app.send(request(Method::GET, &uri).session(session).empty()).await;
    response.json()["entries"].as_array().expect("entries").clone()
}

async fn synced(app: &TestApp, session: &Session, asset: Uuid) -> Value {
    let page = app.send(request(Method::GET, "/api/sync").session(session).empty()).await.json();
    let assets = page["assets"].as_array().expect("assets");
    assets.iter().find(|found| found["id"] == json!(asset)).expect("the asset").clone()
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

async fn one(app: &TestApp) -> (Session, Uuid) {
    let anna = app.sign_up("anna", false).await;
    let asset = photo(app, &anna, 0).await;
    (anna, asset)
}

#[tokio::test]
async fn saving_a_version_keeps_what_the_photo_showed_before_too() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    assert_eq!(synced(&app, &anna, asset).await.get("versions"), None);
    applied(&app, &anna, &set(asset, &turned(1))).await;

    let id = Uuid::now_v7();
    let change = save(asset, &turned(2), "  Schwarzweiß ", Some("Version 1"));
    let first = command_with(&app, &anna, id, &change).await;

    assert_eq!(first.status, StatusCode::OK, "{:?}", first.body);
    assert_eq!(first.json().get("versionRefused"), None);
    let both = json!([["Version 1", 1], ["Schwarzweiß", 2]]);
    assert_eq!(versions(&app, &anna, asset).await, both);
    assert_eq!(brief(&synced(&app, &anna, asset).await["versions"]), both);
    let named: Vec<Value> = history(&app, &anna, asset).await.iter().map(|entry| entry["version"].clone()).collect();
    assert_eq!(named, [json!("Version 1"), json!("Schwarzweiß")]);
    assert_eq!(command_with(&app, &anna, id, &change).await.body, first.body, "a retry");
    assert_eq!(versions(&app, &anna, asset).await, both);

    // Going back to one is an edit as any other, and the photo keeps both.
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;
    assert_eq!(turns(&app, &anna, asset).await, json!(1));
    assert_eq!(versions(&app, &anna, asset).await, both);
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    assert_eq!(versions(&app, &anna, asset).await, both, "also while it shows its file");
}

#[tokio::test]
async fn the_state_before_stays_without_a_name_when_it_has_no_right_to_this_one() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;

    applied(&app, &anna, &save(asset, &turned(1), "One", Some("Version 1"))).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["One", 1]]), "the original needs none");
    applied(&app, &anna, &save(asset, &turned(2), "Two", Some("Version 1"))).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["One", 1], ["Two", 2]]), "it has one");
    applied(&app, &anna, &set(asset, &turned(3))).await;
    applied(&app, &anna, &save(asset, &turned(1), "One", Some("Two"))).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["One", 1], ["Two", 2]]), "another version has it");
    applied(&app, &anna, &set(asset, &turned(3))).await;
    applied(&app, &anna, &save(asset, &turned(1), "Same", Some(" Same "))).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Same", 1], ["Two", 2]]), "the saved one takes it");
    applied(&app, &anna, &set(asset, &turned(3))).await;
    let odd = command(&app, &anna, &save(asset, &turned(1), "Same", Some("a\nb"))).await;
    assert_eq!((odd.status, odd.json().get("versionRefused")), (StatusCode::OK, None));
    assert_eq!(versions(&app, &anna, asset).await, json!([["Same", 1], ["Two", 2]]));
    applied(&app, &anna, &save(asset, &turned(1), "Same", Some("Itself"))).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Same", 1], ["Two", 2]]), "nothing changed");
}

#[tokio::test]
async fn a_name_that_cannot_be_kept_never_costs_the_edit() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    let refused = async |change: Value| {
        let id = Uuid::now_v7();
        let response = command_with(&app, &anna, id, &change).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        assert_eq!(command_with(&app, &anna, id, &change).await.body, response.body, "a retry");
        response.json()["versionRefused"].clone()
    };

    for (quarters, name) in [(1, ""), (2, "a\nb"), (3, &*"ß".repeat(81))] {
        assert_eq!(refused(save(asset, &turned(quarters), name, Some("Before"))).await, "invalidName");
        assert_eq!(turns(&app, &anna, asset).await, json!(quarters));
    }
    assert_eq!(refused(save(asset, &turned(0), "File", Some("Before"))).await, "original");
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
    assert_eq!(versions(&app, &anna, asset).await, json!([]), "nor is the one before kept");

    let long = "ß".repeat(80);
    assert_eq!(refused(save(asset, &turned(1), &long, None)).await, Value::Null);
    let tilted = |degrees: u8| {
        let mut edit = turned(0);
        edit["straighten"] = json!(f64::from(degrees));
        edit["crop"] = json!({ "left": 0.3, "top": 0.3, "width": 0.4, "height": 0.4 });
        edit
    };
    for number in 1..=18 {
        assert_eq!(refused(save(asset, &tilted(number), &format!("Tilted {number}"), None)).await, Value::Null);
    }
    applied(&app, &anna, &set(asset, &tilted(30))).await;
    assert_eq!(refused(save(asset, &turned(2), "20th", Some("21st"))).await, Value::Null);
    let full = versions(&app, &anna, asset).await;
    assert_eq!(full.as_array().map(Vec::len), Some(20));
    assert!(!full.to_string().contains("21st"));

    assert_eq!(refused(save(asset, &turned(3), "21st", None)).await, "tooManyVersions");
    assert_eq!(turns(&app, &anna, asset).await, json!(3));
    let late = command(&app, &anna, &keep(asset, &turned(3), "21st")).await;
    assert_eq!(error(&late), (StatusCode::CONFLICT, "too_many_versions".to_owned()));
    assert_eq!(versions(&app, &anna, asset).await, full);
    assert_eq!(refused(save(asset, &turned(3), "20th", None)).await, Value::Null, "a name that moves is none more");
    assert_eq!(versions(&app, &anna, asset).await.as_array().map(Vec::len), Some(20));
}

#[tokio::test]
async fn a_name_goes_to_the_latest_state_it_is_given_to() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    move_to(&app, &anna, &[asset], "shared").await;
    applied(&app, &anna, &save(asset, &turned(1), "Print", None)).await;

    let bens = applied(&app, &ben, &save(asset, &turned(2), "Print", Some("Version 1"))).await;

    assert_eq!(versions(&app, &anna, asset).await, json!([["Print", 2]]), "the one before had a name");
    assert_eq!(history(&app, &anna, asset).await.len(), 2, "its state stays");
    undo(&app, &ben, bens).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Print", 1]]), "it has it back");
    assert_eq!(turns(&app, &anna, asset).await, json!(1));

    applied(&app, &ben, &keep(asset, &turned(2), "Print")).await;
    applied(&app, &ben, &keep(asset, &turned(1), "Card")).await;
    applied(&app, &ben, &keep(asset, &turned(1), "Wall")).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Print", 2], ["Wall", 1]]), "a state has one name");
}

#[tokio::test]
async fn undoing_a_save_takes_back_its_names_and_no_others() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    let saved = applied(&app, &anna, &save(asset, &turned(2), "Two", Some("One"))).await;
    undo(&app, &anna, saved).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([]));
    assert_eq!(turns(&app, &anna, asset).await, json!(1));

    let saved = applied(&app, &anna, &save(asset, &turned(2), "Two", Some("One"))).await;
    applied(&app, &anna, &rename(asset, "Two", "Square")).await;
    undo(&app, &anna, saved).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Square", 2]]), "one named again since stays");

    // A name that went back to who had it is not given twice.
    let taken = applied(&app, &anna, &save(asset, &turned(3), "Square", None)).await;
    applied(&app, &anna, &rename(asset, "Square", "Third")).await;
    applied(&app, &anna, &keep(asset, &turned(1), "Square")).await;
    undo(&app, &anna, taken).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Square", 1], ["Third", 3]]));

    // Only the names changed, not the photo.
    applied(&app, &anna, &set(asset, &turned(2))).await;
    let named = applied(&app, &anna, &save(asset, &turned(2), "Two", None)).await;
    assert!(versions(&app, &anna, asset).await.to_string().contains("Two"));
    undo(&app, &anna, named).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Square", 1], ["Third", 3]]));
    assert_eq!(turns(&app, &anna, asset).await, json!(2));
}

#[tokio::test]
async fn only_a_state_the_photo_had_is_kept() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    let undone = applied(&app, &anna, &set(asset, &turned(1))).await;
    undo(&app, &anna, undone).await;

    applied(&app, &anna, &keep(asset, &turned(1), " Turned ")).await;

    assert_eq!(versions(&app, &anna, asset).await, json!([["Turned", 1]]), "one that was undone was there, too");
    assert_eq!(shown(&app, &anna, asset).await["edit"], Value::Null);
    let not_found = (StatusCode::NOT_FOUND, "version_not_found".to_owned());
    for (change, refusal) in [
        (keep(asset, &turned(2), "Never"), not_found.clone()),
        (keep(asset, &turned(0), "File"), not_found.clone()),
        (keep(asset, &turned(1), "\t"), (StatusCode::BAD_REQUEST, "invalid_version_name".to_owned())),
        (rename(asset, "Turned", ""), (StatusCode::BAD_REQUEST, "invalid_version_name".to_owned())),
        (rename(asset, "Never", "Card"), not_found.clone()),
        (drop(asset, "Never"), not_found.clone()),
    ] {
        assert_eq!(error(&command(&app, &anna, &change).await), refusal, "{change}");
    }
    applied(&app, &anna, &save(asset, &turned(2), "Two", None)).await;
    let taken = command(&app, &anna, &rename(asset, "Two", "Turned")).await;
    assert_eq!(error(&taken), (StatusCode::CONFLICT, "version_exists".to_owned()));
    applied(&app, &anna, &rename(asset, "Two", "Two")).await;
    applied(&app, &anna, &rename(asset, "Turned", " Card ")).await;
    applied(&app, &anna, &drop(asset, "Two")).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Card", 1]]));
    assert_eq!(turns(&app, &anna, asset).await, json!(2), "it goes on showing");
    applied(&app, &anna, &keep(asset, &turned(2), "Two")).await;
    assert_eq!(versions(&app, &anna, asset).await, json!([["Card", 1], ["Two", 2]]), "and is still there");
}

#[tokio::test]
async fn every_change_of_a_name_reaches_who_synced_before() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    draw(&app, asset).await;

    let changes = [keep(asset, &turned(1), "One"), rename(asset, "One", "Two"), drop(asset, "Two")];
    for (change, now) in changes.iter().zip([json!([["One", 1]]), json!([["Two", 1]]), Value::Null]) {
        let page = app.send(request(Method::GET, "/api/sync").session(&anna).empty()).await.json();
        let cursor = page["cursor"].as_str().expect("a cursor").to_owned();
        applied(&app, &anna, change).await;
        let uri = format!("/api/sync?after={cursor}");
        let page = app.send(request(Method::GET, &uri).session(&anna).empty()).await.json();
        let versions = page["assets"][0].get("versions").map_or(Value::Null, brief);
        assert_eq!((page["assets"].as_array().map(Vec::len), versions), (Some(1), now), "{change}");
    }
    assert_eq!(shown(&app, &anna, asset).await["edit"]["state"], "ready", "nothing is drawn for a name");
}

#[tokio::test]
async fn a_state_is_known_again_however_it_was_written() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    // As the first versions of the server wrote them: no style beside a look, and nothing of what came later.
    app.sql(
        r#"INSERT INTO edit_history (asset_id, created_at, action, settings) VALUES (?1, 0, 'edited',
             '{"crop": {"height": 1, "width": 1, "top": 0, "left": 0}, "straighten": 0, "quarterTurns": 1,
               "mirrored": false, "adjustments": {"look": {"strength": 60, "name": "silver"}, "contrast": 10}}')"#,
        [asset.to_string()],
    )
    .await;
    let look = |strength: f64| json!({ "name": "silver", "strength": strength });
    let mut edit = turned(1);
    edit["perspective"] = json!({});
    edit["masks"] = json!([]);
    edit["retouch"] = json!([]);
    edit["eyes"] = json!([]);
    edit["adjustments"] = json!({
        "contrast": 10.0, "clarity": 0.0, "look": look(60.0),
        "curves": { "master": [{ "x": 0.0, "y": 0.0 }, { "x": 255.0, "y": 255.0 }] },
    });

    applied(&app, &anna, &keep(asset, &edit, "Old")).await;
    let mut styled = keep(asset, &edit, "Older");
    styled["style"] = json!({
        "adjustments": { "look": look(100.0) }, "exact": true, "strength": 60.0,
        "own": { "contrast": 10.0 }, "fitted": { "contrast": 10.0, "look": look(100.0) },
    });
    applied(&app, &anna, &styled).await;

    assert_eq!(versions(&app, &anna, asset).await, json!([["Older", 1]]));
    applied(&app, &anna, &set(asset, &edit)).await;
    assert_eq!(turns(&app, &anna, asset).await, json!(1), "and shows again");
    let mut other = keep(asset, &edit, "Other");
    other["edit"]["adjustments"]["contrast"] = json!(11.0);
    assert_eq!(error(&command(&app, &anna, &other).await), (StatusCode::NOT_FOUND, "version_not_found".to_owned()));
}

#[tokio::test]
async fn versions_go_where_their_photo_goes() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;
    applied(&app, &anna, &set(asset, &turned(1))).await;
    applied(&app, &anna, &save(asset, &turned(2), "Two", Some("One"))).await;
    let both = json!([["One", 1], ["Two", 2]]);

    let stranger = command(&app, &ben, &drop(asset, "One")).await;
    assert_eq!(error(&stranger), (StatusCode::NOT_FOUND, "assets_not_found".to_owned()));
    move_to(&app, &anna, &[asset], "shared").await;
    assert_eq!(versions(&app, &ben, asset).await, both);
    applied(&app, &ben, &rename(asset, "One", "First")).await;
    let both = json!([["First", 1], ["Two", 2]]);

    applied(&app, &anna, &json!({ "type": "trash", "assetIds": [asset] })).await;
    let trash = app.send(request(Method::GET, "/api/trash").session(&anna).empty()).await.json();
    assert_eq!(brief(&trash["assets"][0]["asset"]["versions"]), both);
    let late = command(&app, &anna, &drop(asset, "Two")).await;
    assert_eq!(error(&late), (StatusCode::CONFLICT, "asset_trashed".to_owned()));
    applied(&app, &anna, &json!({ "type": "restore", "assetIds": [asset] })).await;
    assert_eq!(versions(&app, &anna, asset).await, both);

    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let assets = app.send(request(Method::GET, "/api/sync").session(&ben).empty()).await.json()["assets"].clone();
    let copy: Uuid = assets[0]["id"].as_str().and_then(|id| id.parse().ok()).expect("a copy");
    assert_ne!(copy, asset);
    assert_eq!(versions(&app, &ben, copy).await, both);
    applied(&app, &ben, &drop(copy, "First")).await;
    assert_eq!(versions(&app, &anna, asset).await, both, "the two go apart");
}

#[tokio::test]
async fn a_merge_brings_versions_to_a_photo_that_was_never_edited() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (plain, edited, own) = (photo(&app, &anna, 0).await, photo(&app, &anna, 1).await, photo(&app, &anna, 2).await);
    applied(&app, &anna, &save(edited, &turned(1), "One", None)).await;
    applied(&app, &anna, &save(own, &turned(3), "Own", None)).await;
    let merge = async |kept: Uuid, other: Uuid| {
        let group = group(&app, "similar", &[kept, other]).await;
        let merge = json!({
            "type": "mergeDuplicates", "groupId": group, "assetIds": [kept, other], "keepAssetId": kept,
        });
        applied(&app, &anna, &merge).await;
    };

    merge(plain, edited).await;
    assert_eq!(versions(&app, &anna, plain).await, json!([["One", 1]]));
    merge(own, plain).await;
    assert_eq!(versions(&app, &anna, own).await, json!([["Own", 3]]));
    assert_eq!(versions(&app, &anna, plain).await, json!([["One", 1]]), "it keeps them in the trash");
}

#[tokio::test]
async fn a_version_that_no_longer_fits_is_refused_and_stays() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    let mut cut = turned(0);
    cut["crop"] = json!({ "left": 0.0, "top": 0.0, "width": 0.25, "height": 0.3 });
    applied(&app, &anna, &save(asset, &cut, "Corner", None)).await;
    applied(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    // The photo shows its other file, which is larger, so that the crop would be too small.
    app.sql("UPDATE resources SET width = 200, height = 150 WHERE asset_id = ?1", [asset.to_string()]).await;

    let refused = command(&app, &anna, &set(asset, &cut)).await;

    assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "invalid_edit".to_owned()));
    assert_eq!(versions(&app, &anna, asset).await, json!([["Corner", 0]]));
}

#[tokio::test]
async fn a_version_brings_back_masks_and_a_look_whose_preset_is_gone() {
    let app = TestApp::new();
    let (anna, asset) = one(&app).await;
    let cube = "LUT_1D_SIZE 2\n0.5 0.5 0.5\n0.5 0.5 0.5\n";
    let import = request(Method::POST, "/api/presets/import").session(&anna).header("elea-filename", "Grey.cube");
    let imported = app.send(import.body("application/octet-stream", cube)).await.json();
    let look = imported["presets"][0]["adjustments"].clone();
    applied(&app, &anna, &adjust(&[asset], &look, "replace")).await;
    let mut edit = shown(&app, &anna, asset).await["edit"]["settings"].clone();
    edit["masks"] = json!([{
        "gradient": { "from": [0.0, 0.2], "to": [0.0, 0.4] }, "adjustments": { "exposure": -1.0 },
    }]);
    applied(&app, &anna, &save(asset, &edit, "Grey", None)).await;
    let mut plain = turned(1);
    plain["masks"] = json!([]);
    applied(&app, &anna, &set(asset, &plain)).await;
    let ids = json!({ "presetIds": [imported["presets"][0]["id"]] });
    app.send(request(Method::POST, "/api/presets/delete").session(&anna).json(&ids)).await;

    let kept = shown(&app, &anna, asset).await["versions"][0].clone();
    applied(&app, &anna, &set(asset, &kept["edit"])).await;
    draw(&app, asset).await;

    let now = shown(&app, &anna, asset).await["edit"].clone();
    assert_eq!((&now["settings"], &now["state"]), (&edit, &json!("ready")));
}
