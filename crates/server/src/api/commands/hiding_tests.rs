//! What a user hides is gone for them, as if it had never been there, and nobody else notices.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::{album, link};
use crate::api::album_members::tests::share;
use crate::api::album_rules::tests::person;
use crate::api::duplicates::tests::{duplicates, group};
use crate::api::libraries::tests::leave;
use crate::api::notices::tests::notices;
use crate::api::timeline::tests::{DAY, MAY, add, add_resource, get, ids_in, ids_of, stack};
use crate::api::{album_assets, command, command_with, ids, invite, listed_albums, move_to, shared_with};
use crate::db;
use crate::error::Error;
use crate::testing::{Session, TestApp, TestResponse, request};

const NOTHING: [Uuid; 0] = [];
const LIBRARY: &str = "/api/timeline?scope=all&month=2024-05";

async fn applied(app: &TestApp, session: &Session, change: &Value) -> Uuid {
    let id = Uuid::now_v7();
    let response = command_with(app, session, id, change).await;
    assert_eq!(response.status, StatusCode::OK, "{change}: {:?}", response.body);
    id
}

async fn hide(app: &TestApp, session: &Session, assets: &[Uuid]) -> Uuid {
    applied(app, session, &json!({ "type": "hide", "assetIds": assets })).await
}

async fn undo(app: &TestApp, session: &Session, hiding: Uuid) -> TestResponse {
    command(app, session, &json!({ "type": "undoHide", "commandId": hiding })).await
}

async fn answer(app: &TestApp, session: &Session, uri: &str) -> TestResponse {
    app.send(request(Method::GET, uri).session(session).empty()).await
}

/// The user of each mark on the asset, in order.
async fn hidden_from(app: &TestApp, asset: Uuid) -> Vec<String> {
    app.store()
        .read(move |conn| {
            let mut statement =
                conn.prepare("SELECT user_id FROM hidden_assets WHERE asset_id = ?1 ORDER BY user_id")?;
            let users = statement.query_map([asset.to_string()], |row| row.get(0))?;
            Ok::<_, Error>(users.collect::<Result<Vec<String>, _>>()?)
        })
        .await
        .expect("the marks")
}

/// Has the server look at the asset again, as after a file of it arrived.
async fn arrives(app: &TestApp, asset: Uuid) {
    app.store()
        .write(move |tx| Ok::<_, Error>(db::assets::refresh(tx, asset).map(drop)?))
        .await
        .expect("the asset is looked at");
}

/// Anna and Ben with a shared library.
async fn house() -> (TestApp, Session, Session) {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    shared_with(&app, &anna, &[&ben]).await;
    (app, anna, ben)
}

#[tokio::test]
async fn what_somebody_hides_is_gone_for_them_and_unchanged_for_everybody_else() {
    let (app, anna, ben) = house().await;
    let photo = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let other = add(&app, &anna, "shared", 2, Some(MAY + DAY)).await;
    let detail = format!("/api/assets/{photo}");
    let annas = (get(&app, &anna, &detail).await, get(&app, &anna, LIBRARY).await, app.latest(&anna).await);

    hide(&app, &ben, &[photo]).await;

    assert_eq!(ids_in(&app, &ben, LIBRARY).await, [other]);
    let gone = answer(&app, &ben, &detail).await;
    let unknown = answer(&app, &ben, &format!("/api/assets/{}", Uuid::now_v7())).await;
    assert_eq!((gone.status, gone.body), (unknown.status, unknown.body));
    let after = (get(&app, &anna, &detail).await, get(&app, &anna, LIBRARY).await, app.latest(&anna).await);
    assert_eq!(after, annas, "Anna sees the photo as before and hears of nothing");
}

