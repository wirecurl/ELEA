//! Albums shared with users of the server: who belongs to them, what each may do, and whose photos show when.

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_links::tests::album;
use crate::api::albums::tests::{album_assets, albums, ids};
use crate::api::assets::tests::{asset, move_to};
use crate::api::commands::tests::{command, command_with};
use crate::api::duplicates::tests::group;
use crate::api::libraries::tests::{leave, shared_with};
use crate::api::notices::tests::{mark_seen, notices};
use crate::testing::{Session, TestApp, TestResponse, request};

async fn put(app: &TestApp, owner: &Session, album: Uuid, user: &str, role: &str) -> TestResponse {
    let uri = format!("/api/albums/{album}/members/{user}");
    app.send(request(Method::PUT, &uri).session(owner).json(&json!({ "role": role }))).await
}

/// `owner` shares the album with `member` as `role`.
pub(crate) async fn share(app: &TestApp, owner: &Session, album: Uuid, member: &Session, role: &str) {
    let response = put(app, owner, album, &member.id, role).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

async fn remove(app: &TestApp, by: &Session, album: Uuid, user: &str) -> TestResponse {
    app.send(request(Method::DELETE, &format!("/api/albums/{album}/members/{user}")).session(by).empty()).await
}

async fn sharing(app: &TestApp, user: &Session, album: Uuid) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/albums/{album}/sharing")).session(user).empty()).await
}

async fn allow_downloads(app: &TestApp, owner: &Session, album: Uuid, allowed: bool) -> TestResponse {
    let uri = format!("/api/albums/{album}/sharing");
    app.send(request(Method::PUT, &uri).session(owner).json(&json!({ "allowDownloads": allowed }))).await
}

async fn change(app: &TestApp, user: &Session, kind: &str, album: Uuid, assets: &[Uuid]) -> TestResponse {
    command(app, user, &json!({ "type": kind, "albumId": album, "assetIds": assets })).await
}

async fn add(app: &TestApp, user: &Session, album: Uuid, assets: &[Uuid]) {
    let response = change(app, user, "addToAlbum", album, assets).await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
}

/// What the album shows the user, by id, so by when each was made.
async fn shown(app: &TestApp, user: &Session, album: Uuid) -> Vec<Value> {
    let page = album_assets(app, user, album, "").await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.body);
    ids(&page.json())
}

fn error(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn forbidden() -> (StatusCode, String) {
    (StatusCode::FORBIDDEN, "album_forbidden".to_owned())
}

fn album_not_found() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "album_not_found".to_owned())
}

async fn disable(app: &TestApp, user: &Session, disabled: bool) {
    let sql = if disabled {
        "UPDATE users SET disabled_at = 1 WHERE id = ?1"
    } else {
        "UPDATE users SET disabled_at = NULL WHERE id = ?1"
    };
    app.sql(sql, [user.id.clone()]).await;
    app.sql("UPDATE sequence SET value = value + 1", []).await;
}

#[tokio::test]
async fn an_owner_shares_an_album_and_its_members_find_it_with_who_they_are_in_it() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let photo = asset(&app, &anna).await;
    let trip = album(&app, &anna, &[photo]).await;

    share(&app, &anna, trip, &cleo, "contributor").await;
    share(&app, &anna, trip, &ben, "viewer").await;
    let again = put(&app, &anna, trip, &ben.id, "viewer").await;

    assert_eq!(again.status, StatusCode::OK, "sharing again changes nothing");
    let owned = &albums(&app, &anna).await[0];
    assert_eq!(
        (&owned["role"], &owned["memberCount"], &owned["coverInLibrary"]),
        (&json!("owner"), &json!(2), &json!(true))
    );
    let shared = &albums(&app, &ben).await[0];
    assert_eq!(
        (&shared["id"], &shared["name"], &shared["role"], &shared["owner"], &shared["coverInLibrary"]),
        (&json!(trip), &json!("Summer"), &json!("viewer"), &json!({ "id": anna.id, "name": "anna" }), &json!(false))
    );
    let seen = sharing(&app, &cleo, trip).await.json();
    assert_eq!(seen["owner"]["name"], "anna");
    assert_eq!(seen["allowDownloads"], false);
    let members: Vec<_> =
        seen["members"].as_array().expect("members").iter().map(|m| (&m["user"]["name"], &m["role"])).collect();
    assert_eq!(members, [(&json!("ben"), &json!("viewer")), (&json!("cleo"), &json!("contributor"))]);

    share(&app, &anna, trip, &ben, "contributor").await;
    assert_eq!(albums(&app, &ben).await[0]["role"], "contributor");
    let deleted = command(&app, &anna, &json!({ "type": "deleteAlbum", "albumId": trip })).await;
    assert_eq!(deleted.status, StatusCode::OK);
    assert_eq!(albums(&app, &ben).await, json!([]));
    assert_eq!(notices(&app, &ben).await["albums"], json!([]));
}

