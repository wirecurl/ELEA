use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use super::archive::tests::{tgz, zip};
use crate::api::{album_assets, ids, link, listed_albums, share};
use crate::db;
use crate::jobs::{self, Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, fixtures, request};

mod automatic;
mod parts;
mod xmp;

/// A file of an archive: its path and its bytes.
type File = (String, Vec<u8>);

const PHOTOS: &str = "Takeout/Google Fotos";

fn file(path: &str, bytes: impl Into<Vec<u8>>) -> File {
    (format!("{PHOTOS}/{path}"), bytes.into())
}

/// What looks like a JPEG; `text` makes it another one.
fn photo(text: &str) -> Vec<u8> {
    [b"\xff\xd8\xff\xe1", text.as_bytes()].concat()
}

fn movie(text: &str) -> Vec<u8> {
    [b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom", text.as_bytes()].concat()
}

/// Google's description of a photo, with more than its title and time in `more`.
fn described(title: &str, taken_at: i64, more: &Value) -> Vec<u8> {
    let mut description = json!({
        "title": title,
        "description": "",
        "photoTakenTime": { "timestamp": taken_at.to_string() },
        "geoData": { "latitude": 0.0, "longitude": 0.0, "altitude": 0.0 },
    });
    let (Some(description), Some(more)) = (description.as_object_mut(), more.as_object()) else { panic!("objects") };
    description.extend(more.clone());
    serde_json::to_vec(description).expect("JSON")
}

fn album(title: &str) -> Vec<u8> {
    json!({ "title": title, "description": "", "access": "", "date": { "timestamp": "0" } }).to_string().into_bytes()
}

fn zipped(files: &[File]) -> Vec<u8> {
    zip(&files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect::<Vec<_>>())
}

fn gzipped(files: &[File]) -> Vec<u8> {
    tgz(&files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect::<Vec<_>>())
}

/// Starts an import of uploaded files and returns its id.
pub async fn import(app: &TestApp, session: &Session) -> String {
    let created = app.send(request(Method::POST, "/api/imports").session(session).json(&json!({}))).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    created.json()["id"].as_str().expect("id").to_owned()
}

pub async fn show(app: &TestApp, session: &Session, import: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/imports/{import}")).session(session).empty()).await
}

async fn upload(app: &TestApp, session: &Session, import: &str, name: &str, bytes: Vec<u8>) {
    let encoded: String = url::form_urlencoded::byte_serialize(name.as_bytes()).collect::<String>().replace('+', "%20");
    let answer = app
        .send(
            request(Method::POST, &format!("/api/imports/{import}/files"))
                .session(session)
                .header("Elea-Filename", encoded)
                .header("Elea-Created", "2020-02-02T12:00:00Z")
                .header("Upload-Complete", "?1")
                .header(header::CONTENT_LENGTH, bytes.len().to_string())
                .body("application/octet-stream", bytes),
        )
        .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{name}: {:?}", answer.body);
}

async fn step(app: &TestApp, session: &Session, import: &str, step: &str) -> TestResponse {
    app.send(request(Method::POST, &format!("/api/imports/{import}/{step}")).session(session).empty()).await
}

/// Lets the server go on with the import and returns it afterwards.
async fn work(app: &TestApp, session: &Session, import: &str) -> Value {
    let job = Job::Import(jobs::Import { import: import.parse().expect("an id") });
    run_now(app.state(), job).await.expect("the work");
    show(app, session, import).await.json()
}

/// Uploads the files, has them looked through and returns the import with its preview.
pub async fn scanned(app: &TestApp, session: &Session, files: Vec<(&str, Vec<u8>)>) -> Value {
    let import = import(app, session).await;
    for (name, bytes) in files {
        upload(app, session, &import, name, bytes).await;
    }
    let scanning = step(app, session, &import, "scan").await;
    assert_eq!((scanning.status, scanning.json()["state"].as_str()), (StatusCode::OK, Some("scanning")));
    let ready = work(app, session, &import).await;
    assert_eq!((ready["state"].as_str(), &ready["problem"]), (Some("ready"), &Value::Null), "{ready}");
    ready
}

/// The preview without what is zero or empty.
fn found(import: &Value) -> Value {
    let Some(preview) = import["preview"].as_object() else { panic!("no preview: {import}") };
    let is_empty = |value: &Value| value == &json!(0) || value == &json!([]) || value == &json!(false);
    preview.iter().filter(|(_, value)| !is_empty(value)).map(|(key, value)| (key.clone(), value.clone())).collect()
}

/// What `column` is for each path, in the order of the paths.
async fn entries(app: &TestApp, column: &'static str) -> Vec<(String, String)> {
    app.store()
        .read(move |conn| {
            let mut statement = conn.prepare(&format!(
                "SELECT e.path, coalesce(({column}), '') || '' FROM import_entries e ORDER BY e.path, e.id"
            ))?;
            let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok::<_, crate::error::Error>(rows.collect::<Result<_, _>>()?)
        })
        .await
        .expect("the entries")
}

/// A Takeout as Google packs it: descriptions in other parts than their photos, albums that repeat photos of a year.
fn takeout() -> [Vec<File>; 2] {
    let year = "Fotos von 2019";
    [
        vec![
            ("Takeout/Archiv_Übersicht.html".to_owned(), b"<html></html>".to_vec()),
            file(&format!("{year}/Metadaten.json"), album(year)),
            file(&format!("{year}/IMG_1.jpg"), photo("one")),
            file(&format!("{year}/IMG_2.jpg.json"), described("IMG_2.jpg", 1_561_939_200, &json!({}))),
            file(&format!("{year}/IMG_2-bearbeitet.jpg"), photo("two, edited")),
            file(&format!("{year}/IMG_3.HEIC"), photo("three")),
            file(&format!("{year}/IMG_3.MP4"), movie("three")),
            file("Urlaub/Metadaten.json", album("Urlaub")),
            file("Urlaub/IMG_1.jpg", photo("one")),
            file("Papierkorb/IMG_9.jpg", photo("nine")),
        ],
        vec![
            file(
                &format!("{year}/IMG_1.jpg.supplemental-metadata.json"),
                described("IMG_1.jpg", 1_561_939_100, &json!({ "favorited": true })),
            ),
            file(&format!("{year}/IMG_2.jpg"), photo("two")),
            file(
                &format!("{year}/IMG_3.HEIC.supplemental-meta.json"),
                described("IMG_3.HEIC", 1_561_939_300, &json!({ "archived": true })),
            ),
            file(&format!("{year}/IMG_4.jpg"), photo("four 2019:07:01 12:00:00")),
            file(&format!("{year}/IMG_4.jpg.json"), described("IMG_4.jpg", 0, &json!({ "trashed": true }))),
            file(&format!("{year}/IMG_5.jpg.json"), described("IMG_5.jpg", 1_561_939_500, &json!({}))),
            file("Urlaub(1)/Metadaten.json", album("Urlaub")),
            file("Urlaub(1)/IMG_2.jpg", photo("two")),
            file(
                "Urlaub(1)/Oma.jpg.json",
                described("Oma.jpg", 1_561_939_600, &json!({ "googlePhotosOrigin": { "fromSharedAlbum": {} } })),
            ),
            file("Urlaub(1)/Oma.jpg", photo("oma")),
        ],
    ]
}

#[tokio::test]
async fn the_preview_counts_a_takeout_across_its_parts() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let [first, third] = takeout();

    let ready = scanned(
        &app,
        &anna,
        vec![("takeout-2026-1-001.zip", zipped(&first)), ("takeout-2026-1-003.tgz", gzipped(&third))],
    )
    .await;

    let sizes: usize = [photo("one"), photo("two"), photo("two, edited"), photo("three"), movie("three"), photo("oma")]
        .iter()
        .map(Vec::len)
        .sum();
    assert_eq!(
        found(&ready),
        json!({
            "takeout": true, "photos": 4, "albums": 2, "newBytes": sizes, "fromOthers": 1, "archived": 1,
            "trashed": 2, "otherFiles": 1, "withoutFile": 1,
            "missingParts": ["takeout-2026-1-002.tgz"],
        })
    );
    assert_eq!(ready["files"]["scanned"], 2);
    let parts = entries(&app, "SELECT o.name || ' ' || e.part_role FROM import_entries o WHERE o.id = e.part_of").await;
    let parts: Vec<_> = parts.iter().filter(|(_, of)| !of.is_empty()).collect();
    let in_year = |name: &str| format!("{PHOTOS}/Fotos von 2019/{name}");
    assert_eq!(
        parts,
        [
            &(in_year("IMG_2-bearbeitet.jpg"), "IMG_2.jpg edited".to_owned()),
            &(in_year("IMG_3.MP4"), "IMG_3.HEIC motion".to_owned())
        ]
    );
    let titles = app.query_text("SELECT group_concat(directory || '=' || title, ';') FROM import_albums").await;
    assert_eq!(titles, format!("{PHOTOS}/Urlaub=Urlaub;{PHOTOS}/Urlaub(1)=Urlaub"));
}

