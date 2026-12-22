//! Smart search: finding photos by what they show, through SigLIP 2 embeddings of their thumbnails and of the search
//! text, which `elea-ml` computes.

mod index;
pub mod model;
#[cfg(test)]
mod real;
mod worker;

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use elea_ml_protocol::Call;
use url::Url;

use crate::derived::Derived;

pub use index::{Index, Scope};
pub use model::{ModelSet, Models, State};
pub use worker::Failure;
use worker::Worker;

/// How long embedding a photo may take, loading the image tower included.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long embedding a search text may take, loading the text tower included.
const TEXT_TIMEOUT: Duration = Duration::from_secs(60);
/// How many search texts keep their embedding, so paging and refining a search do not compute it again.
const CACHED_TEXTS: usize = 64;

/// Puts the files of the search model in place from `source`, a directory that holds them under their published names,
/// for a server without internet. Blocks.
pub fn import(derived: &Derived, source: &Path) -> Result<(), model::Failure> {
    let source_url =
        Url::parse(model::SIGLIP2_SOURCE).map_err(|error| model::Failure::Io(std::io::Error::other(error)))?;
    Models::new(&model::SIGLIP2, derived.models_dir(), source_url).import(source)
}

/// The model, the process that runs it, and the index of the embeddings it made.
#[derive(Debug)]
pub struct Search {
    models: Models,
    worker: Worker,
    index: Arc<Index>,
    texts: Mutex<VecDeque<(String, Arc<[f32]>)>>,
}

impl Search {
    /// The model `set` with its files in `dir`, downloaded from `source`, run by the `elea-ml` binary at `program`
    /// with up to `threads` threads per model.
    #[must_use]
    pub fn new(set: &'static ModelSet, source: Url, dir: PathBuf, program: PathBuf, threads: NonZeroUsize) -> Self {
        Self {
            models: Models::new(set, dir, source),
            worker: Worker::new(program, threads),
            index: Arc::new(Index::new(set.id, set.dimensions)),
            texts: Mutex::new(VecDeque::new()),
        }
    }

    pub fn models(&self) -> &Models {
        &self.models
    }

    pub fn index(&self) -> &Arc<Index> {
        &self.index
    }

    /// Why `elea-ml` last failed, until it works again.
    pub fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// The embedding of the JPEG at `image`.
    pub async fn embed_image(&self, image: PathBuf) -> Result<Vec<f32>, Failure> {
        let call = Call::EmbedImage { model: self.models.image(), image };
        self.checked(self.worker.embed(call, IMAGE_TIMEOUT).await)
    }

    /// The embedding of a search text.
    pub async fn embed_text(&self, text: &str) -> Result<Arc<[f32]>, Failure> {
        let cached = self.cache().iter().find(|(known, _)| known == text).map(|(_, vector)| Arc::clone(vector));
        if let Some(vector) = cached {
            return Ok(vector);
        }
        let (model, tokenizer) = self.models.text();
        let call = Call::EmbedText { model, tokenizer, text: text.to_owned() };
        let vector: Arc<[f32]> = self.checked(self.worker.embed(call, TEXT_TIMEOUT).await)?.into();
        let mut cache = self.cache();
        if cache.len() == CACHED_TEXTS {
            cache.pop_front();
        }
        cache.push_back((text.to_owned(), Arc::clone(&vector)));
        Ok(vector)
    }

    /// Fails an embedding of another length than the model's, which only a wrong model file can produce.
    fn checked<T: AsRef<[f32]>>(&self, result: Result<T, Failure>) -> Result<T, Failure> {
        let vector = result?;
        let length = vector.as_ref().len();
        if length == self.models.set().dimensions {
            Ok(vector)
        } else {
            Err(Failure::ModelDamaged(format!("an embedding has {length} values")))
        }
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, VecDeque<(String, Arc<[f32]>)>> {
        // Entries are added and removed whole, so a cache left by a panicking thread is consistent.
        self.texts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Kills `elea-ml` as a crash would.
    #[cfg(test)]
    pub fn crash_for_test(&self) {
        self.worker.crash_for_test();
    }

    /// The id of the running `elea-ml`.
    #[cfg(test)]
    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.pid()
    }
}

/// The tiny model of `crates/ml/testdata`: eight dimensions, red, green and blue along the first three.
#[cfg(test)]
pub const TINY: ModelSet = ModelSet {
    id: "tiny-v1",
    image: model::Spec {
        name: "visual.onnx",
        size: 432,
        sha256: "7b315d50024aba967e6b07e3d427166fe99371bfac8416e171b2a7c226ce3da1",
    },
    text: model::Spec {
        name: "textual.onnx",
        size: 2168,
        sha256: "82fd0ff1aeb51d4521df8ea172a34d54dab03c9c3f93750edb9eb61e75dac65b",
    },
    tokenizer: model::Spec {
        name: "tokenizer.json",
        size: 4680,
        sha256: "d2164da6be3bd0bead9809dbe4b8a11851a41635ad361481cb1a2ec176619df2",
    },
    dimensions: 8,
    threshold: 0.5,
};

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{Failure, Search, TINY};
    use crate::testing::{elea_ml, fixtures, test_model};

