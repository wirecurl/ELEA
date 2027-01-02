//! Exports of libraries with real files: names, folders, sidecars, reruns and the files the export must not touch.

use std::collections::BTreeSet;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};
use elea_media::{Gps, Metadata};
use elea_protocol::{ResourceRole, SubjectKind};
use jiff::tz::Offset;
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::{ExportError, Library, Summary, Target, export};
use crate::api::{colours, command};
use crate::db;
use crate::db::resources::ResourceFacts;
use crate::derived::Derived;
use crate::error::Error;
use crate::jobs::{CutVideo, DrawEdit, Job, run_now};
use crate::space::{Room, Space};
use crate::storage::{Sha256, Storage};
use crate::testing::{Session, TestApp, fixtures, media, request};

struct Household {
    app: TestApp,
    anna: Session,
    bob: Session,
    media: TempDir,
    target: TempDir,
}

async fn household() -> Household {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let bob = app.sign_up("bob", false).await;
    let media = tempfile::tempdir().expect("temporary directory");
    let target = tempfile::tempdir().expect("temporary directory");
    Household { app, anna, bob, media, target }
}

impl Household {
    /// A photo taken at `taken` (`YYYY:MM:DD hh:mm:ss`), or one without a capture time.
    async fn photo(&self, user: &Session, seed: u32, name: &str, taken: Option<&str>) -> Uuid {
        let file = fixtures::picture(self.media.path(), &format!("{seed}.jpg"), seed);
        if let Some(taken) = taken {
            fixtures::tag(&file, &[&format!("-DateTimeOriginal={taken}")]);
        }
        self.app.ingest(&user.id, &file, ResourceRole::Photo, name).await
    }

    async fn export(&self, library: &str) -> Result<Summary, ExportError> {
        self.export_with(library, false).await
    }

    async fn export_with(&self, library: &str, link: bool) -> Result<Summary, ExportError> {
        export(
            self.app.store(),
            self.app.state().storage().clone(),
            self.app.state().derived().clone(),
            media(),
            library.parse().expect("a library"),
            Target { dir: self.target.path(), link },
            self.app.state().space().clone(),
        )
        .await
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.target.path().join(relative)
    }

    fn sidecar(&self, relative: &str) -> Value {
        serde_json::from_slice(&std::fs::read(self.path(relative)).expect("sidecar")).expect("JSON")
    }

    /// The bytes of an asset's first resource as stored.
    async fn original(&self, asset: Uuid) -> Vec<u8> {
        let sha: String = self
            .app
            .store()
            .read(move |conn| {
                Ok::<_, Error>(conn.query_row(
                    "SELECT blob_sha256 FROM resources WHERE asset_id = ?1 ORDER BY id",
                    [asset.to_string()],
                    |row| row.get(0),
                )?)
            })
            .await
            .expect("hash");
        std::fs::read(self.app.state().storage().original_path(sha.parse().expect("hash"))).expect("original")
    }

    fn read(&self, relative: &str) -> Vec<u8> {
        std::fs::read(self.path(relative)).expect("a file")
    }

    /// Turns Anna's photo once more, without drawing it.
    async fn turn(&self, asset: Uuid) {
        let turn = json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 });
        assert_eq!(command(&self.app, &self.anna, &turn).await.status, StatusCode::OK);
    }

    /// Draws the edit of the photo and returns the picture.
    async fn draw(&self, asset: Uuid) -> Vec<u8> {
        run_now(self.app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
        std::fs::read(self.drawn(asset).await).expect("a picture")
    }

    /// Where the picture of the photo's edit is.
    async fn drawn(&self, asset: Uuid) -> PathBuf {
        let read = self.app.store().read(move |conn| Ok::<_, Error>(db::edits::rendering(conn, asset)?)).await;
        self.app.state().derived().edited_path(asset, read.expect("read").expect("drawn").id, None)
    }

    /// An album of `user` holding `assets`.
    async fn album(&self, user: &Session, name: &'static str, assets: &[Uuid]) {
        let (album, user, assets) = (Uuid::now_v7(), user.id.clone(), assets.to_vec());
        self.app
            .store()
            .write(move |tx| {
                tx.execute(
                    "INSERT INTO albums (id, user_id, name, created_at, seq) VALUES (?1, ?2, ?3, 0, 0)",
                    (album.to_string(), &user, name),
                )?;
                for asset in assets {
                    tx.execute(
                        "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
                           VALUES (?1, ?2, 0, ?3, 1, 0)",
                        (album.to_string(), asset.to_string(), &user),
                    )?;
                }
                Ok::<_, Error>(())
            })
            .await
            .expect("album");
    }

    /// Adds a file to an asset as another resource.
    async fn add_resource(&self, asset: Uuid, bytes: &'static [u8], role: ResourceRole, name: &str) {
        let staged = self.app.state().storage().stage(bytes, u64::MAX).await.expect("stage");
        let placed = self.app.state().storage().place(staged).await.expect("place");
        let facts = ResourceFacts {
            role,
            original_filename: Some(name.to_owned()),
            client_created_at: None,
            camera_report: None,
            media: None,
            sidecar: None,
        };
        self.app
            .store()
            .write(move |tx| {
                db::assets::insert_blob(tx, placed.sha256, placed.size, 0)?;
                db::resources::insert(tx, asset, placed.sha256, &facts, role, 0)?;
                Ok::<_, Error>(())
            })
            .await
            .expect("resource");
    }
}

/// Every file below `dir`, relative, except the manifest.
fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.retain(|name| name != ".elea-export.json");
    found.sort();
    found
}

fn walk(root: &Path, dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("read") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            walk(root, &path, found);
        } else {
            found.push(path.strip_prefix(root).expect("below the root").to_string_lossy().into_owned());
        }
    }
}

/// Whether `exported` is the drawn picture `drawn`, with more metadata or without.
fn is_picture(exported: &[u8], drawn: &[u8]) -> bool {
    const START: [u8; 2] = [0xff, 0xd8];
    exported.starts_with(&START) && drawn.strip_prefix(&START).is_some_and(|rest| exported.ends_with(rest))
}

fn modified(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path).expect("metadata").modified().expect("mtime")
}

