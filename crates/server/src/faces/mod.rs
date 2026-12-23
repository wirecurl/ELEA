//! Faces: finding them in photos with the `InsightFace` models, which `elea-ml` runs, and grouping them into people.
//!
//! The models are licensed for non-commercial research only. They are downloaded from its publisher, and only after an
//! admin accepted that licence.

mod cut;
pub mod group;
#[cfg(test)]
mod real;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use elea_ml_protocol::Call;
use url::Url;

use crate::ml::{Failure, ModelFiles, Package, Spec, Worker};
use crate::vectors::quantise;

pub use cut::CutError;

/// `buffalo_l`: SCRFD-10G finds the faces, `ArcFace` with a ResNet-50 trained on `WebFace600K` tells them apart.
pub const BUFFALO_L: FaceSet = FaceSet {
    id: "buffalo_l-v1",
    package: Package {
        files: &[
            Spec {
                name: "det_10g.onnx",
                size: 16_923_827,
                sha256: "5838f7fe053675b1c7a08b633df49e7af5495cee0493c7dcf6697200b85b5b91",
            },
            Spec {
                name: "w600k_r50.onnx",
                size: 174_383_860,
                sha256: "4c06341c33c2ca1f86781dab0e829f88ad5b64be9fba56e56bc9ebdefc619e43",
            },
        ],
        archive: Some(Spec {
            name: "buffalo_l.zip",
            size: 288_621_354,
            sha256: "80ffe37d8a5940d59a7384c201a2a38d4741f2f3c51eef46ebb28218a7b0ca2f",
        }),
    },
    dimensions: 512,
};

/// Where `InsightFace` publishes [`BUFFALO_L`], ending in a slash.
pub const BUFFALO_L_SOURCE: &str = "https://github.com/deepinsight/insightface/releases/download/v0.7/";

/// How long looking for the faces of a photo may take, loading the models included.
const TIMEOUT: Duration = Duration::from_secs(180);
/// How many faces are cut out of their photos at the same time.
const CUT_AT_ONCE: usize = 2;
/// Two boxes that overlap at least this much, as the shared part of all they cover, are the same face.
const SAME_PLACE: f64 = 0.5;
/// The same for a frame a user drew: people frame the whole head, the models from the forehead to the chin.
const FRAMED: f64 = 0.25;

/// A pair of models that finds faces and tells them apart.
#[derive(Debug)]
pub struct FaceSet {
    /// Stored with every face; photos another model looked at are looked at again.
    pub id: &'static str,
    /// The detector and the recogniser, in this order.
    pub package: Package,
    pub dimensions: usize,
}

/// How an edited photo is shown: mirrored if so, then turned clockwise by quarters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Turn {
    pub mirrored: bool,
    pub quarters: u8,
}

/// The place of a face in its photo, in fractions of the photo's width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    /// The shared part of the two over all they cover.
    fn overlap(self, other: Self) -> f64 {
        let width = (self.left + self.width).min(other.left + other.width) - self.left.max(other.left);
        let height = (self.top + self.height).min(other.top + other.height) - self.top.max(other.top);
        let shared = width.max(0.0) * height.max(0.0);
        let covered = self.width * self.height + other.width * other.height - shared;
        if covered > 0.0 { shared / covered } else { 0.0 }
    }
}

/// Which of `areas` is the same face as `area`: the one that overlaps it most, when it does enough.
pub fn same_place(area: Area, areas: impl Iterator<Item = Area>) -> Option<usize> {
    closest(area, areas, SAME_PLACE)
}

/// Which of `areas`, found by the models, is the face a user drew the frame `area` around.
pub fn framed(area: Area, areas: impl Iterator<Item = Area>) -> Option<usize> {
    closest(area, areas, FRAMED)
}

fn closest(area: Area, areas: impl Iterator<Item = Area>, least: f64) -> Option<usize> {
    areas
        .map(|other| area.overlap(other))
        .enumerate()
        .filter(|(_, overlap)| *overlap >= least)
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(index, _)| index)
}

/// A face the models found.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    pub place: Area,
    /// The shorter side of the box in pixels of the preview.
    pub pixels: f64,
    pub score: f64,
    pub clarity: f64,
    /// The direction of the embedding; two are compared by their angle.
    pub vector: Vec<i8>,
}

