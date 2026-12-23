//! The models in memory: each loaded on first use after its files were checked, and dropped again when unused for a
//! while, so the memory of the text tower is only taken while people search and that of the image tower while photos
//! are indexed.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read};
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

use elea_ml_protocol::{Call, Failure, ModelFile, Outcome};
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use sha2::{Digest, Sha256};

use crate::clip::{ImageTower, TextTower};

/// How long a tower stays loaded after its last call. Searches come in bursts; indexing keeps its tower busy.
const TEXT_IDLE: Duration = Duration::from_secs(5 * 60);
const IMAGE_IDLE: Duration = Duration::from_secs(60);
const SWEEP: Duration = Duration::from_secs(5);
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

pub struct Models {
    threads: NonZeroUsize,
    runtime: OnceLock<Result<Environment, String>>,
    image: Mutex<Option<Loaded<ImageTower>>>,
    text: Mutex<Option<Loaded<TextTower>>>,
}

struct Loaded<T> {
    files: Vec<ModelFile>,
    tower: T,
    used: Instant,
}

impl Models {
    /// Each model runs on up to `threads` threads.
    pub fn new(threads: NonZeroUsize) -> Self {
        Self { threads, runtime: OnceLock::new(), image: Mutex::new(None), text: Mutex::new(None) }
    }

    pub fn answer(&self, call: Call) -> Outcome {
        let result = match call {
            Call::EmbedImage { model, image } => Self::with_tower(
                &self.image,
                vec![model],
                |files| Ok(ImageTower::new(self.session(&files[0].path)?)),
                |tower| tower.embed(&image),
            ),
            Call::EmbedText { model, tokenizer, text } => Self::with_tower(
                &self.text,
                vec![model, tokenizer],
                |files| TextTower::new(self.session(&files[0].path)?, &files[1].path),
                |tower| tower.embed(&text),
            ),
        };
        match result {
            Ok(values) => Outcome::Embedding { values },
            Err(Failed { failure, message }) => Outcome::Failed { failure, message },
        }
    }

    /// Runs `run` on the tower of `slot`, loading it from `files` first unless it is loaded from them already.
    fn with_tower<T, R>(
        slot: &Mutex<Option<Loaded<T>>>,
        files: Vec<ModelFile>,
        load: impl FnOnce(&[ModelFile]) -> Result<T, Failed>,
        run: impl FnOnce(&mut T) -> Result<R, Failed>,
    ) -> Result<R, Failed> {
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        let loaded = match slot.take() {
            Some(loaded) if loaded.files == files => loaded,
            // The old model goes before the new one loads, so the two never take memory at once.
            _ => {
                for file in &files {
                    verify(file)?;
                }
                Loaded { tower: load(&files)?, files, used: Instant::now() }
            }
        };
        let loaded = slot.insert(loaded);
        loaded.used = Instant::now();
        run(&mut loaded.tower)
    }

    fn session(&self, path: &Path) -> Result<Session, Failed> {
        let environment = self
            .runtime
            .get_or_init(load_runtime)
            .as_ref()
            .map_err(|message| Failed::new(Failure::Runtime, message))?;
        let session = Session::builder(environment)
            .and_then(|builder| Ok(builder.with_intra_threads(self.threads.get())?))
            .and_then(|builder| Ok(builder.with_inter_threads(1)?))
            .and_then(|builder| Ok(builder.with_intra_op_spinning(false)?))
            .and_then(|builder| Ok(builder.with_optimization_level(GraphOptimizationLevel::All)?))
            .map_err(|error| Failed::new(Failure::Runtime, error))?;
        let mut builder = session;
        builder
            .commit_from_file(path)
            .map_err(|error| Failed::new(Failure::ModelDamaged, format!("{}: {error}", path.display())))
    }

    /// Drops the towers that were not used for a while; never returns.
    pub fn unload_idle(&self) {
        loop {
            thread::sleep(SWEEP);
            unload_if_idle(&self.image, IMAGE_IDLE);
            unload_if_idle(&self.text, TEXT_IDLE);
        }
    }
}

/// A tower that is running is in use, so a locked slot is left alone.
fn unload_if_idle<T>(slot: &Mutex<Option<Loaded<T>>>, idle: Duration) {
    let mut slot = match slot.try_lock() {
        Ok(slot) => slot,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    if slot.as_ref().is_some_and(|loaded| loaded.used.elapsed() >= idle) {
        *slot = None;
    }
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
    fn an_idle_tower_is_dropped_and_a_busy_one_kept() {
        let slot = Mutex::new(Some(Loaded { files: Vec::new(), tower: (), used: Instant::now() }));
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