#[tokio::test]
async fn writes_months_with_original_names_and_a_sidecar_per_asset() {
    let house = household().await;
    let file = fixtures::picture(house.media.path(), "tagged.jpg", 1);
    fixtures::tag(
        &file,
        &[
            "-DateTimeOriginal=2024:06:10 08:15:30",
            "-OffsetTimeOriginal=+02:00",
            "-Make=Apple",
            "-Model=iPhone 16",
            "-LensModel=Main Camera",
            "-GPSLatitude=48.1374",
            "-GPSLatitudeRef=N",
            "-GPSLongitude=11.5755",
            "-GPSLongitudeRef=E",
            "-XMP:Rating=4",
            "-XMP:Subject=See",
            "-XMP:Subject=Ausflug",
        ],
    );
    let first = house.app.ingest(&house.anna.id, &file, ResourceRole::Photo, "IMG_0001.JPG").await;
    let second = house.photo(&house.anna, 2, "img_0001.jpg", Some("2024:06:20 10:00:00")).await;
    let undated = house.photo(&house.anna, 3, "IMG_0003.JPG", None).await;
    house.app.sql("UPDATE assets SET favourite = 1, caption = 'Am See' WHERE id = ?1", [first.to_string()]).await;
    house
        .app
        .sql(
            "UPDATE assets SET latitude = 46.2, longitude = 6.15, location_fixed = 1 WHERE id = ?1",
            [second.to_string()],
        )
        .await;
    house.photo(&house.bob, 4, "BOB.JPG", Some("2024:06:10 09:00:00")).await;
    house.album(&house.anna, "Zoo", &[first]).await;
    house.album(&house.anna, "Am See 2024", &[first, second]).await;
    house.album(&house.anna, "Empty", &[]).await;
    house.album(&house.bob, "Bob's", &[first]).await;

    let summary = house.export("personal:anna").await.expect("export");

    assert_eq!(
        files(house.target.path()),
        [
            "2024/06/IMG_0001.JPG",
            "2024/06/IMG_0001.JPG.json",
            "2024/06/img_0001 (2).jpg",
            "2024/06/img_0001 (2).jpg.json",
            "undated/IMG_0003.JPG",
            "undated/IMG_0003.JPG.json",
        ]
    );
    assert_eq!((summary.assets, summary.copied, summary.unchanged, summary.left), (3, 3, 0, 0));
    assert_eq!(std::fs::read(house.path("2024/06/IMG_0001.JPG")).expect("copy"), house.original(first).await);
    assert_eq!(std::fs::read(house.path("2024/06/img_0001 (2).jpg")).expect("copy"), house.original(second).await);
    assert_eq!(std::fs::read(house.path("undated/IMG_0003.JPG")).expect("copy"), house.original(undated).await);

    let mut sidecar = house.sidecar("2024/06/IMG_0001.JPG.json");
    let location = sidecar["location"].take();
    let near = |value: &Value, expected: f64| value.as_f64().is_some_and(|value| (value - expected).abs() < 1e-6);
    assert!(near(&location["latitude"], 48.1374) && near(&location["longitude"], 11.5755), "{location}");
    let bytes = house.original(first).await;
    assert_eq!(
        sidecar,
        json!({
            "assetId": first,
            "kind": "image",
            "capture": { "local": "2024-06-10T08:15:30", "offset": "+02:00", "source": "offset" },
            "caption": "Am See",
            "favourite": true,
            "rating": 4,
            "keywords": ["Ausflug", "See"],
            "archived": false,
            "albums": ["Am See 2024", "Zoo"],
            "location": null,
            "camera": { "make": "Apple", "model": "iPhone 16", "lens": "Main Camera" },
            "captureCorrected": false,
            "locationCorrected": false,
            "people": [],
            "contributor": { "username": "anna", "name": "anna" },
            "resources": [{
                "file": "IMG_0001.JPG",
                "role": "photo",
                "originalFilename": "IMG_0001.JPG",
                "mimeType": "image/jpeg",
                "size": bytes.len(),
                "sha256": Sha256::of(&bytes).to_string(),
            }],
        })
    );
    let merged = house.sidecar("2024/06/img_0001 (2).jpg.json");
    assert_eq!(merged["albums"], json!(["Am See 2024"]));
    let location = &merged["location"];
    assert!(near(&location["latitude"], 46.2) && near(&location["longitude"], 6.15), "a location a merge took over");
    let undated = house.sidecar("undated/IMG_0003.JPG.json");
    assert_eq!(undated["albums"], json!([]));
    assert_eq!((&undated["rating"], &undated["keywords"]), (&Value::Null, &json!([])));
    assert_eq!(
        (&undated["capture"], &undated["location"], &undated["camera"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
}

#[tokio::test]
async fn the_files_of_an_asset_sit_together_and_odd_names_are_made_safe() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0005.JPG", Some("2023:12:31 23:59:59")).await;
    house.add_resource(asset, b"an edit", ResourceRole::FullSizePhoto, "IMG_0005.JPG").await;
    house.add_resource(asset, b"adjustments", ResourceRole::AdjustmentData, "Adjustments.plist").await;
    let odd = house.photo(&house.anna, 2, "x.jpg", Some("2023:12:01 00:00:00")).await;
    house
        .app
        .sql("UPDATE resources SET original_filename = '../../CON.jpg' WHERE asset_id = ?1", [odd.to_string()])
        .await;
    let nameless = house.photo(&house.anna, 3, "y.jpg", Some("2023:12:02 10:20:30")).await;
    house
        .app
        .sql("UPDATE resources SET original_filename = char(1) || '..' WHERE asset_id = ?1", [nameless.to_string()])
        .await;
    let long = house.photo(&house.anna, 4, "z.jpg", Some("2023:12:03 00:00:00")).await;
    let long_name = format!("{}.jpg", "ö".repeat(200));
    house
        .app
        .sql("UPDATE resources SET original_filename = ?1 WHERE asset_id = ?2", [long_name, long.to_string()])
        .await;

    house.export("personal:anna").await.expect("export");

    let long_file = format!("2023/12/{}.jpg", "ö".repeat(98));
    assert_eq!(
        files(house.target.path()),
        [
            "2023/12/20231202_102030.jpg".to_owned(),
            "2023/12/20231202_102030.jpg.json".to_owned(),
            "2023/12/Adjustments.plist".to_owned(),
            "2023/12/IMG_0005-full_size_photo.JPG".to_owned(),
            "2023/12/IMG_0005.JPG".to_owned(),
            "2023/12/IMG_0005.JPG.json".to_owned(),
            "2023/12/_CON.jpg".to_owned(),
            "2023/12/_CON.jpg.json".to_owned(),
            long_file.clone(),
            format!("{long_file}.json"),
        ]
    );
    assert!(Path::new(&long_file).file_name().expect("name").len() <= 200);
    assert_eq!(std::fs::read(house.path("2023/12/IMG_0005-full_size_photo.JPG")).expect("edit"), b"an edit");
    let files: Vec<Value> = house.sidecar("2023/12/IMG_0005.JPG.json")["resources"]
        .as_array()
        .expect("resources")
        .iter()
        .map(|resource| json!([resource["file"], resource["role"]]))
        .collect();
    assert_eq!(
        files,
        [
            json!(["IMG_0005.JPG", "photo"]),
            json!(["IMG_0005-full_size_photo.JPG", "fullSizePhoto"]),
            json!(["Adjustments.plist", "adjustmentData"]),
        ]
    );
}

#[tokio::test]
async fn of_several_sidecars_the_newest_keeps_its_name() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_1.JPG", Some("2024:06:01 10:00:00")).await;
    let written = |year: u32| fixtures::xmp(&format!("<xmp:MetadataDate>{year}-01-01T00:00:00Z</xmp:MetadataDate>"));
    for year in [2024, 2025, 2023] {
        house.app.sidecar(&house.anna.id, asset, &written(year)).await;
    }

    house.export("personal:anna").await.expect("export");

    let names = ["IMG_1.xmp", "IMG_1-sidecar.xmp", "IMG_1-sidecar-3.xmp"];
    let exported = names.map(|name| std::fs::read_to_string(house.path(&format!("2024/06/{name}"))).expect(name));
    assert_eq!(exported, [written(2025), written(2024), written(2023)], "as they came, to the byte");

    // One that came since gets that name in a rerun, and everything stays together.
    house.app.sidecar(&house.anna.id, asset, &written(2026)).await;
    house.export("personal:anna").await.expect("export");
    let names = ["IMG_1 (2).xmp", "IMG_1-sidecar (2).xmp", "IMG_1-sidecar-3 (2).xmp", "IMG_1-sidecar-4 (2).xmp"];
    let exported = names.map(|name| std::fs::read_to_string(house.path(&format!("2024/06/{name}"))).expect(name));
    assert_eq!(exported, [2026, 2025, 2024, 2023].map(written));
    let mut left = files(&house.path("2024/06"));
    left.retain(|name| !name.contains(".xmp"));
    assert_eq!(left, ["IMG_1 (2).JPG", "IMG_1 (2).JPG.json"]);
}

#[tokio::test]
async fn a_rerun_changes_nothing_and_later_assets_get_new_names() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.photo(&house.anna, 2, "IMG_0001.JPG", Some("2024:06:11 08:00:00")).await;
    house.export("personal:anna").await.expect("export");
    let before = files(house.target.path());
    let times: Vec<_> = before.iter().map(|name| modified(&house.path(name))).collect();

    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.copied, again.unchanged, again.moved), (0, 2, 0));
    assert_eq!(files(house.target.path()), before);
    assert_eq!(before.iter().map(|name| modified(&house.path(name))).collect::<Vec<_>>(), times);

    house.photo(&house.anna, 3, "IMG_0001.JPG", Some("2024:06:01 08:00:00")).await;
    let third = house.export("personal:anna").await.expect("a third time");

    assert_eq!((third.copied, third.unchanged), (1, 2));
    let mut expected = before;
    expected.extend(["2024/06/IMG_0001 (3).JPG".to_owned(), "2024/06/IMG_0001 (3).JPG.json".to_owned()]);
    expected.sort();
    assert_eq!(files(house.target.path()), expected);
}