#[tokio::test]
async fn folders_and_plain_archives_need_no_descriptions() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let archive = zip(&[
        ("DCIM/a.jpg", &photo("a 2019:07:01 12:00:00")),
        ("DCIM/b.jpg", &photo("b")),
        ("DCIM/notes.txt", b"notes"),
        ("DCIM/inner.zip", b"PK\x03\x04"),
        ("DCIM/empty.jpg", b""),
        ("../../evil.jpg", &photo("evil")),
        (".DS_Store", b"x"),
        ("__MACOSX/._a.jpg", b"x"),
    ]);

    let ready = scanned(
        &app,
        &anna,
        vec![
            ("Alte Platte.zip", archive),
            ("Bilder/Urlaub/c.jpg", photo("c")),
            ("Bilder/Urlaub/a copy.jpg", photo("a 2019:07:01 12:00:00")),
            ("Bilder/Urlaub/clip.mp4", movie("clip")),
            ("broken.zip", b"PK\x03\x04 and no more".to_vec()),
        ],
    )
    .await;

    assert_eq!(
        found(&ready),
        json!({
            "photos": 3, "videos": 1, "albums": 2, "withoutDate": 3, "unreadable": 1, "otherFiles": 2,
            "newBytes": photo("a 2019:07:01 12:00:00").len() + 2 * photo("b").len() + movie("clip").len(),
            "brokenArchives": ["broken.zip"],
        })
    );
    let reasons: Vec<_> = entries(&app, "e.outcome || ' ' || e.reason")
        .await
        .into_iter()
        .filter(|(_, reason)| !reason.is_empty())
        .collect();
    let expected = [
        ("../../evil.jpg", "skipped unsafePath"),
        ("DCIM/empty.jpg", "failed empty"),
        ("DCIM/inner.zip", "skipped archiveInside"),
        ("DCIM/notes.txt", "skipped notMedia"),
    ];
    assert_eq!(reasons, expected.map(|(path, reason)| (path.to_owned(), reason.to_owned())));
}

#[tokio::test]
async fn copies_beyond_number_are_one_photo_and_are_matched_anew_with_more_files() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let mut files: Vec<File> =
        (0..1100).map(|copy| file(&format!("Album {}/{copy}.jpg", copy % 3), photo("one"))).collect();
    files.push(file("Album 0/6.jpg.json", described("6.jpg", 1_561_939_200, &json!({ "description": "Strand" }))));
    files.push(file("Album 0/9.jpg.json", described("9.jpg", 1_561_939_200, &json!({ "favorited": true }))));
    files.push(file("Album 0/metadata.json", album("Urlaub")));
    files.push(file("Album 0/other.jpg", photo("two")));
    let import = scanned(&app, &anna, vec![("takeout-001.zip", zipped(&files))]).await;
    let one = |photos: u32| json!({ "takeout": true, "photos": photos, "albums": 1, "newBytes": 14, "withoutDate": 1, "withoutData": 1 });
    assert_eq!(found(&import), one(2));

    let id = id_of(&import);
    let more = vec![file("Album 1/again.jpg", photo("one"))];
    upload(&app, &anna, id, "takeout-002.zip", zipped(&more)).await;
    assert_eq!(step(&app, &anna, id, "scan").await.status, StatusCode::OK);
    assert_eq!(found(&work(&app, &anna, id).await), one(2));

    let leader = "SELECT count(*) || ' ' || (l.facts ->> 'caption') || ' ' || (l.facts ->> 'favourite') \
                  FROM import_entries e JOIN import_entries l ON l.id = e.same_as GROUP BY l.id";
    assert_eq!(rows(&app, leader).await, ["1100 Strand 1"]);
}

#[tokio::test]
async fn photos_of_other_services_stay_out() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(
        &app,
        &anna,
        vec![(
            "takeout-001.zip",
            zipped(&[
                file("Fotos von 2019/a.jpg", photo("a")),
                file("Fotos von 2019/a.jpg.json", described("a.jpg", 1_561_939_200, &json!({}))),
                ("Takeout/Drive/Rechnung.jpg".to_owned(), photo("bill")),
            ]),
        )],
    )
    .await;
    assert_eq!(found(&ready), json!({ "takeout": true, "photos": 1, "otherFiles": 1, "newBytes": photo("a").len() }));
}

#[tokio::test]
async fn what_is_in_elea_or_was_deleted_there_is_recognised() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let dir = tempfile::tempdir().expect("a directory");
    let mut bytes = Vec::new();
    for (name, seed, session) in [("there.jpg", 1, &anna), ("trashed.jpg", 2, &anna), ("others.jpg", 3, &ben)] {
        let path = fixtures::picture(dir.path(), name, seed);
        bytes.push(std::fs::read(&path).expect("the picture"));
        let asset = app.upload(session, "photo", &path).await;
        if name == "trashed.jpg" {
            app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE id = ?1", [asset.to_string()])
                .await;
        }
    }
    let user = Uuid::parse_str(&app.query_text("SELECT id FROM users WHERE username = 'anna'").await).expect("an id");
    let gone = crate::storage::Sha256::of(&photo("gone")).to_string();
    app.sql("INSERT INTO deleted_files (user_id, sha256, deleted_at) VALUES (?1, ?2, 1)", (user.to_string(), gone))
        .await;

    let ready = scanned(
        &app,
        &anna,
        vec![
            ("there.jpg", bytes[0].clone()),
            ("trashed.jpg", bytes[1].clone()),
            ("others.jpg", bytes[2].clone()),
            ("gone.jpg", photo("gone")),
        ],
    )
    .await;

    let expected = json!({
        "photos": 4, "alreadyThere": 1, "deletedBefore": 2, "withoutDate": 1, "newBytes": bytes[2].len(),
    });
    assert_eq!(found(&ready), expected);
}

