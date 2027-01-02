//! The subjects of photos, their sky and the persons in them: models find where they are, for edits that change only
//! them or only what is around them.

mod finder;

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64ct::{Base64, Encoding};
use elea_ml_protocol::{Call, MAP_SIDE};
use elea_protocol::{PhotoPersons, SubjectKind};
use tokio::sync::watch;
use url::Url;
use uuid::Uuid;

use crate::db;
use crate::db::subjects::Finding;
use crate::derived::Rendition;
use crate::error::Error;
use crate::jobs::{self, Job, Priority};
use crate::ml::{Failure, Package, Publication, Spec, Worker};
use crate::state::AppState;
use crate::storage::Sha256;

pub use finder::Finder;

/// `BiRefNet` lite, built by `scripts/subject-model.py` to need a quarter of the memory.
pub const BIREFNET_LITE: SubjectSet = SubjectSet {
    id: "birefnet-lite-v1",
    packages: &[Package {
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
    }],
};

/// `EoMT` small, which tells where sky may be and is built by `scripts/sky-model.py`, and the sky segmentation model by
/// xiongzhu666, which draws its edges.
pub const EOMT_SKYSEG: SubjectSet = SubjectSet {
    id: "eomt-small-skyseg-v1",
    packages: &[
        Package {
            files: &[Spec {
                name: "eomt-small.onnx",
                path: None,
                size: 95_942_919,
                sha256: "424c5a07741456a95346ba59ab784075a0eb3abc8ff14cc9a58b422b7af81f1e",
            }],
            publisher: "https://huggingface.co/tue-mps/coco_panoptic_eomt_small_640_2x/resolve/10f5326794a8ce7e0e975791033ae1c13aec3767/",
            publication: Publication::Source {
                file: Spec {
                    name: "coco_panoptic_eomt_small_640_2x.safetensors",
                    path: Some("model.safetensors"),
                    size: 95_927_796,
                    sha256: "516b0b23acace639cc27739593881dda1c0010b3bec06aae138b615717fb8855",
                },
                recipe: include_bytes!("eomt-small.recipe"),
            },
        },
        Package {
            files: &[Spec {
                name: "skyseg.onnx",
                path: None,
                size: 175_997_079,
                sha256: "ab9c34c64c3d821220a2886a4a06da4642ffa14d5b30e8d5339056a089aa1d39",
            }],
            publisher: "https://huggingface.co/JianyuanWang/skyseg/resolve/3ba8c6df1d9ba9ff26f637c7ba9568ac11a9aa7f/",
            publication: Publication::Files,
        },
    ],
};

/// What finds one kind of subject.
#[derive(Debug)]
pub struct SubjectSet {
    /// Kept with what was found; others look again.
    pub id: &'static str,
    /// Each with one model, in the order they run.
    pub packages: &'static [Package],
}

/// What the persons found with `EoMT` small alone are kept with. Other limits in `elea-ml` need another one.
const PERSONS: &str = "eomt-small-persons-v1";

/// How long finding a subject may take, the photo that `elea-ml` is at and loading the model included.
const TIMEOUT: Duration = Duration::from_secs(180);
/// How many photos a user may have the server look at at once, and all together. They take turns.
const MOST_OF_USER: usize = 3;
const MOST: usize = 12;

/// What came of looking at a photo.
pub type Answer = Result<Found, Trouble>;

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// The hash of the map of its subject or sky, or `None` without a clear one.
    Map(Finding),
    Persons(PhotoPersons),
}

/// The same before it is kept: PNGs of maps, those of persons with the frame around them and that of all of them.
enum Seen {
    Map(Option<Vec<u8>>),
    Persons(Vec<(Vec<u8>, [f64; 4])>, Option<Vec<u8>>),
}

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

/// The models, the process that runs them, and the photos it is asked about.
#[derive(Debug)]
pub struct Subjects {
    subject: Finder,
    sky: Finder,
    worker: Worker,
    /// Held while a photo is looked at.
    turn: tokio::sync::Mutex<()>,
    asked: Arc<Mutex<HashMap<Wanted, Asked>>>,
}

