//! One server or restore at a time per data directory, through an advisory lock on `<data>/elea.lock`.

use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

const FILE: &str = "elea.lock";

/// Holds the data directory until dropped. The kernel releases the lock when the process ends, however it ends.
#[derive(Debug)]
pub struct DataLock {
    _file: File,
}

#[derive(Debug)]
pub enum LockError {
    /// A server or a restore is using the directory.
    Held,
    Io(io::Error),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Held => f.write_str("a server or a restore is using the data directory; stop it first"),
            Self::Io(error) => write!(f, "cannot lock the data directory: {error}"),
        }
    }
}

impl std::error::Error for LockError {}

/// Takes the data directory's lock, or fails at once when it is held.
pub fn lock(data_dir: &Path) -> Result<DataLock, LockError> {
    let file =
        OpenOptions::new().create(true).truncate(false).write(true).open(data_dir.join(FILE)).map_err(LockError::Io)?;
    match file.try_lock() {
        Ok(()) => Ok(DataLock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(LockError::Held),
        Err(TryLockError::Error(error)) => Err(LockError::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::{LockError, lock};

    #[test]
    fn one_holder_at_a_time() {
        let dir = tempfile::tempdir().expect("temporary directory");

        let held = lock(dir.path()).expect("lock");
        assert!(matches!(lock(dir.path()), Err(LockError::Held)));
        drop(held);
        // A process forked by a parallel test shares the lock until it execs, so it may outlive the drop briefly.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while matches!(lock(dir.path()), Err(LockError::Held)) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(lock(dir.path()).is_ok());
    }

    #[test]
    fn a_missing_directory_is_an_error() {
        let dir = tempfile::tempdir().expect("temporary directory");

        assert!(matches!(lock(&dir.path().join("missing")), Err(LockError::Io(_))));
    }
}
