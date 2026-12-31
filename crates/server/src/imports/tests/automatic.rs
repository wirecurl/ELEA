//! The daily import of what is new in a folder on the server.

use std::time::{Duration, SystemTime};

use super::*;

/// Puts a file there that nobody touched for a day.
pub fn put_settled(dir: &tempfile::TempDir, path: &str, bytes: &[u8]) {
    put(dir, path, bytes);
    touch(dir, path, Duration::from_secs(86_400));
}

fn touch(dir: &tempfile::TempDir, path: &str, ago: Duration) {
    let file = std::fs::File::options().write(true).open(dir.path().join("import").join(path)).expect("the file");
    file.set_modified(SystemTime::now() - ago).expect("touched");
}

/// Has the folder import turned on for what `session` picks.
pub async fn choose(app: &TestApp, session: &Session, folder: &str, library: Option<&str>) -> TestResponse {
    let body = json!({ "schedule": { "enabled": true, "folder": { "folder": folder, "library": library } } });
    app.send(request(Method::PATCH, "/api/admin/jobs/folder").session(session).json(&body)).await
}

/// Lets a day's import run to its end.
pub async fn a_day(app: &TestApp) -> Result<(), String> {
    run_now(app.state(), Job::FolderImport).await.map_err(|error| error.to_string())?;
    let queued = "SELECT payload ->> 'import' FROM jobs WHERE kind = 'import' AND state = 'queued'";
    while let Some(import) = rows(app, queued).await.pop() {
        app.sql("DELETE FROM jobs WHERE kind = 'import'", []).await;
        let job = Job::Import(jobs::Import { import: import.parse().expect("an id") });
        run_now(app.state(), job).await.map_err(|error| error.to_string())?;
    }
    Ok(())
}

async fn all(app: &TestApp, session: &Session) -> Vec<Value> {
    let listed = app.send(request(Method::GET, "/api/imports").session(session).empty()).await.json();
    listed["imports"].as_array().expect("imports").clone()
}

#[tokio::test]
async fn each_day_brings_only_what_is_new_in_the_folder() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    put_settled(&dir, "Fotos/2025/a.jpg", &picture(1, &[]));
    put_settled(&dir, "Fotos/notiz.txt", b"nothing");
    put_settled(&dir, "Fotos/Alt.zip", &zip(&[("b.jpg", &picture(2, &[]))]));
    put_settled(&dir, "Anderes/c.jpg", &picture(3, &[]));
    assert_eq!(choose(&app, &anna, "Fotos", None).await.status, StatusCode::OK);

    a_day(&app).await.expect("the first day");
    let first = all(&app, &anna).await;
    assert_eq!(first.len(), 1);
    assert_eq!((&first[0]["automatic"], first[0]["state"].as_str()), (&json!(true), Some("done")), "{first:?}");
    assert_eq!(progress(&first[0]), json!({ "total": 2, "created": 2 }));
    assert_eq!(rows(&app, ALBUMS).await, Vec::<String>::new());

    a_day(&app).await.expect("a day without news");
    assert_eq!(all(&app, &anna).await.len(), 1, "nothing remains of an import without news");

    put_settled(&dir, "Fotos/2026/d.jpg", &picture(4, &[]));
    put_settled(&dir, "Fotos/2026/copy.jpg", &picture(1, &[]));
    a_day(&app).await.expect("a day with news");
    let imports = all(&app, &anna).await;
    assert_eq!(imports.len(), 2);
    assert_eq!(progress(&imports[0]), json!({ "total": 2, "created": 1, "present": 1 }));
    assert_eq!(rows(&app, NOT_TRASHED).await, ["a.jpg", "b.jpg", "d.jpg"]);
}

#[tokio::test]
async fn a_day_reads_only_files_that_changed_and_are_all_there() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    put_settled(&dir, "a.jpg", &picture(1, &[]));
    choose(&app, &anna, "", None).await;
    a_day(&app).await.expect("the first day");

    // Bytes that change without the size and time go unnoticed, so the file is not read.
    let path = dir.path().join("import/a.jpg");
    let (size, time) = std::fs::metadata(&path).map(|meta| (meta.len(), meta.modified())).expect("the file");
    let mut other = picture(2, &[]);
    other.resize(usize::try_from(size).expect("a size"), 0);
    put(&dir, "a.jpg", &other);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .expect("the file")
        .set_modified(time.expect("a time"))
        .expect("set");
    put(&dir, "arriving.jpg", &picture(3, &[]));
    put_settled(&dir, "IMG_1.HEIC.part", &picture(4, &[]));
    a_day(&app).await.expect("the second day");
    assert_eq!(rows(&app, NOT_TRASHED).await, ["a.jpg"]);

    touch(&dir, "arriving.jpg", Duration::from_secs(3600));
    a_day(&app).await.expect("the third day");
    assert_eq!(rows(&app, NOT_TRASHED).await, ["a.jpg", "arriving.jpg"]);
}

