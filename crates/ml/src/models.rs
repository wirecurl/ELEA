//! The models in memory: each loaded on first use after its files were checked, and dropped again when unused for a
//! while, so the memory of the text tower is only taken while people search and that of the models for photos while
//! photos are indexed.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use elea_ml_protocol::{Call, Failure, ModelFile, Outcome};
use ort::environment::Environment;
use ort::ep::CPU;
use ort::session::Session;
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use sha2::{Digest, Sha256};

use crate::clip::{ImageTower, TextTower};
use crate::codes;
use crate::faces::FaceModels;
use crate::memory::Memory;
use crate::persons;
use crate::photo;
use crate::sky;
use crate::subject::SubjectModel;
use crate::text::TextModels;

/// How long a model stays loaded after its last call. Searches come in bursts; indexing keeps its model busy.
const TEXT_IDLE: Duration = Duration::from_secs(5 * 60);
const PHOTO_IDLE: Duration = Duration::from_secs(60);
const SWEEP: Duration = Duration::from_secs(5);
/// How long a call for indexing lets those pass that somebody waits for. The server gives it two minutes in all.
const GIVE_WAY: Duration = Duration::from_secs(30);
/// What the subject model takes for a moment, with some to spare: to load and run, and to run once it is loaded.
const TO_LOAD: u64 = 1_500_000_000;
const TO_RUN: u64 = 1_100_000_000;
/// The same for each of the models that find the sky and persons.
const SKY: u64 = 600_000_000;
/// Where ONNX Runtime is unless `ORT_DYLIB_PATH` names it: on the library path.
const RUNTIME: &str = "libonnxruntime.so";

/// A failed call, as the server learns of it.
#[derive(Debug, PartialEq)]
pub struct Failed {
    pub failure: Failure,
    pub message: String,
}

impl Failed {
    pub fn new(failure: Failure, message: impl std::fmt::Display) -> Self {
        Self { failure, message: message.to_string() }
    }
}

pub fn runtime(error: impl std::fmt::Display) -> Failed {
    Failed::new(Failure::Runtime, error)
}

/// What indexing runs on photos.
pub trait PhotoModel: Send {
    fn answer(&mut self, image: &Path) -> Result<Outcome, Failed>;
}

pub struct Models {
    threads: NonZeroUsize,
    memory: Memory,
    runtime: OnceLock<Result<Environment, String>>,
    /// One slot for all of them, so the search and the face models never take memory at once.
    photo: Slot<Box<dyn PhotoModel>>,
    /// The calls on photos somebody waits for, which go first, and the word that one is done.
    awaited: AtomicUsize,
    passed: Condvar,
    text: Slot<TextTower>,
}

type Slot<T> = Mutex<Option<Loaded<T>>>;

struct Loaded<T> {
    files: Vec<ModelFile>,
    model: T,
    used: Instant,
}

impl Models {
    /// Each model runs on up to `threads` threads.
    pub fn new(threads: NonZeroUsize, memory: Memory) -> Self {
        Self {
            threads,
            memory,
            runtime: OnceLock::new(),
            photo: Mutex::new(None),
            awaited: AtomicUsize::new(0),
            passed: Condvar::new(),
            text: Mutex::new(None),
        }
    }

    pub fn answer(&self, call: Call) -> Outcome {
        let result = match call {
            Call::EmbedImage { model, image } => self.with_photo_model(vec![model], &image, |files| {
                Ok(Box::new(ImageTower::new(self.session(&files[0].path)?)))
            }),
            Call::FindFaces { detector, recogniser, image } => {
                self.with_photo_model(vec![detector, recogniser], &image, |files| {
                    Ok(Box::new(FaceModels::new(
                        self.lean_session(&files[0].path)?,
                        self.lean_session(&files[1].path)?,
                    )))
                })
            }
            Call::ReadText { detector, recogniser, characters, image } => {
                self.with_photo_model(vec![detector, recogniser, characters], &image, |files| {
                    Ok(Box::new(TextModels::new(
                        self.lean_session(&files[0].path)?,
                        self.lean_session(&files[1].path)?,
                        &files[2].path,
                    )?))
                })
            }
            Call::ReadCodes { image } => codes::read(&image),
            Call::FindSubject { model, image } => self.find_subject(model, &image),
            Call::FindSky { finder, drawer, image } => self.first(|| self.find_sky(&finder, &drawer, &image)),
            Call::FindPersons { finder, image } => self.first(|| {
                let photo = photo::decode(&image)?;
                persons::find(&mut self.passing_session(&finder)?, &photo)
            }),
            Call::EmbedText { model, tokenizer, text } => Self::with_model(
                &mut lock(&self.text),
                vec![model, tokenizer],
                |files| TextTower::new(self.session(&files[0].path)?, &files[1].path),
                |tower| Ok(Outcome::Embedding { values: tower.embed(&text)? }),
            ),
        };
        result.unwrap_or_else(|Failed { failure, message }| Outcome::Failed { failure, message })
    }