#[tokio::test]
async fn sharing_is_refused_for_the_owner_unknown_and_disabled_users_and_to_everybody_but_the_owner() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let trip = album(&app, &anna, &[]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    disable(&app, &cleo, true).await;

    let user_not_found = (StatusCode::NOT_FOUND, "user_not_found".to_owned());
    assert_eq!(error(&put(&app, &anna, trip, &cleo.id, "viewer").await), user_not_found);
    assert_eq!(error(&put(&app, &anna, trip, &Uuid::now_v7().to_string(), "viewer").await), user_not_found);
    let invalid = (StatusCode::BAD_REQUEST, "invalid_request".to_owned());
    assert_eq!(error(&put(&app, &anna, trip, &anna.id, "viewer").await), invalid);
    assert_eq!(error(&put(&app, &anna, trip, &ben.id, "owner").await), invalid);
    disable(&app, &cleo, false).await;

    // A member manages nothing; somebody else does not learn that the album exists.
    for (user, expected) in [(&ben, forbidden()), (&cleo, album_not_found())] {
        assert_eq!(error(&put(&app, user, trip, &cleo.id, "viewer").await), expected);
        assert_eq!(error(&allow_downloads(&app, user, trip, true).await), expected);
        assert_eq!(error(&remove(&app, user, trip, &anna.id).await), expected);
        for body in [
            json!({ "type": "renameAlbum", "albumId": trip, "name": "Mine" }),
            json!({ "type": "deleteAlbum", "albumId": trip }),
        ] {
            assert_eq!(error(&command(&app, user, &body).await), expected, "{body}");
        }
        let links = request(Method::POST, &format!("/api/albums/{trip}/links")).session(user).json(&json!({}));
        assert_eq!(error(&app.send(links).await), expected);
    }
    assert_eq!(error(&sharing(&app, &cleo, trip).await), album_not_found());
    assert_eq!(error(&remove(&app, &cleo, trip, &cleo.id).await), album_not_found());
    let no_member = (StatusCode::NOT_FOUND, "album_member_not_found".to_owned());
    assert_eq!(error(&remove(&app, &anna, trip, &cleo.id).await), no_member);
    assert_eq!(error(&remove(&app, &anna, trip, &anna.id).await), no_member, "the owner does not leave");
    let foreign = request(Method::PUT, &format!("/api/albums/{trip}/members/{}", cleo.id))
        .header(header::COOKIE, &anna.cookie)
        .header(header::ORIGIN, "https://evil.example")
        .json(&json!({ "role": "viewer" }));
    assert_eq!(app.send(foreign).await.error(), "origin_not_allowed");
    assert_eq!(app.query_i64("SELECT count(*) FROM album_members", []).await, 1);
}