#[tokio::test]
async fn without_its_manifest_an_export_takes_over_the_files_in_place() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.photo(&house.anna, 2, "IMG_0001.JPG", Some("2024:06:11 08:00:00")).await;
    house.export("personal:anna").await.expect("export");
    let before = files(house.target.path());
    std::fs::remove_file(house.path(".elea-export.json")).expect("lose the manifest");

    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.copied, again.unchanged), (0, 2));
    assert_eq!(files(house.target.path()), before);
}

#[tokio::test]
async fn an_export_removes_what_a_crash_left_and_nothing_of_the_user() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.export("personal:anna").await.expect("export");
    let (month, mine) = (house.path("2024/06"), house.media.path().join("mine"));
    for dir in [&mine, &month.join(".elea-mine"), &month.join(".elea-export-a1B2c3-d4E5f6")] {
        std::fs::create_dir_all(dir).expect("directory");
        std::fs::write(dir.join("picture.jpg"), "a picture").expect("written");
    }
    std::fs::write(month.join(".elea-export-a1B2c3"), "half a copy").expect("a copy");
    std::fs::write(month.join(".elea-export.json"), "mine").expect("written");
    for link in [".elea-export-link", ".elea-export-a1B2c3-d4E5f6/link"] {
        std::os::unix::fs::symlink(&mine, month.join(link)).expect("linked");
    }

    house.export("personal:anna").await.expect("again");

    let mut left: Vec<_> = std::fs::read_dir(&month)
        .expect("a directory")
        .map(|entry| entry.expect("an entry").file_name().into_string().expect("text"))
        .collect();
    left.sort();
    assert_eq!(left, [".elea-export.json", ".elea-mine", "IMG_0001.JPG", "IMG_0001.JPG.json"]);
    for kept in [mine, month.join(".elea-mine")] {
        assert_eq!(std::fs::read(kept.join("picture.jpg")).expect("kept"), b"a picture");
    }
}

#[tokio::test]
async fn never_overwrites_a_file_it_did_not_write() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    std::fs::create_dir_all(house.path("2024/06")).expect("directory");
    std::fs::write(house.path("2024/06/IMG_0001.JPG"), "mine").expect("a file of the user's");
    std::fs::write(house.path("2024/06/img_0001 (2).jpg.JSON"), "mine too").expect("another, in other case");

    house.export("personal:anna").await.expect("export");

    assert_eq!(std::fs::read(house.path("2024/06/IMG_0001.JPG")).expect("kept"), b"mine");
    assert_eq!(std::fs::read(house.path("2024/06/img_0001 (2).jpg.JSON")).expect("kept"), b"mine too");
    assert_eq!(std::fs::read(house.path("2024/06/IMG_0001 (3).JPG")).expect("the export"), house.original(asset).await);
    assert!(house.path("2024/06/IMG_0001 (3).JPG.json").is_file());
}

#[tokio::test]
async fn moves_the_files_of_an_asset_whose_month_changed() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.export("personal:anna").await.expect("export");

    house
        .app
        .sql("UPDATE assets SET captured_local = captured_local + 40 * 86400 WHERE id = ?1", [asset.to_string()])
        .await;
    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.moved, again.copied), (1, 0));
    assert_eq!(files(house.target.path()), ["2024/07/IMG_0001.JPG", "2024/07/IMG_0001.JPG.json"]);
    assert_eq!(house.sidecar("2024/07/IMG_0001.JPG.json")["capture"]["local"], "2024-07-20T08:00:00");
}

#[tokio::test]
async fn a_corrected_asset_moves_and_its_sidecar_says_the_corrected_values_while_the_file_stays_as_it_is() {
    let house = household().await;
    let file = fixtures::picture(house.media.path(), "scan.jpg", 1);
    fixtures::tag(
        &file,
        &["-DateTimeOriginal=2024:06:10 08:15:30", "-GPSLatitude=48.1", "-GPSLatitudeRef=N", "-GPSLongitude=11.5"],
    );
    let asset = house.app.ingest(&house.anna.id, &file, ResourceRole::Photo, "SCAN.JPG").await;
    house.export("personal:anna").await.expect("export");
    let original = house.original(asset).await;

    let change = json!({
        "type": "setCaptureTime", "assetIds": [asset], "local": "1984-02-29T18:30:00.000000000", "offsetSeconds": 3600,
    });
    command(&house.app, &house.anna, &change).await;
    command(&house.app, &house.anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;
    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.moved, again.copied), (1, 0));
    assert_eq!(files(house.target.path()), ["1984/02/SCAN.JPG", "1984/02/SCAN.JPG.json"]);
    let sidecar = house.sidecar("1984/02/SCAN.JPG.json");
    assert_eq!(sidecar["capture"], json!({ "local": "1984-02-29T18:30:00", "offset": "+01:00", "source": "offset" }));
    assert_eq!(sidecar["location"], json!(null));
    assert_eq!(std::fs::read(house.path("1984/02/SCAN.JPG")).expect("copy"), original);
    assert_eq!(house.original(asset).await, original);
}

