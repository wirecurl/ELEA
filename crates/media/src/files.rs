use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::{TempDir, TempPath};

use crate::error::Error;
use crate::motion::Clip;

/// Resolves `path` to an absolute path of an existing regular file.
///
/// Absolute paths start with `/`, so no tool can mistake them for an option.
pub(crate) async fn regular_file(path: &Path) -> Result<PathBuf, Error> {
    let path = std::path::absolute(path)?;
    if tokio::fs::metadata(&path).await?.is_file() { Ok(path) } else { Err(Error::NotAFile { path }) }
}

/// The input argument for vips, which reads a trailing `[...]` as load options. A name ending in
/// `]` is refused: vips parses it a second time inside the loader, past any escape.
pub(crate) fn vips_input(path: &Path) -> Result<OsString, Error> {
    if path.as_os_str().as_encoded_bytes().ends_with(b"]") {
        return Err(Error::UnsafePath { path: path.to_path_buf() });
    }
    let mut arg = path.as_os_str().to_owned();
    arg.push("[]");
    Ok(arg)
}

/// The argument for ffmpeg and ffprobe, which otherwise treat a `name:` prefix as a protocol.
pub(crate) fn ffmpeg_file(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path);
    arg
}

/// The argument for ffmpeg and ffprobe to read a video, or only the clip inside a motion photo.
pub(crate) fn ffmpeg_input(path: &Path, clip: Option<Clip>) -> OsString {
    let file = ffmpeg_file(path);
    let Some(Clip { offset, length }) = clip else { return file };
    let mut arg = OsString::from(format!("subfile,,start,{offset},end,{},,:", offset.saturating_add(length)));
    arg.push(file);
    arg
}

/// A temporary file next to `destination`, removed again unless it is persisted.
pub(crate) fn temp_beside(destination: &Path, suffix: &str) -> Result<TempPath, Error> {
    let directory = parent(destination)?;
    Ok(tempfile::Builder::new().prefix(".elea-").suffix(suffix).tempfile_in(directory)?.into_temp_path())
}

/// A scratch directory next to `destination` for intermediate files, removed with everything in it.
pub(crate) fn work_dir_beside(destination: &Path) -> Result<TempDir, Error> {
    let directory = parent(destination)?;
    Ok(tempfile::Builder::new().prefix(".elea-").tempdir_in(directory)?)
}

/// Flushes a finished temporary file to disk and renames it onto `destination`.
pub(crate) async fn persist(file: TempPath, destination: &Path) -> Result<(), Error> {
    let destination = std::path::absolute(destination)?;
    tokio::task::spawn_blocking(move || {
        std::fs::File::open(&file)?.sync_all()?;
        file.persist(&destination).map_err(|error| error.error)
    })
    .await
    .map_err(io::Error::other)??;
    Ok(())
}

fn parent(destination: &Path) -> Result<PathBuf, Error> {
    let destination = std::path::absolute(destination)?;
    destination.parent().map(Path::to_path_buf).ok_or(Error::NotAFile { path: destination })
}
