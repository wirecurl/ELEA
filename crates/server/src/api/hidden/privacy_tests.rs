//! What a user gets from every route about photos they hide, their own and those of the shared library: outside the area
//! nothing tells such a photo from one that never was, and nobody else can tell that it is hidden. The routes and
//! commands come from the OpenAPI document, so a new one fails here until somebody decided what it is to such a photo.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::album_members::privacy_tests::{
    House, LUT, PERSON, Route, Written, about, commands, document, face_of, named, route, secret, without, written,
};
use crate::api::duplicates::tests::group;
use crate::api::timeline::tests::stack;
use crate::api::{album_assets, command, ids, move_to, shared_with};
use crate::imports::tests::{ALL, brought, progress, scanned};
use crate::storage::Sha256;
use crate::testing::{TestApp, TestResponse, fixtures, request};

/// What a route that reads is to a photo its user hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// Names a photo or what is known by photos alone: it is not there.
    Gone,
    /// Lists or counts photos: as if there were none that are hidden.
    Without,
    /// Tells of something else the user has, which hiding a photo does not change.
    Unchanged,
    /// Of the area itself, whose own tests say what it tells and when.
    Area,
    /// Tells of no photo.
    Elsewhere,
}

fn reading(path: &str) -> Reading {
    match path {
        "/api/albums/{id}/assets/{assetId}/original"
        | "/api/albums/{id}/assets/{assetId}/preview"
        | "/api/albums/{id}/assets/{assetId}/thumbnail"
        | "/api/albums/{id}/assets/{assetId}/video"
        | "/api/assets/{id}"
        | "/api/assets/{id}/codes"
        | "/api/assets/{id}/edits"
        | "/api/assets/{id}/nearby"
        | "/api/assets/{id}/preview"
        | "/api/assets/{id}/resources/{resourceId}/original"
        | "/api/assets/{id}/resources/{resourceId}/preview"
        | "/api/assets/{id}/sensor-light"
        | "/api/assets/{id}/sensor-light/picture"
        | "/api/assets/{id}/subject/{map}"
        | "/api/assets/{id}/text"
        | "/api/assets/{id}/thumbnail"
        | "/api/assets/{id}/trimmed"
        | "/api/assets/{id}/trims"
        | "/api/assets/{id}/unedited"
        | "/api/assets/{id}/unedited/preview"
        | "/api/assets/{id}/video"
        | "/api/faces/{id}/thumbnail"
        | "/api/luts/{sha256}"
        | "/api/timeline/positions/{id}"
        | "/api/timeline/stacks/{id}" => Reading::Gone,
        "/api/albums"
        | "/api/albums/{id}/assets"
        | "/api/cameras"
        | "/api/collections"
        | "/api/collections/progress"
        | "/api/duplicates"
        | "/api/keywords"
        | "/api/libraries"
        | "/api/me/notices"
        | "/api/memories"
        | "/api/memories/{year}"
        | "/api/people"
        | "/api/people/suggestions"
        | "/api/people/{id}"
        | "/api/people/{id}/faces"
        | "/api/places"
        | "/api/search/progress"
        | "/api/sync"
        | "/api/timeline"
        | "/api/timeline/buckets"
        | "/api/trash"
        | "/api/trips" => Reading::Without,
        "/api/albums/{id}/criteria"
        | "/api/albums/{id}/links"
        | "/api/albums/{id}/sharing"
        | "/api/guest-files"
        | "/api/guest-files/{id}/preview"
        | "/api/guest-files/{id}/thumbnail"
        | "/api/guest-files/{id}/video"
        // An import tells which files it read and what came of them at the time.
        | "/api/imports"
        | "/api/imports/{id}"
        | "/api/imports/{id}/files"
        | "/api/imports/{id}/report"
        | "/api/me"
        // The files a user deleted for good, so that their phone does not bring them back.
        | "/api/me/deleted-files"
        | "/api/pins"
        | "/api/presets" => Reading::Unchanged,
        "/api/hidden/assets"
        | "/api/hidden/assets/{id}/original"
        | "/api/hidden/assets/{id}/preview"
        | "/api/hidden/assets/{id}/thumbnail"
        | "/api/hidden/assets/{id}/video"
        // Of an export with hidden photos nothing is told while the area is closed; the tests of exports say what is.
        | "/api/exports"
        | "/api/exports/{id}/parts/{number}" => Reading::Area,
        "/api/devices"
        // What was asked for is looked at again when it is fetched; see the tests of prepared downloads and of copies.
        | "/api/copies/{id}"
        | "/api/copies/{id}/archive"
        | "/api/copies/{id}/files/{assetId}"
        | "/api/downloads/{id}"
        // Tells that something changed, and only for whom it did.
        | "/api/events"
        | "/api/health"
        | "/api/imports/folders"
        | "/api/libraries/shared/invitations"
        | "/api/map/tiles/{z}/{x}/{y}"
        | "/api/me/contribution-rules"
        | "/api/me/navigation"
        | "/api/me/notice-settings"
        | "/api/me/passkeys"
        | "/api/me/sign-in-methods"
        | "/api/places/search"
        | "/api/server"
        | "/api/users" => Reading::Elsewhere,
        // Admins learn how much there is of the whole server, never of whom or whether it is hidden. What a link shows is
        // tested with the albums.
        _ if ["/api/admin/", "/api/auth/", "/api/invitations/", "/api/public/"]
            .iter()
            .any(|prefix| path.starts_with(prefix)) =>
        {
            Reading::Elsewhere
        }
        _ => panic!("decide what {path} tells of a photo its user hides"),
    }
}

