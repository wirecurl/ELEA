//! What a member of a shared album gets from every route that tells of assets or changes them: the album's own routes
//! give the photos in it, and all others know those as little as a photo that does not exist. The routes and commands
//! come from the OpenAPI document, so a new one fails here until somebody decided what it is to a member. Without the
//! album, no route tells of the photos at all: not that they exist, and not in a count either.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::tests::share;
use crate::api::album_links::tests::{album, link};
use crate::api::albums::tests::{album_assets, albums, ids};
use crate::api::assets::tests::move_to;
use crate::api::commands::edit_tests::{applied, draw, photo, set, turned};
use crate::api::commands::tests::command;
use crate::api::duplicates::tests::group;
use crate::api::guest_uploads::tests::picture;
use crate::api::libraries::tests::create_shared;
use crate::api::timeline::tests::stack;
use crate::codes::READER;
use crate::imports::tests::{ALL, brought, import, progress, scanned};
use crate::jobs::search::tests::indexed;
use crate::jobs::{Job, run_now};
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, fixtures, request};

pub(crate) const PERSON: &str = "5ec2e700-0000-7000-8000-000000000001";
/// The table of a look both photos had once.
pub(crate) const LUT: &str = "5ec2e75ec2e75ec2e75ec2e75ec2e75ec2e75ec2e75ec2e75ec2e75ec2e75ec2";
const MAP: &str = "5555555555555555555555555555555555555555555555555555555555555555";
/// Nothing of these may reach the member: what the owner wrote and named, where the photos were taken, and that a photo
/// could have versions.
const PRIVATE: [&str; 6] = ["Secret", "5ec2e700", "47.5", "7.25", "Nikon", "\"versions\""];
/// The UTC offset of the photos, which tells where they were taken too.
const OFFSET: &str = "3600";

/// What `text` tells of Anna's photos.
fn private_in(text: &str) -> Option<&'static str> {
    // As a number of its own: an id or a hash has these digits by chance.
    let is_apart = |next: Option<char>| next.is_none_or(|next| !next.is_ascii_alphanumeric() && next != '-');
    let offset = || {
        text.match_indices(OFFSET).any(|(at, _)| {
            is_apart(text[..at].chars().next_back()) && is_apart(text[at + OFFSET.len()..].chars().next())
        })
    };
    PRIVATE.into_iter().find(|private| text.contains(private)).or_else(|| offset().then_some(OFFSET))
}

