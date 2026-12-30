//! Runs of the import against a mock Immich that serves real files.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::{Fields, merge, run};
use crate::api::command;
use crate::jobs::run_now;
use crate::originals::reach::is_away;
use crate::testing::{PASSWORD, Session, TestApp, UNNOTICED, fixtures, request};

const OWNER: &str = "11111111-1111-4111-8111-111111111111";
const KEY: &str = "immich-api-key-of-anna";

fn immich_id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02x}")
}

/// An asset as the mock Immich has it.
#[derive(Clone)]
struct Remote {
    id: String,
    owner: &'static str,
    kind: &'static str,
    bytes: Vec<u8>,
    checksum: String,
    name: String,
    favourite: bool,
    visibility: &'static str,
    description: Option<&'static str>,
    rating: Option<i8>,
    live: Option<String>,
    /// The status the original is served with.
    status: u16,
}

fn remote(n: u8, file: &Path) -> Remote {
    let bytes = std::fs::read(file).expect("fixture");
    let video = file.extension().is_some_and(|extension| extension == "mp4");
    Remote {
        id: immich_id(n),
        owner: OWNER,
        kind: if video { "VIDEO" } else { "IMAGE" },
        checksum: format!("sum-{n}-{}", bytes.len()),
        bytes,
        name: file.file_name().and_then(|name| name.to_str()).expect("file name").to_owned(),
        favourite: false,
        visibility: "timeline",
        description: None,
        rating: None,
        live: None,
        status: 200,
    }
}

impl Remote {
    fn json(&self) -> Value {
        json!({
            "id": self.id, "ownerId": self.owner, "type": self.kind, "checksum": self.checksum,
            "originalFileName": self.name, "originalMimeType": null, "fileCreatedAt": "2024-06-10T08:15:30.000Z",
            "isFavorite": self.favourite, "visibility": self.visibility, "livePhotoVideoId": self.live,
            "width": null, "height": null,
            "exifInfo": { "description": self.description.unwrap_or_default(), "rating": self.rating },
        })
    }
}

/// Serves `assets` in pages of `per_page`, replacing whatever was served before.
async fn serve(immich: &MockServer, account: &str, assets: &[Remote], per_page: usize) {
    immich.reset().await;
    Mock::given(path("/api/server/version"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "major": 3, "minor": 4, "patch": 2 })))
        .mount(immich)
        .await;
    Mock::given(path("/api/users/me"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "id": account, "name": "Anna", "email": "anna@home" })),
        )
        .mount(immich)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/albums"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(immich)
        .await;
    for visibility in ["timeline", "archive"] {
        let total = assets.iter().filter(|asset| asset.owner == account && asset.visibility == visibility).count();
        Mock::given(method("GET"))
            .and(path("/api/assets/statistics"))
            .and(query_param("visibility", visibility))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "images": total, "videos": 0, "total": total })),
            )
            .mount(immich)
            .await;
    }
    let pages: Vec<&[Remote]> = if assets.is_empty() { vec![&[]] } else { assets.chunks(per_page).collect() };
    for (index, page) in pages.iter().enumerate() {
        let number = index + 1;
        let next = (number < pages.len()).then(|| (number + 1).to_string());
        let items: Vec<Value> = page.iter().map(Remote::json).collect();
        Mock::given(method("POST"))
            .and(path("/api/search/metadata"))
            .and(body_partial_json(json!({ "page": number })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "assets": { "items": items, "nextPage": next } })),
            )
            .mount(immich)
            .await;
    }
    for asset in assets {
        Mock::given(method("GET"))
            .and(path(format!("/api/assets/{}/original", asset.id)))
            .respond_with(ResponseTemplate::new(asset.status).set_body_bytes(asset.bytes.clone()))
            .mount(immich)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/assets/{}", asset.id)))
            .respond_with(ResponseTemplate::new(200).set_body_json(asset.json()))
            .mount(immich)
            .await;
    }
}

/// An album as the mock Immich has it.
#[derive(Clone)]
struct RemoteAlbum {
    id: String,
    name: &'static str,
    owner: &'static str,
    assets: Vec<Remote>,
    /// The status its assets are served with.
    status: u16,
}

fn album(n: u8, name: &'static str, assets: &[&Remote]) -> RemoteAlbum {
    RemoteAlbum {
        id: format!("aaaaaaaa-0000-4000-8000-0000000000{n:02x}"),
        name,
        owner: OWNER,
        assets: assets.iter().map(|&asset| asset.clone()).collect(),
        status: 200,
    }
}

/// Serves `albums` on top of what [`serve`] serves, in place of its empty list.
async fn serve_albums(immich: &MockServer, albums: &[RemoteAlbum]) {
    let listed: Vec<Value> = albums
        .iter()
        .map(|album| {
            json!({
                "id": album.id, "albumName": album.name, "description": "", "albumThumbnailAssetId": null,
                "assetCount": album.assets.len(), "startDate": null, "endDate": null,
                "updatedAt": "2024-06-10T08:15:30.000Z", "shared": album.owner != OWNER,
                "albumUsers": [{ "user": { "id": album.owner, "name": "Owner", "email": "o@home" }, "role": "owner" }],
            })
        })
        .collect();
    Mock::given(method("GET"))
        .and(path("/api/albums"))
        .respond_with(ResponseTemplate::new(200).set_body_json(listed))
        .with_priority(1)
        .mount(immich)
        .await;
    for album in albums {
        let items: Vec<Value> = album.assets.iter().map(Remote::json).collect();
        Mock::given(method("POST"))
            .and(path("/api/search/metadata"))
            .and(body_partial_json(json!({ "albumIds": [album.id], "page": 1 })))
            .respond_with(
                ResponseTemplate::new(album.status)
                    .set_body_json(json!({ "assets": { "items": items, "nextPage": null } })),
            )
            .with_priority(1)
            .mount(immich)
            .await;
    }
}