/// Fails with the first answer that is another than before.
#[track_caller]
fn same(after: &[(String, String)], before: &[(String, String)], when: &str) {
    assert_eq!(after.len(), before.len());
    for ((what, after), (_, before)) in after.iter().zip(before) {
        assert_eq!(after, before, "{when}: {what}");
    }
}

/// The routes that read, each with what it is.
fn readings() -> Vec<(String, Reading)> {
    let document = document();
    let paths = document["paths"].as_object().expect("paths").iter();
    paths.filter(|(_, item)| item.get("get").is_some()).map(|(path, _)| (path.clone(), reading(path))).collect()
}

impl House {
    async fn anna(&self, method: Method, uri: &str, body: Option<&Value>) -> TestResponse {
        let request = request(method, uri).session(&self.anna);
        self.app.send(if let Some(body) = body { request.json(body) } else { request.empty() }).await
    }

    async fn applied(&self, change: &Value) {
        let done = command(&self.app, &self.anna, change).await;
        assert_eq!(done.status, StatusCode::OK, "{change}: {:?}", done.body);
    }

    async fn hide(&self, assets: &[Uuid]) {
        self.applied(&json!({ "type": "hide", "assetIds": assets })).await;
    }
}

/// A house in which Anna hides both photos she has.
async fn hiding() -> House {
    let mut house = House::empty().await;
    house.fill().await;
    house.hide(&[house.inside, house.outside]).await;
    house
}

#[tokio::test]
async fn a_hidden_photo_is_no_other_than_one_that_does_not_exist() {
    let house = hiding().await;
    let mut asked = 0;

    for (path, _) in readings().into_iter().filter(|(_, reading)| *reading == Reading::Gone) {
        let (real, guessed) = match route(&house, &path) {
            Route::ById { real, guessed } => (real, guessed),
            Route::Album => {
                let codecs = if path.ends_with("/video") { "?codecs=h264" } else { "" };
                let path = path.replace("{id}", &house.album.to_string()) + codecs;
                let of = |asset: Uuid| path.replace("{assetId}", &asset.to_string());
                (vec![of(house.inside), of(house.outside)], of(Uuid::now_v7()))
            }
            _ => panic!("{path} names no photo"),
        };
        let unknown = house.anna(Method::GET, &guessed, None).await;
        assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{guessed}: {:?}", unknown.body);
        for uri in real {
            let hidden = house.anna(Method::GET, &uri, None).await;
            assert_eq!((hidden.status, &hidden.body), (unknown.status, &unknown.body), "{uri}");
            asked += 1;
        }
    }

    assert!(asked > 30, "{asked}");
}

