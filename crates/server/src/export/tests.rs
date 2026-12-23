//! Exports of libraries with real files: names, folders, sidecars, reruns and the files the export must not touch.

use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use axum::http::{Method, StatusCode};
use elea_protocol::ResourceRole;
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;

use super::{ExportError, Library, Summary, export};
use crate::api::command;
use crate::db;
use crate::db::resources::ResourceFacts;
use crate::error::Error;
use crate::space::{Room, Space};
use crate::storage::{Sha256, Storage};
use crate::testing::{Session, TestApp, fixtures, request};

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
        let data_dir = self.app.state().config().data_dir.clone();
        export(
            self.app.store(),
            &data_dir,
            library.parse().expect("a library"),
            self.target.path(),
            link,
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
                        "INSERT INTO album_assets (album_id, asset_id, added_at, seq) VALUES (?1, ?2, 0, 0)",
                        (album.to_string(), asset.to_string()),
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
    std::fs::write(house.path("2024/06/.elea-export-crashed.tmp"), "half a copy").expect("leftover");

    let again = house.export("personal:anna").await.expect("again");

    assert_eq!((again.copied, again.unchanged), (0, 2));
    assert_eq!(files(house.target.path()), before);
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
async fn links_to_the_originals_and_makes_them_read_only() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", Some("2024:06:10 08:00:00")).await;
    // Hard links need the same file system: the target goes inside the test's own directory.
    let target = house.app.state().config().data_dir.join("../export");
    let data_dir = house.app.state().config().data_dir.clone();

    let library = "personal:anna".parse().expect("library");
    let summary = export(house.app.store(), &data_dir, library, &target, true, house.app.state().space().clone())
        .await
        .expect("export");

    assert_eq!((summary.linked, summary.copied, summary.copied_instead_of_linked), (1, 0, false));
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
    let export_to = |target: PathBuf, link| {
        let (space, library) = (space.clone(), "personal:anna".parse().expect("library"));
        let store = house.app.store();
        async move { export(store, &config.data_dir, library, &target, link, space).await }
    };

    let copied = export_to(config.data_dir.join("../export"), false).await;
    let linked = export_to(config.data_dir.join("../links"), true).await;

    assert!(matches!(copied, Err(ExportError::Io { error, .. }) if error.kind() == io::ErrorKind::StorageFull));
    assert_eq!(linked.expect("links take no space").linked, 1);
}

#[tokio::test]
async fn an_edited_photo_goes_out_as_its_original_with_the_edit_in_the_sidecar() {
    let house = household().await;
    let asset = house.photo(&house.anna, 1, "IMG_0001.JPG", None).await;
    house.export("personal:anna").await.expect("export");
    let unedited = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!((unedited.get("edit"), unedited.get("editHistory")), (None, None));
    let turn = json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 });
    assert_eq!(command(&house.app, &house.anna, &turn).await.status, StatusCode::OK);

    let summary = house.export("personal:anna").await.expect("export");

    assert_eq!((summary.copied, summary.unchanged), (0, 1));
    assert_eq!(std::fs::read(house.path("undated/IMG_0001.JPG")).expect("copy"), house.original(asset).await);
    assert_eq!(
        house.sidecar("undated/IMG_0001.JPG.json")["edit"],
        json!({
            "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        })
    );
    let reset = json!({ "type": "resetPhotoEdit", "assetIds": [asset] });
    assert_eq!(command(&house.app, &house.anna, &reset).await.status, StatusCode::OK);
    house.export("personal:anna").await.expect("export");
    let sidecar = house.sidecar("undated/IMG_0001.JPG.json");
    assert_eq!(sidecar.get("edit"), None);
    let history: Vec<Value> = sidecar["editHistory"]
        .as_array()
        .expect("a history")
        .iter()
        .map(|entry| json!([entry["action"], entry["author"]["name"], entry["edit"]["quarterTurns"]]))
        .collect();
    assert_eq!(history, [json!(["turned", "anna", 1]), json!(["reset", "anna", null])]);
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