    fn with_photo_model(
        &self,
        files: Vec<ModelFile>,
        image: &Path,
        load: impl FnOnce(&[ModelFile]) -> Result<Box<dyn PhotoModel>, Failed>,
    ) -> Result<Outcome, Failed> {
        Self::with_model(&mut self.photo_slot(GIVE_WAY), files, load, |model| model.answer(image))
    }

    /// The slot for photos, once nobody waits for a photo or after `patience`.
    fn photo_slot(&self, patience: Duration) -> MutexGuard<'_, Option<Loaded<Box<dyn PhotoModel>>>> {
        let waiting = |_: &mut _| self.awaited.load(Ordering::SeqCst) > 0;
        let (slot, _) = self
            .passed
            .wait_timeout_while(lock(&self.photo), patience, waiting)
            .unwrap_or_else(PoisonError::into_inner);
        slot
    }

    fn find_subject(&self, model: ModelFile, image: &Path) -> Result<Outcome, Failed> {
        let first = First::new(self);
        let mut slot = lock(&self.photo);
        // The model for photos that was there is gone when this one loads, and with it what it took.
        let found = Self::with_model(
            &mut slot,
            vec![model],
            |files| {
                self.need(TO_LOAD)?;
                let model = SubjectModel::new(self.frugal_session(&files[0].path)?);
                Ok(Box::new(model) as Box<dyn PhotoModel>)
            },
            |model| {
                self.need(TO_RUN)?;
                model.answer(image)
            },
        );
        // Before the slot is free, so that whoever waits for this one hears of it.
        drop(first);
        found
    }

    fn find_sky(&self, finder: &ModelFile, drawer: &ModelFile, image: &Path) -> Result<Outcome, Failed> {
        let photo = photo::decode(image)?;
        // Each of the two is gone before the other loads.
        let Some(guess) = sky::guess(&mut self.passing_session(finder)?, &photo)? else {
            return Ok(Outcome::Subject { map: None });
        };
        sky::refined(&mut self.passing_session(drawer)?, &photo, &guess)
    }

    /// Runs `find`, which somebody waits for, before the calls for indexing and without a model for photos beside it.
    fn first(&self, find: impl FnOnce() -> Result<Outcome, Failed>) -> Result<Outcome, Failed> {
        let first = First::new(self);
        let mut slot = lock(&self.photo);
        *slot = None;
        let found = find();
        drop(first);
        found
    }

    /// A session for one call, of a model that loads faster than it runs.
    fn passing_session(&self, model: &ModelFile) -> Result<Session, Failed> {
        verify(model)?;
        self.need(SKY)?;
        self.frugal_session(&model.path)
    }

    /// Makes sure that `bytes` are free, letting go of the model for search texts when that helps.
    fn need(&self, bytes: u64) -> Result<(), Failed> {
        let enough = || self.memory.free().is_none_or(|free| free >= bytes);
        if enough() {
            return Ok(());
        }
        unload_if_idle(&self.text, Duration::ZERO);
        if enough() {
            return Ok(());
        }
        let free = self.memory.free().unwrap_or_default();
        Err(Failed::new(
            Failure::NotEnoughMemory,
            format!("{} MB of memory are free, and {} MB needed", free / 1_000_000, bytes / 1_000_000),
        ))
    }

    /// Runs `run` on the model of `slot`, loading it from `files` first unless it is loaded from them already.
    fn with_model<T, R>(
        slot: &mut Option<Loaded<T>>,
        files: Vec<ModelFile>,
        load: impl FnOnce(&[ModelFile]) -> Result<T, Failed>,
        run: impl FnOnce(&mut T) -> Result<R, Failed>,
    ) -> Result<R, Failed> {
        // The old model goes here, before the new one loads, so the two never take memory at once.
        let kept = slot.take().filter(|loaded| loaded.files == files);
        let loaded = if let Some(loaded) = kept {
            loaded
        } else {
            for file in &files {
                verify(file)?;
            }
            Loaded { model: load(&files)?, files, used: Instant::now() }
        };
        let loaded = slot.insert(loaded);
        loaded.used = Instant::now();
        run(&mut loaded.model)
    }

    fn session(&self, path: &Path) -> Result<Session, Failed> {
        load(self.session_builder()?, path)
    }

    /// A session that gives its memory back after each run. Photos of all shapes make the arena of ONNX Runtime keep
    /// far more than one of them takes.
    fn lean_session(&self, path: &Path) -> Result<Session, Failed> {
        let cpu = CPU::default().with_arena_allocator(false).build();
        load(self.session_builder()?.with_execution_providers([cpu]).map_err(runtime)?, path)
    }

    /// A lean session that also takes the least while it runs: laying the numbers out for the processor makes this model
    /// need far more memory and no less time.
    fn frugal_session(&self, path: &Path) -> Result<Session, Failed> {
        let cpu = CPU::default().with_arena_allocator(false).build();
        let builder =
            self.session_builder()?.with_optimization_level(GraphOptimizationLevel::Level2).map_err(runtime)?;
        let builder = builder.with_memory_pattern(false).map_err(runtime)?;
        load(builder.with_execution_providers([cpu]).map_err(runtime)?, path)
    }

    fn session_builder(&self) -> Result<SessionBuilder, Failed> {
        let environment = self.runtime.get_or_init(load_runtime).as_ref().map_err(runtime)?;
        Session::builder(environment)
            .and_then(|builder| Ok(builder.with_intra_threads(self.threads.get())?))
            .and_then(|builder| Ok(builder.with_inter_threads(1)?))
            .and_then(|builder| Ok(builder.with_intra_op_spinning(false)?))
            .and_then(|builder| Ok(builder.with_optimization_level(GraphOptimizationLevel::All)?))
            .map_err(runtime)
    }

    /// Drops the models that were not used for a while; never returns.
    pub fn unload_idle(&self) {
        loop {
            thread::sleep(SWEEP);
            unload_if_idle(&self.photo, PHOTO_IDLE);
            unload_if_idle(&self.text, TEXT_IDLE);
        }
    }
}

