//! Saving originals to a folder the user picked, without ever replacing a file there.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::header::HeaderValue;
use tokio::sync::Notify;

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
fn create_unique(directory: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    for n in 1..10_000 {
        let path = directory.join(numbered(name, n));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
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
    let (path, file) = create_unique(directory, name)?;
    let begun = Begun(Some(path));
    write(download.await?, file).await?;
    begun.finish()
}

/// A file that is deleted unless it is finished, also when whoever writes it is dropped.
struct Begun(Option<PathBuf>);

impl Begun {
    fn finish(mut self) -> Result<PathBuf> {
        self.0.take().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound).into())
    }
}

impl Drop for Begun {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Writes the download into the file.
async fn write(mut download: Download, mut file: File) -> Result<()> {
    while let Some(chunk) = download.chunk().await? {
        file.write_all(&chunk)?;
    }
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (first, _) = create_unique(directory.path(), "a.jpg").expect("first");
        let (second, _) = create_unique(directory.path(), "a.jpg").expect("second");
        assert_eq!(first, directory.path().join("a (2).jpg"));
        assert_eq!(second, directory.path().join("a (3).jpg"));
        assert_eq!(std::fs::read(directory.path().join("a.jpg")).expect("read"), b"mine");
    }
}
