//! Runs of the import against a mock Immich that serves real files.

use std::path::Path;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{Fields, merge, run};
use crate::testing::{TestApp, fixtures, request};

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
            "width": null, "height": null, "exifInfo": { "description": self.description.unwrap_or_default() },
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

struct Setup {
    app: TestApp,
    immich: MockServer,
    anna: String,
    source: Uuid,
    dir: tempfile::TempDir,
}

/// Anna with an import source for an Immich account that has no assets yet.
async fn setup() -> Setup {
    let app = TestApp::new();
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

    setup.run().await;

    assert_eq!(setup.count("SELECT count(*) FROM assets").await, 1);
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
    let fields =
        |favourite, caption: Option<&str>| Fields { favourite, archived: false, caption: caption.map(str::to_owned) };
    let (current, applied, wanted) =
        (fields(true, Some("Mine")), fields(false, Some("Mine")), fields(false, Some("New")));

    let (next, owned) = merge(&current, &applied, &wanted);

    assert_eq!(next, fields(true, Some("New")), "the favourite was changed in Elea, the caption was not");
    assert_eq!(owned, fields(false, Some("New")));
    let (next, owned) = merge(&fields(true, None), &fields(false, None), &fields(true, None));
    assert_eq!((next, owned), (fields(true, None), fields(true, None)), "agreeing values belong to the import again");
}

/// Imports Ben's account that `scripts/test-immich.sh` seeds, twice.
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

    run(app.state(), source).await.expect("second run");

    assert_eq!(app.query_text(counts).await, "0 5 0 -");
    assert_eq!(app.query_i64("SELECT count(*) FROM resources", []).await, 6);
}