#[test]
fn an_offset_is_told_by_a_number_of_its_own() {
    for told in
        ["3600", r#"{"offsetSeconds":3600}"#, r#"{"offsetSeconds": 3600, "local": 1}"#, "[1000000000,3600]", "+3600"]
    {
        assert_eq!(private_in(told), Some(OFFSET), "{told}");
    }
    for chance in ["", "5e1f0a3c-3600-7a11-8000-36003600aaaa", "\"a3600\"", "13600", "3600000"] {
        assert_eq!(private_in(chance), None, "{chance}");
    }
}

/// Anna shares an album with Ben. `inside` is in it, `outside` is another photo of hers; they are the same to every
/// other route: favourites with a caption, a place and a person, duplicates in one stack.
pub(crate) struct House {
    pub app: TestApp,
    pub anna: Session,
    pub ben: Session,
    pub album: Uuid,
    pub inside: Uuid,
    pub outside: Uuid,
    stack: Uuid,
    pub duplicates: Uuid,
    /// An import of Anna's.
    import: String,
    /// What a guest sent her and waits for her decision.
    sent: Uuid,
}

pub(crate) fn face_of(asset: Uuid) -> Uuid {
    // Derived from the asset, so a guessed asset has a guessed face.
    Uuid::from_u128(asset.as_u128() ^ 1)
}

impl House {
    /// The house with Anna's album shared with Ben in `role`.
    async fn new(role: &str) -> Self {
        let mut house = Self::empty().await;
        house.fill().await;
        share(&house.app, &house.anna, house.album, &house.ben, role).await;
        house
    }

    /// Before Anna has anything: Ben has a photo, and what the ids name does not exist yet. The hidden area of both is
    /// open, or its routes would tell nobody anything.
    pub(crate) async fn empty() -> Self {
        let app = TestApp::new();
        app.install_models();
        let dir = tempfile::tempdir().expect("temporary directory");
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        app.sql(
            "INSERT INTO places (id, city, region, city_de, region_de, country, latitude, longitude) \
             VALUES (1, 'Secret Town', 'Secret Region', 'Secret Stadt', 'Secret Gebiet', 'CH', 47.5, 7.25)",
            [],
        )
        .await;
        app.sql("UPDATE settings SET guests_may_add = 1", []).await;
        for session in [&anna, &ben] {
            let body = json!({ "password": PASSWORD, "purpose": "hidden" });
            let opened = app.send(request(Method::POST, "/api/me/confirmation").session(session).json(&body)).await;
            assert_eq!(opened.status, StatusCode::NO_CONTENT);
        }
        indexed(&app, &ben, dir.path(), "green").await;
        // As found while each saw what the other took.
        for session in [&anna, &ben] {
            app.sql(
                "INSERT INTO trips (id, user_id, parts) \
                 SELECT ?1, ?2, json_group_array(json_object('from', 0, 'to', 2000000000, 'person', id)) FROM users",
                [Uuid::now_v7().to_string(), session.id.clone()],
            )
            .await;
        }
        let [album, inside, outside, stack, duplicates, sent] = std::array::from_fn(|_| Uuid::now_v7());
        Self { app, anna, ben, album, inside, outside, stack, duplicates, import: Uuid::now_v7().to_string(), sent }
    }

    /// Gives Anna all she has. Nobody else sees any of it.
    pub(crate) async fn fill(&mut self) {
        let Self { app, anna, .. } = &*self;
        let dir = tempfile::tempdir().expect("temporary directory");
        app.sql(
            "INSERT INTO people (id, library_id, name, created_at, seq) \
             SELECT ?1, id, 'Secret Name', 0, 1 FROM libraries WHERE owner_id = ?2",
            [PERSON.to_owned(), anna.id.clone()],
        )
        .await;
        app.sql("INSERT INTO luts (sha256, content) VALUES (?1, x'00')", [LUT]).await;
        let (inside, outside) =
            (secret(app, anna, dir.path(), "red").await, secret(app, anna, dir.path(), "blue").await);
        let stack = stack(app, &[inside, outside], inside).await;
        let duplicates = group(app, "similar", &[inside, outside]).await;
        let album = album(app, anna, &[inside]).await;
        let allowed = app
            .send(
                request(Method::PUT, &format!("/api/albums/{album}/sharing"))
                    .session(anna)
                    .json(&json!({ "allowDownloads": true })),
            )
            .await;
        assert_eq!(allowed.status, StatusCode::OK);
        let import = import(app, anna).await;
        let (_, token) = link(app, anna, album, &json!({ "access": "viewAndAdd" })).await;
        let sent = send(app, &token, "Secret guest").await;
        (self.inside, self.outside, self.stack, self.duplicates) = (inside, outside, stack, duplicates);
        (self.album, self.import, self.sent) = (album, import, sent);
    }

    /// Gives Anna what is left for every list to have something of hers: a photo in a shared library without Ben, others
    /// in the trash, deleted and hidden, a face that may be somebody, a pin, a preset and an export.
    async fn fill_the_rest(&self) {
        let Self { app, anna, .. } = self;
        let dir = tempfile::tempdir().expect("temporary directory");
        assert_eq!(create_shared(app, anna, "Secret family").await.status, StatusCode::CREATED);
        let shared = secret(app, anna, dir.path(), "white").await;
        assert_eq!(move_to(app, anna, &[shared], "shared").await.status, StatusCode::NO_CONTENT);
        let trashed = secret(app, anna, dir.path(), "yellow").await;
        let deleted = secret(app, anna, dir.path(), "purple").await;
        let hidden = secret(app, anna, dir.path(), "cyan").await;
        app.sql(
            "UPDATE faces SET person_id = NULL, suggested_person_id = ?1 WHERE asset_id = ?2",
            [PERSON.to_owned(), self.outside.to_string()],
        )
        .await;
        app.sql("UPDATE assets SET camera_photo = 1", []).await;
        for change in [
            json!({ "type": "trash", "assetIds": [trashed, deleted] }),
            json!({ "type": "deletePermanently", "assetIds": [deleted] }),
            json!({ "type": "hide", "assetIds": [hidden] }),
            json!({ "type": "pin", "pin": { "kind": "person", "personId": PERSON } }),
        ] {
            assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
        }
        let preset = json!({ "name": "Secret look", "adjustments": { "temperature": 20.0 } });
        let preset = app.send(request(Method::POST, "/api/presets").session(anna).json(&preset)).await;
        assert_eq!(preset.status, StatusCode::CREATED, "{:?}", preset.body);
        named(self).await;
    }

    async fn ben(&self, method: Method, uri: &str, body: Option<&Value>) -> TestResponse {
        let request = request(method, uri).session(&self.ben);
        self.app.send(if let Some(body) = body { request.json(body) } else { request.empty() }).await
    }

    /// Everything the libraries and the album hold, to see that nothing changed. What is made for a guest to save does
    /// not count.
    pub(crate) async fn state(&self) -> String {
        self.app
            .query_text(
                "SELECT (SELECT group_concat(concat_ws(' ', id, library_id, contributor_id, favourite, archived, \
                     caption, trashed_at, display, stack_id, captured_local, captured_offset, latitude, longitude), '|') \
                   FROM (SELECT * FROM assets ORDER BY id)) \
                 || (SELECT group_concat(id || person_id || by_hand, '|') FROM (SELECT * FROM faces ORDER BY id)) \
                 || (SELECT group_concat(concat_ws(' ', id, name, hidden, cover_face_id), '|') FROM people) \
                 || (SELECT group_concat(status, '|') FROM duplicate_groups) \
                 || (SELECT group_concat(key_asset_id, '|') FROM stacks) \
                 || (SELECT group_concat(album_id || asset_id || added_by, '|') FROM album_assets) \
                 || (SELECT count(*) FROM content_choices) \
                 || (SELECT group_concat(asset_id || rating, '|') FROM asset_ratings) \
                 || (SELECT group_concat(asset_id || name || belongs, '|') FROM asset_keywords) || (SELECT count(*) FROM edits) || (SELECT count(*) || group_concat(ifnull(version, '-'), '|') FROM edit_history) || (SELECT count(*) FROM jobs WHERE kind <> 'bare_photo')",
            )
            .await
    }

    /// Fails when Ben gets another answer about one of `real` than about what does not exist.
    async fn knows_none(&self, real: &[String], guessed: &str) {
        let unknown = self.ben(Method::GET, guessed, None).await;
        assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{guessed}: {:?}", unknown.body);
        for uri in real {
            let response = self.ben(Method::GET, uri, None).await;
            assert_eq!((response.status, &response.body), (unknown.status, &unknown.body), "{uri}");
        }
    }

    /// What `session` gets from everything that lists or counts, by the request.
    pub(crate) async fn told(&self, session: &Session) -> Vec<(String, String)> {
        let document = document();
        let mut requests = vec![(Method::GET, "/api/albums".to_owned(), None)];
        for (path, item) in document["paths"].as_object().expect("paths") {
            if item.get("get").is_some()
                && let Route::Lists(uris) = route(self, path)
            {
                requests.extend(uris.into_iter().map(|uri| (Method::GET, uri, None)));
            }
        }
        for text in ["red", "secret letter", "Secret.jpg", "Nikon", "secret keyword"] {
            requests.push((Method::POST, "/api/search".to_owned(), Some(json!({ "text": text, "scope": "all" }))));
        }
        for criterion in [
            json!({ "favourites": true }),
            json!({ "places": [1] }),
            json!({ "cameras": [{ "model": "Nikon" }] }),
            json!({ "contributors": [self.anna.id] }),
            json!({ "version": 2, "collection": "bursts" }),
            json!({ "version": 2, "collection": "receipts" }),
            json!({ "version": 3, "rating": 1 }),
            json!({ "version": 3, "keywords": ["Secret keyword"] }),
        ] {
            let mut rule = json!({ "version": 1, "scope": "all" });
            rule.as_object_mut().expect("an object").extend(criterion.as_object().expect("an object").clone());
            requests.push((Method::POST, "/api/albums/preview".to_owned(), Some(json!({ "rule": rule }))));
        }
        let mut told = Vec::new();
        for (method, uri, body) in requests {
            let what = format!("{method} {uri} {}", body.as_ref().map(Value::to_string).unwrap_or_default());
            let request = request(method, &uri).session(session);
            let request = if let Some(body) = &body { request.json(body) } else { request.empty() };
            let response = self.app.send(request).await;
            assert_eq!(response.status, StatusCode::OK, "{what}: {:?}", response.body);
            let mut answer = response.json();
            // The number of the last change on the whole server, which the sync tells every account.
            if uri == "/api/sync" {
                assert!(answer["cursor"].take().is_string());
                assert!(answer["seq"].take().is_i64());
            } else if uri == "/api/albums" {
                let mut albums = answer.as_array_mut().expect("albums").iter_mut();
                assert!(albums.all(|album| album["asOf"].take().is_i64()));
            }
            told.push((what, answer.to_string()));
        }
        told.push(("the events".to_owned(), self.app.latest(session).await.to_string()));
        told
    }

    /// Fails when the answer tells anything of Anna's photos.
    fn tells_nothing(&self, what: &str, response: &TestResponse) {
        let body = String::from_utf8_lossy(&response.body);
        assert_eq!(private_in(&body), None, "{what}: {body}");
        for id in [self.inside, self.outside, self.stack] {
            assert!(!body.contains(&id.to_string()), "{what} tells {id}: {body}");
        }
    }
}

/// Has a guest called `name` send a photo through the link; returns its id once it was looked into.
async fn send(app: &TestApp, token: &str, name: &str) -> Uuid {
    let uri = format!("/api/public/links/{token}/batches");
    let batch = app.send(request(Method::POST, &uri).json(&json!({ "name": name }))).await.json();
    let bytes = picture(200);
    let file = request(Method::POST, &format!("{uri}/{}/files", batch["id"].as_str().expect("an id")))
        .header("Elea-Filename", "Secret.jpg")
        .header("Upload-Complete", "?1")
        .header("Content-Length", bytes.len().to_string())
        .body("application/octet-stream", bytes);
    assert_eq!(app.send(file).await.status, StatusCode::CREATED);
    run_now(app.state(), Job::CheckGuestFiles).await.expect("checked");
    app.query_text("SELECT max(id) FROM guest_files").await.parse().expect("an id")
}

/// A searchable photo with an `.xmp` file beside it, a caption, a place, a camera, a person, text and an edit with a
/// look and a version in its history.
pub(crate) async fn secret(app: &TestApp, session: &Session, dir: &Path, colour: &str) -> Uuid {
    let asset = indexed(app, session, dir, colour).await;
    let id = asset.to_string();
    let said = "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Secret title</rdf:li></rdf:Alt></dc:title>\
                <dc:subject><rdf:Bag><rdf:li>Secret word</rdf:li></rdf:Bag></dc:subject>";
    app.sidecar(&session.id, asset, &fixtures::xmp(said)).await;
    app.sql(
        "UPDATE resources SET original_filename = 'Secret.xmp' WHERE asset_id = ?1 AND role = 'sidecar'",
        [id.clone()],
    )
    .await;
    app.sql(
        "UPDATE assets SET captured_local = 1000000000, captured_nanos = 0, captured_offset = 3600, \
           capture_source = 'gps', caption = 'Secret caption', latitude = 47.5, longitude = 7.25, place_id = 1, \
           place_checked = 1, favourite = 1 WHERE id = ?1",
        [id.clone()],
    )
    .await;
    app.sql("INSERT INTO asset_ratings (asset_id, rating, chosen) VALUES (?1, 5, 1)", [id.clone()]).await;
    app.sql(
        "INSERT INTO asset_keywords (asset_id, key, name, belongs) VALUES (?1, 'secret keyword', 'Secret keyword', 1)",
        [id.clone()],
    )
    .await;
    app.sql(
        "UPDATE resources SET original_filename = 'Secret.jpg', metadata = '{\"EXIF:Model\": \"Nikon\"}', \
           camera_model = 'Nikon' WHERE asset_id = ?1 AND role = 'photo'",
        [id.clone()],
    )
    .await;
    app.sql(
        "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
           person_id, created_at, seq) \
         SELECT ?1, id, library_id, 0.1, 0.1, 0.5, 0.5, 90, 1, 20, 'm', ?2, 0, 1 FROM assets WHERE id = ?3",
        [face_of(asset).to_string(), PERSON.to_owned(), id.clone()],
    )
    .await;
    app.sql(
        "INSERT INTO photo_texts (asset_id, model, lines, words, joined, created_at) \
         VALUES (?1, 'm', '[{\"text\": \"Secret letter\", \"confidence\": 1, \"words\": [[0, 0.5], [0.5, 1]], \
           \"goesOn\": false, \"corners\": [[0, 0], [1, 0], [1, 0.1], [0, 0.1]]}]', 'secret letter', '', 0)",
        [id.clone()],
    )
    .await;
    app.sql(
        "INSERT INTO photo_codes (asset_id, model, codes) \
         VALUES (?1, ?2, '[{\"text\": \"Secret code\", \"corners\": [[0, 0], [0.1, 0], [0.1, 0.1], [0, 0.1]]}]')",
        [id.clone(), READER.to_owned()],
    )
    .await;
    app.sql(
        "INSERT INTO subject_maps (asset_id, kind, sha256, content) VALUES (?1, 'subject', ?2, CAST('Secret map' AS BLOB))",
        [id.clone(), MAP.to_owned()],
    )
    .await;
    app.sql("INSERT INTO asset_traits (trait, asset_id) VALUES ('receipt', ?1), ('qr_code', ?1)", [id.clone()]).await;
    app.sql(
        "INSERT INTO edit_history (asset_id, user_id, created_at, action, settings, version) \
         SELECT id, contributor_id, 0, 'edited', ?2, 'Secret version' FROM assets WHERE id = ?1",
        [id.clone(), turned(3).to_string()],
    )
    .await;
    app.sql(
        "INSERT INTO edit_history (asset_id, user_id, created_at, action, name) \
         SELECT id, contributor_id, 0, 'reset', 'Secret look' FROM assets WHERE id = ?1",
        [id],
    )
    .await;
    app.sql("INSERT INTO edit_history_luts (entry_id, sha256) SELECT max(id), ?1 FROM edit_history", [LUT]).await;
    asset
}