struct Setup {
    app: TestApp,
    immich: MockServer,
    anna: String,
    source: Uuid,
    dir: tempfile::TempDir,
}

/// Anna with an import source for an Immich account that has no assets yet.
async fn setup() -> Setup {
    setup_on(TestApp::new()).await
}

async fn setup_on(app: TestApp) -> Setup {
    let admin = app.sign_up("admin", true).await;
    let anna = app.sign_up("anna", false).await.id;
    let immich = MockServer::start().await;
    serve(&immich, OWNER, &[], 1000).await;
    let response = app
        .send(request(Method::POST, "/api/admin/immich-sources").session(&admin).json(&json!({
            "baseUrl": immich.uri(), "apiKey": KEY, "userId": anna,
        })))
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    let source = response.json()["id"].as_str().expect("id").parse().expect("UUID");
    Setup { app, immich, anna, source, dir: tempfile::tempdir().expect("temporary directory") }
}

impl Setup {
    async fn run(&self) {
        run(self.app.state(), self.source).await.expect("run");
    }

    /// Imported, skipped and failed of the last run, and its error.
    async fn counts(&self) -> (i64, i64, i64, Option<String>) {
        let source = self.source.to_string();
        self.app
            .store()
            .read(move |conn| {
                Ok::<_, crate::error::Error>(conn.query_row(
                    "SELECT imported, skipped, failed, last_error FROM immich_sources \
                     WHERE id = ?1 AND run_finished_at IS NOT NULL",
                    [source],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )?)
            })
            .await
            .expect("a finished run")
    }

    /// What the last run found in Immich to go through, and whether an admin stopped it.
    async fn total_and_stopped(&self) -> (Option<i64>, bool) {
        let source = self.source.to_string();
        self.app
            .store()
            .read(move |conn| {
                Ok::<_, crate::error::Error>(conn.query_row(
                    "SELECT run_total, run_stopped FROM immich_sources WHERE id = ?1",
                    [source],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?)
            })
            .await
            .expect("the source")
    }

    /// The Elea asset an Immich id names.
    async fn asset(&self, immich_id: &str) -> String {
        let (source, immich_id) = (self.source.to_string(), immich_id.to_owned());
        self.app
            .store()
            .read(move |conn| {
                Ok::<_, crate::error::Error>(conn.query_row(
                    "SELECT asset_id FROM asset_keys WHERE kind = 'immich' AND scope = ?1 AND key = ?2",
                    [source, immich_id],
                    |row| row.get(0),
                )?)
            })
            .await
            .expect("an imported asset")
    }

    /// `favourite archived caption` of an Elea asset.
    async fn fields(&self, asset: &str) -> String {
        self.text(
            "SELECT favourite || ' ' || archived || ' ' || coalesce(caption, '-') FROM assets WHERE id = ?1",
            asset,
        )
        .await
    }

    async fn text(&self, sql: &'static str, param: &str) -> String {
        let param = param.to_owned();
        self.app
            .store()
            .read(move |conn| Ok::<_, crate::error::Error>(conn.query_row(sql, [param], |row| row.get(0))?))
            .await
            .expect("SQL")
    }

    async fn count(&self, sql: &'static str) -> i64 {
        self.app.query_i64(sql, []).await
    }

    /// `name: file file` for each of Anna's albums, by name, with the files of its assets.
    async fn albums(&self) -> String {
        self.text(
            "SELECT coalesce(group_concat(entry, ' | '), '') FROM (SELECT al.name || ':' || coalesce((SELECT \
               group_concat(original_filename, ' ') FROM (SELECT r.original_filename FROM album_assets e \
               JOIN resources r ON r.asset_id = e.asset_id AND r.role = 'photo' WHERE e.album_id = al.id \
               ORDER BY r.original_filename)), '') AS entry FROM albums al WHERE al.user_id = ?1 ORDER BY al.name)",
            &self.anna,
        )
        .await
    }

    /// The Elea album the import made for an Immich album.
    async fn album(&self, immich_id: &str) -> Uuid {
        self.text("SELECT album_id FROM immich_albums WHERE immich_id = ?1", immich_id).await.parse().expect("an album")
    }

    async fn change<F, E>(&self, f: F)
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), E> + Send + 'static,
        E: Into<crate::error::Error>,
    {
        self.app.store().write(move |tx| f(tx).map_err(Into::into)).await.expect("change");
    }

    /// How often the original of an Immich asset was downloaded.
    async fn downloads(&self, immich_id: &str) -> usize {
        let wanted = format!("/api/assets/{immich_id}/original");
        let requests = self.immich.received_requests().await.expect("recorded requests");
        requests.iter().filter(|request| request.url.path() == wanted).count()
    }
}