#[tokio::test]
async fn a_day_leaves_what_is_there_and_what_was_thrown_away_alone() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let xmp = fixtures::xmp("<xmp:Rating>5</xmp:Rating>").into_bytes();
    for (name, seed) in [("a.jpg", 1), ("b.jpg", 2), ("c.jpg", 3), ("d.jpg", 4)] {
        put_settled(&dir, &format!("Fotos/{name}"), &picture(seed, &[]));
    }
    let ready = scanned(&app, &anna, vec![("a.jpg", picture(1, &[])), ("b.jpg", picture(2, &[]))]).await;
    brought(&app, &anna, id_of(&ready), ALL).await;
    let taken_back = scanned(&app, &anna, vec![("c.jpg", picture(3, &[]))]).await;
    brought(&app, &anna, id_of(&taken_back), ALL).await;
    undone(&app, &anna, id_of(&taken_back)).await;
    app.sql(
        "UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE primary_resource_id IN \
             (SELECT id FROM resources WHERE original_filename = 'b.jpg')",
        [],
    )
    .await;
    put_settled(&dir, "Fotos/a.jpg.xmp", &xmp);
    let stars = || app.query_i64("SELECT count(*) FROM sidecars", []);

    choose(&app, &anna, "Fotos", None).await;
    a_day(&app).await.expect("the day");

    assert_eq!(rows(&app, NOT_TRASHED).await, ["a.jpg", "d.jpg"]);
    assert_eq!(stars().await, 0, "the .xmp file of a photo that was there changes nothing");
    // Not even when everything is read again, as for another folder.
    choose(&app, &anna, "", None).await;
    a_day(&app).await.expect("another folder");
    assert_eq!((rows(&app, NOT_TRASHED).await, stars().await), (vec!["a.jpg".to_owned(), "d.jpg".to_owned()], 0));
    assert_eq!(all(&app, &anna).await.len(), 3);
}

#[tokio::test]
async fn a_day_waits_for_another_import_and_goes_on_after_a_problem() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    put_settled(&dir, "Fotos/a.jpg", &picture(1, &[]));
    put_settled(&dir, "Fotos/b.jpg", &picture(2, &[]));
    choose(&app, &anna, "Fotos", None).await;
    let other = import(&app, &anna).await;
    let refused = a_day(&app).await.expect_err("another import is open");
    assert!(refused.contains("not over yet"), "{refused}");
    app.send(request(Method::DELETE, &format!("/api/imports/{other}")).session(&anna).empty()).await;

    // It is looked through, and a file goes away before it comes in.
    run_now(app.state(), Job::FolderImport).await.expect("started");
    let id = rows(&app, "SELECT id FROM imports").await.remove(0);
    let running = work(&app, &anna, &id).await;
    assert_eq!(running["state"], "running", "it starts by itself: {running}");
    let (there, away) = (dir.path().join("import/Fotos/b.jpg"), dir.path().join("b.jpg"));
    std::fs::rename(&there, &away).expect("moved");
    assert_eq!(work(&app, &anna, &id).await["problem"], "import_incomplete");
    std::fs::rename(&away, &there).expect("moved back");
    app.sql("DELETE FROM jobs", []).await;

    a_day(&app).await.expect("the next day");
    let imports = all(&app, &anna).await;
    assert_eq!((imports.len(), imports[0]["state"].as_str()), (1, Some("done")));
    assert_eq!(progress(&imports[0]), json!({ "total": 2, "created": 2 }));

    // One its user paused rests until they resume it.
    put_settled(&dir, "Fotos/c.jpg", &picture(3, &[]));
    run_now(app.state(), Job::FolderImport).await.expect("started");
    let id = rows(&app, "SELECT id FROM imports WHERE state = 'scanning'").await.remove(0);
    work(&app, &anna, &id).await;
    step(&app, &anna, &id, "pause").await;
    app.sql("DELETE FROM jobs", []).await;
    a_day(&app).await.expect("a day later");
    assert_eq!(show(&app, &anna, &id).await.json()["state"], "paused");
}