#[tokio::test]
async fn members_look_or_add_photos_of_theirs_and_take_out_only_those() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let (annas, bens, cleos) = (asset(&app, &anna).await, asset(&app, &ben).await, asset(&app, &cleo).await);
    let trip = album(&app, &anna, &[annas]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "viewer").await;

    assert_eq!(error(&change(&app, &cleo, "addToAlbum", trip, &[cleos]).await), forbidden());
    add(&app, &ben, trip, &[bens]).await;

    let everything = [json!(annas), json!(bens)];
    for user in [&anna, &ben, &cleo] {
        assert_eq!(shown(&app, user, trip).await, everything);
    }
    let items = album_assets(&app, &anna, trip, "").await.json();
    let facts =
        |item: &Value| (item["asset"]["source"].clone(), item["addedBy"]["name"].clone(), item["canRemove"].clone());
    assert_eq!(facts(&items["items"][0]), (json!("library"), json!("anna"), json!(true)));
    assert_eq!(facts(&items["items"][1]), (json!("album"), json!("ben"), json!(true)));
    let items = album_assets(&app, &ben, trip, "").await.json();
    assert_eq!(facts(&items["items"][0]), (json!("album"), json!("anna"), json!(false)));
    assert_eq!(facts(&items["items"][1]), (json!("library"), json!("ben"), json!(true)));
    let counts: Vec<Value> = sharing(&app, &cleo, trip).await.json()["members"]
        .as_array()
        .expect("members")
        .iter()
        .map(|member| member["assetCount"].clone())
        .collect();
    assert_eq!(counts, [1, 0]);

    // What a member sees through the album alone is not theirs to pass on.
    let own = album(&app, &ben, &[]).await;
    let passed_on = change(&app, &ben, "addToAlbum", own, &[annas]).await;
    assert_eq!(error(&passed_on), (StatusCode::NOT_FOUND, "assets_not_found".to_owned()));

    let other = change(&app, &ben, "removeFromAlbum", trip, &[annas, bens]).await;
    assert_eq!(error(&other), (StatusCode::FORBIDDEN, "album_entry_forbidden".to_owned()));
    assert_eq!(other.json()["assetIds"], json!([annas]));
    assert_eq!(shown(&app, &anna, trip).await, everything, "nothing changed");
    let unknown = change(&app, &ben, "removeFromAlbum", trip, &[Uuid::now_v7()]).await;
    assert_eq!(unknown.status, StatusCode::OK);
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [annas] })).await;
    let hidden = change(&app, &ben, "removeFromAlbum", trip, &[annas]).await;
    assert_eq!(hidden.status, StatusCode::OK, "as for an asset the album never held");
    command(&app, &anna, &json!({ "type": "restore", "assetIds": [annas] })).await;

    // Ben only looks now, and still takes his own photo back.
    share(&app, &anna, trip, &ben, "viewer").await;
    assert_eq!(shown(&app, &cleo, trip).await, everything);
    assert_eq!(change(&app, &ben, "removeFromAlbum", trip, &[bens]).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &cleo, trip).await, [json!(annas)]);
}

#[tokio::test]
async fn what_a_member_added_goes_with_them_and_the_owner_takes_out_anybodys() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let mut photos = Vec::new();
    for user in [&anna, &ben, &ben, &cleo] {
        photos.push(asset(&app, user).await);
    }
    let trip = album(&app, &anna, &photos[..1]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "contributor").await;
    add(&app, &ben, trip, &photos[1..3]).await;
    add(&app, &cleo, trip, &photos[3..]).await;

    let removal = Uuid::now_v7();
    let body = json!({ "type": "removeFromAlbum", "albumId": trip, "assetIds": [photos[1]] });
    assert_eq!(command_with(&app, &anna, removal, &body).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &cleo, trip).await, [json!(photos[0]), json!(photos[2]), json!(photos[3])]);

    assert_eq!(remove(&app, &ben, trip, &ben.id).await.status, StatusCode::NO_CONTENT, "Ben leaves");
    assert_eq!(shown(&app, &anna, trip).await, [json!(photos[0]), json!(photos[3])]);
    let undo = json!({ "type": "undoAlbumChange", "commandId": removal });
    assert_eq!(command(&app, &anna, &undo).await.error(), "album_change_not_found", "Ben's photos stay away");
    assert_eq!(remove(&app, &anna, trip, &cleo.id).await.status, StatusCode::NO_CONTENT, "Cleo is taken out");
    assert_eq!(shown(&app, &anna, trip).await, [json!(photos[0])]);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 4, "the photos themselves stay");

    share(&app, &anna, trip, &ben, "contributor").await;
    assert_eq!(shown(&app, &ben, trip).await, [json!(photos[0])], "back in the album without them");
}