#[tokio::test]
async fn imports_every_page_into_the_personal_library_and_a_rerun_fetches_nothing() {
    let setup = setup().await;
    let mut first = remote(1, &fixtures::picture(setup.dir.path(), "first.jpg", 0));
    first.favourite = true;
    first.description = Some("Snow on the hills");
    let mut second = remote(2, &fixtures::picture(setup.dir.path(), "second.jpg", 90));
    second.visibility = "archive";
    let third = remote(3, &fixtures::picture(setup.dir.path(), "third.jpg", 180));
    let assets = [first.clone(), second.clone(), third.clone()];
    serve(&setup.immich, OWNER, &assets, 2).await;

    setup.run().await;

    assert_eq!(setup.counts().await, (3, 0, 0, None));
    assert_eq!(setup.total_and_stopped().await, (Some(3), false));
    let personal = setup.text("SELECT id FROM libraries WHERE owner_id = ?1 AND kind = 'personal'", &setup.anna).await;
    assert_eq!(
        setup.count("SELECT count(*) FROM assets WHERE primary_resource_id IS NOT NULL").await,
        3,
        "three visible assets"
    );
    for remote in &assets {
        let asset = setup.asset(&remote.id).await;
        assert_eq!(setup.text("SELECT library_id FROM assets WHERE id = ?1", &asset).await, personal);
        assert_eq!(
            setup.text("SELECT original_filename FROM resources WHERE asset_id = ?1", &asset).await,
            remote.name
        );
    }
    assert_eq!(setup.fields(&setup.asset(&first.id).await).await, "1 0 Snow on the hills");
    assert_eq!(setup.fields(&setup.asset(&second.id).await).await, "0 1 -");
    assert_eq!(setup.fields(&setup.asset(&third.id).await).await, "0 0 -");

    setup.run().await;

    assert_eq!(setup.counts().await, (0, 3, 0, None));
    for remote in &assets {
        assert_eq!(setup.downloads(&remote.id).await, 1, "{} was fetched once", remote.name);
    }
    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 3);
}

#[tokio::test]
async fn an_asset_gone_from_elea_is_not_imported_again_while_its_file_stays() {
    let setup = setup().await;
    let photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;
    setup.app.sql("DELETE FROM asset_keys", []).await;

    setup.run().await;

    assert_eq!(setup.counts().await, (0, 1, 0, None));
    assert_eq!(setup.downloads(&photo.id).await, 1);
}

#[tokio::test]
async fn a_changed_file_is_fetched_again_and_added_to_its_asset() {
    let setup = setup().await;
    let mut photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;
    let asset = setup.asset(&photo.id).await;

    photo.bytes = std::fs::read(fixtures::picture(setup.dir.path(), "edited.jpg", 45)).expect("fixture");
    photo.checksum = "changed".to_owned();
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;

    assert_eq!(setup.counts().await, (1, 0, 0, None));
    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 1);
    assert_eq!(setup.text("SELECT count(*) || '' FROM resources WHERE asset_id = ?1", &asset).await, "2");
}

#[tokio::test]
async fn fields_follow_immich_until_they_are_changed_in_elea() {
    let setup = setup().await;
    let mut kept = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    kept.favourite = true;
    kept.description = Some("Before");
    let mut changed = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    changed.visibility = "archive";
    changed.description = Some("Immich");
    serve(&setup.immich, OWNER, &[kept.clone(), changed.clone()], 1000).await;
    setup.run().await;
    let (kept_asset, changed_asset) = (setup.asset(&kept.id).await, setup.asset(&changed.id).await);
    setup.app.sql("UPDATE assets SET archived = 0, caption = 'Mine' WHERE id = ?1", [changed_asset.clone()]).await;

    kept.favourite = false;
    kept.description = Some("After");
    changed.description = Some("Immich again");
    changed.favourite = true;
    serve(&setup.immich, OWNER, &[kept.clone(), changed.clone()], 1000).await;
    setup.run().await;

    assert_eq!(setup.fields(&kept_asset).await, "0 0 After");
    assert_eq!(setup.fields(&changed_asset).await, "1 0 Mine", "only the favourite was still the import's");
    assert_eq!(setup.downloads(&kept.id).await, 0, "a change of fields fetches no file");
}

#[tokio::test]
async fn what_a_camera_writes_by_itself_is_no_description() {
    let setup = setup().await;
    let mut camera = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    camera.description = Some("OLYMPUS DIGITAL CAMERA");
    let mut written = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    written.description = Some("My OLYMPUS DIGITAL CAMERA");
    serve(&setup.immich, OWNER, &[camera.clone(), written.clone()], 1000).await;

    setup.run().await;

    assert_eq!(setup.fields(&setup.asset(&camera.id).await).await, "0 0 -");
    assert_eq!(setup.fields(&setup.asset(&written.id).await).await, "0 0 My OLYMPUS DIGITAL CAMERA");
}