#[tokio::test]
async fn files_of_assets_that_went_to_the_trash_stay() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.photo(&house.anna, 2, "IMG_0002.JPG", Some("2024:06:10 09:00:00")).await;
    house.export("personal:anna").await.expect("export");
    let before = files(house.target.path());

    house
        .app
        .sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", [asset.to_string()])
        .await;
    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.assets, again.left, again.unchanged), (1, 1, 1));
    assert_eq!(files(house.target.path()), before);
}

#[tokio::test]
async fn a_trashed_asset_is_not_exported() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house
        .app
        .sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", [asset.to_string()])
        .await;

    let summary = house.export("personal:anna").await.expect("export");

    assert_eq!(summary.assets, 0);
    assert_eq!(files(house.target.path()), Vec::<String>::new());
}

#[tokio::test]
async fn an_export_by_the_owner_of_the_server_holds_what_its_users_hide() {
    let house = household().await;
    let photo = house.photo(&house.anna, 1, "a.jpg", Some("2024:05:01 10:00:00")).await;
    let hide = json!({ "type": "hide", "assetIds": [photo] });
    assert_eq!(command(&house.app, &house.anna, &hide).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("exported");

    assert_eq!(files(house.target.path()), ["2024/05/a.jpg", "2024/05/a.jpg.json"]);
}

#[tokio::test]
async fn links_to_the_originals_and_makes_them_read_only() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.turn(asset).await;
    house.draw(asset).await;
    // Hard links need the same file system: the target goes inside the test's own directory.
    let config = house.app.state().config();
    let target = config.data_dir.join("../export");
    let space = house.app.state().space().clone();

    let library = "personal:anna".parse().expect("library");
    let to = Target { dir: &target, link: true };
    let (storage, derived) = (house.app.state().storage().clone(), Derived::at(&config.derived_dir));
    let summary = export(house.app.store(), storage, derived, media(), library, to, space).await.expect("export");

    assert_eq!((summary.linked, summary.copied, summary.copied_instead_of_linked), (1, 1, false));
    let picture = std::fs::metadata(target.join("2024/06/IMG_0001.edited.jpg")).expect("picture");
    assert_eq!(picture.nlink(), 1, "the server removes its own once the edit changes");
    let sha = Sha256::of(&house.original(asset).await);
    let original = std::fs::metadata(house.app.state().storage().original_path(sha)).expect("original");
    let linked = std::fs::metadata(target.join("2024/06/IMG_0001.JPG")).expect("link");
    assert_eq!(linked.ino(), original.ino());
    assert_eq!(original.permissions().mode() & 0o777, 0o444);
}

#[tokio::test]
async fn reports_a_missing_original_and_exports_the_rest() {
    let house = household().await;
    let gone = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    house.photo(&house.anna, 2, "IMG_0002.JPG", Some("2024:06:10 09:00:00")).await;
    let bytes = house.original(gone).await;
    let original = house.app.state().storage().original_path(Sha256::of(&bytes));
    std::fs::rename(&original, house.media.path().join("away")).expect("move away");

    let summary = house.export("personal:anna").await.expect("export");

    assert_eq!(summary.missing, [(gone, Sha256::of(&bytes))]);
    assert_eq!(
        files(house.target.path()),
        ["2024/06/IMG_0001.JPG.json", "2024/06/IMG_0002.JPG", "2024/06/IMG_0002.JPG.json"]
    );

    std::fs::rename(house.media.path().join("away"), &original).expect("bring back");
    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.copied, again.unchanged, again.missing.len()), (1, 1, 0));
    assert!(house.path("2024/06/IMG_0001.JPG").is_file());
}

#[tokio::test]
async fn exports_the_shared_library() {
    let house = household().await;
    let shared = house.photo(&house.anna, 1, "SHARED.JPG", Some("2024:06:10 08:00:00")).await;
    house.photo(&house.anna, 2, "MINE.JPG", Some("2024:06:10 09:00:00")).await;
    let created = house
        .app
        .send(request(Method::POST, "/api/libraries/shared").session(&house.anna).json(&json!({ "name": "Family" })))
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let moved = house
        .app
        .send(
            request(Method::POST, "/api/assets/move")
                .session(&house.anna)
                .json(&json!({ "assetIds": [shared], "target": "shared" })),
        )
        .await;
    assert_eq!(moved.status, StatusCode::NO_CONTENT, "{:?}", moved.body);
    house.album(&house.anna, "Private", &[shared]).await;

    house.export("shared").await.expect("export");

    assert_eq!(files(house.target.path()), ["2024/06/SHARED.JPG", "2024/06/SHARED.JPG.json"]);
    assert_eq!(house.sidecar("2024/06/SHARED.JPG.json")["albums"], json!([]), "albums are private to their user");
}

#[tokio::test]
async fn a_member_finds_the_albums_shared_with_them_beside_their_photos_and_no_others() {
    let house = household().await;
    let bobs = house.photo(&house.bob, 0, "A.JPG", Some("2024:06:01 12:00:00")).await;
    house.album(&house.anna, "Trip", &[bobs]).await;
    house.album(&house.anna, "Left", &[bobs]).await;
    house
        .app
        .sql(
            "INSERT INTO album_members (album_id, user_id, role, added_at) \
             SELECT id, ?1, 'viewer', 0 FROM albums WHERE name = 'Trip'",
            [house.bob.id.clone()],
        )
        .await;

    house.export("personal:bob").await.expect("export");

    assert_eq!(house.sidecar("2024/06/A.JPG.json")["albums"], json!(["Trip"]));
}