#[tokio::test]
async fn a_photo_shows_while_whoever_added_it_sees_it_in_a_library() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let photo = asset(&app, &ben).await;
    move_to(&app, &ben, &[photo], "shared").await;
    // Anna shares a photo Ben contributed to the shared library with Cleo, who is not in it.
    let trip = album(&app, &anna, &[photo]).await;
    share(&app, &anna, trip, &cleo, "viewer").await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(photo)]);

    move_to(&app, &ben, &[photo], "personal").await;
    assert_eq!(shown(&app, &cleo, trip).await, Vec::<Value>::new(), "Anna no longer sees it");
    assert_eq!(albums(&app, &cleo).await[0]["assetCount"], 0);
    move_to(&app, &ben, &[photo], "shared").await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(photo)]);

    command(&app, &ben, &json!({ "type": "trash", "assetIds": [photo] })).await;
    assert_eq!(shown(&app, &cleo, trip).await, Vec::<Value>::new());
    command(&app, &ben, &json!({ "type": "restore", "assetIds": [photo] })).await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(photo)]);
    command(&app, &ben, &json!({ "type": "setArchived", "assetIds": [photo], "archived": true })).await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(photo)], "the archive hides nothing from albums");

    // Ben adds what is hidden from the others as Anna's entry, and vouches for it himself then.
    share(&app, &anna, trip, &ben, "contributor").await;
    move_to(&app, &ben, &[photo], "personal").await;
    assert_eq!(shown(&app, &ben, trip).await, [json!(photo)], "Ben sees his own photo in it");
    assert_eq!(shown(&app, &anna, trip).await, Vec::<Value>::new());
    add(&app, &ben, trip, &[photo]).await;
    for user in [&anna, &ben, &cleo] {
        assert_eq!(shown(&app, user, trip).await, [json!(photo)]);
    }
    let added_by = album_assets(&app, &anna, trip, "").await.json()["items"][0]["addedBy"]["name"].clone();
    assert_eq!(added_by, "ben");
}

#[tokio::test]
async fn disabled_users_share_nothing_until_they_are_back() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let (annas, bens) = (asset(&app, &anna).await, asset(&app, &ben).await);
    let trip = album(&app, &anna, &[annas]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "viewer").await;
    add(&app, &ben, trip, &[bens]).await;

    disable(&app, &ben, true).await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(annas)]);
    disable(&app, &ben, false).await;
    assert_eq!(shown(&app, &cleo, trip).await, [json!(annas), json!(bens)]);

    disable(&app, &anna, true).await;
    assert_eq!(albums(&app, &cleo).await, json!([]));
    assert_eq!(notices(&app, &cleo).await["albums"], json!([]));
    assert_eq!(error(&album_assets(&app, &cleo, trip, "").await), album_not_found());
    let uri = format!("/api/albums/{trip}/assets/{bens}/original");
    let media = app.send(request(Method::GET, &uri).session(&cleo).empty()).await;
    assert_eq!(error(&media), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    assert_eq!(error(&change(&app, &ben, "addToAlbum", trip, &[bens]).await), album_not_found());
    disable(&app, &anna, false).await;
    assert_eq!(albums(&app, &cleo).await[0]["assetCount"], 2);
}