/// What a route that reads is to a member.
pub(crate) enum Route {
    /// Tells of an asset, a face, a stack, a person or the like by its id: the URI with the id of one of Anna's, and
    /// with one that does not exist.
    ById { real: Vec<String>, guessed: String },
    /// Lists what the user sees.
    Lists(Vec<String>),
    /// The album's own routes, which [`the_album_gives_its_photos_and_no_other`] tests.
    Album,
    /// Tells of no assets, or belongs to admins, to guests or to whoever knows a token.
    Elsewhere,
}

#[expect(clippy::too_many_lines, reason = "one arm for each route")]
pub(crate) fn route(house: &House, path: &str) -> Route {
    let guess = Uuid::now_v7();
    let of_either = |uri: &dyn Fn(Uuid) -> String| Route::ById {
        real: [house.inside, house.outside].map(uri).to_vec(),
        guessed: uri(guess),
    };
    let of_asset = |tail: &str| of_either(&|id| format!("/api/assets/{id}{tail}"));
    let one = |uri: &dyn Fn(String) -> String, real: String| Route::ById {
        real: vec![uri(real)],
        guessed: uri(guess.to_string()),
    };
    let lists = |uris: &[&str]| Route::Lists(uris.iter().map(|&uri| uri.to_owned()).collect());
    match path {
        "/api/assets/{id}" => of_asset(""),
        "/api/assets/{id}/thumbnail" => of_asset("/thumbnail"),
        "/api/assets/{id}/preview" => of_asset("/preview?unedited=true"),
        "/api/assets/{id}/video" => of_asset("/video?codecs=h264"),
        "/api/assets/{id}/resources/{resourceId}/original" => of_asset(&format!("/resources/{guess}/original")),
        "/api/assets/{id}/resources/{resourceId}/preview" => of_asset(&format!("/resources/{guess}/preview")),
        "/api/assets/{id}/unedited" => of_asset("/unedited"),
        "/api/assets/{id}/unedited/preview" => of_asset("/unedited/preview"),
        "/api/assets/{id}/sensor-light" => of_asset("/sensor-light"),
        "/api/assets/{id}/sensor-light/picture" => of_asset("/sensor-light/picture"),
        "/api/assets/{id}/subject/{map}" => of_asset(&format!("/subject/{MAP}")),
        "/api/assets/{id}/edits" => of_asset("/edits"),
        "/api/assets/{id}/trims" => of_asset("/trims"),
        "/api/assets/{id}/trimmed" => of_asset("/trimmed"),
        "/api/assets/{id}/nearby" => of_asset("/nearby"),
        "/api/assets/{id}/text" => of_asset("/text"),
        "/api/assets/{id}/codes" => of_asset("/codes"),
        "/api/hidden/assets/{id}/original" => of_either(&|id| format!("/api/hidden/assets/{id}/original")),
        "/api/hidden/assets/{id}/preview" => of_either(&|id| format!("/api/hidden/assets/{id}/preview")),
        "/api/hidden/assets/{id}/thumbnail" => of_either(&|id| format!("/api/hidden/assets/{id}/thumbnail")),
        "/api/hidden/assets/{id}/video" => of_either(&|id| format!("/api/hidden/assets/{id}/video?codecs=h264")),
        "/api/luts/{sha256}" => {
            Route::ById { real: vec![format!("/api/luts/{LUT}")], guessed: format!("/api/luts/{}", "0".repeat(64)) }
        }
        "/api/faces/{id}/thumbnail" => Route::ById {
            real: [house.inside, house.outside].map(|id| format!("/api/faces/{}/thumbnail", face_of(id))).to_vec(),
            guessed: format!("/api/faces/{guess}/thumbnail"),
        },
        "/api/guest-files/{id}/thumbnail" | "/api/guest-files/{id}/preview" | "/api/guest-files/{id}/video" => {
            one(&|id| path.replace("{id}", &id), house.sent.to_string())
        }
        "/api/people/{id}" => one(&|id| format!("/api/people/{id}"), PERSON.to_owned()),
        "/api/people/{id}/faces" => one(&|id| format!("/api/people/{id}/faces"), PERSON.to_owned()),
        "/api/timeline/stacks/{id}" => {
            one(&|id| format!("/api/timeline/stacks/{id}?scope=all"), house.stack.to_string())
        }
        "/api/timeline/positions/{id}" => of_either(&|id| format!("/api/timeline/positions/{id}?scope=all")),
        "/api/imports/{id}" => one(&|id| format!("/api/imports/{id}"), house.import.clone()),
        "/api/imports/{id}/files" => one(&|id| format!("/api/imports/{id}/files"), house.import.clone()),
        "/api/imports/{id}/report" => one(&|id| format!("/api/imports/{id}/report"), house.import.clone()),
        "/api/timeline" => lists(&[
            "/api/timeline?scope=all&month=2001-09",
            "/api/timeline?scope=all&month=2001-09&view=favourites",
            "/api/timeline?scope=all&month=2001-09&place=1",
            "/api/timeline?scope=all&month=2001-09&collection=takenByMe",
            "/api/timeline?scope=all&month=2001-09&collection=receipts",
        ]),
        "/api/timeline/buckets" => {
            lists(&["/api/timeline/buckets?scope=all", "/api/timeline/buckets?scope=all&view=favourites"])
        }
        "/api/memories" => lists(&["/api/memories?scope=all&date=2024-09-09"]),
        "/api/memories/{year}" => lists(&["/api/memories/2001?scope=all&date=2024-09-09"]),
        "/api/people" => lists(&["/api/people?scope=all"]),
        "/api/search/progress" => lists(&["/api/search/progress?scope=all"]),
        "/api/people/suggestions" => lists(&["/api/people/suggestions?scope=all"]),
        "/api/places" => lists(&["/api/places?scope=all"]),
        "/api/collections" => lists(&["/api/collections?scope=all"]),
        "/api/collections/progress" => lists(&["/api/collections/progress?scope=all"]),
        "/api/cameras" => lists(&["/api/cameras?scope=all"]),
        "/api/keywords" => lists(&["/api/keywords?scope=all"]),
        "/api/trips" => lists(&["/api/trips?scope=all"]),
        "/api/duplicates"
        | "/api/exports"
        | "/api/guest-files"
        | "/api/hidden/assets"
        | "/api/imports"
        | "/api/libraries"
        | "/api/me"
        | "/api/me/deleted-files"
        | "/api/me/notices"
        | "/api/pins"
        | "/api/presets"
        | "/api/sync"
        | "/api/trash" => lists(&[path]),
        "/api/albums"
        | "/api/albums/{id}/assets"
        | "/api/albums/{id}/assets/{assetId}/original"
        | "/api/albums/{id}/assets/{assetId}/preview"
        | "/api/albums/{id}/assets/{assetId}/thumbnail"
        | "/api/albums/{id}/assets/{assetId}/video"
        | "/api/albums/{id}/criteria"
        | "/api/albums/{id}/links"
        | "/api/albums/{id}/sharing" => Route::Album,
        "/api/devices"
        | "/api/copies/{id}"
        | "/api/copies/{id}/archive"
        | "/api/copies/{id}/files/{assetId}"
        | "/api/downloads/{id}"
        | "/api/events"
        // Of the user's own exports, which take what is in a library they belong to.
        | "/api/exports/{id}/parts/{number}"
        | "/api/health"
        // Names folders of the server's disk, to admins or to everybody.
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
        | "/api/users" => Route::Elsewhere,
        _ if ["/api/admin/", "/api/auth/", "/api/invitations/", "/api/public/"]
            .iter()
            .any(|prefix| path.starts_with(prefix)) =>
        {
            Route::Elsewhere
        }
        _ => panic!("decide what {path} is to a member of a shared album"),
    }
}

