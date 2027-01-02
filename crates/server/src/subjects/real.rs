//! The real models end to end. `mise run test:ml` runs them with their files in `ELEA_TEST_SUBJECT_MODEL` and
//! `ELEA_TEST_SKY_MODELS` on the JPEGs in `ELEA_TEST_SUBJECTS`, `ELEA_TEST_SKIES` and `ELEA_TEST_GROUPS`, upright and up
//! to 2048 px long; the name of one without what is looked for, or without several persons, starts with `nothing`.

use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

use elea_media::Share;
use elea_protocol::SubjectKind;

use super::{BIREFNET_LITE, EOMT_SKYSEG, Seen, Subjects};
use crate::ml::Worker;
use crate::testing::{elea_ml, measured_dir, media, peak_memory};

/// What was measured on the photos of a directory.
struct Measured {
    right: usize,
    all: usize,
    /// In MB.
    peak: u64,
}

/// Looks for `kind` with the models in the directory `models` names, in the photos of the one `photos` names.
async fn measured(kind: SubjectKind, models: &str, photos: &str) -> Measured {
    let dir = tempfile::tempdir().expect("temporary directory");
    let sets = [&BIREFNET_LITE, &EOMT_SKYSEG];
    let set = if kind == SubjectKind::Subject { &BIREFNET_LITE } else { &EOMT_SKYSEG };
    for name in set.packages.iter().flat_map(|package| package.files).map(|spec| spec.name) {
        std::fs::copy(measured_dir(models).join(name), dir.path().join(name)).expect("model file");
    }
    let threads = NonZeroUsize::new(4).expect("threads");
    let worker = Worker::new(elea_ml(), threads, media().confine().clone(), dir.path().to_owned(), Share::default());
    let subjects = Subjects::new(sets, None, dir.path(), worker);
    subjects.finder(kind).check().expect("check");
    assert!(subjects.finder(kind).ready(), "the model files are in {models}");

    let (mut right, mut all, mut took) = (0, 0, Duration::ZERO);
    for entry in std::fs::read_dir(measured_dir(photos)).expect("photos") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|extension| extension != "jpg") {
            continue;
        }
        let name = path.file_name().expect("a name").to_string_lossy().into_owned();
        let photo = dir.path().join("photo.jpg");
        std::fs::copy(&path, &photo).expect("photo");
        let started = Instant::now();
        let found = match subjects.find(kind, photo).await.expect("an answer") {
            Seen::Map(map) => map.is_some(),
            Seen::Persons(persons, _) => persons.len() > 1,
        };
        println!("{name}: {} in {:.1?}", if found { "a map" } else { "nothing" }, started.elapsed());
        took += started.elapsed();
        right += usize::from(found != name.starts_with("nothing"));
        all += 1;
    }
    let peak = peak_memory(subjects.worker_pid().expect("elea-ml runs"));
    println!("{right} of {all} photos are right, {took:.1?} in all, elea-ml peak {peak} MB");
    Measured { right, all, peak }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real model and photos: mise run test:ml"]
async fn the_real_model_finds_the_subjects_of_photos() {
    let Measured { right, all, peak } =
        measured(SubjectKind::Subject, "ELEA_TEST_SUBJECT_MODEL", "ELEA_TEST_SUBJECTS").await;
    assert!(all > 0 && right * 100 >= all * 85, "the model finds too little or too much");
    assert!(peak < 1500, "it takes more than it makes sure of");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real models and photos: mise run test:ml"]
async fn the_real_models_find_the_sky_of_photos() {
    let Measured { right, all, peak } = measured(SubjectKind::Sky, "ELEA_TEST_SKY_MODELS", "ELEA_TEST_SKIES").await;
    assert!(all > 0 && right * 100 >= all * 95, "the models find too little or too much");
    assert!(peak < 600, "they take more than they make sure of");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real models and photos: mise run test:ml"]
async fn the_real_model_tells_the_persons_of_photos_apart() {
    let Measured { right, all, peak } = measured(SubjectKind::Person, "ELEA_TEST_SKY_MODELS", "ELEA_TEST_GROUPS").await;
    assert!(all > 0 && right * 100 >= all * 95, "the model finds too little or too much");
    assert!(peak < 600, "it takes more than it makes sure of");
}