#[tokio::test]
async fn originals_come_only_when_the_owner_and_the_one_who_added_them_allow_it() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let (annas, before, after) = (asset(&app, &anna).await, asset(&app, &ben).await, asset(&app, &ben).await);
    let path = app.state().storage().original_path("a".repeat(64).parse().expect("a hash"));
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(&path, b"abc").expect("an original");
    let trip = album(&app, &anna, &[annas]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "viewer").await;
    add(&app, &ben, trip, &[before]).await;
    let original = async |asset: Uuid| {
        let uri = format!("/api/albums/{trip}/assets/{asset}/original");
        app.send(request(Method::GET, &uri).session(&cleo).empty()).await
    };
    let refused = (StatusCode::FORBIDDEN, "downloads_not_allowed".to_owned());

    assert_eq!(error(&original(annas).await), refused);
    assert_eq!(allow_downloads(&app, &anna, trip, true).await.json()["allowDownloads"], true);
    add(&app, &ben, trip, &[after]).await;

    assert_eq!(original(annas).await.body, "abc");
    assert_eq!(original(after).await.body, "abc");
    assert_eq!(error(&original(before).await), refused, "Ben added it when no originals were given away");
    let items = album_assets(&app, &cleo, trip, "").await.json();
    let allowed: Vec<_> =
        items["items"].as_array().expect("items").iter().map(|item| item["asset"]["canDownload"].clone()).collect();
    assert_eq!(allowed, [true, false, true]);
    assert_eq!(allow_downloads(&app, &anna, trip, false).await.status, StatusCode::OK);
    assert_eq!(error(&original(after).await), refused);
}

#[tokio::test]
async fn an_album_change_is_undone_once_and_leaves_what_changed_since() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let (first, second, bens) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &ben).await);
    let trip = album(&app, &anna, &[first]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    add(&app, &ben, trip, &[bens]).await;
    let run = async |user: &Session, kind: &str, assets: &[Uuid]| {
        let id = Uuid::now_v7();
        let body = json!({ "type": kind, "albumId": trip, "assetIds": assets });
        assert_eq!(command_with(&app, user, id, &body).await.status, StatusCode::OK);
        id
    };
    let undo = async |user: &Session, id: Uuid| {
        command(&app, user, &json!({ "type": "undoAlbumChange", "commandId": id })).await
    };
    let gone = (StatusCode::NOT_FOUND, "album_change_not_found".to_owned());

    let removed = run(&anna, "removeFromAlbum", &[first, bens]).await;
    assert_eq!(shown(&app, &anna, trip).await, Vec::<Value>::new());
    assert_eq!(error(&undo(&ben, removed).await), gone, "another user's");
    assert_eq!(undo(&anna, removed).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &anna, trip).await, [json!(first), json!(bens)]);
    let items = album_assets(&app, &anna, trip, "").await.json();
    assert_eq!(items["items"][1]["addedBy"]["name"], "ben", "still Ben's");
    assert_eq!(error(&undo(&anna, removed).await), gone, "once");

    let added = run(&anna, "addToAlbum", &[first, second]).await;
    assert_eq!(undo(&anna, added).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &anna, trip).await, [json!(first), json!(bens)], "what was in it before stays");

    let removed = run(&ben, "removeFromAlbum", &[bens]).await;
    run(&ben, "addToAlbum", &[bens]).await;
    assert_eq!(undo(&ben, removed).await.status, StatusCode::OK);
    assert_eq!(shown(&app, &ben, trip).await, [json!(first), json!(bens)], "added again since");

    let removed = run(&ben, "removeFromAlbum", &[bens]).await;
    share(&app, &anna, trip, &ben, "viewer").await;
    assert_eq!(error(&undo(&ben, removed).await), forbidden(), "Ben only looks now");
    remove(&app, &anna, trip, &ben.id).await;
    let nothing = undo(&ben, removed).await;
    assert_eq!(error(&nothing), gone);
    assert_eq!(app.query_i64("SELECT count(*) FROM replaced_album_entries WHERE added_by IS NOT NULL", []).await, 0);
}