#[tokio::test]
async fn what_is_hidden_changes_no_list_and_no_count_for_who_hides_it_and_none_for_others() {
    let house = House::empty().await;
    let (app, anna) = (&house.app, &house.anna);
    shared_with(app, anna, &[&house.ben]).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    app.sql(
        "INSERT INTO people (id, library_id, name, created_at, seq) \
         SELECT ?1, id, 'Secret Name', 0, 1 FROM libraries WHERE owner_id = ?2",
        [PERSON.to_owned(), anna.id.clone()],
    )
    .await;
    app.sql("INSERT INTO luts (sha256, content) VALUES (?1, x'00')", [LUT]).await;
    // One photo in each library that has all the others will have, so a count or a cover that takes them in changes.
    let seen = [secret(app, anna, dir.path(), "red").await, secret(app, anna, dir.path(), "blue").await];
    assert_eq!(move_to(app, anna, &seen[1..], "shared").await.status, StatusCode::NO_CONTENT);
    app.sql("UPDATE assets SET camera_photo = 1", []).await;
    let told = async |reading: Reading| {
        let told = house.told(anna).await.into_iter();
        let of = readings().into_iter().filter(|(_, is)| *is == reading).map(|(path, _)| path).collect::<Vec<_>>();
        told.filter(|(what, _)| {
            let path = what.strip_prefix("GET ").and_then(|uri| uri.split(['?', ' ']).next()).unwrap_or_default();
            // The search and the preview of a smart album are asked with POST.
            let is_listed =
                of.iter().any(|route| route == path || route == "/api/memories/{year}" && path == "/api/memories/2001");
            is_listed || reading == Reading::Without && what.starts_with("POST ")
        })
        .collect::<Vec<_>>()
    };
    let before = told(Reading::Without).await;
    assert!(before.len() > 30, "{}", before.len());

    let mut hidden = Vec::new();
    for colour in ["yellow", "purple", "cyan"] {
        hidden.push(secret(app, anna, dir.path(), colour).await);
    }
    assert_eq!(move_to(app, anna, &hidden[2..], "shared").await.status, StatusCode::NO_CONTENT);
    app.sql("UPDATE assets SET camera_photo = 1", []).await;
    stack(app, &hidden[..2], hidden[0]).await;
    group(app, "similar", &[seen[0], hidden[0]]).await;
    let (with, unchanged) = (told(Reading::Without).await, told(Reading::Unchanged).await);
    let (bens, latest) = (house.told(&house.ben).await, app.latest(anna).await);
    let differ = with.iter().zip(&before).filter(|(after, before)| after != before).count();
    assert!(differ > 25, "{differ}: seen they are told of nearly everywhere");

    house.hide(&hidden).await;

    same(&told(Reading::Without).await, &before, "as before there were any");
    same(&told(Reading::Unchanged).await, &unchanged, "what does not depend on them");
    same(&house.told(&house.ben).await, &bens, "Ben goes on seeing the one in the shared library");
    assert!(app.latest(anna).await > latest, "Anna's own devices hear of it");

    let selected = json!({ "assetIds": &hidden[..1] });
    let act = async |what: &str| house.anna(Method::POST, &format!("/api/hidden/assets/{what}"), Some(&selected)).await;
    assert_eq!(act("trash").await.status, StatusCode::NO_CONTENT);
    same(&told(Reading::Without).await, &before, "nor does the trash tell of it");
    assert_eq!(act("restore").await.status, StatusCode::NO_CONTENT);
    let all = json!({ "assetIds": hidden });
    assert_eq!(house.anna(Method::POST, "/api/hidden/assets/unhide", Some(&all)).await.status, StatusCode::NO_CONTENT);
    // The devices get them in the order of the changes, which the tests of the sync look at.
    let but_the_sync = |told: Vec<(String, String)>| -> Vec<_> {
        told.into_iter().filter(|(what, _)| !what.contains("/api/sync")).collect()
    };
    same(&but_the_sync(told(Reading::Without).await), &but_the_sync(with), "all is as it was");
}

