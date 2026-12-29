//! Saving originals to a folder the user picked, without ever replacing a file there.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::HeaderValue;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::backend::Download;
use crate::error::{Error, Result};

/// How long to wait before the server is asked again for a file it is making.
const FILE_WAIT: Duration = Duration::from_secs(1);

/// Follows an export and ends it, also before it begins.
#[derive(Debug, Default)]
pub struct ExportControl {
    stop: Notify,
    waits: AtomicBool,
    is_impatient: AtomicBool,
}

impl ExportControl {
    /// Ends the export; it fails with [`crate::ErrorKind::Cancelled`] and leaves no file.
    pub fn stop(&self) {
        self.stop.notify_one();
    }

    /// The same, but only if it has to wait for the server to make the file. What is downloaded already goes on.
    pub fn stop_waiting(&self) {
        self.is_impatient.store(true, Ordering::Relaxed);
    }

    /// Whether the server is still making the file.
    #[must_use]
    pub fn waits(&self) -> bool {
        self.waits.load(Ordering::Relaxed)
    }

    pub(crate) async fn stopped(&self) {
        self.stop.notified().await;
    }

    /// Lets a while pass before the server is asked again.
    pub(crate) async fn wait(&self) -> Result<()> {
        self.waits.store(true, Ordering::Relaxed);
        tokio::time::sleep(FILE_WAIT).await;
        if self.is_impatient.load(Ordering::Relaxed) { Err(Error::ExportCancelled) } else { Ok(()) }
    }

    pub(crate) fn goes_on(&self) {
        self.waits.store(false, Ordering::Relaxed);
    }
}

/// The name to save an asset under: the last part of its original name, or its id when the
/// server sent nothing usable.
pub(crate) fn file_name(original: &str, id: &str) -> String {
    match Path::new(original).file_name().and_then(|name| name.to_str()) {
        Some(name) if !name.starts_with('.') => name.to_owned(),
        _ => id.to_owned(),
    }
}

/// `name` with " (n)" before its extension, as file managers number copies.
fn numbered(name: &str, n: u32) -> String {
    if n < 2 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} ({n}).{extension}"),
        _ => format!("{name} ({n})"),
    }
}

/// Creates a new file for `name` in `directory`, numbering the name while one exists.
fn create_unique(directory: &Path, name: &str) -> io::Result<PathBuf> {
    for n in 1..10_000 {
        let path = directory.join(numbered(name, n));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("too many files named {name}")))
}

/// The name of the file in a `Content-Disposition` header; `None` when the answer is no download.
pub(crate) fn attachment_name(header: &HeaderValue) -> Option<String> {
    let (kind, name) = header.to_str().ok()?.split_once("filename=")?;
    kind.trim_start().starts_with("attachment").then(|| name.trim().trim_matches('"').to_owned())
}

/// Saves a download as a new file in `directory`, under `name` or that with a number, and returns where. It begins only
/// once there is a file for it.
pub(crate) async fn save(
    directory: &Path,
    name: &str,
    download: impl Future<Output = Result<Download>>,
) -> Result<PathBuf> {
    save_following(directory, name, download, |_| ()).await
}

/// The same, and tells `arrived` how many bytes each part has.
pub(crate) async fn save_following(
    directory: &Path,
    name: &str,
    download: impl Future<Output = Result<Download>>,
    arrived: impl Fn(u64),
) -> Result<PathBuf> {
    let mut begun = Begun::create(directory).map_err(Error::Unsaved)?;
    let mut download = download.await?;
    while let Some(chunk) = download.chunk().await? {
        begun.file.write_all(&chunk).map_err(Error::Unsaved)?;
        arrived(chunk.len() as u64);
    }
    begun.finish(directory, name).map_err(Error::Unsaved)
}

/// A file under a name of its own that nobody takes for the whole one. It is deleted unless it is finished, also when
/// whoever writes it is dropped.
struct Begun {
    path: PathBuf,
    file: File,
}