#[tokio::test]
async fn an_import_is_looked_through_once_it_is_complete_and_again_with_more_files() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let id = import(&app, &anna).await;
    assert_eq!(step(&app, &anna, &id, "scan").await.error(), "import_files_missing");
    let [first, second] = takeout();
    upload(&app, &anna, &id, "takeout-001.zip", zipped(&first)).await;
    let begun = app
        .send(
            request(Method::POST, &format!("/api/imports/{id}/files"))
                .session(&anna)
                .header("Elea-Filename", "b.jpg")
                .header("Upload-Complete", "?0")
                .header("Upload-Length", "9")
                .body("application/octet-stream", Vec::new()),
        )
        .await;
    assert_eq!(step(&app, &anna, &id, "scan").await.error(), "import_files_missing");
    let location = begun.headers.get("location").expect("an address").to_str().expect("ASCII").to_owned();
    app.send(request(Method::DELETE, &location).session(&anna).empty()).await;
    assert_eq!(step(&app, &ben, &id, "scan").await.error(), "import_not_found");
    assert_eq!(step(&app, &anna, &id, "scan").await.status, StatusCode::OK);
    assert_eq!(step(&app, &anna, &id, "scan").await.error(), "import_busy");
    let ready = work(&app, &anna, &id).await;
    assert_eq!((&ready["preview"]["photos"], &ready["preview"]["trashed"]), (&json!(3), &json!(1)));

    upload(&app, &anna, &id, "takeout-002.zip", zipped(&second)).await;
    let collecting = show(&app, &anna, &id).await.json();
    assert_eq!((collecting["state"].as_str(), &collecting["preview"]), (Some("collecting"), &Value::Null));
    assert_eq!(step(&app, &anna, &id, "scan").await.status, StatusCode::OK);
    let ready = work(&app, &anna, &id).await;
    assert_eq!((&ready["preview"]["photos"], &ready["preview"]["trashed"]), (&json!(4), &json!(2)));
}

#[tokio::test]
async fn an_interrupted_look_starts_over_and_a_deleted_import_ends_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = import(&app, &anna).await;
    let [first, _] = takeout();
    upload(&app, &anna, &id, "takeout-001.zip", zipped(&first)).await;
    step(&app, &anna, &id, "scan").await;
    // The server stopped after it had written some of what it found.
    app.sql(
        "INSERT INTO import_entries (import_id, file_id, position, path, directory, name, kind, size) \
         SELECT import_id, id, 2, 'half', 'half', 'half', 'photo', 1 FROM import_files",
        [],
    )
    .await;
    let ready = work(&app, &anna, &id).await;
    assert_eq!(ready["state"], "ready");
    assert_eq!(
        app.query_i64("SELECT count(*) FROM import_entries", []).await,
        i64::try_from(first.len()).expect("few")
    );

    let other = import_of(&app, "ben", &first).await;
    app.sql("DELETE FROM imports WHERE id = ?1", [other.clone()]).await;
    run_now(app.state(), Job::Import(jobs::Import { import: other.parse().expect("an id") })).await.expect("nothing");
}

async fn import_of(app: &TestApp, username: &str, files: &[File]) -> String {
    let session = app.sign_up(username, false).await;
    let id = import(app, &session).await;
    upload(app, &session, &id, "takeout-001.zip", zipped(files)).await;
    step(app, &session, &id, "scan").await;
    id
}

#[tokio::test]
async fn imports_take_turns_and_a_failure_is_told_and_tried_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let id = import(&app, &anna).await;
    let [first, _] = takeout();
    upload(&app, &anna, &id, "takeout-001.zip", zipped(&first)).await;
    step(&app, &anna, &id, "scan").await;

    let working = app.state().imports().take(Uuid::now_v7()).expect("the turn");
    let waiting = work(&app, &anna, &id).await;
    assert_eq!((waiting["state"].as_str(), &waiting["waiting"]), (Some("scanning"), &json!(true)));
    let queued = "SELECT count(*) FROM jobs WHERE kind = 'import' AND state = 'queued'";
    assert_eq!(app.query_i64(queued, []).await, 1);
    drop(working);
    assert_eq!(show(&app, &anna, &id).await.json()["waiting"], false);

    let staged = app.state().storage().imports_dir().join(&id);
    let hidden = staged.with_extension("away");
    std::fs::rename(&staged, &hidden).expect("moved away");
    let failed = work(&app, &anna, &id).await;
    assert_eq!((failed["state"].as_str(), failed["problem"].as_str()), (Some("failed"), Some("internal")));
    std::fs::rename(&hidden, &staged).expect("moved back");
    assert_eq!(step(&app, &anna, &id, "scan").await.status, StatusCode::OK);
    assert_eq!(work(&app, &anna, &id).await["state"], "ready");
}

/// A picture that is not in any other archive of the tests, with these tags.
fn picture(seed: u32, tags: &[&str]) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a directory");
    let path = fixtures::picture(dir.path(), "picture.jpg", seed);
    if !tags.is_empty() {
        fixtures::tag(&path, tags);
    }
    std::fs::read(path).expect("the picture")
}

/// A picture cropped to a third of its width.
fn upright(seed: u32) -> Vec<u8> {
    let cropped = image::load_from_memory(&picture(seed, &[])).expect("the picture").crop_imm(0, 0, 100, 240);
    let mut bytes = std::io::Cursor::new(Vec::new());
    cropped.write_to(&mut bytes, image::ImageFormat::Jpeg).expect("a crop");
    bytes.into_inner()
}

fn clip() -> Vec<u8> {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::read(fixtures::video(dir.path(), "clip.mp4")).expect("the video")
}

pub const ALL: &str = r#"{"albums":true,"archived":true,"others":true,"library":null}"#;

/// Starts the import whose preview is there and lets the server bring everything in.
pub async fn brought(app: &TestApp, session: &Session, import: &str, options: &str) -> Value {
    let options: Value = serde_json::from_str(options).expect("JSON");
    let started =
        app.send(request(Method::POST, &format!("/api/imports/{import}/start")).session(session).json(&options)).await;
    assert_eq!((started.status, started.json()["state"].as_str()), (StatusCode::OK, Some("running")));
    work(app, session, import).await
}

fn id_of(import: &Value) -> &str {
    import["id"].as_str().expect("an id")
}

/// The progress without what is zero.
pub fn progress(import: &Value) -> Value {
    let Some(progress) = import["progress"].as_object() else { panic!("no progress: {import}") };
    progress.iter().filter(|(_, count)| **count != json!(0)).map(|(key, count)| (key.clone(), count.clone())).collect()
}

async fn rows(app: &TestApp, sql: &'static str) -> Vec<String> {
    app.store()
        .read(move |conn| {
            let mut statement = conn.prepare(sql)?;
            let rows = statement.query_map([], |row| row.get(0))?.collect::<Result<_, _>>()?;
            Ok::<_, crate::error::Error>(rows)
        })
        .await
        .expect("the rows")
}

async fn report(app: &TestApp, session: &Session, import: &str) -> Vec<(String, String, String)> {
    let report =
        app.send(request(Method::GET, &format!("/api/imports/{import}/report")).session(session).empty()).await.json();
    let text = |remark: &Value, key: &str| remark[key].as_str().expect("text").to_owned();
    let remarks = report["remarks"].as_array().expect("remarks");
    remarks.iter().map(|remark| (text(remark, "path"), text(remark, "outcome"), text(remark, "reason"))).collect()
}

