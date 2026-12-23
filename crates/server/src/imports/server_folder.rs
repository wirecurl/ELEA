//! The folder on the server its operator offers for imports. Everything in it is opened part by part without ever
//! following a link, so nothing outside is read, not even when links appear while an import runs.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::ops::ControlFlow;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags};

/// How deep folders are looked through below the one that was picked.
const MAX_DEPTH: usize = 64;

/// What a folder holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: OsString,
    pub kind: ItemKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Folder,
    File {
        size: u64,
        modified_at: Option<i64>,
    },
    Link,
    /// A device, a pipe or a socket.
    Special,
}

/// Something on a [`ServerFolder::walk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Met {
    File {
        size: u64,
        modified_at: Option<i64>,
    },
    Link,
    /// A folder that cannot be read, or lies too deep.
    Closed,
}

#[derive(Debug, Clone)]
pub struct ServerFolder(PathBuf);

impl ServerFolder {
    pub fn new(root: PathBuf) -> Self {
        Self(root)
    }

    fn directory(&self, path: &Path) -> io::Result<OwnedFd> {
        let mut directory = rustix::fs::open(&self.0, OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())?;
        for part in path.components() {
            let Component::Normal(part) = part else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            directory = rustix::fs::openat(&directory, part, flags, Mode::empty())?;
        }
        Ok(directory)
    }

    /// Whether there is a folder at `path` that the server may read.
    pub fn has(&self, path: &Path) -> bool {
        self.directory(path).is_ok()
    }

    /// Opens the file at `path` below the folder.
    pub fn open(&self, path: &Path) -> io::Result<File> {
        let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        // A pipe would block until somebody writes to it.
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(rustix::fs::openat(self.directory(parent)?, name, flags, Mode::empty())?);
        if file.metadata()?.is_file() { Ok(file) } else { Err(io::ErrorKind::InvalidInput.into()) }
    }

    /// What is in the folder at `path`, by name.
    pub fn list(&self, path: &Path) -> io::Result<Vec<Item>> {
        let directory = self.directory(path)?;
        let mut items = Vec::new();
        for entry in Dir::read_from(&directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            // It may be gone since.
            let Ok(stat) = rustix::fs::statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW) else { continue };
            let kind = match FileType::from_raw_mode(stat.st_mode) {
                FileType::Directory => ItemKind::Folder,
                FileType::RegularFile => {
                    ItemKind::File { size: u64::try_from(stat.st_size).unwrap_or(0), modified_at: Some(stat.st_mtime) }
                }
                FileType::Symlink => ItemKind::Link,
                _ => ItemKind::Special,
            };
            items.push(Item { name: OsString::from_vec(name.to_bytes().to_vec()), kind });
        }
        items.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(items)
    }

    /// Calls `visit` with the path of everything below the folder at `from`, until it breaks. Folders that `enters`
    /// refuses are passed over. Blocks.
    pub fn walk(
        &self,
        from: &Path,
        enters: &dyn Fn(&Path) -> bool,
        visit: &mut dyn FnMut(&Path, Met) -> ControlFlow<()>,
    ) -> io::Result<()> {
        let mut folders = vec![(from.to_owned(), 0)];
        while let Some((folder, depth)) = folders.pop() {
            let items = match self.list(&folder) {
                Ok(items) => items,
                Err(error) if depth == 0 => return Err(error),
                Err(_) => {
                    if visit(&folder, Met::Closed).is_break() {
                        return Ok(());
                    }
                    continue;
                }
            };
            let before = folders.len();
            for item in items {
                let path = folder.join(&item.name);
                let met = match item.kind {
                    ItemKind::Folder if !enters(&path) => continue,
                    ItemKind::Folder if depth < MAX_DEPTH => {
                        folders.push((path, depth + 1));
                        continue;
                    }
                    ItemKind::Folder => Met::Closed,
                    ItemKind::File { size, modified_at } => Met::File { size, modified_at },
                    ItemKind::Link => Met::Link,
                    ItemKind::Special => continue,
                };
                if visit(&path, met).is_break() {
                    return Ok(());
                }
            }
            folders[before..].reverse();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::ops::ControlFlow;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    use super::{Met, ServerFolder};

    #[test]
    fn nothing_outside_is_opened() {
        let dir = tempfile::tempdir().expect("a directory");
        let (root, outside) = (dir.path().join("root"), dir.path().join("outside"));
        fs::create_dir_all(root.join("a")).expect("a folder");
        fs::create_dir(&outside).expect("a folder");
        fs::write(root.join("a/photo.jpg"), b"photo").expect("a file");
        fs::write(outside.join("secret.jpg"), b"secret").expect("a file");
        symlink(&outside, root.join("away")).expect("a link");
        symlink(outside.join("secret.jpg"), root.join("a/secret.jpg")).expect("a link");
        let folder = ServerFolder::new(root.clone());

        assert!(folder.open(Path::new("a/photo.jpg")).is_ok());
        for path in ["away/secret.jpg", "a/secret.jpg", "../outside/secret.jpg", "a/../../outside/secret.jpg", "a", ""]
        {
            assert!(folder.open(Path::new(path)).is_err(), "{path}");
        }
        assert!(folder.open(&outside.join("secret.jpg")).is_err(), "an absolute path");
        for path in ["away", "..", "/", "a/.."] {
            assert!(folder.list(Path::new(path)).is_err(), "{path}");
        }

        let mut met = Vec::new();
        folder
            .walk(Path::new(""), &|_| true, &mut |path, item| {
                met.push((path.display().to_string(), matches!(item, Met::File { .. })));
                ControlFlow::Continue(())
            })
            .expect("the walk");
        assert_eq!(met, [("away".into(), false), ("a/photo.jpg".into(), true), ("a/secret.jpg".into(), false)]);
    }

    #[test]
    fn a_pipe_does_not_hold_anything_up() {
        let dir = tempfile::tempdir().expect("a directory");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            dir.path().join("pipe.jpg"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
            0,
        )
        .expect("a pipe");
        let folder = ServerFolder::new(dir.path().to_owned());
        assert!(folder.open(Path::new("pipe.jpg")).is_err());
        folder.walk(Path::new(""), &|_| true, &mut |_, _| panic!("nothing to see")).expect("the walk");
    }
}