#[tokio::test]
async fn stars_follow_immich_as_other_fields_do_and_come_before_those_of_the_file() {
    let setup = setup().await;
    let starred = |n: u8, name: &str, of_file: &str, rating: Option<i8>| {
        let file = fixtures::picture(setup.dir.path(), name, u32::from(n) * 40);
        fixtures::tag(&file, &[of_file]);
        Remote { rating, ..remote(n, &file) }
    };
    let mut remotes = [
        starred(1, "a.jpg", "-XMP:Rating=2", Some(4)),
        starred(2, "b.jpg", "-XMP:Rating=2", None),
        starred(3, "c.jpg", "-XMP:Rating=2", Some(-1)),
        starred(4, "d.jpg", "-Artist=x", Some(3)),
        starred(5, "e.jpg", "-Artist=x", Some(0)),
    ];
    serve(&setup.immich, OWNER, &remotes, 1000).await;
    setup.run().await;
    let mut assets = Vec::new();
    for remote in &remotes {
        assets.push(setup.asset(&remote.id).await);
    }
    let stars = async || {
        let sql = "SELECT coalesce((SELECT rating FROM asset_ratings WHERE asset_id = ?1), 0) || ''";
        let mut all = String::new();
        for asset in &assets {
            all += &setup.text(sql, asset).await;
        }
        all
    };
    assert_eq!(stars().await, "42230");

    setup.app.sql("UPDATE asset_ratings SET rating = 1, chosen = 1 WHERE asset_id = ?1", [assets[3].clone()]).await;
    remotes[0].rating = None;
    remotes[1].rating = Some(5);
    remotes[3].rating = Some(4);
    serve(&setup.immich, OWNER, &remotes, 1000).await;
    setup.run().await;

    assert_eq!(stars().await, "05210", "taken away in Immich, given there, and changed in Elea");

    remotes[0].rating = Some(3);
    serve(&setup.immich, OWNER, &remotes, 1000).await;
    setup.run().await;

    assert_eq!(stars().await, "35210", "what the import took away goes on following Immich");
}

#[tokio::test]
async fn stars_taken_away_before_the_import_knew_of_any_stay_away() {
    let setup = setup().await;
    let file = fixtures::picture(setup.dir.path(), "a.jpg", 0);
    fixtures::tag(&file, &["-XMP:Rating=4"]);
    let mut photo = remote(1, &file);
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;
    let asset = setup.asset(&photo.id).await;
    let stars = async || {
        let sql = "SELECT rating || ' ' || chosen || ' ' || coalesce((SELECT rating FROM immich_applied), '-') \
                   FROM asset_ratings WHERE asset_id = ?1";
        setup.text(sql, &asset).await
    };
    assert_eq!(stars().await, "4 0 -", "imported before ratings were, it has only those of its file");

    setup.app.sql("UPDATE asset_ratings SET rating = 0, chosen = 1 WHERE asset_id = ?1", [asset.clone()]).await;
    photo.rating = Some(4);
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;

    assert_eq!(stars().await, "0 1 -");
}

#[tokio::test]
async fn an_elea_value_that_agrees_with_immich_is_the_imports_again() {
    let setup = setup().await;
    let mut photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;
    let asset = setup.asset(&photo.id).await;
    setup.app.sql("UPDATE assets SET favourite = 1 WHERE id = ?1", [asset.clone()]).await;

    photo.favourite = true;
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;
    photo.favourite = false;
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    setup.run().await;

    assert_eq!(setup.fields(&asset).await, "0 0 -");
}

#[tokio::test]
async fn a_live_photo_becomes_one_asset_with_its_video() {
    let setup = setup().await;
    let mut still = remote(1, &fixtures::picture(setup.dir.path(), "IMG_0001.jpg", 0));
    let mut video = remote(2, &fixtures::video(setup.dir.path(), "IMG_0001.mp4"));
    video.visibility = "hidden";
    still.live = Some(video.id.clone());
    serve(&setup.immich, OWNER, &[video.clone(), still.clone()], 1000).await;

    setup.run().await;
    setup.run().await;

    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 1);
    let asset = setup.asset(&still.id).await;
    assert_eq!(
        setup
            .text(
                "SELECT group_concat(role || ':' || original_filename, ' ') FROM \
                 (SELECT role, original_filename FROM resources WHERE asset_id = ?1 ORDER BY role)",
                &asset
            )
            .await,
        "paired_video:IMG_0001.mp4 photo:IMG_0001.jpg"
    );
    assert_eq!(setup.downloads(&video.id).await, 1);
    assert_eq!(setup.counts().await, (0, 1, 0, None), "the hidden video counts with its photo");
}

#[tokio::test]
async fn a_failing_asset_is_recorded_and_tried_again_in_the_next_run() {
    let setup = setup().await;
    let good = remote(1, &fixtures::picture(setup.dir.path(), "good.jpg", 0));
    let mut broken = remote(2, &fixtures::picture(setup.dir.path(), "broken.jpg", 90));
    broken.status = 500;
    let notes = setup.dir.path().join("notes.jpg");
    std::fs::write(&notes, "not a picture").expect("text file");
    let text = remote(3, &notes);
    serve(&setup.immich, OWNER, &[broken.clone(), good.clone(), text.clone()], 1000).await;

    setup.run().await;

    let (imported, skipped, failed, error) = setup.counts().await;
    assert_eq!((imported, skipped, failed), (1, 0, 2));
    assert!(error.is_some_and(|error| error.contains(&text.id)), "names the last asset that failed");
    assert!(setup.text("SELECT error FROM immich_assets WHERE immich_id = ?1", &broken.id).await.contains("500"));

    broken.status = 200;
    serve(&setup.immich, OWNER, &[broken.clone(), good.clone(), text.clone()], 1000).await;
    setup.run().await;

    let (imported, skipped, failed, _) = setup.counts().await;
    assert_eq!((imported, skipped, failed), (1, 1, 1));
    assert_eq!(setup.downloads(&good.id).await, 0, "serving anew forgot the first run's requests");
    assert_eq!(setup.downloads(&broken.id).await, 1);
    assert_eq!(setup.count("SELECT count(*) FROM immich_assets WHERE error IS NULL").await, 2);
}