/// The models and the process that runs them.
#[derive(Debug)]
pub struct Faces {
    set: &'static FaceSet,
    models: ModelFiles,
    worker: Worker,
    /// Held while faces are grouped: two runs at once would found the same person twice.
    grouping: tokio::sync::Mutex<()>,
    /// Cutting out faces decodes a whole preview each, so only a few run at once.
    cutting: tokio::sync::Semaphore,
}

impl Faces {
    /// The models `set` with their files in `dir`, downloaded from `source`, run by `worker`.
    #[must_use]
    pub fn new(set: &'static FaceSet, source: Url, dir: PathBuf, worker: Worker) -> Self {
        Self {
            set,
            models: ModelFiles::new(&set.package, dir, source),
            worker,
            grouping: tokio::sync::Mutex::new(()),
            cutting: tokio::sync::Semaphore::new(CUT_AT_ONCE),
        }
    }

    pub fn set(&self) -> &'static FaceSet {
        self.set
    }

    pub fn models(&self) -> &ModelFiles {
        &self.models
    }

    pub async fn grouping(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.grouping.lock().await
    }

    /// Writes the face at `area` of the JPEG at `preview`, turned by `turn`, to `target`, as a square JPEG with some room
    /// around it.
    pub async fn cut_out(&self, preview: PathBuf, area: Area, turn: Turn, target: PathBuf) -> Result<(), CutError> {
        let _permit = self.cutting.acquire().await.map_err(io::Error::other)?;
        tokio::task::spawn_blocking(move || cut::cut_out(&preview, area, turn, &target))
            .await
            .map_err(io::Error::other)?
    }

    /// Why `elea-ml` last failed, until it works again.
    pub fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// The faces in the upright JPEG at `image`.
    pub async fn find(&self, image: PathBuf) -> Result<Vec<Detected>, Failure> {
        let call = Call::FindFaces { detector: self.models.file(0), recogniser: self.models.file(1), image };
        let faces = self.worker.find_faces(call, TIMEOUT).await?;
        faces
            .into_iter()
            .map(|face| {
                let length = face.embedding.len();
                if length != self.set.dimensions {
                    return Err(Failure::ModelDamaged(format!("an embedding has {length} values")));
                }
                Ok(Detected {
                    place: Area {
                        left: face.left.into(),
                        top: face.top.into(),
                        width: face.width.into(),
                        height: face.height.into(),
                    },
                    pixels: face.pixels.into(),
                    score: face.score.into(),
                    clarity: face.clarity.into(),
                    vector: quantise(&face.embedding).0,
                })
            })
            .collect()
    }
}

/// The tiny models of `crates/ml/testdata`: a face is a bright square, told apart by its colour in eight dimensions.
#[cfg(test)]
pub const TINY: FaceSet = FaceSet {
    id: "tiny-faces-v1",
    package: Package {
        files: &[
            Spec {
                name: "detector.onnx",
                size: 1747,
                sha256: "79c80676713d0840de608dfd264afcd6ab20df07d4b5d8b36ef45232a980bf57",
            },
            Spec {
                name: "recogniser.onnx",
                size: 332,
                sha256: "4fa31f8bdb447874269d4f7bee6f2113d641dc47cecd06a763350a28f6a2f318",
            },
        ],
        archive: None,
    },
    dimensions: 8,
};

#[cfg(test)]
mod tests {
    use super::{Area, BUFFALO_L_SOURCE, same_place};

    fn area(left: f64, top: f64, side: f64) -> Area {
        Area { left, top, width: side, height: side }
    }

    #[test]
    fn the_release_address_is_a_directory() {
        let source: url::Url = BUFFALO_L_SOURCE.parse().expect("a URL");
        assert_eq!(source.scheme(), "https");
        assert!(source.path().ends_with('/'), "file names are joined to it");
    }

    #[test]
    fn the_same_place_is_the_one_that_overlaps_most() {
        let face = area(0.1, 0.1, 0.2);
        let others = [area(0.5, 0.5, 0.2), area(0.14, 0.1, 0.2), area(0.11, 0.1, 0.2), area(0.1, 0.1, 0.5)];
        assert_eq!(same_place(face, others.into_iter()), Some(2));
        assert_eq!(same_place(face, others[..1].iter().copied()), None);
        assert_eq!(same_place(face, std::iter::empty()), None);
        assert_eq!(same_place(area(0.1, 0.1, 0.0), [area(0.1, 0.1, 0.0)].into_iter()), None, "nothing overlaps");
    }
}
