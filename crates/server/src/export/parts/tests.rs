//! Exports to download: what the parts hold, going on after a break, what changes between parts, and who gets them.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode, header};
use elea_protocol::{Export, ExportCreate, ExportState, ResourceRole, SubjectKind};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tempfile::TempDir;
use uuid::Uuid;
use zip::ZipArchive;

use super::{KEPT_DAYS, clean, prepare};
use crate::api::{colours, command, move_to, shared_with};
use crate::db;
use crate::error::Error;
use crate::jobs::{CutVideo, DrawEdit, Job, run_now};
use crate::storage::Sha256;
use crate::testing::{PASSWORD, Session, TestApp, TestResponse, fixtures, request};

type Files = BTreeMap<String, Vec<u8>>;

struct Household {
    app: TestApp,
    anna: Session,
    media: TempDir,
}

async fn household() -> Household {
    with(TestApp::new()).await
}

async fn with(app: TestApp) -> Household {
    let anna = app.sign_up("anna", true).await;
    Household { app, anna, media: tempfile::tempdir().expect("temporary directory") }
}

impl Household {
    /// A photo with bytes of its own, called `name`, taken at `taken` (`YYYY:MM:DD hh:mm:ss`).
    async fn photo(&self, user: &Session, seed: u32, name: &str, taken: &str) -> (Uuid, Vec<u8>) {
        let file = fixtures::picture(self.media.path(), &format!("{seed}.jpg"), seed);
        fixtures::tag(&file, &[&format!("-DateTimeOriginal={taken}")]);
        let asset = self.app.ingest(&user.id, &file, ResourceRole::Photo, name).await;
        (asset, std::fs::read(file).expect("photo"))
    }

    /// Turns a photo once more and draws it; returns the picture.
    async fn turned(&self, user: &Session, asset: Uuid) -> Vec<u8> {
        let turn = json!({ "type": "turnPhotos", "assetIds": [asset], "quarterTurns": 1 });
        assert_eq!(command(&self.app, user, &turn).await.status, StatusCode::OK);
        run_now(self.app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("drawn");
        std::fs::read(self.drawn(asset).await).expect("a picture")
    }

    /// Where the picture of the photo's edit is.
    async fn drawn(&self, asset: Uuid) -> PathBuf {
        let read = self.app.store().read(move |conn| Ok::<_, Error>(db::edits::rendering(conn, asset)?)).await;
        self.app.state().derived().edited_path(asset, read.expect("read").expect("drawn").id, None)
    }

    async fn library(&self, user: &Session) -> Uuid {
        self.found("SELECT id FROM libraries WHERE owner_id = ?1", user.id.clone()).await
    }

    async fn shared(&self) -> Uuid {
        self.found("SELECT id FROM libraries WHERE kind = ?1", "shared".to_owned()).await
    }

    async fn found(&self, sql: &'static str, of: String) -> Uuid {
        self.app
            .store()
            .read(move |conn| Ok::<_, crate::store::Error>(conn.query_row(sql, [of], |row| crate::db::uuid(row, 0))?))
            .await
            .expect("a library")
    }

    /// An export of the user's own library in parts of about `size` bytes, once it is ready.
    async fn export(&self, user: &Session, size: u64) -> Export {
        self.export_of(user, self.library(user).await, size).await
    }

    async fn export_of(&self, user: &Session, library: Uuid, size: u64) -> Export {
        let id = user.id.parse().expect("an id");
        let order = ExportCreate { library_id: library, part_bytes: size, include_hidden: false };
        let started = prepare(self.app.state(), id, order).await.expect("started");
        assert_eq!(started.state, ExportState::Preparing);
        let export = self.settled(user, started.id).await;
        assert_eq!((export.state, export.error.as_deref()), (ExportState::Ready, None));
        export
    }

    async fn settled(&self, user: &Session, id: Uuid) -> Export {
        let started = Instant::now();
        loop {
            let export = self.exports(user).await.into_iter().find(|export| export.id == id).expect("listed");
            if export.state != ExportState::Preparing {
                return export;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "the export is never ready");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn exports(&self, user: &Session) -> Vec<Export> {
        let listed = self.app.send(request(Method::GET, "/api/exports").session(user).empty()).await;
        serde_json::from_value(listed.json()).expect("exports")
    }

    async fn create(&self, user: &Session, library: Uuid, size: u64) -> TestResponse {
        let body = json!({ "libraryId": library, "partBytes": size });
        self.app.send(request(Method::POST, "/api/exports").session(user).json(&body)).await
    }

    async fn fetch(&self, user: &Session, export: Uuid, part: u32) -> TestResponse {
        self.app.send(request(Method::GET, &uri(export, part)).session(user).empty()).await
    }

    async fn resume(&self, user: &Session, export: Uuid, part: u32, range: &str, etag: &str) -> TestResponse {
        let request = request(Method::GET, &uri(export, part)).session(user);
        self.app.send(request.header("range", range).header("if-range", etag).empty()).await
    }

    /// The files of every part. Each part must hold what its checksums say, and no path may occur twice.
    async fn unpacked(&self, user: &Session, export: &Export) -> Files {
        let mut all = Files::new();
        for part in &export.parts {
            let response = self.fetch(user, export.id, part.number).await;
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
            for (name, bytes) in checked(&response.body) {
                assert!(all.insert(name.clone(), bytes).is_none(), "{name} is in two parts");
            }
        }
        all
    }

    fn dir(&self, export: Uuid) -> PathBuf {
        self.app.state().derived().exports_dir().join(export.to_string())
    }

    /// Makes an export look as if it had been prepared `days` ago.
    fn age(&self, export: Uuid, days: i64) {
        let path = self.dir(export).join("export.json");
        let mut ready: Value = serde_json::from_slice(&std::fs::read(&path).expect("export")).expect("JSON");
        ready["created_at"] = json!(crate::db::now() - days * 24 * 60 * 60);
        std::fs::write(path, ready.to_string()).expect("aged");
    }
}

fn uri(export: Uuid, part: u32) -> String {
    format!("/api/exports/{export}/parts/{part}")
}

fn refusal(response: &TestResponse) -> (StatusCode, String) {
    (response.status, response.error())
}

fn no_export() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "export_not_found".to_owned())
}

/// The files of a part without its list of checksums, after comparing them with it.
fn checked(archive: &[u8]) -> Files {
    let mut zip = ZipArchive::new(Cursor::new(archive.to_vec())).expect("a ZIP archive");
    let mut files = Files::new();
    for index in 0..zip.len() {
        let mut file = zip.by_index(index).expect("an entry");
        let mut bytes = Vec::new();
        // Reading to the end also checks the CRC-32.
        file.read_to_end(&mut bytes).expect("its bytes");
        files.insert(file.name().expect("a name").into_owned(), bytes);
    }
    let list = files.keys().find(|name| name.ends_with(".sha256")).expect("checksums").clone();
    let folder = list.split('/').next().expect("a folder").to_owned();
    let list = String::from_utf8(files.remove(&list).expect("checksums")).expect("UTF-8");
    let listed: BTreeMap<String, String> = list
        .lines()
        .map(|line| {
            let (sha256, name) = line.split_once("  ").expect("a line of sha256sum");
            (format!("{folder}/{name}"), sha256.to_owned())
        })
        .collect();
    let found = files.iter().map(|(name, bytes)| (name.clone(), Sha256::of(bytes).to_string())).collect();
    assert_eq!(listed, found);
    files
}

fn is_sidecar(name: &str) -> bool {
    std::path::Path::new(name).extension().is_some_and(|extension| extension == "json")
}

/// The photos among `files`, without the sidecars.
fn originals(files: &Files) -> BTreeSet<Vec<u8>> {
    files.iter().filter(|(name, _)| !is_sidecar(name)).map(|(_, bytes)| bytes.clone()).collect()
}

fn names(files: &Files) -> Vec<&str> {
    files.keys().map(String::as_str).filter(|name| !is_sidecar(name)).collect()
}

#[tokio::test]
async fn the_parts_together_hold_every_original_with_what_is_known_about_it() {
    let house = household().await;
    let anna = &house.anna;
    let mut photos = Vec::new();
    for (seed, month) in (1..=6).zip(["01", "02", "03", "04", "05", "06"]) {
        photos.push(house.photo(anna, seed, "IMG_0001.JPG", &format!("2024:{month}:10 08:00:00")).await);
    }
    let (first, _) = photos[0];
    let album = Uuid::now_v7();
    for change in [
        json!({ "type": "createAlbum", "albumId": album, "name": "Trip" }),
        json!({ "type": "addToAlbum", "albumId": album, "assetIds": [first] }),
        json!({ "type": "setCaption", "assetId": first, "caption": "The lake" }),
        json!({ "type": "setFavourite", "assetIds": [first], "favourite": true }),
        json!({ "type": "setCaptureTime", "assetIds": [first], "local": "1984-02-29T18:30:00.000000000",
                "offsetSeconds": 3600 }),
    ] {
        assert_eq!(command(&house.app, anna, &change).await.status, StatusCode::OK, "{change}");
    }
    let person = Uuid::now_v7().to_string();
    house
        .app
        .sql(
            "INSERT INTO people (id, library_id, name, created_at, seq) SELECT ?1, id, 'Grandma', 0, 1 FROM libraries",
            [person.clone()],
        )
        .await;
    house
        .app
        .sql(
            "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
               person_id, created_at, seq) \
             SELECT ?1, id, library_id, 0.125, 0, 1, 1, 1, 1, 1, 'm', ?2, 0, 1 FROM assets WHERE id = ?3",
            [Uuid::now_v7().to_string(), person, first.to_string()],
        )
        .await;
    let size = 2 * u64::try_from(photos[0].1.len()).expect("small") + 5000;