#[tokio::test]
async fn what_shows_the_same_is_hidden_together() {
    let (app, anna, ben) = house().await;
    let burst = [
        add(&app, &anna, "shared", 1, Some(MAY)).await,
        add(&app, &anna, "shared", 2, Some(MAY + 1)).await,
        add(&app, &anna, "shared", 3, Some(MAY + 2)).await,
    ];
    stack(&app, &burst, burst[1]).await;
    let copy = add(&app, &ben, "personal", 1, Some(MAY)).await;
    let annas_copy = add(&app, &anna, "personal", 1, Some(MAY)).await;
    let trashed_copy = add(&app, &ben, "personal", 1, Some(MAY)).await;
    applied(&app, &ben, &json!({ "type": "trash", "assetIds": [trashed_copy] })).await;
    let other = add(&app, &ben, "personal", 4, Some(MAY)).await;
    assert_eq!(ids_in(&app, &ben, LIBRARY).await, [burst[1], other]);

    hide(&app, &ben, &[burst[1]]).await;

    assert_eq!(ids_in(&app, &ben, LIBRARY).await, [other], "neither the rest of the burst nor the copy comes up");
    for asset in [burst[0], burst[1], burst[2], copy, trashed_copy] {
        assert_eq!(hidden_from(&app, asset).await, [ben.id.as_str()]);
    }
    assert_eq!(hidden_from(&app, annas_copy).await, [""; 0], "that is not his to see");
    assert_eq!(get(&app, &ben, "/api/trash").await["assets"], json!([]));
    assert_eq!(ids_in(&app, &anna, LIBRARY).await, [burst[1]]);
}

#[tokio::test]
async fn what_joins_a_hidden_photo_later_is_hidden_too() {
    let (app, anna, ben) = house().await;
    let first = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let own = add(&app, &ben, "personal", 7, Some(MAY)).await;
    app.sql("UPDATE assets SET burst_id = 'b' WHERE id = ?1", [first.to_string()]).await;
    hide(&app, &ben, &[first, own]).await;

    // Another shot of the burst.
    let second = add(&app, &anna, "shared", 2, Some(MAY + 1)).await;
    app.sql("UPDATE assets SET burst_id = 'b' WHERE id = ?1", [second.to_string()]).await;
    let shared = app.query_text("SELECT id FROM libraries WHERE kind = 'shared'").await.parse().expect("an id");
    app.store()
        .write(move |tx| Ok::<_, Error>(db::stacks::restack_burst(tx, shared, "b", 0)?))
        .await
        .expect("the burst is stacked");
    // The same files from Anna: one arrives in the shared library, the other she moves there.
    let arrived = add(&app, &anna, "shared", 1, Some(MAY)).await;
    arrives(&app, arrived).await;
    let moved = add(&app, &anna, "personal", 7, Some(MAY)).await;
    arrives(&app, moved).await;
    assert_eq!(hidden_from(&app, moved).await, [""; 0]);
    assert_eq!(move_to(&app, &anna, &[moved], "shared").await.status, StatusCode::NO_CONTENT);
    let other = add(&app, &anna, "shared", 3, Some(MAY)).await;
    arrives(&app, other).await;

    let seen = answer(&app, &ben, &format!("/api/assets/{other}")).await;
    assert_eq!(seen.status, StatusCode::OK, "what only came along with them is there");
    for asset in [first, own, second, arrived, moved] {
        assert_eq!(hidden_from(&app, asset).await, [ben.id.as_str()]);
    }
}

#[tokio::test]
async fn a_mark_goes_with_a_photo_between_libraries_and_with_who_leaves_the_shared_one_and_comes_back() {
    let (app, anna, ben) = house().await;
    let bens = add(&app, &ben, "shared", 1, Some(MAY)).await;
    let annas = add(&app, &anna, "shared", 2, Some(MAY)).await;
    hide(&app, &ben, &[bens, annas]).await;
    assert_eq!(
        move_to(&app, &ben, &[bens], "personal").await.status,
        StatusCode::NOT_FOUND,
        "as one that is not there"
    );

    assert_eq!(leave(&app, &ben, "everything").await.status, StatusCode::NO_CONTENT);

    assert_eq!(ids_in(&app, &ben, LIBRARY).await, NOTHING, "the copies he keeps are hidden");
    assert_eq!(
        app.query_i64(
            "SELECT count(*) FROM assets WHERE library_id IN (SELECT id FROM libraries WHERE owner_id = ?1)",
            [ben.id.clone()]
        )
        .await,
        2
    );
    assert_eq!(ids_in(&app, &anna, LIBRARY).await.len(), 2);

    // Somebody else brings a file he hid into the library before he is back.
    let again = add(&app, &anna, "shared", 1, Some(MAY)).await;
    arrives(&app, again).await;
    let invitation = invite(&app, &anna, &ben.id).await.json()["id"].as_str().expect("an id").to_owned();
    let accepted = crate::api::answer(&app, &ben, &invitation, "accept").await;
    assert_eq!(accepted.status, StatusCode::OK);

    assert_eq!(ids_in(&app, &ben, LIBRARY).await, NOTHING);
}