pub(crate) fn document() -> Value {
    serde_json::to_value(crate::api::openapi()).expect("the OpenAPI document")
}

#[tokio::test]
async fn no_route_beside_the_albums_tells_a_member_of_its_photos() {
    let house = House::new("contributor").await;
    let document = document();
    let paths = document["paths"].as_object().expect("paths");

    for path in paths.iter().filter(|(_, item)| item.get("get").is_some()).map(|(path, _)| path) {
        match route(&house, path) {
            Route::ById { real, guessed } => house.knows_none(&real, &guessed).await,
            Route::Lists(uris) => {
                for uri in uris {
                    let response = house.ben(Method::GET, &uri, None).await;
                    assert_eq!(response.status, StatusCode::OK, "{uri}: {:?}", response.body);
                    house.tells_nothing(&uri, &response);
                    let own = house.app.send(request(Method::GET, &uri).session(&house.anna).empty()).await;
                    assert_eq!(own.status, StatusCode::OK, "{uri}");
                }
            }
            Route::Album | Route::Elsewhere => {}
        }
    }
    let inside = house.inside.to_string();
    for (uri, told) in [
        ("/api/timeline?scope=all&month=2001-09".to_owned(), &*inside),
        (format!("/api/assets/{inside}/edits"), "Secret look"),
        (format!("/api/assets/{inside}/edits"), "Secret version"),
        (format!("/api/assets/{inside}"), "Secret version"),
        ("/api/sync".to_owned(), "Secret version"),
        (format!("/api/albums/{}/assets", house.album), "Secret version"),
        (format!("/api/assets/{inside}/text"), "Secret"),
        (format!("/api/assets/{inside}/codes"), "Secret code"),
        (format!("/api/luts/{LUT}"), "\0"),
        (format!("/api/assets/{inside}/subject/{MAP}"), "Secret map"),
        ("/api/cameras?scope=all".to_owned(), "Nikon"),
        ("/api/keywords?scope=all".to_owned(), "Secret keyword"),
    ] {
        let annas = house.app.send(request(Method::GET, &uri).session(&house.anna).empty()).await;
        assert!(String::from_utf8_lossy(&annas.body).contains(told), "{uri} does tell Anna: {:?}", annas.body);
    }
}

#[tokio::test]
async fn photos_of_another_library_change_no_list_and_no_count() {
    let mut house = House::empty().await;
    // Ben's photo has what Anna's will have, so a count or a month that takes them in would change.
    house
        .app
        .sql(
            "UPDATE assets SET captured_local = 1000000000, captured_nanos = 0, captured_offset = 3600, \
               capture_source = 'gps', caption = 'Secret letter', latitude = 47.5, longitude = 7.25, place_id = 1, \
               place_checked = 1, favourite = 1, camera_photo = 1",
            [],
        )
        .await;
    house.app.sql("INSERT INTO asset_traits (trait, asset_id) SELECT 'receipt', id FROM assets", []).await;
    let (bens, annas) = (house.told(&house.ben).await, house.told(&house.anna).await);

    house.fill().await;
    house.fill_the_rest().await;

    for ((what, after), (_, before)) in house.told(&house.ben).await.into_iter().zip(bens) {
        assert_eq!(after, before, "{what}");
    }
    let unmoved: Vec<String> = house
        .told(&house.anna)
        .await
        .into_iter()
        .zip(annas)
        .filter_map(|((what, after), (_, before))| (after == before).then_some(what))
        .collect();
    assert_eq!(unmoved, ["GET /api/me "], "every other one does tell Anna of what she has");
}

/// More of Anna's that a request can name.
pub(crate) struct Named {
    library: Uuid,
    export: Uuid,
    upload: Uuid,
    link: Uuid,
    notice: Uuid,
}

/// What a request beside those that read is to somebody who does not see the photos.
pub(crate) enum Written {
    /// Names something by its id: the ids of Anna's, and the address and the body with an id.
    Names(Vec<Uuid>, Box<dyn Fn(Uuid) -> (String, Option<Value>)>),
    /// Has a test of its own.
    TestedApart,
    /// Names nothing that tells of a photo.
    Elsewhere,
}