#[tokio::test]
async fn a_raw_and_a_jpeg_of_one_exposure_become_one_asset() {
    let setup = setup().await;
    let tags = ["-Make=FUJIFILM", "-Model=X-T5", "-DateTimeOriginal=2024:06:10 08:15:30", "-SubSecTimeOriginal=25"];
    let jpeg = fixtures::picture(setup.dir.path(), "DSCF0001.JPG", 0);
    fixtures::tag(&jpeg, &tags);
    let mut jpeg = remote(1, &jpeg);
    let mut raw = remote(2, &fixtures::raw(setup.dir.path(), "DSCF0001.DNG", 0, &tags));
    raw.favourite = true;
    raw.visibility = "archive";
    jpeg.description = Some("Pair");
    serve(&setup.immich, OWNER, &[raw.clone(), jpeg.clone()], 1000).await;
    serve_albums(&setup.immich, &[album(1, "Pairs", &[&raw, &jpeg])]).await;

    setup.run().await;

    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 1);
    assert_eq!(setup.count("SELECT count(*) FROM album_assets").await, 1, "the pair is one entry");
    let asset = setup.asset(&jpeg.id).await;
    assert_eq!(setup.asset(&raw.id).await, asset);
    assert_eq!(
        setup
            .text(
                "SELECT group_concat(role, ' ') FROM (SELECT role FROM resources WHERE asset_id = ?1 ORDER BY role)",
                &asset
            )
            .await,
        "alternate_photo photo"
    );
    assert_eq!(setup.fields(&asset).await, "1 0 Pair", "a favourite if either is, archived only if both are");
}

#[tokio::test]
async fn takes_only_the_accounts_own_assets_and_leaves_locked_ones() {
    let setup = setup().await;
    let mut partners = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    partners.owner = "22222222-2222-4222-8222-222222222222";
    let mut locked = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    locked.visibility = "locked";
    serve(&setup.immich, OWNER, &[partners.clone(), locked.clone()], 1000).await;

    setup.run().await;

    assert_eq!(setup.counts().await, (0, 0, 0, None));
    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 0);
}

#[tokio::test]
async fn a_run_stops_when_the_key_belongs_to_another_account_or_the_address_is_blocked() {
    let setup = setup().await;
    serve(&setup.immich, "33333333-3333-4333-8333-333333333333", &[], 1000).await;

    assert!(run(setup.app.state(), setup.source).await.is_err());
    assert_eq!(
        setup.counts().await,
        (0, 0, 0, Some("the API key belongs to another Immich account than before".to_owned()))
    );

    setup.app.sql("UPDATE immich_sources SET base_url = 'http://169.254.169.254/'", []).await;
    assert!(run(setup.app.state(), setup.source).await.is_err());
    assert_eq!(setup.counts().await.3.as_deref(), Some("the server does not connect to 169.254.169.254"));
    assert!(setup.immich.received_requests().await.is_some_and(|requests| requests.len() == 1), "only users/me");
}

#[tokio::test]
async fn a_deleted_source_ends_its_run_quietly() {
    let setup = setup().await;
    let photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, &[photo], 1000).await;
    setup.app.sql("DELETE FROM immich_sources", []).await;

    setup.run().await;

    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 0);
}

#[test]
fn a_field_is_the_imports_while_it_has_the_value_last_set_or_immichs() {
    let fields = |favourite, caption: Option<&str>| Fields {
        favourite,
        caption: caption.map(str::to_owned),
        ..Fields::default()
    };
    let (current, applied, wanted) =
        (fields(true, Some("Mine")), fields(false, Some("Mine")), fields(false, Some("New")));

    let (next, owned) = merge(&current, &applied, &wanted);

    assert_eq!(next, fields(true, Some("New")), "the favourite was changed in Elea, the caption was not");
    assert_eq!(owned, fields(false, Some("New")));
    let (next, owned) = merge(&fields(true, None), &fields(false, None), &fields(true, None));
    assert_eq!((next, owned), (fields(true, None), fields(true, None)), "agreeing values belong to the import again");
}

#[test]
fn stars_nobody_chose_are_not_stars_taken_away() {
    let stars = |rating| Fields { rating, ..Fields::default() };
    let merged = |current, applied, wanted| {
        let (next, owned) = merge(&stars(current), &stars(applied), &stars(wanted));
        (next.rating, owned.rating)
    };

    assert_eq!(merged(None, None, None), (None, None), "those of the file stay");
    assert_eq!(merged(None, None, Some(4)), (Some(4), Some(4)));
    assert_eq!(merged(Some(4), Some(4), None), (Some(0), Some(0)), "taken away by the import");
    assert_eq!(merged(Some(0), Some(0), Some(5)), (Some(5), Some(5)), "and so still the import's");
    assert_eq!(merged(Some(0), None, Some(4)), (Some(0), None), "taken away in Elea");
    assert_eq!(merged(Some(0), Some(4), Some(5)), (Some(0), Some(4)));
    assert_eq!(merged(Some(3), None, None), (Some(3), None), "chosen in Elea");
}