impl Begun {
    fn create(directory: &Path) -> io::Result<Self> {
        let path = directory.join(format!(".{}.part", Uuid::now_v7()));
        let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self { path, file })
    }

    /// Gives it its name. An empty file keeps that free, which is the only one to be replaced: not every file system
    /// can rename without replacing.
    fn finish(self, directory: &Path, name: &str) -> io::Result<PathBuf> {
        self.file.sync_all()?;
        let path = create_unique(directory, name)?;
        if let Err(error) = std::fs::rename(&self.path, &path) {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(path)
    }
}

impl Drop for Begun {
    fn drop(&mut self) {
        // Under its own name it is gone once it is finished.
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::ErrorKind;

    #[test]
    fn keeps_only_the_last_part_of_the_original_name() {
        let id = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d";
        assert_eq!(file_name("IMG_0001.HEIC", id), "IMG_0001.HEIC");
        assert_eq!(file_name("../../etc/passwd", id), "passwd");
        assert_eq!(file_name("Urlaub/IMG_0002.jpg", id), "IMG_0002.jpg");
        for unusable in ["", "..", "/", ".hidden"] {
            assert_eq!(file_name(unusable, id), id, "{unusable:?}");
        }
    }

    #[test]
    fn takes_the_name_of_a_download_alone() {
        let name = |header| attachment_name(&HeaderValue::from_static(header));
        assert_eq!(name("attachment; filename=\"0b6c.jpg\"").as_deref(), Some("0b6c.jpg"));
        assert_eq!(name("inline; filename=\"0b6c.jpg\""), None);
        assert_eq!(name("attachment"), None);
    }

    #[test]
    fn numbers_copies_before_the_extension() {
        assert_eq!(numbered("IMG_0001.HEIC", 1), "IMG_0001.HEIC");
        assert_eq!(numbered("IMG_0001.HEIC", 2), "IMG_0001 (2).HEIC");
        assert_eq!(numbered("archive.tar.gz", 3), "archive.tar (3).gz");
        assert_eq!(numbered("README", 2), "README (2)");
    }

    #[test]
    fn never_replaces_a_file() {
        let directory = tempfile::tempdir().expect("temp dir");
        std::fs::write(directory.path().join("a.jpg"), b"mine").expect("existing");
        let mut saved = Vec::new();
        for bytes in [b"first", b"other"] {
            let mut begun = Begun::create(directory.path()).expect("a file");
            begun.file.write_all(bytes).expect("written");
            saved.push(begun.finish(directory.path(), "a.jpg").expect("saved"));
        }
        assert_eq!(saved, [directory.path().join("a (2).jpg"), directory.path().join("a (3).jpg")]);
        let read = |name: &str| std::fs::read(directory.path().join(name)).expect("read");
        assert_eq!((read("a.jpg"), read("a (2).jpg")), (b"mine".to_vec(), b"first".to_vec()));
        assert_eq!(std::fs::read_dir(directory.path()).expect("the folder").count(), 3, "nothing else is left");
    }

    #[test]
    fn a_file_that_does_not_fit_leaves_nothing() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut begun = Begun::create(directory.path()).expect("a file");
        begun.file = OpenOptions::new().write(true).open("/dev/full").expect("a disk that is full");
        let refused = begun.file.write_all(b"photo").map_err(Error::Unsaved).expect_err("no space");
        drop(begun);
        assert_eq!(refused.kind(), ErrorKind::DiskFull);
        assert_eq!(std::fs::read_dir(directory.path()).expect("the folder").count(), 0);
    }

    #[tokio::test]
    async fn says_what_is_wrong_with_the_folder() {
        let directory = tempfile::tempdir().expect("temp dir");
        let closed = directory.path().join("closed");
        std::fs::create_dir(&closed).expect("a folder");
        std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o500)).expect("closed");
        let file = directory.path().join("file");
        std::fs::write(&file, b"no folder").expect("a file");
        for (folder, kind) in [
            (closed, ErrorKind::FolderForbidden),
            (directory.path().join("gone"), ErrorKind::FolderGone),
            (file, ErrorKind::FolderGone),
        ] {
            let refused = save(&folder, "a.jpg", std::future::pending()).await.expect_err("no file there");
            assert_eq!(refused.kind(), kind, "{}", folder.display());
        }
    }
}
