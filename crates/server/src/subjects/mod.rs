//! The subjects of photos: a model finds where they are, for edits that change only them or only what is around them.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64ct::{Base64, Encoding};
use elea_ml_protocol::{Call, MAP_SIDE};
use elea_protocol::SubjectKind;
use tokio::sync::watch;
use url::Url;
use uuid::Uuid;

use crate::db;
use crate::db::subjects::Finding;
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::{self, Job, Priority};
use crate::ml::{Failure, ModelFiles, Package, Publication, Spec, Worker};
use crate::state::AppState;
use crate::storage::Sha256;

/// `BiRefNet` lite, built by `scripts/subject-model.py` to need a quarter of the memory.
pub const BIREFNET_LITE: SubjectSet = SubjectSet {
    id: "birefnet-lite-v1",
    package: Package {
        files: &[Spec {
            name: "birefnet-lite-rows.onnx",
            path: None,
            size: 181_166_432,
            sha256: "42c53d6aeefd42a3c729665622b084ebc5aa783605362d93d7ea7881c5e207ce",
        }],
        publisher: "https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/",
        publication: Publication::Source {
            file: Spec {
                name: "BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx",
                path: None,
                size: 224_005_088,
                sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
            },
            recipe: include_bytes!("birefnet-lite.recipe"),
        },
    },
};

/// A model that finds subjects.
#[derive(Debug)]
pub struct SubjectSet {
    /// Kept with what was found; another model looks again.
    pub id: &'static str,
    pub package: Package,
}

/// How long finding a subject may take, the photo that `elea-ml` is at and loading the model included.
const TIMEOUT: Duration = Duration::from_secs(180);
/// How many photos a user may have the server look at at once, and all together. They take turns.
const MOST_OF_USER: usize = 3;
const MOST: usize = 12;

/// What came of looking for the subject of a photo: the hash of its map, or `None` without a clear subject.
pub type Answer = Result<Finding, Trouble>;

/// Why a photo could not be looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    NotEnoughMemory,
    /// The file of the model is damaged and downloaded again.
    ModelDamaged,
    /// The photo has no preview now.
    PreviewMissing,
    /// The photo is gone.
    Gone,
    Failed,
}

/// Too many photos wait.
#[derive(Debug, PartialEq, Eq)]
pub struct TooMany;

/// The model, the process that runs it, and the photos it is asked about.
#[derive(Debug)]
pub struct Subjects {
    set: &'static SubjectSet,
    models: ModelFiles,
    worker: Worker,
    /// Held while a photo is looked at.
    turn: tokio::sync::Mutex<()>,
    asked: Arc<Mutex<HashMap<Uuid, Asked>>>,
}

#[derive(Debug)]
struct Asked {
    user: Uuid,
    answer: watch::Receiver<Option<Answer>>,
}

/// A photo that is looked at or waits for that. When this goes, all who asked get the answer.
#[derive(Debug)]
pub struct Place {
    asset: Uuid,
    asked: Arc<Mutex<HashMap<Uuid, Asked>>>,
    sender: watch::Sender<Option<Answer>>,
    answer: Answer,
}

impl Drop for Place {
    fn drop(&mut self) {
        // First, so that nobody hangs on to what is over.
        lock(&self.asked).remove(&self.asset);
        self.sender.send_replace(Some(self.answer.clone()));
    }
}

impl Subjects {
    /// The model `set` with its file in `dir`, downloaded from `mirror` if there is one, run by `worker`.
    #[must_use]
    pub fn new(set: &'static SubjectSet, mirror: Option<Url>, dir: PathBuf, worker: Worker) -> Self {
        let models = ModelFiles::new(&set.package, dir, mirror);
        Self { set, models, worker, turn: tokio::sync::Mutex::default(), asked: Arc::default() }
    }

    pub fn set(&self) -> &'static SubjectSet {
        self.set
    }

    pub fn models(&self) -> &ModelFiles {
        &self.models
    }

    /// Why `elea-ml` last failed, until it works again.
    pub fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// Where the answer for `asset` will be, and the place of a photo that nobody asked about yet, for [`look`].
    pub fn ask(&self, asset: Uuid, user: Uuid) -> Result<(watch::Receiver<Option<Answer>>, Option<Place>), TooMany> {
        let mut asked = lock(&self.asked);
        if let Some(known) = asked.get(&asset) {
            return Ok((known.answer.clone(), None));
        }
        if asked.len() >= MOST || asked.values().filter(|asked| asked.user == user).count() >= MOST_OF_USER {
            return Err(TooMany);
        }
        let (sender, answer) = watch::channel(None);
        asked.insert(asset, Asked { user, answer: answer.clone() });
        Ok((answer, Some(Place { asset, asked: Arc::clone(&self.asked), sender, answer: Err(Trouble::Failed) })))
    }

    /// The map of the subject in the upright JPEG at `image`, or `None` when there is no clear one.
    async fn find(&self, image: PathBuf) -> Result<Option<Vec<u8>>, Failure> {
        let call = Call::FindSubject { model: self.models.file(0), image };
        let Some(map) = self.worker.find_subject(call, TIMEOUT).await? else { return Ok(None) };
        let png = Base64::decode_vec(&map).ok().filter(|png| is_map(png));
        Ok(Some(png.ok_or_else(|| Failure::Runtime("it answered with something else than a map".to_owned()))?))
    }

    /// How many photos wait or are looked at.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        lock(&self.asked).len()
    }

    /// The id of the running `elea-ml`.
    #[cfg(test)]
    pub fn worker_pid(&self) -> Option<u32> {
        self.worker.pid()
    }
}

