//! Faces users add, move and dismiss in photos themselves.

use std::path::Path;

use axum::http::{Method, StatusCode, header};
use elea_protocol::{Adjustments, CropArea, Perspective, PhotoEdit};
use serde_json::{Value, json};
use uuid::Uuid;

use super::tests::{decisions, faces_in, first, get, id_of, list, photos, refusal, run};
use crate::api::commands::tests::{command, command_with, shown};
use crate::api::{move_to, shared_with};
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::faces::tests::{people_of, photo, recognised};
use crate::jobs::{Derive, DrawEdit, Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

/// Where nothing is in the pictures of [`fixtures::faces`].
const EMPTY: [f64; 4] = [0.7, 0.7, 0.1, 0.2];

fn place([left, top, width, height]: [f64; 4]) -> Value {
    json!({ "left": left, "top": top, "width": width, "height": height })
}

fn adding(face: Uuid, asset: Uuid, at: [f64; 4]) -> Value {
    json!({ "type": "addFace", "faceId": face, "assetId": asset, "place": place(at) })
}

fn moving(face: Uuid, at: [f64; 4]) -> Value {
    json!({ "type": "moveFace", "faceId": face, "place": place(at) })
}

fn dismissing(face: Uuid) -> Value {
    json!({ "type": "dismissFace", "faceId": face })
}

fn undoing(edit: Uuid) -> Value {
    json!({ "type": "undoPeopleEdit", "commandId": edit })
}

/// Adds a face and returns its id and that of the command.
async fn add(app: &TestApp, session: &Session, asset: Uuid, at: [f64; 4]) -> (Uuid, Uuid) {
    let face = Uuid::now_v7();
    (face, run(app, session, &adding(face, asset, at)).await)
}

/// Creates a person from the face and returns their id and that of the command.
async fn name(app: &TestApp, session: &Session, face: Uuid, name: &str) -> (Uuid, Uuid) {
    let person = Uuid::now_v7();
    let faces = json!({ "by": "ids", "faceIds": [face] });
    let create = json!({ "type": "createPerson", "personId": person, "name": name, "faces": faces });
    (person, run(app, session, &create).await)
}

/// The place of a face as the asset shows it.
async fn place_of(app: &TestApp, session: &Session, asset: Uuid, face: Uuid) -> [f64; 4] {
    let faces = shown(app, session, asset).await["faces"].clone();
    let face = faces.as_array().expect("faces").iter().find(|shown| id_of(shown) == face).expect("the face").clone();
    ["left", "top", "width", "height"].map(|side| face[side].as_f64().expect("a number"))
}

/// How many pixels wide the asset shows, 240 high.
fn width_of(app: &TestApp, asset: Uuid) -> f64 {
    let size = image::image_dimensions(app.state().derived().path(asset, Rendition::Preview));
    f64::from(size.expect("a preview").0)
}

/// `area` with `room` of its size added on every side.
fn around([left, top, width, height]: [f64; 4], room: f64) -> [f64; 4] {
    [left - width * room, top - height * room, width * (1.0 + 2.0 * room), height * (1.0 + 2.0 * room)]
}

/// Has another model look at every photo again.
async fn new_model(app: &TestApp) {
    app.sql("UPDATE face_scans SET model = 'older'", []).await;
    app.sql("UPDATE faces SET model = 'older' WHERE model <> ''", []).await;
    recognised(app).await;
}

/// A photo no model looked at.
async fn plain(app: &TestApp, session: &Session, dir: &Path) -> Uuid {
    photo(app, session, dir, &["red"]).await
}

#[tokio::test]
async fn a_place_outside_the_photo_or_too_small_is_refused() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = plain(&app, &anna, dir.path()).await;
    let face = Uuid::now_v7();
    for at in [
        [-0.01, 0.1, 0.2, 0.2],
        [0.1, -0.01, 0.2, 0.2],
        [0.9, 0.1, 0.2, 0.2],
        [0.1, 0.9, 0.2, 0.2],
        [1.0, 1.0, 0.1, 0.1],
        [0.1, 0.1, 0.004, 0.2],
        [0.1, 0.1, 0.2, 0.0],
        [0.5, 0.5, -0.2, -0.2],
        [f64::MIN, 0.1, f64::MAX, 0.1],
    ] {
        for body in [adding(face, asset, at), moving(face, at)] {
            assert_eq!(
                refusal(&app, &anna, &body).await,
                (StatusCode::BAD_REQUEST, "invalid_face_place".to_owned()),
                "{body}"
            );
        }
    }
    let of = |place: Value| json!({ "type": "addFace", "faceId": face, "assetId": asset, "place": place });
    for body in [
        adding(Uuid::from_u128(1), asset, EMPTY),
        of(json!({ "left": 0.1, "top": 0.1, "width": 0.1 })),
        of(json!({ "left": null, "top": 0.1, "width": 0.1, "height": 0.1 })),
        of(json!({ "left": "0.1", "top": 0.1, "width": 0.1, "height": 0.1 })),
        of(json!({ "left": 0.1, "top": 0.1, "width": 0.1, "height": 0.1, "angle": 4 })),
    ] {
        assert_eq!(refusal(&app, &anna, &body).await.0, StatusCode::BAD_REQUEST, "{body}");
    }
    let huge = format!(
        r#"{{"id":"{}","command":{{"type":"addFace","faceId":"{face}","assetId":"{asset}","place":{{"left":1e999,"top":0,"width":1,"height":1}}}}}}"#,
        Uuid::now_v7()
    );
    let sent = request(Method::POST, "/api/commands").session(&anna);
    assert_eq!(app.send(sent.body("application/json", huge)).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(faces_in(&app, &anna, asset).await.len(), 0);

    let (edge, _) = add(&app, &anna, asset, [0.7, 0.4, 0.3 + 1e-9, 0.6 + 1e-9]).await;
    let [left, top, width, height] = place_of(&app, &anna, asset, edge).await;
    assert!(left + width <= 1.0 && top + height <= 1.0, "what rounding added is cut off");
    add(&app, &anna, asset, [0.0, 0.0, 0.005, 0.005]).await;
}

#[tokio::test]
async fn faces_are_added_only_to_photos_the_user_may_change() {
    let app = TestApp::new();
    let (anna, ben, carl) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("carl", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let own = plain(&app, &anna, dir.path()).await;
    let shared = plain(&app, &anna, dir.path()).await;
    let video = app.upload(&anna, "video", &fixtures::video(dir.path(), "a.mp4")).await;
    move_to(&app, &anna, &[shared], "shared").await;
    let (face, _) = add(&app, &ben, shared, EMPTY).await;
    let (hers, _) = add(&app, &anna, own, EMPTY).await;

    assert_eq!(faces_in(&app, &anna, shared).await, [face], "a face in the shared library is every member's");
    let new = || Uuid::now_v7();
    for (session, body, status, code) in [
        (&ben, adding(new(), own, EMPTY), StatusCode::NOT_FOUND, "assets_not_found"),
        (&carl, adding(new(), shared, EMPTY), StatusCode::NOT_FOUND, "assets_not_found"),
        (&anna, adding(new(), new(), EMPTY), StatusCode::NOT_FOUND, "assets_not_found"),
        (&ben, moving(hers, [0.1; 4]), StatusCode::NOT_FOUND, "faces_not_found"),
        (&ben, dismissing(hers), StatusCode::NOT_FOUND, "faces_not_found"),
        (&carl, moving(face, [0.1; 4]), StatusCode::NOT_FOUND, "faces_not_found"),
        (&carl, dismissing(face), StatusCode::NOT_FOUND, "faces_not_found"),
        (&anna, adding(new(), video, EMPTY), StatusCode::CONFLICT, "not_a_photo"),
        (&anna, adding(face, own, [0.1; 4]), StatusCode::CONFLICT, "face_exists"),
        (&anna, adding(new(), shared, [0.71, 0.7, 0.1, 0.2]), StatusCode::CONFLICT, "place_taken"),
    ] {
        assert_eq!(refusal(&app, session, &body).await, (status, code.to_owned()), "{body}");
    }

    run(&app, &ben, &dismissing(face)).await;
    let again = adding(face, shared, EMPTY);
    assert_eq!(refusal(&app, &ben, &again).await.1, "face_exists", "of one that is gone too");
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [own] })).await;
    for body in [adding(new(), own, [0.1; 4]), moving(hers, [0.1; 4]), dismissing(hers)] {
        assert_eq!(refusal(&app, &anna, &body).await, (StatusCode::CONFLICT, "asset_trashed".to_owned()), "{body}");
    }
}

