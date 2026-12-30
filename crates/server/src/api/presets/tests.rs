use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::api::assets::tests::move_to;
use crate::api::commands::edit_tests::{adjust, applied, draw, photo, scene, set, turned};
use crate::api::libraries::tests::leave;
use crate::api::{command, shared_with, shown};
use crate::jobs::{Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, request};

/// Swaps red and blue.
pub(in crate::api) const SWAP: &str =
    "TITLE \"Swap\"\nLUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";

pub(in crate::api) async fn import(
    app: &TestApp,
    session: &Session,
    file: &str,
    bytes: impl Into<Vec<u8>>,
) -> TestResponse {
    let asked = request(Method::POST, "/api/presets/import").session(session).header("elea-filename", file);
    app.send(asked.body("application/octet-stream", bytes.into())).await
}

async fn list(app: &TestApp, session: &Session) -> Vec<Value> {
    let response = app.send(request(Method::GET, "/api/presets").session(session).empty()).await;
    assert_eq!(response.status, StatusCode::OK);
    response.json().as_array().expect("a list").clone()
}

async fn create(app: &TestApp, session: &Session, name: &str, group: Option<&str>, adjustments: &Value) -> Value {
    let body = json!({ "name": name, "group": group, "adjustments": adjustments });
    let response = app.send(request(Method::POST, "/api/presets").session(session).json(&body)).await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    response.json()
}