#[tokio::test]
async fn the_daily_import_is_off_until_an_admin_chooses_what_it_reads() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let ben = app.sign_up("ben", true).await;
    put_settled(&dir, "Fotos/a.jpg", &picture(1, &[]));
    let shown = |response: TestResponse| {
        let queues = response.json();
        queues.as_array().expect("queues").iter().find(|queue| queue["name"] == "folder").expect("the queue").clone()
    };
    let before = shown(app.send(request(Method::GET, "/api/admin/jobs").session(&anna).empty()).await);
    assert_eq!((&before["enabled"], &before["actions"]), (&json!(false), &json!(["pause"])));
    let schedule = &before["schedule"];
    assert_eq!((&schedule["enabled"], &schedule["at"]), (&json!(false), &json!("03:00")));
    assert_eq!((&schedule["nextAt"], &schedule["folder"]), (&Value::Null, &Value::Null));
    let change = |queue: &'static str, body: Value| {
        app.send(request(Method::PATCH, &format!("/api/admin/jobs/{queue}")).session(&anna).json(&body))
    };
    let on = json!({ "schedule": { "enabled": true } });
    assert_eq!(change("folder", on.clone()).await.error(), "import_folder_not_chosen");
    for (folder, library, error) in [
        ("nichts", None, "import_folder_not_found"),
        ("../import", None, "invalid_request"),
        ("Fotos", Some("shared"), "shared_library_not_found"),
    ] {
        assert_eq!(choose(&app, &anna, folder, library).await.error(), error, "{folder}");
    }
    let elsewhere = json!({ "schedule": { "folder": { "folder": "Fotos" } } });
    assert_eq!(change("integrity", elsewhere).await.error(), "invalid_request");
    a_day(&app).await.expect("nothing to do");
    assert_eq!(all(&app, &anna).await, Vec::<Value>::new());

    let after = shown(choose(&app, &anna, "Fotos", Some("personal")).await);
    assert_eq!((&after["enabled"], &after["actions"]), (&json!(true), &json!(["run", "pause"])));
    assert_eq!(
        after["schedule"]["folder"],
        json!({ "folder": "Fotos", "library": "personal", "userId": anna.id, "userName": "anna" })
    );
    a_day(&app).await.expect("the first day");
    assert_eq!(all(&app, &anna).await.len(), 1);

    // For somebody else everything in it is new, and who is no admin any more brings nothing.
    choose(&app, &ben, "Fotos", None).await;
    a_day(&app).await.expect("a day for ben");
    assert_eq!(all(&app, &ben).await.len(), 1);
    app.sql("UPDATE users SET is_admin = 0 WHERE id = ?1", [ben.id.clone()]).await;
    let refused = a_day(&app).await.expect_err("no admin");
    assert!(refused.contains("may not read"), "{refused}");
}

/// Makes opening the file fail, or no longer.
fn lock(dir: &tempfile::TempDir, path: &str, is_locked: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if is_locked { 0o000 } else { 0o644 };
    std::fs::set_permissions(dir.path().join("import").join(path), std::fs::Permissions::from_mode(mode))
        .expect("the mode");
}

const YEAR: &str = "Takeout/Google Fotos/Fotos von 2019";

/// A folder of a Takeout with a photo Google describes and one more, after its first day.
async fn takeout_arrives() -> (TestApp, tempfile::TempDir, Session) {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let about = described("Live.HEIC", 1_561_939_300, &json!({ "description": "Am Strand" }));
    put_settled(&dir, &format!("{YEAR}/Live.HEIC"), &picture(30, &[]));
    put_settled(&dir, &format!("{YEAR}/Live.HEIC.json"), &about);
    put_settled(&dir, &format!("{YEAR}/Metadaten.json"), &album("Fotos von 2019"));
    put_settled(&dir, &format!("{YEAR}/Datum.jpg"), &picture(20, &[]));
    choose(&app, &anna, "", None).await;
    a_day(&app).await.expect("the first day");
    assert_eq!(progress(&all(&app, &anna).await[0]), json!({ "total": 2, "created": 2 }));
    (app, dir, anna)
}

const PARTS: &str = "SELECT coalesce(a.caption, '') || '|' || (SELECT group_concat(r.role || ' ' || r.original_filename, ', ' \
     ORDER BY r.role DESC) FROM resources r WHERE r.asset_id = a.id) FROM assets a WHERE a.trashed_at IS NULL ORDER BY 1";