#[tokio::test]
async fn a_command_sent_again_is_applied_once_and_fails_alike_after_the_membership_ended() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let bens = asset(&app, &ben).await;
    let trip = album(&app, &anna, &[]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    let id = Uuid::now_v7();
    let body = json!({ "type": "addToAlbum", "albumId": trip, "assetIds": [bens] });

    let first = command_with(&app, &ben, id, &body).await;
    change(&app, &anna, "removeFromAlbum", trip, &[bens]).await;
    let retry = command_with(&app, &ben, id, &body).await;

    assert_eq!((retry.status, &retry.body), (StatusCode::OK, &first.body));
    assert_eq!(shown(&app, &anna, trip).await, Vec::<Value>::new(), "the retry does not add it again");
    remove(&app, &anna, trip, &ben.id).await;
    assert_eq!(command_with(&app, &ben, id, &body).await.status, StatusCode::OK, "a retry gets its answer");
    assert_eq!(error(&change(&app, &ben, "addToAlbum", trip, &[bens]).await), album_not_found());
    assert_eq!(shown(&app, &anna, trip).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_member_is_told_once_until_they_saw_it() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let trip = album(&app, &anna, &[]).await;
    share(&app, &anna, trip, &ben, "viewer").await;
    share(&app, &anna, trip, &ben, "contributor").await;
    command(&app, &anna, &json!({ "type": "renameAlbum", "albumId": trip, "name": "Lake" })).await;

    let page = notices(&app, &ben).await;
    let notice = &page["albums"][0];
    assert_eq!(page["albums"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        (&notice["albumId"], &notice["name"], &notice["owner"]["name"], &notice["role"], &notice["seenAt"]),
        (&json!(trip), &json!("Lake"), &json!("anna"), &json!("contributor"), &Value::Null)
    );
    assert_eq!(page["unseen"], 0, "that counts the others");
    assert_eq!(notices(&app, &anna).await["albums"], json!([]));
    let id = notice["id"].as_str().expect("an id");
    assert_eq!(error(&mark_seen(&app, &anna, &[id]).await), (StatusCode::NOT_FOUND, "notice_not_found".to_owned()));
    let before = app.latest(&ben).await;
    assert_eq!(mark_seen(&app, &ben, &[id]).await.status, StatusCode::NO_CONTENT);
    assert!(app.latest(&ben).await > before, "the user's other clients hear of it");
    assert_ne!(notices(&app, &ben).await["albums"][0]["seenAt"], Value::Null);

    let later = crate::db::now() + 400 * 24 * 60 * 60;
    app.store()
        .write(move |tx| Ok::<_, crate::error::Error>(crate::db::notices::prune(tx, later)?))
        .await
        .expect("prune");
    assert_eq!(notices(&app, &ben).await["albums"], json!([]));
    assert_eq!(albums(&app, &ben).await.as_array().map(Vec::len), Some(1), "the album stays");
}

#[tokio::test]
async fn event_streams_of_those_in_the_album_move_and_no_others() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let (inside, outside, bens) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &ben).await);
    let trip = album(&app, &anna, &[inside]).await;
    let moved = async |user: &Session, since: i64| app.latest(user).await > since;
    let mut last = app.latest(&ben).await;
    let cleos = app.latest(&cleo).await;

    share(&app, &anna, trip, &ben, "contributor").await;
    assert!(moved(&ben, last).await, "shared with Ben");
    last = app.latest(&ben).await;
    command(&app, &anna, &json!({ "type": "trash", "assetIds": [outside] })).await;
    assert!(!moved(&ben, last).await, "a photo outside the album");
    for body in [
        json!({ "type": "renameAlbum", "albumId": trip, "name": "Lake" }),
        json!({ "type": "trash", "assetIds": [inside] }),
        json!({ "type": "restore", "assetIds": [inside] }),
        json!({ "type": "removeFromAlbum", "albumId": trip, "assetIds": [inside] }),
    ] {
        command(&app, &anna, &body).await;
        assert!(moved(&ben, last).await, "{body}");
        last = app.latest(&ben).await;
    }
    let annas = app.latest(&anna).await;
    add(&app, &ben, trip, &[bens]).await;
    assert!(moved(&anna, annas).await, "Ben's private photo in Anna's album");
    last = app.latest(&ben).await;
    remove(&app, &anna, trip, &ben.id).await;
    assert!(moved(&ben, last).await, "taken out of the album");
    last = app.latest(&ben).await;
    command(&app, &anna, &json!({ "type": "renameAlbum", "albumId": trip, "name": "Sea" })).await;
    assert!(!moved(&ben, last).await, "no longer Ben's to know");
    assert_eq!(app.latest(&cleo).await, cleos, "never in the album");
}