async fn lut(app: &TestApp, session: &Session, sha256: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/luts/{sha256}")).session(session).empty()).await
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

#[tokio::test]
async fn a_user_keeps_presets_in_groups_and_nobody_else_sees_them() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let contrast = json!({ "contrast": 10.0 });
    let warm = create(&app, &anna, " Warm ", Some(" Summer "), &contrast).await;
    create(&app, &anna, "cold", Some("Summer"), &contrast).await;
    let loose = create(&app, &anna, "Alone", None, &contrast).await;
    let names = async |session: &Session| -> Vec<Value> {
        list(&app, session).await.iter().map(|preset| json!([preset["group"], preset["name"]])).collect()
    };
    let both = [json!(["Summer", "cold"]), json!(["Summer", "Warm"]), json!([null, "Alone"])];
    assert_eq!(names(&anna).await, both);
    assert_eq!((names(&ben).await, &warm["adjustments"], &warm["notes"]), (vec![], &contrast, &json!([])));

    let uri = |preset: &Value| format!("/api/presets/{}", preset["id"].as_str().expect("an id"));
    let rename = async |session: &Session, uri: String, change: Value| {
        app.send(request(Method::PATCH, &uri).session(session).json(&change)).await
    };
    let renamed = rename(&anna, uri(&warm), json!({ "name": "Hot", "group": null })).await;
    assert_eq!((renamed.status, &renamed.json()["name"]), (StatusCode::OK, &json!("Hot")));
    let foreign = rename(&ben, uri(&warm), json!({ "name": "Mine", "group": null })).await;
    assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "preset_not_found".to_owned()));
    let nameless = rename(&anna, uri(&warm), json!({ "name": " ", "group": null })).await;
    assert_eq!(error(&nameless), (StatusCode::BAD_REQUEST, "invalid_preset_name".to_owned()));

    let post = async |session: &Session, path: &str, body: Value| {
        app.send(request(Method::POST, &format!("/api/presets/{path}")).session(session).json(&body)).await
    };
    let ids = json!([warm["id"], loose["id"]]);
    let moved = post(&anna, "move", json!({ "presetIds": ids, "group": "Winter" })).await;
    assert_eq!(moved.status, StatusCode::NO_CONTENT);
    assert_eq!(names(&anna).await, [json!(["Summer", "cold"]), json!(["Winter", "Alone"]), json!(["Winter", "Hot"])]);
    let foreign = post(&ben, "move", json!({ "presetIds": ids, "group": null })).await;
    assert_eq!(error(&foreign), (StatusCode::NOT_FOUND, "preset_not_found".to_owned()));
    let none = post(&anna, "move", json!({ "presetIds": [], "group": null })).await;
    assert_eq!(error(&none), (StatusCode::BAD_REQUEST, "invalid_request".to_owned()));

    assert_eq!(post(&ben, "delete", json!({ "presetIds": ids })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(names(&anna).await.len(), 3, "only their own");
    assert_eq!(post(&anna, "delete", json!({ "presetIds": ids })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(names(&anna).await, [json!(["Summer", "cold"])]);
}

#[tokio::test]
async fn presets_that_make_no_sense_are_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let contrast = json!({ "contrast": 10.0 });
    let foreign_lut = json!({ "look": { "name": "x", "lut": "0".repeat(64), "strength": 100 } });
    for (body, code) in [
        (json!({ "name": "", "adjustments": contrast }), "invalid_preset_name"),
        (json!({ "name": "a", "group": "x".repeat(101), "adjustments": contrast }), "invalid_preset_group"),
        (json!({ "name": "a", "adjustments": {} }), "invalid_edit"),
        (json!({ "name": "a", "adjustments": { "contrast": 101 } }), "invalid_edit"),
        (json!({ "name": "a", "adjustments": { "later": 10 } }), "invalid_request"),
        (json!({ "name": "a", "adjustments": foreign_lut }), "unknown_look"),
    ] {
        let response = app.send(request(Method::POST, "/api/presets").session(&anna).json(&body)).await;
        assert_eq!(error(&response), (StatusCode::BAD_REQUEST, code.to_owned()), "{body}");
    }
    app.sql(
        "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5000) \
         INSERT INTO presets (id, user_id, name, adjustments, notes, created_at) \
         SELECT printf('00000000-0000-7000-8000-%012d', i), ?1, 'p' || i, '{\"contrast\":1.0}', '[]', 0 FROM n",
        [anna.id.clone()],
    )
    .await;
    let body = json!({ "name": "one more", "adjustments": contrast });
    let full = app.send(request(Method::POST, "/api/presets").session(&anna).json(&body)).await;
    assert_eq!(error(&full), (StatusCode::CONFLICT, "too_many_presets".to_owned()));
    let import = import(&app, &anna, "swap.cube", SWAP).await.json();
    assert_eq!(import["failed"], json!([{ "file": "swap.cube", "reason": "full", "notes": [] }]));
    assert_eq!(app.query_i64("SELECT count(*) FROM luts", []).await, 0);
}

#[tokio::test]
async fn an_imported_table_is_drawn_and_kept_while_something_uses_it() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let carla = app.sign_up("carla", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    let asset = photo(&app, &anna, 0).await;

    let imported = import(&app, &anna, "Pack%2FRot%20Blau.cube", SWAP).await;

    assert_eq!(imported.status, StatusCode::OK, "{:?}", imported.body);
    let imported = imported.json();
    let preset = &imported["presets"][0];
    assert_eq!((&preset["name"], &preset["group"]), (&json!("Rot Blau"), &Value::Null));
    let look = preset["adjustments"]["look"].clone();
    let sha256 = look["lut"].as_str().expect("a hash").to_owned();
    let again = import(&app, &anna, "Rot%20Blau.cube", SWAP).await.json();
    assert_eq!((&again["existing"], &again["presets"]), (&json!(1), &json!([])));
    assert_eq!(error(&lut(&app, &ben, &sha256).await), (StatusCode::NOT_FOUND, "lut_not_found".to_owned()));
    let mut stolen = turned(0);
    stolen["adjustments"] = json!({ "look": look });
    let bens = photo(&app, &ben, 1).await;
    let refused = command(&app, &ben, &set(bens, &stolen)).await;
    assert_eq!(error(&refused), (StatusCode::BAD_REQUEST, "unknown_look".to_owned()));

    applied(&app, &anna, &adjust(&[asset], &json!({ "look": look }), "style")).await;
    draw(&app, asset).await;
    let shown = app.send(request(Method::GET, &format!("/api/assets/{asset}/thumbnail")).session(&anna).empty()).await;
    let picture = image::load_from_memory(&shown.body).expect("a picture").to_rgb8();
    let [red, green, blue] = picture.get_pixel(40, 30).0;
    assert!(red < 20 && green < 20 && blue > 235, "red became blue: {red} {green} {blue}");

    move_to(&app, &anna, &[asset], "shared").await;
    let content = lut(&app, &ben, &sha256).await;
    assert_eq!((content.status, content.body.len()), (StatusCode::OK, 12 + 10 * 12));
    assert_eq!(content.headers[header::CACHE_CONTROL], "private, max-age=31536000, immutable");
    assert_eq!(error(&lut(&app, &carla, &sha256).await), (StatusCode::NOT_FOUND, "lut_not_found".to_owned()));
    applied(&app, &ben, &adjust(&[asset], &json!({}), "replace")).await;
    let ids = json!({ "presetIds": [preset["id"]] });
    app.send(request(Method::POST, "/api/presets/delete").session(&anna).json(&ids)).await;
    let prune = async || run_now(app.state(), Job::Prune).await.expect("pruned");
    prune().await;
    assert_eq!(lut(&app, &ben, &sha256).await.status, StatusCode::OK, "the history leads back to it");
    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);
    let delete = async |session: &Session, asset: &Value| {
        applied(&app, session, &json!({ "type": "trash", "assetIds": [asset] })).await;
        applied(&app, session, &json!({ "type": "deletePermanently", "assetIds": [asset] })).await;
        prune().await;
    };
    delete(&anna, &json!(asset)).await;
    assert_eq!(lut(&app, &ben, &sha256).await.status, StatusCode::OK, "a copy brings its history along");
    let copies = app.send(request(Method::GET, "/api/sync").session(&ben).empty()).await.json();
    for copy in copies["assets"].as_array().expect("a list") {
        delete(&ben, &copy["id"]).await;
    }
    assert_eq!(app.query_i64("SELECT count(*) FROM luts", []).await, 0);
}

#[tokio::test]
async fn files_that_are_no_presets_say_why() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    for (file, bytes, reason) in
        [("a.cube", "LUT_3D_SIZE 2\n0 0 0", "damaged"), ("a.jpg", "x", "notAPreset"), ("a", "x", "notAPreset")]
    {
        let import = import(&app, &anna, file, bytes).await.json();
        assert_eq!(import["failed"], json!([{ "file": file, "reason": reason, "notes": [] }]));
    }
    let unnamed = app
        .send(request(Method::POST, "/api/presets/import").session(&anna).body("application/octet-stream", Vec::new()))
        .await;
    assert_eq!(error(&unnamed), (StatusCode::BAD_REQUEST, "invalid_upload_header".to_owned()));
    let large = import(&app, &anna, "a.cube", vec![b' '; super::MAX_FILE + 1]).await;
    assert_eq!(error(&large), (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large".to_owned()));
    let nobody = app.send(request(Method::GET, "/api/presets").empty()).await;
    assert_eq!(nobody.status, StatusCode::UNAUTHORIZED);
    assert_eq!(list(&app, &anna).await, [] as [Value; 0]);
}

#[tokio::test]
async fn an_archive_is_imported_in_the_language_that_was_asked_for() {
    const NAMES: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
        xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""
        xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Normal" crs:Vibrance="+5"
        crs:Sharpness="60" crs:SharpenDetail="80"><crs:Name><rdf:Alt><rdf:li xml:lang="x-default">Warm</rdf:li><rdf:li
        xml:lang="de-DE">Warmes Licht</rdf:li></rdf:Alt></crs:Name></rdf:Description></rdf:RDF></x:xmpmeta>"#;
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, content) in [("Pack/Warm.xmp", NAMES), ("Pack/Swap.cube", SWAP), ("Pack/Bad.xmp", "?"), ("a.txt", "")] {
        archive.start_file(name, zip::write::SimpleFileOptions::default()).expect("an entry");
        std::io::Write::write_all(&mut archive, content.as_bytes()).expect("its content");
    }
    let bytes = archive.finish().expect("an archive").into_inner();
    let asked = request(Method::POST, "/api/presets/import?language=de").session(&anna);
    let asked = asked.header("elea-filename", "Bought.zip").body("application/octet-stream", bytes);

    let imported = app.send(asked).await;

    assert_eq!(imported.status, StatusCode::OK, "{:?}", imported.body);
    let imported = imported.json();
    assert_eq!((&imported["existing"], &imported["ignored"]), (&json!(0), &json!(1)));
    assert_eq!(imported["failed"], json!([{ "file": "Bad.xmp", "reason": "damaged", "notes": [] }]));
    let presets = list(&app, &anna).await;
    let named: Vec<Value> = presets.iter().map(|p| json!([p["group"], p["name"], p["notes"]])).collect();
    let finer = json!([{ "kind": "other", "detail": "SharpenDetail" }]);
    assert_eq!(named, [json!(["Pack", "Swap", []]), json!(["Pack", "Warmes Licht", finer])]);
    assert_eq!(presets[1]["adjustments"], json!({ "vibrance": 5.0, "sharpness": { "amount": 18.0 } }));
}

#[tokio::test]
async fn an_imported_table_is_fitted_and_kept_while_a_style_uses_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let asset = scene(&app, &anna, 0.5).await;
    let mut edit = turned(1);
    edit["adjustments"] = json!({ "contrast": 5.0 });
    applied(&app, &anna, &set(asset, &edit)).await;
    let imported = import(&app, &anna, "swap.cube", SWAP).await.json();
    let preset = &imported["presets"][0];
    let sha256 = preset["adjustments"]["look"]["lut"].as_str().expect("a hash");
    let asked = json!({ "edit": edit, "presetIds": [preset["id"]] });
    let uri = format!("/api/assets/{asset}/fitted");
    let fitted = app.send(request(Method::POST, &uri).session(&anna).json(&asked)).await.json();
    let fitted = &fitted["presets"][preset["id"].as_str().expect("an id")];
    assert_eq!(fitted["look"]["lut"], sha256);

    let mut laid = adjust(&[asset], &preset["adjustments"], "style");
    laid["exact"] = json!(false);
    laid["strength"] = json!(0);
    applied(&app, &anna, &laid).await;
    let ids = json!({ "presetIds": [preset["id"]] });
    app.send(request(Method::POST, "/api/presets/delete").session(&anna).json(&ids)).await;
    run_now(app.state(), Job::Prune).await.expect("pruned");

    let shown = shown(&app, &anna, asset).await;
    assert_eq!(shown["edit"]["settings"]["adjustments"], json!({ "contrast": 5.0 }));
    assert_eq!(&shown["edit"]["style"]["fitted"], fitted);
    assert_eq!(lut(&app, &anna, sha256).await.status, StatusCode::OK, "the strength can be changed again");
}