#[tokio::test]
async fn smart_albums_are_named_beside_what_they_show() {
    let house = household().await;
    let june = house.photo(&house.anna, 0, "A.JPG", Some("2024:06:01 12:00:00")).await;
    house.photo(&house.anna, 1, "B.JPG", Some("2023:06:01 12:00:00")).await;
    house.album(&house.anna, "Trip", &[june]).await;
    let create = json!({ "type": "createSmartAlbum", "albumId": Uuid::now_v7(), "name": "In 2024",
        "rule": { "version": 1, "scope": "all", "time": { "type": "year", "year": 2024 } } });
    assert_eq!(command(&house.app, &house.anna, &create).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("export");
    assert_eq!(house.sidecar("2024/06/A.JPG.json")["albums"], json!(["In 2024", "Trip"]));
    assert_eq!(house.sidecar("2023/06/B.JPG.json")["albums"], json!([]));
}

#[tokio::test]
async fn a_smart_album_shared_with_a_member_names_only_what_it_shows() {
    let house = household().await;
    house.photo(&house.bob, 0, "A.JPG", Some("2024:06:01 12:00:00")).await;
    let album = Uuid::now_v7();
    let create = json!({ "type": "createSmartAlbum", "albumId": album, "name": "In 2024",
        "rule": { "version": 1, "scope": "all", "time": { "type": "year", "year": 2024 } } });
    assert_eq!(command(&house.app, &house.anna, &create).await.status, StatusCode::OK);
    house
        .app
        .sql(
            "INSERT INTO album_members (album_id, user_id, role, added_at) VALUES (?1, ?2, 'viewer', 0)",
            [album.to_string(), house.bob.id.clone()],
        )
        .await;

    house.export("personal:bob").await.expect("export");

    assert_eq!(house.sidecar("2024/06/A.JPG.json")["albums"], json!([]), "Anna's album shows none of his");
}

#[tokio::test]
async fn refuses_unknown_libraries_and_targets_it_cannot_trust() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;

    assert!(matches!(house.export("personal:nobody").await, Err(ExportError::UnknownLibrary(_))));
    assert!(matches!(house.export("shared").await, Err(ExportError::UnknownLibrary(_))));

    house.export("personal:anna").await.expect("export");
    assert!(matches!(house.export("personal:bob").await, Err(ExportError::OtherLibrary)));

    let manifest = house.path(".elea-export.json");
    let mut tampered: Value = serde_json::from_slice(&std::fs::read(&manifest).expect("manifest")).expect("JSON");
    let assets: &mut serde_json::Map<String, Value> = tampered["assets"].as_object_mut().expect("assets");
    for entry in assets.values_mut() {
        entry["dir"] = json!("../..");
    }
    std::fs::write(&manifest, tampered.to_string()).expect("tamper");
    assert!(matches!(house.export("personal:anna").await, Err(ExportError::Manifest(_))));

    for text in ["not JSON", r#"{"version":2,"library":"00000000-0000-0000-0000-000000000000","assets":{}}"#] {
        std::fs::write(&manifest, text).expect("break");
        assert!(matches!(house.export("personal:anna").await, Err(ExportError::Manifest(_))), "{text}");
    }
}

#[tokio::test]
async fn a_target_that_cannot_be_written_is_an_error() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    std::fs::write(house.path("2024"), "a file where a folder goes").expect("file");

    assert!(matches!(house.export("personal:anna").await, Err(ExportError::Io { .. })));
}

#[test]
fn offsets_are_written_with_hours_and_minutes() {
    assert_eq!(super::offset_text(7200), "+02:00");
    assert_eq!(super::offset_text(0), "+00:00");
    assert_eq!(super::offset_text(-34_200), "-09:30");
    assert_eq!(super::offset_text(20_700), "+05:45");
}

#[test]
fn libraries_are_personal_with_a_username_or_shared() {
    assert_eq!("shared".parse(), Ok(Library::Shared));
    assert_eq!("personal:anna".parse(), Ok(Library::Personal("anna".to_owned())));
    for text in ["personal:", "personal", "Shared", "", "anna"] {
        assert!(text.parse::<Library>().is_err(), "{text:?}");
    }
    assert_eq!(Library::Personal("anna".to_owned()).to_string(), "personal:anna");
}

#[test]
fn storage_hashes_whole_files() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("file");
    std::fs::write(&path, vec![9_u8; 1_000_000]).expect("file");

    assert_eq!(Storage::hash_file(&path).expect("hash"), Sha256::of(&vec![9_u8; 1_000_000]));
    assert!(Storage::hash_file(&dir.path().join("missing")).is_err());
}

#[tokio::test]
async fn copies_beside_the_library_leave_the_space_the_server_needs() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    let config = house.app.state().config();
    let full = |_: &std::path::Path| Ok(Room { total: 1 << 40, free: 1 << 30 });
    let space = Space::with_probe(config.data_dir.clone(), config.derived_dir.clone(), config.database_path(), full);
    let export_to = |dir: PathBuf, link| {
        let (space, library) = (space.clone(), "personal:anna".parse().expect("library"));
        let store = house.app.store();
        async move {
            let target = Target { dir: &dir, link };
            let (storage, derived) = (Storage::at(&config.data_dir), Derived::at(&config.derived_dir));
            export(store, storage, derived, media(), library, target, space).await
        }
    };

    let copied = export_to(config.data_dir.join("../export"), false).await;
    let linked = export_to(config.data_dir.join("../links"), true).await;

    assert!(matches!(copied, Err(ExportError::Io { error, .. }) if error.kind() == io::ErrorKind::StorageFull));
    assert_eq!(linked.expect("links take no space").linked, 1);
}

#[tokio::test]
async fn an_edited_photo_goes_out_as_its_original_with_the_edited_picture_beside_it() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    house.export("personal:anna").await.expect("export");
    let plain = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!((plain.get("edit"), plain.get("editedPicture"), plain.get("editHistory")), (None, None, None));

    house.turn(asset).await;
    let pending = house.export("personal:anna").await.expect("export");
    assert_eq!((pending.copied, pending.unchanged), (0, 1));
    assert_eq!(house.sidecar("undated/IMG_0001.JPG.json")["editedPicture"], json!({ "state": "pending" }));

    let picture = house.draw(asset).await;
    let summary = house.export("personal:anna").await.expect("export");

    assert_eq!((summary.copied, summary.unchanged), (1, 1));
    let names = ["undated/IMG_0001.JPG", "undated/IMG_0001.JPG.json", "undated/IMG_0001.edited.jpg"];
    assert_eq!(files(house.target.path()), names);
    assert_eq!(house.read("undated/IMG_0001.JPG"), house.original(asset).await);
    assert_eq!(house.read("undated/IMG_0001.edited.jpg"), picture);
    let sidecar = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!(
        sidecar["edit"],
        json!({
            "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        })
    );
    let sha256 = Sha256::of(&picture).to_string();
    let ready = json!({
        "state": "ready", "file": "IMG_0001.edited.jpg", "size": picture.len(), "sha256": sha256,
    });
    assert_eq!(sidecar["editedPicture"], ready);

    let times = names.map(|name| modified(&house.path(name)));
    let again = house.export("personal:anna").await.expect("again");
    assert_eq!((again.copied, again.unchanged), (0, 2));
    std::fs::remove_file(house.path(".elea-export.json")).expect("lose the manifest");
    let without_manifest = house.export("personal:anna").await.expect("again");
    assert_eq!((without_manifest.copied, without_manifest.unchanged), (0, 2));
    assert_eq!(names.map(|name| modified(&house.path(name))), times);

    let reset = json!({ "type": "resetPhotoEdit", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);
    house.export("personal:anna").await.expect("export");
    let sidecar = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!((sidecar.get("edit"), sidecar.get("editedPicture")), (None, None));
    let history: Vec<Value> = sidecar["editHistory"]
        .as_array()
        .expect("a history")
        .iter()
        .map(|entry| json!([entry["action"], entry["author"]["name"], entry["edit"]["quarterTurns"]]))
        .collect();
    assert_eq!(history, [json!(["turned", "anna", 1]), json!(["reset", "anna", null])]);
}

#[tokio::test]
async fn the_history_that_goes_out_says_what_is_kept_as_a_version() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    house.turn(asset).await;
    house.turn(asset).await;
    let edit = json!({
        "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
    });
    let keep = json!({ "type": "keepPhotoVersion", "assetId": asset, "name": "Print", "edit": edit });
    assert_eq!(command(&house.app, &house.anna, &keep).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("export");

    let history = house.sidecar("undated/IMG_0001.JPG.json")["editHistory"].take();
    assert_eq!((&history[0]["version"], history[1].get("version")), (&json!("Print"), None));
}

#[tokio::test]
async fn masks_spots_and_eyes_go_out_with_the_other_settings() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    let edit = json!({
        "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
        "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        "masks": [{
            "circle": { "centre": [0.5, 0.4], "radii": [0.2, 0.1], "feather": 50.0 }, "inverted": true,
            "adjustments": { "saturation": -40.0 },
        }],
        "retouch": [{ "radius": 0.01, "pieces": [{ "points": [[0.5, 0.4]], "from": [0.1, 0.05] }] }],
        "eyes": [{ "at": [0.4, 0.3], "radius": 0.01, "least": 1.9 }],
    });
    let change = json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit });
    assert_eq!(command(&house.app, &house.anna, &change).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("export");

    let sidecar = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!((&sidecar["edit"], &sidecar["editHistory"][0]["edit"]), (&edit, &edit));
}