#[tokio::test]
async fn a_photo_takes_a_hundred_drawn_frames() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = plain(&app, &anna, dir.path()).await;
    let at = |index: u32| [f64::from(index % 10) * 0.09, f64::from(index / 10) * 0.09, 0.05, 0.05];
    for index in 0..100 {
        add(&app, &anna, asset, at(index)).await;
    }

    let more = adding(Uuid::now_v7(), asset, at(100));
    assert_eq!(refusal(&app, &anna, &more).await, (StatusCode::CONFLICT, "too_many_faces".to_owned()));
}

#[tokio::test]
async fn somebody_can_be_added_and_named_while_faces_are_off() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = plain(&app, &anna, dir.path()).await;
    let id = Uuid::now_v7();
    let face = Uuid::now_v7();
    let body = adding(face, asset, EMPTY);

    for _ in 0..2 {
        assert_eq!(command_with(&app, &anna, id, &body).await.status, StatusCode::OK, "a retry is applied once");
    }
    let (person, named) = name(&app, &anna, face, "Grandma").await;
    recognised(&app).await;

    let shows = shown(&app, &anna, asset).await["faces"].clone();
    assert_eq!(
        shows,
        json!([{ "id": face, "left": 0.7, "top": 0.7, "width": 0.1, "height": 0.2, "drawn": true, "suggestion": null,
            "person": { "id": person, "name": "Grandma", "hidden": false } }])
    );
    assert_eq!(list(&app, &anna, "all").await, [(person, Some("Grandma".to_owned()), false, 1)]);
    let cover = get(&app, &anna, &format!("/api/people/{person}")).await.json()["coverFaceId"].clone();
    assert_eq!(cover, json!(face));
    assert_eq!(get(&app, &anna, &format!("/api/faces/{face}/thumbnail")).await.status, StatusCode::OK);
    assert_eq!(app.query_i64("SELECT count(*) FROM face_scans", []).await, 0);

    run(&app, &anna, &undoing(named)).await;
    run(&app, &anna, &undoing(id)).await;
    assert_eq!(faces_in(&app, &anna, asset).await.len(), 0);
    assert_eq!(list(&app, &anna, "all").await, []);
    assert_eq!(refusal(&app, &anna, &undoing(id)).await.1, "edit_not_found");
}

