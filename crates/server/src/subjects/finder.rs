//! The model files of what finds one kind of subject: one model or several, which are only of use together.

use std::io;
use std::path::Path;

use elea_ml_protocol::ModelFile;
use url::Url;

use super::SubjectSet;
use crate::ml::{FilesFailure, ModelFiles, State};

#[derive(Debug)]
pub struct Finder {
    set: &'static SubjectSet,
    models: Vec<ModelFiles>,
}

impl Finder {
    pub(super) fn new(set: &'static SubjectSet, mirror: Option<&Url>, dir: &Path) -> Self {
        let files = |package| ModelFiles::new(package, dir.to_owned(), mirror.cloned());
        Self { set, models: set.packages.iter().map(files).collect() }
    }

    pub fn id(&self) -> &'static str {
        self.set.id
    }

    /// The model at `index` of the set, as `elea-ml` loads it.
    pub(super) fn model(&self, index: usize) -> ModelFile {
        self.models[index].file(0)
    }

    pub fn ready(&self) -> bool {
        self.models.iter().all(ModelFiles::ready)
    }

    /// Where they stand together. A download counts what is there already.
    pub fn state(&self) -> State {
        if self.ready() {
            return State::Ready;
        }
        let (mut done, mut is_running) = (0, false);
        for models in &self.models {
            match models.state() {
                State::Failed(reason) => return State::Failed(reason),
                State::Downloading { done: part, .. } => {
                    done += part;
                    is_running = true;
                }
                State::Ready => done += models.download_size(),
                State::Missing => {}
            }
        }
        if is_running { State::Downloading { done, total: self.download_size() } } else { State::Missing }
    }

    /// How many bytes a download of all of them takes.
    pub fn download_size(&self) -> u64 {
        self.models.iter().map(ModelFiles::download_size).sum()
    }

    /// How many bytes downloading those that are missing takes on the disk until it is done.
    pub fn room(&self) -> u64 {
        self.models.iter().filter(|models| !models.ready()).map(ModelFiles::room).sum()
    }

    /// Looks whether the files are there. Blocks.
    pub fn check(&self) -> io::Result<()> {
        self.models.iter().try_for_each(ModelFiles::check)
    }

    /// Removes the files whose hash is wrong, so the next download replaces them.
    pub async fn damaged(&self) -> io::Result<()> {
        for models in &self.models {
            models.damaged().await?;
        }
        Ok(())
    }

    /// Drops the reason why the last download failed, for the next one.
    pub fn forget_failure(&self) {
        self.models.iter().for_each(ModelFiles::forget_failure);
    }

    /// Says that a download was not begun, and returns why.
    pub fn refuse(&self, failure: FilesFailure) -> FilesFailure {
        match self.models.iter().find(|models| !models.ready()) {
            Some(models) => models.refuse(failure),
            None => failure,
        }
    }

    /// Downloads what is missing or damaged, one model after the other.
    pub async fn download(&self) -> Result<(), FilesFailure> {
        self.forget_failure();
        for models in &self.models {
            models.download().await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;
    use crate::subjects::TINY_SKY;
    use crate::testing::test_model;

    /// Serves the tiny models for the sky, the second one only when `is_whole`.
    async fn mirror(is_whole: bool) -> MockServer {
        let server = MockServer::start().await;
        for name in ["sky-finder.onnx", "sky-drawer.onnx"].into_iter().take(1 + usize::from(is_whole)) {
            let model = std::fs::read(test_model(name)).expect("model file");
            Mock::given(method("GET"))
                .and(path(format!("/{name}")))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(model))
                .mount(&server)
                .await;
        }
        server
    }

    #[tokio::test]
    async fn several_models_are_ready_together_and_what_is_there_is_not_downloaded_again() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let finder = |server: &MockServer| {
            Finder::new(&TINY_SKY, Some(&server.uri().parse().expect("a URL")), &dir.path().join("models"))
        };
        let (half, whole) = (mirror(false).await, mirror(true).await);
        let first = finder(&half);
        assert_eq!((first.state(), first.download_size(), first.room()), (State::Missing, 1569 + 218, 1569 + 218));

        first.download().await.expect_err("the second is not there");
        assert!(matches!(first.state(), State::Failed(reason) if reason.contains("sky-drawer.onnx")));
        assert!(!first.ready() && first.room() == 218, "only what is missing needs room");
        first.forget_failure();
        assert_eq!(first.state(), State::Missing);

        let second = finder(&whole);
        second.check().expect("looked");
        assert_eq!(second.state(), State::Missing, "one alone is of no use");
        second.download().await.expect("downloaded");
        assert!(second.ready() && second.state() == State::Ready);
        let asked: Vec<String> = whole
            .received_requests()
            .await
            .expect("recorded")
            .iter()
            .map(|request| request.url.path().to_owned())
            .collect();
        assert_eq!(asked, ["/sky-drawer.onnx"]);
    }
}