/// A photo and what is looked for in it.
type Wanted = (Uuid, SubjectKind);

#[derive(Debug)]
struct Asked {
    user: Uuid,
    /// No receiver of it, or there would always be somebody who waits.
    answer: watch::Sender<Option<Answer>>,
}

/// A photo that is looked at or waits for that. When this goes, all who asked get the answer.
#[derive(Debug)]
pub struct Place {
    wanted: Wanted,
    asked: Arc<Mutex<HashMap<Wanted, Asked>>>,
    sender: watch::Sender<Option<Answer>>,
    answer: Answer,
    /// Another may have it since.
    is_given_up: bool,
}

impl Drop for Place {
    fn drop(&mut self) {
        // First, so that nobody hangs on to what is over.
        if !self.is_given_up {
            lock(&self.asked).remove(&self.wanted);
        }
        self.sender.send_replace(Some(self.answer.clone()));
    }
}

impl Place {
    /// Gives the place up as soon as nobody waits for the answer any more.
    async fn given_up(&mut self) {
        while !self.is_given_up {
            self.sender.closed().await;
            let mut asked = lock(&self.asked);
            // Somebody may have asked again since.
            if self.sender.is_closed() {
                asked.remove(&self.wanted);
                self.is_given_up = true;
            }
        }
    }
}

impl Subjects {
    /// The models that find the subject of a photo and its sky, with their files in `dir`, downloaded from `mirror` if
    /// there is one, run by `worker`.
    #[must_use]
    pub fn new([subject, sky]: [&'static SubjectSet; 2], mirror: Option<&Url>, dir: &Path, worker: Worker) -> Self {
        let finder = |set| Finder::new(set, mirror, dir);
        let (subject, sky) = (finder(subject), finder(sky));
        Self { subject, sky, worker, turn: tokio::sync::Mutex::default(), asked: Arc::default() }
    }

    pub fn finder(&self, kind: SubjectKind) -> &Finder {
        match kind {
            SubjectKind::Subject => &self.subject,
            SubjectKind::Sky | SubjectKind::Person | SubjectKind::Everyone => &self.sky,
        }
    }

    /// What is kept with what was found, so that others look again.
    pub fn model_of(&self, kind: SubjectKind) -> &'static str {
        match kind {
            SubjectKind::Person | SubjectKind::Everyone => PERSONS,
            SubjectKind::Subject | SubjectKind::Sky => self.finder(kind).id(),
        }
    }

    /// Why `elea-ml` last failed, until it works again.
    pub fn runtime_error(&self) -> Option<String> {
        self.worker.last_error()
    }

    /// Where the answer about `asset` will be, and the place of a photo that nobody asked this about yet, for [`look`].
    pub fn ask(
        &self,
        asset: Uuid,
        kind: SubjectKind,
        user: Uuid,
    ) -> Result<(watch::Receiver<Option<Answer>>, Option<Place>), TooMany> {
        let (wanted, mut asked) = ((asset, kind), lock(&self.asked));
        if let Some(known) = asked.get(&wanted) {
            return Ok((known.answer.subscribe(), None));
        }
        if asked.len() >= MOST || asked.values().filter(|asked| asked.user == user).count() >= MOST_OF_USER {
            return Err(TooMany);
        }
        let (sender, answer) = watch::channel(None);
        asked.insert(wanted, Asked { user, answer: sender.clone() });
        let (asked, answer_yet) = (Arc::clone(&self.asked), Err(Trouble::Failed));
        Ok((answer, Some(Place { wanted, asked, sender, answer: answer_yet, is_given_up: false })))
    }