#[tokio::test]
async fn an_added_face_stays_with_its_person_and_never_takes_part_in_the_grouping() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let admin = app.sign_up("admin", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let assets = photos(&app, &admin, dir.path(), &["red"], 3).await;
    let red = first(&app, assets[0]).await.expect("a person");
    let (face, _) = add(&app, &admin, assets[0], EMPTY).await;
    let (person, _) = name(&app, &admin, face, "Ben").await;
    let (nobody, _) = add(&app, &admin, assets[1], EMPTY).await;
    let at = place_of(&app, &admin, assets[0], face).await;
    let people = [Some(red.to_string()), Some(person.to_string())];

    recognised(&app).await;
    assert_eq!(people_of(&app, assets[0]).await, people);
    for &asset in &assets {
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("rendered again");
    }
    recognised(&app).await;
    assert_eq!(people_of(&app, assets[0]).await, people);
    new_model(&app).await;
    assert_eq!(people_of(&app, assets[0]).await, people);

    assert_eq!(place_of(&app, &admin, assets[0], face).await, at);
    assert_eq!(people_of(&app, assets[1]).await, [Some(red.to_string()), None]);
    let drawn = "SELECT count(*) FROM faces WHERE drawn = 1 AND vector IS NULL AND model = ''";
    assert_eq!(app.query_i64(drawn, []).await, 2);
    let status = get(&app, &admin, "/api/admin/faces").await.json();
    assert_eq!(status["waiting"], json!(0), "nothing waits for a face without a vector");

    let deleted = app.send(request(Method::DELETE, "/api/admin/faces").session(&admin).empty()).await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(faces_in(&app, &admin, assets[0]).await, [face]);
    assert_eq!(faces_in(&app, &admin, assets[1]).await, [nobody]);
    assert_eq!(list(&app, &admin, "all").await, [(person, Some("Ben".to_owned()), false, 1)]);
}

#[tokio::test]
async fn a_frame_around_a_face_found_later_becomes_one_with_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let mut assets = Vec::new();
    for _ in 0..3 {
        assets.push(photo(&app, &anna, dir.path(), &["red", "lime"]).await);
    }
    let wide = width_of(&app, assets[0]);
    // The whole head, where the model sees the face.
    let head = around([32.0 / wide, 64.0 / 240.0, 64.0 / wide, 64.0 / 240.0], 0.3);
    let (face, _) = add(&app, &anna, assets[0], head).await;
    let (person, _) = name(&app, &anna, face, "Ben").await;
    let framed = place_of(&app, &anna, assets[0], face).await;

    app.turn_faces_on().await;
    recognised(&app).await;

    let found = faces_in(&app, &anna, assets[0]).await;
    assert_eq!((found.len(), found[0]), (2, face), "the red face is the one that was drawn");
    assert_eq!(place_of(&app, &anna, assets[0], face).await, framed, "the frame stays as it was drawn");
    for &asset in &assets {
        assert_eq!(people_of(&app, asset).await[0], Some(person.to_string()), "found by its looks from now on");
    }
    recognised(&app).await;
    new_model(&app).await;
    assert_eq!(faces_in(&app, &anna, assets[0]).await, found);
    assert_eq!(place_of(&app, &anna, assets[0], face).await, framed);
}

#[tokio::test]
async fn a_frame_around_several_faces_takes_the_looks_of_none() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photo(&app, &anna, dir.path(), &["red", "lime"]).await;
    // From the left edge of the one to the right edge of the other: a third of it is either's.
    let wide = width_of(&app, asset);
    let (face, _) = add(&app, &anna, asset, [32.0 / wide, 64.0 / 240.0, 192.0 / wide, 64.0 / 240.0]).await;
    name(&app, &anna, face, "Ben").await;

    app.turn_faces_on().await;
    recognised(&app).await;

    assert_eq!(faces_in(&app, &anna, asset).await.len(), 3);
    let looks = "SELECT count(*) FROM faces WHERE id = ?1 AND vector IS NOT NULL";
    assert_eq!(app.query_i64(looks, [face.to_string()]).await, 0);
}

#[tokio::test]
async fn a_drawn_frame_moves_and_goes_back_unless_somebody_moved_it_since() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photo(&app, &anna, dir.path(), &["red"]).await;
    move_to(&app, &anna, &[asset], "shared").await;
    recognised(&app).await;
    let found = faces_in(&app, &anna, asset).await[0];
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    let near_found = around(place_of(&app, &anna, asset, found).await, 0.05);
    let conflict = |code: &str| (StatusCode::CONFLICT, code.to_owned());
    assert_eq!(refusal(&app, &anna, &moving(found, EMPTY)).await, conflict("face_not_drawn"));
    assert_eq!(refusal(&app, &anna, &moving(face, near_found)).await, conflict("place_taken"));

    let (first_place, second_place) = ([0.6, 0.7, 0.1, 0.2], [0.5, 0.7, 0.2, 0.25]);
    let by_anna = run(&app, &anna, &moving(face, first_place)).await;
    assert_eq!(place_of(&app, &ben, asset, face).await, first_place);
    let by_ben = run(&app, &ben, &moving(face, second_place)).await;
    run(&app, &anna, &undoing(by_anna)).await;
    assert_eq!(place_of(&app, &anna, asset, face).await, second_place, "Ben's change stays");
    run(&app, &ben, &undoing(by_ben)).await;
    assert_eq!(place_of(&app, &anna, asset, face).await, first_place);

    let away = run(&app, &anna, &moving(face, EMPTY)).await;
    let (other, _) = add(&app, &ben, asset, first_place).await;
    run(&app, &anna, &undoing(away)).await;
    assert_eq!(place_of(&app, &anna, asset, face).await, EMPTY, "somebody else has the place by now");
    assert_eq!(place_of(&app, &anna, asset, other).await, first_place);
}