    let export = house.export(anna, size).await;
    let files = house.unpacked(anna, &export).await;

    assert!((3..=6).contains(&export.parts.len()), "{export:?}");
    assert_eq!((export.photos, export.missing), (6, 0));
    assert_eq!(originals(&files), photos.iter().map(|(_, bytes)| bytes.clone()).collect());
    assert_eq!(
        names(&files)[..2],
        ["Elea-library-of-anna/1984/02/IMG_0001.JPG", "Elea-library-of-anna/2024/02/IMG_0001.JPG"]
    );
    let sidecar: Value =
        serde_json::from_slice(&files["Elea-library-of-anna/1984/02/IMG_0001.JPG.json"]).expect("a sidecar");
    assert_eq!(
        json!([
            sidecar["caption"],
            sidecar["favourite"],
            sidecar["albums"],
            sidecar["people"],
            sidecar["captureCorrected"],
            sidecar["locationCorrected"],
            sidecar["capture"]["local"],
        ]),
        json!(["The lake", true, ["Trip"], ["Grandma"], true, false, "1984-02-29T18:30:00"])
    );
    let text = String::from_utf8_lossy(&files["Elea-library-of-anna/1984/02/IMG_0001.JPG.json"]).to_lowercase();
    assert!(!text.contains("face") && !text.contains("0.125"), "nothing about how a face looks or where it is");
    assert_eq!(export.parts[0].from.as_deref(), Some("1984-02-29"));
    assert_eq!(export.parts.last().and_then(|part| part.to.as_deref()), Some("2024-06-10"));
    for part in &export.parts {
        let response = house.fetch(anna, export.id, part.number).await;
        assert_eq!(u64::try_from(response.body.len()).expect("small"), part.size, "the size is known before");
        assert!(part.size <= size + 500 || part.photos == 1, "{part:?}");
        assert_eq!(
            response.headers[header::CONTENT_DISPOSITION],
            format!("attachment; filename=\"Elea-library-of-anna-part-{}-of-{}.zip\"", part.number, export.parts.len())
        );
    }
}

