//! The daily import of what is new in a folder on the server.

use std::time::{Duration, SystemTime};

use super::*;

/// Puts a file there that nobody touched for a day.
fn put_settled(dir: &tempfile::TempDir, path: &str, bytes: &[u8]) {
    put(dir, path, bytes);
    touch(dir, path, Duration::from_secs(86_400));
}

fn touch(dir: &tempfile::TempDir, path: &str, ago: Duration) {
    let file = std::fs::File::options().write(true).open(dir.path().join("import").join(path)).expect("the file");
    file.set_modified(SystemTime::now() - ago).expect("touched");
}

/// Has the folder import turned on for what `session` picks.
async fn choose(app: &TestApp, session: &Session, folder: &str, library: Option<&str>) -> TestResponse {
    let body = json!({ "schedule": { "enabled": true, "folder": { "folder": folder, "library": library } } });
    app.send(request(Method::PATCH, "/api/admin/jobs/folder").session(session).json(&body)).await
}

/// Lets a day's import run to its end.
async fn a_day(app: &TestApp) -> Result<(), String> {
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
    assert_eq!(before["schedule"], json!({ "enabled": false, "at": "03:00", "nextAt": null, "folder": null }));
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