#[tokio::test]
async fn the_tables_of_imported_looks_go_out_with_the_photos_that_have_or_had_them() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    house.photo(&house.anna, 2, "IMG_0002.JPG", None).await;
    let swap = b"LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n0.1 0.7 1\n";
    let import = request(Method::POST, "/api/presets/import").session(&house.anna).header("elea-filename", "Swap.cube");
    let imported = house.app.send(import.body("application/octet-stream", swap.to_vec())).await.json();
    house.export("personal:anna").await.expect("export");
    assert!(!house.path("looks").exists(), "a preset is not part of the library");
    let look = &imported["presets"][0]["adjustments"];
    let styled = json!({
        "type": "adjustPhotos", "assetIds": [asset], "adjustments": look, "strength": 100, "mode": "style",
        "exact": true,
    });
    assert_eq!(command(&house.app, &house.anna, &styled).await.status, StatusCode::OK);
    let reset = json!({ "type": "resetPhotoEdit", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("export");

    let hash =
        house.sidecar("undated/IMG_0001.JPG.json")["editHistory"][0]["edit"]["adjustments"]["look"]["lut"].clone();
    let table = house.path(&format!("looks/{}.cube", hash.as_str().expect("a hash")));
    let (cube, _) = elea_color::Cube::parse(&std::fs::read(&table).expect("the table")).expect("a cube");
    assert_eq!(json!(Sha256::of(&cube.to_bytes()).to_string()), hash);
    let written = std::fs::metadata(&table).expect("metadata").ino();
    house.export("personal:anna").await.expect("export");
    assert_eq!(std::fs::metadata(&table).expect("metadata").ino(), written);
}

#[tokio::test]
async fn the_maps_of_subjects_go_out_with_the_photos_whose_masks_are_or_were_of_them() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    let size = "UPDATE resources SET width = 4, height = 3, metadata = '{}'";
    house.app.sql(size, []).await;
    let find = async |kind: SubjectKind, map: &'static [u8]| {
        let file = Sha256::of(b"file");
        let kept = house
            .app
            .store()
            .write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, kind, "m", &file, Some(map))?));
        kept.await.expect("kept").expect("a map")
    };
    let (first, second) = (find(SubjectKind::Subject, b"first").await, find(SubjectKind::Subject, b"second").await);
    let (sky, everyone) = (find(SubjectKind::Sky, b"sky").await, find(SubjectKind::Everyone, b"everyone").await);
    find(SubjectKind::Subject, b"never used").await;
    let edit = |map: &str| {
        json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
            "masks": [{ "subject": { "map": map }, "adjustments": { "exposure": 1.0 } }],
        })
    };
    let with = |mut edit: Value, map: &str, kind: &str| {
        let mask = json!({ "subject": { "map": map, "kind": kind }, "adjustments": { "exposure": -1.0 } });
        edit["masks"].as_array_mut().expect("masks").push(mask);
        edit
    };
    let (before, both) = (with(edit(&first), &everyone, "everyone"), with(edit(&second), &sky, "sky"));
    let change = json!({
        "type": "setPhotoEdit", "assetId": asset, "edit": both, "steps": [{ "edit": before }, { "edit": both }],
    });
    assert_eq!(command(&house.app, &house.anna, &change).await.status, StatusCode::OK);
    let reset = json!({ "type": "resetPhotoEdit", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);

    house.export("personal:anna").await.expect("export");

    let of = |map: &str| format!("subjects/{map}.png");
    let mut expected = vec![
        of(&first),
        of(&second),
        of(&sky),
        of(&everyone),
        "undated/IMG_0001.JPG".into(),
        "undated/IMG_0001.JPG.json".into(),
    ];
    expected.sort_unstable();
    assert_eq!(files(house.target.path()), expected);
    let read = [&first, &second, &sky, &everyone].map(|map| house.read(&of(map)));
    assert_eq!(read, [&b"first"[..], b"second", b"sky", b"everyone"]);
    let history = house.sidecar("undated/IMG_0001.JPG.json")["editHistory"].clone();
    assert!(history.as_array().expect("entries").iter().any(|entry| entry["edit"] == both), "{history}");
    let written = std::fs::metadata(house.path(&of(&first))).expect("metadata").ino();
    house.export("personal:anna").await.expect("export");
    assert_eq!(std::fs::metadata(house.path(&of(&first))).expect("metadata").ino(), written);
}