#[tokio::test]
async fn hiding_is_taken_back_by_who_hid_as_long_as_they_are_likely_there() {
    let (app, anna, ben) = house().await;
    let photos = [
        add(&app, &ben, "personal", 1, Some(MAY)).await,
        add(&app, &ben, "personal", 2, Some(MAY + 1)).await,
        add(&app, &ben, "personal", 3, Some(MAY + 2)).await,
    ];
    stack(&app, &photos[..2], photos[0]).await;
    let first = hide(&app, &ben, &photos[..1]).await;
    let second = hide(&app, &ben, &photos[2..]).await;
    let refused = async |session: &Session, hiding: Uuid| {
        let response = undo(&app, session, hiding).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "hiding_not_found".to_owned()));
    };

    refused(&anna, first).await;
    refused(&ben, Uuid::now_v7()).await;
    assert_eq!(undo(&app, &ben, first).await.status, StatusCode::OK);
    assert_eq!(ids_in(&app, &ben, LIBRARY).await, [photos[0]], "with its stack, and not what he hid otherwise");
    refused(&ben, first).await;

    app.sql("UPDATE hidden_assets SET hidden_at = hidden_at - 300", []).await;
    refused(&ben, second).await;
}

#[tokio::test]
async fn hides_only_what_the_user_sees_outside_the_trash_and_all_of_it_or_nothing() {
    let (app, anna, ben) = house().await;
    let own = add(&app, &ben, "personal", 1, Some(MAY)).await;
    let foreign = add(&app, &anna, "personal", 2, Some(MAY)).await;
    let trashed = add(&app, &ben, "personal", 3, Some(MAY)).await;
    applied(&app, &ben, &json!({ "type": "trash", "assetIds": [trashed] })).await;
    let refusal = async |assets: &[Uuid]| {
        let response = command(&app, &ben, &json!({ "type": "hide", "assetIds": assets })).await;
        (response.status, response.error(), response.json()["assetIds"].clone())
    };

    assert_eq!(
        refusal(&[own, foreign]).await,
        (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([foreign]))
    );
    assert_eq!(refusal(&[own, trashed]).await, (StatusCode::CONFLICT, "asset_trashed".to_owned(), json!([trashed])));
    assert_eq!(hidden_from(&app, own).await, [""; 0]);
    hide(&app, &ben, &[own]).await;
    assert_eq!(refusal(&[own]).await, (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([own])));
}

#[tokio::test]
async fn an_album_shows_nobody_what_who_added_it_hides_and_has_it_again_afterwards() {
    let (app, anna, ben) = house().await;
    let photos = [
        add(&app, &anna, "personal", 1, Some(MAY)).await,
        add(&app, &anna, "personal", 2, Some(MAY + DAY)).await,
        add(&app, &anna, "shared", 3, Some(MAY + 2 * DAY)).await,
    ];
    let shared = album(&app, &anna, &photos).await;
    share(&app, &anna, shared, &ben, "contributor").await;
    let (_, token) = link(&app, &anna, shared, &json!({})).await;
    let guest = format!("/api/public/links/{token}/assets");
    applied(&app, &anna, &json!({ "type": "setAlbumCover", "albumId": shared, "assetId": photos[1] })).await;
    let of_guest = async || {
        let page = app.send(request(Method::GET, &guest).empty()).await.json();
        ids_of(&page["assets"])
    };
    let in_album = async |session: &Session| ids(&album_assets(&app, session, shared, "").await.json());
    let before = app.latest(&ben).await;

    let hiding = hide(&app, &anna, &photos[1..]).await;

    assert_eq!(in_album(&anna).await, [json!(photos[0])]);
    assert_eq!(in_album(&ben).await, [json!(photos[0]), json!(photos[2])], "and what he sees in the shared library");
    assert_eq!(of_guest().await, [photos[0]]);
    assert!(app.latest(&ben).await > before);
    for (session, count) in [(&anna, 1), (&ben, 2)] {
        let listed = &listed_albums(&app, session).await[0];
        assert_eq!(listed["assetCount"], json!(count));
        assert_ne!(listed["coverAssetId"], json!(photos[1]), "{listed}");
    }
    let taken_out = json!({ "type": "removeFromAlbum", "albumId": shared, "assetIds": photos });
    applied(&app, &anna, &taken_out).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 2, "she takes out what she sees");

    assert_eq!(undo(&app, &anna, hiding).await.status, StatusCode::OK);
    assert_eq!(in_album(&ben).await, [json!(photos[1]), json!(photos[2])]);
    assert_eq!(listed_albums(&app, &ben).await[0]["coverAssetId"], json!(photos[1]));
}

