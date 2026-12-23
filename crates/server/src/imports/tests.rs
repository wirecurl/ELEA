use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use uuid::Uuid;

use super::archive::tests::{tgz, zip};
use crate::jobs::{self, Job, run_now};
use crate::testing::{Session, TestApp, TestResponse, request};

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
    let created = app.send(request(Method::POST, "/api/imports").session(session).empty()).await;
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
async fn scanned(app: &TestApp, session: &Session, files: Vec<(&str, Vec<u8>)>) -> Value {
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
            "missingParts": ["takeout-2026-1-001.tgz", "takeout-2026-1-002.tgz"],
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
        let path = crate::testing::fixtures::picture(dir.path(), name, seed);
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
