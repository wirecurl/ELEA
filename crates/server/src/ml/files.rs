//! The files of a model: which they are, where they come from, and whether they are in place.
//!
//! They are not part of the server. On first use the server downloads each, or what it takes them out of, from a
//! fixed address and checks its SHA-256 before it moves it into `<derived>/models`; a server without internet takes
//! them from a directory through `elea-server import-models`. `elea-ml` checks them again before every load.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use elea_ml_protocol::ModelFile;
use sha2::{Digest, Sha256 as Hasher};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::recipe::Joined;
use crate::originals::files::sync_dir;
use crate::storage::{Sha256, Storage};

/// How long connecting, and then each read of a download, may take.
const TIMEOUT: Duration = Duration::from_secs(60);
/// A download in progress is written beside its target with this suffix.
const PARTIAL: &str = ".partial";

/// The files of a model and how they are published.
#[derive(Debug)]
pub struct Package {
    pub files: &'static [Spec],
    /// The address its publisher serves the files below, ending in a slash.
    pub publisher: &'static str,
    pub publication: Publication,
}

/// How the files of a model are published.
#[derive(Debug)]
pub enum Publication {
    /// As they are.
    Files,
    /// In a zip archive.
    Archive(Spec),
    /// As another file, of which a recipe makes the only one.
    Source { file: Spec, recipe: &'static [u8] },
}

/// A file of a model as published.
#[derive(Debug)]
pub struct Spec {
    /// What it is called in the models directory, on a mirror and in a directory to import from.
    pub name: &'static str,
    /// Where it is below the publisher's address, unless it is there under its name.
    pub path: Option<&'static str>,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: &'static str,
}

/// Where the files of a model stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Missing,
    Downloading {
        done: u64,
        total: u64,
    },
    Ready,
    /// The last download failed; the text is English, for admins and logs.
    Failed(String),
}

/// The model files in a directory, with the state of their download.
#[derive(Debug)]
pub struct ModelFiles {
    package: &'static Package,
    dir: PathBuf,
    /// Serves the files under their names in place of the publisher.
    mirror: Option<Url>,
    state: Mutex<State>,
}

/// Why the files could not be put in place.
#[derive(Debug)]
pub enum Failure {
    Network(reqwest::Error),
    Status {
        name: &'static str,
        status: reqwest::StatusCode,
    },
    /// The file ended early or ran on past its size.
    Size {
        name: &'static str,
        found: u64,
    },
    Hash {
        name: &'static str,
    },
    /// An imported file is not there.
    NotFound {
        name: &'static str,
    },
    /// The directory to import from holds no model.
    Nothing,
    /// The archive cannot be read, or lacks a file.
    Archive(zip::result::ZipError),
    /// The disk has no room for this many bytes.
    Space {
        needed: u64,
    },
    Io(io::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(error) => write!(f, "cannot download the model: {error}"),
            Self::Status { name, status } => write!(f, "cannot download {name}: the server answered {status}"),
            Self::Size { name, found } => write!(f, "{name} has {found} bytes, not the published size"),
            Self::Hash { name } => write!(f, "{name} is not the published file: its SHA-256 differs"),
            Self::NotFound { name } => write!(f, "{name} is missing"),
            Self::Nothing => f.write_str("the directory holds no model"),
            Self::Archive(error) => write!(f, "cannot unpack the model: {error}"),
            Self::Space { needed } => {
                write!(
                    f,
                    "there is too little free space: the model needs {} MB for a moment",
                    needed.div_ceil(1_000_000)
                )
            }
            Self::Io(error) => write!(f, "cannot store the model: {error}"),
        }
    }
}

impl std::error::Error for Failure {}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Package {
    /// The files as they are published.
    fn published(&self) -> &[Spec] {
        self.wrapper().map_or(self.files, std::slice::from_ref)
    }

    /// The one file that is published in place of those of the package.
    fn wrapper(&self) -> Option<&Spec> {
        match &self.publication {
            Publication::Files => None,
            Publication::Archive(file) | Publication::Source { file, .. } => Some(file),
        }
    }