#[tokio::test]
async fn what_somebody_hides_stays_in_the_albums_of_others_for_others() {
    let (app, anna, ben) = house().await;
    let photo = add(&app, &anna, "shared", 1, Some(MAY)).await;
    let own = add(&app, &anna, "personal", 2, Some(MAY + DAY)).await;
    let by_hand = album(&app, &anna, &[photo, own]).await;
    share(&app, &anna, by_hand, &ben, "viewer").await;
    let smart = Uuid::now_v7();
    let rule = json!({ "version": 1, "scope": "all", "kind": "image" });
    applied(&app, &anna, &json!({ "type": "createSmartAlbum", "albumId": smart, "name": "All", "rule": rule })).await;
    let member = format!("/api/albums/{smart}/members/{}", ben.id);
    let body = json!({ "role": "viewer", "acceptsFuturePhotos": true });
    assert_eq!(app.send(request(Method::PUT, &member).session(&anna).json(&body)).await.status, StatusCode::OK);
    // Only the number it is told as of goes on.
    let annas = async || {
        let mut albums = listed_albums(&app, &anna).await;
        albums.as_array_mut().expect("albums").iter_mut().for_each(|album| album["asOf"] = Value::Null);
        albums
    };
    let before = annas().await;

    hide(&app, &ben, &[photo]).await;

    for album in [by_hand, smart] {
        assert_eq!(ids(&album_assets(&app, &ben, album, "").await.json()), [json!(own)]);
        assert_eq!(ids(&album_assets(&app, &anna, album, "").await.json()), [json!(photo), json!(own)]);
        let picture = format!("/api/albums/{album}/assets/{photo}/thumbnail");
        assert_eq!(answer(&app, &ben, &picture).await.status, StatusCode::NOT_FOUND);
    }
    let counts = |albums: &Value| -> Vec<Value> {
        albums.as_array().expect("albums").iter().map(|album| album["assetCount"].clone()).collect()
    };
    assert_eq!(counts(&listed_albums(&app, &ben).await), [json!(1), json!(1)]);
    assert_eq!(annas().await, before);
}

#[tokio::test]
async fn a_person_is_shown_by_a_photo_the_user_sees_and_counts_no_other() {
    let (app, anna, ben) = house().await;
    let (hidden, seen) =
        (add(&app, &anna, "shared", 1, Some(MAY)).await, add(&app, &anna, "shared", 2, Some(MAY)).await);
    let only_there = add(&app, &anna, "shared", 3, Some(MAY)).await;
    let eva = person(&app, Some("Eva"), &[hidden, seen]).await;
    let nobody = person(&app, None, &[only_there]).await;
    let face = async |asset: Uuid| -> String {
        app.store()
            .read(move |conn| {
                Ok::<_, Error>(conn.query_row(
                    "SELECT id FROM faces WHERE asset_id = ?1",
                    [asset.to_string()],
                    |row| row.get(0),
                )?)
            })
            .await
            .expect("a face")
    };
    let (hidden_face, seen_face) = (face(hidden).await, face(seen).await);
    applied(&app, &anna, &json!({ "type": "setPersonCover", "personId": eva, "faceId": hidden_face })).await;
    app.sql(
        "INSERT INTO people_alike (person_id, other_id, similarity) VALUES (?1, ?2, 0.5)",
        [eva.to_string(), nobody.to_string()],
    )
    .await;
    let annas = get(&app, &anna, "/api/people?scope=all").await;
    let alike = async |session: &Session| {
        get(&app, session, "/api/people/suggestions?scope=all").await["alike"].as_array().expect("pairs").len()
    };
    assert_eq!(alike(&ben).await, 1);

    hide(&app, &ben, &[hidden, only_there]).await;

    let bens = get(&app, &ben, "/api/people?scope=all").await;
    let listed = bens["people"].as_array().expect("people");
    assert_eq!(listed.len(), 1, "nobody but Eva: {bens}");
    assert_eq!((&listed[0]["coverFaceId"], &listed[0]["photoCount"]), (&json!(seen_face), &json!(1)));
    assert_eq!(get(&app, &ben, &format!("/api/people/{eva}")).await["coverFaceId"], json!(seen_face));
    assert_eq!(alike(&ben).await, 0);
    let refused = json!({ "type": "setPersonCover", "personId": eva, "faceId": hidden_face });
    assert_eq!(command(&app, &ben, &refused).await.error(), "face_not_found");
    let faces = json!({ "by": "photos", "personId": eva, "assetIds": [hidden] });
    let refused = json!({ "type": "rejectFaces", "personId": eva, "faces": faces });
    assert_eq!(command(&app, &ben, &refused).await.error(), "faces_not_found");
    assert_eq!(get(&app, &anna, "/api/people?scope=all").await, annas);
}