/// Looks for the subject of the photo at `place` once it is its turn, and keeps what is found.
pub async fn look(state: AppState, mut place: Place) {
    let _turn = state.subjects().turn.lock().await;
    place.answer = match find(&state, place.asset).await {
        Ok(answer) => answer,
        Err(error) => {
            tracing::error!(asset = %place.asset, %error, "cannot look for the subject of a photo");
            Err(Trouble::Failed)
        }
    };
}

async fn find(state: &AppState, asset: Uuid) -> Result<Answer, Error> {
    let (subjects, preview) = (state.subjects(), state.derived().path(asset, Rendition::Preview));
    let Some(source) = file_hash(&preview).await? else { return Ok(Err(Trouble::PreviewMissing)) };
    let map = match subjects.find(preview.clone()).await {
        Ok(map) => map,
        Err(failure) => {
            tracing::warn!(%asset, error = %failure, "no subject could be looked for");
            return Ok(Err(match failure {
                Failure::NotEnoughMemory(_) => Trouble::NotEnoughMemory,
                Failure::ModelDamaged(_) => {
                    subjects.models().damaged().await.map_err(Error::internal)?;
                    state.store().write(|tx| jobs::enqueue(tx, &Job::DownloadSubjectModel, Priority::Upload)).await?;
                    state.jobs_queued();
                    Trouble::ModelDamaged
                }
                _ => Trouble::Failed,
            }));
        }
    };
    if file_hash(&preview).await? != Some(source) {
        // It was drawn anew meanwhile, and nobody knows which one the model saw.
        return Ok(Err(Trouble::Failed));
    }
    let model = subjects.set().id;
    state
        .store()
        .write(move |tx| {
            if !db::assets::exists(tx, asset)? {
                return Ok(Err(Trouble::Gone));
            }
            Ok::<_, Error>(Ok(db::subjects::keep(tx, asset, SubjectKind::Subject, model, &source, map.as_deref())?))
        })
        .await
}

/// The hash of the preview at `path`, `None` when there is none.
pub async fn file_hash(path: &Path) -> Result<Option<Sha256>, Error> {
    match tokio::fs::read(path).await {
        Ok(content) => Ok(Some(Sha256::of(&content))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::internal(error)),
    }
}

/// Whether `png` begins like a PNG in 8-bit grey of the size of a map.
fn is_map(png: &[u8]) -> bool {
    let Some((header, _)) = png.split_first_chunk::<26>() else { return false };
    let side = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    header.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR")
        && [side(16), side(20)].iter().all(|side| (1..=MAP_SIDE).contains(side))
        && header[24..] == [8, 0]
}

/// Entries are added and removed whole, so a map left by a panicking thread is consistent.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The tiny model of `crates/ml/testdata`: what is bright is the subject, and grey is unclear.
#[cfg(test)]
pub const TINY: SubjectSet = SubjectSet {
    id: "tiny-subject-v1",
    package: Package {
        files: &[Spec {
            name: "subject.onnx",
            path: None,
            size: 423,
            sha256: "7f14d21d95f0a4c2b9e9dd0fa1c792fc1af6acadf51bd678bc7a38b7bdad651b",
        }],
        publisher: "https://localhost/",
        publication: Publication::Files,
    },
};

#[cfg(test)]
mod real;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_small_grey_png_is_a_map() {
        let png = |width: u32, height: u32, kind: [u8; 2]| {
            let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
            png.extend([width.to_be_bytes(), height.to_be_bytes()].concat());
            png.extend(kind);
            png.extend(b"\0\0\0 and so on");
            png
        };
        assert!(is_map(&png(512, 341, [8, 0])) && is_map(&png(1, 1, [8, 0])));
        for other in [
            png(513, 341, [8, 0]),
            png(512, 0, [8, 0]),
            png(512, 512, [8, 2]),
            png(512, 512, [1, 0]),
            png(9, 9, [8, 0])[..25].to_vec(),
            b"\xff\xd8\xff\xe0 a JPEG and some more bytes".to_vec(),
            Vec::new(),
        ] {
            assert!(!is_map(&other), "{other:?}");
        }
    }
}