    /// Makes the files out of the wrapper at `source`, which proved to be the published one, and puts them into `dir`.
    /// Blocks.
    fn unwrap(&self, source: &Path, dir: &Path) -> Result<(), Failure> {
        match &self.publication {
            Publication::Files => {}
            Publication::Archive(_) => {
                let mut archive = zip::ZipArchive::new(File::open(source)?).map_err(Failure::Archive)?;
                for spec in self.files {
                    place(&mut archive.by_name(spec.name).map_err(Failure::Archive)?, spec, dir)?;
                }
            }
            Publication::Source { recipe, .. } => {
                for spec in self.files {
                    place(&mut Joined::new(File::open(source)?, recipe)?, spec, dir)?;
                }
            }
        }
        Ok(())
    }

    /// Whether `source`, a directory, holds something [`Self::import`] takes. Blocks.
    pub fn found_in(&self, source: &Path) -> io::Result<bool> {
        Ok(holds_any(source, self.published())? || holds_any(source, self.files)?)
    }

    /// Copies the files into `dir` from `source`, a directory with what they are published as or with themselves, under
    /// the names of each, checking each before it is moved into place. Blocks.
    pub fn import(&self, source: &Path, dir: &Path) -> Result<(), Failure> {
        std::fs::create_dir_all(dir)?;
        if let Some(wrapper) = self.wrapper() {
            let path = source.join(wrapper.name);
            // Without either, the one that can be downloaded is missed.
            if path.try_exists()? || !holds_any(source, self.files)? {
                check_file(&path, wrapper)?;
                return self.unwrap(&path, dir);
            }
        }
        for spec in self.files {
            let mut input = match File::open(source.join(spec.name)) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(Failure::NotFound { name: spec.name });
                }
                Err(error) => return Err(error.into()),
            };
            place(&mut input, spec, dir)?;
        }
        Ok(())
    }
}

impl ModelFiles {
    /// The files of `package` in `dir`, downloaded from `mirror` if there is one and else from their publisher. The
    /// state is [`State::Missing`] until [`ModelFiles::check`] looked.
    pub fn new(package: &'static Package, dir: PathBuf, mirror: Option<Url>) -> Self {
        Self { package, dir, mirror, state: Mutex::new(State::Missing) }
    }

    pub fn state(&self) -> State {
        self.lock().clone()
    }

    /// Drops the reason why the last download failed, for the next one.
    pub fn forget_failure(&self) {
        let mut state = self.lock();
        if matches!(*state, State::Failed(_)) {
            *state = State::Missing;
        }
    }

    /// How many bytes a download of all of it takes.
    pub fn download_size(&self) -> u64 {
        self.package.published().iter().map(|spec| spec.size).sum()
    }

    /// How many bytes a download of all of it takes on the disk until it is done.
    pub fn room(&self) -> u64 {
        let files: u64 = self.package.files.iter().map(|spec| spec.size).sum();
        files + self.package.wrapper().map_or(0, |wrapper| wrapper.size)
    }

    /// Says that a download was not begun, and returns why.
    pub fn refuse(&self, failure: Failure) -> Failure {
        *self.lock() = State::Failed(failure.to_string());
        failure
    }

    pub fn ready(&self) -> bool {
        *self.lock() == State::Ready
    }

    /// The file at `index` of the package, as `elea-ml` loads it.
    pub fn file(&self, index: usize) -> ModelFile {
        let spec = &self.package.files[index];
        ModelFile { path: self.dir.join(spec.name), sha256: spec.sha256.to_owned() }
    }

    /// Looks whether every file is there in its published size, unless a download is running, and removes what they were
    /// taken out of if the server stopped just then. Hashes are checked by the download, the import and before every
    /// load. Blocks.
    pub fn check(&self) -> io::Result<()> {
        let complete = self.complete()?;
        let mut state = self.lock();
        if complete
            && !matches!(*state, State::Downloading { .. })
            && let Some(wrapper) = self.package.wrapper()
            && let Err(error) = std::fs::remove_file(self.dir.join(wrapper.name))
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        match (&*state, complete) {
            (State::Downloading { .. }, _) | (State::Failed(_), false) => {}
            (_, true) => *state = State::Ready,
            (_, false) => *state = State::Missing,
        }
        Ok(())
    }

