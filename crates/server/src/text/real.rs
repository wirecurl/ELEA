//! The real models end to end, and the search of a large library, with their measurements. `mise run test:ml` runs them
//! with the model files in `ELEA_TEST_TEXT_MODELS` on the photos in `ELEA_TEST_TEXTS`; beside `letter.jpg` stands
//! `letter.txt` with the words in it, and nothing beside a photo without text.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::time::Instant;

use rusqlite::Connection;
use uuid::Uuid;

use super::{Line, PP_OCR, Query};
use crate::db;
use crate::db::labels::Wanted;
use crate::db::sight::Libraries;
use crate::db::timeline::{Bounds, Filter};
use crate::error::Error;
use crate::jobs::{Derive, Job, run_now};
use crate::testing::{TestApp, measured_dir, peak_memory};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real models and photos: mise run test:ml"]
async fn the_real_models_read_what_photos_say() {
    let app = TestApp::with_texts(&PP_OCR, NonZeroUsize::new(4).expect("threads"));
    app.copy_models("ELEA_TEST_TEXT_MODELS", &PP_OCR.package);
    app.state().texts().models().check().expect("check");
    assert!(app.state().texts().models().ready(), "the model files are in ELEA_TEST_TEXT_MODELS");
    let anna = app.sign_up("anna", false).await;
    let mut photos = Vec::new();
    for entry in std::fs::read_dir(measured_dir("ELEA_TEST_TEXTS")).expect("photos") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|extension| extension == "jpg") {
            let asset = app.upload(&anna, "photo", &path).await;
            run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
            photos.push((path, asset));
        }
    }
    photos.sort();
    app.sql("DELETE FROM jobs", []).await;

    let started = Instant::now();
    while app.query_i64("SELECT count(*) FROM assets WHERE id NOT IN (SELECT asset_id FROM photo_texts)", []).await > 0
    {
        run_now(app.state(), Job::ReadTexts).await.expect("read");
    }
    println!(
        "{} photos in {:.2?}, elea-ml peak {} MB",
        photos.len(),
        started.elapsed(),
        peak_memory(app.state().search().worker_pid().expect("elea-ml runs"))
    );

    let (mut found, mut all) = (0, 0);
    for (path, asset) in photos {
        let name = path.file_stem().expect("a name").display();
        let lines = app.store().read(move |conn| Ok::<_, Error>(db::texts::lines(conn, &[asset])?)).await;
        let lines = lines.expect("lines").remove(&asset).unwrap_or_default();
        let Ok(truth) = std::fs::read_to_string(path.with_extension("txt")) else {
            if !lines.is_empty() {
                println!("{name}: {:?}", lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>());
            }
            continue;
        };
        let words: BTreeSet<&str> = truth.split_whitespace().collect();
        let queries = words.iter().filter_map(|word| Some((word, Query::new(word)?)));
        let (seen, missed): (Vec<_>, Vec<_>) = queries.partition(|(_, query)| !query.found(&lines).is_empty());
        println!(
            "{name}: {} of {}, not {:?}",
            seen.len(),
            seen.len() + missed.len(),
            missed.iter().map(|(word, _)| **word).collect::<Vec<_>>()
        );
        found += seen.len();
        all += seen.len() + missed.len();
    }
    println!("{found} of {all} words are found");
    assert!(found * 100 >= all * 85, "the models read too little");
}

const PHOTOS: u32 = 200_000;
/// One of so many photos has text, a page of `WORDS` words.
const WITH_TEXT: u32 = 5;
const WORDS: u32 = 60;

fn fill(conn: &Connection) -> rusqlite::Result<()> {
    let (library, user): (String, String) =
        conn.query_row("SELECT id, owner_id FROM libraries", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut asset = conn.prepare(
        "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, capture_source, \
           camera_photo, created_at, seq, thumbhash) \
         VALUES (?1, ?2, ?3, 'image', ?4, 0, 'local', 1, 0, 1, x'00')",
    )?;
    let mut blob = conn.prepare("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)")?;
    let mut resource = conn.prepare(
        "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at, \
           original_filename, camera_make, camera_model) \
         VALUES (?1, ?1, ?2, 'photo', '{}', 1, 'image', 0, ?3, 'FUJIFILM', iif(?4 % 2 = 0, 'X-T5', 'X100VI'))",
    )?;
    let mut primary = conn.prepare("UPDATE assets SET primary_resource_id = id WHERE id = ?1")?;
    let mut random = 0x2545_f491_u32;
    let mut word = || {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        // Some words are everywhere and most are rare.
        let rank = random % 40_000;
        format!("wort{}", rank / (1 + random % 50))
    };
    for photo in 0..PHOTOS {
        let id = Uuid::now_v7();
        asset.execute((id.to_string(), &library, &user, photo))?;
        blob.execute([format!("{photo:064x}")])?;
        resource.execute((
            id.to_string(),
            format!("{photo:064x}"),
            format!("IMG_{:04}.HEIC", photo % 10_000),
            photo,
        ))?;
        primary.execute([id.to_string()])?;
        let lines: Vec<Line> = (0..if photo % WITH_TEXT == 0 { WORDS / 5 } else { 0 })
            .map(|line| Line {
                text: (0..5).map(|_| word()).collect::<Vec<_>>().join(" "),
                confidence: 0.9876,
                corners: [[0.1234, 0.02 * f64::from(line)]; 4],
                words: vec![[0.1234, 0.2345]; 5],
                goes_on: false,
            })
            .collect();
        db::texts::record(conn, PP_OCR.id, id, &[0], Some(&lines), 0)?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures a large library: mise run test:ml"]
async fn finds_words_in_two_hundred_thousand_photos() {
    let app = TestApp::new();
    let anna = app.sign_up("anna", false).await;
    app.store().write(|tx| Ok::<_, Error>(fill(tx)?)).await.expect("filled");
    let size = "SELECT sum(pgsize) FROM dbstat WHERE name LIKE '%photo_texts%' OR name LIKE '%asset_words%' \
                  OR name LIKE 'search_index%'";
    println!("{} bytes for each photo", app.query_i64(size, []).await / i64::from(PHOTOS));
    let user: Uuid = anna.id.parse().expect("an id");
    for text in ["wort1", "wort1 wort2", "wort39999", "IMG_1234", "IMG", "X-T5", "Fuji", "IMG Fuji"] {
        let query = Query::new(text).expect("a query");
        for (kind, expression) in [
            ("whole", Some(query.expression(true, false))),
            ("beginnings", Some(query.expression(true, true))),
            ("beside the camera", query.beside_camera(true)),
            ("camera", Some(query.by_camera())),
        ] {
            let Some(expression) = expression else { continue };
            let started = Instant::now();
            let found = app
                .store()
                .read(move |conn| {
                    let libraries = Libraries::of(conn, user, elea_protocol::TimelineScope::All)?;
                    let filter = Filter {
                        archived: false,
                        favourites: false,
                        place: None,
                        people: Vec::new(),
                        collection: None,
                        trip: None,
                        labels: Wanted::default(),
                    };
                    Ok::<_, Error>(db::timeline::saying(conn, libraries, &filter, Bounds::default(), expression, 1000)?)
                })
                .await
                .expect("found");
            println!("{text:?}, {kind}: {} in {:.1?}", found.len(), started.elapsed());
        }
    }
}