#[tokio::test]
async fn the_table_of_a_look_is_once_in_the_export_and_stays_when_its_first_photo_goes() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let mut photos = Vec::new();
    for seed in 1..=3 {
        photos.push(house.photo(anna, seed, "IMG.JPG", &format!("2024:01:0{seed} 08:00:00")).await.0);
    }
    let mut looks = Vec::new();
    for grey in ["0.25", "0.5"] {
        let cube = format!("LUT_1D_SIZE 2\n{grey} {grey} {grey}\n{grey} {grey} {grey}\n");
        let import = request(Method::POST, "/api/presets/import").session(anna).header("elea-filename", "Grey.cube");
        let imported = app.send(import.body("application/octet-stream", cube.into_bytes())).await.json();
        looks.push(imported["presets"][0]["adjustments"].clone());
    }
    let presets = app.send(request(Method::GET, "/api/presets").session(anna).empty()).await.json();
    let ids: Vec<&Value> = presets.as_array().expect("presets").iter().map(|preset| &preset["id"]).collect();
    // The first two photos have one look, the third the other.
    for (assets, look) in [(&photos[..2], &looks[0]), (&photos[2..], &looks[1])] {
        let change = json!({ "type": "adjustPhotos", "assetIds": assets, "adjustments": look, "strength": 100,
                             "mode": "replace" });
        assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
    }
    let deleted = request(Method::POST, "/api/presets/delete").session(anna).json(&json!({ "presetIds": ids }));
    assert_eq!(app.send(deleted).await.status, StatusCode::NO_CONTENT);
    let table =
        |look: &Value| format!("Elea-library-of-anna/looks/{}.cube", look["look"]["lut"].as_str().expect("a hash"));

    let export = house.export(anna, 1).await;

    assert_eq!(export.parts.len(), 3);
    let files = house.unpacked(anna, &export).await;
    let kept: BTreeSet<String> = files.keys().filter(|name| name.contains("/looks/")).cloned().collect();
    assert_eq!(kept, looks.iter().map(table).collect());
    for (look, name) in looks.iter().map(|look| (look, table(look))) {
        let (cube, _) = elea_color::Cube::parse(&files[&name]).expect("a table");
        assert_eq!(json!(Sha256::of(&cube.to_bytes()).to_string()), look["look"]["lut"]);
    }
    for part in &export.parts {
        let length = house.fetch(anna, export.id, part.number).await.body.len();
        assert_eq!(u64::try_from(length).expect("small"), part.size, "the size is known before");
    }

    let whole = house.export(anna, 1 << 30).await;
    for kind in ["trash", "deletePermanently"] {
        let change = json!({ "type": kind, "assetIds": [photos[0], photos[2]] });
        assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
    }
    let files = checked(&house.fetch(anna, whole.id, 1).await.body);
    let kept: Vec<&String> = files.keys().filter(|name| name.contains("/looks/")).collect();
    assert_eq!(kept, [&table(&looks[0])], "the second photo uses it, and nobody the other");
}

/// The same picture in two files has one map.
#[tokio::test]
async fn a_map_of_a_subject_is_once_in_a_part_and_goes_with_the_last_photo_that_has_it() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let mut photos = Vec::new();
    for seed in 1..=3 {
        photos.push(house.photo(anna, seed, "IMG.JPG", &format!("2024:01:0{seed} 08:00:00")).await.0);
    }
    app.sql("UPDATE resources SET width = 4, height = 3, metadata = '{}'", []).await;
    let masked = &photos[..2];
    for asset in masked.iter().copied() {
        let keep = async |kind: SubjectKind, map: &'static [u8]| {
            let file = Sha256::of(b"file");
            let kept = app
                .store()
                .write(move |tx| Ok::<_, Error>(db::subjects::keep(tx, asset, kind, "m", &file, Some(map))?));
            kept.await.expect("kept").expect("a map")
        };
        let map = keep(SubjectKind::Subject, b"a map").await;
        let sky = keep(SubjectKind::Sky, b"a sky").await;
        let edit = json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
            "masks": [
                { "subject": { "map": map }, "adjustments": { "exposure": 1.0 } },
                { "subject": { "map": sky, "kind": "sky" }, "adjustments": { "exposure": -1.0 } },
            ],
        });
        let change = json!({ "type": "setPhotoEdit", "assetId": asset, "edit": edit });
        assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
    }
    let [name, sky] = [b"a map", b"a sky"].map(|map| format!("Elea-library-of-anna/subjects/{}.png", Sha256::of(map)));

    let export = house.export(anna, 1).await;
    assert_eq!(export.parts.len(), 3);
    for part in &export.parts[..2] {
        let archive = house.fetch(anna, export.id, part.number).await.body;
        let files = checked(&archive);
        assert_eq!([&files[&name], &files[&sky]], [b"a map", b"a sky"], "each part is complete");
        assert_eq!(u64::try_from(archive.len()).expect("small"), part.size, "the size is known before");
    }

    let whole = house.export(anna, 1 << 30).await;
    let archive = house.fetch(anna, whole.id, 1).await.body;
    assert_eq!(u64::try_from(archive.len()).expect("small"), whole.parts[0].size, "the size is known before");
    let names = ZipArchive::new(Cursor::new(&archive)).expect("an archive").len();
    assert_eq!(
        (names, checked(&archive)[&name].as_slice()),
        (9, b"a map".as_slice()),
        "three photos, the maps and the checksums"
    );
    for (gone, is_kept) in masked.iter().zip([true, false]) {
        for kind in ["trash", "deletePermanently"] {
            let change = json!({ "type": kind, "assetIds": [gone] });
            assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
        }
        let files = checked(&house.fetch(anna, whole.id, 1).await.body);
        assert_eq!([&name, &sky].map(|name| files.contains_key(name)), [is_kept; 2]);
    }
}

#[tokio::test]
async fn all_files_of_a_photo_are_in_one_part_even_when_they_are_larger_than_it() {
    let house = household().await;
    let token = house.app.device("anna").await.1;
    let live = house.app.live_photo(&token).await;
    house.photo(&house.anna, 1, "IMG_0001.JPG", "2024:01:01 08:00:00").await;

    let export = house.export(&house.anna, 1).await;

    assert_eq!(export.parts.iter().map(|part| part.photos).collect::<Vec<_>>(), [1, 1]);
    let mut kinds = Vec::new();
    for part in &export.parts {
        let files = checked(&house.fetch(&house.anna, export.id, part.number).await.body);
        let sidecar = files.iter().find(|(name, _)| is_sidecar(name)).expect("a sidecar").1;
        let sidecar: Value = serde_json::from_slice(sidecar).expect("JSON");
        assert_eq!(sidecar["resources"].as_array().map(Vec::len), Some(files.len() - 1));
        kinds.push((sidecar["assetId"] == json!(live), files.len()));
    }
    kinds.sort_unstable();
    assert_eq!(kinds, [(false, 2), (true, 3)]);
}

