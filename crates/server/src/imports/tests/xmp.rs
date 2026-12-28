//! `.xmp` files beside the photos of an import.

use super::*;

/// An `.xmp` file written on the first day of `year`; none for an unknown time.
fn said(year: Option<u32>, rating: u8, word: &str, caption: &str) -> Vec<u8> {
    let written =
        year.map_or_else(String::new, |year| format!("<xmp:MetadataDate>{year}-01-01T00:00:00Z</xmp:MetadataDate>"));
    let words = format!("<dc:subject><rdf:Bag><rdf:li>{word}</rdf:li></rdf:Bag></dc:subject>");
    let text = format!(
        "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{caption}</rdf:li></rdf:Alt></dc:description>"
    );
    fixtures::xmp(&format!("{written}<xmp:Rating>{rating}</xmp:Rating>{words}{text}")).into_bytes()
}

/// What each photo has: its library, its name, its stars, its keywords and its caption.
const LABELS: &str = "SELECT concat_ws(' ', l.kind, coalesce(p.original_filename, 'uploaded'), \
      coalesce((SELECT nullif(rating, 0) FROM asset_ratings WHERE asset_id = a.id), '-'), \
      coalesce((SELECT group_concat(name, '+' ORDER BY key) FROM asset_keywords WHERE asset_id = a.id AND belongs = 1), '-'), \
      coalesce(a.caption, '-')) \
    FROM assets a JOIN resources p ON p.id = a.primary_resource_id JOIN libraries l ON l.id = a.library_id ORDER BY a.id";

/// Imports the files with these options, and returns what came of them.
async fn come_in(app: &TestApp, session: &Session, options: &str, files: Vec<(&str, Vec<u8>)>) -> (String, Value) {
    let ready = scanned(app, session, files).await;
    let done = brought(app, session, id_of(&ready), options).await;
    assert_eq!(done["state"], "done", "{done}");
    (id_of(&ready).to_owned(), progress(&done))
}

/// The options for everything to go into this library.
fn into(library: &str) -> String {
    ALL.replace("null", &format!("\"{library}\""))
}

/// The remarks of a report as path and reason, all of files that were skipped.
async fn skipped(app: &TestApp, session: &Session, import: &str) -> Vec<(String, String)> {
    let mut remarks: Vec<_> = report(app, session, import)
        .await
        .into_iter()
        .map(|(path, outcome, reason)| {
            assert_eq!(outcome, "skipped", "{path}");
            (path, reason)
        })
        .collect();
    remarks.sort();
    remarks
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected.iter().map(|&(one, other)| (one.to_owned(), other.to_owned())).collect()
}

#[tokio::test]
async fn xmp_files_come_in_with_the_photos_they_are_for() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let beach = said(Some(2024), 4, "Strand", "Am Meer");
    let files = || {
        vec![
            ("Fotos/a.xmp", beach.clone()),
            ("Fotos/a.jpg", picture(1, &["-XMP-xmp:Rating=1", "-XMP-dc:Subject=Datei"])),
            ("Fotos/B.JPG.xmp", said(None, 5, "Berg", "Oben")),
            ("Fotos/b.jpg", picture(2, &[])),
            ("Fotos/b.png", picture(3, &[])),
            ("Fotos/b.xmp", said(None, 2, "Unklar", "Unklar")),
            ("Fotos/c.jpg", picture(4, &[])),
            ("Fotos/c.xmp", b"<html>no XMP".to_vec()),
            ("Fotos/d.jpg", picture(5, &[])),
            ("Fotos/d.xmp", vec![b' '; 8 * 1024 * 1024 + 1]),
            ("Fotos/fort.xmp", said(None, 1, "Fort", "Fort")),
            ("Anderswo/a.xmp", said(None, 1, "Fremd", "Fremd")),
        ]
    };

    let ready = scanned(&app, &anna, files()).await;
    let preview = found(&ready);
    assert_eq!(
        (&preview["photos"], &preview["sidecars"], &preview["otherFiles"], &preview["albums"], &preview["unreadable"]),
        (&json!(5), &json!(3), &json!(4), &json!(1), &Value::Null)
    );
    let id = id_of(&ready);
    let done = brought(&app, &anna, id, ALL).await;

    assert_eq!((done["state"].as_str(), progress(&done)), (Some("done"), json!({ "total": 5, "created": 5 })));
    let left_out = pairs(&[
        ("Anderswo/a.xmp", "sidecarAlone"),
        ("Fotos/b.xmp", "sidecarAmbiguous"),
        ("Fotos/c.xmp", "broken"),
        ("Fotos/d.xmp", "tooLarge"),
        ("Fotos/fort.xmp", "sidecarAlone"),
    ]);
    assert_eq!(skipped(&app, &anna, id).await, left_out);
    let mut labels = rows(&app, LABELS).await;
    labels.sort();
    let expected = [
        "personal a.jpg 4 Datei+Strand Am Meer",
        "personal b.jpg 5 Berg Oben",
        "personal b.png - - -",
        "personal c.jpg - - -",
        "personal d.jpg - - -",
    ];
    assert_eq!(labels, expected);
    let kept = app.query_text("SELECT blob_sha256 FROM resources WHERE original_filename = 'a.xmp'").await;
    let kept = std::fs::read(app.state().storage().original_path(kept.parse().expect("a hash"))).expect("the file");
    assert_eq!(kept, beach, "to the byte");

    let changes = "SELECT max(seq) FROM assets";
    let before = app.query_i64(changes, []).await;
    let (again, second) = come_in(&app, &anna, ALL, files()).await;
    assert_eq!(second, json!({ "total": 5, "present": 5 }), "nothing is news");
    assert_eq!(skipped(&app, &anna, &again).await, left_out);
    assert_eq!(app.query_i64(changes, []).await, before);
    assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE role = 'sidecar'", []).await, 2);
}

