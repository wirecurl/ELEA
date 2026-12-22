//! The files of the search model: which they are, where they come from, and whether they are in place.
//!
//! They are not part of the server. On first use the server downloads each from a fixed address and checks its
//! SHA-256 before it moves it into `<derived>/models`; a server without internet takes them from a directory through
//! `elea-server import-models`. `elea-ml` checks them again before every load.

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

use crate::storage::{Sha256, Storage, sync_dir};

/// SigLIP 2 ViT-B/16 at 224 pixels, quantised to int8 by `scripts/siglip2-model.py`.
pub const SIGLIP2: ModelSet = ModelSet {
    id: "siglip2-b16-224-int8-v1",
    image: Spec {
        name: "siglip2-b16-224-visual-int8.onnx",
        size: 188_941_669,
        sha256: "a920a0269e5be919540a3e5c606ff0859bb24301c0222c2b9983f607c3ecb32f",
    },
    text: Spec {
        name: "siglip2-b16-224-textual-int8.onnx",
        size: 369_177_956,
        sha256: "e1b8f5a9784776d5dba89a2d32a382d71947869773afb40a7fd98bf43cf1bc46",
    },
    tokenizer: Spec {
        name: "siglip2-tokenizer.json",
        size: 34_362_885,
        sha256: "220c63d496e0c14e63eb656c91e0215e926202e4c74b1f089e09f1920d779b04",
    },
    dimensions: 768,
    // On 80 test photos the subject scored 0.07 to 0.15 and unrelated photos up to 0.06 (`mise run test:ml`).
    threshold: 0.05,
};

/// Where the files of [`SIGLIP2`] are published, ending in a slash.
pub const SIGLIP2_SOURCE: &str = "https://github.com/wirecurl/elea/releases/download/models-siglip2-b16-v1/";

/// How long connecting, and then each read of a download, may take.
const TIMEOUT: Duration = Duration::from_secs(60);
/// A download in progress is written beside its target with this suffix.
const PARTIAL: &str = ".partial";

/// A model: the image tower that indexes, the text tower and tokenizer that search.
#[derive(Debug)]
pub struct ModelSet {
    /// Stored with every embedding; an embedding of another model is made again.
    pub id: &'static str,
    pub image: Spec,
    pub text: Spec,
    pub tokenizer: Spec,
    pub dimensions: usize,
    /// Matches below this cosine similarity are left out.
    pub threshold: f32,
}

impl ModelSet {
    fn files(&self) -> [&Spec; 3] {
        [&self.image, &self.text, &self.tokenizer]
    }
}

/// A file of a model as published.
#[derive(Debug)]
pub struct Spec {
    pub name: &'static str,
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
pub struct Models {
    set: &'static ModelSet,
    dir: PathBuf,
    source: Url,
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

impl Models {
    /// The files of `set` in `dir`, downloaded from `source`. The state is [`State::Missing`] until [`Models::check`]
    /// looked.
    pub fn new(set: &'static ModelSet, dir: PathBuf, source: Url) -> Self {
        Self { set, dir, source, state: Mutex::new(State::Missing) }
    }

    pub fn set(&self) -> &'static ModelSet {
        self.set
    }

    pub fn state(&self) -> State {
        self.lock().clone()
    }

    pub fn ready(&self) -> bool {
        *self.lock() == State::Ready
    }

    /// The image tower, as `elea-ml` loads it.
    pub fn image(&self) -> ModelFile {
        self.file(&self.set.image)
    }

    /// The text tower and its tokenizer.
    pub fn text(&self) -> (ModelFile, ModelFile) {
        (self.file(&self.set.text), self.file(&self.set.tokenizer))
    }

    fn file(&self, spec: &Spec) -> ModelFile {
        ModelFile { path: self.dir.join(spec.name), sha256: spec.sha256.to_owned() }
    }