#[tokio::test]
async fn a_trimmed_video_goes_out_whole_with_its_part_beside_it() {
    let house = household().await;
    let file = fixtures::colours(house.media.path(), "a.mp4", 0);
    let asset = house.app.ingest(&house.anna.id, &file, ResourceRole::Video, "MVI_1.MOV").await;
    let run = async || house.export("personal:anna").await.expect("export");
    let set = async |start: u64| {
        let trim = json!({ "startMs": start, "endMs": 3900 });
        let change = json!({ "type": "setVideoTrim", "assetId": asset, "trim": trim });
        assert_eq!(command(&house.app, &house.anna, &change).await.status, StatusCode::OK);
    };
    set(2000).await;
    run().await;
    let sidecar = house.sidecar("2024/06/MVI_1.MOV.json");
    assert_eq!(sidecar["trimmedVideo"], json!({ "state": "pending" }));

    run_now(house.app.state(), Job::CutVideo(CutVideo { asset })).await.expect("cut");
    let summary = run().await;

    assert_eq!((summary.copied, summary.unchanged), (1, 1));
    let names = ["2024/06/MVI_1.MOV", "2024/06/MVI_1.MOV.json", "2024/06/MVI_1.trimmed.mp4"];
    assert_eq!(files(house.target.path()), names);
    assert_eq!(house.read(names[0]), house.original(asset).await);
    let part = house.read(names[2]);
    assert_eq!(colours(&part), ["green"]);
    let sidecar = house.sidecar(names[1]);
    assert_eq!(sidecar["trim"], json!({ "startMs": 2000, "endMs": 3900 }));
    let sha256 = Sha256::of(&part).to_string();
    let ready = json!({ "state": "ready", "file": "MVI_1.trimmed.mp4", "size": part.len(), "sha256": sha256 });
    assert_eq!(sidecar["trimmedVideo"], ready);
    assert_eq!(sidecar["trimHistory"][0]["action"], "trimmed");
    assert_eq!((sidecar.get("edit"), sidecar.get("editedPicture")), (None, None));
    let times = names.map(|name| modified(&house.path(name)));
    assert_eq!(run().await.copied, 0);
    assert_eq!(names.map(|name| modified(&house.path(name))), times);

    // Too little is left for a copy of the recording.
    set(2700).await;
    run_now(house.app.state(), Job::CutVideo(CutVideo { asset })).await.expect("cut");
    assert_eq!(run().await.copied, 1);
    let light = house.read(names[2]);
    assert_eq!(colours(&light), ["green"]);
    assert_ne!(light, part);

    let reset = json!({ "type": "resetVideoTrim", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);
    run().await;
    assert_eq!(files(house.target.path()), names[..2]);
    let sidecar = house.sidecar(names[1]);
    assert_eq!((sidecar.get("trim"), sidecar.get("trimmedVideo")), (None, None));
}

#[tokio::test]
async fn the_edited_picture_changes_moves_and_goes_with_the_edit() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    let run = async || house.export("personal:anna").await.expect("export");
    let listed = || files(house.target.path());
    house.turn(asset).await;
    let first = house.draw(asset).await;
    run().await;

    house.turn(asset).await;
    let second = house.draw(asset).await;
    assert_ne!(first, second);
    let replaced = run().await;
    assert_eq!((replaced.copied, replaced.unchanged), (1, 1));
    assert!(is_picture(&house.read("2024/06/IMG_0001.edited.jpg"), &second));

    let shift = "UPDATE assets SET captured_local = captured_local + 40 * 86400 WHERE id = ?1";
    house.app.sql(shift, [asset.to_string()]).await;
    let moved = run().await;
    assert_eq!((moved.moved, moved.copied), (1, 1), "the picture says another time now");
    assert_eq!(listed(), ["2024/07/IMG_0001.JPG", "2024/07/IMG_0001.JPG.json", "2024/07/IMG_0001.edited.jpg"]);

    // Both at once: it is drawn anew and belongs elsewhere.
    house.app.sql(shift, [asset.to_string()]).await;
    house.turn(asset).await;
    let third = house.draw(asset).await;
    let both = run().await;
    assert_eq!((both.moved, both.copied), (1, 1));
    assert_eq!(listed(), ["2024/08/IMG_0001.JPG", "2024/08/IMG_0001.JPG.json", "2024/08/IMG_0001.edited.jpg"]);
    assert!(is_picture(&house.read("2024/08/IMG_0001.edited.jpg"), &third));

    let reset = json!({ "type": "resetPhotoEdit", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);
    run().await;
    assert_eq!(listed(), ["2024/08/IMG_0001.JPG", "2024/08/IMG_0001.JPG.json"]);
    assert_eq!(house.sidecar("2024/08/IMG_0001.JPG.json").get("editedPicture"), None);
}

#[tokio::test]
async fn an_edited_picture_says_when_where_and_with_what_it_was_taken_and_nothing_else() {
    let house = household().await;
    let file = fixtures::picture(house.media.path(), "a.jpg", 1);
    fixtures::tag(
        &file,
        &[
            "-DateTimeOriginal=2024:06:10 08:15:30",
            "-SubSecTimeOriginal=25",
            "-OffsetTimeOriginal=+05:45",
            "-GPSLatitude=27.5",
            "-GPSLatitudeRef=N",
            "-GPSLongitude=85.25",
            "-GPSLongitudeRef=E",
            "-GPSAltitude=1400",
            "-Make=Maker",
            "-Model=Modell Ö",
            "-LensModel=50 mm",
            "-Artist=Somebody",
            "-SerialNumber=123",
            "-ImageDescription=Secret",
            "-GPSImgDirection=12",
        ],
    );
    let asset = house.app.ingest(&house.anna.id, &file, ResourceRole::Photo, "IMG_1.JPG").await;
    house.turn(asset).await;
    let drawn = house.draw(asset).await;
    let original = house.original(asset).await;
    let run = async |month: &str| {
        house.export("personal:anna").await.expect("export");
        let path = house.path(&format!("{month}/IMG_1.edited.jpg"));
        let bytes = std::fs::read(&path).expect("a picture");
        assert!(is_picture(&bytes, &drawn));
        let sidecar = house.sidecar(&format!("{month}/IMG_1.JPG.json"))["editedPicture"].clone();
        assert_eq!(sidecar["sha256"], Sha256::of(&bytes).to_string(), "the file is listed as it goes out");
        assert_eq!((&sidecar["size"], sidecar.get("metadataFailed")), (&json!(bytes.len()), None));
        house.app.state().media().read(&path).await.expect("metadata")
    };
    let tags = |metadata: &Metadata| {
        let in_groups = |key: &&String| ["IFD0:", "ExifIFD:", "GPS:", "XMP", "IPTC"].iter().any(|g| key.starts_with(g));
        metadata.raw.keys().filter(in_groups).cloned().collect::<BTreeSet<_>>()
    };

    let first = run("2024/06").await;
    let taken = first.parsed.capture_time.expect("a time");
    assert_eq!(taken.local.to_string(), "2024-06-10T08:15:30.25");
    assert_eq!(taken.offset.map(Offset::seconds), Some(20_700));
    assert_eq!(first.parsed.gps, Some(Gps { latitude: 27.5, longitude: 85.25, altitude: Some(1400.0) }));
    let camera = (first.parsed.make.as_deref(), first.parsed.model.as_deref(), first.parsed.lens.as_deref());
    assert_eq!(camera, (Some("Maker"), Some("Modell Ö"), Some("50 mm")));
    let expected = [
        "ExifIFD:ColorSpace",
        "ExifIFD:ComponentsConfiguration",
        "ExifIFD:DateTimeOriginal",
        "ExifIFD:ExifVersion",
        "ExifIFD:LensModel",
        "ExifIFD:OffsetTimeOriginal",
        "ExifIFD:SubSecTimeOriginal",
        "GPS:GPSAltitude",
        "GPS:GPSAltitudeRef",
        "GPS:GPSLatitude",
        "GPS:GPSLatitudeRef",
        "GPS:GPSLongitude",
        "GPS:GPSLongitudeRef",
        "GPS:GPSVersionID",
        "IFD0:Make",
        "IFD0:Model",
        "IFD0:YCbCrPositioning",
    ];
    assert_eq!(tags(&first), expected.map(str::to_owned).into());

    for change in [
        json!({ "type": "setCaptureTime", "assetIds": [asset], "local": "1984-02-29T18:30:00.000000000",
                "offsetSeconds": -12_600 }),
        json!({ "type": "setLocation", "assetIds": [asset], "latitude": -33.5, "longitude": -70.25 }),
    ] {
        assert_eq!(command(&house.app, &house.anna, &change).await.status, StatusCode::OK, "{change}");
    }
    let corrected = run("1984/02").await;
    let taken = corrected.parsed.capture_time.expect("a time");
    assert_eq!(taken.local.to_string(), "1984-02-29T18:30:00");
    assert_eq!(taken.offset.map(Offset::seconds), Some(-12_600));
    assert_eq!(corrected.parsed.gps, Some(Gps { latitude: -33.5, longitude: -70.25, altitude: None }));

    command(&house.app, &house.anna, &json!({ "type": "removeLocation", "assetIds": [asset] })).await;
    let nowhere = run("1984/02").await;
    assert_eq!(nowhere.parsed.gps, None, "the photo itself still says where it was taken");
    assert!(tags(&nowhere).iter().all(|tag| !tag.starts_with("GPS")));

    assert_eq!(std::fs::read(house.drawn(asset).await).expect("a picture"), drawn, "that of the server says nothing");
    assert_eq!(house.original(asset).await, original);
    assert_eq!(house.read("1984/02/IMG_1.JPG"), original);
}

#[tokio::test]
async fn an_edited_picture_of_which_nothing_is_known_goes_out_as_drawn() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_1.JPG", None).await;
    house.turn(asset).await;
    let drawn = house.draw(asset).await;
    house.export("personal:anna").await.expect("export");
    assert_eq!(house.read("undated/IMG_1.edited.jpg"), drawn);
    assert_eq!(house.sidecar("undated/IMG_1.JPG.json")["editedPicture"].get("metadataFailed"), None);
}