/// Imports Ben's account that `scripts/test-immich.sh` seeds, with its album, twice.
#[tokio::test]
#[ignore = "needs a throwaway server: mise run test:immich"]
async fn imports_the_seeded_account_of_a_real_immich() {
    let server = std::env::var("ELEA_TEST_IMMICH_SERVER").expect("ELEA_TEST_IMMICH_SERVER");
    let key = std::env::var("ELEA_TEST_IMMICH_IMPORT_KEY").expect("ELEA_TEST_IMMICH_IMPORT_KEY");
    let app = TestApp::new();
    let admin = app.sign_up("admin", true).await;
    let ben = app.sign_up("ben", false).await.id;
    let response = app
        .send(request(Method::POST, "/api/admin/immich-sources").session(&admin).json(&json!({
            "baseUrl": server, "apiKey": key, "userId": ben,
        })))
        .await;
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    let source: Uuid = response.json()["id"].as_str().expect("id").parse().expect("UUID");
    let counts = "SELECT imported || ' ' || skipped || ' ' || failed || ' ' || coalesce(last_error, '-') \
                  FROM immich_sources";

    run(app.state(), source).await.expect("first run");

    assert_eq!(app.query_text(counts).await, "5 0 0 -", "the hidden video counts with its photo");
    assert_eq!(app.query_i64("SELECT run_total FROM immich_sources", []).await, 5, "the hidden video is not counted");
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 4);
    let resources = app
        .query_text(
            "SELECT group_concat(files, ' | ') FROM (SELECT group_concat(role || ':' || original_filename, ' ') AS files \
             FROM (SELECT asset_id, role, original_filename FROM resources ORDER BY asset_id, role, original_filename) \
             GROUP BY asset_id ORDER BY files)",
        )
        .await;
    assert_eq!(
        resources,
        "alternate_photo:DSCF0001.DNG photo:DSCF0001.JPG | paired_video:IMG_0002.MOV photo:IMG_0002.JPG \
         | photo:IMG_0003.JPG | photo:IMG_0004.JPG"
    );
    let fields = app
        .query_text(
            "SELECT group_concat(fields, ' | ') FROM (SELECT r.original_filename || ' ' || a.favourite || ' ' || \
             a.archived || ' ' || coalesce(a.caption, '-') AS fields FROM assets a JOIN resources r \
             ON r.asset_id = a.id AND r.role = 'photo' ORDER BY fields)",
        )
        .await;
    assert_eq!(
        fields,
        "DSCF0001.JPG 0 0 - | IMG_0002.JPG 0 0 - | IMG_0003.JPG 1 0 Snow on the hills | IMG_0004.JPG 0 1 -"
    );

    let albums = "SELECT group_concat(entry, ' | ') FROM (SELECT al.name || ':' || (SELECT group_concat(name, ' ') \
                  FROM (SELECT r.original_filename AS name FROM album_assets e JOIN resources r \
                  ON r.asset_id = e.asset_id AND r.role = 'photo' WHERE e.album_id = al.id ORDER BY name)) AS entry \
                  FROM albums al ORDER BY al.name)";
    assert_eq!(app.query_text(albums).await, "Trip:IMG_0003.JPG IMG_0004.JPG");

    run(app.state(), source).await.expect("second run");

    assert_eq!(app.query_text(counts).await, "0 5 0 -");
    assert_eq!(app.query_i64("SELECT count(*) FROM resources", []).await, 6);
    assert_eq!(app.query_text(albums).await, "Trip:IMG_0003.JPG IMG_0004.JPG");
}

#[tokio::test]
async fn albums_of_the_account_become_albums_of_the_user_and_reruns_add_what_is_new() {
    let setup = setup().await;
    let a = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    let b = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    let c = remote(3, &fixtures::picture(setup.dir.path(), "c.jpg", 180));
    let assets = [a.clone(), b.clone(), c.clone()];
    let mut trip = album(1, "  Trip ", &[&a, &b]);
    let mut shared = album(2, "Partner's", &[&c]);
    shared.owner = "22222222-2222-4222-8222-222222222222";
    serve(&setup.immich, OWNER, &assets, 1000).await;
    serve_albums(&setup.immich, &[trip.clone(), shared.clone()]).await;

    setup.run().await;

    assert_eq!(setup.albums().await, "Trip:a.jpg b.jpg", "only albums the account owns, named as Elea names");
    assert_eq!(setup.counts().await, (3, 0, 0, None));

    trip.assets.push(c.clone());
    serve(&setup.immich, OWNER, &assets, 1000).await;
    serve_albums(&setup.immich, &[trip, shared]).await;
    setup.run().await;

    assert_eq!(setup.albums().await, "Trip:a.jpg b.jpg c.jpg");
    assert_eq!(setup.count("SELECT count(*) FROM albums").await, 1);

    let source = setup.source;
    setup.change(move |tx| crate::db::immich::delete(tx, source).map(drop)).await;
    assert_eq!(setup.albums().await, "Trip:a.jpg b.jpg c.jpg", "deleting the source keeps its albums");
    assert_eq!(setup.count("SELECT count(*) FROM immich_albums").await, 0);
}