/// The photos of a small Takeout with real pictures, in two parts.
struct Family {
    parts: [Vec<File>; 2],
    beach: Vec<u8>,
}

fn family() -> Family {
    let year = "Fotos von 2019";
    let beach = picture(10, &[]);
    let dated = picture(
        20,
        &[
            "-ExifIFD:DateTimeOriginal=2019:07:01 14:00:00",
            "-GPSLatitude=52.52",
            "-GPSLatitudeRef=N",
            "-GPSLongitude=13.4",
            "-GPSLongitudeRef=E",
        ],
    );
    let live = picture(30, &[]);
    let parts = [
        vec![
            file(&format!("{year}/Strand.jpg"), beach.clone()),
            file(&format!("{year}/Strand-bearbeitet.jpg"), upright(11)),
            file(&format!("{year}/Datum.jpg"), dated),
            file(&format!("{year}/Live.HEIC"), live),
            file("Urlaub/Metadaten.json", album("Urlaub am Meer")),
            file("Urlaub/Strand.jpg", beach.clone()),
            file("Urlaub(1)/Metadaten.json", album("Urlaub am Meer")),
        ],
        vec![
            file(
                &format!("{year}/Strand.jpg.supplemental-metadata.json"),
                described(
                    "Strand.jpg",
                    // 2019-07-01 22:30 UTC, the day after in Binz.
                    1_562_020_200,
                    &json!({
                        "description": "Am Strand", "favorited": true,
                        "geoData": { "latitude": 54.4, "longitude": 13.6, "altitude": 2.0 },
                    }),
                ),
            ),
            file(
                &format!("{year}/Datum.jpg.supplemental-metadata.json"),
                described(
                    "Datum.jpg",
                    1_546_300_800,
                    &json!({ "archived": true, "geoData": { "latitude": 1.0, "longitude": 1.0, "altitude": 0.0 } }),
                ),
            ),
            file(
                &format!("{year}/Live.HEIC.json"),
                described(
                    "Live.HEIC",
                    1_561_939_300,
                    &json!({ "geoData": { "latitude": 51.5, "longitude": -0.12, "altitude": 0.0 } }),
                ),
            ),
            file(&format!("{year}/Live.MP4"), clip()),
            file("Urlaub(1)/Datum.jpg", Vec::new()),
            file("Urlaub(1)/Live.HEIC", picture(30, &[])),
        ],
    ];
    Family { parts, beach }
}

async fn preview_family(app: &TestApp, session: &Session, family: &Family) -> Value {
    let [first, second] = &family.parts;
    scanned(app, session, vec![("takeout-001.tgz", gzipped(first)), ("takeout-002.zip", zipped(second))]).await
}

const ASSETS: &str = "SELECT p.original_filename || '|' || coalesce(a.caption, '') || '|' || a.favourite || a.archived \
     || '|' || coalesce(strftime('%Y-%m-%dT%H:%M', a.captured_local, 'unixepoch'), '') || coalesce(a.captured_offset, '') || '|' \
     || coalesce(a.latitude, '') || '|' || (SELECT group_concat(role, ' ') FROM (SELECT role FROM resources \
       WHERE asset_id = a.id ORDER BY role)) || '|' || a.width || 'x' || a.height \
     FROM assets a JOIN resources p ON p.id = a.primary_resource_id ORDER BY 1";
const ALBUMS: &str = "SELECT l.name || ': ' || (SELECT group_concat(name, ' ') FROM (SELECT p.original_filename AS name \
       FROM album_assets e JOIN assets a ON a.id = e.asset_id JOIN resources p ON p.id = a.primary_resource_id \
       WHERE e.album_id = l.id ORDER BY 1)) FROM albums l ORDER BY 1";

#[tokio::test]
async fn a_takeout_comes_in_with_everything_google_knew() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let family = family();
    let ready = preview_family(&app, &anna, &family).await;
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0, "nothing comes in before the start");

    let done = brought(&app, &anna, id_of(&ready), ALL).await;

    assert_eq!((done["state"].as_str(), &done["problem"]), (Some("done"), &Value::Null));
    assert_eq!(progress(&done), json!({ "total": 8, "created": 3, "extended": 2, "repeated": 2, "failed": 1 }));
    assert_eq!(
        rows(&app, ASSETS).await,
        [
            // The file knows better, and Google's other day is told.
            "Datum.jpg||01|2019-07-01T14:007200||photo|320x240",
            "Live.HEIC||00|2019-07-01T01:013600|51.5|paired_video photo|320x240",
            "Strand.jpg|Am Strand|10|2019-07-02T00:307200|54.4|full_size_photo photo|100x240",
        ]
    );
    assert_eq!(rows(&app, ALBUMS).await, ["Urlaub am Meer: Live.HEIC", "Urlaub am Meer: Strand.jpg"]);
    let year = format!("{PHOTOS}/Fotos von 2019");
    assert_eq!(
        report(&app, &anna, id_of(&ready)).await,
        [
            (format!("{year}/Datum.jpg"), "imported".to_owned(), "dateDiffers".to_owned()),
            (format!("{PHOTOS}/Urlaub(1)/Datum.jpg"), "failed".to_owned(), "empty".to_owned()),
        ]
    );
    // The original is what Google had, byte for byte, and the archives are gone.
    let original = app.state().storage().original_path(crate::storage::Sha256::of(&family.beach));
    assert_eq!(std::fs::read(original).expect("the original"), family.beach);
    assert_eq!(done["freedBytes"], done["files"]["bytes"]);
    assert!(!app.state().storage().imports_dir().join(id_of(&ready)).exists());
}

#[tokio::test]
async fn another_import_of_the_same_adds_nothing_and_keeps_what_the_user_changed() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let family = family();
    let ready = preview_family(&app, &anna, &family).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    app.sql("UPDATE assets SET favourite = 0, caption = NULL, archived = 0", []).await;
    app.sql("UPDATE assets SET latitude = NULL, longitude = NULL WHERE location_fixed = 1", []).await;
    app.sql("DELETE FROM album_assets", []).await;
    let (assets, resources) = (rows(&app, ASSETS).await, app.query_i64("SELECT count(*) FROM resources", []).await);

    let ready = preview_family(&app, &anna, &family).await;
    let expected = json!({ "takeout": true, "photos": 3, "alreadyThere": 3, "albums": 2, "unreadable": 1 });
    assert_eq!(found(&ready), expected);
    let done = brought(&app, &anna, id_of(&ready), ALL).await;

    assert_eq!(progress(&done), json!({ "total": 8, "present": 5, "repeated": 2, "failed": 1 }));
    assert_eq!(rows(&app, ASSETS).await, assets);
    assert_eq!(app.query_i64("SELECT count(*) FROM resources", []).await, resources);
    assert_eq!(app.query_i64("SELECT count(*) FROM albums", []).await, 2);
    assert_eq!(app.query_i64("SELECT count(*) FROM album_assets", []).await, 0);
}

