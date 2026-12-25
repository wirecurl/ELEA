use std::ffi::OsString;
use std::fs::{File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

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

/// The directory a tool may write to: next to `destination`, so what it makes can be renamed into place, and removed
/// with everything in it.
pub(crate) fn work_dir_beside(destination: &Path) -> Result<TempDir, Error> {
    Ok(tempfile::Builder::new().prefix(".elea-").tempdir_in(parent(destination)?)?)
}

/// The same for a new version of `file`, wherever that lies: the name begins with that of the file, so whoever cleans
/// up after the file knows what a crash left.
pub(crate) fn work_dir_named_after(file: &Path) -> Result<TempDir, Error> {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push("-");
    Ok(tempfile::Builder::new().prefix(&name).tempdir_in(parent(file)?)?)
}

/// What a derived file may be used by: the server alone.
pub(crate) fn private() -> Permissions {
    Permissions::from_mode(0o600)
}

/// Flushes a finished file of a work directory to disk and renames it onto `destination`. A tool taken over may have
/// left anything there: a directory would block the destination for good, a link lead out of the work directory.
pub(crate) async fn persist(file: &Path, destination: &Path, permissions: Permissions) -> Result<(), Error> {
    let file = file.to_owned();
    let destination = std::path::absolute(destination)?;
    tokio::task::spawn_blocking(move || {
        if !std::fs::symlink_metadata(&file)?.is_file() {
            return Err(Error::NotAFile { path: file });
        }
        let open = File::open(&file)?;
        open.set_permissions(permissions)?;
        open.sync_all()?;
        Ok(std::fs::rename(&file, &destination)?)
    })
    .await
    .map_err(io::Error::other)?
}

fn parent(destination: &Path) -> Result<PathBuf, Error> {
    let destination = std::path::absolute(destination)?;
    destination.parent().map(Path::to_path_buf).ok_or(Error::NotAFile { path: destination })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::{Error, persist, private, work_dir_named_after};

    #[tokio::test]
    async fn only_a_regular_file_takes_its_place() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let [made, secret, destination] = ["made", "secret", "destination"].map(|name| dir.path().join(name));
        std::fs::write(&secret, "secret").expect("written");

        std::fs::create_dir(&made).expect("created");
        let directory = persist(&made, &destination, private()).await;
        assert!(matches!(directory, Err(Error::NotAFile { .. })), "{directory:?}");
        std::fs::remove_dir(&made).expect("still there");

        for target in [&secret, &dir.path().join("nowhere")] {
            symlink(target, &made).expect("linked");
            let link = persist(&made, &destination, private()).await;
            assert!(matches!(link, Err(Error::NotAFile { .. })), "{link:?}");
            std::fs::remove_file(&made).expect("still there");
        }

        assert!(matches!(persist(&made, &destination, private()).await, Err(Error::Io(_))));
        assert!(std::fs::symlink_metadata(&destination).is_err());

        std::fs::write(&made, "picture").expect("written");
        persist(&made, &destination, private()).await.expect("in place");
        assert_eq!(std::fs::read(&destination).expect("readable"), b"picture");
        assert_eq!(std::fs::metadata(&destination).expect("there").permissions().mode() & 0o777, 0o600);
        assert!(!made.exists());
    }

    #[test]
    fn the_directory_for_a_new_version_is_named_after_the_file() {
        let dir = tempfile::tempdir().expect("a temporary directory");

        let work = work_dir_named_after(&dir.path().join(".elea-export-a1B2c3")).expect("created");

        assert_eq!(work.path().parent(), Some(dir.path()));
        let name = work.path().file_name().expect("a name").to_string_lossy().into_owned();
        assert!(name.starts_with(".elea-export-a1B2c3-"), "{name}");
    }
}