#[tokio::test]
async fn a_moved_frame_loses_the_looks_and_the_person_the_server_gave_it() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let assets = photos(&app, &anna, dir.path(), &["red"], 3).await;
    let red = first(&app, assets[0]).await.expect("a person");
    let found = faces_in(&app, &anna, assets[0]).await[0];
    let at = place_of(&app, &anna, assets[0], found).await;
    run(&app, &anna, &dismissing(found)).await;
    let (face, _) = add(&app, &anna, assets[0], at).await;
    recognised(&app).await;
    assert_eq!(people_of(&app, assets[0]).await, [Some(red.to_string())], "the server knows who was drawn");
    let thumbnail = format!("/api/faces/{face}/thumbnail");
    let before = get(&app, &anna, &thumbnail).await.body;

    let moved = run(&app, &anna, &moving(face, EMPTY)).await;
    assert_eq!(people_of(&app, assets[0]).await, [None], "nobody said who is there");
    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE vector IS NOT NULL", []).await, 2);
    assert_ne!(get(&app, &anna, &thumbnail).await.body, before);

    run(&app, &anna, &undoing(moved)).await;
    assert_eq!(people_of(&app, assets[0]).await, [Some(red.to_string())]);
    assert_eq!(get(&app, &anna, &thumbnail).await.body, before);
    let cut_outs = std::fs::read_dir(app.state().derived().faces_dir(assets[0])).expect("cut-outs");
    assert_eq!(cut_outs.count(), 1, "those of other places go");
    recognised(&app).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE vector IS NOT NULL", []).await, 3);

    let moved = run(&app, &anna, &moving(face, EMPTY)).await;
    run(&app, &anna, &moving(face, [0.6, 0.7, 0.1, 0.2])).await;
    run(&app, &anna, &undoing(moved)).await;
    assert_eq!(people_of(&app, assets[0]).await, [None], "the person belongs to the place before");
}

#[tokio::test]
async fn what_is_not_a_face_is_not_found_again_and_comes_back_when_undone() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let assets = photos(&app, &anna, dir.path(), &["red", "lime"], 3).await;
    let statue = faces_in(&app, &anna, assets[0]).await[0];
    let at = place_of(&app, &anna, assets[0], statue).await;
    let (red, lime) = {
        let people = people_of(&app, assets[0]).await;
        (people[0].clone().expect("red"), people[1].clone().expect("lime"))
    };
    let theirs = |kind: &str, person: &str| json!({ "type": kind, "personId": person, "faces": { "by": "ids", "faceIds": [statue] } });
    run(&app, &anna, &theirs("assignFaces", &red)).await;
    run(&app, &anna, &theirs("rejectFaces", &lime)).await;
    let before = decisions(&app).await;

    let dismissed = run(&app, &anna, &dismissing(statue)).await;
    assert_eq!(people_of(&app, assets[0]).await, [Some(lime.clone())]);
    assert_eq!(app.query_i64("SELECT count(*) FROM face_rejections", []).await, 0);
    let gone = get(&app, &anna, &format!("/api/faces/{statue}/thumbnail")).await;
    assert_eq!(gone.error(), "face_not_found");
    for body in [theirs("assignFaces", &red), dismissing(statue), moving(statue, EMPTY)] {
        assert_eq!(refusal(&app, &anna, &body).await.1, "faces_not_found", "{body}");
    }
    recognised(&app).await;
    run_now(app.state(), Job::Derive(Derive { asset: assets[0] })).await.expect("rendered again");
    recognised(&app).await;
    new_model(&app).await;
    assert_eq!(people_of(&app, assets[0]).await, [Some(lime.clone())]);
    let suggestions = get(&app, &anna, "/api/people/suggestions?scope=all").await.json();
    assert!(!suggestions.to_string().contains(&statue.to_string()));

    run(&app, &anna, &undoing(dismissed)).await;
    assert_eq!(decisions(&app).await, before);
    assert_eq!(place_of(&app, &anna, assets[0], statue).await, at);
    recognised(&app).await;
    assert_eq!(faces_in(&app, &anna, assets[0]).await.len(), 2);
    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE vector IS NULL", []).await, 0, "looked at again");
    assert_eq!(app.query_i64("SELECT count(*) FROM dismissed_faces", []).await, 0);

    // Somebody marks the same place while the first undo is still open.
    let dismissed = run(&app, &anna, &dismissing(statue)).await;
    let (face, _) = add(&app, &anna, assets[0], at).await;
    run(&app, &anna, &undoing(dismissed)).await;
    let faces = faces_in(&app, &anna, assets[0]).await;
    assert!(faces.contains(&face) && !faces.contains(&statue), "one face at one place");
}

#[tokio::test]
async fn a_dismissed_frame_keeps_nothing_away_unless_the_server_found_the_face_too() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let assets = [plain(&app, &anna, dir.path()).await, plain(&app, &anna, dir.path()).await];
    let head = [0.03, 0.15, 0.2, 0.45];
    let mut frames = Vec::new();
    for asset in assets {
        frames.push(add(&app, &anna, asset, head).await.0);
    }
    run(&app, &anna, &dismissing(frames[0])).await;
    app.turn_faces_on().await;
    recognised(&app).await;
    assert_eq!(people_of(&app, assets[0]).await.len(), 1, "taking a frame of one's own away says nothing of the place");
    assert_eq!(faces_in(&app, &anna, assets[1]).await, [frames[1]]);

    run(&app, &anna, &dismissing(frames[1])).await;
    recognised(&app).await;
    assert_eq!(faces_in(&app, &anna, assets[1]).await.len(), 0, "the frame was wider than what the server finds");

    app.sql("UPDATE people_edits SET created_at = 0", []).await;
    app.store().write(|tx| Ok::<_, Error>(crate::db::people::prune(tx, 1)?)).await.expect("pruned");
    let kept = "SELECT group_concat(id) FROM dismissed_faces";
    assert_eq!(app.query_text(kept).await, frames[1].to_string(), "what can no longer be undone and says nothing goes");
}