#[tokio::test]
async fn an_import_tells_which_albums_it_adds_to_that_others_see() {
    let app = TestApp::new();
    let (anna, ben) = (app.sign_up("anna", false).await, app.sign_up("ben", false).await);
    let files = |seeds: [u32; 3]| {
        let name = |folder: &str, seed: u32| format!("{folder}/{seed}.jpg");
        ["Beach", "Garden", "Lake"]
            .into_iter()
            .zip(seeds)
            .map(move |(folder, seed)| (name(folder, seed), picture(seed, &[])))
    };
    let first: Vec<_> = files([1, 2, 3]).collect();
    let named = |files: &[(String, Vec<u8>)]| {
        vec![(
            "disk.zip",
            zip(&files.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect::<Vec<_>>()),
        )]
    };
    let ready = scanned(&app, &anna, named(&first)).await;
    assert_eq!(ready["sharedAlbums"], json!([]));
    brought(&app, &anna, id_of(&ready), ALL).await;
    let listed = listed_albums(&app, &anna).await;
    let of = |name: &str| -> Uuid {
        let albums = listed.as_array().expect("albums");
        let album = albums.iter().find(|album| album["name"] == name).expect("the album");
        album["id"].as_str().expect("id").parse().expect("an id")
    };
    share(&app, &anna, of("Beach"), &ben, "viewer").await;
    link(&app, &anna, of("Lake"), &json!({})).await;
    link(&app, &anna, of("Garden"), &json!({})).await;
    app.sql("UPDATE album_links SET expires_at = 1 WHERE album_id = ?1", [of("Garden").to_string()]).await;

    let second: Vec<_> = files([4, 5, 6]).collect();
    let bens = scanned(&app, &ben, named(&second)).await;
    assert_eq!(bens["sharedAlbums"], json!([]), "a folder of the same name is nothing to Ben's albums");
    let ready = scanned(&app, &anna, named(&second)).await;
    assert_eq!(
        ready["sharedAlbums"],
        json!([
            { "id": of("Beach"), "name": "Beach", "memberCount": 1, "linkCount": 0 },
            { "id": of("Lake"), "name": "Lake", "memberCount": 0, "linkCount": 1 },
        ])
    );

    let done = brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!((progress(&done), &done["sharedAlbums"]), (json!({ "total": 3, "created": 3 }), &json!([])));
    let shown = album_assets(&app, &ben, of("Beach"), "").await.json();
    assert_eq!(ids(&shown).len(), 2, "Ben sees what the import added");
}

#[tokio::test]
async fn a_part_that_comes_later_completes_what_the_first_ones_brought() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let family = family();
    let ready = scanned(&app, &anna, vec![("takeout-001.zip", zipped(&family.parts[0]))]).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    // Without Google's data the edited version is a photo of its own.
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 4);

    let both: Vec<File> = family.parts.concat();
    let ready = scanned(&app, &anna, vec![("takeout-002.zip", zipped(&both))]).await;
    let done = brought(&app, &anna, id_of(&ready), ALL).await;

    let expected = json!({ "total": 8, "present": 4, "repeated": 2, "extended": 1, "failed": 1 });
    assert_eq!(progress(&done), expected);
    let assets = rows(&app, ASSETS).await;
    assert_eq!(assets.len(), 4);
    assert_eq!(assets[1], "Live.HEIC||00|2019-07-01T01:013600|51.5|paired_video photo|320x240");
    assert_eq!(assets[3], "Strand.jpg|Am Strand|10|2019-07-02T00:307200|54.4|photo|320x240");
    assert_eq!(rows(&app, ALBUMS).await, ["Urlaub am Meer: Live.HEIC", "Urlaub am Meer: Strand.jpg"]);
}

#[tokio::test]
async fn the_user_decides_what_comes_in_and_where() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    let name = json!({ "name": "Familie" });
    let shared = app.send(request(Method::POST, "/api/libraries/shared").session(&anna).json(&name)).await;
    assert!(shared.status.is_success(), "{:?}", shared.body);
    let day = 1_561_939_200;
    let ready = scanned(
        &app,
        &anna,
        vec![(
            "takeout-001.zip",
            zipped(&[
                file("Alben/Metadaten.json", album("Alben")),
                file("Alben/a.jpg", picture(1, &[])),
                file("Alben/a.jpg.json", described("a.jpg", day, &json!({}))),
                file("Alben/b.jpg", picture(2, &[])),
                file("Alben/b.jpg.json", described("b.jpg", day, &json!({ "archived": true }))),
                file("Alben/c.jpg", picture(3, &[])),
                file(
                    "Alben/c.jpg.json",
                    described("c.jpg", day, &json!({ "googlePhotosOrigin": { "fromPartnerSharing": {} } })),
                ),
            ]),
        )],
    )
    .await;

    let none = r#"{"albums":false,"archived":false,"others":false,"library":"shared"}"#;
    let done = brought(&app, &anna, id_of(&ready), none).await;

    assert_eq!(progress(&done), json!({ "total": 3, "created": 1, "skipped": 2 }));
    let reasons: Vec<_> = report(&app, &anna, id_of(&ready)).await.into_iter().map(|(_, _, reason)| reason).collect();
    assert_eq!(reasons, ["archivedLeftOut", "othersLeftOut"]);
    assert_eq!(app.query_i64("SELECT count(*) FROM albums", []).await, 0);
    let kind = app.query_text("SELECT l.kind FROM assets a JOIN libraries l ON l.id = a.library_id").await;
    assert_eq!(kind, "shared");
    assert_eq!(done["options"], serde_json::from_str::<Value>(none).expect("JSON"));
}

#[tokio::test]
async fn photos_go_to_the_shared_library_only_for_its_members() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    let options = json!({ "albums": false, "archived": true, "others": true, "library": "shared" });
    let uri = format!("/api/imports/{}/start", id_of(&ready));
    let refused = app.send(request(Method::POST, &uri).session(&anna).json(&options)).await;
    assert_eq!((refused.status, refused.error()), (StatusCode::NOT_FOUND, "shared_library_not_found".to_owned()));
    assert_eq!(show(&app, &anna, id_of(&ready)).await.json()["state"], "ready");
}

#[tokio::test]
async fn what_the_user_deleted_stays_deleted() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[])), ("b.jpg", picture(2, &[]))]).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    let assets = rows(&app, "SELECT id FROM assets ORDER BY id").await;
    let user = app.query_text("SELECT id FROM users").await.parse().expect("an id");
    let (gone, all): (Uuid, Vec<Uuid>) =
        (assets[0].parse().expect("an id"), assets.iter().map(|id| id.parse().expect("an id")).collect());
    app.store()
        .write(move |tx| {
            db::trash::trash(tx, user, &all, db::now())?;
            db::trash::delete_permanently(tx, user, &[gone], db::now())
        })
        .await
        .expect("deleted");

    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[])), ("b.jpg", picture(2, &[]))]).await;
    assert_eq!(ready["preview"]["deletedBefore"], 2);
    let done = brought(&app, &anna, id_of(&ready), ALL).await;

    assert_eq!(progress(&done), json!({ "total": 2, "skipped": 2 }));
    let mut reasons: Vec<_> =
        report(&app, &anna, id_of(&ready)).await.into_iter().map(|(_, _, reason)| reason).collect();
    reasons.sort();
    assert_eq!(reasons, ["deletedBefore", "inTrash"]);
    assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE trashed_at IS NULL", []).await, 0);
}