#[tokio::test]
async fn an_album_keeps_what_the_user_changed_in_elea() {
    let setup = setup().await;
    let a = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    let b = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    let mut renamed = album(1, "Trip", &[&a, &b]);
    let mut followed = album(2, "Garden", &[&a]);
    serve(&setup.immich, OWNER, &[a.clone(), b.clone()], 1000).await;
    serve_albums(&setup.immich, &[renamed.clone(), followed.clone()]).await;
    setup.run().await;
    let (trip, user, asset) =
        (setup.album(&renamed.id).await, setup.anna.parse().expect("id"), setup.asset(&b.id).await);
    let asset = asset.parse().expect("id");
    setup
        .change(move |tx| {
            crate::db::albums::rename(tx, trip, "Holiday")?;
            let command = Uuid::now_v7();
            crate::db::commands::record(tx, command, user, "removeFromAlbum", "", "", 0)?;
            crate::db::albums::remove(tx, user, command, trip, &[asset], 0)
        })
        .await;

    renamed.name = "Trip 2024";
    followed.name = "Garden 2024";
    serve(&setup.immich, OWNER, &[a.clone(), b.clone()], 1000).await;
    serve_albums(&setup.immich, &[renamed.clone(), followed.clone()]).await;
    setup.run().await;

    assert_eq!(setup.albums().await, "Garden 2024:a.jpg | Holiday:a.jpg");

    setup.change(move |tx| crate::db::albums::rename(tx, trip, "Trip 2025")).await;
    renamed.name = "Trip 2025";
    serve(&setup.immich, OWNER, &[a.clone(), b.clone()], 1000).await;
    serve_albums(&setup.immich, &[renamed.clone(), followed.clone()]).await;
    setup.run().await;
    renamed.name = "Trip 2026";
    serve(&setup.immich, OWNER, &[a.clone(), b.clone()], 1000).await;
    serve_albums(&setup.immich, &[renamed, followed]).await;
    setup.run().await;

    assert_eq!(setup.albums().await, "Garden 2024:a.jpg | Trip 2026:a.jpg", "a name that agrees is the import's again");
}

#[tokio::test]
async fn an_album_deleted_in_elea_is_not_made_again() {
    let setup = setup().await;
    let a = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    let trip = album(1, "Trip", &[&a]);
    serve(&setup.immich, OWNER, std::slice::from_ref(&a), 1000).await;
    serve_albums(&setup.immich, std::slice::from_ref(&trip)).await;
    setup.run().await;
    let album = setup.album(&trip.id).await;
    setup.change(move |tx| crate::db::albums::delete(tx, album, 0)).await;

    setup.run().await;

    assert_eq!(setup.count("SELECT count(*) FROM albums").await, 0);
    assert_eq!(setup.count("SELECT count(*) FROM immich_albums WHERE album_id IS NULL").await, 1);
    assert_eq!(setup.counts().await, (0, 1, 0, None));
}

#[tokio::test]
async fn an_album_that_cannot_be_copied_is_tried_again_in_the_next_run() {
    let setup = setup().await;
    let a = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    let mut broken = album(1, "Trip", &[&a]);
    broken.status = 500;
    let mut unnamed = album(2, " ", &[&a]);
    serve(&setup.immich, OWNER, std::slice::from_ref(&a), 1000).await;
    serve_albums(&setup.immich, &[broken.clone(), unnamed.clone()]).await;

    setup.run().await;

    let (imported, _, failed, error) = setup.counts().await;
    assert_eq!((imported, failed), (1, 0), "albums count no assets");
    let error = error.expect("an error");
    assert!(error.starts_with(&format!("album {}: ", unnamed.id)), "{error}");
    assert_eq!(setup.albums().await, "");

    broken.status = 200;
    unnamed.name = "Garden";
    serve(&setup.immich, OWNER, std::slice::from_ref(&a), 1000).await;
    serve_albums(&setup.immich, &[broken, unnamed]).await;
    setup.run().await;

    assert_eq!(setup.albums().await, "Garden:a.jpg | Trip:a.jpg");
    assert_eq!(setup.counts().await, (0, 1, 0, None));
}

#[tokio::test]
async fn a_failing_album_list_leaves_the_assets_imported() {
    let setup = setup().await;
    let a = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, std::slice::from_ref(&a), 1000).await;
    Mock::given(method("GET"))
        .and(path("/api/albums"))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(&setup.immich)
        .await;

    setup.run().await;

    let (imported, _, _, error) = setup.counts().await;
    assert_eq!(imported, 1);
    assert!(error.expect("an error").starts_with("albums: "));
}

#[tokio::test]
async fn progress_is_kept_after_each_asset_and_a_stop_ends_the_run_before_the_next() {
    let setup = setup().await;
    let first = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    let second = remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 90));
    let third = remote(3, &fixtures::picture(setup.dir.path(), "c.jpg", 180));
    serve(&setup.immich, OWNER, &[first, second.clone(), third.clone()], 1000).await;
    let (ask, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (answer, answers) = std::sync::mpsc::channel::<()>();
    let answers = std::sync::Mutex::new(answers);
    // Holds up the whole mock server, which nobody else asks for anything meanwhile.
    let download = move |_: &Request| {
        ask.send(()).expect("the test listens");
        answers.lock().expect("lock").recv().expect("told to answer");
        ResponseTemplate::new(200).set_body_bytes(second.bytes.clone())
    };
    Mock::given(method("GET"))
        .and(path(format!("/api/assets/{}/original", second.id)))
        .respond_with(download)
        .with_priority(1)
        .mount(&setup.immich)
        .await;
    let (state, source) = (setup.app.state().clone(), setup.source);
    let running = tokio::spawn(async move { run(&state, source).await });

    asked.recv().await.expect("the second asset is downloading");
    let progress = "SELECT count(*) FROM immich_sources WHERE imported = 1 AND run_finished_at IS NULL";
    assert_eq!(setup.count(progress).await, 1, "the first asset shows while the second downloads");
    setup.change(move |tx| crate::db::immich::set_stop_requested(tx, source, true).map(drop)).await;
    answer.send(()).expect("the download waits");
    running.await.expect("the run task").expect("a stopped run is no failure");

    assert_eq!(setup.counts().await, (2, 0, 0, None), "the asset it was on went in");
    assert_eq!(setup.total_and_stopped().await, (Some(3), true));
    assert_eq!(setup.downloads(&third.id).await, 0);
    assert_eq!(setup.count("SELECT stop_requested FROM immich_sources").await, 0, "the request is used up");

    setup.run().await;

    assert_eq!(setup.counts().await, (1, 2, 0, None), "the next run goes on where it stopped");
    assert_eq!(setup.total_and_stopped().await, (Some(3), false));
}

