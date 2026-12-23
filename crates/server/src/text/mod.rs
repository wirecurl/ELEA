//! Text in photos: `elea-ml` reads the lines with the PP-OCR models, and a search finds photos by the words in them.

mod excerpt;
mod query;
#[cfg(test)]
mod real;
mod words;

use std::path::PathBuf;
use std::time::Duration;

use elea_ml_protocol::Call;
use serde::{Deserialize, Serialize};
use url::Url;

use crate::ml::{Failure, ModelFiles, Package, Spec, Worker};

pub use excerpt::excerpt;
pub use query::Query;
pub use words::{indexed, words_of};

/// PP-OCRv6: the tiny model finds the lines, the small one reads them in the languages written in Latin letters, in
/// Chinese and in Japanese. `PaddlePaddle` publishes code and models under the Apache License 2.0.
pub const PP_OCR: TextSet = TextSet {
    id: "pp-ocrv6-tiny-small-v1",
    package: Package {
        files: &[
            Spec {
                name: "PP-OCRv6_tiny_det.onnx",
                path: Some("PP-OCRv6_tiny_det_onnx/resolve/2ba1506c0380b8f0b03dd142459aac66d4421f6c/inference.onnx"),
                size: 1_780_590,
                sha256: "193bab7a04fca699a6c82e6abb5b81bdb28177f0abd4062552b04908dafb19f8",
            },
            Spec {
                name: "PP-OCRv6_small_rec.onnx",
                path: Some("PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx"),
                size: 21_159_378,
                sha256: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
            },
            Spec {
                name: "PP-OCRv6_small_rec.yml",
                path: Some("PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml"),
                size: 150_579,
                sha256: "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1",
            },
        ],
        publisher: "https://huggingface.co/PaddlePaddle/",
        archive: None,
    },
};

/// How long reading a photo may take, loading the models included. `elea-ml` stops reading a crowded photo sooner.
const TIMEOUT: Duration = Duration::from_secs(180);

/// A pair of models that finds and reads text.
#[derive(Debug)]
pub struct TextSet {
    /// Stored with every text; photos another model read are read again.
    pub id: &'static str,
    /// The detector, the recogniser and the characters it knows, in this order.
    pub package: Package,
}

/// A line of text in a photo, as it is stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    pub text: String,
    pub confidence: f64,
    /// The rectangle around it in fractions of the untouched photo: from where the text begins along its upper edge
    /// and back along its lower one.
    pub corners: [[f64; 2]; 4],
    /// Where each word begins and ends, in fractions of the line.
    pub words: Vec<[f64; 2]>,
    /// Whether it stands beside the line before, in the same row.
    pub goes_on: bool,
}

impl Line {
    /// The rows of a text from elsewhere, such as a caption, which has no place in the photo.
    pub fn rows(text: &str) -> Vec<Self> {
        let line = |text: &str| Self {
            text: text.to_owned(),
            confidence: 1.0,
            corners: [[0.0; 2]; 4],
            words: Vec::new(),
            goes_on: false,
        };
        text.lines().map(line).collect()
    }
}

/// The models and the process that runs them.
#[derive(Debug)]
pub struct TextReader {
    set: &'static TextSet,
    models: ModelFiles,
    worker: Worker,
    /// Pictures at which `elea-ml` fails.
    #[cfg(test)]
    failing: std::sync::Mutex<Vec<PathBuf>>,
}

impl TextReader {
    /// The models `set` with their files in `dir`, downloaded from `mirror` if there is one, run by `worker`.
    #[must_use]
    pub fn new(set: &'static TextSet, mirror: Option<Url>, dir: PathBuf, worker: Worker) -> Self {
        Self {
            set,
            models: ModelFiles::new(&set.package, dir, mirror),
            worker,
            #[cfg(test)]
            failing: std::sync::Mutex::default(),
        }
    }

    pub fn set(&self) -> &'static TextSet {
        self.set
    }

    pub fn models(&self) -> &ModelFiles {
        &self.models
    }

    /// Why `elea-ml` last failed, until it works again.
    pub fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// The lines in the upright JPEG at `image`, as they are read.
    pub async fn read(&self, image: PathBuf) -> Result<Vec<Line>, Failure> {
        #[cfg(test)]
        if self.failing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(&image) {
            return Err(Failure::Unavailable("elea-ml stopped".to_owned()));
        }
        let call = Call::ReadText {
            detector: self.models.file(0),
            recogniser: self.models.file(1),
            characters: self.models.file(2),
            image,
        };
        let lines = self.worker.read_text(call, TIMEOUT).await?;
        lines
            .into_iter()
            .map(|line| {
                if line.text.split_whitespace().count() != line.words.len() {
                    return Err(Failure::Runtime("a line has other words than places for them".to_owned()));
                }
                Ok(Line {
                    text: line.text,
                    confidence: rounded(line.confidence),
                    corners: line.corners.map(|corner| corner.map(rounded)),
                    words: line.words.into_iter().map(|word| word.map(rounded)).collect(),
                    goes_on: line.goes_on,
                })
            })
            .collect()
    }

    /// Has `elea-ml` fail at `image` as if that crashed it.
    #[cfg(test)]
    pub fn fail_for_test(&self, image: &std::path::Path) {
        self.failing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(image.to_owned());
    }
}

/// To four digits, less than a pixel of a preview, which halves what a page of text takes.
fn rounded(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}

/// The tiny models of `crates/ml/testdata`: a line is a white bar with a coloured block for each character.
#[cfg(test)]
pub const TINY: TextSet = TextSet {
    id: "tiny-text-v1",
    package: Package {
        files: &[
            Spec {
                name: "text-detector.onnx",
                path: None,
                size: 330,
                sha256: "65a678b14468ae09c2ebe8bf825b9dfe78e7b51405984cace718a23a3c0d785e",
            },
            Spec {
                name: "text-recogniser.onnx",
                path: None,
                size: 3490,
                sha256: "32238afa4f7be26b6aeec6c64cf58596042172e7f29071af2810e6849c2ffa77",
            },
            Spec {
                name: "text-characters.yml",
                path: None,
                size: 135,
                sha256: "a9cf89103320100bd2974eb33838c1d50e0f287b836ca5e2e2e09683c4dba110",
            },
        ],
        publisher: "https://localhost/",
        archive: None,
    },
};