#[tokio::test]
async fn an_import_pauses_goes_on_and_is_cancelled() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let family = family();
    let ready = preview_family(&app, &anna, &family).await;
    let id = id_of(&ready);
    for too_early in ["pause", "resume", "cancel"] {
        assert_eq!(step(&app, &anna, id, too_early).await.error(), "import_busy", "{too_early}");
    }
    let options: Value = serde_json::from_str(ALL).expect("JSON");
    app.send(request(Method::POST, &format!("/api/imports/{id}/start")).session(&anna).json(&options)).await;
    assert_eq!(step(&app, &anna, id, "pause").await.json()["state"], "paused");
    let paused = work(&app, &anna, id).await;
    assert_eq!((paused["state"].as_str(), progress(&paused)), (Some("paused"), json!({ "total": 8, "failed": 1 })));
    assert_eq!(
        app.send(request(Method::DELETE, &format!("/api/imports/{id}")).session(&anna).empty()).await.error(),
        "import_started"
    );

    assert_eq!(step(&app, &anna, id, "resume").await.json()["state"], "running");
    let done = work(&app, &anna, id).await;
    assert_eq!(done["state"], "done");
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 3);
    assert_eq!(step(&app, &anna, id, "cancel").await.error(), "import_busy");

    let ready = preview_family(&app, &anna, &family).await;
    let id = id_of(&ready);
    app.send(request(Method::POST, &format!("/api/imports/{id}/start")).session(&anna).json(&options)).await;
    let cancelled = step(&app, &anna, id, "cancel").await.json();
    assert_eq!((cancelled["state"].as_str(), &cancelled["freedBytes"]), (Some("cancelled"), &ready["files"]["bytes"]));
    assert!(!app.state().storage().imports_dir().join(id).exists());
    assert_eq!(work(&app, &anna, id).await["state"], "cancelled");
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 3);
}

#[tokio::test]
async fn an_import_that_stopped_in_the_middle_brings_the_rest_once() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = preview_family(&app, &anna, &family()).await;
    app.sql(
        "CREATE TRIGGER stop AFTER UPDATE OF outcome ON import_entries WHEN new.outcome = 'created' \
         BEGIN UPDATE imports SET state = 'paused' WHERE state = 'running'; END",
        [],
    )
    .await;
    let stopped = brought(&app, &anna, id_of(&ready), ALL).await;
    let created = stopped["progress"]["created"].as_u64().expect("a number");
    assert!(stopped["state"] == "paused" && (1..3).contains(&created), "{stopped}");
    app.sql("DROP TRIGGER stop", []).await;

    // As after a restart, the job finds the import running with half its files through.
    app.sql("UPDATE imports SET state = 'running'", []).await;
    let done = work(&app, &anna, id_of(&ready)).await;

    assert_eq!(done["state"], "done");
    assert_eq!(progress(&done), json!({ "total": 8, "created": 3, "extended": 2, "repeated": 2, "failed": 1 }));
    assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 3);
    assert_eq!(rows(&app, ALBUMS).await, ["Urlaub am Meer: Live.HEIC", "Urlaub am Meer: Strand.jpg"]);
}

#[tokio::test]
async fn a_full_disk_pauses_the_import_and_nothing_is_lost() {
    let free = Arc::new(AtomicU64::new(100 << 30));
    let app = TestApp::with_free_space(Arc::clone(&free));
    let anna = app.sign_up("anna", false).await;
    let ready = preview_family(&app, &anna, &family()).await;
    free.store(1 << 20, Ordering::SeqCst);

    let paused = brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!((paused["state"].as_str(), paused["problem"].as_str()), (Some("paused"), Some("insufficient_storage")));
    assert!(paused["expiresAt"].is_string());

    free.store(100 << 30, Ordering::SeqCst);
    step(&app, &anna, id_of(&ready), "resume").await;
    let done = work(&app, &anna, id_of(&ready)).await;
    assert_eq!((done["state"].as_str(), &done["problem"]), (Some("done"), &Value::Null));
    assert_eq!(progress(&done), json!({ "total": 8, "created": 3, "extended": 2, "repeated": 2, "failed": 1 }));
}

#[tokio::test]
async fn files_the_server_failed_at_are_kept_and_tried_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(
        &app,
        &anna,
        vec![("a.jpg", picture(1, &[])), ("b.jpg", picture(2, &[])), ("c.jpg", b"<html>no photo".to_vec())],
    )
    .await;
    let id = id_of(&ready);
    // Originals cannot be stored for the moment.
    let originals = app.state().storage().original_path(crate::storage::Sha256::of(b"x"));
    let originals = originals.ancestors().nth(3).expect("the originals").to_owned();
    std::fs::remove_dir(&originals).expect("still empty");
    std::fs::write(&originals, b"").expect("in the way");

    let failed = brought(&app, &anna, id, ALL).await;
    assert_eq!((failed["state"].as_str(), failed["problem"].as_str()), (Some("failed"), Some("import_incomplete")));
    assert_eq!(progress(&failed), json!({ "total": 3, "failed": 3 }));
    let left = std::fs::read_dir(app.state().storage().imports_dir().join(id)).expect("the files").count();
    assert_eq!(left, 2, "what is no photo is not tried again");

    std::fs::remove_file(&originals).expect("out of the way");
    std::fs::create_dir(&originals).expect("the originals");
    assert_eq!(step(&app, &anna, id, "resume").await.json()["state"], "running");
    let done = work(&app, &anna, id).await;
    assert_eq!(
        (done["state"].as_str(), progress(&done)),
        (Some("done"), json!({ "total": 3, "created": 2, "failed": 1 }))
    );
    let reasons = report(&app, &anna, id).await;
    assert_eq!(reasons, [("c.jpg".to_owned(), "failed".to_owned(), "unsupportedMedia".to_owned())]);
}

#[tokio::test]
async fn files_that_wait_for_each_other_come_in_on_their_own() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let (one, other) = (picture(1, &[]), picture(2, &[]));
    let google = |name: &str| described(name, 1_561_939_200, &json!({}));
    let ready = scanned(
        &app,
        &anna,
        vec![(
            "takeout-001.zip",
            zipped(&[
                file("A/x.jpg", one.clone()),
                file("A/x.jpg.json", google("x.jpg")),
                file("A/x-edited.jpg", other.clone()),
                file("B/x.jpg", other),
                file("B/x.jpg.json", google("x.jpg")),
                file("B/x-edited.jpg", one),
            ]),
        )],
    )
    .await;
    let done = brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!(done["state"], "done");
    assert_eq!(
        app.query_i64("SELECT count(*) FROM import_entries WHERE kind = 'photo' AND outcome IS NULL", []).await,
        0
    );
    assert_eq!(app.query_i64("SELECT count(DISTINCT blob_sha256) FROM resources", []).await, 2);
}

#[tokio::test]
async fn an_import_whose_job_was_given_up_can_go_on() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    app.sql("UPDATE imports SET state = 'running', started_at = 1", []).await;
    super::tidy(app.state()).await.expect("tidied");
    let failed = show(&app, &anna, id_of(&ready)).await.json();
    assert_eq!(failed["state"], "running", "the job of the scan is still queued");
    app.sql("DELETE FROM jobs", []).await;
    super::tidy(app.state()).await.expect("tidied");
    let failed = show(&app, &anna, id_of(&ready)).await.json();
    assert_eq!((failed["state"].as_str(), failed["problem"].as_str()), (Some("failed"), Some("internal")));
    step(&app, &anna, id_of(&ready), "resume").await;
    assert_eq!(work(&app, &anna, id_of(&ready)).await["state"], "done");
}

/// Takes the import back and returns it afterwards.
async fn undone(app: &TestApp, session: &Session, import: &str) -> Value {
    let undoing = step(app, session, import, "undo").await;
    assert_eq!((undoing.status, undoing.json()["state"].as_str()), (StatusCode::OK, Some("undoing")));
    work(app, session, import).await
}