    /// Looks whether every file is there in its published size, unless a download is running. Hashes are checked by
    /// the download, the import and before every load. Blocks.
    pub fn check(&self) -> io::Result<()> {
        let complete = self.complete()?;
        let mut state = self.lock();
        match (&*state, complete) {
            (State::Downloading { .. }, _) | (State::Failed(_), false) => {}
            (_, true) => *state = State::Ready,
            (_, false) => *state = State::Missing,
        }
        Ok(())
    }

    fn complete(&self) -> io::Result<bool> {
        for spec in self.set.files() {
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
        for spec in self.set.files() {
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
    /// reports the progress in [`Models::state`]. Files already in place are checked first, so a damaged one is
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
        for spec in self.set.files() {
            let path = self.dir.join(spec.name);
            remove_if_present(&partial(&path)).await?;
            let present =
                tokio::task::spawn_blocking(move || matches(&path, spec)).await.map_err(io::Error::other)??;
            if !present {
                missing.push(spec);
            }
        }
        let total = missing.iter().map(|spec| spec.size).sum();
        let mut done = 0;
        *self.lock() = State::Downloading { done, total };
        if missing.is_empty() {
            return Ok(());
        }
        let client = reqwest::Client::builder()
            .https_only(self.source.scheme() == "https")
            .connect_timeout(TIMEOUT)
            .read_timeout(TIMEOUT)
            .user_agent(concat!("elea/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(Failure::Network)?;
        for spec in missing {
            self.fetch(&client, spec, &mut done, total).await?;
        }
        Ok(())
    }

    async fn fetch(
        &self,
        client: &reqwest::Client,
        spec: &'static Spec,
        done: &mut u64,
        total: u64,
    ) -> Result<(), Failure> {
        // The name is a constant of plain characters, so joining it cannot leave the release.
        let url = self.source.join(spec.name).map_err(|error| Failure::Io(io::Error::other(error)))?;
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

    /// Copies the files from `source`, a directory with them under their published names, checking each before it
    /// is moved into place. Blocks.
    pub fn import(&self, source: &Path) -> Result<(), Failure> {
        std::fs::create_dir_all(&self.dir)?;
        for spec in self.set.files() {
            let mut input = match File::open(source.join(spec.name)) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(Failure::NotFound { name: spec.name });
                }
                Err(error) => return Err(error.into()),
            };
            let target = self.dir.join(spec.name);
            let staged = partial(&target);
            let copied = copy_checked(&mut input, &staged, spec);
            if let Err(failure) = copied {
                if let Err(error) = std::fs::remove_file(&staged)
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(error.into());
                }
                return Err(failure);
            }
            std::fs::rename(&staged, &target)?;
            sync_dir(&self.dir)?;
        }
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // The state is replaced whole, so one left by a panicking thread is still consistent.
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn copy_checked(input: &mut File, staged: &Path, spec: &Spec) -> Result<(), Failure> {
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
    use std::path::Path;

    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::{Failure, Models, SIGLIP2_SOURCE, State};
    use crate::search::TINY;
    use crate::testing::test_model;

    const NAMES: [&str; 3] = ["visual.onnx", "textual.onnx", "tokenizer.json"];

    fn models(dir: &Path, source: &str) -> Models {
        Models::new(&TINY, dir.join("models"), source.parse().expect("a URL"))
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

    #[test]
    fn the_release_address_is_a_directory() {
        let source: url::Url = SIGLIP2_SOURCE.parse().expect("a URL");
        assert_eq!(source.scheme(), "https");
        assert!(source.path().ends_with('/'), "file names are joined to it");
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
        assert!(matches!(models.import(source.path()), Err(Failure::NotFound { name: "textual.onnx" })));

        std::fs::write(source.path().join("textual.onnx"), b"not a model").expect("write");
        assert!(matches!(models.import(source.path()), Err(Failure::Size { name: "textual.onnx", found: 11 })));
        assert_eq!(files(dir.path()), ["visual.onnx"], "a damaged file leaves nothing behind");

        for name in NAMES {
            std::fs::copy(test_model(name), source.path().join(name)).expect("copy");
        }
        models.import(source.path()).expect("imported");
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
}