#[tokio::test]
async fn a_broken_download_goes_on_from_every_position() {
    let house = household().await;
    let anna = &house.anna;
    for seed in 1..=3 {
        let (asset, _) = house.photo(anna, seed, "IMG.JPG", &format!("2024:01:0{seed} 08:00:00")).await;
        if seed == 2 {
            house.turned(anna, asset).await;
        }
    }
    let export = house.export(anna, 1 << 30).await;
    assert!(!export.parts[0].downloaded);
    // What the server knows of the originals' checksums decides how it resumes: nothing, all, or some.
    let kept = house.dir(export.id).join("part-1.crc32");
    let part = house.fetch(anna, export.id, 1).await;
    let etag = part.headers[header::ETAG].to_str().expect("ASCII").to_owned();
    let all = std::fs::read_to_string(&kept).expect("checksums");
    assert_eq!(all.lines().count(), 4, "three originals and a picture");
    let some = all.lines().next().expect("a line").to_owned() + "\nbroken line";
    assert!(house.exports(anna).await[0].parts[0].downloaded);
    let length = part.body.len();

    for known in ["", &some, &all] {
        for step in 0..=24 {
            let start = (length - 1) * step / 24;
            std::fs::write(&kept, known).expect("checksums");
            let rest = house.resume(anna, export.id, 1, &format!("bytes={start}-"), &etag).await;
            assert_eq!(rest.status, StatusCode::PARTIAL_CONTENT, "{start}");
            assert_eq!(rest.headers[header::CONTENT_RANGE], format!("bytes {start}-{}/{length}", length - 1));
            assert_eq!(rest.headers[header::CONTENT_LENGTH], (length - start).to_string());
            assert!(rest.body == part.body[start..], "other bytes from {start} on with {known:?}");
        }
        std::fs::write(&kept, known).expect("checksums");
        let middle = house.resume(anna, export.id, 1, &format!("bytes=100-{}", length / 2), &etag).await;
        assert_eq!(middle.body, part.body[100..=length / 2]);
    }
    assert!(house.fetch(anna, export.id, 1).await.body == part.body, "the same bytes the second time");
    let beyond = house.resume(anna, export.id, 1, &format!("bytes={length}-"), &etag).await;
    assert_eq!(beyond.status, StatusCode::RANGE_NOT_SATISFIABLE);
    let request = request(Method::GET, &uri(export.id, 1)).session(anna).header("if-none-match", &etag).empty();
    assert_eq!(house.app.send(request).await.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn a_part_counts_as_downloaded_only_after_its_last_byte() {
    let house = household().await;
    house.photo(&house.anna, 1, "IMG.JPG", "2024:01:01 08:00:00").await;
    let export = house.export(&house.anna, 1 << 30).await;

    house.resume(&house.anna, export.id, 1, "bytes=0-99", "\"other\"").await;
    let whole = house.fetch(&house.anna, export.id, 1).await;
    let etag = whole.headers[header::ETAG].to_str().expect("ASCII");
    std::fs::remove_file(house.dir(export.id).join("part-1.downloaded")).expect("marked");
    let begun = house.resume(&house.anna, export.id, 1, "bytes=0-99", etag).await;

    assert_eq!(begun.body.len(), 100);
    assert!(!house.exports(&house.anna).await[0].parts[0].downloaded);
}

#[tokio::test]
async fn an_export_stays_whole_while_photos_arrive_move_and_go() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let ben = app.sign_up("ben", false).await;
    shared_with(app, anna, &[&ben]).await;
    let mut photos = Vec::new();
    for seed in 1..=6 {
        photos.push(house.photo(anna, seed, "IMG.JPG", &format!("2024:01:0{seed} 08:00:00")).await);
    }
    let export = house.export(anna, 1).await;
    assert_eq!(export.parts.len(), 6);
    let before = house.fetch(anna, export.id, 3).await;
    let etag = before.headers[header::ETAG].to_str().expect("ASCII").to_owned();

    // The second goes to the shared library, where Anna still sees it, the third for good, the fourth to the trash.
    // The fifth gets another date, and one more arrives.
    assert_eq!(move_to(app, anna, &[photos[1].0], "shared").await.status, StatusCode::NO_CONTENT);
    for change in [
        json!({ "type": "trash", "assetIds": [photos[2].0, photos[3].0] }),
        json!({ "type": "deletePermanently", "assetIds": [photos[2].0] }),
        json!({ "type": "setCaptureTime", "assetIds": [photos[4].0], "local": "1990-01-01T00:00:00.000000000",
                "offsetSeconds": 0 }),
    ] {
        assert_eq!(command(app, anna, &change).await.status, StatusCode::OK, "{change}");
    }
    house.photo(anna, 7, "NEW.JPG", "2024:01:01 08:00:00").await;

    let mut found = BTreeSet::new();
    for part in [1, 2, 4, 5, 6] {
        let files = checked(&house.fetch(anna, export.id, part).await.body);
        assert_eq!(names(&files).len(), 1);
        assert!(names(&files)[0].contains("/2024/01/IMG"), "the folders are those of the day it was prepared");
        found.extend(originals(&files));
    }
    let expected = photos.iter().enumerate().filter(|(index, _)| *index != 2).map(|(_, (_, bytes))| bytes.clone());
    assert_eq!(found, expected.collect());
    assert_eq!(refusal(&house.fetch(anna, export.id, 3).await), no_export(), "its only photo is deleted");
    assert_eq!(house.resume(anna, export.id, 3, "bytes=10-", &etag).await.status, StatusCode::NOT_FOUND);

    let next = house.export(anna, 1 << 30).await;
    assert_eq!((next.photos, house.exports(anna).await.len()), (4, 1), "a new export takes the place of the old one");
    assert!(!house.dir(export.id).exists());
}

#[tokio::test]
async fn the_picture_of_an_edit_is_that_of_the_day_the_export_was_prepared() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let (asset, original) = house.photo(anna, 1, "IMG_1.JPG", "2024:01:01 08:00:00").await;
    let picture = house.turned(anna, asset).await;
    let export = house.export(anna, 1 << 30).await;
    let before = house.fetch(anna, export.id, 1).await;
    let etag = before.headers[header::ETAG].to_str().expect("ASCII").to_owned();
    let files = checked(&before.body);
    let folder = "Elea-library-of-anna/2024/01";
    assert_eq!(names(&files), [format!("{folder}/IMG_1.JPG"), format!("{folder}/IMG_1.edited.jpg")]);
    assert_eq!(files[&format!("{folder}/IMG_1.JPG")], original);
    let exported = &files[&format!("{folder}/IMG_1.edited.jpg")];
    assert!(exported.ends_with(&picture[2..]) && exported.len() > picture.len(), "it says when it was taken");
    let sidecar: Value = serde_json::from_slice(&files[&format!("{folder}/IMG_1.JPG.json")]).expect("a sidecar");
    let ready = json!({
        "state": "ready", "file": "IMG_1.edited.jpg", "size": exported.len(), "sha256": Sha256::of(exported).to_string(),
    });
    assert_eq!(sidecar["editedPicture"], ready);
    assert_eq!(export.parts[0].size, u64::try_from(before.body.len()).expect("small"));

    let old = house.drawn(asset).await;
    assert_eq!(std::fs::read(&old).expect("a picture"), picture, "that of the server says nothing");
    assert_ne!(house.turned(anna, asset).await, picture);
    assert!(!old.exists(), "the server keeps the newest picture only");
    let edited_anew = house.resume(anna, export.id, 1, "bytes=9000-", &etag).await;
    assert_eq!(edited_anew.status, StatusCode::PARTIAL_CONTENT);
    assert!(edited_anew.body == before.body[9000..], "other bytes");

    command(app, anna, &json!({ "type": "resetPhotoEdit", "assetIds": [asset] })).await;
    run_now(app.state(), Job::DrawEdit(DrawEdit { asset })).await.expect("removed");
    assert!(house.fetch(anna, export.id, 1).await.body == before.body, "other bytes");

    let next = house.export(anna, 1 << 30).await;
    let files = checked(&house.fetch(anna, next.id, 1).await.body);
    assert_eq!(names(&files), [format!("{folder}/IMG_1.JPG")], "a new export knows of no edit");
    assert!(!house.dir(export.id).exists());
}