#[tokio::test]
async fn a_stop_asked_for_before_the_first_asset_imports_nothing() {
    let setup = setup().await;
    let photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, std::slice::from_ref(&photo), 1000).await;
    let source = setup.source;
    setup.change(move |tx| crate::db::immich::set_stop_requested(tx, source, true).map(drop)).await;

    setup.run().await;

    assert_eq!(setup.counts().await, (0, 0, 0, None));
    assert_eq!(setup.total_and_stopped().await, (Some(1), true));
    assert_eq!(setup.downloads(&photo.id).await, 0);
}

#[tokio::test]
async fn without_a_total_from_immich_the_run_goes_on() {
    let setup = setup().await;
    let photo = remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 0));
    serve(&setup.immich, OWNER, &[photo], 1000).await;
    Mock::given(path("/api/assets/statistics"))
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .mount(&setup.immich)
        .await;

    setup.run().await;

    assert_eq!(setup.counts().await, (1, 0, 0, None));
    assert_eq!(setup.total_and_stopped().await, (None, false));
}

#[tokio::test]
async fn a_run_stops_at_the_first_asset_without_space_and_the_next_one_goes_on() {
    let free = Arc::new(AtomicU64::new(1 << 40));
    let setup = setup_on(TestApp::with_free_space(Arc::clone(&free))).await;
    let assets: Vec<_> =
        (1..=3).map(|n| remote(n, &fixtures::picture(setup.dir.path(), &format!("{n}.jpg"), n.into()))).collect();
    serve(&setup.immich, OWNER, &assets, 1000).await;
    free.store(0, Ordering::SeqCst);

    let stopped = run(setup.app.state(), setup.source).await;

    assert!(stopped.is_err());
    let (imported, skipped, failed, error) = setup.counts().await;
    assert_eq!((imported, skipped, failed), (0, 0, 0), "no asset is to blame");
    assert_eq!(error.as_deref(), Some("too little space is left on the server's disk"));

    free.store(1 << 40, Ordering::SeqCst);
    setup.run().await;
    assert_eq!(setup.counts().await, (3, 0, 0, None));
}

#[tokio::test]
async fn a_photo_the_user_deleted_for_good_does_not_come_back_from_immich() {
    let setup = setup().await;
    let photo = fixtures::picture(setup.dir.path(), "deleted.jpg", 1);
    let cookie = setup.app.sign_in("anna", PASSWORD).await.session_cookie().expect("a cookie");
    let anna = Session { id: setup.anna.clone(), cookie };
    let asset = setup.app.upload(&anna, "photo", &photo).await;
    for kind in ["trash", "deletePermanently"] {
        let response = command(&setup.app, &anna, &json!({ "type": kind, "assetIds": [asset] })).await;
        assert_eq!(response.status, StatusCode::OK);
    }
    serve(&setup.immich, OWNER, &[remote(1, &photo)], 1000).await;

    setup.run().await;
    assert_eq!(setup.counts().await, (0, 1, 0, None));
    setup.run().await;

    assert_eq!(setup.counts().await, (0, 1, 0, None), "and is not fetched again");
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM assets", []).await, 0);
}

#[tokio::test]
async fn a_run_that_loses_the_originals_begins_again_unless_an_admin_stops_it() {
    let (app, nas) = TestApp::with_nas(UNNOTICED);
    let setup = setup_on(app).await;
    let assets = [
        remote(1, &fixtures::picture(setup.dir.path(), "a.jpg", 1)),
        remote(2, &fixtures::picture(setup.dir.path(), "b.jpg", 2)),
    ];
    serve(&setup.immich, OWNER, &assets, 1000).await;
    let state = setup.app.state();
    nas.unmount();

    for _ in 0..2 {
        let error = run_now(state, crate::immich::job(setup.source)).await.expect_err("it waits");
        assert!(is_away(&*error), "{error}");
    }
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM immich_assets", []).await, 0, "none is noted as failed");
    assert_eq!(setup.app.query_i64("SELECT count(*) FROM immich_sources WHERE run_finished_at IS NULL", []).await, 1);

    setup.app.sql("UPDATE immich_sources SET stop_requested = 1", []).await;
    nas.mount().await;
    setup.run().await;
    assert_eq!((setup.counts().await, setup.total_and_stopped().await.1), ((0, 0, 0, None), true));

    setup.run().await;
    assert_eq!(setup.counts().await, (2, 0, 0, None));
}