#[tokio::test]
async fn an_edited_picture_goes_out_as_drawn_when_its_metadata_cannot_be_written() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_1.JPG", Some("2024:06:10 08:00:00")).await;
    house.turn(asset).await;
    let drawn = house.draw(asset).await;
    let broken = vec![b'x'; drawn.len()];
    std::fs::write(house.drawn(asset).await, &broken).expect("broken");
    let run = async || {
        let summary = house.export("personal:anna").await.expect("export");
        (summary.copied, summary.unchanged, house.sidecar("2024/06/IMG_1.JPG.json")["editedPicture"].clone())
    };

    let (copied, _, sidecar) = run().await;
    assert_eq!(copied, 2);
    assert_eq!(house.read("2024/06/IMG_1.edited.jpg"), broken);
    let sha256 = Sha256::of(&broken).to_string();
    assert_eq!(
        sidecar,
        json!({ "state": "ready", "file": "IMG_1.edited.jpg", "size": broken.len(), "sha256": sha256,
                "metadataFailed": true })
    );
    assert_eq!(run().await, (0, 2, sidecar));

    std::fs::write(house.drawn(asset).await, &drawn).expect("whole again");
    let (copied, unchanged, sidecar) = run().await;
    assert_eq!((copied, unchanged, sidecar.get("metadataFailed")), (1, 1, None), "the next run tries again");
    assert!(is_picture(&house.read("2024/06/IMG_1.edited.jpg"), &drawn));
    assert_eq!(files(house.target.path()).len(), 3, "nothing half-written is left");
}

#[tokio::test]
async fn an_edited_picture_somebody_changed_in_the_export_stays() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    house.turn(asset).await;
    house.draw(asset).await;
    house.export("personal:anna").await.expect("export");
    std::fs::write(house.path("undated/IMG_0001.edited.jpg"), "retouched").expect("a file of the user's");

    house.turn(asset).await;
    let second = house.draw(asset).await;
    house.export("personal:anna").await.expect("export");

    assert_eq!(house.read("undated/IMG_0001.edited.jpg"), b"retouched");
    assert_eq!(house.read("undated/IMG_0001 (2).edited.jpg"), second);
    assert_eq!(house.read("undated/IMG_0001 (2).JPG"), house.original(asset).await);
    let before = files(house.target.path());
    let again = house.export("personal:anna").await.expect("again");
    assert_eq!((again.copied, again.moved, again.unchanged), (0, 0, 2));
    assert_eq!(files(house.target.path()), before);
}

#[tokio::test]
async fn an_edit_without_a_picture_is_said_in_the_sidecar() {
    let house = household().await;
    let failed = house.photo(&house.anna, 1, "FAILED.JPG", None).await;
    let gone = house.photo(&house.anna, 2, "GONE.JPG", None).await;
    let cut_short = house.photo(&house.anna, 3, "SHORT.JPG", None).await;
    for asset in [failed, gone, cut_short] {
        house.turn(asset).await;
        house.draw(asset).await;
    }
    house.app.sql("UPDATE edits SET state = 'failed' WHERE asset_id = ?1", [failed.to_string()]).await;
    std::fs::remove_file(house.drawn(gone).await).expect("gone");
    std::fs::write(house.drawn(cut_short).await, "half").expect("cut short");

    house.export("personal:anna").await.expect("export");

    let state = |name: &str| house.sidecar(&format!("undated/{name}.JPG.json"))["editedPicture"].clone();
    assert_eq!(state("FAILED"), json!({ "state": "failed" }), "the picture of an earlier edit is not that of this one");
    assert_eq!((state("GONE"), state("SHORT")), (json!({ "state": "pending" }), json!({ "state": "pending" })));
    assert!(files(house.target.path()).iter().all(|name| !name.contains("edited")));
}

#[tokio::test]
async fn an_edited_picture_and_a_sidecar_never_take_the_name_of_another_file() {
    let house = household().await;
    let other = house.photo(&house.anna, 1, "IMG_0001.edited.jpg", None).await;
    let edited = house.photo(&house.anna, 2, "IMG_0001.JPG", None).await;
    let odd = house.photo(&house.anna, 3, "A", None).await;
    house.add_resource(odd, b"called like the sidecar", ResourceRole::AlternatePhoto, "A.json").await;
    house.add_resource(odd, b"called like the picture", ResourceRole::AlternatePhoto, "a.edited.jpg").await;
    for asset in [edited, odd] {
        house.turn(asset).await;
        house.draw(asset).await;
    }

    house.export("personal:anna").await.expect("export");

    assert_eq!(
        files(house.target.path()),
        [
            "undated/A",
            "undated/A-alternate_photo.json",
            "undated/A.edited.jpg",
            "undated/A.json",
            "undated/IMG_0001 (2).JPG",
            "undated/IMG_0001 (2).JPG.json",
            "undated/IMG_0001 (2).edited.jpg",
            "undated/IMG_0001.edited.jpg",
            "undated/IMG_0001.edited.jpg.json",
            "undated/a.edited-alternate_photo.jpg",
        ]
    );
    assert_eq!(house.read("undated/IMG_0001.edited.jpg"), house.original(other).await);
    assert_eq!(house.sidecar("undated/A.json")["editedPicture"]["file"], "A.edited.jpg");
}