#[tokio::test]
async fn a_folder_imported_again_tells_how_many_photos_got_something() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let photos = || vec![("a.jpg", picture(1, &[])), ("b.jpg", picture(2, &[])), ("c.jpg", picture(3, &[]))];
    let with = |xmp: Vec<(&'static str, Vec<u8>)>| photos().into_iter().chain(xmp).collect::<Vec<_>>();
    come_in(&app, &anna, ALL, photos()).await;

    let first = with(vec![("a.xmp", said(Some(2024), 3, "See", "Alt")), ("b.xmp", said(Some(2024), 0, "Zoo", "Tier"))]);
    let ready = scanned(&app, &anna, first.clone()).await;
    assert_eq!((&ready["preview"]["alreadyThere"], &ready["preview"]["sidecars"]), (&json!(3), &json!(2)));
    let done = brought(&app, &anna, id_of(&ready), ALL).await;
    assert_eq!(progress(&done), json!({ "total": 3, "present": 3, "updated": 2 }));
    let labels = ["personal a.jpg 3 See Alt", "personal b.jpg - Zoo Tier", "personal c.jpg - - -"];
    assert_eq!(rows(&app, LABELS).await, labels);
    assert_eq!(come_in(&app, &anna, ALL, first).await.1, json!({ "total": 3, "present": 3 }));

    // A newer one counts, an older one or one that says the same is no news, and two for a photo change it once.
    let next = with(vec![
        ("a.xmp", said(Some(2025), 5, "Meer", "Neu")),
        ("a.jpg.xmp", said(Some(2026), 5, "Meer", "Neuer")),
        ("b.xmp", said(Some(2020), 5, "Alt", "Alt")),
        ("b.jpg.xmp", said(Some(2025), 0, "Zoo", "Tier")),
    ]);
    assert_eq!(come_in(&app, &anna, ALL, next).await.1, json!({ "total": 3, "present": 3, "updated": 1 }));
    let labels = ["personal a.jpg 5 Meer Neuer", "personal b.jpg - Zoo Tier", "personal c.jpg - - -"];
    assert_eq!(rows(&app, LABELS).await, labels);
}