#[tokio::test]
async fn an_added_face_is_taken_back_unless_it_is_somebody_by_now() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = plain(&app, &anna, dir.path()).await;
    move_to(&app, &anna, &[asset], "shared").await;

    let (named, by_anna) = add(&app, &anna, asset, EMPTY).await;
    name(&app, &ben, named, "Carl").await;
    assert_eq!(refusal(&app, &ben, &undoing(by_anna)).await.1, "edit_not_found", "it is Anna's to undo");
    run(&app, &anna, &undoing(by_anna)).await;
    assert_eq!(faces_in(&app, &anna, asset).await, [named], "Ben said who it is");

    let (found, by_anna) = add(&app, &anna, asset, [0.03, 0.15, 0.2, 0.45]).await;
    app.turn_faces_on().await;
    recognised(&app).await;
    run(&app, &anna, &undoing(by_anna)).await;
    recognised(&app).await;
    let faces = shown(&app, &anna, asset).await["faces"].clone();
    assert_eq!((id_of(&faces[0]), &faces[0]["drawn"]), (found, &json!(false)), "the server found it as well");
    assert!(faces[0]["top"].as_f64().expect("top") > 0.2, "where the server sees it");
}

#[tokio::test]
async fn frames_and_what_is_no_face_move_between_libraries_and_the_people_stay() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photos(&app, &anna, dir.path(), &["red", "lime"], 1).await[0];
    let found = faces_in(&app, &anna, asset).await;
    let (statue, somebody) = (found[0], found[1]);
    name(&app, &anna, statue, "Zeus").await;
    let (zeus, dismissed) = (first(&app, asset).await, run(&app, &anna, &dismissing(statue)).await);
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    let (secret, _) = name(&app, &anna, face, "Secret").await;

    move_to(&app, &anna, &[asset], "shared").await;
    recognised(&app).await;
    assert_eq!(faces_in(&app, &ben, asset).await, [somebody, face], "the statue stays away");
    assert_eq!(people_of(&app, asset).await, [None, None], "a name is for the members of its library");
    assert_eq!(list(&app, &ben, "all").await, []);
    run(&app, &anna, &undoing(dismissed)).await;
    assert_eq!(faces_in(&app, &anna, asset).await.len(), 2, "it was a face of another library");

    move_to(&app, &anna, &[asset], "personal").await;
    recognised(&app).await;
    assert_eq!(people_of(&app, asset).await, [None, Some(secret.to_string())]);
    assert_eq!(refusal(&app, &anna, &undoing(dismissed)).await.1, "edit_not_found", "undone once");
    assert_eq!(
        zeus.map(|zeus| zeus.to_string()),
        Some(app.query_text("SELECT id FROM people WHERE name = 'Zeus'").await)
    );
}

#[tokio::test]
async fn undoing_not_a_face_after_a_move_there_and_back_finds_the_people_of_both_libraries() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = plain(&app, &anna, dir.path()).await;
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    let (hers, _) = name(&app, &anna, face, "Grandma").await;
    move_to(&app, &anna, &[asset], "shared").await;
    let (theirs, _) = name(&app, &anna, face, "Rosa").await;
    let dismissed = run(&app, &anna, &dismissing(face)).await;
    move_to(&app, &anna, &[asset], "personal").await;
    move_to(&app, &anna, &[asset], "shared").await;

    run(&app, &anna, &undoing(dismissed)).await;

    assert_eq!(first(&app, asset).await, Some(theirs));
    move_to(&app, &anna, &[asset], "personal").await;
    assert_eq!(first(&app, asset).await, Some(hers));
}

#[tokio::test]
async fn copies_of_a_library_keep_frames_and_what_is_no_face() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photos(&app, &anna, dir.path(), &["red", "lime"], 1).await[0];
    move_to(&app, &anna, &[asset], "shared").await;
    let statue = faces_in(&app, &anna, asset).await[0];
    run(&app, &anna, &dismissing(statue)).await;
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    name(&app, &anna, face, "Grandma").await;

    let leave =
        request(Method::POST, "/api/libraries/shared/leave").session(&ben).json(&json!({ "keep": "everything" }));
    assert!(app.send(leave).await.status.is_success());
    new_model(&app).await;

    let copy: Uuid = app
        .query_text("SELECT a.id FROM assets a JOIN libraries l ON l.id = a.library_id WHERE l.kind = 'personal'")
        .await
        .parse()
        .expect("a copy");
    let faces = shown(&app, &ben, copy).await["faces"].clone();
    assert_eq!(faces.as_array().map(Vec::len), Some(2), "{faces}");
    assert_eq!((&faces[1]["person"]["name"], &faces[1]["drawn"]), (&json!("Grandma"), &json!(true)));
    let [left, top, ..] = place_of(&app, &ben, copy, id_of(&faces[1])).await;
    assert_eq!([left, top], EMPTY[..2]);
}