    /// A search with the tiny model in place, run by `program`.
    fn search(dir: &Path, program: PathBuf) -> Search {
        let models = dir.join("models");
        std::fs::create_dir_all(&models).expect("directory");
        for name in ["visual.onnx", "textual.onnx", "tokenizer.json"] {
            std::fs::copy(test_model(name), models.join(name)).expect("copy");
        }
        let search =
            Search::new(&TINY, "http://127.0.0.1:9/m/".parse().expect("URL"), models, program, NonZeroUsize::MIN);
        search.models().check().expect("check");
        search
    }

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(a, b)| a * b).sum()
    }

    #[tokio::test]
    async fn embeds_photos_and_texts_into_one_space() {
        let dir = tempfile::tempdir().expect("directory");
        let search = search(dir.path(), elea_ml());

        let red = search.embed_image(fixtures::colour(dir.path(), "red.jpg", "red")).await.expect("red");
        let blue = search.embed_image(fixtures::colour(dir.path(), "blue.jpg", "blue")).await.expect("blue");
        let text = search.embed_text("red").await.expect("text");

        assert!(cosine(&red, &text) > 0.95 && cosine(&blue, &text) < 0.1, "{red:?} {blue:?} {text:?}");
        assert_eq!(search.runtime_error(), None);
        let unreadable = search.embed_image(dir.path().join("missing.jpg")).await;
        assert!(matches!(unreadable, Err(Failure::ImageUnreadable(_))), "{unreadable:?}");
        assert_eq!(search.runtime_error(), None, "an unreadable photo is not a failure of elea-ml");
    }

    #[tokio::test]
    async fn starts_again_after_a_crash_with_a_pause() {
        let dir = tempfile::tempdir().expect("directory");
        let search = search(dir.path(), elea_ml());
        search.embed_text("green").await.expect("embedded");

        search.crash_for_test();
        let failed = search.embed_text("blue").await;

        assert!(matches!(&failed, Err(Failure::Unavailable(_))), "{failed:?}");
        let reported = search.runtime_error().expect("reported");
        assert!(reported.contains("elea-ml stopped") && reported.contains("signal: 9"), "{reported}");
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(search.embed_text("blue").await.expect("started again").len(), 8);
        assert_eq!(search.runtime_error(), None);
    }

    #[tokio::test]
    async fn a_search_text_is_embedded_once() {
        let dir = tempfile::tempdir().expect("directory");
        let search = search(dir.path(), elea_ml());
        let first = search.embed_text("red").await.expect("embedded");

        search.crash_for_test();
        tokio::time::sleep(Duration::from_millis(50)).await;

        assert_eq!(search.embed_text("red").await.expect("cached"), first);
    }

    #[tokio::test]
    async fn reports_a_missing_binary_and_a_damaged_model() {
        let dir = tempfile::tempdir().expect("directory");
        let missing = search(dir.path(), dir.path().join("no-elea-ml"));
        let failure = missing.embed_text("red").await.expect_err("no binary");
        assert!(matches!(&failure, Failure::Unavailable(message) if message.contains("cannot start")), "{failure:?}");
        assert!(missing.runtime_error().is_some_and(|error| error.contains("cannot start")));

        let search = search(dir.path(), elea_ml());
        let textual = dir.path().join("models/textual.onnx");
        let mut bytes = std::fs::read(&textual).expect("read");
        bytes[10] ^= 1;
        std::fs::write(&textual, bytes).expect("damage");
        let failure = search.embed_text("red").await.expect_err("damaged");
        assert!(matches!(failure, Failure::ModelDamaged(_)), "{failure:?}");
    }
}