#[tokio::test]
async fn the_apps_of_the_owner_and_the_members_sync_only_what_their_libraries_hold() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (annas, private, common) = (asset(&app, &anna).await, asset(&app, &ben).await, asset(&app, &ben).await);
    move_to(&app, &ben, &[common], "shared").await;
    let trip = album(&app, &anna, &[annas]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    add(&app, &ben, trip, &[private, common]).await;
    let sync = async |user: &Session, after: &str| {
        let response = app.send(request(Method::GET, &format!("/api/sync{after}")).session(user).empty()).await;
        assert_eq!(response.status, StatusCode::OK);
        response.json()
    };
    let entries = |page: &Value| -> Vec<Value> {
        page["albumAssets"].as_array().expect("entries").iter().map(|entry| entry["assetId"].clone()).collect()
    };

    let page = sync(&anna, "").await;
    let mut held = entries(&page);
    held.sort_by_key(Value::to_string);
    assert_eq!(held, [json!(annas), json!(common)], "without the photo Anna's app does not hold");
    assert!(!page.to_string().contains(&private.to_string()));
    let bens = sync(&ben, "").await;
    assert_eq!((&bens["albums"], entries(&bens)), (&json!([]), vec![]), "an app does not know the album as Ben's");

    let cursor = page["cursor"].as_str().expect("a cursor").to_owned();
    remove(&app, &ben, trip, &ben.id).await;
    let next = sync(&anna, &format!("?after={cursor}")).await;
    let gone: Vec<&Value> = next["tombstones"]
        .as_array()
        .expect("tombstones")
        .iter()
        .filter(|tombstone| tombstone["kind"] == "albumAsset")
        .map(|tombstone| &tombstone["assetId"])
        .collect();
    assert!(gone.contains(&&json!(common)), "{next}");
}

#[tokio::test]
async fn leaving_the_shared_library_takes_along_what_the_leaver_added() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (annas, bens) = (asset(&app, &anna).await, asset(&app, &ben).await);
    move_to(&app, &anna, &[annas], "shared").await;
    move_to(&app, &ben, &[bens], "shared").await;
    let owned = album(&app, &anna, &[]).await;
    share(&app, &anna, owned, &ben, "contributor").await;
    share(&app, &anna, owned, &cleo, "viewer").await;
    add(&app, &ben, owned, &[annas, bens]).await;
    // An album of the leaver's that somebody who stays added to.
    let left = album(&app, &ben, &[bens]).await;
    share(&app, &ben, left, &anna, "contributor").await;
    add(&app, &anna, left, &[annas]).await;

    assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);

    let kept = shown(&app, &cleo, owned).await;
    assert_eq!(kept.len(), 1, "the copy of what Ben contributed, not Anna's photo");
    assert!(kept[0] != json!(bens) && kept[0] != json!(annas));
    let of_ben = album_assets(&app, &ben, left, "").await.json();
    let mut sources: Vec<_> = of_ben["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| (item["addedBy"]["name"].to_string(), item["asset"]["source"].to_string()))
        .collect();
    sources.sort();
    assert_eq!(
        sources,
        [("\"anna\"".to_owned(), "\"album\"".to_owned()), ("\"ben\"".to_owned(), "\"library\"".to_owned())],
        "Anna still shares hers"
    );
}

