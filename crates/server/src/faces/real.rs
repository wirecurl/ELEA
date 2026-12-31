//! The real models end to end, and the grouping of a large library, with their measurements. `mise run test:ml` runs
//! them with the model files in `ELEA_TEST_FACE_MODELS` on the photos in `ELEA_TEST_FACES`, which has a directory for
//! each person with photos of them, alone or among others.

use std::collections::{BTreeMap, HashMap};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Instant;

use rusqlite::Connection;
use uuid::Uuid;

use super::BUFFALO_L;
use crate::error::Error;
use crate::jobs::{Derive, Job, run_now};
use crate::testing::{TestApp, measured_dir, peak_memory};
use crate::vectors::quantise;

/// The JPEGs in the directory of each person, with the name of it.
fn photos() -> Vec<(String, PathBuf)> {
    let mut photos = Vec::new();
    for person in std::fs::read_dir(measured_dir("ELEA_TEST_FACES")).expect("people") {
        let person = person.expect("entry");
        let name = person.file_name().into_string().expect("a name in UTF-8");
        for photo in std::fs::read_dir(person.path()).expect("a directory for each person") {
            let photo = photo.expect("entry").path();
            if photo.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("jpg")) {
                photos.push((name.clone(), photo));
            }
        }
    }
    photos.sort();
    photos
}

#[expect(clippy::cast_precision_loss, reason = "a measurement")]
fn share(part: usize, whole: usize) -> f64 {
    part as f64 / whole.max(1) as f64
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real models and photos: mise run test:ml"]
async fn the_real_models_tell_people_apart() {
    let app = TestApp::with_faces(&BUFFALO_L, NonZeroUsize::new(4).expect("threads"));
    app.copy_models("ELEA_TEST_FACE_MODELS", &BUFFALO_L.package);
    app.state().faces().models().check().expect("check");
    assert!(app.state().faces().models().ready(), "the model files are in ELEA_TEST_FACE_MODELS");
    app.sql("UPDATE settings SET faces_enabled = 1", []).await;
    let anna = app.sign_up("anna", false).await;
    let mut labels = HashMap::new();
    for (person, photo) in photos() {
        let asset = app.upload(&anna, "photo", &photo).await;
        run_now(app.state(), Job::Derive(Derive { asset })).await.expect("derived");
        labels.insert(asset.to_string(), person);
    }
    app.sql("DELETE FROM jobs", []).await;

    let started = Instant::now();
    while app.query_i64("SELECT count(*) FROM assets WHERE id NOT IN (SELECT asset_id FROM face_scans)", []).await > 0 {
        run_now(app.state(), Job::FindFaces).await.expect("looked at");
    }
    let looked = started.elapsed();
    let started = Instant::now();
    while app.query_i64("SELECT count(*) FROM faces WHERE pending = 1", []).await > 0 {
        run_now(app.state(), Job::GroupFaces).await.expect("grouped");
    }
    println!(
        "{} photos in {looked:.2?}, their {} faces grouped in {:.2?}, elea-ml peak {} MB",
        labels.len(),
        app.query_i64("SELECT count(*) FROM faces", []).await,
        started.elapsed(),
        peak_memory(app.state().search().worker_pid().expect("elea-ml runs")),
    );

    // Whom a face shows is known where it is the only one in the photo.
    let alone: Vec<(String, Option<String>)> = app
        .store()
        .read(|conn| {
            let mut statement =
                conn.prepare("SELECT asset_id, min(person_id) FROM faces GROUP BY asset_id HAVING count(*) = 1")?;
            Ok::<_, Error>(statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<_, _>>()?)
        })
        .await
        .expect("faces");
    let mut groups: BTreeMap<String, BTreeMap<&str, usize>> = BTreeMap::new();
    for (asset, group) in &alone {
        if let Some(group) = group {
            *groups.entry(group.clone()).or_default().entry(&labels[asset]).or_default() += 1;
        }
    }
    let grouped: usize = groups.values().flat_map(BTreeMap::values).sum();
    let right: usize = groups.values().filter_map(|people| people.values().max()).sum();
    println!(
        "{} people found; of {} photos of one person, {:.1} % are in a group and {:.1} % of those in the right one",
        app.query_i64("SELECT count(*) FROM people", []).await,
        alone.len(),
        100.0 * share(grouped, alone.len()),
        100.0 * share(right, grouped),
    );
    assert!(share(right, grouped) >= 0.98, "people are mixed up: {groups:#?}");
}

/// Numbers from -0.5 to 0.5 that are the same in every run.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        #[expect(clippy::cast_precision_loss, reason = "random values")]
        let value = (self.0 >> 40) as f32 / (1 << 24) as f32 - 0.5;
        value
    }

    fn vector(&mut self) -> Vec<f32> {
        (0..BUFFALO_L.dimensions).map(|_| self.next()).collect()
    }
}

const PHOTOS: u32 = 200_000;
const PEOPLE: usize = 300;