#[tokio::test]
async fn the_part_of_a_trimmed_video_is_beside_the_whole() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let file = fixtures::colours(house.media.path(), "a.mp4", 0);
    let asset = app.ingest(&anna.id, &file, ResourceRole::Video, "MVI_1.MP4").await;
    let trim = json!({ "startMs": 2000, "endMs": 3900 });
    command(app, anna, &json!({ "type": "setVideoTrim", "assetId": asset, "trim": trim })).await;
    run_now(app.state(), Job::CutVideo(CutVideo { asset })).await.expect("cut");

    let export = house.export(anna, 1 << 30).await;
    command(app, anna, &json!({ "type": "resetVideoTrim", "assetIds": [asset] })).await;
    run_now(app.state(), Job::CutVideo(CutVideo { asset })).await.expect("removed");

    let files = checked(&house.fetch(anna, export.id, 1).await.body);
    let folder = "Elea-library-of-anna/2024/06";
    let (whole, part) = (format!("{folder}/MVI_1.MP4"), format!("{folder}/MVI_1.trimmed.mp4"));
    assert_eq!(names(&files), [whole.clone(), part.clone()]);
    assert_eq!(files[&whole], std::fs::read(file).expect("the video"));
    assert_eq!(colours(&files[&part]), ["green"]);
}

#[tokio::test]
async fn a_picture_that_is_gone_from_an_export_is_left_out_and_one_goes_with_its_photo() {
    let house = household().await;
    let anna = &house.anna;
    let mut photos = Vec::new();
    for seed in 1..=2 {
        let photo = house.photo(anna, seed, &format!("IMG_{seed}.JPG"), &format!("2024:01:0{seed} 08:00:00")).await;
        house.turned(anna, photo.0).await;
        photos.push(photo);
    }
    let export = house.export(anna, 1 << 30).await;
    let whole = house.fetch(anna, export.id, 1).await;
    let etag = whole.headers[header::ETAG].to_str().expect("ASCII").to_owned();
    assert_eq!(names(&checked(&whole.body)).len(), 4);

    std::fs::write(house.dir(export.id).join(format!("pictures/{}.jpg", photos[0].0)), "cut").expect("damaged");
    let without = house.resume(anna, export.id, 1, "bytes=5000-", &etag).await;
    assert_eq!(without.status, StatusCode::OK, "all of it, not the rest of another archive");
    let files = checked(&without.body);
    let folder = "Elea-library-of-anna/2024/01";
    let left = ["IMG_1.JPG", "IMG_2.JPG", "IMG_2.edited.jpg"].map(|name| format!("{folder}/{name}"));
    assert_eq!(names(&files), left);

    for kind in ["trash", "deletePermanently"] {
        command(&house.app, anna, &json!({ "type": kind, "assetIds": [photos[1].0] })).await;
    }
    let files = checked(&house.fetch(anna, export.id, 1).await.body);
    assert_eq!(names(&files), [format!("{folder}/IMG_1.JPG")]);
}

#[tokio::test]
async fn an_export_has_copies_of_edited_pictures_until_it_goes() {
    let house = household().await;
    let anna = &house.anna;
    let (whole, _) = house.photo(anna, 1, "IMG_1.JPG", "2024:01:02 08:00:00").await;
    let (broken, _) = house.photo(anna, 2, "IMG_2.JPG", "2024:01:03 08:00:00").await;
    house.turned(anna, whole).await;
    let size = house.turned(anna, broken).await.len();
    std::fs::write(house.drawn(broken).await, vec![b'x'; size]).expect("broken");

    let export = house.export(anna, 1_000_000_000).await;
    let pictures = house.dir(export.id).join("pictures");
    let kept: BTreeSet<_> = std::fs::read_dir(&pictures)
        .expect("copies")
        .map(|entry| entry.expect("a copy").file_name().into_string().expect("a name"))
        .collect();
    assert_eq!(kept, [format!("{whole}.jpg"), format!("{broken}.jpg")].into(), "nothing half-written is left");

    let files = house.unpacked(anna, &export).await;
    let folder = "Elea-library-of-anna/2024/01";
    assert_eq!(files[&format!("{folder}/IMG_2.edited.jpg")], vec![b'x'; size]);
    let failed = |name: &str| {
        let sidecar: Value = serde_json::from_slice(&files[&format!("{folder}/{name}.json")]).expect("a sidecar");
        sidecar["editedPicture"].get("metadataFailed").cloned()
    };
    assert_eq!((failed("IMG_1.JPG"), failed("IMG_2.JPG")), (None, Some(json!(true))));

    let deleted =
        house.app.send(request(Method::DELETE, &format!("/api/exports/{}", export.id)).session(anna).empty()).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert!(!house.dir(export.id).exists());
    assert!(house.drawn(whole).await.exists(), "the picture of the server stays");
}