#[tokio::test]
async fn an_album_shows_its_owner_nothing_of_what_they_hide() {
    let house = hiding().await;

    let page = album_assets(&house.app, &house.anna, house.album, "").await.json();
    assert_eq!(ids(&page), Vec::<Value>::new());
    let listed = house.anna(Method::GET, "/api/albums", None).await.json();
    assert_eq!((&listed[0]["assetCount"], &listed[0]["coverAssetId"]), (&json!(0), &Value::Null));
    let person = house.anna(Method::GET, &format!("/api/people/{PERSON}"), None).await;
    assert_eq!(person.status, StatusCode::OK, "whom she named is still there");
    let faces = house.anna(Method::GET, &format!("/api/people/{PERSON}/faces"), None).await;
    for answer in [&person, &faces] {
        let text = String::from_utf8_lossy(&answer.body);
        for id in [house.inside, house.outside] {
            assert!(!text.contains(&id.to_string()) && !text.contains(&face_of(id).to_string()), "{text}");
        }
    }
}

#[tokio::test]
async fn a_download_prepared_before_goes_without_what_is_hidden_since() {
    let mut house = House::empty().await;
    house.fill().await;
    let order = json!({ "assetIds": [house.inside, house.outside] });
    let prepared = house.anna(Method::POST, "/api/downloads", Some(&order)).await.json();
    let uri = format!("/api/downloads/{}", prepared["id"].as_str().expect("an id"));

    house.hide(&[house.inside, house.outside]).await;

    let gone = house.anna(Method::GET, &uri, None).await;
    assert_eq!((gone.status, gone.error()), (StatusCode::NOT_FOUND, "download_not_found".to_owned()));
}

/// Whether the command changes something else the user has: a person of theirs, a pin or an album without a photo in it.
fn names_no_photo(kind: &str) -> bool {
    match kind {
        "renamePerson" | "setPersonHidden" | "pin" | "createSmartAlbum" => true,
        "addFace" | "addToAlbum" | "adjustPhotos" | "assignFaces" | "changeKeywords" | "createPerson"
        | "deletePermanently" | "dismissFace" | "dropPhotoVersion" | "hide" | "keepPeopleApart"
        | "keepPhotoVersion" | "mergeDuplicates" | "mergePeople" | "moveFace" | "rejectFaces" | "removeLocation"
        | "renamePhotoVersion" | "resetCaptureTime" | "resetLocation" | "resetPhotoEdit" | "resetVideoTrim"
        | "setVideoTrim" | "restore" | "setAlbumCover" | "setArchived" | "setCaption" | "setCaptureOffset"
        | "setCaptureTime" | "setContent" | "setDisplay" | "setFavourite" | "setLocation" | "setPersonCover"
        | "setPhotoEdit" | "setRating" | "setStackKey" | "shiftCaptureTime" | "trash" | "turnPhotos" => false,
        _ => panic!("decide what the command {kind} is to a photo its user hides"),
    }
}

