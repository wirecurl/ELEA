//! Tries out on a directory what the server does with originals, for whoever sets up a network share.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;

use super::files;

/// Enough that the bytes do not travel in the same request as the name.
const SIZE: usize = 4 << 20;

/// Writes, renames, links, reads and deletes test files in a directory of its own below `dir`, and passes what it finds
/// to `tell`. Fails when the server cannot keep originals there. Blocks.
pub fn check(dir: &Path, tell: &mut dyn FnMut(&str)) -> io::Result<()> {
    let during = |what: &str, error: io::Error| io::Error::new(error.kind(), format!("{what}: {error}"));
    let place = tempfile::Builder::new()
        .prefix(".elea-check-")
        .tempdir_in(dir)
        .map_err(|error| during("creating a directory", error))?;
    let (first, second) = (place.path().join("first"), place.path().join("second"));
    let bytes: Vec<u8> = (0..=u8::MAX).cycle().take(SIZE).collect();
    let write = |path: &Path| -> io::Result<()> {
        let mut file = File::options().read(true).write(true).create_new(true).open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        let mut found = Vec::with_capacity(SIZE);
        file.rewind()?;
        file.read_to_end(&mut found)?;
        if found == bytes { Ok(()) } else { Err(io::Error::other("other bytes came back")) }
    };
    write(&first).and_then(|()| write(&second)).map_err(|error| during("writing a file and reading it", error))?;
    tell("files can be written, made durable and read");

    match files::put_new(&first, &second) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(during("giving a file a name that is taken", error)),
        Ok(()) => return Err(io::Error::other("a file was overwritten by another that got its name")),
    }
    let (free, linked) = (place.path().join("free"), place.path().join("linked"));
    files::put_new(&first, &free).map_err(|error| during("giving a file a new name", error))?;
    tell("a file gets a new name, and none that is taken");
    match std::fs::hard_link(&second, &linked) {
        Ok(()) => tell("a file can have two names"),
        Err(_) => tell("a file cannot have two names, so some steps copy it; everything works"),
    }
    files::sync_dir(place.path()).map_err(|error| during("making names durable", error))?;
    place.close().map_err(|error| during("deleting the files", error))?;
    tell("files can be deleted");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::os::unix::fs::PermissionsExt;

    use super::check;

    #[test]
    fn finds_nothing_wrong_with_a_local_disk_and_leaves_nothing() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let mut lines = Vec::new();

        check(dir.path(), &mut |line| lines.push(line.to_owned())).expect("a usable directory");

        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(std::fs::read_dir(dir.path()).expect("read").count(), 0);
    }

    #[test]
    fn says_what_fails() {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).expect("read only");

        let error = check(dir.path(), &mut |_| {}).expect_err("nobody can write there");

        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(error.to_string().starts_with("creating a directory: "), "{error}");
    }
}