#[tokio::test]
async fn an_edit_that_is_not_drawn_is_said_in_the_text_file() {
    let house = household().await;
    let anna = &house.anna;
    let mut photos = Vec::new();
    for (seed, name) in (1..).zip(["PENDING.JPG", "FAILED.JPG", "GONE.JPG"]) {
        let (asset, _) = house.photo(anna, seed, name, "2024:01:01 08:00:00").await;
        house.turned(anna, asset).await;
        photos.push(asset);
    }
    for (state, asset) in [("pending", photos[0]), ("failed", photos[1])] {
        house.app.sql("UPDATE edits SET state = ?1 WHERE asset_id = ?2", [state.to_owned(), asset.to_string()]).await;
    }
    std::fs::remove_file(house.drawn(photos[2]).await).expect("gone");

    let export = house.export(anna, 1 << 30).await;
    let files = checked(&house.fetch(anna, export.id, 1).await.body);

    assert_eq!(names(&files).len(), 3, "the originals only");
    for (name, state) in [("PENDING", "pending"), ("FAILED", "failed"), ("GONE", "pending")] {
        let sidecar = &files[&format!("Elea-library-of-anna/2024/01/{name}.JPG.json")];
        let sidecar: Value = serde_json::from_slice(sidecar).expect("a sidecar");
        assert_eq!(sidecar["editedPicture"], json!({ "state": state }), "{name}");
        assert_eq!(sidecar["edit"]["quarterTurns"], 1);
    }
}

#[tokio::test]
async fn a_download_starts_over_when_its_part_changed_meanwhile() {
    let house = household().await;
    let anna = &house.anna;
    let (kept, bytes) = house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    let (gone, _) = house.photo(anna, 2, "B.JPG", "2024:01:02 08:00:00").await;
    let export = house.export(anna, 1 << 30).await;
    let etag = house.fetch(anna, export.id, 1).await.headers[header::ETAG].to_str().expect("ASCII").to_owned();
    for kind in ["trash", "deletePermanently"] {
        command(&house.app, anna, &json!({ "type": kind, "assetIds": [gone] })).await;
    }

    let again = house.resume(anna, export.id, 1, "bytes=5000-", &etag).await;

    assert_eq!(again.status, StatusCode::OK, "all of it, not the rest of another archive");
    assert_ne!(again.headers[header::ETAG], *etag);
    assert_eq!(originals(&checked(&again.body)), BTreeSet::from([bytes]), "{kept}");
}

#[tokio::test]
async fn names_that_differ_only_in_case_or_are_very_long_stay_apart_across_parts() {
    let house = household().await;
    let long = format!("{}.jpg", "ö".repeat(400));
    let mut photos = BTreeSet::new();
    for (seed, name) in (1..).zip(["IMG_1.JPG", "img_1.jpg", "Img_1.Jpg", &long, &long.to_uppercase(), "a/../b.jpg"]) {
        photos.insert(house.photo(&house.anna, seed, name, &format!("2024:01:0{seed} 08:00:00")).await.1);
    }

    let export = house.export(&house.anna, 1).await;
    let files = house.unpacked(&house.anna, &export).await;

    assert_eq!(export.parts.len(), 6);
    assert_eq!(originals(&files), photos);
    assert_eq!(files.keys().map(|name| name.to_lowercase()).collect::<BTreeSet<_>>().len(), files.len());
    for name in files.keys() {
        assert!(name.split('/').all(|part| part.len() <= 255 && part != ".."), "{name}");
    }
}

#[tokio::test]
async fn an_original_that_is_gone_is_left_out_and_counted() {
    let house = household().await;
    let anna = &house.anna;
    let (_, before) = house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    let (_, later) = house.photo(anna, 2, "B.JPG", "2024:01:02 08:00:00").await;
    let (_, whole) = house.photo(anna, 3, "C.JPG", "2024:01:03 08:00:00").await;
    let original = |bytes: &[u8]| house.app.state().storage().original_path(Sha256::of(bytes));
    std::fs::remove_file(original(&before)).expect("lost");

    let export = house.export(anna, 1 << 30).await;
    std::fs::remove_file(original(&later)).expect("lost");
    let files = checked(&house.fetch(anna, export.id, 1).await.body);

    assert_eq!((export.photos, export.missing), (3, 1));
    assert_eq!(originals(&files), BTreeSet::from([whole]));
    assert_eq!(files.keys().filter(|name| is_sidecar(name)).count(), 3, "what is known about them is there");
}

#[tokio::test]
async fn only_its_user_reaches_an_export() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let ben = app.sign_up("ben", true).await;
    house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    let export = house.export(anna, 1 << 30).await;

    assert_eq!(house.exports(&ben).await, []);
    assert_eq!(refusal(&house.fetch(&ben, export.id, 1).await), no_export(), "not even for an admin");
    let delete = |session: &Session| request(Method::DELETE, &format!("/api/exports/{}", export.id)).session(session);
    assert_eq!(refusal(&app.send(delete(&ben).empty()).await), no_export());
    for path in ["/api/exports".to_owned(), uri(export.id, 1)] {
        let nobody = app.send(request(Method::GET, &path).empty()).await;
        assert_eq!(nobody.status, StatusCode::UNAUTHORIZED, "{path}");
    }
    for part in [0, 2, u32::MAX] {
        assert_eq!(refusal(&house.fetch(anna, export.id, part).await), no_export());
    }
    let others = house.create(&ben, house.library(anna).await, 1_000_000_000).await;
    assert_eq!(refusal(&others), (StatusCode::NOT_FOUND, "library_not_found".to_owned()));

    assert_eq!(app.send(delete(anna).empty()).await.status, StatusCode::NO_CONTENT);
    assert_eq!(refusal(&house.fetch(anna, export.id, 1).await), no_export());
    assert_eq!(refusal(&app.send(delete(anna).empty()).await), no_export());
}