#[tokio::test]
async fn a_photo_deleted_for_good_takes_its_frames_along() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photos(&app, &anna, dir.path(), &["red"], 1).await[0];
    run(&app, &anna, &dismissing(faces_in(&app, &anna, asset).await[0])).await;
    add(&app, &anna, asset, EMPTY).await;

    for kind in ["trash", "deletePermanently"] {
        run(&app, &anna, &json!({ "type": kind, "assetIds": [asset] })).await;
    }

    let left = "SELECT (SELECT count(*) FROM faces) + (SELECT count(*) FROM dismissed_faces)";
    assert_eq!(app.query_i64(left, []).await, 0);
}

#[tokio::test]
async fn deleting_what_was_found_keeps_statues_away() {
    let app = TestApp::new();
    app.turn_faces_on().await;
    let admin = app.sign_up("admin", true).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = photos(&app, &admin, dir.path(), &["red", "lime"], 1).await[0];
    let dismissed = run(&app, &admin, &dismissing(faces_in(&app, &admin, asset).await[0])).await;

    app.send(request(Method::DELETE, "/api/admin/faces").session(&admin).empty()).await;
    run(&app, &admin, &undoing(dismissed)).await;
    assert_eq!(faces_in(&app, &admin, asset).await.len(), 0, "what the server found is deleted for good");

    app.turn_faces_on().await;
    recognised(&app).await;
    assert_eq!(faces_in(&app, &admin, asset).await.len(), 1);
}

#[tokio::test]
async fn a_frame_is_where_the_photo_shows_it_however_the_camera_was_held() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    // The red square of the file, as each EXIF orientation shows it: centre x and y, and whether the sides swap.
    let (x, y) = (64.0 / 640.0, 96.0 / 240.0);
    for (orientation, centre, turned) in [
        (1, (x, y), false),
        (2, (1.0 - x, y), false),
        (3, (1.0 - x, 1.0 - y), false),
        (4, (x, 1.0 - y), false),
        (5, (y, x), true),
        (6, (1.0 - y, x), true),
        (7, (1.0 - y, 1.0 - x), true),
        (8, (y, 1.0 - x), true),
    ] {
        let file = fixtures::faces(dir.path(), &format!("{orientation}.jpg"), &["red"], 80);
        fixtures::tag(&file, &["-n", &format!("-Orientation={orientation}")]);
        let asset = app.upload(&anna, "photo", &file).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        let (width, height) = if turned { (64.0 / 240.0, 0.1) } else { (0.1, 64.0 / 240.0) };
        let (face, _) = add(&app, &anna, asset, [centre.0 - width / 2.0, centre.1 - height / 2.0, width, height]).await;

        let cut = get(&app, &anna, &format!("/api/faces/{face}/thumbnail")).await;

        let cut = image::load_from_memory(&cut.body).expect("a picture").into_rgb8();
        let (middle, corner) = (cut.get_pixel(128, 128), cut.get_pixel(4, 4));
        assert!(middle[0] > 200 && corner[0] < 60, "orientation {orientation}: {middle:?} {corner:?}");
    }
}

/// The pixels of [`square`] and where the red one is.
const PLAIN: (u32, u32) = (640, 240);
const RED: CropArea = CropArea { left: 0.05, top: 64.0 / 240.0, width: 0.1, height: 64.0 / 240.0 };

fn sides(CropArea { left, top, width, height }: CropArea) -> [f64; 4] {
    [left, top, width, height]
}

fn area([left, top, width, height]: [f64; 4]) -> CropArea {
    CropArea { left, top, width, height }
}

fn assert_near(actual: [f64; 4], expected: [f64; 4], what: &str) {
    let near = actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9);
    assert!(near, "{what}: {actual:?} is not {expected:?}");
}

/// A photo with a red square that no model looked at.
async fn square(app: &TestApp, session: &Session, dir: &Path) -> Uuid {
    let asset = app.upload(session, "photo", &fixtures::faces(dir, "square.jpg", &["red"], 80)).await;
    run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
    asset
}

/// Shows the photo with `edit` and returns what names its turn and crop.
async fn edited(app: &TestApp, session: &Session, asset: Uuid, edit: &PhotoEdit) -> Uuid {
    run(app, session, &json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit })).await;
    run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
    id_in(&shown(app, session, asset).await["edit"]["rendering"]["geometryId"])
}

fn id_in(value: &Value) -> Uuid {
    value.as_str().and_then(|id| id.parse().ok()).expect("an id")
}

/// `command` with a place in the photo as `geometry` names it.
fn on(geometry: Uuid, mut command: Value) -> Value {
    command["geometryId"] = json!(geometry);
    command
}

