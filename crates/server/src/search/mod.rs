//! Smart search: finding photos by what they show, through SigLIP 2 embeddings of their thumbnails and of the search
//! text, which `elea-ml` computes.

mod index;
#[cfg(test)]
mod real;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use elea_ml_protocol::Call;
use url::Url;

use crate::derived::Derived;
use crate::ml::{Failure, FilesFailure, ModelFiles, Package, Spec, Worker};

pub use index::{Index, Scope};

/// SigLIP 2 ViT-B/16 at 224 pixels, quantised to int8 by `scripts/siglip2-model.py`.
pub const SIGLIP2: ModelSet = ModelSet {
    id: "siglip2-b16-224-int8-v1",
    package: Package {
        files: &[
            Spec {
                name: "siglip2-b16-224-visual-int8.onnx",
                size: 188_941_669,
                sha256: "a920a0269e5be919540a3e5c606ff0859bb24301c0222c2b9983f607c3ecb32f",
            },
            Spec {
                name: "siglip2-b16-224-textual-int8.onnx",
                size: 369_177_956,
                sha256: "e1b8f5a9784776d5dba89a2d32a382d71947869773afb40a7fd98bf43cf1bc46",
            },
            Spec {
                name: "siglip2-tokenizer.json",
                size: 34_362_885,
                sha256: "220c63d496e0c14e63eb656c91e0215e926202e4c74b1f089e09f1920d779b04",
            },
        ],
        archive: None,
    },
    dimensions: 768,
    // On 80 test photos the subject scored 0.07 to 0.15 and unrelated photos up to 0.06 (`mise run test:ml`).
    threshold: 0.05,
};

/// Where the files of [`SIGLIP2`] are published, ending in a slash.
pub const SIGLIP2_SOURCE: &str = "https://github.com/wirecurl/elea/releases/download/models-siglip2-b16-v1/";

/// How long embedding a photo may take, loading the image tower included.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(120);
/// How long embedding a search text may take, loading the text tower included.
const TEXT_TIMEOUT: Duration = Duration::from_secs(60);
/// How many search texts keep their embedding, so paging and refining a search do not compute it again.
const CACHED_TEXTS: usize = 64;

/// Puts the files of the search model in place from `source`, a directory that holds them under their published names,
/// for a server without internet. Blocks.
pub fn import(derived: &Derived, source: &Path) -> Result<(), FilesFailure> {
    let source_url = Url::parse(SIGLIP2_SOURCE).map_err(|error| FilesFailure::Io(std::io::Error::other(error)))?;
    ModelFiles::new(&SIGLIP2.package, derived.models_dir(), source_url).import(source)
}

/// A model that embeds photos and texts.
#[derive(Debug)]
pub struct ModelSet {
    /// Stored with every embedding; an embedding of another model is made again.
    pub id: &'static str,
    /// The image tower that indexes, the text tower that searches and its tokenizer, in this order.
    pub package: Package,
    pub dimensions: usize,
    /// Matches below this cosine similarity are left out.
    pub threshold: f32,
}

/// The model, the process that runs it, and the index of the embeddings it made.
#[derive(Debug)]
pub struct Search {
    set: &'static ModelSet,
    models: ModelFiles,
    worker: Worker,
    index: Arc<Index>,
    texts: Mutex<VecDeque<(String, Arc<[f32]>)>>,
}

impl Search {
    /// The model `set` with its files in `dir`, downloaded from `source`, run by `worker`.
    #[must_use]
    pub fn new(set: &'static ModelSet, source: Url, dir: PathBuf, worker: Worker) -> Self {
        Self {
            set,
            models: ModelFiles::new(&set.package, dir, source),
            worker,
            index: Arc::new(Index::new(set.id, set.dimensions)),
            texts: Mutex::new(VecDeque::new()),
        }
    }

    pub fn set(&self) -> &'static ModelSet {
        self.set
    }

    pub fn models(&self) -> &ModelFiles {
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
        let call = Call::EmbedImage { model: self.models.file(0), image };
        self.checked(self.worker.embed(call, IMAGE_TIMEOUT).await)
    }

    /// The embedding of a search text.
    pub async fn embed_text(&self, text: &str) -> Result<Arc<[f32]>, Failure> {
        let cached = self.cache().iter().find(|(known, _)| known == text).map(|(_, vector)| Arc::clone(vector));
        if let Some(vector) = cached {
            return Ok(vector);
        }
        let (model, tokenizer) = (self.models.file(1), self.models.file(2));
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
        if length == self.set.dimensions {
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
    package: Package {
        files: &[
            Spec {
                name: "visual.onnx",
                size: 432,
                sha256: "7b315d50024aba967e6b07e3d427166fe99371bfac8416e171b2a7c226ce3da1",
            },
            Spec {
                name: "textual.onnx",
                size: 2168,
                sha256: "82fd0ff1aeb51d4521df8ea172a34d54dab03c9c3f93750edb9eb61e75dac65b",
            },
            Spec {
                name: "tokenizer.json",
                size: 4680,
                sha256: "d2164da6be3bd0bead9809dbe4b8a11851a41635ad361481cb1a2ec176619df2",
            },
        ],
        archive: None,
    },
    dimensions: 8,
    threshold: 0.5,
};

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{SIGLIP2_SOURCE, Search, TINY};
    use crate::ml::{Failure, Worker};
    use crate::testing::{elea_ml, fixtures, test_model};

    /// A search with the tiny model in place, run by `program`.
    fn search(dir: &Path, program: PathBuf) -> Search {
        let models = dir.join("models");
        std::fs::create_dir_all(&models).expect("directory");
        for name in ["visual.onnx", "textual.onnx", "tokenizer.json"] {
            std::fs::copy(test_model(name), models.join(name)).expect("copy");
        }
        let search = Search::new(
            &TINY,
            "http://127.0.0.1:9/m/".parse().expect("URL"),
            models,
            Worker::new(program, NonZeroUsize::MIN),
        );
        search.models().check().expect("check");
        search
    }

    #[test]
    fn the_release_address_is_a_directory() {
        let source: url::Url = SIGLIP2_SOURCE.parse().expect("a URL");
        assert_eq!(source.scheme(), "https");
        assert!(source.path().ends_with('/'), "file names are joined to it");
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