const NOT_TRASHED: &str = "SELECT coalesce(p.original_filename, 'uploaded') FROM assets a JOIN resources p ON p.id = a.primary_resource_id \
     WHERE a.trashed_at IS NULL ORDER BY 1";

#[tokio::test]
async fn an_import_is_taken_back_but_for_what_was_there_before() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let dir = tempfile::tempdir().expect("a directory");
    let before = fixtures::picture(dir.path(), "before.jpg", 40);
    app.upload(&anna, "photo", &before).await;
    let before = std::fs::read(&before).expect("the picture");
    let ready = scanned(
        &app,
        &anna,
        vec![
            ("Alt/before.jpg", before),
            ("Alt/new.jpg", picture(41, &[])),
            ("Neu/phone.jpg", picture(42, &[])),
            ("Neu/other.jpg", picture(43, &[])),
        ],
    )
    .await;
    let id = id_of(&ready);
    assert_eq!(
        (&ready["undoable"], step(&app, &anna, id, "undo").await.error()),
        (&json!(false), "import_busy".into())
    );
    let done = brought(&app, &anna, id, ALL).await;
    assert_eq!(done["undoable"], true);
    // A phone has one of them as well, and the user puts one into an album of the import by hand.
    app.sql(
        "INSERT INTO asset_keys (kind, scope, key, asset_id, created_at) SELECT 'cloud', a.contributor_id, 'k', a.id, 1 \
         FROM assets a JOIN resources p ON p.id = a.primary_resource_id WHERE p.original_filename = 'phone.jpg'",
        [],
    )
    .await;
    let own = app.upload(&anna, "photo", &fixtures::picture(dir.path(), "own.jpg", 44)).await;
    app.sql(
        "INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq) \
         SELECT id, ?1, 1, user_id, 1, 1 FROM albums WHERE name = 'Neu'",
        [own.to_string()],
    )
    .await;

    let undone = undone(&app, &anna, id).await;

    assert_eq!((undone["state"].as_str(), &undone["undoable"]), (Some("undone"), &json!(false)));
    assert_eq!(progress(&undone), json!({ "total": 4, "created": 1, "present": 1, "undone": 2 }));
    assert_eq!(rows(&app, NOT_TRASHED).await, ["phone.jpg", "uploaded", "uploaded"]);
    assert_eq!(rows(&app, "SELECT name FROM albums").await, ["Neu"]);
    assert_eq!(step(&app, &anna, id, "undo").await.error(), "import_busy");
}

#[tokio::test]
async fn what_was_taken_back_comes_in_again() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let family = family();
    let ready = preview_family(&app, &anna, &family).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    let (assets, albums) = (rows(&app, ASSETS).await, rows(&app, ALBUMS).await);
    let back = undone(&app, &anna, id_of(&ready)).await;
    assert_eq!(progress(&back), json!({ "total": 8, "undone": 5, "repeated": 2, "failed": 1 }));
    assert_eq!((rows(&app, NOT_TRASHED).await.len(), rows(&app, ALBUMS).await.len()), (0, 0));

    // From the trash.
    let ready = preview_family(&app, &anna, &family).await;
    assert_eq!((&ready["preview"]["deletedBefore"], &ready["preview"]["alreadyThere"]), (&json!(0), &json!(0)));
    let done = brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!((done["state"].as_str(), &done["progress"]["skipped"]), (Some("done"), &json!(0)));
    assert_eq!((rows(&app, ASSETS).await, rows(&app, ALBUMS).await), (assets.clone(), albums.clone()));
    assert_eq!(rows(&app, NOT_TRASHED).await.len(), 3);

    // After the trash was emptied, which is no decision against the photos.
    undone(&app, &anna, id_of(&ready)).await;
    app.store()
        .write(|tx| Ok::<_, crate::error::Error>(db::trash::purge_expired(tx, db::now() + 400 * 86_400, 100)?))
        .await
        .expect("purged");
    assert_eq!(
        app.query_i64("SELECT (SELECT count(*) FROM assets) + (SELECT count(*) FROM deleted_files)", []).await,
        0
    );
    let ready = preview_family(&app, &anna, &family).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!((rows(&app, ASSETS).await, rows(&app, ALBUMS).await), (assets, albums));
}

#[tokio::test]
async fn what_the_user_trashed_after_an_undo_stays_there() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    undone(&app, &anna, id_of(&ready)).await;
    app.sql("UPDATE assets SET trashed_at = trashed_at + 60", []).await;

    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    assert_eq!(ready["preview"]["deletedBefore"], 1);
}

#[tokio::test]
async fn an_undo_waits_for_the_open_import_and_can_fail() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    let id = id_of(&ready);
    brought(&app, &anna, id, ALL).await;
    let other = import(&app, &anna).await;
    assert_eq!(step(&app, &anna, id, "undo").await.error(), "import_open");
    app.send(request(Method::DELETE, &format!("/api/imports/{other}")).session(&anna).empty()).await;

    step(&app, &anna, id, "undo").await;
    app.sql("DELETE FROM jobs", []).await;
    super::tidy(app.state()).await.expect("tidy");
    let failed = show(&app, &anna, id).await.json();
    assert_eq!((failed["state"].as_str(), failed["problem"].as_str()), (Some("cancelled"), Some("internal")));
    undone(&app, &anna, id).await;
    assert_eq!(rows(&app, NOT_TRASHED).await.len(), 0);
}

