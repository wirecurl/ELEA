//! Saving originals to a folder the user picked, without ever replacing a file there.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::backend::Download;
use crate::error::Result;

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
pub(crate) fn create_unique(directory: &Path, name: &str) -> io::Result<(PathBuf, File)> {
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

/// Writes the download into the file.
pub(crate) async fn write(mut download: Download, mut file: File) -> Result<()> {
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