pub(crate) fn written(house: &House, named: &Named, method: &str, path: &str) -> Written {
    let import = house.import.parse().expect("an id");
    let (ben, link) = (house.ben.id.clone(), named.link);
    let about = |ids: &[Uuid], body: fn(Uuid) -> Value| {
        let (path, ben) = (path.to_owned(), ben.clone());
        let of = move |id: Uuid| {
            let uri = path
                .replace("{id}", &id.to_string())
                .replace("{userId}", &ben)
                .replace("{linkId}", &link.to_string())
                .replace("{file}", &Uuid::nil().to_string());
            (uri, Some(body(id)).filter(|body| !body.is_null()))
        };
        Written::Names(ids.to_vec(), Box::new(of))
    };
    match path {
        "/api/assets/move" => {
            about(&[house.inside, house.outside], |id| json!({ "assetIds": [id], "target": "personal" }))
        }
        "/api/assets/labels"
        | "/api/hidden/preview"
        | "/api/hidden/assets/delete"
        | "/api/hidden/assets/restore"
        | "/api/hidden/assets/trash"
        | "/api/hidden/assets/unhide" => about(&[house.inside, house.outside], |id| json!({ "assetIds": [id] })),
        "/api/copies" | "/api/downloads" => about(&[house.inside, house.outside], |id| json!({ "assetIds": [id] })),
        "/api/assets/{id}/fitted" => about(&[house.inside, house.outside], |_| {
            json!({ "edit": { "mirrored": true, "quarterTurns": 0, "straighten": 0.0,
                "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 } } })
        }),
        "/api/assets/{id}/persons" | "/api/assets/{id}/subject" => {
            about(&[house.inside, house.outside], |_| Value::Null)
        }
        "/api/duplicates/{id}/dismiss" => about(&[house.duplicates], |_| Value::Null),
        "/api/guest-files/accept"
        | "/api/guest-files/delete"
        | "/api/guest-files/refuse"
        | "/api/guest-files/restore" => about(&[house.sent], |id| json!({ "fileIds": [id] })),
        "/api/exports" => about(&[named.library], |id| json!({ "libraryId": id, "partBytes": 1_000_000_000 })),
        "/api/exports/{id}" => about(&[named.export], |_| Value::Null),
        "/api/uploads/{id}" => about(&[named.upload], |_| Value::Null),
        "/api/imports/{id}/start" => about(&[import], |_| json!({ "albums": true, "archived": true, "others": true })),
        _ if path.starts_with("/api/imports/{id}") => about(&[import], |_| Value::Null),
        "/api/albums/{id}/links" => about(&[house.album], |_| json!({})),
        "/api/albums/{id}/links/{linkId}" if method == "patch" => about(&[house.album], |_| json!({ "label": "Mine" })),
        "/api/albums/{id}/members/{userId}" if method == "put" => {
            about(&[house.album], |_| json!({ "role": "viewer" }))
        }
        "/api/albums/{id}/links/{linkId}" | "/api/albums/{id}/members/{userId}" => {
            about(&[house.album], |_| Value::Null)
        }
        "/api/albums/{id}/sharing" => about(&[house.album], |_| json!({ "allowDownloads": true })),
        "/api/me/notices/seen" => about(&[named.notice], |id| json!({ "noticeIds": [id] })),
        // [`no_command_changes_the_photos_of_an_album_or_tells_that_they_exist`],
        // [`photos_of_another_library_change_no_list_and_no_count`],
        // [`a_file_of_another_library_is_as_good_as_new`] and, for an order of copies,
        // `copies_are_there_for_nobody_but_who_ordered_them`.
        "/api/commands"
        | "/api/copies/{id}"
        | "/api/search"
        | "/api/albums/preview"
        | "/api/uploads"
        | "/api/uploads/check"
        | "/api/uploads/confirm" => Written::TestedApart,
        "/api/devices/current/backup"
        | "/api/devices/{id}"
        | "/api/devices/{id}/use"
        | "/api/hidden/key"
        | "/api/hidden/open"
        | "/api/imports"
        | "/api/libraries/shared"
        | "/api/libraries/shared/invitations"
        | "/api/libraries/shared/invitations/{id}/accept"
        | "/api/libraries/shared/invitations/{id}/decline"
        | "/api/libraries/shared/leave"
        | "/api/me/contribution-rules"
        | "/api/me/deleted-files"
        | "/api/me/navigation"
        | "/api/me/notice-settings"
        | "/api/me/password"
        | "/api/presets"
        | "/api/presets/delete"
        | "/api/presets/import"
        | "/api/presets/move"
        | "/api/presets/{id}" => Written::Elsewhere,
        _ if [
            "/api/admin/",
            "/api/auth/",
            "/api/invitations/",
            "/api/me/confirmation",
            "/api/me/oidc-identities/",
            "/api/me/passkeys",
            "/api/public/",
        ]
        .iter()
        .any(|prefix| path.starts_with(prefix)) =>
        {
            Written::Elsewhere
        }
        _ => panic!("decide what {method} {path} is to somebody who does not see the photos"),
    }
}

#[tokio::test]
async fn nothing_of_another_library_can_be_named() {
    let mut house = House::empty().await;
    house.fill().await;
    let named = named(&house).await;
    let before = house.state().await;
    let document = document();
    let guess = Uuid::now_v7();
    let ask = async |method: &Method, (uri, body): (String, Option<Value>)| {
        let request = request(method.clone(), &uri).session(&house.ben);
        house
            .app
            .send(if let Some(body) = body {
                request.json(&body)
            } else if method == Method::PATCH || uri.ends_with("/files") {
                let request = request.header("Upload-Offset", "0").header("Upload-Complete", "?0");
                let kind =
                    if method == Method::PATCH { "application/partial-upload" } else { "application/octet-stream" };
                request.header("Elea-Filename", "a.jpg").header("Content-Length", "1").body(kind, "x")
            } else {
                request.empty()
            })
            .await
    };

    for (path, item) in document["paths"].as_object().expect("paths") {
        for name in item.as_object().expect("methods").keys() {
            if name == "get" {
                match route(&house, path) {
                    Route::ById { real, guessed } => house.knows_none(&real, &guessed).await,
                    Route::Album if path != "/api/albums" => {
                        let codecs = if path.ends_with("/video") { "?codecs=h264" } else { "" };
                        let of = |album: Uuid| {
                            let uri = path.replace("{id}", &album.to_string());
                            uri.replace("{assetId}", &house.inside.to_string()) + codecs
                        };
                        house.knows_none(&[of(house.album)], &of(guess)).await;
                    }
                    _ => {}
                }
                continue;
            }
            let Written::Names(ids, of) = written(&house, &named, name, path) else { continue };
            let method = Method::from_bytes(name.to_uppercase().as_bytes()).expect("a method");
            let unknown = ask(&method, of(guess)).await;
            assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{method} {path}: {:?}", unknown.body);
            for id in ids {
                let response = ask(&method, of(id)).await;
                assert_eq!(
                    (response.status, without(&response, id)),
                    (unknown.status, without(&unknown, guess)),
                    "{method} {path}"
                );
            }
        }
    }
    assert_eq!(house.state().await, before);
}

/// Something of Anna's of each kind that [`House`] has not.
pub(crate) async fn named(house: &House) -> Named {
    let House { app, anna, .. } = house;
    let id = |answer: &TestResponse| answer.json()["id"].as_str().expect("an id").parse().expect("an id");
    let library: Uuid = app.query_text("SELECT min(library_id) FROM people").await.parse().expect("an id");
    let export = json!({ "libraryId": library, "partBytes": 1_000_000_000 });
    let export = app.send(request(Method::POST, "/api/exports").session(anna).json(&export)).await;
    assert_eq!(export.status, StatusCode::ACCEPTED, "{:?}", export.body);
    let upload = request(Method::POST, "/api/uploads")
        .session(anna)
        .header("Elea-Resource-Role", "photo")
        .header("Upload-Complete", "?0")
        .header("Upload-Length", "2")
        .header("Content-Length", "1")
        .body("application/octet-stream", "x");
    let upload = app.send(upload).await;
    assert_eq!(upload.status, StatusCode::CREATED, "{:?}", upload.body);
    let upload = upload.headers["location"].to_str().expect("ASCII").rsplit('/').next().expect("an id").to_owned();
    let (link, _) = link(app, anna, house.album, &json!({})).await;
    let notice = Uuid::now_v7();
    app.sql(
        "INSERT INTO trash_notices (id, library_id, user_id, updated_at) VALUES (?1, ?2, ?3, 0)",
        [notice.to_string(), library.to_string(), anna.id.clone()],
    )
    .await;
    Named { library, export: id(&export), upload: upload.parse().expect("an id"), link, notice }
}

#[tokio::test]
async fn a_file_of_another_library_is_as_good_as_new() {
    let mut house = House::empty().await;
    house.fill().await;
    let hash = house
        .app
        .query_text(
            "SELECT max(r.blob_sha256) FROM resources r JOIN faces f ON f.asset_id = r.asset_id WHERE r.role = 'photo'",
        )
        .await;
    let annas =
        house.app.query_text("SELECT concat_ws(' ', group_concat(id), group_concat(library_id)) FROM assets").await;
    let bytes =
        std::fs::read(house.app.state().storage().original_path(hash.parse().expect("a hash"))).expect("the original");

    let items = json!({ "items": [{ "localId": "1", "role": "photo", "sha256": hash }] });
    let checked = house.ben(Method::POST, "/api/uploads/check", Some(&items)).await;
    assert_eq!(checked.json()["items"][0]["found"], Value::Null, "{:?}", checked.body);
    let confirmed = house.ben(Method::POST, "/api/uploads/confirm", Some(&json!({ "sha256": [hash] }))).await;
    assert_eq!(confirmed.json()["stored"], json!([]));
    let upload = request(Method::POST, "/api/uploads").session(&house.ben).header("Elea-Resource-Role", "photo");
    let upload = upload.header("Content-Length", bytes.len().to_string()).body("application/octet-stream", bytes);
    let uploaded = house.app.send(upload).await;

    assert_eq!(uploaded.status, StatusCode::CREATED, "{:?}", uploaded.body);
    let asset = uploaded.json()["assetId"].as_str().expect("an id").to_owned();
    assert!(!annas.contains(&asset));
}

#[tokio::test]
async fn no_request_beside_the_albums_reaches_its_photos() {
    let house = House::new("contributor").await;
    let guess = Uuid::now_v7();
    let before = house.state().await;

    for text in ["secret letter", "Secret.jpg", "Nikon", "secret keyword"] {
        let text = json!({ "text": text, "scope": "all" });
        house.tells_nothing("the search of words", &house.ben(Method::POST, "/api/search", Some(&text)).await);
        let annas = house.app.send(request(Method::POST, "/api/search").session(&house.anna).json(&text)).await;
        assert_ne!(annas.json()["texts"], json!([]), "{text}: it does tell Anna");
    }
    let search = json!({ "text": "red", "scope": "all" });
    let found = house.ben(Method::POST, "/api/search", Some(&search)).await;
    assert_eq!(found.status, StatusCode::OK, "{:?}", found.body);
    assert_eq!(found.json()["total"], 0, "Ben has a green one alone");
    house.tells_nothing("the search", &found);
    let annas = request(Method::POST, "/api/search").session(&house.anna).json(&search);
    assert_ne!(house.app.send(annas).await.json()["total"], 0, "the search does tell Anna");
    for filter in [json!({ "place": 1 }), json!({ "favourites": true }), json!({ "people": [PERSON] })] {
        let mut narrowed = search.clone();
        narrowed.as_object_mut().expect("an object").extend(filter.as_object().expect("an object").clone());
        let found = house.ben(Method::POST, "/api/search", Some(&narrowed)).await;
        assert!(found.status == StatusCode::NOT_FOUND || found.json()["total"] == 0, "{narrowed}: {:?}", found.body);
    }
    for criterion in [
        json!({ "favourites": true }),
        json!({ "places": [1] }),
        json!({ "people": [PERSON] }),
        json!({ "albums": [house.album] }),
        json!({ "cameras": [{ "model": "Nikon" }] }),
        json!({ "contributors": [house.anna.id] }),
        json!({ "version": 2, "collection": "bursts" }),
        json!({ "version": 2, "collection": "receipts" }),
        json!({ "version": 3, "rating": 1 }),
        json!({ "version": 3, "keywords": ["Secret keyword"] }),
    ] {
        let mut rule = json!({ "version": 1, "scope": "all" });
        rule.as_object_mut().expect("an object").extend(criterion.as_object().expect("an object").clone());
        let body = json!({ "rule": rule });
        let found = house.ben(Method::POST, "/api/albums/preview", Some(&body)).await;
        assert_eq!((found.status, &found.json()["assetCount"]), (StatusCode::OK, &json!(0)), "{criterion}");
        assert_eq!(found.json()["assets"], json!([]), "{criterion}");
        let annas = request(Method::POST, "/api/albums/preview").session(&house.anna).json(&body);
        assert_eq!(house.app.send(annas).await.json()["assetCount"], 1, "it does tell Anna: {criterion}");
    }
    let gone = async |place: u32| {
        let body = json!({ "rule": { "version": 1, "scope": "all", "places": [place] } });
        house.ben(Method::POST, "/api/albums/preview", Some(&body)).await.json()["gone"]["places"].clone()
    };
    assert_eq!((gone(1).await, gone(2).await), (json!([1]), json!([2])), "nor that anybody was there");
    for id in [house.inside, house.outside] {
        for (uri, body) in [
            ("/api/downloads", &(|id: Uuid| json!({ "assetIds": [id] })) as &dyn Fn(Uuid) -> Value),
            ("/api/assets/move", &|id| json!({ "assetIds": [id], "target": "personal" })),
        ] {
            let response = house.ben(Method::POST, uri, Some(&body(id))).await;
            let unknown = house.ben(Method::POST, uri, Some(&body(guess))).await;
            assert!(response.status.is_client_error(), "{uri}: {:?}", response.body);
            assert_eq!((response.status, without(&response, id)), (unknown.status, without(&unknown, guess)), "{uri}");
        }
    }
    let dismiss = |id: Uuid| format!("/api/duplicates/{id}/dismiss");
    let known = house.ben(Method::POST, &dismiss(house.duplicates), None).await;
    let unknown = house.ben(Method::POST, &dismiss(guess), None).await;
    assert_eq!((known.status, known.body), (StatusCode::NOT_FOUND, unknown.body));
    assert_eq!(house.state().await, before);
}

#[tokio::test]
async fn an_import_of_a_photo_the_member_sees_in_the_album_brings_a_new_one() {
    let house = House::new("contributor").await;
    let file = house
        .app
        .store()
        .read({
            let inside = house.inside.to_string();
            move |conn| {
                let sha256 = conn.query_row(
                    "SELECT blob_sha256 FROM resources WHERE asset_id = ?1 AND role = 'photo'",
                    [inside],
                    |row| crate::db::assets::sha256(row, 0),
                )?;
                Ok::<_, crate::error::Error>(sha256)
            }
        })
        .await
        .expect("the hash");
    let bytes = std::fs::read(house.app.state().storage().original_path(file)).expect("the original");

    let ready = scanned(&house.app, &house.ben, vec![("Trip/found.jpg", bytes)]).await;
    assert_eq!((&ready["preview"]["photos"], &ready["preview"]["alreadyThere"]), (&json!(1), &json!(0)), "{ready}");
    let import = ready["id"].as_str().expect("an id").to_owned();
    let done = brought(&house.app, &house.ben, &import, ALL).await;

    assert_eq!(progress(&done), json!({ "total": 1, "created": 1 }));
    for uri in [format!("/api/imports/{import}"), format!("/api/imports/{import}/report")] {
        house.tells_nothing(&uri, &house.ben(Method::GET, &uri, None).await);
    }
    let in_album = album_assets(&house.app, &house.anna, house.album, "").await.json();
    assert_eq!(ids(&in_album), [json!(house.inside)]);
}

/// The body of an answer without the id it was asked about.
pub(crate) fn without(response: &TestResponse, id: Uuid) -> String {
    String::from_utf8_lossy(&response.body).replace(&id.to_string(), "")
}

/// The kinds of commands there are.
pub(crate) fn commands() -> Vec<String> {
    let document = document();
    let kinds = document["components"]["schemas"]["Command"]["oneOf"].as_array().expect("the commands").iter();
    kinds
        .map(|variant| {
            let parts = variant["allOf"].as_array().expect("parts").iter();
            let mut tags = parts.filter_map(|part| part["properties"]["type"]["enum"][0].as_str());
            tags.next().expect("a type").to_owned()
        })
        .collect()
}

/// A command of `kind` about `asset` or `person`, or `None` for one that names neither.
pub(crate) fn about(house: &House, kind: &str, asset: Uuid, person: Uuid, others: (Uuid, Uuid)) -> Option<Value> {
    let (stack_mate, duplicates) = others;
    let place = json!({ "left": 0.1, "top": 0.1, "width": 0.3, "height": 0.3 });
    let face = face_of(asset);
    let faces = json!({ "by": "ids", "faceIds": [face] });
    let mut command = match kind {
        "setFavourite" => json!({ "assetIds": [asset], "favourite": false }),
        "setArchived" => json!({ "assetIds": [asset], "archived": true }),
        "setContent" => json!({ "assetIds": [asset], "content": "receipt", "belongs": false }),
        "setCaption" => json!({ "assetId": asset, "caption": "Mine" }),
        "setRating" => json!({ "assetIds": [asset], "rating": 1 }),
        "changeKeywords" => json!({ "assetIds": [asset], "add": ["Mine"], "remove": ["Secret keyword"] }),
        "setDisplay" => json!({ "assetIds": [asset], "display": "raw" }),
        "trash" | "restore" | "deletePermanently" | "resetCaptureTime" | "removeLocation" | "resetLocation"
        | "resetPhotoEdit" | "resetVideoTrim" | "hide" => json!({ "assetIds": [asset] }),
        "mergeDuplicates" => json!({ "groupId": duplicates, "assetIds": [asset, stack_mate] }),
        "setStackKey" => json!({ "assetId": asset }),
        "renamePerson" => json!({ "personId": person, "name": "Mine" }),
        "setPersonHidden" => json!({ "personId": person, "hidden": true }),
        "setPersonCover" => json!({ "personId": person, "faceId": face }),
        "mergePeople" => json!({ "personId": person, "otherIds": [face] }),
        "createPerson" => json!({ "personId": Uuid::now_v7(), "faces": faces }),
        "assignFaces" | "rejectFaces" => json!({ "personId": person, "faces": faces }),
        "keepPeopleApart" => json!({ "personId": person, "otherId": face }),
        "addFace" => json!({ "faceId": Uuid::now_v7(), "assetId": asset, "place": place }),
        "moveFace" => json!({ "faceId": face, "place": place }),
        "dismissFace" => json!({ "faceId": face }),
        "setCaptureTime" => json!({ "assetIds": [asset], "local": "2024-05-01T12:34:56.000000000" }),
        "shiftCaptureTime" => json!({ "assetIds": [asset], "seconds": 60 }),
        "setCaptureOffset" => json!({ "assetIds": [asset], "offsetSeconds": 60 }),
        "setLocation" => json!({ "assetIds": [asset], "latitude": 1.0, "longitude": 1.0 }),
        "setPhotoEdit" => json!({ "assetId": asset, "edit": { "mirrored": true, "quarterTurns": 1,
            "straighten": 0.0, "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 } } }),
        "keepPhotoVersion" => json!({ "assetId": asset, "name": "Mine", "edit": turned(3) }),
        "renamePhotoVersion" => json!({ "assetId": asset, "from": "Secret version", "to": "Mine" }),
        "dropPhotoVersion" => json!({ "assetId": asset, "name": "Secret version" }),
        "setVideoTrim" => json!({ "assetId": asset, "trim": { "startMs": 0, "endMs": 1000 } }),
        "adjustPhotos" => json!({ "assetIds": [asset], "adjustments": { "temperature": 20.0 }, "strength": 100.0,
            "mode": "replace" }),
        "turnPhotos" => json!({ "assetIds": [asset], "quarterTurns": 1 }),
        "pin" => json!({ "pin": { "kind": "person", "personId": person } }),
        "createSmartAlbum" => json!({ "albumId": Uuid::now_v7(), "name": "Mine",
            "rule": { "version": 1, "scope": "all", "people": [person] } }),
        // Adding what Ben only sees through the album would pass it on.
        "addToAlbum" => json!({ "albumId": house.album, "assetIds": [asset] }),
        "setAlbumCover" => json!({ "albumId": house.album, "assetId": asset }),
        // These name the user's own albums, commands, pins or trips; the album's rules are tested on their own.
        "createAlbum" | "renameAlbum" | "deleteAlbum" | "removeFromAlbum" | "setAlbumRule" | "undoAlbumChange"
        | "undoPeopleEdit" | "undoCorrection" | "undoPhotoEdit" | "undoVideoTrim" | "undoHide" | "unpin"
        | "movePin" | "renameTrip" | "setTripHidden" => return None,
        _ => panic!("decide what the command {kind} is to a member of a shared album"),
    };
    command["type"] = json!(kind);
    Some(command)
}

#[tokio::test]
async fn no_command_changes_the_photos_of_an_album_or_tells_that_they_exist() {
    let house = House::new("contributor").await;
    let kinds = commands();
    assert!(kinds.len() > 30, "{kinds:?}");
    let person: Uuid = PERSON.parse().expect("an id");
    let before = house.state().await;

    for kind in &kinds {
        let guess = Uuid::now_v7();
        let others = (Uuid::now_v7(), Uuid::now_v7());
        let Some(unknown) = about(&house, kind, guess, Uuid::now_v7(), others) else { continue };
        let unknown = command(&house.app, &house.ben, &unknown).await;
        assert!(unknown.status.is_client_error(), "{kind}: {:?}", unknown.body);
        assert_ne!(unknown.status, StatusCode::BAD_REQUEST, "{kind} is well formed: {:?}", unknown.body);
        for (id, mate) in [(house.inside, house.outside), (house.outside, house.inside)] {
            let real = about(&house, kind, id, person, (mate, house.duplicates)).expect("a command");
            let response = command(&house.app, &house.ben, &real).await;
            assert_eq!(response.status, unknown.status, "{kind}: {:?}", response.body);
            assert_eq!(without(&response, id), without(&unknown, guess), "{kind}");
        }
    }

    assert_eq!(house.state().await, before);
}

#[tokio::test]
async fn the_album_gives_its_photos_and_no_other() {
    for role in ["viewer", "contributor"] {
        let house = House::new(role).await;
        let own = |asset: Uuid, media: &str| format!("/api/albums/{}/assets/{asset}/{media}", house.album);

        let page = album_assets(&house.app, &house.ben, house.album, "").await;
        assert_eq!(ids(&page.json()), [json!(house.inside)]);
        let item = &page.json()["items"][0];
        assert_eq!((&item["asset"]["source"], &item["asset"]["canDownload"]), (&json!("album"), &json!(true)));
        let fields: Vec<&String> = item["asset"]["picture"].as_object().expect("a picture").keys().collect();
        assert_eq!(fields.len(), 8, "as a link's: {fields:?}");
        let listed = house.ben(Method::GET, "/api/albums", None).await;
        assert_eq!(listed.json()[0]["coverAssetId"], json!(house.inside));
        let sharing = house.ben(Method::GET, &format!("/api/albums/{}/sharing", house.album), None).await;
        let text = [&page, &listed, &sharing].map(|answer| String::from_utf8_lossy(&answer.body).into_owned()).concat();
        assert_eq!(private_in(&text), None, "{text}");
        assert!(!text.contains(&house.outside.to_string()));

        for media in ["thumbnail", "preview", "original"] {
            let response = house.ben(Method::GET, &own(house.inside, media), None).await;
            assert_eq!(response.status, StatusCode::OK, "{media}: {:?}", response.body);
        }
        let original = house.ben(Method::GET, &own(house.inside, "original"), None).await;
        let name = original.headers["content-disposition"].to_str().expect("ASCII");
        assert_eq!(name, format!("attachment; filename=\"{}.jpg\"", house.inside), "not the file's name");
        for other in [house.outside, Uuid::now_v7()] {
            for media in ["thumbnail", "preview", "video?codecs=h264", "original"] {
                let response = house.ben(Method::GET, &own(other, media), None).await;
                assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
            }
        }
        for media in ["thumbnail", "preview", "video?codecs=h264", "original"] {
            let uri = format!("/api/albums/{}/assets/{}/{media}", Uuid::now_v7(), house.inside);
            let response = house.ben(Method::GET, &uri, None).await;
            let refused = (response.status, response.error());
            assert_eq!(refused, (StatusCode::NOT_FOUND, "asset_not_found".to_owned()), "no such album: {media}");
        }
        let links = house.ben(Method::GET, &format!("/api/albums/{}/links", house.album), None).await;
        assert_eq!((links.status, links.error()), (StatusCode::FORBIDDEN, "album_forbidden".to_owned()));
    }
}

#[tokio::test]
async fn a_member_reaches_the_photos_no_longer_once_they_left_the_album_or_the_member_did() {
    let house = House::new("viewer").await;
    let media = ["thumbnail", "preview", "video?codecs=h264", "original"];
    let uris = media.map(|media| format!("/api/albums/{}/assets/{}/{media}", house.album, house.inside));
    let remove = json!({ "type": "removeFromAlbum", "albumId": house.album, "assetIds": [house.inside] });
    let add = json!({ "type": "addToAlbum", "albumId": house.album, "assetIds": [house.inside] });

    command(&house.app, &house.anna, &remove).await;
    for uri in &uris {
        assert_eq!(house.ben(Method::GET, uri, None).await.error(), "asset_not_found", "{uri}");
    }
    assert_eq!(albums(&house.app, &house.ben).await[0]["coverAssetId"], Value::Null);
    command(&house.app, &house.anna, &add).await;
    assert_eq!(house.ben(Method::GET, &uris[0], None).await.status, StatusCode::OK);

    let out = request(Method::DELETE, &format!("/api/albums/{}/members/{}", house.album, house.ben.id));
    assert_eq!(house.app.send(out.session(&house.anna).empty()).await.status, StatusCode::NO_CONTENT);
    for uri in &uris {
        assert_eq!(house.ben(Method::GET, uri, None).await.error(), "asset_not_found", "{uri}");
    }
    for tail in ["assets", "sharing", "links"] {
        let response = house.ben(Method::GET, &format!("/api/albums/{}/{tail}", house.album), None).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "album_not_found".to_owned()));
    }
    assert_eq!(albums(&house.app, &house.ben).await, json!([]));
}

#[tokio::test]
async fn a_link_of_the_owner_gives_away_nothing_a_member_added() {
    let house = House::new("contributor").await;
    let dir = tempfile::tempdir().expect("temporary directory");
    let bens = indexed(&house.app, &house.ben, dir.path(), "white").await;
    let add = json!({ "type": "addToAlbum", "albumId": house.album, "assetIds": [bens] });
    assert_eq!(command(&house.app, &house.ben, &add).await.status, StatusCode::OK);
    let (_, token) = link(&house.app, &house.anna, house.album, &json!({ "allowDownloads": true })).await;

    let get = async |uri: String| house.app.send(request(Method::GET, &uri).empty()).await;
    let shown = get(format!("/api/public/links/{token}/assets")).await.json();
    assert_eq!(shown["assets"].as_array().expect("assets").len(), 1);
    assert_eq!(get(format!("/api/public/links/{token}")).await.json()["assetCount"], 1);
    for media in ["thumbnail", "preview", "original"] {
        let response = get(format!("/api/public/links/{token}/assets/{bens}/{media}")).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }
    assert_eq!(albums(&house.app, &house.anna).await[0]["assetCount"], 2, "the owner sees both");
}

/// The schemas an answer may hold, those within others among them.
fn schemas_in(value: &Value, schemas: &Value, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            if let Some(name) = fields.get("$ref").and_then(Value::as_str).and_then(|path| path.rsplit('/').next())
                && found.insert(name.to_owned())
            {
                schemas_in(&schemas[name], schemas, found);
            }
            fields.values().for_each(|field| schemas_in(field, schemas, found));
        }
        Value::Array(items) => items.iter().for_each(|item| schemas_in(item, schemas, found)),
        _ => {}
    }
}

#[test]
fn versions_are_told_only_by_routes_that_know_who_may_see_the_library() {
    let document = document();
    let schemas = &document["components"]["schemas"];
    let within = |value: &Value| {
        let mut found = BTreeSet::new();
        schemas_in(value, schemas, &mut found);
        found
    };
    let mut telling = Vec::new();
    for (path, item) in document["paths"].as_object().expect("paths") {
        for (method, operation) in item.as_object().expect("methods") {
            let answers = within(&operation["responses"]);
            if answers.contains("PhotoVersion") || answers.contains("EditHistoryEntry") {
                telling.push(format!("{method} {path}"));
            }
        }
    }

    // Another one needs a test that guests and members of a shared album get nothing of it.
    assert_eq!(
        telling,
        [
            "get /api/albums/{id}/assets",
            "get /api/assets/{id}",
            "get /api/assets/{id}/edits",
            "get /api/me/notices",
            "get /api/sync",
            "get /api/trash",
        ]
    );
    for shared in ["PublicAsset", "SharedAsset"] {
        assert!(!schemas[shared].is_null(), "{shared}");
        assert!(!within(&schemas[shared]).contains("PhotoVersion"), "{shared}");
        assert!(schemas[shared]["properties"].get("versions").is_none(), "{shared}");
    }
}

/// Every address of the API with `ids` in the places of its parameters, `token` in that of a link's.
fn addresses(ids: &[Uuid], token: &str) -> Vec<(Method, String)> {
    let document = document();
    let paths = document["paths"].as_object().expect("paths");
    let mut addresses = Vec::new();
    for (path, item) in paths {
        for method in item.as_object().expect("methods").keys() {
            let method = Method::from_bytes(method.to_uppercase().as_bytes()).expect("a method");
            for id in ids {
                let filled = path.split('/').map(|part| match part {
                    "{token}" => token.to_owned(),
                    part if part.starts_with('{') => id.to_string(),
                    part => part.to_owned(),
                });
                addresses.push((method.clone(), filled.collect::<Vec<_>>().join("/")));
            }
        }
    }
    addresses
}

#[tokio::test]
async fn a_guest_who_may_add_gets_no_further_than_the_link_shows() {
    let house = House::new("viewer").await;
    let looks = json!({ "access": "viewAndAdd", "allowDownloads": true });
    let (_, both) = link(&house.app, &house.anna, house.album, &looks).await;
    let (_, letterbox) = link(&house.app, &house.anna, house.album, &json!({ "access": "add" })).await;
    let ids = [house.inside, house.outside, house.sent, house.album, house.stack, house.duplicates];
    let (state, files) = (house.state().await, "SELECT group_concat(id || state || batch_id) FROM guest_files");
    let before = house.app.query_text(files).await;
    let mut closed = HashMap::new();

    for token in [&both, &letterbox] {
        for (method, uri) in addresses(&ids, token) {
            let asked = request(method.clone(), &uri).header("Upload-Offset", "0").header("Upload-Complete", "?0");
            let response = house.app.open(asked.body("application/partial-upload", "x")).await;
            let (parts, body) = response.into_parts();
            // The stream of events never ends, but nobody without an account gets one.
            let body = http_body_util::BodyExt::collect(body).await.expect("a body").to_bytes();
            let what = format!("{method} {uri}: {}", parts.status);
            let shown = token == &both && uri.contains(&format!("/assets/{}/", house.inside));
            if parts.status.is_success() && !shown {
                let text = String::from_utf8_lossy(&body);
                let inside = house.inside.to_string();
                assert_eq!(private_in(&text), None, "{what}: {text}");
                for id in [house.outside, house.sent] {
                    assert!(!text.contains(&id.to_string()), "{what} tells {id}: {text}");
                }
                assert!(token == &both || !text.contains(&inside), "{what} tells of the album: {text}");
                assert!(!body.starts_with(b"\xff\xd8"), "{what} is a picture");
            }
            if token == &letterbox && uri.starts_with(&format!("/api/public/links/{token}/assets/")) {
                assert!(parts.status.is_client_error(), "{what}");
                let media = uri.rsplit('/').next().map(str::to_owned);
                let answer = (parts.status, body);
                assert_eq!(
                    closed.entry(media).or_insert_with(|| answer.clone()),
                    &answer,
                    "{what} depends on the photo"
                );
            }
        }
    }

    assert_eq!(house.app.query_text(files).await, before);
    assert_eq!(house.state().await, state);
    let shown = house.app.send(request(Method::GET, &format!("/api/public/links/{letterbox}")).empty()).await.json();
    assert_eq!((&shown["assetCount"], &shown["allowDownloads"]), (&Value::Null, &json!(false)));
    let listed = house.app.send(request(Method::GET, &format!("/api/public/links/{letterbox}/assets")).empty()).await;
    assert_eq!(listed.json()["assets"], json!([]));
}

#[tokio::test]
async fn nothing_that_waits_shows_in_the_owners_library() {
    let house = House::new("viewer").await;
    let document = document();

    for (path, item) in document["paths"].as_object().expect("paths") {
        if item.get("get").is_none() || path.starts_with("/api/guest-files") || path == "/api/me/notices" {
            continue;
        }
        if let Route::Lists(uris) = route(&house, path) {
            for uri in uris {
                let own = house.app.send(request(Method::GET, &uri).session(&house.anna).empty()).await;
                let text = String::from_utf8_lossy(&own.body);
                assert!(!text.contains(&house.sent.to_string()) && !text.contains("Secret guest"), "{uri}: {text}");
            }
        }
    }
    let search = json!({ "text": "red", "scope": "all" });
    let found = house.app.send(request(Method::POST, "/api/search").session(&house.anna).json(&search)).await;
    assert!(!String::from_utf8_lossy(&found.body).contains(&house.sent.to_string()));
}

#[tokio::test]
async fn a_member_gets_the_edited_picture_alone() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let asset = photo(&app, &anna, 0).await;
    let album = album(&app, &anna, &[asset]).await;
    share(&app, &anna, album, &ben, "viewer").await;
    let allow = request(Method::PUT, &format!("/api/albums/{album}/sharing"));
    app.send(allow.session(&anna).json(&json!({ "allowDownloads": true }))).await;
    let bens = async |uri: String| app.send(request(Method::GET, &uri).session(&ben).empty()).await;
    let media = ["thumbnail", "preview", "original"].map(|media| format!("/api/albums/{album}/assets/{asset}/{media}"));
    let size = |picture: &TestResponse| {
        let picture = image::load_from_memory(&picture.body).expect("a picture");
        (picture.width(), picture.height())
    };
    for uri in &media {
        assert_eq!(size(&bens(uri.clone()).await), (320, 240), "{uri}");
    }

    applied(&app, &anna, &set(asset, &turned(1))).await;
    for uri in &media {
        assert_eq!(bens(uri.clone()).await.error(), "not_ready", "not the one before the edit: {uri}");
    }
    draw(&app, asset).await;

    for uri in &media {
        assert_eq!(size(&bens(format!("{uri}?unedited=true")).await), (240, 320), "{uri}");
    }
    let own = app.send(request(Method::GET, &format!("/api/assets/{asset}/edits")).session(&anna).empty()).await;
    assert_eq!(own.json()["entries"].as_array().map(Vec::len), Some(1));
    assert_eq!(bens(format!("/api/assets/{asset}/edits")).await.error(), "asset_not_found");
}

#[tokio::test]
async fn a_smart_album_gives_what_matches_and_nothing_of_why() {
    let house = House::new("viewer").await;
    let album = Uuid::now_v7();
    // The two photos are a stack, for which the library shows one.
    let create = json!({ "type": "createSmartAlbum", "albumId": album, "name": "Ours", "rule": {
        "version": 3, "scope": "all", "people": [PERSON], "places": [1], "cameras": [{ "model": "Nikon" }],
        "keywords": ["Secret keyword"] } });
    assert_eq!(command(&house.app, &house.anna, &create).await.status, StatusCode::OK);
    let uri = format!("/api/albums/{album}/members/{}", house.ben.id);
    let body = json!({ "role": "viewer", "acceptsFuturePhotos": true });
    let shared = house.app.send(request(Method::PUT, &uri).session(&house.anna).json(&body)).await;
    assert_eq!(shared.status, StatusCode::OK, "{:?}", shared.body);
    let own = |asset: Uuid, media: &str| format!("/api/albums/{album}/assets/{asset}/{media}");

    let page = album_assets(&house.app, &house.ben, album, "").await;
    assert_eq!(ids(&page.json()), [json!(house.inside)]);
    let told = ["", "/sharing", "/criteria"].map(|tail| match tail {
        "" => "/api/albums".to_owned(),
        tail => format!("/api/albums/{album}{tail}"),
    });
    let mut text = String::from_utf8_lossy(&page.body).into_owned();
    for uri in told {
        text += &String::from_utf8_lossy(&house.ben(Method::GET, &uri, None).await.body);
    }
    assert_eq!(private_in(&text), None, "{text}");
    for media in ["thumbnail", "preview"] {
        assert_eq!(house.ben(Method::GET, &own(house.inside, media), None).await.status, StatusCode::OK, "{media}");
    }
    let original = house.ben(Method::GET, &own(house.inside, "original"), None).await;
    assert_eq!((original.status, original.error()), (StatusCode::FORBIDDEN, "downloads_not_allowed".to_owned()));
    for media in ["thumbnail", "preview", "video?codecs=h264", "original"] {
        let response = house.ben(Method::GET, &own(house.outside, media), None).await;
        assert_eq!((response.status, response.error()), (StatusCode::NOT_FOUND, "asset_not_found".to_owned()));
    }

    let archive = json!({ "type": "setArchived", "assetIds": [house.inside, house.outside], "archived": true });
    assert_eq!(command(&house.app, &house.anna, &archive).await.status, StatusCode::OK);
    assert_eq!(house.ben(Method::GET, &own(house.inside, "preview"), None).await.error(), "asset_not_found");
}