#[tokio::test]
async fn what_was_cleared_by_hand_does_not_come_back_and_is_not_counted() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let xmp = said(Some(2024), 3, "See", "Alt");
    come_in(&app, &anna, ALL, vec![("a.jpg", picture(1, &[])), ("a.xmp", xmp.clone())]).await;
    let asset = app.query_text("SELECT id FROM assets").await;
    for command in [
        json!({ "type": "setRating", "assetIds": [asset], "rating": null }),
        json!({ "type": "setCaption", "assetId": asset, "caption": null }),
        json!({ "type": "changeKeywords", "assetIds": [asset], "add": [], "remove": ["See"] }),
    ] {
        let body = json!({ "id": Uuid::now_v7(), "command": command });
        let answer = app.send(request(Method::POST, "/api/commands").session(&anna).json(&body)).await;
        assert_eq!(answer.status, StatusCode::OK, "{command}: {:?}", answer.body);
    }
    assert_eq!(rows(&app, LABELS).await, ["personal a.jpg - - -"]);

    for xmp in [xmp, said(Some(2025), 4, "See", "Neu")] {
        let (_, progress) = come_in(&app, &anna, ALL, vec![("a.jpg", picture(1, &[])), ("a.xmp", xmp)]).await;
        assert_eq!(progress, json!({ "total": 1, "present": 1 }));
        assert_eq!(rows(&app, LABELS).await, ["personal a.jpg - - -"]);
    }
}

#[tokio::test]
async fn only_the_photo_in_the_library_of_the_import_gets_what_the_xmp_file_says() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ben = app.sign_up("ben", false).await;
    let eve = app.sign_up("eve", false).await;
    let users = [&anna, &ben].map(|user| user.id.parse::<Uuid>().expect("an id"));
    app.store()
        .write(move |tx| {
            db::libraries::create_shared(tx, users[0], "Familie", db::now())?;
            let shared = db::libraries::shared_of_member(tx, users[0])?;
            Ok::<_, crate::error::Error>(db::libraries::add_member(tx, shared, users[1], db::now())?)
        })
        .await
        .expect("the shared library");
    let photo = || ("a.jpg", picture(1, &[]));
    let xmp = |year: u32, word: &str| ("a.xmp", said(Some(year), 3, word, word));
    let elsewhere = pairs(&[("a.xmp", "sidecarElsewhere")]);

    // Only Anna sees hers, so that Ben's becomes a photo of its own.
    come_in(&app, &anna, &into("personal"), vec![photo()]).await;
    let (import, progress) = come_in(&app, &anna, &into("shared"), vec![photo(), xmp(2024, "Falsch")]).await;
    assert_eq!(
        (progress, skipped(&app, &anna, &import).await),
        (json!({ "total": 1, "present": 1 }), elsewhere.clone())
    );
    let (_, progress) = come_in(&app, &ben, &into("shared"), vec![photo(), xmp(2024, "Ben")]).await;
    assert_eq!(progress, json!({ "total": 1, "created": 1 }));
    assert_eq!(rows(&app, LABELS).await, ["personal a.jpg - - -", "shared a.jpg 3 Ben Ben"]);

    let updated = json!({ "total": 1, "present": 1, "updated": 1 });
    let (_, progress) = come_in(&app, &anna, &into("shared"), vec![photo(), xmp(2025, "Alle")]).await;
    assert_eq!((progress, rows(&app, LABELS).await[0].as_str()), (updated.clone(), "personal a.jpg - - -"));
    let (_, progress) = come_in(&app, &anna, &into("personal"), vec![photo(), xmp(2026, "Anna")]).await;
    assert_eq!(progress, updated);
    assert_eq!(rows(&app, LABELS).await, ["personal a.jpg 3 Anna Anna", "shared a.jpg 3 Alle Alle"]);

    // Without a choice the rules decide, and by default everything is personal.
    let (_, progress) = come_in(&app, &anna, ALL, vec![photo(), xmp(2027, "Regel")]).await;
    assert_eq!(progress, json!({ "total": 1, "present": 1, "updated": 1 }));
    app.sql(
        "INSERT INTO contribution_rules (id, user_id, camera_only, created_at) VALUES ('rule', ?1, 0, 0)",
        [anna.id.clone()],
    )
    .await;
    come_in(&app, &anna, ALL, vec![photo(), xmp(2028, "Geteilt")]).await;
    let labels = ["personal a.jpg 3 Regel Regel", "shared a.jpg 3 Geteilt Geteilt"];
    assert_eq!(rows(&app, LABELS).await, labels);

    // Ben has it only in the shared library: that is not where this import goes, and nobody tells him of Anna's.
    let (import, _) = come_in(&app, &ben, &into("personal"), vec![photo(), xmp(2029, "Falsch")]).await;
    assert_eq!(skipped(&app, &ben, &import).await, elsewhere);
    let (import, progress) = come_in(&app, &eve, ALL, vec![photo(), xmp(2030, "Eve")]).await;
    assert_eq!((progress, skipped(&app, &eve, &import).await), (json!({ "total": 1, "created": 1 }), Vec::new()));
    assert_eq!(rows(&app, LABELS).await, [labels[0], labels[1], "personal a.jpg 3 Eve Eve"]);
    // Without a choice it counts wherever it is.
    let (_, progress) = come_in(&app, &ben, ALL, vec![photo(), xmp(2031, "Ben")]).await;
    assert_eq!((progress, rows(&app, LABELS).await[1].as_str()), (updated, "shared a.jpg 3 Ben Ben"));
}