    fn complete(&self) -> io::Result<bool> {
        for spec in self.package.files {
            match std::fs::metadata(self.dir.join(spec.name)) {
                Ok(metadata) if metadata.len() == spec.size => {}
                Ok(_) => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    /// After `elea-ml` found a file damaged: removes every file whose hash is wrong, so the next download replaces
    /// it.
    pub async fn damaged(&self) -> io::Result<()> {
        *self.lock() = State::Missing;
        for spec in self.package.files {
            let path = self.dir.join(spec.name);
            let matches = tokio::task::spawn_blocking({
                let path = path.clone();
                move || matches(&path, spec)
            })
            .await
            .map_err(io::Error::other)??;
            if !matches {
                remove_if_present(&path).await?;
            }
        }
        Ok(())
    }

    /// Downloads every file that is not in place, checking its size and SHA-256 before it is moved there, and
    /// reports the progress in [`ModelFiles::state`]. Files already in place are checked first, so a damaged one is
    /// replaced and an imported one is taken.
    pub async fn download(&self) -> Result<(), Failure> {
        let result = self.fetch_missing().await;
        *self.lock() = match &result {
            Ok(()) => State::Ready,
            Err(failure) => State::Failed(failure.to_string()),
        };
        result
    }

    async fn fetch_missing(&self) -> Result<(), Failure> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let mut missing = Vec::new();
        for spec in self.package.files {
            if !self.is_in_place(spec).await? {
                missing.push(spec);
            }
        }
        // Every file comes out of the wrapper, so a part of them takes all of it. One that was downloaded before the
        // server stopped is still good.
        if let Some(wrapper) = self.package.wrapper() {
            let is_there = self.is_in_place(wrapper).await?;
            if missing.is_empty() {
                return Ok(remove_if_present(&self.dir.join(wrapper.name)).await?);
            }
            missing = if is_there { Vec::new() } else { vec![wrapper] };
        }
        if !missing.is_empty() {
            self.fetch_all(&missing).await?;
        }
        if let Some(wrapper) = self.package.wrapper() {
            let path = self.dir.join(wrapper.name);
            let (package, dir, source) = (self.package, self.dir.clone(), path.clone());
            let unwrapped = tokio::task::spawn_blocking(move || package.unwrap(&source, &dir)).await;
            remove_if_present(&path).await?;
            unwrapped.map_err(io::Error::other)??;
        }
        Ok(())
    }

    /// Whether the published file is in the directory. What an interrupted download left of it goes.
    async fn is_in_place(&self, spec: &'static Spec) -> Result<bool, Failure> {
        let path = self.dir.join(spec.name);
        remove_if_present(&partial(&path)).await?;
        Ok(tokio::task::spawn_blocking(move || matches(&path, spec)).await.map_err(io::Error::other)??)
    }

    async fn fetch_all(&self, specs: &[&'static Spec]) -> Result<(), Failure> {
        let (mut done, total) = (0, specs.iter().map(|spec| spec.size).sum());
        *self.lock() = State::Downloading { done, total };
        let client = reqwest::Client::builder()
            .https_only(self.mirror.as_ref().is_none_or(|mirror| mirror.scheme() == "https"))
            .connect_timeout(TIMEOUT)
            .read_timeout(TIMEOUT)
            .user_agent(concat!("elea/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(Failure::Network)?;
        for spec in specs {
            self.fetch(&client, spec, &mut done, total).await?;
        }
        Ok(())
    }

    fn address(&self, spec: &Spec) -> Result<Url, url::ParseError> {
        // Names and paths are constants of plain characters, so joining them cannot leave the address.
        match &self.mirror {
            Some(mirror) => mirror.join(spec.name),
            None => Url::parse(self.package.publisher)?.join(spec.path.unwrap_or(spec.name)),
        }
    }

    async fn fetch(
        &self,
        client: &reqwest::Client,
        spec: &'static Spec,
        done: &mut u64,
        total: u64,
    ) -> Result<(), Failure> {
        let url = self.address(spec).map_err(|error| Failure::Io(io::Error::other(error)))?;
        let mut response = client.get(url).send().await.map_err(Failure::Network)?;
        if !response.status().is_success() {
            return Err(Failure::Status { name: spec.name, status: response.status() });
        }
        let target = self.dir.join(spec.name);
        let staged = partial(&target);
        let mut file = tokio::fs::File::create(&staged).await?;
        let (mut hasher, mut size) = (Hasher::new(), 0_u64);
        let written = async {
            while let Some(chunk) = response.chunk().await.map_err(Failure::Network)? {
                let length = u64::try_from(chunk.len()).map_err(io::Error::other)?;
                size += length;
                if size > spec.size {
                    return Err(Failure::Size { name: spec.name, found: size });
                }
                hasher.update(&chunk);
                file.write_all(&chunk).await?;
                *done += length;
                *self.lock() = State::Downloading { done: *done, total };
            }
            file.sync_all().await?;
            check(spec, size, Sha256::finish(hasher))
        }
        .await;
        drop(file);
        if let Err(failure) = written {
            remove_if_present(&staged).await?;
            return Err(failure);
        }
        tokio::fs::rename(&staged, &target).await?;
        let dir = self.dir.clone();
        tokio::task::spawn_blocking(move || sync_dir(&dir)).await.map_err(io::Error::other)??;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // The state is replaced whole, so one left by a panicking thread is still consistent.
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn holds_any(source: &Path, specs: &[Spec]) -> io::Result<bool> {
    for spec in specs {
        if source.join(spec.name).try_exists()? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Copies `input` to its place in `dir` once it proved to be the published file; otherwise nothing is left of it.
fn place(input: &mut impl Read, spec: &Spec, dir: &Path) -> Result<(), Failure> {
    let target = dir.join(spec.name);
    let staged = partial(&target);
    if let Err(failure) = copy_checked(input, &staged, spec) {
        if let Err(error) = std::fs::remove_file(&staged)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error.into());
        }
        return Err(failure);
    }
    std::fs::rename(&staged, &target)?;
    sync_dir(dir)?;
    Ok(())
}

fn copy_checked(input: &mut impl Read, staged: &Path, spec: &Spec) -> Result<(), Failure> {
    let mut output = File::create(staged)?;
    let (mut hasher, mut size, mut buffer) = (Hasher::new(), 0_u64, vec![0; 256 * 1024]);
    loop {
        let read = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        size += u64::try_from(read).map_err(io::Error::other)?;
        if size > spec.size {
            return Err(Failure::Size { name: spec.name, found: size });
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
    }
    output.sync_all()?;
    check(spec, size, Sha256::finish(hasher))
}

fn check(spec: &Spec, size: u64, sha256: Sha256) -> Result<(), Failure> {
    if size != spec.size {
        Err(Failure::Size { name: spec.name, found: size })
    } else if sha256.to_string() != spec.sha256 {
        Err(Failure::Hash { name: spec.name })
    } else {
        Ok(())
    }
}

/// Fails unless the file at `path` is the published one. Blocks.
fn check_file(path: &Path, spec: &Spec) -> Result<(), Failure> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.len() != spec.size => Err(Failure::Size { name: spec.name, found: metadata.len() }),
        Ok(_) => check(spec, spec.size, Storage::hash_file(path)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Failure::NotFound { name: spec.name }),
        Err(error) => Err(error.into()),
    }
}

/// Whether the file at `path` is the published one; false when it is missing. Blocks.
fn matches(path: &Path, spec: &Spec) -> io::Result<bool> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.len() == spec.size => Ok(Storage::hash_file(path)?.to_string() == spec.sha256),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn partial(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(PARTIAL);
    PathBuf::from(name)
}

async fn remove_if_present(path: &Path) -> io::Result<()> {
    match tokio::fs::remove_file(path).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::path::Path;

    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::{Failure, ModelFiles, Package, Publication, Spec, State, Url};
    use crate::faces::BUFFALO_L;
    use crate::search::{SIGLIP2, TINY};
    use crate::storage::Sha256;
    use crate::subjects::{BIREFNET_LITE, EOMT_SKYSEG};
    use crate::testing::test_model;
    use crate::text::PP_OCR;

    const NAMES: [&str; 3] = ["visual.onnx", "textual.onnx", "tokenizer.json"];

    fn models(dir: &Path, source: &str) -> ModelFiles {
        ModelFiles::new(&TINY.package, dir.join("models"), Some(source.parse().expect("a URL")))
    }

    #[test]
    fn every_file_has_an_address_at_its_publisher_and_on_a_mirror() {
        let mirror: Url = "http://mirror.lan/elea/".parse().expect("a URL");
        let others = [&SIGLIP2.package, &BUFFALO_L.package, &PP_OCR.package];
        for package in others.into_iter().chain(BIREFNET_LITE.packages).chain(EOMT_SKYSEG.packages) {
            let published = ModelFiles::new(package, "models".into(), None);
            let mirrored = ModelFiles::new(package, "models".into(), Some(mirror.clone()));
            for spec in package.published() {
                let address = published.address(spec).expect("a URL").to_string();
                let name = spec.path.unwrap_or(spec.name);
                assert!(address.starts_with("https://") && address.ends_with(&format!("/{name}")), "{address}");
                assert!(address.starts_with(package.publisher), "{address}");
                let address = mirrored.address(spec).expect("a URL").to_string();
                assert_eq!(address, format!("http://mirror.lan/elea/{}", spec.name));
            }
        }
    }

    /// Serves the tiny model under `/models/`, with `visual.onnx` replaced by `visual` when given.
    async fn release(visual: Option<Vec<u8>>) -> MockServer {
        let server = MockServer::start().await;
        for name in NAMES {
            let mut bytes = std::fs::read(test_model(name)).expect("model file");
            if let (Some(visual), "visual.onnx") = (&visual, name) {
                bytes.clone_from(visual);
            }
            Mock::given(method("GET"))
                .and(path(format!("/models/{name}")))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
                .mount(&server)
                .await;
        }
        server
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.join("models"))
            .map(|entries| {
                entries.map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned()).collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[tokio::test]
    async fn downloads_checks_and_reports_the_files() {
        let (dir, server) = (tempfile::tempdir().expect("directory"), release(None).await);
        let models = models(dir.path(), &format!("{}/models/", server.uri()));
        models.check().expect("check");
        assert_eq!(models.state(), State::Missing);

        models.download().await.expect("downloaded");

        assert_eq!(models.state(), State::Ready);
        assert_eq!(files(dir.path()), ["textual.onnx", "tokenizer.json", "visual.onnx"]);
        for name in NAMES {
            assert_eq!(
                std::fs::read(dir.path().join("models").join(name)).expect("downloaded"),
                std::fs::read(test_model(name)).expect("model file")
            );
        }
    }

    #[tokio::test]
    async fn takes_files_in_place_without_downloading_them_again() {
        let dir = tempfile::tempdir().expect("directory");
        let server = MockServer::start().await;
        Mock::given(method("GET")).respond_with(ResponseTemplate::new(500)).expect(0).mount(&server).await;
        let models = models(dir.path(), &format!("{}/models/", server.uri()));
        std::fs::create_dir_all(dir.path().join("models")).expect("directory");
        for name in NAMES {
            std::fs::copy(test_model(name), dir.path().join("models").join(name)).expect("copy");
        }

        models.check().expect("check");
        assert_eq!(models.state(), State::Ready);
        models.download().await.expect("nothing to download");
        assert_eq!(models.state(), State::Ready);
    }

    #[tokio::test]
    async fn refuses_a_file_with_another_hash_a_truncated_or_a_longer_one() {
        let original = std::fs::read(test_model("visual.onnx")).expect("model file");
        let mut other = original.clone();
        other[100] ^= 1;
        let cases = [
            (other, "visual.onnx is not the published file: its SHA-256 differs"),
            (original[..original.len() - 1].to_vec(), "visual.onnx has 431 bytes, not the published size"),
            ([original.as_slice(), b"x"].concat(), "visual.onnx has 433 bytes, not the published size"),
        ];
        for (visual, reason) in cases {
            let (dir, server) = (tempfile::tempdir().expect("directory"), release(Some(visual)).await);
            let models = models(dir.path(), &format!("{}/models/", server.uri()));

            let failure = models.download().await.expect_err("refused");

            assert_eq!(failure.to_string(), reason);
            assert_eq!(models.state(), State::Failed(reason.to_owned()));
            assert!(!files(dir.path()).iter().any(|name| name.starts_with("visual")), "{:?}", files(dir.path()));
            assert!(!models.ready());
        }
    }

    #[tokio::test]
    async fn fails_without_the_files_or_the_network() {
        let dir = tempfile::tempdir().expect("directory");
        let server = MockServer::start().await;
        let empty = models(dir.path(), &format!("{}/models/", server.uri()));
        assert!(matches!(empty.download().await, Err(Failure::Status { name: "visual.onnx", .. })));

        // Nothing listens on the discard port.
        let offline = models(dir.path(), "http://127.0.0.1:9/m/");
        assert!(matches!(offline.download().await, Err(Failure::Network(_))));
        assert!(matches!(offline.state(), State::Failed(reason) if reason.starts_with("cannot download the model")));
        offline.check().expect("check");
        assert!(matches!(offline.state(), State::Failed(_)), "a failure stays until the files are complete");
        assert_eq!(files(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn imports_checked_files_from_a_directory() {
        let (dir, source) = (tempfile::tempdir().expect("directory"), tempfile::tempdir().expect("source"));
        let models = models(dir.path(), "http://127.0.0.1:9/m/");
        std::fs::copy(test_model("visual.onnx"), source.path().join("visual.onnx")).expect("copy");
        assert!(matches!(
            TINY.package.import(source.path(), &dir.path().join("models")),
            Err(Failure::NotFound { name: "textual.onnx" })
        ));

        std::fs::write(source.path().join("textual.onnx"), b"not a model").expect("write");
        assert!(matches!(
            TINY.package.import(source.path(), &dir.path().join("models")),
            Err(Failure::Size { name: "textual.onnx", found: 11 })
        ));
        assert_eq!(files(dir.path()), ["visual.onnx"], "a damaged file leaves nothing behind");

        for name in NAMES {
            std::fs::copy(test_model(name), source.path().join(name)).expect("copy");
        }
        TINY.package.import(source.path(), &dir.path().join("models")).expect("imported");
        models.check().expect("check");
        assert_eq!(models.state(), State::Ready);
    }

    #[tokio::test]
    async fn a_damaged_file_is_removed_so_it_is_downloaded_again() {
        let (dir, server) = (tempfile::tempdir().expect("directory"), release(None).await);
        let models = models(dir.path(), &format!("{}/models/", server.uri()));
        models.download().await.expect("downloaded");
        let visual = dir.path().join("models/visual.onnx");
        let mut bytes = std::fs::read(&visual).expect("read");
        bytes[100] ^= 1;
        std::fs::write(&visual, bytes).expect("damage");

        models.damaged().await.expect("looked");

        assert_eq!(models.state(), State::Missing);
        assert_eq!(files(dir.path()), ["textual.onnx", "tokenizer.json"]);
        models.download().await.expect("downloaded again");
        assert_eq!(files(dir.path()), ["textual.onnx", "tokenizer.json", "visual.onnx"]);
    }

    /// Two files of the tiny model, published in one archive.
    fn archived(size: u64, sha256: &'static str) -> &'static Package {
        Box::leak(Box::new(Package {
            files: &TINY.package.files[..2],
            publisher: "https://localhost/",
            publication: Publication::Archive(Spec { name: "pack.zip", path: None, size, sha256 }),
        }))
    }

    /// A deflated archive of the named files with their contents, its size and its hash.
    fn archive(files: &[(&str, &[u8])]) -> (Vec<u8>, u64, &'static str) {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, bytes) in files {
            writer.start_file(*name, options).expect("started");
            writer.write_all(bytes).expect("written");
        }
        let bytes = writer.finish().expect("finished").into_inner();
        let (size, sha256) = (bytes.len() as u64, Sha256::of(&bytes).to_string());
        (bytes, size, sha256.leak())
    }

    #[tokio::test]
    async fn takes_the_files_out_of_their_archive() {
        let read = |name| std::fs::read(test_model(name)).expect("model file");
        let (visual, textual) = (read("visual.onnx"), read("textual.onnx"));
        let (bytes, size, sha256) =
            archive(&[("other.onnx", b"not needed"), ("visual.onnx", &visual), ("textual.onnx", &textual)]);
        let server = MockServer::start().await;
        let response = ResponseTemplate::new(200).set_body_bytes(bytes.clone());
        Mock::given(path("/pack.zip")).respond_with(response).expect(1).mount(&server).await;
        let dir = tempfile::tempdir().expect("directory");
        let source = format!("{}/", server.uri()).parse().expect("a URL");
        let models = ModelFiles::new(archived(size, sha256), dir.path().join("models"), Some(source));

        models.download().await.expect("downloaded");
        assert_eq!(models.state(), State::Ready);
        assert_eq!(files(dir.path()), ["textual.onnx", "visual.onnx"], "only what the model needs stays");
        models.download().await.expect("nothing to download");

        let (offline, published) = (tempfile::tempdir().expect("directory"), tempfile::tempdir().expect("source"));
        let package = archived(size, sha256);
        let target = offline.path().join("models");
        assert!(!package.found_in(published.path()).expect("looked"));
        assert!(package.import(published.path(), &target).is_err());
        std::fs::write(published.path().join("pack.zip"), bytes).expect("written");
        assert!(package.found_in(published.path()).expect("looked"));
        package.import(published.path(), &target).expect("imported");
        assert_eq!(files(offline.path()), ["textual.onnx", "visual.onnx"]);
    }

    #[test]
    fn imports_the_files_of_an_archive_without_it() {
        let (offline, source) = (tempfile::tempdir().expect("directory"), tempfile::tempdir().expect("source"));
        let package = archived(1, "unused");
        let target = offline.path().join("models");
        std::fs::copy(test_model("textual.onnx"), source.path().join("textual.onnx")).expect("copy");
        assert!(package.found_in(source.path()).expect("looked"));
        assert!(matches!(package.import(source.path(), &target), Err(Failure::NotFound { name: "visual.onnx" })));

        std::fs::copy(test_model("visual.onnx"), source.path().join("visual.onnx")).expect("copy");
        package.import(source.path(), &target).expect("imported");
        assert_eq!(files(offline.path()), ["textual.onnx", "visual.onnx"]);

        std::fs::write(source.path().join("pack.zip"), b"cut short").expect("written");
        let refused = package.import(source.path(), &target);
        assert!(matches!(refused, Err(Failure::Size { name: "pack.zip", .. })), "a damaged archive is told of");
    }

    #[tokio::test]
    async fn an_archive_without_a_file_or_with_another_one_is_refused() {
        let visual = std::fs::read(test_model("visual.onnx")).expect("model file");
        let longer = [&visual[..], b"x"].concat();
        for (contents, reason) in [
            (vec![("visual.onnx", &visual[..])], "cannot unpack the model: specified file not found in archive"),
            (vec![("visual.onnx", &longer[..])], "visual.onnx has 433 bytes, not the published size"),
        ] {
            let (bytes, size, sha256) = archive(&contents);
            let server = MockServer::start().await;
            Mock::given(path("/pack.zip"))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
                .mount(&server)
                .await;
            let dir = tempfile::tempdir().expect("directory");
            let source = format!("{}/", server.uri()).parse().expect("a URL");
            let models = ModelFiles::new(archived(size, sha256), dir.path().join("models"), Some(source));

            assert_eq!(models.download().await.expect_err("refused").to_string(), reason);
            assert_eq!(models.state(), State::Failed(reason.to_owned()));
            assert!(!files(dir.path()).iter().any(|name| name.ends_with("zip") || name.ends_with("partial")));
        }
    }

    /// `visual.onnx` as the bytes "abc" and what of `published` follows the second.
    fn made_of(published: &'static [u8], sha256: &'static str) -> &'static Package {
        let recipe = [&[7][..], b"abc", &[u8::try_from((published.len() - 2) * 2).expect("short"), 4]].concat();
        let made = [b"abc", &published[2..]].concat();
        let file = Spec { name: "whole.onnx", path: None, size: published.len() as u64, sha256: sha(published) };
        Box::leak(Box::new(Package {
            files: Box::leak(Box::new([Spec {
                name: "visual.onnx",
                path: None,
                size: made.len() as u64,
                sha256: if sha256.is_empty() { sha(&made) } else { sha256 },
            }])),
            publisher: "https://localhost/",
            publication: Publication::Source { file, recipe: recipe.leak() },
        }))
    }

    fn sha(bytes: &[u8]) -> &'static str {
        Sha256::of(bytes).to_string().leak()
    }

    async fn serving(bytes: &[u8], times: u64) -> (MockServer, Url) {
        let server = MockServer::start().await;
        let response = ResponseTemplate::new(200).set_body_bytes(bytes);
        Mock::given(path("/whole.onnx")).respond_with(response).expect(times).mount(&server).await;
        let source = format!("{}/", server.uri()).parse().expect("a URL");
        (server, source)
    }

    #[tokio::test]
    async fn makes_the_file_of_the_published_one() {
        let (_server, source) = serving(b"0123456789", 1).await;
        let dir = tempfile::tempdir().expect("directory");
        let models = ModelFiles::new(made_of(b"0123456789", ""), dir.path().join("models"), Some(source));
        assert_eq!((models.download_size(), models.room()), (10, 21), "both are there for a moment");

        models.download().await.expect("downloaded");

        assert_eq!(models.state(), State::Ready);
        assert_eq!(files(dir.path()), ["visual.onnx"], "the published one goes");
        assert_eq!(std::fs::read(dir.path().join("models/visual.onnx")).expect("made"), b"abc23456789");
        models.download().await.expect("nothing to download");
    }

    #[tokio::test]
    async fn goes_on_where_the_server_stopped() {
        let (_server, source) = serving(b"0123456789", 0).await;
        let dir = tempfile::tempdir().expect("directory");
        let place = dir.path().join("models");
        std::fs::create_dir(&place).expect("directory");
        let write = |name: &str, bytes: &[u8]| std::fs::write(place.join(name), bytes).expect("written");
        let models = ModelFiles::new(made_of(b"0123456789", ""), place.clone(), Some(source));
        write("whole.onnx", b"0123456789");
        write("visual.onnx.partial", b"abc2");

        models.download().await.expect("made of what is there");
        assert_eq!(files(dir.path()), ["visual.onnx"]);

        write("whole.onnx", b"0123456789");
        write("whole.onnx.partial", b"01");
        models.download().await.expect("nothing to do");
        assert_eq!(files(dir.path()), ["visual.onnx"], "nothing is left behind");

        write("whole.onnx", b"0123456789");
        models.check().expect("looked");
        assert_eq!((models.state(), files(dir.path())), (State::Ready, vec!["visual.onnx".to_owned()]));
    }

    #[tokio::test]
    async fn refuses_what_is_not_the_published_file_or_becomes_another() {
        let made = made_of(b"0123456789", "");
        let (offline, published) = (tempfile::tempdir().expect("directory"), tempfile::tempdir().expect("source"));
        let target = offline.path().join("models");
        let write = |bytes: &[u8]| std::fs::write(published.path().join("whole.onnx"), bytes).expect("written");
        assert!(!made.found_in(published.path()).expect("looked"));
        assert!(matches!(made.import(published.path(), &target), Err(Failure::NotFound { name: "whole.onnx" })));
        write(b"012345678");
        let failure = made.import(published.path(), &target).expect_err("shorter");
        assert!(matches!(failure, Failure::Size { name: "whole.onnx", found: 9 }));
        write(b"0123456780");
        let failure = made.import(published.path(), &target).expect_err("another one");
        assert!(matches!(failure, Failure::Hash { name: "whole.onnx" }));
        assert_eq!(files(offline.path()), Vec::<String>::new());
        write(b"0123456789");
        assert!(made.found_in(published.path()).expect("looked"));
        made.import(published.path(), &target).expect("imported");
        assert_eq!(files(offline.path()), ["visual.onnx"]);

        let (_server, source) = serving(b"0123456789", 1).await;
        let dir = tempfile::tempdir().expect("directory");
        let other = made_of(b"0123456789", sha(b"another"));
        let models = ModelFiles::new(other, dir.path().join("models"), Some(source));
        assert!(matches!(models.download().await, Err(Failure::Hash { name: "visual.onnx" })));
        assert_eq!(files(dir.path()), Vec::<String>::new(), "nothing half done stays");
    }

    #[test]
    fn a_download_that_does_not_fit_says_so() {
        let models = models(Path::new("nowhere"), "http://127.0.0.1:9/m/");
        let reason = models.refuse(Failure::Space { needed: 405_000_001 }).to_string();
        assert_eq!(reason, "there is too little free space: the model needs 406 MB for a moment");
        assert_eq!(models.state(), State::Failed(reason));
    }
}