#[tokio::test]
async fn what_belongs_to_a_photo_of_a_takeout_finds_it_days_later() {
    let (app, dir, anna) = takeout_arrives().await;
    app.sql("UPDATE assets SET caption = 'Von Anna' WHERE caption = 'Am Strand'", []).await;

    // While something arrives the whole folder waits.
    put_settled(&dir, &format!("{YEAR}/Live.MP4"), &clip());
    put(&dir, format!("{YEAR}/Datum-bearbeitet.jpg"), &upright(20));
    a_day(&app).await.expect("a day amid the download");
    assert_eq!(all(&app, &anna).await.len(), 1);

    let edited = format!("{YEAR}/Datum-bearbeitet.jpg");
    touch(&dir, &edited, Duration::from_secs(3600));
    put_settled(&dir, &format!("{YEAR}/Datum.jpg.json"), &described("Datum.jpg", 1_546_300_800, &json!({})));
    a_day(&app).await.expect("the day after");
    let imports = all(&app, &anna).await;
    assert_eq!(progress(&imports[0]), json!({ "total": 4, "present": 2, "extended": 2 }));
    let whole =
        ["Von Anna|photo Live.HEIC, paired_video Live.MP4", "|photo Datum.jpg, full_size_photo Datum-bearbeitet.jpg"];
    let mut expected = whole.map(str::to_owned);
    expected.sort();
    assert_eq!(rows(&app, PARTS).await, expected, "what the user wrote stays");
}

#[tokio::test]
async fn the_video_of_a_photo_in_the_trash_stays_out() {
    let (app, dir, anna) = takeout_arrives().await;
    app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id WHERE caption = 'Am Strand'", []).await;

    put_settled(&dir, &format!("{YEAR}/Live.MP4"), &clip());
    a_day(&app).await.expect("the day after");

    assert_eq!(rows(&app, PARTS).await, ["|photo Datum.jpg"]);
    assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE role LIKE '%video'", []).await, 0);
    assert_eq!(all(&app, &anna).await.len(), 1);
}

#[tokio::test]
async fn a_folder_is_read_as_a_whole_only_with_descriptions_and_news() {
    let (app, dir, anna) = takeout_arrives().await;
    put_settled(&dir, "DCIM/a.jpg", &picture(1, &[]));
    a_day(&app).await.expect("the second day");
    // Only the photo that is new was read, and nothing of the Takeout.
    assert_eq!(progress(&all(&app, &anna).await[0]), json!({ "total": 1, "created": 1 }));

    // What cannot be opened would fail and leave an import.
    let known = ["DCIM/a.jpg".to_owned(), format!("{YEAR}/Live.HEIC"), format!("{YEAR}/Live.HEIC.json")];
    for path in &known {
        lock(&dir, path, true);
    }
    a_day(&app).await.expect("a day without news");
    assert_eq!(all(&app, &anna).await.len(), 2);
    put_settled(&dir, "DCIM/b.jpg", &picture(2, &[]));
    a_day(&app).await.expect("a day with news elsewhere");
    assert_eq!(progress(&all(&app, &anna).await[0]), json!({ "total": 1, "created": 1 }));
    for path in &known {
        lock(&dir, path, false);
    }
}

/// What Apple's camera writes into a photo to name the video that belongs to it.
fn apples_note(content_id: &str) -> Vec<u8> {
    let length = u32::try_from(content_id.len() + 1).expect("short");
    let mut note = b"Apple iOS\0\0\x01MM\0\x01\0\x11\0\x02".to_vec();
    note.extend(length.to_be_bytes());
    note.extend(32_u32.to_be_bytes());
    note.extend([0; 4]);
    note.extend(content_id.as_bytes());
    note.push(0);
    note
}

#[tokio::test]
async fn the_video_of_a_live_photo_from_icloud_finds_it_a_day_later() {
    const CONTENT_ID: &str = "0A1B2C3D-4E5F-4071-8293-A4B5C6D7E8F9";
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let note = dir.path().join("note");
    std::fs::write(&note, apples_note(CONTENT_ID)).expect("the note");
    put_settled(&dir, "2026/IMG_1.HEIC", &picture(1, &[&format!("-MakerNoteApple<={}", note.display())]));
    choose(&app, &anna, "", None).await;
    a_day(&app).await.expect("the first day");

    let film = dir.path().join("film.mp4");
    std::fs::write(&film, clip()).expect("the video");
    fixtures::tag(&film, &[&format!("-Keys:ContentIdentifier={CONTENT_ID}")]);
    put_settled(&dir, "2026/IMG_1_HEVC.MOV", &std::fs::read(&film).expect("the video"));
    a_day(&app).await.expect("the second day");

    assert_eq!(progress(&all(&app, &anna).await[0]), json!({ "total": 1, "extended": 1 }));
    assert_eq!(rows(&app, PARTS).await, ["|photo IMG_1.HEIC, paired_video IMG_1_HEVC.MOV"]);
}