/// A library with one or two faces in every photo: half are of 300 people, the first of them the most often, half of
/// strangers. The newest `new` photos were just taken in, and the grouping knows the others.
fn fill(conn: &Connection, new: u32) -> rusqlite::Result<()> {
    let (library, user): (String, String) =
        conn.query_row("SELECT id, owner_id FROM libraries", [], |row| Ok((row.get(0)?, row.get(1)?)))?;
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let people: Vec<(String, Vec<f32>)> = (0..PEOPLE).map(|_| (Uuid::now_v7().to_string(), random.vector())).collect();
    for (person, _) in &people {
        conn.execute("INSERT INTO people (id, library_id, created_at, seq) VALUES (?1, ?2, 0, 1)", (person, &library))?;
    }
    let mut asset = conn.prepare(
        "INSERT INTO assets (id, library_id, contributor_id, kind, captured_local, captured_nanos, capture_source, \
           camera_photo, created_at, seq) VALUES (?1, ?2, ?3, 'image', ?4, 0, 'local', 1, 0, 1)",
    )?;
    let mut face = conn.prepare(
        "INSERT INTO faces (id, asset_id, library_id, \"left\", top, width, height, pixels, score, clarity, model, \
           vector, person_id, pending, created_at, seq) \
         VALUES (?1, ?2, ?3, 0.1, 0.1, 0.1, 0.1, 100, 0.9, 40, ?4, ?5, ?6, ?7, 0, 1)",
    )?;
    for photo in 0..PHOTOS {
        let id = Uuid::now_v7().to_string();
        asset.execute((&id, &library, &user, i64::from(photo) * 1000))?;
        let is_new = photo >= PHOTOS - new;
        // Two people of a photo are never the same one.
        for half in 0..=photo % 2 {
            let vector = random.vector();
            let near = (random.next() + 0.5).powi(3);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "from 0 up to half the number of people"
            )]
            let person = ((near * (PEOPLE / 2) as f32) as usize).min(PEOPLE / 2 - 1) * 2 + usize::from(half == 1);
            let person = (random.next() > 0.0).then(|| &people[person]);
            // Two faces of one person have a cosine of 0.5, as with real ones.
            let vector =
                person.map_or(vector.clone(), |(_, own)| own.iter().zip(&vector).map(|(a, b)| a + b).collect());
            let vector: Vec<u8> = quantise(&vector).0.into_iter().map(|value| value.to_ne_bytes()[0]).collect();
            let known = person.filter(|_| !is_new).map(|(id, _)| id);
            face.execute((Uuid::now_v7().to_string(), &id, &library, BUFFALO_L.id, vector, known, is_new))?;
        }
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: mise run test:ml"]
async fn groups_new_faces_of_two_hundred_thousand_photos() {
    for new in [1, 600] {
        let app = TestApp::with_faces(&BUFFALO_L, NonZeroUsize::MIN);
        app.sql("UPDATE settings SET faces_enabled = 1", []).await;
        app.sign_up("anna", false).await;
        app.store().write(move |tx| Ok::<_, Error>(fill(tx, new)?)).await.expect("filled");
        let waiting = app.query_i64("SELECT count(*) FROM faces WHERE pending = 1", []).await;
        let before = peak_memory(std::process::id());

        let started = Instant::now();
        let mut runs = 0;
        while app.query_i64("SELECT count(*) FROM faces WHERE pending = 1", []).await > 0 {
            run_now(app.state(), Job::GroupFaces).await.expect("grouped");
            runs += 1;
        }

        println!(
            "grouped {waiting} new faces among {} in {:.2?} and {runs} runs, peak {} MB, {before} MB before",
            app.query_i64("SELECT count(*) FROM faces", []).await,
            started.elapsed(),
            peak_memory(std::process::id()),
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM people", []).await, 300, "nobody new");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement: mise run test:ml"]
async fn looks_again_at_doubted_faces_of_two_hundred_thousand_photos() {
    let app = TestApp::with_faces(&BUFFALO_L, NonZeroUsize::MIN);
    app.sql("UPDATE settings SET faces_enabled = 1", []).await;
    app.sign_up("anna", false).await;
    app.store().write(|tx| Ok::<_, Error>(fill(tx, 0)?)).await.expect("filled");
    app.sql(
        "UPDATE faces SET doubted = 1 WHERE id IN (SELECT id FROM faces WHERE person_id IS NOT NULL LIMIT 1024)",
        [],
    )
    .await;
    let known = app.query_i64("SELECT count(*) FROM faces WHERE person_id IS NOT NULL", []).await;

    let started = Instant::now();
    run_now(app.state(), Job::GroupFaces).await.expect("grouped");

    println!("looked again at 1024 faces of {known} in {:.2?}", started.elapsed());
    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE doubted = 1", []).await, 0);
    assert_eq!(app.query_i64("SELECT count(*) FROM faces WHERE person_id IS NOT NULL", []).await, known);
}