#[tokio::test]
async fn xmp_files_in_archives_and_beside_copies_find_their_photo() {
    let (app, dir) = with_folder();
    let anna = app.sign_up("anna", true).await;
    let (one, other) = (said(Some(2024), 3, "See", "Alt"), said(Some(2025), 4, "Meer", "Neu"));
    let archive = zip(&[
        ("Archiv/a.xmp", &one),
        ("Archiv/a.jpg", &picture(1, &[])),
        ("Archiv/b.xmp", &one),
        ("Archiv/b.jpg", &picture(2, &[])),
    ]);
    put(&dir, "Archiv.zip", &archive);
    put(&dir, "Kopien/a.jpg", &picture(1, &[]));
    put(&dir, "Kopien/a.xmp", &one);
    put(&dir, "Neuer/a.jpg", &picture(1, &[]));
    put(&dir, "Neuer/a.xmp", &other);
    let id = pick(&app, &anna, "").await.json()["id"].as_str().expect("an id").to_owned();
    let ready = work(&app, &anna, &id).await;
    assert_eq!((&ready["preview"]["photos"], &ready["preview"]["sidecars"]), (&json!(2), &json!(4)));

    let done = brought(&app, &anna, &id, ALL).await;

    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(progress(&done), json!({ "total": 4, "created": 2, "repeated": 2 }));
    let mut labels = rows(&app, LABELS).await;
    labels.sort();
    assert_eq!(labels, ["personal a.jpg 4 Meer Neu", "personal b.jpg 3 See Alt"]);
    assert_eq!(app.query_i64("SELECT count(*) FROM resources WHERE role = 'sidecar'", []).await, 3);
    assert_eq!(rows(&app, "SELECT name FROM albums ORDER BY name").await, ["Archiv", "Kopien", "Neuer"]);
}

#[tokio::test]
async fn an_xmp_file_of_an_uploaded_archive_is_brought_before_that_is_removed() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let archive = zip(&[("a.xmp", &said(None, 3, "See", "Alt")), ("a.jpg", &picture(1, &[]))]);
    let (import, _) = come_in(&app, &anna, ALL, vec![("Archiv.zip", archive)]).await;
    assert_eq!(rows(&app, LABELS).await, ["personal a.jpg 3 See Alt"]);
    assert!(!app.state().storage().imports_dir().join(import).exists());
}

#[tokio::test]
async fn an_xmp_file_stays_out_with_its_photo() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let xmp = || said(None, 3, "See", "Alt");
    let files = || {
        vec![
            ("a.jpg", picture(1, &[])),
            ("a.xmp", xmp()),
            ("b.jpg", picture(2, &[])),
            ("b.xmp", xmp()),
            ("c.jpg", b"<html>no photo".to_vec()),
            ("c.xmp", xmp()),
        ]
    };
    come_in(&app, &anna, ALL, vec![("a.jpg", picture(1, &[]))]).await;
    app.sql("UPDATE assets SET trashed_at = 1, trashed_by = contributor_id", []).await;
    app.sql(
        "INSERT INTO deleted_files (user_id, sha256, deleted_at) VALUES (?1, ?2, 1)",
        (anna.id.clone(), crate::storage::Sha256::of(&picture(2, &[])).to_string()),
    )
    .await;

    let ready = scanned(&app, &anna, files()).await;
    assert_eq!((&ready["preview"]["deletedBefore"], &ready["preview"]["sidecars"]), (&json!(2), &json!(1)));
    let id = id_of(&ready);
    brought(&app, &anna, id, ALL).await;

    let reasons: Vec<_> = report(&app, &anna, id).await.into_iter().map(|(path, _, reason)| (path, reason)).collect();
    let expected = pairs(&[
        ("a.jpg", "inTrash"),
        ("a.xmp", "inTrash"),
        ("b.jpg", "deletedBefore"),
        ("b.xmp", "deletedBefore"),
        ("c.jpg", "unsupportedMedia"),
        ("c.xmp", "sidecarAlone"),
    ]);
    assert_eq!(reasons, expected);
    assert_eq!(rows(&app, LABELS).await, ["personal a.jpg - - -"]);
}