#[tokio::test]
async fn a_frame_in_an_edited_photo_is_around_the_same_part_of_its_file() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    let crop = |left, top, width, height| CropArea { left, top, width, height };
    let edits = [
        PhotoEdit { mirrored: true, ..PhotoEdit::none() },
        PhotoEdit { quarter_turns: 1, ..PhotoEdit::none() },
        PhotoEdit { quarter_turns: 2, ..PhotoEdit::none() },
        PhotoEdit { mirrored: true, quarter_turns: 3, ..PhotoEdit::none() },
        PhotoEdit { crop: crop(0.0, 0.1, 0.4, 0.8), ..PhotoEdit::none() },
        PhotoEdit { straighten: 3.0, crop: crop(0.03, 0.1, 0.9, 0.8), ..PhotoEdit::none() },
        PhotoEdit {
            mirrored: true,
            quarter_turns: 1,
            straighten: -4.0,
            crop: crop(0.25, 0.55, 0.6, 0.4),
            ..PhotoEdit::none()
        },
        PhotoEdit {
            crop: crop(0.035, 0.07, 0.93, 0.93),
            perspective: Some(Perspective { vertical: -50.0, horizontal: 0.0 }),
            ..PhotoEdit::none()
        },
        PhotoEdit {
            mirrored: true,
            quarter_turns: 1,
            straighten: -2.0,
            crop: crop(0.0, 0.081, 0.919, 0.919),
            perspective: Some(Perspective { vertical: -30.0, horizontal: 20.0 }),
            ..PhotoEdit::none()
        },
    ];
    for edit in edits {
        let rendering = edited(&app, &anna, asset, &edit).await;
        let at = sides(edit.place_of(RED, PLAIN.0, PLAIN.1));
        let face = Uuid::now_v7();

        let added = run(&app, &anna, &on(rendering, adding(face, asset, at))).await;

        assert_near(place_of(&app, &anna, asset, face).await, at, &format!("{edit:?}"));
        let cut = get(&app, &anna, &format!("/api/faces/{face}/thumbnail")).await;
        let cut = image::load_from_memory(&cut.body).expect("a picture").into_rgb8();
        let (middle, corner) = (cut.get_pixel(128, 128), cut.get_pixel(4, 4));
        assert!(middle[0] > 200 && corner[0] < 60, "{edit:?}: {middle:?} {corner:?}");

        let away = around(at, -0.2);
        let moved = run(&app, &anna, &on(rendering, moving(face, away))).await;
        assert_near(place_of(&app, &anna, asset, face).await, away, &format!("{edit:?}"));
        run(&app, &anna, &undoing(moved)).await;
        run(&app, &anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
        assert_near(place_of(&app, &anna, asset, face).await, sides(RED), &format!("{edit:?}"));
        run(&app, &anna, &undoing(added)).await;
    }
}

#[tokio::test]
async fn a_place_in_another_picture_than_the_photo_shows_is_refused() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    move_to(&app, &anna, &[asset], "shared").await;
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    let refused = async |geometry: Option<Uuid>| {
        for mut body in [adding(Uuid::now_v7(), asset, [0.1; 4]), moving(face, [0.1; 4])] {
            body["geometryId"] = json!(geometry);
            let changed = (StatusCode::CONFLICT, "picture_changed".to_owned());
            assert_eq!(refusal(&app, &anna, &body).await, changed, "{body}");
        }
    };
    refused(Some(Uuid::now_v7())).await;

    let turned = PhotoEdit { quarter_turns: 1, ..PhotoEdit::none() };
    let first = edited(&app, &ben, asset, &turned).await;
    refused(None).await;
    run(&app, &ben, &json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 })).await;
    let at = [0.2, 0.1, 0.3, 0.1];
    run(&app, &anna, &on(first, moving(face, at))).await;
    assert_near(place_of(&app, &anna, asset, face).await, at, "the photo shows the picture before until that is drawn");
    run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
    refused(Some(first)).await;
    refused(None).await;

    run(&app, &ben, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    refused(Some(first)).await;
    assert_eq!(faces_in(&app, &anna, asset).await, [face]);
    let file = sides(turned.part_at(area(at), PLAIN.0, PLAIN.1));
    assert_near(place_of(&app, &anna, asset, face).await, file, "nothing of it changed anything");
}

#[tokio::test]
async fn a_place_stays_right_while_only_light_and_colour_change() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    let (face, _) = add(&app, &anna, asset, EMPTY).await;
    let brighter = |exposure: f64| Adjustments { exposure, ..Adjustments::default() };
    let shows = async |edit: PhotoEdit| {
        run(&app, &anna, &json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit })).await;
        run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
        let mut rendering = shown(&app, &anna, asset).await["edit"]["rendering"].take();
        (rendering["id"].take(), rendering["geometryId"].take())
    };
    let seq = async || app.query_i64("SELECT seq FROM faces", []).await;
    let at = [0.2, 0.1, 0.3, 0.1];

    let before = seq().await;
    let (_, none) = shows(PhotoEdit { adjustments: brighter(1.0), ..PhotoEdit::none() }).await;
    assert_eq!((none, seq().await), (Value::Null, before), "the file with other colours");
    run(&app, &anna, &moving(face, at)).await;
    assert_near(place_of(&app, &anna, asset, face).await, at, "in the file");

    let turned = PhotoEdit { quarter_turns: 1, ..PhotoEdit::none() };
    let (first, geometry) = shows(turned.clone()).await;
    let before = seq().await;
    let (second, same) = shows(PhotoEdit { adjustments: brighter(0.5), ..turned.clone() }).await;
    assert_ne!(first, second);
    assert_eq!((&same, seq().await), (&geometry, before));
    run(&app, &anna, &on(id_in(&geometry), moving(face, at))).await;
    assert_near(place_of(&app, &anna, asset, face).await, at, "in the turned photo");

    let crop = CropArea { left: 0.2, top: 0.2, width: 0.6, height: 0.6 };
    let cropped = PhotoEdit { crop, ..turned.turned_by(1) };
    let tilted = PhotoEdit { perspective: Some(Perspective { vertical: 1.0, horizontal: 0.0 }), ..cropped.clone() };
    let mut last = geometry;
    for edit in [cropped, tilted] {
        let (_, other) = shows(edit).await;
        assert_ne!(other, last);
        let refused = refusal(&app, &anna, &on(id_in(&last), moving(face, at))).await;
        assert_eq!(refused, (StatusCode::CONFLICT, "picture_changed".to_owned()));
        last = other;
    }
}