#[tokio::test]
async fn what_a_user_hides_comes_along_only_when_asked_and_only_while_its_area_is_open() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let mut photos = Vec::new();
    for seed in 1..=3 {
        photos.push(house.photo(anna, seed, "IMG.JPG", &format!("2024:01:0{seed} 08:00:00")).await);
    }
    let cube = "LUT_1D_SIZE 2\n0.5 0.5 0.5\n0.5 0.5 0.5\n";
    let import = request(Method::POST, "/api/presets/import").session(anna).header("elea-filename", "Grey.cube");
    let look = app.send(import.body("application/octet-stream", cube)).await.json()["presets"][0].clone();
    let change = json!({ "type": "adjustPhotos", "assetIds": [photos[0].0], "adjustments": look["adjustments"],
                         "strength": 100, "mode": "replace" });
    assert_eq!(command(app, anna, &change).await.status, StatusCode::OK);
    let deleted = json!({ "presetIds": [look["id"]] });
    app.send(request(Method::POST, "/api/presets/delete").session(anna).json(&deleted)).await;
    let earlier = house.export(anna, 1 << 30).await;
    // Which of the photos there are, and whether the look of the first.
    let holds = |files: &Files| {
        let photos = photos.iter().map(|(_, photo)| files.values().any(|file| file == photo));
        (photos.collect::<Vec<_>>(), files.keys().any(|name| name.contains("/looks/")))
    };
    let held = async |export: &Export| house.unpacked(anna, export).await;

    let hide = json!({ "type": "hide", "assetIds": [photos[0].0, photos[1].0] });
    assert_eq!(command(app, anna, &hide).await.status, StatusCode::OK);

    let only_the_last = (vec![false, false, true], false);
    assert_eq!(holds(&held(&earlier).await), only_the_last, "an export from before goes without them");
    let without = house.export(anna, 1 << 30).await;
    assert_eq!((without.photos, without.includes_hidden), (1, false));
    assert_eq!(holds(&held(&without).await), only_the_last);

    let library = house.library(anna).await;
    let order = json!({ "libraryId": library, "partBytes": 1_000_000_000, "includeHidden": true });
    let create = async || app.send(request(Method::POST, "/api/exports").session(anna).json(&order)).await;
    let closed = (StatusCode::FORBIDDEN, "confirmation_required".to_owned());
    assert_eq!(refusal(&create().await), closed);
    let open = json!({ "password": PASSWORD, "purpose": "hidden" });
    let opened = app.send(request(Method::POST, "/api/me/confirmation").session(anna).json(&open)).await;
    assert_eq!(opened.status, StatusCode::NO_CONTENT);
    let started = create().await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{:?}", started.body);
    let whole = house.settled(anna, started.json()["id"].as_str().expect("an id").parse().expect("a UUID")).await;
    assert_eq!((whole.state, whole.photos, whole.includes_hidden), (ExportState::Ready, 3, true));
    assert_eq!(holds(&held(&whole).await), (vec![true; 3], true));

    app.send(request(Method::DELETE, "/api/hidden/open").session(anna).empty()).await;

    let told = house.exports(anna).await;
    let locked =
        Export { state: ExportState::Locked, expires_at: None, photos: 0, size: 0, parts: Vec::new(), ..whole.clone() };
    assert_eq!(told, [locked]);
    assert_eq!(refusal(&house.fetch(anna, whole.id, 1).await), closed);
    let ben = app.sign_up("ben", false).await;
    assert_eq!(refusal(&house.fetch(&ben, whole.id, 1).await), no_export(), "nobody else learns why");
    let delete = request(Method::DELETE, &format!("/api/exports/{}", whole.id)).session(anna);
    assert_eq!(app.send(delete.empty()).await.status, StatusCode::NO_CONTENT, "it can go unseen");
}

#[tokio::test]
async fn what_one_member_hides_is_in_the_export_of_another() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let ben = app.sign_up("ben", false).await;
    shared_with(app, anna, &[&ben]).await;
    let (asset, bytes) = house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    move_to(app, anna, &[asset], "shared").await;
    command(app, &ben, &json!({ "type": "hide", "assetIds": [asset] })).await;
    let shared = house.shared().await;

    let bens = house.export_of(&ben, shared, 1 << 30).await;
    let annas = house.export_of(anna, shared, 1 << 30).await;

    assert_eq!((bens.photos, bens.parts.len()), (0, 0));
    assert_eq!(originals(&house.unpacked(anna, &annas).await), BTreeSet::from([bytes]));
}

#[tokio::test]
async fn each_member_takes_the_shared_library_with_their_own_albums() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let (ben, carl) = (app.sign_up("ben", false).await, app.sign_up("carl", false).await);
    shared_with(app, anna, &[&ben]).await;
    let (asset, bytes) = house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    house.photo(anna, 2, "OWN.JPG", "2024:01:01 08:00:00").await;
    move_to(app, anna, &[asset], "shared").await;
    for (user, name) in [(anna, "Anna's"), (&ben, "Ben's")] {
        let album = Uuid::now_v7();
        command(app, user, &json!({ "type": "createAlbum", "albumId": album, "name": name })).await;
        command(app, user, &json!({ "type": "addToAlbum", "albumId": album, "assetIds": [asset] })).await;
    }
    let shared = house.shared().await;

    let export = house.export_of(&ben, shared, 1 << 30).await;
    let files = house.unpacked(&ben, &export).await;

    assert_eq!(originals(&files), BTreeSet::from([bytes]));
    let sidecar: Value = serde_json::from_slice(&files["Elea-shared-library/2024/01/A.JPG.json"]).expect("a sidecar");
    assert_eq!(sidecar["albums"], json!(["Ben's"]));
    let refused = house.create(&carl, shared, 1_000_000_000).await;
    assert_eq!(refusal(&refused), (StatusCode::NOT_FOUND, "library_not_found".to_owned()));

    app.sql("DELETE FROM library_members WHERE user_id = ?1 AND library_id = ?2", [ben.id.clone(), shared.to_string()])
        .await;
    assert_eq!(refusal(&house.fetch(&ben, export.id, 1).await), no_export(), "who left sees nothing of it");
}