    /// What is looked for in the upright JPEG at `image`.
    async fn find(&self, kind: SubjectKind, image: PathBuf) -> Result<Seen, Failure> {
        let call = match kind {
            SubjectKind::Subject => Call::FindSubject { model: self.subject.model(0), image },
            SubjectKind::Sky => Call::FindSky { finder: self.sky.model(0), drawer: self.sky.model(1), image },
            SubjectKind::Person | SubjectKind::Everyone => {
                let call = Call::FindPersons { finder: self.sky.model(0), image };
                let (persons, everyone) = self.worker.find_persons(call, TIMEOUT).await?;
                let persons = persons.into_iter().map(|person| {
                    let frame = [person.left, person.top, person.width, person.height].map(f64::from);
                    Ok((png_of(&person.map)?, frame))
                });
                let everyone = everyone.as_deref().map(png_of).transpose()?;
                return Ok(Seen::Persons(persons.collect::<Result<_, Failure>>()?, everyone));
            }
        };
        let map = self.worker.find_subject(call, TIMEOUT).await?;
        Ok(Seen::Map(map.as_deref().map(png_of).transpose()?))
    }

    /// Whether a photo is looked at.
    #[cfg(test)]
    pub fn is_busy(&self) -> bool {
        self.turn.try_lock().is_err()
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

/// Looks for what is wanted at `place` once it is its turn, unless nobody waits for it until then, and keeps what is
/// found.
pub async fn look(state: AppState, mut place: Place) {
    let _turn = tokio::select! {
        turn = state.subjects().turn.lock() => turn,
        () = place.given_up() => return,
    };
    place.answer = match find(&state, place.wanted).await {
        Ok(answer) => answer,
        Err(error) => {
            tracing::error!(asset = %place.wanted.0, %error, "cannot look for the subject of a photo");
            Err(Trouble::Failed)
        }
    };
}

async fn find(state: &AppState, (asset, kind): Wanted) -> Result<Answer, Error> {
    let (subjects, preview) = (state.subjects(), state.derived().path(asset, Rendition::Preview));
    let Some(source) = file_hash(&preview).await? else { return Ok(Err(Trouble::PreviewMissing)) };
    let seen = match subjects.find(kind, preview.clone()).await {
        Ok(seen) => seen,
        Err(failure) => {
            tracing::warn!(%asset, error = %failure, "no subject could be looked for");
            return Ok(Err(match failure {
                Failure::NotEnoughMemory(_) => Trouble::NotEnoughMemory,
                Failure::ModelDamaged(_) => {
                    subjects.finder(kind).damaged().await.map_err(Error::internal)?;
                    state.store().write(move |tx| jobs::enqueue(tx, &download_of(kind), Priority::Upload)).await?;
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
    let model = subjects.model_of(kind);
    state
        .store()
        .write(move |tx| {
            if !db::assets::exists(tx, asset)? {
                return Ok(Err(Trouble::Gone));
            }
            Ok::<_, Error>(Ok(match seen {
                Seen::Map(map) => Found::Map(db::subjects::keep(tx, asset, kind, model, &source, map.as_deref())?),
                Seen::Persons(persons, everyone) => Found::Persons(db::subjects::keep_persons(
                    tx,
                    asset,
                    model,
                    &source,
                    &persons,
                    everyone.as_deref(),
                )?),
            }))
        })
        .await
}

/// The job that downloads what finds this.
pub fn download_of(kind: SubjectKind) -> Job {
    match kind {
        SubjectKind::Subject => Job::DownloadSubjectModel,
        SubjectKind::Sky | SubjectKind::Person | SubjectKind::Everyone => Job::DownloadSkyModels,
    }
}

/// The hash of the preview at `path`, `None` when there is none.
pub async fn file_hash(path: &Path) -> Result<Option<Sha256>, Error> {
    match tokio::fs::read(path).await {
        Ok(content) => Ok(Some(Sha256::of(&content))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::internal(error)),
    }
}

/// The PNG of a map that `elea-ml` answered with as base64.
fn png_of(map: &str) -> Result<Vec<u8>, Failure> {
    let png = Base64::decode_vec(map).ok().filter(|png| is_map(png));
    png.ok_or_else(|| Failure::Runtime("it answered with something else than a map".to_owned()))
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
    packages: &[tiny(&[Spec {
        name: "subject.onnx",
        path: None,
        size: 423,
        sha256: "7f14d21d95f0a4c2b9e9dd0fa1c792fc1af6acadf51bd678bc7a38b7bdad651b",
    }])],
};

/// The same for the sky, which is what is blue, and for persons: one is what is red and another what is magenta.
#[cfg(test)]
pub const TINY_SKY: SubjectSet = SubjectSet {
    id: "tiny-sky-v1",
    packages: &[
        tiny(&[Spec {
            name: "sky-finder.onnx",
            path: None,
            size: 3229,
            sha256: "8341619e761b87b283684e9ea8e4ed73aefcebc13ea63b2f1e9776280cad0ca1",
        }]),
        tiny(&[Spec {
            name: "sky-drawer.onnx",
            path: None,
            size: 218,
            sha256: "8a4346551b315aefd3de54fd2f06c748e041349457ec21f35ddfdd0400607371",
        }]),
    ],
};

#[cfg(test)]
const fn tiny(files: &'static [Spec]) -> Package {
    Package { files, publisher: "https://localhost/", publication: Publication::Files }
}

#[cfg(test)]
mod real;

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use elea_media::Share;
    use futures_util::FutureExt;

    use super::*;

    /// Whether it gives its place up, as far as it can tell now.
    fn gives_up(place: &mut Place) -> bool {
        place.given_up().now_or_never().is_some()
    }

    fn subjects(dir: &Path) -> Subjects {
        let confine = crate::testing::media().confine().clone();
        let worker = Worker::new(PathBuf::new(), NonZeroUsize::MIN, confine, dir.to_owned(), Share::default());
        Subjects::new([&TINY, &TINY_SKY], None, dir, worker)
    }

    #[test]
    fn a_place_is_given_up_with_the_last_who_waits() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let (subjects, asset, user) = (subjects(dir.path()), Uuid::new_v4(), Uuid::new_v4());
        for kind in [SubjectKind::Subject, SubjectKind::Sky, SubjectKind::Person] {
            let (first, place) = subjects.ask(asset, kind, user).expect("a place");
            let (second, none) = subjects.ask(asset, kind, Uuid::new_v4()).expect("the same place");
            let mut place = place.expect("the first");
            assert!(none.is_none() && !gives_up(&mut place));
            drop(first);
            assert!(!gives_up(&mut place), "the other still waits");
            // Somebody asks again before anything noticed that all were gone.
            drop(second);
            let (third, none) = subjects.ask(asset, kind, user).expect("the same place");
            assert!(none.is_none() && !gives_up(&mut place) && subjects.waiting() == 1);
            drop(third);
            assert!(gives_up(&mut place) && subjects.waiting() == 0);
        }
    }

    #[test]
    fn what_was_given_up_is_no_answer_and_takes_no_place_of_who_asks_again() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let (subjects, asset, user) = (subjects(dir.path()), Uuid::new_v4(), Uuid::new_v4());
        let ask = || subjects.ask(asset, SubjectKind::Sky, user).expect("a place");
        let (gone, place) = ask();
        let mut given_up = place.expect("the first");
        drop(gone);
        assert!(gives_up(&mut given_up));

        let (answer, place) = ask();
        let mut place = place.expect("nobody else has it");
        drop(given_up);
        assert!(answer.borrow().is_none() && subjects.waiting() == 1);
        place.answer = Ok(Found::Map(None));
        drop(place);
        assert!(*answer.borrow() == Some(Ok(Found::Map(None))) && subjects.waiting() == 0);
    }

    #[test]
    fn whoever_goes_as_it_begins_frees_the_place_once() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let (subjects, asset, user) = (subjects(dir.path()), Uuid::new_v4(), Uuid::new_v4());
        let (answer, place) = subjects.ask(asset, SubjectKind::Subject, user).expect("a place");
        // It runs: nothing looks any more whether somebody waits.
        let place = place.expect("the first");
        drop(answer);
        let (again, none) = subjects.ask(asset, SubjectKind::Subject, user).expect("the same place");
        assert!(none.is_none() && subjects.waiting() == 1);
        drop(place);
        assert!(again.borrow().is_some() && subjects.waiting() == 0);
    }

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
