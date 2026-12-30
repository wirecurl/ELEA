//! File operations that also hold on network file systems.
//!
//! NFS has no rename that spares an existing file and may repeat a request whose answer got lost. CIFS may have neither
//! links nor directories that can be synced. NAS systems keep files of their own in every directory they share.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Seek};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use rustix::fs::{Advice, CWD, RenameFlags, renameat_with};
use rustix::io::Errno;

use crate::storage::hash;

/// What the file system does.
trait Volume {
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn link(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
}

struct Real;

impl Volume for Real {
    fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
        Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
    }

    fn link(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::hard_link(from, to)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
}

/// Gives the file at `from` the name `to` in the same file system, unless that is taken: then it fails with
/// `AlreadyExists` and changes nothing. The old name may remain, for the caller to remove. Blocks.
pub fn put_new(from: &Path, to: &Path) -> io::Result<()> {
    put(&Real, from, to)
}

fn put(volume: &impl Volume, from: &Path, to: &Path) -> io::Result<()> {
    match volume.rename_new(from, to) {
        Err(error) if lacks(&error) => {}
        done => return done,
    }
    match volume.link(from, to) {
        // The answer to the first request got lost and the repeated one found the link of the first.
        Err(_) if is_same_file(from, to) => Ok(()),
        // Without links the kernel says that they are not permitted.
        Err(error) if lacks(&error) || error.raw_os_error() == Some(Errno::PERM.raw_os_error()) => {
            in_turn(volume, from, to)
        }
        done => done,
    }
}

/// Looks whether the name is free and then renames. Nobody else writes to a library, as its directory is locked, so
/// threads that wait for each other are enough.
fn in_turn(volume: &impl Volume, from: &Path, to: &Path) -> io::Result<()> {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    if exists(to)? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    match volume.rename(from, to) {
        // As above: the first request had moved it.
        Err(error) if error.kind() == io::ErrorKind::NotFound && exists(to)? && !exists(from)? => Ok(()),
        done => done,
    }
}

fn exists(path: &Path) -> io::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    let id = |path: &Path| std::fs::symlink_metadata(path).map(|file| (file.dev(), file.ino())).ok();
    id(a).is_some_and(|a| Some(a) == id(b))
}

/// Whether the file system does not offer what was asked of it.
fn lacks(error: &io::Error) -> bool {
    let missing = [Errno::INVAL, Errno::NOSYS, Errno::OPNOTSUPP];
    error.raw_os_error().is_some_and(|code| missing.iter().any(|errno| errno.raw_os_error() == code))
}

/// Copies the file at `from` into the empty file `to` and makes it durable, then reads it back, past what the client
/// remembers of it, and fails unless both are the same. Blocks.
pub fn copy(from: &Path, mut to: &File) -> io::Result<()> {
    let mut from = File::open(from)?;
    io::copy(&mut from, &mut to)?;
    to.sync_all()?;
    from.rewind()?;
    to.rewind()?;
    if let Err(error) = rustix::fs::fadvise(to, 0, None, Advice::DontNeed) {
        tracing::debug!(%error, "cannot forget what was written");
    }
    if hash(&mut from)? == hash(&mut to)? {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidData, "the copy is not what was written"))
    }
}

/// Makes a directory's entries durable, so a renamed file survives a power loss. Where directories cannot be synced the
/// server at the other end decides about that. Blocks.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    match File::open(dir)?.sync_all() {
        Err(error) if lacks(&error) => Ok(()),
        done => done,
    }
}

/// Whether a directory entry belongs to the NAS or the file system, such as `@eaDir` and `#recycle` of Synology or what
/// NFS keeps of a deleted file that is still open. Elea neither counts nor touches them.
pub fn is_foreign(name: &OsStr) -> bool {
    let name = name.as_bytes();
    matches!(name.first(), Some(b'@' | b'#')) || name.starts_with(b".nfs") || name == b"lost+found"
}

/// Removes everything in the directory at `dir` but what is foreign, creating it when missing. Blocks.
pub fn empty(dir: &Path) -> io::Result<()> {
    match std::fs::create_dir(dir) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => clear(dir),
    }
}

fn clear(dir: &Path) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !is_foreign(&entry.file_name()) {
            remove(&entry)?;
        }
    }
    Ok(())
}

/// Removes a file, or a directory with all in it but what is foreign. Of a link only the link goes. Blocks.
pub fn remove(entry: &std::fs::DirEntry) -> io::Result<()> {
    if entry.file_type()?.is_dir() { remove_dir(&entry.path()) } else { std::fs::remove_file(entry.path()) }
}