#[tokio::test]
async fn signing_out_ends_a_running_download_and_four_run_at_once() {
    let house = household().await;
    let anna = &house.anna;
    let (_, bytes) = house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    // So large that it cannot arrive before the server notices the sign-out. It is made of holes.
    let size = 1 << 30;
    let sha256 = Sha256::of(b"a long video");
    let path = house.app.state().storage().original_path(sha256);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::File::create(path).and_then(|file| file.set_len(size)).expect("original");
    let size = i64::try_from(size).expect("small");
    house.app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, ?2, 0)", (sha256.to_string(), size)).await;
    let old = Sha256::of(&bytes).to_string();
    house.app.sql("UPDATE resources SET blob_sha256 = ?1 WHERE blob_sha256 = ?2", [sha256.to_string(), old]).await;
    let export = house.export(anna, 1 << 31).await;
    let open = || house.app.open(request(Method::GET, &uri(export.id, 1)).session(anna).empty());
    let mut running = Vec::new();
    for _ in 0..4 {
        running.push(open().await);
    }

    let fifth = house.fetch(anna, export.id, 1).await;
    let signed_out = house.app.send(request(Method::DELETE, "/api/auth/session").session(anna).empty()).await;

    assert_eq!(refusal(&fifth), (StatusCode::TOO_MANY_REQUESTS, "too_many_downloads".to_owned()));
    assert_eq!(signed_out.status, StatusCode::NO_CONTENT);
    for response in running {
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.into_body().collect().await.is_err(), "the body ends with an error");
    }
    assert_eq!(house.fetch(anna, export.id, 1).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn one_export_is_prepared_at_a_time_for_a_user() {
    let house = household().await;
    let (app, anna) = (&house.app, &house.anna);
    let ben = app.sign_up("ben", false).await;
    shared_with(app, anna, &[&ben]).await;
    let turn = app.state().exports().turn.clone().lock_owned().await;
    let (own, shared) = (house.library(anna).await, house.shared().await);

    let started = house.create(anna, own, 1_000_000_000).await;
    let second = house.create(anna, shared, 1_000_000_000).await;
    let other = house.create(&ben, shared, 1_000_000_000).await;
    let running = house.exports(anna).await;
    let id: Uuid = started.json()["id"].as_str().and_then(|id| id.parse().ok()).expect("an id");
    let delete = request(Method::DELETE, &format!("/api/exports/{id}")).session(anna).empty();
    let too_early = app.send(delete).await;
    drop(turn);

    assert_eq!((started.status, other.status), (StatusCode::ACCEPTED, StatusCode::ACCEPTED));
    assert_eq!(refusal(&second), (StatusCode::CONFLICT, "export_running".to_owned()));
    assert_eq!(running.iter().map(|export| export.state).collect::<Vec<_>>(), [ExportState::Preparing]);
    assert_eq!(refusal(&too_early), no_export());
    let export = house.settled(anna, id).await;
    assert_eq!((export.state, export.photos, export.parts.len()), (ExportState::Ready, 0, 0), "an empty library");
}

#[tokio::test]
async fn parts_of_an_odd_size_are_refused() {
    let house = household().await;
    let library = house.library(&house.anna).await;

    for size in [0, 99_999_999, 100_000_000_001, u64::MAX] {
        let refused = house.create(&house.anna, library, size).await;
        assert_eq!(refusal(&refused), (StatusCode::BAD_REQUEST, "invalid_part_size".to_owned()), "{size}");
    }
}

#[tokio::test]
async fn an_export_runs_out_and_is_cleaned_up_with_what_a_crash_left() {
    let house = household().await;
    let anna = &house.anna;
    house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    let export = house.export(anna, 1 << 30).await;
    let root = house.app.state().derived().exports_dir();
    std::fs::create_dir(root.join(".preparing-abc")).expect("leftover");
    house.age(export.id, KEPT_DAYS - 1);

    run_now(house.app.state(), Job::Prune).await.expect("cleaned");
    assert_eq!(house.exports(anna).await.len(), 1);
    assert!(!root.join(".preparing-abc").exists());

    house.age(export.id, KEPT_DAYS);
    assert_eq!(house.exports(anna).await, []);
    assert_eq!(refusal(&house.fetch(anna, export.id, 1).await), no_export());
    clean(house.app.state()).await.expect("cleaned");
    assert_eq!(std::fs::read_dir(root).expect("read").count(), 0);
}

#[tokio::test]
async fn a_full_disk_refuses_an_export_and_a_failed_one_leaves_the_earlier() {
    let free = Arc::new(AtomicU64::new(1 << 39));
    let house = with(TestApp::with_free_space(free.clone())).await;
    let anna = &house.anna;
    house.photo(anna, 1, "A.JPG", "2024:01:01 08:00:00").await;
    let earlier = house.export(anna, 1 << 30).await;
    let library = house.library(anna).await;

    free.store(0, Ordering::SeqCst);
    let refused = house.create(anna, library, 1_000_000_000).await;
    assert_eq!(refusal(&refused), (StatusCode::INSUFFICIENT_STORAGE, "insufficient_storage".to_owned()));
    free.store(1 << 39, Ordering::SeqCst);

    let edited = house.photo(anna, 2, "B.JPG", "2024:01:02 08:00:00").await.0;
    house.turned(anna, edited).await;
    house.app.sql("UPDATE edits SET size = ?1", [(1_i64 << 39).to_string()]).await;
    let refused = house.create(anna, library, 1_000_000_000).await;
    assert_eq!(refused.status, StatusCode::INSUFFICIENT_STORAGE, "the export gets copies of edited pictures");
    command(&house.app, anna, &json!({ "type": "resetPhotoEdit", "assetIds": [edited] })).await;

    let root = house.app.state().derived().exports_dir();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o500)).expect("read-only");
    let started = house.create(anna, library, 1_000_000_000).await;
    assert_eq!(started.status, StatusCode::ACCEPTED);
    let id: Uuid = started.json()["id"].as_str().and_then(|id| id.parse().ok()).expect("an id");
    let failed = house.settled(anna, id).await;
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).expect("writable");

    assert_eq!((failed.state, failed.error.as_deref()), (ExportState::Failed, Some("internal")));
    assert_eq!(house.exports(anna).await.iter().map(|export| export.id).collect::<Vec<_>>(), [id, earlier.id]);
    assert_eq!(house.fetch(anna, earlier.id, 1).await.status, StatusCode::OK);
    let dismissed = request(Method::DELETE, &format!("/api/exports/{id}")).session(anna).empty();
    assert_eq!(house.app.send(dismissed).await.status, StatusCode::NO_CONTENT);
    assert_eq!(house.exports(anna).await.len(), 1);
}