#[tokio::test]
async fn what_was_taken_back_goes_where_the_next_import_puts_it() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    undone(&app, &anna, id_of(&ready)).await;
    let user = app.query_text("SELECT id FROM users").await.parse().expect("an id");
    app.store()
        .write(move |tx| db::libraries::create_shared(tx, user, "Familie", db::now()))
        .await
        .expect("the shared library");

    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[]))]).await;
    brought(&app, &anna, id_of(&ready), &ALL.replace("null", r#""shared""#)).await;

    let kinds = rows(&app, "SELECT l.kind FROM assets a JOIN libraries l ON l.id = a.library_id").await;
    assert_eq!(kinds, ["shared"]);
}

/// A server with a folder to import from, and that folder.
fn with_folder() -> (TestApp, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("a directory");
    let path = dir.path().join("import");
    std::fs::create_dir(&path).expect("the folder");
    (TestApp::with(|config| config.import_dir = Some(path)), dir)
}

fn put(dir: &tempfile::TempDir, path: impl AsRef<Path>, bytes: &[u8]) {
    let path = dir.path().join("import").join(path);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
    std::fs::write(path, bytes).expect("written");
}

async fn pick(app: &TestApp, session: &Session, folder: &str) -> TestResponse {
    app.send(request(Method::POST, "/api/imports").session(session).json(&json!({ "folder": folder }))).await
}

async fn folders(app: &TestApp, session: &Session, path: &str) -> TestResponse {
    app.send(request(Method::GET, &format!("/api/imports/folders?path={path}")).session(session).empty()).await
}

#[tokio::test]
async fn a_folder_on_the_server_comes_in_and_stays_as_it_is() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let odd = std::ffi::OsStr::from_bytes(b"Omas Platte/M\xfcnchen/b.jpg");
    put(&dir, "Omas Platte/a.jpg", &picture(1, &[]));
    put(&dir, odd, &picture(2, &[]));
    put(&dir, "Omas Platte/M\u{75}\u{308}ritz/c.jpg", &picture(3, &[]));
    put(&dir, "Omas Platte/Alt.zip", &zip(&[("d.jpg", &picture(4, &[]))]));
    put(&dir, "Omas Platte/tief/unten.zip", &zip(&[("e.jpg", &picture(5, &[]))]));
    put(&dir, "Omas Platte/@eaDir/a.jpg", &picture(6, &[]));
    put(&dir, "Anderes/f.jpg", &picture(7, &[]));
    std::os::unix::fs::symlink(dir.path().join("import/Anderes"), dir.path().join("import/Omas Platte/weg"))
        .expect("a link");
    let before = std::fs::read_dir(dir.path().join("import/Omas Platte")).expect("the folder").count();

    let created = pick(&app, &anna, "Omas Platte").await;
    assert_eq!((created.status, created.json()["state"].as_str()), (StatusCode::CREATED, Some("scanning")));
    let id = created.json()["id"].as_str().expect("an id").to_owned();
    let ready = work(&app, &anna, &id).await;
    assert_eq!(ready["state"], "ready", "{ready}");
    let preview = found(&ready);
    assert_eq!((&preview["photos"], &preview["albums"], &preview["otherFiles"]), (&json!(4), &json!(4), &json!(2)));

    let done = brought(&app, &anna, &id, ALL).await;

    assert_eq!((done["state"].as_str(), &done["freedBytes"]), (Some("done"), &json!(0)), "{done}");
    assert_eq!(progress(&done), json!({ "total": 4, "created": 4 }));
    assert_eq!(
        rows(&app, ALBUMS).await,
        ["Alt: d.jpg", "M\u{fc}ritz: c.jpg", "M\u{fffd}nchen: b.jpg", "Omas Platte: a.jpg"]
    );
    let mut remarks = report(&app, &anna, &id).await;
    remarks.sort();
    assert_eq!(
        remarks,
        [
            ("Omas Platte/tief/unten.zip".to_owned(), "skipped".to_owned(), "archiveInside".to_owned()),
            ("Omas Platte/weg".to_owned(), "skipped".to_owned(), "link".to_owned()),
        ]
    );
    assert_eq!(std::fs::read_dir(dir.path().join("import/Omas Platte")).expect("the folder").count(), before);
    // Nothing is added to it.
    let uri = format!("/api/imports/{id}/files");
    let upload = request(Method::POST, &uri)
        .session(&anna)
        .header("Elea-Filename", "b.jpg")
        .header("Upload-Complete", "?1")
        .header(header::CONTENT_LENGTH, "1")
        .body("application/octet-stream", vec![1]);
    assert_eq!(app.send(upload).await.error(), "import_busy");
}

#[tokio::test]
async fn only_whom_the_admin_lets_sees_the_servers_folder() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", false).await;
    put(&dir, "Fotos/a.jpg", b"");
    put(&dir, ".versteckt/a.jpg", b"");
    put(&dir, "lose.jpg", b"");
    std::os::unix::fs::symlink("/", dir.path().join("import/wurzel")).expect("a link");
    let list = |session: Session| {
        let app = &app;
        async move {
            app.send(request(Method::GET, "/api/imports").session(&session).empty()).await.json()["folderAvailable"]
                .clone()
        }
    };

    assert_eq!(folders(&app, &anna, "").await.json(), json!({ "folders": ["Fotos"], "files": 1 }));
    assert_eq!(folders(&app, &anna, "Fotos").await.json(), json!({ "folders": [], "files": 1 }));
    assert_eq!((list(anna.clone()).await, list(ben.clone()).await), (json!(true), json!(false)));
    for refused in [folders(&app, &ben, "").await, pick(&app, &ben, "Fotos").await] {
        assert_eq!((refused.status, refused.error()), (StatusCode::FORBIDDEN, "import_folder_not_allowed".to_owned()));
    }
    for (path, error) in [
        ("..", "invalid_request"),
        ("Fotos/../..", "invalid_request"),
        ("/etc", "invalid_request"),
        ("wurzel/etc", "import_folder_not_found"),
        ("nichts", "import_folder_not_found"),
        ("Fotos/a.jpg", "import_folder_not_found"),
    ] {
        assert_eq!(folders(&app, &anna, path).await.error(), error, "{path}");
        assert_eq!(pick(&app, &anna, path).await.error(), error, "{path}");
    }

    let admin = |method, open: Option<bool>, session: &Session| {
        let request = request(method, "/api/admin/import-folder").session(session);
        app.send(match open {
            Some(open) => request.json(&json!({ "open": open })),
            None => request.empty(),
        })
    };
    assert_eq!(admin(Method::GET, None, &ben).await.status, StatusCode::FORBIDDEN);
    assert_eq!(admin(Method::PATCH, Some(true), &ben).await.status, StatusCode::FORBIDDEN);
    assert_eq!(admin(Method::GET, None, &anna).await.json(), json!({ "configured": true, "open": false }));
    assert_eq!(admin(Method::PATCH, Some(true), &anna).await.json(), json!({ "configured": true, "open": true }));
    assert_eq!(list(ben.clone()).await, json!(true));
    let id = pick(&app, &ben, "Fotos").await.json()["id"].as_str().expect("an id").to_owned();
    assert_eq!(work(&app, &ben, &id).await["state"], "ready");
    // An import of a folder that was closed again does not go on.
    admin(Method::PATCH, Some(false), &anna).await;
    let options: Value = serde_json::from_str(ALL).expect("JSON");
    let start = app.send(request(Method::POST, &format!("/api/imports/{id}/start")).session(&ben).json(&options)).await;
    assert_eq!(start.error(), "import_folder_not_allowed");
}

#[tokio::test]
async fn a_disk_that_is_unplugged_fails_the_import_and_goes_on_when_it_is_back() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    for (name, seed) in [("a.jpg", 1), ("b.jpg", 2)] {
        put(&dir, name, &picture(seed, &[]));
    }
    let id = pick(&app, &anna, "").await.json()["id"].as_str().expect("an id").to_owned();
    work(&app, &anna, &id).await;
    let (there, away) = (dir.path().join("import"), dir.path().join("away"));
    std::fs::rename(&there, &away).expect("unplugged");
    let failed = brought(&app, &anna, &id, ALL).await;
    assert_eq!(
        (failed["state"].as_str(), failed["problem"].as_str()),
        (Some("failed"), Some("import_folder_not_found"))
    );

    // Back, but one file is missing.
    std::fs::rename(&away, &there).expect("plugged in");
    std::fs::rename(there.join("b.jpg"), dir.path().join("b.jpg")).expect("moved");
    step(&app, &anna, &id, "resume").await;
    let failed = work(&app, &anna, &id).await;
    assert_eq!(
        (failed["problem"].as_str(), progress(&failed)),
        (Some("import_incomplete"), json!({ "total": 2, "created": 1, "failed": 1 }))
    );
    std::fs::rename(dir.path().join("b.jpg"), there.join("b.jpg")).expect("moved back");
    step(&app, &anna, &id, "resume").await;
    let done = work(&app, &anna, &id).await;
    assert_eq!((done["state"].as_str(), progress(&done)), (Some("done"), json!({ "total": 2, "created": 2 })));
}

#[tokio::test]
async fn a_server_without_a_folder_says_so() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", true).await;
    assert_eq!(folders(&app, &anna, "").await.error(), "import_folder_not_found");
    assert_eq!(pick(&app, &anna, "").await.error(), "import_folder_not_found");
}