/// Holds the calls for indexing back while it lives.
struct First<'a>(&'a Models);

impl<'a> First<'a> {
    fn new(models: &'a Models) -> Self {
        models.awaited.fetch_add(1, Ordering::SeqCst);
        Self(models)
    }
}

impl Drop for First<'_> {
    fn drop(&mut self) {
        self.0.awaited.fetch_sub(1, Ordering::SeqCst);
        self.0.passed.notify_all();
    }
}

/// A model left by a panicking call was replaced whole or is as it was.
fn lock<T>(slot: &Slot<T>) -> MutexGuard<'_, Option<Loaded<T>>> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

fn load(mut builder: SessionBuilder, path: &Path) -> Result<Session, Failed> {
    builder
        .commit_from_file(path)
        .map_err(|error| Failed::new(Failure::ModelDamaged, format!("{}: {error}", path.display())))
}

/// A model that is running is in use, so a locked slot is left alone.
fn unload_if_idle<T>(slot: &Slot<T>, idle: Duration) {
    let mut slot = match slot.try_lock() {
        Ok(slot) => slot,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    if slot.as_ref().is_some_and(|loaded| loaded.used.elapsed() >= idle) {
        *slot = None;
    }
}

/// The embedding scaled to unit length, and the length it had; a model that answers with nothing or zeros is broken.
pub fn normalised(values: &[f32]) -> Result<(Vec<f32>, f32), Failed> {
    let length = values.iter().map(|value| value * value).sum::<f32>().sqrt();
    if values.is_empty() || !length.is_normal() {
        return Err(runtime("the model answered without an embedding"));
    }
    Ok((values.iter().map(|value| value / length).collect(), length))
}

fn load_runtime() -> Result<Environment, String> {
    // Microsoft's builds report to Microsoft unless this is set before they are loaded.
    if std::env::var_os("ORT_DISABLE_TELEMETRY").is_none_or(|value| value != "1") {
        return Err("ORT_DISABLE_TELEMETRY is not 1, so ONNX Runtime would report to Microsoft".to_owned());
    }
    let path = std::env::var_os("ORT_DYLIB_PATH").filter(|path| !path.is_empty()).unwrap_or_else(|| RUNTIME.into());
    ort::init_from(&path)
        .map_err(|error| format!("cannot load ONNX Runtime from {}: {error}", Path::new(&path).display()))?
        .with_name("elea-ml")
        .build()
        .map_err(|error| format!("cannot start ONNX Runtime: {error}"))
}

/// Checks that the file has the SHA-256 the server expects, so a damaged or swapped file is never loaded.
fn verify(file: &ModelFile) -> Result<(), Failed> {
    let damaged = |message: String| Failed::new(Failure::ModelDamaged, format!("{}: {message}", file.path.display()));
    let digest = sha256(&file.path).map_err(|error| damaged(error.to_string()))?;
    if digest == file.sha256 { Ok(()) } else { Err(damaged(format!("SHA-256 is {digest}, not {}", file.sha256))) }
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().iter().fold(String::with_capacity(64), |mut hex, byte| {
        // Writing to a string cannot fail.
        let _ = write!(hex, "{byte:02x}");
        hex
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_file_with_another_hash_or_none_at_all_is_damaged() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("model.onnx");
        std::fs::write(&path, b"abc").expect("written");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

        assert_eq!(verify(&ModelFile { path: path.clone(), sha256: abc.into() }), Ok(()));
        let wrong = verify(&ModelFile { path: path.clone(), sha256: "00".repeat(32) }).expect_err("wrong hash");
        assert_eq!(wrong.failure, Failure::ModelDamaged);
        assert!(wrong.message.contains(abc), "{}", wrong.message);
        let missing =
            verify(&ModelFile { path: dir.path().join("gone.onnx"), sha256: abc.into() }).expect_err("missing");
        assert_eq!(missing.failure, Failure::ModelDamaged);
    }

    #[test]
    fn embeddings_are_scaled_to_unit_length() {
        assert_eq!(normalised(&[3.0, 4.0]), Ok((vec![0.6, 0.8], 5.0)));
        for broken in [&[][..], &[0.0, 0.0], &[f32::NAN, 1.0], &[f32::INFINITY]] {
            assert_eq!(normalised(broken).map_err(|failed| failed.failure), Err(Failure::Runtime), "{broken:?}");
        }
    }

    #[test]
    fn a_model_is_gone_before_another_one_loads() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let file = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, name).expect("written");
            ModelFile { sha256: sha256(&path).expect("hashed"), path }
        };
        let (first, second) = (vec![file("first")], vec![file("second")]);
        let mut slot = None;
        let alive = Arc::new(());
        let mut use_model = |files: &Vec<ModelFile>, expected: usize| {
            let load = |_: &[ModelFile]| {
                assert_eq!(Arc::strong_count(&alive) - 1, expected, "models in memory while one loads");
                Ok(Arc::clone(&alive))
            };
            Models::with_model(&mut slot, files.clone(), load, |_| Ok(())).expect("used");
        };

        use_model(&first, 0);
        use_model(&first, usize::MAX);
        use_model(&second, 0);
    }

    #[test]
    fn indexing_lets_a_photo_pass_that_somebody_waits_for() {
        let models = Models::new(NonZeroUsize::MIN, Memory::new(None));
        let long = Duration::from_secs(60);
        drop(models.photo_slot(long));

        let first = First::new(&models);
        assert!(models.photo_slot(Duration::from_millis(1)).is_none(), "but not forever");
        thread::scope(|scope| {
            let slot = lock(&models.photo);
            let indexing = scope.spawn(|| {
                drop(models.photo_slot(long));
                models.awaited.load(Ordering::SeqCst)
            });
            drop(slot);
            thread::sleep(Duration::from_millis(50));
            assert!(!indexing.is_finished(), "it waits");
            let slot = lock(&models.photo);
            drop(first);
            drop(slot);
            assert_eq!(indexing.join().expect("the slot"), 0);
        });
    }

    #[test]
    fn a_model_that_needs_more_than_is_free_is_refused() {
        let dir = tempfile::tempdir().expect("temporary directory");
        for (name, text) in [("memory.max", "1000"), ("memory.current", "400"), ("memory.stat", "")] {
            std::fs::write(dir.path().join(name), text).expect("written");
        }
        let models = Models::new(NonZeroUsize::MIN, Memory::new(Some(dir.path().to_owned())));

        assert_eq!(models.need(600), Ok(()));
        let refused = models.need(601).expect_err("too much");
        assert_eq!(refused.failure, Failure::NotEnoughMemory);
    }

    #[test]
    fn an_idle_model_is_dropped_and_a_busy_one_kept() {
        let slot = Mutex::new(Some(Loaded { files: Vec::new(), model: (), used: Instant::now() }));
        unload_if_idle(&slot, Duration::from_secs(60));
        assert!(slot.lock().expect("lock").is_some(), "used just now");

        let busy = slot.lock().expect("lock");
        unload_if_idle(&slot, Duration::ZERO);
        drop(busy);
        assert!(slot.lock().expect("lock").is_some(), "in use");

        unload_if_idle(&slot, Duration::ZERO);
        assert!(slot.lock().expect("lock").is_none());
    }
}
