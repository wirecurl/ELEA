//! The real model end to end, with the measurements of the search. `mise run test:ml` runs it with the model files
//! in `ELEA_TEST_MODELS` on the photos in `ELEA_TEST_PHOTOS`, whose names start with what they show, such as
//! `dogbeach-1.jpg`.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::http::{Method, StatusCode};
use serde_json::json;
use uuid::Uuid;

use super::model::SIGLIP2;
use crate::db;
use crate::error::Error;
use crate::jobs::{Derive, Job, run_now};
use crate::testing::{Session, TestApp, request};

/// Each query with the labels of the photos it is meant to find first.
const QUERIES: [(&str, &[&str]); 8] = [
    ("Hund am Strand", &["dogbeach"]),
    ("dog on the beach", &["dogbeach"]),
    ("Sonnenuntergang", &["sunset"]),
    ("sunset", &["sunset"]),
    ("Geburtstagstorte", &["birthdaycake"]),
    ("birthday cake", &["birthdaycake"]),
    ("Schnee in den Bergen", &["snowmountain", "mountain", "snowy"]),
    ("snow in the mountains", &["snowmountain", "mountain", "snowy"]),
];

fn dir(variable: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| panic!("set {variable}; mise run test:ml does"), PathBuf::from)
}

/// What a photo shows, from its name.
fn label(path: &Path) -> String {
    let stem = path.file_stem().and_then(|stem| stem.to_str()).expect("a file name");
    stem.split(['-', '_']).next().unwrap_or(stem).to_owned()
}

/// A server with the real model, the photos uploaded and their thumbnails rendered, not yet embedded.
async fn library(threads: usize) -> (TestApp, Session, HashMap<Uuid, String>) {
    let app = TestApp::with_model(&SIGLIP2, NonZeroUsize::new(threads).expect("threads"));
    let models = app.state().derived().models_dir();
    std::fs::create_dir_all(&models).expect("models directory");
    for name in [SIGLIP2.image.name, SIGLIP2.text.name, SIGLIP2.tokenizer.name] {
        std::os::unix::fs::symlink(dir("ELEA_TEST_MODELS").join(name), models.join(name)).expect("link the model");
    }
    app.state().search().models().check().expect("check");
    assert!(app.state().search().models().ready(), "the model files are in ELEA_TEST_MODELS");
    let anna = app.sign_up("anna", false).await;
    let mut labels = HashMap::new();
    let mut photos: Vec<PathBuf> = std::fs::read_dir(dir("ELEA_TEST_PHOTOS"))
        .expect("photos")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("jpg")))
        .collect();
    photos.sort();
    for photo in photos {
        let asset = app.upload(&anna, "photo", &photo).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        labels.insert(asset, label(&photo));
    }
    app.sql("DELETE FROM jobs", []).await;
    (app, anna, labels)
}

/// Embeds every photo and returns how long it took.
async fn index(app: &TestApp) -> Duration {
    let start = Instant::now();
    while app
        .query_i64(
            "SELECT count(*) FROM assets a WHERE NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.asset_id = a.id)",
            [],
        )
        .await
        > 0
    {
        run_now(app.state(), Job::Embed).await.expect("embedded");
    }
    start.elapsed()
}

/// The peak memory of `elea-ml` so far, in MB.
fn peak_rss(app: &TestApp) -> u64 {
    let pid = app.state().search().worker_pid().expect("elea-ml runs");
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).expect("status");
    let kilobytes = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|value| value.trim().strip_suffix("kB"))
        .and_then(|value| value.trim().parse::<u64>().ok())
        .expect("VmHWM");
    kilobytes / 1024
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real model and photos: mise run test:ml"]
async fn the_real_model_finds_photos_by_english_and_german_text() {
    for threads in [1, 4] {
        let (app, _, labels) = library(threads).await;
        let took = index(&app).await;
        #[expect(clippy::cast_precision_loss, reason = "a measurement")]
        let rate = labels.len() as f64 / took.as_secs_f64();
        println!(
            "indexing with {threads} threads: {} photos in {took:.2?}, {rate:.1} photos/s, elea-ml peak {} MB",
            labels.len(),
            peak_rss(&app)
        );
    }

    let (app, anna, labels) = library(4).await;
    index(&app).await;
    let model = SIGLIP2.id;
    let ids: Vec<Uuid> = labels.keys().copied().collect();
    let vectors = app
        .store()
        .read(move |conn| Ok::<_, Error>(db::embeddings::vectors(conn, model, &ids)?))
        .await
        .expect("vectors");
    let mut failures = Vec::new();
    for (text, expected) in QUERIES {
        let started = Instant::now();
        let response = app
            .send(request(Method::POST, "/api/search").session(&anna).json(&json!({ "text": text, "scope": "all" })))
            .await;
        let first = started.elapsed();
        let started = Instant::now();
        app.send(request(Method::POST, "/api/search").session(&anna).json(&json!({ "text": text, "scope": "all" })))
            .await;
        let again = started.elapsed();
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        let found: Vec<String> = response.json()["assets"]
            .as_array()
            .expect("assets")
            .iter()
            .map(|asset| labels[&asset["id"].as_str().expect("id").parse::<Uuid>().expect("uuid")].clone())
            .collect();
        let query = app.state().search().embed_text(text).await.expect("embedded");
        let mut scores: Vec<(f32, &str)> = vectors
            .iter()
            .map(|(asset, vector)| (vector.iter().zip(query.iter()).map(|(a, b)| a * b).sum(), labels[asset].as_str()))
            .collect();
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        let best: Vec<String> = scores.iter().take(8).map(|(score, label)| format!("{label} {score:.3}")).collect();
        println!(
            "{text:?}: {first:.0?} (again {again:.0?}), {} found: {found:?}\n    best: {}",
            found.len(),
            best.join(", ")
        );
        if !found.first().is_some_and(|label| expected.contains(&label.as_str())) {
            failures.push(text);
        }
    }
    println!("elea-ml peak {} MB with both towers", peak_rss(&app));
    assert_eq!(failures, Vec::<&str>::new(), "these queries did not find what they describe first");
}
