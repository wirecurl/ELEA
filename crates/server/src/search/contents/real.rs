//! How long a large library takes to be sorted, and what somebody who uses it meanwhile notices: `mise run test:ml`.

use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use half::f16;
use rusqlite::Connection;
use serde_json::json;
use uuid::Uuid;

use super::tests::examples;
use crate::codes::READER;
use crate::db;
use crate::error::Error;
use crate::jobs::{Job, run_now};
use crate::search::SIGLIP2;
use crate::testing::{Session, TestApp, request};

const PHOTOS: u32 = 200_000;

/// Fills the library of the one user. Of a hundred photos five are documents, two receipts, one is handwriting and two
/// are illustrations. Returns the newest photo.
fn fill(conn: &Connection) -> rusqlite::Result<Uuid> {
    let (library, user): (String, String) =
        conn.query_row("SELECT id, owner_id FROM libraries", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let vectors = examples()
        .into_iter()
        .map(|vector| vector.into_iter().flat_map(|value| f16::from_f32(value).to_le_bytes()).collect::<Vec<_>>());
    let vectors: Vec<_> = vectors.collect();
    let mut asset = conn.prepare(
        "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, capture_source, \
           camera_photo, created_at, seq, thumbhash) \
         VALUES (?1, ?2, ?3, 'image', ?4 * 1000, 0, 'local', 1, 0, ?4, x'00')",
    )?;
    let mut blob = conn.prepare("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 1, 0)")?;
    let mut resource = conn.prepare(
        "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, created_at) \
         VALUES (?1, ?1, ?2, 'photo', '{}', 1, 'image', 0)",
    )?;
    let mut primary = conn.prepare("UPDATE assets SET primary_resource_id = id WHERE id = ?1")?;
    let mut embedding =
        conn.prepare("INSERT INTO embeddings (asset_id, model, vector, seq, created_at) VALUES (?1, ?2, ?3, ?4, 0)")?;
    let mut newest = Uuid::nil();
    for photo in 0..PHOTOS {
        newest = Uuid::now_v7();
        let id = newest.to_string();
        let seq = photo + 1;
        asset.execute((&id, &library, &user, seq))?;
        blob.execute([format!("{photo:064x}")])?;
        resource.execute((&id, format!("{photo:064x}")))?;
        primary.execute([&id])?;
        let shows = match photo % 100 {
            0..5 => 0,
            5..7 => 1,
            7 => 2,
            8..10 => 3,
            _ => 4,
        };
        embedding.execute((&id, SIGLIP2.id, &vectors[shows], seq))?;
    }
    conn.execute("UPDATE sequence SET value = ?1", [PHOTOS])?;
    Ok(newest)
}

/// How long the answers to `count` rounds took, of somebody who opens the timeline and marks a photo as a favourite.
async fn used(app: &TestApp, session: &Session, photo: Uuid, count: usize) -> [Vec<Duration>; 2] {
    let mut took = [Vec::new(), Vec::new()];
    for round in 0..count {
        let started = Instant::now();
        let buckets = request(Method::GET, "/api/timeline/buckets?scope=all").session(session).empty();
        assert_eq!(app.send(buckets).await.status, StatusCode::OK);
        took[0].push(started.elapsed());

        let command = json!({ "type": "setFavourite", "assetIds": [photo], "favourite": round % 2 == 0 });
        let body = json!({ "id": Uuid::now_v7(), "command": command });
        let started = Instant::now();
        let answer = app.send(request(Method::POST, "/api/commands").session(session).json(&body)).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        took[1].push(started.elapsed());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    took
}

fn tell(when: &str, took: [Vec<Duration>; 2]) {
    for (what, mut took) in ["timeline", "favourite"].into_iter().zip(took) {
        took.sort();
        let (half, most, last) = (took[took.len() / 2], took[took.len() * 95 / 100], took[took.len() - 1]);
        println!("{when}, {what}: half within {half:.1?}, 95 % within {most:.1?}, all within {last:.1?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures a large library: mise run test:ml"]
async fn sorts_two_hundred_thousand_photos() {
    let app = TestApp::with_model(&SIGLIP2, std::num::NonZeroUsize::MIN);
    let anna = app.sign_up("anna", false).await;
    let newest = app.store().write(|tx| Ok::<_, Error>(fill(tx)?)).await.expect("filled");
    app.sql("DELETE FROM jobs", []).await;
    tell("Before", used(&app, &anna, newest, 100).await);

    let sorting = async {
        let mut runs = Vec::new();
        loop {
            let started = Instant::now();
            run_now(app.state(), Job::SortContents).await.expect("sorted");
            runs.push(started.elapsed());
            if app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'sort_contents'", []).await == 0 {
                break runs;
            }
            app.sql("DELETE FROM jobs", []).await;
        }
    };
    let (runs, took) = tokio::join!(sorting, used(&app, &anna, newest, 100));
    println!(
        "{} runs in {:.1?}, the first {:.1?}, the last {:.1?}, the longest {:.1?}",
        runs.len(),
        runs.iter().sum::<Duration>(),
        runs[0],
        runs[runs.len() - 1],
        runs.iter().max().expect("a run")
    );
    tell("Meanwhile", took);
    let sorted = app.query_i64("SELECT count(*) FROM asset_traits", []).await;
    assert_eq!(sorted, i64::from(PHOTOS / 10));

    // The oldest photos come last, so finding them passes all the others.
    app.sql(
        "INSERT INTO photo_codes (asset_id, model, codes) \
         SELECT id, ?1, '[]' FROM assets ORDER BY id DESC LIMIT (SELECT count(*) - 32 FROM assets)",
        [READER],
    )
    .await;
    let started = Instant::now();
    let last = app.store().read(|conn| Ok::<_, Error>(db::codes::unread(conn, READER, 32)?)).await.expect("photos");
    println!("The last {} photos to look for codes in are found in {:.1?}", last.len(), started.elapsed());
    for uri in ["/api/collections/progress?scope=all", "/api/collections?scope=all"] {
        let started = Instant::now();
        assert_eq!(app.send(request(Method::GET, uri).session(&anna).empty()).await.status, StatusCode::OK);
        println!("{uri} takes {:.1?}", started.elapsed());
    }
}