#[tokio::test]
async fn no_request_changes_a_hidden_photo_or_tells_that_there_is_one() {
    let house = hiding().await;
    let person: Uuid = PERSON.parse().expect("an id");
    let guess = Uuid::now_v7();
    let nobody = (Uuid::now_v7(), Uuid::now_v7());
    let (named, photos) = (named(&house).await, [house.inside, house.outside, house.duplicates]);
    let before = house.state().await;

    for kind in commands() {
        let Some(unknown) = about(&house, &kind, guess, person, nobody) else { continue };
        if names_no_photo(&kind) {
            continue;
        }
        let unknown = command(&house.app, &house.anna, &unknown).await;
        assert!(unknown.status.is_client_error(), "{kind}: {:?}", unknown.body);
        for (id, mate) in [(house.inside, house.outside), (house.outside, house.inside)] {
            let hidden = about(&house, &kind, id, person, (mate, house.duplicates)).expect("a command");
            let hidden = command(&house.app, &house.anna, &hidden).await;
            assert_eq!((hidden.status, without(&hidden, id)), (unknown.status, without(&unknown, guess)), "{kind}");
        }
    }
    let mut asked = Vec::new();
    for (path, item) in document()["paths"].as_object().expect("paths") {
        if path.starts_with("/api/hidden/assets/") {
            continue;
        }
        for name in item.as_object().expect("methods").keys().filter(|name| *name != "get") {
            let Written::Names(ids, of) = written(&house, &named, name, path) else { continue };
            // What else it may name is Anna's still.
            let of_photos: Vec<Uuid> = ids.into_iter().filter(|id| photos.contains(id)).collect();
            let method = Method::from_bytes(name.to_uppercase().as_bytes()).expect("a method");
            let ask = async |id: Uuid| {
                let (uri, body) = of(id);
                let response = house.anna(method.clone(), &uri, body.as_ref()).await;
                (response.status, without(&response, id))
            };
            for id in of_photos {
                let unknown = ask(guess).await;
                assert_eq!(unknown.0, StatusCode::NOT_FOUND, "{name} {path}: {}", unknown.1);
                assert_eq!(ask(id).await, unknown, "{name} {path}");
                asked.push(path.clone());
            }
        }
    }
    for path in [
        "/api/assets/labels",
        "/api/assets/move",
        "/api/downloads",
        "/api/hidden/preview",
        "/api/duplicates/{id}/dismiss",
    ] {
        assert!(asked.iter().any(|one| one == path), "{path}: {asked:?}");
    }

    assert_eq!(house.state().await, before);
}

#[tokio::test]
async fn a_file_that_is_hidden_is_there_for_uploads_and_imports_and_stays_hidden() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let file = fixtures::picture(dir.path(), "a.jpg", 1);
    let bytes = std::fs::read(&file).expect("the photo");
    let photo = app.upload(&anna, "photo", &file).await;
    command(&app, &anna, &json!({ "type": "hide", "assetIds": [photo] })).await;
    let hash = Sha256::of(&bytes).to_string();
    let ask =
        async |uri: &str, body: Value| app.send(request(Method::POST, uri).session(&anna).json(&body)).await.json();

    let item = json!({ "localId": "1", "role": "photo", "sha256": hash });
    let checked = ask("/api/uploads/check", json!({ "items": [item] })).await;
    assert_eq!(checked["items"][0]["found"], "sha256", "{checked}");
    assert_eq!(ask("/api/uploads/confirm", json!({ "sha256": [hash] })).await["stored"], json!([hash]));
    let upload = request(Method::POST, "/api/uploads").session(&anna).header("Elea-Resource-Role", "photo");
    let upload = upload.header("Content-Length", bytes.len().to_string());
    let answer = app.send(upload.body("application/octet-stream", bytes.clone())).await;
    assert_eq!(answer.json(), json!({ "assetId": photo, "outcome": "alreadyPresent" }));
    let ready = scanned(&app, &anna, vec![("Trip/found.jpg", bytes)]).await;
    assert_eq!(ready["preview"]["alreadyThere"], 1, "{ready}");
    let done = brought(&app, &anna, ready["id"].as_str().expect("an id"), ALL).await;
    assert_eq!(progress(&done), json!({ "total": 1, "present": 1 }));

    let hidden = "SELECT count(*) FROM hidden_assets h JOIN assets a ON a.id = h.asset_id";
    assert_eq!((app.query_i64(hidden, []).await, app.query_i64("SELECT count(*) FROM assets", []).await), (1, 1));
    let seen = app.send(request(Method::GET, "/api/timeline/buckets?scope=all").session(&anna).empty()).await.json();
    assert_eq!(seen, json!([]));
}