#[tokio::test]
async fn a_frame_the_crop_cut_keeps_what_is_behind_the_edges_that_stay() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    let whole = [0.2, 0.3, 0.2, 0.4];
    let (face, _) = add(&app, &anna, asset, whole).await;
    // The left half of the frame is behind the left edge of the picture.
    let edit = PhotoEdit { crop: area([0.3, 0.0, 0.5, 1.0]), ..PhotoEdit::none() };
    let rendering = edited(&app, &anna, asset, &edit).await;
    let in_file = async || sides(edit.part_at(area(place_of(&app, &anna, asset, face).await), PLAIN.0, PLAIN.1));
    let stored = async || {
        let part = "SELECT \"left\" || ' ' || top || ' ' || width || ' ' || height FROM faces";
        let numbers = app.query_text(part).await;
        let numbers: Vec<f64> = numbers.split(' ').map(|number| number.parse().expect("a number")).collect();
        <[f64; 4]>::try_from(numbers).expect("four sides")
    };
    let seen = place_of(&app, &anna, asset, face).await;
    assert_near(seen, [0.0, 0.3, 0.2, 0.4], "half of it is seen");

    for _ in 0..3 {
        run(&app, &anna, &on(rendering, moving(face, seen))).await;
        assert_near(stored().await, whole, "it stays as it was");
        assert_near(place_of(&app, &anna, asset, face).await, seen, "and looks so");
    }
    run(&app, &anna, &on(rendering, moving(face, [0.0, 0.5, 0.3, 0.4]))).await;
    assert_near(stored().await, [0.2, 0.5, 0.25, 0.4], "lower and with another right edge");
    run(&app, &anna, &on(rendering, moving(face, [0.1, 0.5, 0.3, 0.4]))).await;
    assert_near(stored().await, [0.35, 0.5, 0.15, 0.4], "what left the edge is all there is");
    assert_near(in_file().await, stored().await, "and none of it is cut");

    // Away from the picture there is no edge to keep.
    let elsewhere = PhotoEdit { crop: area([0.6, 0.0, 0.4, 1.0]), ..PhotoEdit::none() };
    let rendering = edited(&app, &anna, asset, &elsewhere).await;
    assert_near(place_of(&app, &anna, asset, face).await, [0.0, 0.5, 0.0, 0.4], "it is cut away");
    run(&app, &anna, &on(rendering, moving(face, [0.0, 0.1, 0.5, 0.2]))).await;
    assert_near(stored().await, [0.6, 0.1, 0.2, 0.2], "a new place is as it was drawn");
}

#[tokio::test]
async fn a_frame_in_the_corner_of_a_straightened_photo_ends_where_the_photo_does() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    // The crop touches the upper and the lower side of the photo with its corners.
    let edit = PhotoEdit { straighten: 45.0, crop: area([0.375, 0.13, 0.25, 0.74]), ..PhotoEdit::none() };
    let rendering = edited(&app, &anna, asset, &edit).await;
    let corner = [0.9, 0.0, 0.1, 0.4];
    let raw = edit.part_at(area(corner), PLAIN.0, PLAIN.1);
    assert!(raw.top < 0.0, "{raw:?}");
    let face = Uuid::now_v7();

    run(&app, &anna, &on(rendering, adding(face, asset, corner))).await;

    let seen = place_of(&app, &anna, asset, face).await;
    let kept = edit.part_at(area(seen), PLAIN.0, PLAIN.1);
    assert_near(sides(kept), [raw.left, 0.0, raw.width, raw.height + raw.top], "what is on the photo");
    for _ in 0..3 {
        run(&app, &anna, &on(rendering, moving(face, seen))).await;
        assert_near(place_of(&app, &anna, asset, face).await, seen, "cut once, not each time");
    }
}

#[tokio::test]
async fn a_cut_out_follows_its_frame_and_the_turns_of_its_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("directory");
    let asset = square(&app, &anna, dir.path()).await;
    // The red square is in the left half of this frame.
    let (face, _) = add(&app, &anna, asset, [0.05, 64.0 / 240.0, 0.2, 128.0 / 240.0]).await;
    let uri = format!("/api/faces/{face}/thumbnail");
    let files = || std::fs::read_dir(app.state().derived().faces_dir(asset)).expect("cut-outs").count();
    let before = get(&app, &anna, &uri).await;
    let tag_of = |response: &TestResponse| response.headers[header::ETAG].to_str().expect("a tag").to_owned();
    let again = async |held: &TestResponse| {
        let tag = tag_of(held);
        app.send(request(Method::GET, &uri).session(&anna).header(header::IF_NONE_MATCH, tag).empty()).await
    };
    assert_eq!(again(&before).await.status, StatusCode::NOT_MODIFIED);

    // Within the same second, so its time says nothing.
    let edit = PhotoEdit { mirrored: true, ..PhotoEdit::none() };
    let rendering = edited(&app, &anna, asset, &edit).await;
    let mirrored = again(&before).await;
    assert_eq!((mirrored.status, files()), (StatusCode::OK, 1));
    assert_ne!(mirrored.body, before.body);
    let [left, top, width, height] = place_of(&app, &anna, asset, face).await;
    run(&app, &anna, &on(rendering, moving(face, [left - 0.1, top, width, height]))).await;
    let moved = again(&mirrored).await;
    assert_eq!((moved.status, files()), (StatusCode::OK, 1));
    assert_ne!(moved.body, mirrored.body);
    assert_eq!(again(&moved).await.status, StatusCode::NOT_MODIFIED);
}