#[tokio::test]
async fn a_preset_that_left_something_out_does_it_after_another_import() {
    const PRESET: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
        xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about=""
        xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Normal" crs:Vibrance="+5"
        crs:Clarity2012="+20" crs:PostCropVignetteAmount="-10" crs:GrainAmount="20"/></rdf:RDF></x:xmpmeta>"#;
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let before = json!({ "vibrance": 5.0 });
    let insert = async |session: &Session, name: &str, notes: &[&str], settings: &Value| {
        let id = create(&app, session, name, None, settings).await["id"].as_str().expect("an id").to_owned();
        let notes: Vec<Value> = notes.iter().map(|kind| json!({ "kind": kind })).collect();
        app.sql("UPDATE presets SET notes = ?2 WHERE id = ?1", [id.clone(), json!(notes).to_string()]).await;
        id
    };
    let own = insert(&anna, "Warm", &[], &before).await;
    let half = insert(&anna, "Warm", &["clarity", "grain"], &before).await;
    let old = insert(&anna, "Warm", &["clarity", "grain", "vignette"], &before).await;
    let renamed = insert(&anna, "Warmer", &["clarity", "grain", "vignette"], &before).await;
    let bens = insert(&ben, "Warm", &["clarity", "grain", "vignette"], &before).await;
    let state = async |session: &Session| -> Vec<(String, Value, Value)> {
        let of = |preset: &Value| {
            let id = preset["id"].as_str().expect("an id").to_owned();
            (id, preset["adjustments"].clone(), preset["notes"].clone())
        };
        list(&app, session).await.iter().map(of).collect()
    };
    let (annas_before, bens_before) = (state(&anna).await, state(&ben).await);

    let import_it = async || import(&app, &anna, "Warm.xmp", PRESET).await.json();
    let imported = import_it().await;

    assert_eq!(
        imported,
        json!({ "presets": [], "existing": 0, "updated": 1, "failed": [], "ignored": 0 }),
        "of {own}, {half}, {old}, {renamed} and {bens}"
    );
    let now = json!({ "vibrance": 5.0, "clarity": 20.0, "vignette": { "amount": -10.0 }, "grain": { "amount": 20.0 } });
    for ((id, adjustments, notes), before) in state(&anna).await.into_iter().zip(annas_before) {
        if id == old {
            assert_eq!((adjustments, notes), (now.clone(), json!([])));
        } else {
            assert_eq!((id, adjustments, notes), before);
        }
    }
    assert_eq!(state(&ben).await, bens_before);
    let again = import_it().await;
    assert_eq!((&again["existing"], &again["updated"]), (&json!(1), &json!(0)));

    // The exposure of one that is there goes on changing light as it did, that of a new one does as in Camera Raw.
    let brighter = PRESET.replace("crs:GrainAmount", r#"crs:Exposure2012="+0.50" crs:GrainAmount"#);
    let mut exposed = now.clone();
    exposed["exposure"] = json!(0.5);
    let kept = insert(&anna, "Warm", &[], &exposed).await;
    let again = import(&app, &anna, "Warm.xmp", brighter.clone()).await.json();
    assert_eq!((&again["existing"], &again["presets"]), (&json!(1), &json!([])), "{kept}");
    app.sql("DELETE FROM presets WHERE id = ?1", [kept]).await;
    exposed["process"] = json!(2);
    let first = import(&app, &anna, "Warm.xmp", brighter.clone()).await.json();
    assert_eq!(first["presets"][0]["adjustments"], exposed);
    assert_eq!(import(&app, &anna, "Warm.xmp", brighter).await.json()["existing"], 1);
    let new = first["presets"][0]["id"].as_str().expect("an id").to_owned();
    app.sql("DELETE FROM presets WHERE id = ?1", [new]).await;

    // This one is from when only grain could not be drawn.
    let mut without = now.clone();
    without.as_object_mut().expect("settings").remove("grain");
    let newer = insert(&ben, "Warm", &["grain"], &without).await;
    assert_eq!(import(&app, &ben, "Warm.xmp", PRESET).await.json()["updated"], 1);
    for (id, adjustments, notes) in state(&ben).await {
        let expected = if id == newer { (now.clone(), json!([])) } else { (before.clone(), bens_before[0].2.clone()) };
        assert_eq!((adjustments, notes), expected);
    }

    // And this one from when sharpness and noise could not be either.
    let noted = insert(&anna, "Warm", &["sharpening"], &now).await;
    let sharp = insert(&anna, "Warm", &["sharpening", "noiseReduction"], &now).await;
    let annas_before = state(&anna).await;
    let sharper =
        PRESET.replace("crs:GrainAmount", r#"crs:Sharpness="95" crs:LuminanceSmoothing="20" crs:GrainAmount"#);
    assert_eq!(import(&app, &anna, "Warm.xmp", sharper).await.json()["updated"], 1, "of {noted} and {sharp}");
    let mut whole = now;
    whole["sharpness"] = json!({ "amount": 50.0 });
    whole["noise"] = json!(20.0);
    for (now, before) in state(&anna).await.into_iter().zip(annas_before) {
        assert_eq!(now, if before.0 == sharp { (before.0, whole.clone(), json!([])) } else { before });
    }
}