#[tokio::test]
async fn an_xmp_file_is_tried_again_with_its_photo_and_matched_anew_with_more_files() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    let ready = scanned(&app, &anna, vec![("a.xmp", said(None, 3, "See", "Alt"))]).await;
    assert_eq!(found(&ready), json!({ "otherFiles": 1 }));
    let id = id_of(&ready);
    upload(&app, &anna, id, "a.jpg", picture(1, &[])).await;
    step(&app, &anna, id, "scan").await;
    let ready = work(&app, &anna, id).await;
    assert_eq!((&ready["preview"]["sidecars"], &ready["preview"]["otherFiles"]), (&json!(1), &json!(0)));
    upload(&app, &anna, id, "a.png", picture(2, &[])).await;
    step(&app, &anna, id, "scan").await;
    assert_eq!(work(&app, &anna, id).await["preview"]["sidecars"], 0, "it may be that of either");
    upload(&app, &anna, id, "b.jpg", picture(3, &[])).await;
    upload(&app, &anna, id, "b.xmp", said(None, 4, "Meer", "Neu")).await;
    step(&app, &anna, id, "scan").await;
    assert_eq!(work(&app, &anna, id).await["preview"]["sidecars"], 1);

    // Originals cannot be stored for the moment.
    let originals = app.state().storage().original_path(crate::storage::Sha256::of(b"x"));
    let originals = originals.ancestors().nth(3).expect("the originals").to_owned();
    std::fs::remove_dir(&originals).expect("still empty");
    std::fs::write(&originals, b"").expect("in the way");
    let failed = brought(&app, &anna, id, ALL).await;
    assert_eq!((failed["state"].as_str(), progress(&failed)), (Some("failed"), json!({ "total": 3, "failed": 3 })));
    std::fs::remove_file(&originals).expect("out of the way");
    std::fs::create_dir(&originals).expect("the originals");
    step(&app, &anna, id, "resume").await;

    assert_eq!(work(&app, &anna, id).await["state"], "done");
    let mut labels = rows(&app, LABELS).await;
    labels.sort();
    assert_eq!(labels, ["personal a.jpg - - -", "personal a.png - - -", "personal b.jpg 4 Meer Neu"]);
    assert_eq!(skipped(&app, &anna, id).await, pairs(&[("a.xmp", "sidecarAmbiguous")]));
}

#[tokio::test]
async fn a_caption_that_was_cut_is_told_and_an_undone_import_leaves_what_it_added() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    come_in(&app, &anna, ALL, vec![("a.jpg", picture(1, &[]))]).await;
    let long = said(None, 3, "See", &"ä".repeat(3000));
    let files = || {
        vec![("a.jpg", picture(1, &[])), ("a.xmp", long.clone()), ("b.jpg", picture(2, &[])), ("b.xmp", long.clone())]
    };
    let (import, progress) = come_in(&app, &anna, ALL, files()).await;
    assert_eq!(progress, json!({ "total": 2, "created": 1, "present": 1, "updated": 1 }));
    let remarks: Vec<_> = report(&app, &anna, &import).await;
    let cut = |path: &str| (path.to_owned(), "imported".to_owned(), "captionCut".to_owned());
    assert_eq!(remarks, [cut("a.xmp"), cut("b.xmp")]);

    undone(&app, &anna, &import).await;
    assert_eq!(rows(&app, NOT_TRASHED).await, ["a.jpg"]);
    assert!(rows(&app, LABELS).await[0].starts_with("personal a.jpg 3 See ää"));
    let (import, again) = come_in(&app, &anna, ALL, files()).await;
    assert_eq!(again, json!({ "total": 2, "created": 1, "present": 1 }), "the other came from the trash");
    assert_eq!(report(&app, &anna, &import).await, []);
}
