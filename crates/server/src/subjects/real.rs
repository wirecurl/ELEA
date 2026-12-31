//! The real model end to end. `mise run test:ml` runs it with the model file in `ELEA_TEST_SUBJECT_MODEL` on the JPEGs in
//! `ELEA_TEST_SUBJECTS`, upright and up to 2048 px long; the name of one without a subject starts with `nothing`.

use std::num::NonZeroUsize;
use std::time::Instant;

use elea_media::Share;

use super::{BIREFNET_LITE, Subjects};
use crate::ml::Worker;
use crate::testing::{elea_ml, measured_dir, media, peak_memory};

/// What `elea-ml` asks to be free before it loads the model, in MB.
const FREE: u64 = 1500;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the real model and photos: mise run test:ml"]
async fn the_real_model_finds_the_subjects_of_photos() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let name = BIREFNET_LITE.package.files[0].name;
    std::fs::copy(measured_dir("ELEA_TEST_SUBJECT_MODEL").join(name), dir.path().join(name)).expect("model file");
    let reachable = dir.path().to_owned();
    let threads = NonZeroUsize::new(4).expect("threads");
    let worker = Worker::new(elea_ml(), threads, media().confine().clone(), reachable.clone(), Share::default());
    let subjects = Subjects::new(&BIREFNET_LITE, None, reachable, worker);
    subjects.models().check().expect("check");
    assert!(subjects.models().ready(), "the model file is in ELEA_TEST_SUBJECT_MODEL");

    let (mut right, mut all) = (0, 0);
    for entry in std::fs::read_dir(measured_dir("ELEA_TEST_SUBJECTS")).expect("photos") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|extension| extension != "jpg") {
            continue;
        }
        let name = path.file_name().expect("a name").to_string_lossy().into_owned();
        let photo = dir.path().join("photo.jpg");
        std::fs::copy(&path, &photo).expect("photo");
        let started = Instant::now();
        let found = subjects.find(photo).await.expect("an answer").is_some();
        println!("{name}: {} in {:.1?}", if found { "a subject" } else { "nothing" }, started.elapsed());
        right += usize::from(found != name.starts_with("nothing"));
        all += 1;
    }
    let peak = peak_memory(subjects.worker_pid().expect("elea-ml runs"));
    println!("{right} of {all} photos are right, elea-ml peak {peak} MB");
    assert!(all > 0 && right * 100 >= all * 85, "the model finds too little or too much");
    assert!(peak < FREE, "it takes more than it makes sure of");
}