#[tokio::test]
async fn a_notice_does_not_count_what_its_reader_hides_not_even_once_it_is_deleted() {
    let (app, anna, ben) = house().await;
    let photos = [
        add(&app, &anna, "shared", 1, Some(MAY)).await,
        add(&app, &anna, "shared", 2, Some(MAY)).await,
        add(&app, &anna, "shared", 3, Some(MAY)).await,
    ];
    hide(&app, &anna, &photos[..1]).await;
    let before = notices(&app, &anna).await;
    applied(&app, &ben, &json!({ "type": "trash", "assetIds": [photos[0]] })).await;
    assert_eq!(notices(&app, &anna).await, before);
    applied(&app, &ben, &json!({ "type": "trash", "assetIds": [photos[1], photos[2]] })).await;
    let count = async || {
        let page = notices(&app, &anna).await;
        let notice = &page["notices"][0];
        (page["unseen"].clone(), notice["count"].clone(), notice["deleted"].clone())
    };
    assert_eq!(count().await, (json!(1), json!(2), json!(0)));

    // In the trash already, so only a mark that follows gets there.
    let mark = "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, 'c', 0, 1)";
    app.sql(mark, [anna.id.clone(), photos[1].to_string()]).await;
    assert_eq!(count().await, (json!(1), json!(1), json!(0)));
    let purge = async |asset: Uuid| {
        app.store().write(move |tx| Ok::<_, Error>(db::trash::purge(tx, asset, 0)?)).await.expect("purged");
    };
    purge(photos[1]).await;
    assert_eq!(count().await, (json!(1), json!(1), json!(0)), "nor does it turn up as deleted");
    app.sql(mark, [anna.id.clone(), photos[2].to_string()]).await;
    assert_eq!(notices(&app, &anna).await, before, "a notice about nothing else is not there");
}

#[tokio::test]
async fn duplicates_are_suggested_only_while_the_user_sees_them() {
    let (app, anna, ben) = house().await;
    let pair = [add(&app, &anna, "shared", 1, Some(MAY)).await, add(&app, &anna, "shared", 2, Some(MAY)).await];
    let suggested = group(&app, "similar", &pair).await;
    let groups = async |session: &Session| duplicates(&app, session).await["groups"].as_array().expect("groups").len();
    assert_eq!((groups(&anna).await, groups(&ben).await), (1, 1));

    hide(&app, &ben, &pair[..1]).await;

    assert_eq!((groups(&anna).await, groups(&ben).await), (1, 0));
    let dismissed = request(Method::POST, &format!("/api/duplicates/{suggested}/dismiss")).session(&ben).empty();
    assert_eq!(app.send(dismissed).await.status, StatusCode::NOT_FOUND);
    assert_eq!(groups(&anna).await, 1);
}

#[tokio::test]
async fn a_raw_that_joins_a_hidden_photo_leaves_it_hidden() {
    let (app, _, ben) = house().await;
    let photo = add(&app, &ben, "personal", 1, Some(MAY)).await;
    hide(&app, &ben, &[photo]).await;

    add_resource(&app, photo, Uuid::now_v7(), &format!("{:064x}", 2), "alternate_photo", true).await;
    arrives(&app, photo).await;

    assert_eq!(hidden_from(&app, photo).await, [ben.id.as_str()]);
    assert_eq!(answer(&app, &ben, &format!("/api/assets/{photo}")).await.status, StatusCode::NOT_FOUND);
}