/// Removes a directory with all in it. It stays when it holds something foreign, and only that. Blocks.
pub fn remove_dir(dir: &Path) -> io::Result<()> {
    clear(dir)?;
    match std::fs::remove_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
        done => done,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    use rustix::io::Errno;

    use super::{Real, Volume, copy, empty, put, put_new, remove_dir};

    /// Answers with the errors it was given, after doing the work where that is asked for.
    #[derive(Default)]
    struct Odd {
        rename_new: Option<Errno>,
        link: Option<Errno>,
        /// The request was carried out before its answer got lost.
        answer_lost: bool,
        calls: RefCell<Vec<&'static str>>,
    }

    impl Odd {
        /// NFS: links, but no rename that spares a file.
        fn nfs() -> Self {
            Self { rename_new: Some(Errno::INVAL), ..Self::default() }
        }

        /// CIFS without Unix extensions, or FAT.
        fn without_links() -> Self {
            Self { link: Some(Errno::PERM), ..Self::nfs() }
        }
    }

    impl Volume for Odd {
        fn rename_new(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.calls.borrow_mut().push("rename_new");
            self.rename_new.map_or_else(|| Real.rename_new(from, to), |errno| Err(errno.into()))
        }

        fn link(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.calls.borrow_mut().push("link");
            if let Some(errno) = self.link {
                return Err(errno.into());
            }
            Real.link(from, to)?;
            if self.answer_lost { Real.link(from, to) } else { Ok(()) }
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.calls.borrow_mut().push("rename");
            Real.rename(from, to)?;
            if self.answer_lost { Real.rename(from, to) } else { Ok(()) }
        }
    }

    fn dir() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let (from, to) = (dir.path().join("staged"), dir.path().join("original"));
        fs::write(&from, "new").expect("staged");
        (dir, from, to)
    }

    fn volumes() -> [Odd; 3] {
        [Odd::default(), Odd::nfs(), Odd::without_links()]
    }

    #[test]
    fn gives_a_free_name_whatever_the_file_system_offers() {
        for (volume, calls) in
            volumes().into_iter().zip([&["rename_new"][..], &["rename_new", "link"], &["rename_new", "link", "rename"]])
        {
            let (_dir, from, to) = dir();

            put(&volume, &from, &to).expect("put");

            assert_eq!(fs::read_to_string(&to).expect("read"), "new");
            assert_eq!(*volume.calls.borrow(), calls);
        }
    }

    #[test]
    fn never_replaces_a_file() {
        for volume in volumes() {
            let (_dir, from, to) = dir();
            fs::write(&to, "old").expect("an original");

            let error = put(&volume, &from, &to).expect_err("the name is taken");

            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(&to).expect("read"), "old");
            assert_eq!(fs::read_to_string(&from).expect("read"), "new");
        }
    }

    #[test]
    fn a_repeated_request_that_finds_its_own_work_succeeded() {
        for volume in [Odd::nfs(), Odd::without_links()] {
            let (_dir, from, to) = dir();

            put(&Odd { answer_lost: true, ..volume }, &from, &to).expect("put");

            assert_eq!(fs::read_to_string(&to).expect("read"), "new");
        }
    }

    #[test]
    fn other_failures_are_told_and_leave_the_file() {
        for errno in [Errno::XDEV, Errno::STALE, Errno::IO, Errno::NOTCONN, Errno::NOSPC, Errno::ACCESS] {
            for volume in [Odd { rename_new: Some(errno), ..Odd::default() }, Odd { link: Some(errno), ..Odd::nfs() }] {
                let (_dir, from, to) = dir();

                let error = put(&volume, &from, &to).expect_err("fails");

                assert_eq!(error.raw_os_error(), Some(errno.raw_os_error()));
                assert!(!to.exists());
                assert_eq!(fs::read_to_string(&from).expect("read"), "new");
            }
        }
    }

    #[test]
    fn threads_that_store_the_same_file_do_not_replace_each_other() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let to = dir.path().join("original");

        let stored = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|number| {
                    let (from, to) = (dir.path().join(number.to_string()), to.clone());
                    fs::write(&from, "new").expect("staged");
                    scope.spawn(move || put(&Odd::without_links(), &from, &to).is_ok())
                })
                .collect();
            threads.into_iter().map(|thread| thread.join().expect("no panic")).filter(|&put| put).count()
        });

        assert_eq!(stored, 1);
    }

    #[test]
    fn another_file_system_is_refused() {
        // In memory, while the temporary directory of the tests may be on a disk.
        let Ok(memory) = tempfile::tempdir_in("/dev/shm") else { return };
        let disk = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).expect("a directory on the disk");
        let from = memory.path().join("staged");
        fs::write(&from, "new").expect("staged");

        let error = put_new(&from, &disk.path().join("original")).expect_err("two file systems");

        assert_eq!(error.kind(), io::ErrorKind::CrossesDevices);
    }

    #[test]
    fn a_copy_is_compared_with_what_it_was_made_of() {
        let (_dir, from, to) = dir();
        fs::write(&to, "").expect("an empty file");
        let copy_to = || copy(&from, &fs::File::options().read(true).append(true).open(&to).expect("a file"));

        copy_to().expect("copy");
        assert_eq!(fs::read_to_string(&to).expect("read"), "new");

        // What is written lands behind what is there already.
        assert_eq!(copy_to().expect_err("it is longer").kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn what_the_nas_keeps_is_left_alone() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let import = dir.path().join("import");
        for path in ["@eaDir", "import/@eaDir", "import/nested"] {
            fs::create_dir_all(dir.path().join(path)).expect("directory");
        }
        for path in ["@eaDir/file", "import/@eaDir/file", "import/nested/file", "import/file", ".nfs0001", "half"] {
            fs::write(dir.path().join(path), "x").expect("file");
        }

        remove_dir(&import).expect("remove");
        assert!(import.join("@eaDir/file").exists());
        assert_eq!(fs::read_dir(&import).expect("read").count(), 1);

        empty(dir.path()).expect("empty");
        let mut left: Vec<_> =
            fs::read_dir(dir.path()).expect("read").map(|entry| entry.expect("entry").file_name()).collect();
        left.sort();
        assert_eq!(left, [".nfs0001", "@eaDir", "import"]);
        fs::remove_dir_all(import.join("@eaDir")).expect("by the NAS");
        remove_dir(&import).expect("remove");
        assert!(!import.exists());
        assert_eq!(remove_dir(&import).expect_err("it is gone").kind(), io::ErrorKind::NotFound);
    }
}