#[tokio::test]
async fn merging_duplicates_keeps_shared_albums_whole() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    let (keep, other) = (asset(&app, &ben).await, asset(&app, &ben).await);
    let trip = album(&app, &anna, &[]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "viewer").await;
    add(&app, &ben, trip, &[other]).await;
    let group = group(&app, "similar", &[keep, other]).await;

    let merged = command(
        &app,
        &ben,
        &json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [keep, other], "keepAssetId": keep }),
    )
    .await;

    assert_eq!(merged.status, StatusCode::OK, "{:?}", merged.body);
    assert_eq!(shown(&app, &cleo, trip).await, [json!(keep)]);
    let added_by = album_assets(&app, &cleo, trip, "").await.json()["items"][0]["addedBy"]["name"].clone();
    assert_eq!(added_by, "ben");
}

async fn choose_cover(app: &TestApp, user: &Session, album: Uuid, asset: Uuid) -> TestResponse {
    command(app, user, &json!({ "type": "setAlbumCover", "albumId": album, "assetId": asset })).await
}

/// The asset the user sees for the album, and whether its owner chose it.
async fn cover(app: &TestApp, user: &Session, album: Uuid) -> (Value, Value) {
    let listed = albums(app, user).await;
    let listed = listed.as_array().expect("albums").iter().find(|listed| listed["id"] == json!(album)).expect("it");
    (listed["coverAssetId"].clone(), listed["coverChosen"].clone())
}

#[tokio::test]
async fn members_see_the_cover_the_owner_chose_only_while_the_album_shows_it_to_them() {
    let app = TestApp::new();
    let (anna, ben, cleo) =
        (app.sign_up("anna", false).await, app.sign_up("ben", false).await, app.sign_up("cleo", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (annas, bens) = (asset(&app, &anna).await, asset(&app, &ben).await);
    move_to(&app, &ben, &[bens], "shared").await;
    let trip = album(&app, &anna, &[bens]).await;
    add(&app, &anna, trip, &[annas]).await;
    share(&app, &anna, trip, &ben, "contributor").await;
    share(&app, &anna, trip, &cleo, "viewer").await;

    assert_eq!(error(&choose_cover(&app, &ben, trip, bens).await), forbidden(), "a member does not choose");
    let stranger = app.sign_up("dora", false).await;
    assert_eq!(error(&choose_cover(&app, &stranger, trip, bens).await), album_not_found());
    assert_eq!(choose_cover(&app, &anna, trip, bens).await.status, StatusCode::OK);
    for user in [&anna, &ben, &cleo] {
        assert_eq!(cover(&app, user, trip).await, (json!(bens), json!(true)));
    }

    // Anna, who added it, no longer sees the photo, so it is nobody's business but Ben's.
    move_to(&app, &ben, &[bens], "personal").await;
    assert_eq!(cover(&app, &ben, trip).await, (json!(bens), json!(true)));
    for user in [&anna, &cleo] {
        assert_eq!(cover(&app, user, trip).await, (json!(annas), json!(false)));
    }
}

#[tokio::test]
async fn a_cover_goes_on_as_the_copy_or_the_duplicate_that_takes_its_place() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    shared_with(&app, &anna, &[&ben]).await;
    let (cover_photo, last) = (asset(&app, &ben).await, asset(&app, &ben).await);
    move_to(&app, &ben, &[cover_photo], "shared").await;
    let trip = album(&app, &ben, &[cover_photo]).await;
    add(&app, &ben, trip, &[last]).await;
    assert_eq!(choose_cover(&app, &ben, trip, cover_photo).await.status, StatusCode::OK);

    assert_eq!(leave(&app, &ben, "mine").await.status, StatusCode::NO_CONTENT);
    let (copy, chosen) = cover(&app, &ben, trip).await;
    assert_eq!(chosen, json!(true));
    assert!(copy != json!(cover_photo) && copy != json!(last));

    let keep = asset(&app, &ben).await;
    let copy: Uuid = copy.as_str().and_then(|id| id.parse().ok()).expect("an id");
    let group = group(&app, "similar", &[keep, copy]).await;
    let merge = json!({ "type": "mergeDuplicates", "groupId": group, "assetIds": [keep, copy], "keepAssetId": keep });
    assert_eq!(command(&app, &ben, &merge).await.status, StatusCode::OK);
    assert_eq!(cover(&app, &ben, trip).await, (json!(keep), json!(true)));
}
