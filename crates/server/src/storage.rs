//! Content-addressed storage of originals: `<root>/originals/<2 hex>/<2 hex>/<sha256>`. The root is the data directory
//! or the one of `ELEA_ORIGINALS_DIR`, and all below lies in one file system, so that a file only changes its name.
//!
//! Bytes are staged in `<root>/tmp/`, hashed while they stream in, `fsync`ed and then renamed into place. The rename
//! never replaces an existing file, so an original, once stored, is never overwritten or modified. Resumable uploads
//! collect their bytes in `<root>/uploads/<id>`, which survives a restart, and are staged from there once complete.
//! The files of an import wait in `<root>/imports/<import>/<file>` until the import is through with them, and what
//! guests send in `<root>/guests/<file>` until the owner of the album decided about it.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use sha2::{Digest, Sha256 as Hasher};
use tempfile::{NamedTempFile, TempPath};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

use crate::originals::files;
use crate::originals::reach::{Aside, Away, Reach};
use crate::space::{self, Space};

const ORIGINALS: &str = "originals";
const TMP: &str = "tmp";
const UPLOADS: &str = "uploads";
const IMPORTS: &str = "imports";
const GUESTS: &str = "guests";
const CHUNK: usize = 256 * 1024;

/// The SHA-256 of a file's bytes, shown and stored as lower-case hex.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256([u8; 32]);

impl Sha256 {
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(Hasher::digest(bytes).into())
    }

    /// The hash of the bytes `hasher` was fed.
    #[must_use]
    pub fn finish(hasher: Hasher) -> Self {
        Self(hasher.finalize().into())
    }
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

/// Parsing accepts exactly 64 lower-case hex digits, the form the database stores.
impl FromStr for Sha256 {
    type Err = InvalidSha256;

    fn from_str(text: &str) -> Result<Self, InvalidSha256> {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Ok(byte - b'0'),
            b'a'..=b'f' => Ok(byte - b'a' + 10),
            _ => Err(InvalidSha256),
        };
        let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
            return Err(InvalidSha256);
        };
        if pairs.len() != 32 {
            return Err(InvalidSha256);
        }
        let mut hash = [0; 32];
        for (out, [high, low]) in hash.iter_mut().zip(pairs) {
            *out = digit(*high)? << 4 | digit(*low)?;
        }
        Ok(Self(hash))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidSha256;

impl fmt::Display for InvalidSha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a lower-case hex SHA-256")
    }
}

impl std::error::Error for InvalidSha256 {}

/// Where originals are kept.
#[derive(Debug, Clone)]
pub struct Storage {
    originals: PathBuf,
    tmp: PathBuf,
    uploads: PathBuf,
    imports: PathBuf,
    guests: PathBuf,
    reach: Reach,
    /// Held to write by whoever deletes originals, to read by whoever adds some, until the database knows them.
    removal: Arc<RwLock<()>>,
    /// Asked while files are staged; missing for commands that only read.
    space: Option<Space>,
}

/// What is wrong with a stored original.
#[derive(Debug)]
pub enum Problem {
    Missing,
    /// The file has a different size.
    Size {
        found: u64,
    },
    /// The file has the right size but different bytes.
    Hash,
    Unreadable(io::Error),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("missing"),
            Self::Size { found } => write!(f, "has the wrong size ({found} bytes)"),
            Self::Hash => f.write_str("has different bytes (wrong SHA-256)"),
            Self::Unreadable(error) => write!(f, "cannot be read: {error}"),
        }
    }
}

/// Bytes written to a temporary file and hashed, not yet stored. Dropping it removes the file.
#[derive(Debug)]
pub struct StagedFile {
    path: Aside<TempPath>,
    sha256: Sha256,
    size: u64,
}

impl StagedFile {
    /// The temporary file, for reading its metadata before it is stored.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn sha256(&self) -> Sha256 {
        self.sha256
    }

    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }
}

/// A stored original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub sha256: Sha256,
    pub size: u64,
    /// The file was new; otherwise the same bytes were stored already and the staged copy was discarded.
    pub created: bool,
}

/// Why staging failed. The temporary file is gone in every case.
#[derive(Debug)]
pub enum StageError {
    /// The input is longer than the limit.
    TooLarge { limit: u64 },
    /// The input would go into the space the database needs.
    Full,
    /// Reading the input or writing the file failed.
    Io(io::Error),
}

impl fmt::Display for StageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { limit } => write!(f, "the file is larger than {limit} bytes"),
            Self::Full => f.write_str("too little space is left"),
            Self::Io(error) => write!(f, "staging the file failed: {error}"),
        }
    }
}

impl std::error::Error for StageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TooLarge { .. } | Self::Full => None,
            Self::Io(error) => Some(error),
        }
    }
}

impl From<io::Error> for StageError {
    fn from(error: io::Error) -> Self {
        if space::ran_out(&error) { Self::Full } else { Self::Io(error) }
    }
}

impl From<Away> for StageError {
    fn from(away: Away) -> Self {
        Self::Io(away.into())
    }
}

impl Storage {
    /// Opens the storage below `root`, which exists, creating its directories, and removes temporary files a crash left
    /// behind. Blocks; call it at start-up, before anything is staged.
    pub fn open(root: &Path) -> io::Result<Self> {
        // The media tools need absolute paths.
        let root = root.canonicalize()?;
        for name in [ORIGINALS, UPLOADS, IMPORTS, GUESTS] {
            create_dir(&root.join(name))?;
        }
        files::empty(&root.join(TMP))?;
        Ok(Self::at(&root))
    }

    /// The storage below `root`, without creating or cleaning anything, for reading it beside a running server.
    #[must_use]
    pub fn at(root: &Path) -> Self {
        Self {
            originals: root.join(ORIGINALS),
            tmp: root.join(TMP),
            uploads: root.join(UPLOADS),
            imports: root.join(IMPORTS),
            guests: root.join(GUESTS),
            reach: Reach::default(),
            removal: Arc::default(),
            space: None,
        }
    }

    /// The same storage in a directory of its own, which `reach` watches.
    #[must_use]
    pub(crate) fn within(self, reach: Reach) -> Self {
        Self { reach, ..self }
    }

    /// Tells whether anything here can be read and written now.
    #[must_use]
    pub(crate) fn reach(&self) -> &Reach {
        &self.reach
    }

    /// Keeps every original where it is until this is dropped.
    pub(crate) async fn keep_all(&self) -> OwnedRwLockReadGuard<()> {
        Arc::clone(&self.removal).read_owned().await
    }

    /// Waits until nobody adds an original, and keeps everybody from it.
    pub(crate) async fn remove_some(&self) -> OwnedRwLockWriteGuard<()> {
        Arc::clone(&self.removal).write_owned().await
    }

    /// The same storage, which stops staging when `space` runs short.
    #[must_use]
    pub(crate) fn watched_by(self, space: Space) -> Self {
        Self { space: Some(space), ..self }
    }

    /// Reads the original with this hash and checks its size and SHA-256. Blocks.
    pub fn check(&self, sha256: Sha256, size: u64) -> Result<(), Problem> {
        let mut file = match File::open(self.original_path(sha256)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Problem::Missing),
            Err(error) => return Err(Problem::Unreadable(error)),
        };
        let found = file.metadata().map_err(Problem::Unreadable)?.len();
        if found != size {
            return Err(Problem::Size { found });
        }
        if hash(&mut file).map_err(Problem::Unreadable)? == sha256 { Ok(()) } else { Err(Problem::Hash) }
    }

    /// Whether the original with this hash is there in its full size; its bytes are not read. Blocks.
    pub fn holds(&self, sha256: Sha256, size: u64) -> io::Result<bool> {
        match std::fs::metadata(self.original_path(sha256)) {
            Ok(found) => Ok(found.is_file() && found.len() == size),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// What of `wanted` comes with an original that is there in its full size.
    pub async fn held<T: Send + 'static>(&self, wanted: Vec<(T, Sha256, u64)>) -> io::Result<Vec<T>> {
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let storage = self.clone();
        let look = tokio::task::spawn_blocking(move || {
            let mut held = Vec::with_capacity(wanted.len());
            for (what, sha256, size) in wanted {
                if storage.holds(sha256, size)? {
                    held.push(what);
                }
            }
            Ok(held)
        });
        self.reach.judging(async { look.await.map_err(io::Error::other)? }).await
    }

    /// The SHA-256 of the file at `path`. Blocks.
    pub fn hash_file(path: &Path) -> io::Result<Sha256> {
        hash(&mut File::open(path)?)
    }

    /// The directories of files that are not in the library yet.
    #[must_use]
    pub fn unfinished_dirs(&self) -> [&Path; 4] {
        [&self.uploads, &self.imports, &self.guests, &self.tmp]
    }

    /// The directory of the originals.
    #[must_use]
    pub fn originals_dir(&self) -> &Path {
        &self.originals
    }

    /// The directories of files that are not in the library yet and must not get lost.
    #[must_use]
    pub fn kept_dirs(&self) -> [&Path; 3] {
        [&self.uploads, &self.imports, &self.guests]
    }

    /// Emptied when the storage is opened.
    #[must_use]
    pub fn tmp_dir(&self) -> &Path {
        &self.tmp
    }

    /// The directories of the files each import collected, named by its id.
    #[must_use]
    pub fn imports_dir(&self) -> &Path {
        &self.imports
    }

    /// Where the bytes of a file of an import collect.
    #[must_use]
    pub fn import_path(&self, import: Uuid, file: Uuid) -> PathBuf {
        self.import_dir(import).join(file.to_string())
    }

    /// The directory of the files `import` collected, named by their ids.
    #[must_use]
    pub fn import_dir(&self, import: Uuid) -> PathBuf {
        self.imports.join(import.to_string())
    }

    /// The directory of the files guests sent.
    #[must_use]
    pub fn guests_dir(&self) -> &Path {
        &self.guests
    }

    /// Where the bytes of a guest's file are.
    #[must_use]
    pub fn guest_path(&self, file: Uuid) -> PathBuf {
        self.guests.join(file.to_string())
    }

    /// Where the bytes of a resumable upload collect.
    #[must_use]
    pub fn upload_path(&self, upload: Uuid) -> PathBuf {
        self.uploads.join(upload.to_string())
    }

    /// Where the original with this hash is (or would be) stored.
    #[must_use]
    pub fn original_path(&self, sha256: Sha256) -> PathBuf {
        let hex = sha256.to_string();
        self.originals.join(&hex[..2]).join(&hex[2..4]).join(hex)
    }

    /// Writes `input` to a temporary file, hashing it on the way, and `fsync`s it. Input longer than `limit` bytes
    /// is rejected as soon as the limit is passed, and any once the space runs short.
    pub async fn stage(&self, input: impl AsyncRead + Unpin, limit: u64) -> Result<StagedFile, StageError> {
        self.reach.using(self.write(input, limit)).await
    }

    async fn write(&self, mut input: impl AsyncRead + Unpin, limit: u64) -> Result<StagedFile, StageError> {
        let tmp = self.tmp.clone();
        let (file, path) = tokio::task::spawn_blocking(move || NamedTempFile::new_in(tmp))
            .await
            .map_err(io::Error::other)??
            .into_parts();
        let path = self.reach.aside(path);
        let mut file = self.reach.aside(tokio::fs::File::from_std(file));
        let mut hasher = Hasher::new();
        let mut size: u64 = 0;
        let mut buffer = vec![0; CHUNK];
        let mut checked_at = 0;
        self.check_space().await?;
        loop {
            let read = input.read(&mut buffer).await?;
            if read == 0 {
                break;
            }
            size += u64::try_from(read).map_err(io::Error::other)?;
            if size > limit {
                return Err(StageError::TooLarge { limit });
            }
            if size - checked_at >= space::RECHECK {
                checked_at = size;
                self.check_space().await?;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read]).await?;
        }
        file.flush().await?;
        file.sync_all().await?;
        Ok(StagedFile { path, sha256: Sha256::finish(hasher), size })
    }

    async fn check_space(&self) -> Result<(), StageError> {
        match &self.space {
            Some(space) => space.check_upload(0).await.map_err(|_| StageError::Full),
            None => Ok(()),
        }
    }

    /// Stages a complete file from elsewhere in the data directory, such as a finished resumable upload, by moving it
    /// and hashing it from the disk. The file is gone from `path` afterwards unless moving it failed.
    pub async fn adopt(&self, path: &Path) -> io::Result<StagedFile> {
        let (source, tmp, reach) = (path.to_owned(), self.tmp.clone(), self.reach.clone());
        self.blocking(move || {
            let staged = NamedTempFile::new_in(tmp)?.into_temp_path();
            std::fs::rename(&source, &staged)?;
            let mut file = File::open(&staged)?;
            let (mut hasher, mut size, mut buffer) = (Hasher::new(), 0, vec![0; CHUNK]);
            loop {
                let read = io::Read::read(&mut file, &mut buffer)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
                size += u64::try_from(read).map_err(io::Error::other)?;
            }
            Ok(StagedFile { path: reach.aside(staged), sha256: Sha256::finish(hasher), size })
        })
        .await
    }

    /// Creates the empty file at `path`, in which the bytes of an upload collect.
    pub async fn begin(&self, path: &Path) -> io::Result<()> {
        let path = path.to_owned();
        self.blocking(move || File::create_new(path).map(drop)).await
    }

    /// Removes a file that is not in the library yet, unless it is gone already.
    pub async fn discard(&self, path: &Path) -> io::Result<()> {
        let path = path.to_owned();
        self.removing(move || std::fs::remove_file(path)).await
    }

    /// Creates the directory for the files of an import.
    pub async fn begin_import(&self, import: Uuid) -> io::Result<()> {
        let dir = self.import_dir(import);
        self.blocking(move || create_dir(&dir)).await
    }

    /// Removes every file of an import.
    pub async fn discard_import(&self, import: Uuid) -> io::Result<()> {
        let dir = self.import_dir(import);
        self.removing(move || files::remove_dir(&dir)).await
    }

    /// A file that is not there is gone only if its directory is.
    async fn removing(&self, remove: impl FnOnce() -> io::Result<()> + Send + 'static) -> io::Result<()> {
        let removal = async {
            match tokio::task::spawn_blocking(remove).await.map_err(io::Error::other)? {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            }
        };
        self.reach.judging(removal).await
    }

    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> io::Result<T> + Send + 'static,
    ) -> io::Result<T> {
        self.reach.using(async { tokio::task::spawn_blocking(work).await.map_err(io::Error::other)? }).await
    }

    /// Stages a complete file from elsewhere in the data directory whose hash and size are known, and leaves it where
    /// it is until the caller removes it. That takes no space, unless the file system has no links.
    pub async fn stage_known(&self, path: &Path, sha256: Sha256, size: u64) -> io::Result<StagedFile> {
        let (source, tmp, reach) = (path.to_owned(), self.tmp.clone(), self.reach.clone());
        self.blocking(move || {
            let linked = tempfile::Builder::new().make_in(&tmp, |path| std::fs::hard_link(&source, path));
            let path = match linked {
                Ok(linked) => linked.into_temp_path(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(error),
                Err(_) => {
                    let mut copy = NamedTempFile::new_in(&tmp)?;
                    // `fs::copy` also sets permissions, which a share may refuse.
                    io::copy(&mut File::open(&source)?, copy.as_file_mut())?;
                    copy.as_file().sync_all()?;
                    copy.into_temp_path()
                }
            };
            Ok(StagedFile { path: reach.aside(path), sha256, size })
        })
        .await
    }

    /// Moves a staged file into place, unless the same bytes are stored already; then the staged file is removed. An
    /// original that was damaged on the disk becomes whole this way. It counts as stored only if the directory of the
    /// originals was there all along, as clients delete their copy then.
    pub async fn place(&self, staged: StagedFile) -> io::Result<Placed> {
        let destination = self.original_path(staged.sha256);
        let originals = self.originals.clone();
        let place = async move {
            tokio::task::spawn_blocking(move || place(&originals, staged, &destination))
                .await
                .map_err(io::Error::other)?
        };
        self.reach.judging(place).await
    }
}

/// Creates a directory, but none above it: where that is missing, a share is not mounted. Blocks.
pub(crate) fn create_dir(dir: &Path) -> io::Result<()> {
    match std::fs::create_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
        done => done,
    }
}

pub(crate) fn hash(file: &mut impl Read) -> io::Result<Sha256> {
    let mut hasher = Hasher::new();
    let mut buffer = vec![0; CHUNK];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(Sha256::finish(hasher)),
            Ok(read) => hasher.update(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn place(originals: &Path, staged: StagedFile, destination: &Path) -> io::Result<Placed> {
    let StagedFile { path, sha256, size } = staged;
    let path = path.into_inner();
    let placed = |created| Placed { sha256, size, created };
    // Both parents are derived from the hash, so they exist exactly when a sibling was stored before.
    let Some((parent, grandparent)) = destination.parent().and_then(|parent| Some((parent, parent.parent()?))) else {
        return Err(io::Error::other("an original's path has no parent"));
    };
    let new_dirs = !parent.is_dir();
    if new_dirs {
        create_dir(grandparent)?;
        create_dir(parent)?;
    }
    if destination.exists() {
        if Storage::hash_file(destination)? == sha256 {
            return Ok(placed(false));
        }
        // A damaged original makes room for the whole one, and stays beside it: no original is ever overwritten.
        let aside = tempfile::Builder::new().prefix(&format!("{sha256}.damaged-")).tempfile_in(parent)?;
        std::fs::rename(destination, aside.into_temp_path().keep().map_err(|error| error.error)?)?;
    }
    match files::put_new(&path, destination) {
        Ok(()) => {}
        // Another upload of the same bytes was faster; its file is identical.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(placed(false)),
        Err(error) => return Err(error),
    }
    files::sync_dir(parent)?;
    if new_dirs {
        files::sync_dir(grandparent)?;
        files::sync_dir(originals)?;
    }
    Ok(placed(true))
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use tokio::io::{AsyncRead, ReadBuf};

    use super::{Problem, Sha256, StageError, Storage};

    fn storage() -> (tempfile::TempDir, Storage) {
        let dir = tempfile::tempdir().expect("temporary directory");
        let storage = Storage::open(dir.path()).expect("open the storage");
        (dir, storage)
    }

    fn tmp_entries(dir: &tempfile::TempDir) -> usize {
        std::fs::read_dir(dir.path().join("tmp")).expect("tmp").count()
    }

    /// Yields `data`, then fails.
    struct Failing<'a>(&'a [u8]);

    impl AsyncRead for Failing<'_> {
        fn poll_read(mut self: Pin<&mut Self>, _: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
            if self.0.is_empty() {
                return Poll::Ready(Err(io::Error::new(io::ErrorKind::ConnectionReset, "client went away")));
            }
            let data = self.0;
            buf.put_slice(data);
            self.0 = &[];
            Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn hashes_print_and_parse_as_lower_case_hex() {
        let hash = Sha256::of(b"abc");
        let hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

        assert_eq!(hash.to_string(), hex);
        assert_eq!(hex.parse(), Ok(hash));
        assert!(hex.to_uppercase().parse::<Sha256>().is_err());
        assert!(hex[..62].parse::<Sha256>().is_err());
        assert!(format!("{hex}00").parse::<Sha256>().is_err());
        assert!(format!("{}g", &hex[..63]).parse::<Sha256>().is_err());
    }

    #[tokio::test]
    async fn stages_hashes_and_places_by_content() {
        let (dir, storage) = storage();
        let data = vec![7_u8; 600 * 1024];

        let staged = storage.stage(data.as_slice(), 1024 * 1024).await.expect("stage");
        assert_eq!((staged.sha256(), staged.size()), (Sha256::of(&data), 600 * 1024));
        assert_eq!(std::fs::read(staged.path()).expect("staged bytes"), data);
        let placed = storage.place(staged).await.expect("place");

        assert!(placed.created);
        let hex = Sha256::of(&data).to_string();
        let path = dir.path().join("originals").join(&hex[..2]).join(&hex[2..4]).join(&hex);
        assert_eq!(storage.original_path(placed.sha256), path);
        assert_eq!(std::fs::read(path).expect("original"), data);
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn keeps_the_stored_file_when_the_same_bytes_arrive_again() {
        let (dir, storage) = storage();
        let first = storage.place(storage.stage(&b"same"[..], 10).await.expect("stage")).await.expect("place");
        let path = storage.original_path(first.sha256);
        let modified = std::fs::metadata(&path).expect("metadata").modified().expect("mtime");

        let second = storage.place(storage.stage(&b"same"[..], 10).await.expect("stage")).await.expect("place");

        assert!(first.created);
        assert!(!second.created);
        assert_eq!(second.sha256, first.sha256);
        assert_eq!(std::fs::metadata(&path).expect("metadata").modified().expect("mtime"), modified);
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn a_damaged_original_becomes_whole_and_is_kept_beside_it() {
        let (dir, storage) = storage();
        let staged = storage.stage(&b"bytes"[..], 10).await.expect("stage");
        let path = storage.original_path(staged.sha256());
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directories");
        std::fs::write(&path, b"already here").expect("damaged file");

        let placed = storage.place(staged).await.expect("place");

        assert!(placed.created);
        assert_eq!(std::fs::read(&path).expect("original"), b"bytes");
        let beside: Vec<_> = std::fs::read_dir(path.parent().expect("parent"))
            .expect("read")
            .map(|entry| entry.expect("entry").path())
            .filter(|other| *other != path)
            .collect();
        assert_eq!(beside.len(), 1);
        assert_eq!(std::fs::read(&beside[0]).expect("damaged"), b"already here");
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn concurrent_uploads_of_the_same_bytes_store_one_file() {
        let (dir, storage) = storage();
        let data = vec![1_u8; 64 * 1024];
        let first = storage.stage(data.as_slice(), u64::MAX).await.expect("stage");
        let second = storage.stage(data.as_slice(), u64::MAX).await.expect("stage");

        let (a, b) = tokio::join!(storage.place(first), storage.place(second));

        let (a, b) = (a.expect("place"), b.expect("place"));
        assert!(a.created != b.created, "exactly one stores the file");
        assert_eq!(std::fs::read(storage.original_path(a.sha256)).expect("original"), data);
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn rejects_input_over_the_limit_and_leaves_no_file() {
        let (dir, storage) = storage();

        let exact = storage.stage(&[0_u8; 10][..], 10).await;
        assert!(exact.is_ok(), "exactly the limit is allowed");
        drop(exact);
        let over = storage.stage(&[0_u8; 11][..], 10).await;

        assert!(matches!(over, Err(StageError::TooLarge { limit: 10 })));
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn a_failing_stream_leaves_no_file() {
        let (dir, storage) = storage();

        let result = storage.stage(Failing(b"partial"), 100).await;

        assert!(matches!(result, Err(StageError::Io(error)) if error.kind() == io::ErrorKind::ConnectionReset));
        assert_eq!(tmp_entries(&dir), 0);
        assert_eq!(std::fs::read_dir(dir.path().join("originals")).expect("originals").count(), 0);
    }

    #[tokio::test]
    async fn adopts_a_file_by_moving_and_hashing_it() {
        let (dir, storage) = storage();
        let upload = uuid::Uuid::now_v7();
        let path = storage.upload_path(upload);
        let data = vec![3_u8; 300 * 1024];
        std::fs::write(&path, &data).expect("upload");

        let staged = storage.adopt(&path).await.expect("adopt");

        assert_eq!((staged.sha256(), staged.size()), (Sha256::of(&data), 300 * 1024));
        assert!(!path.exists());
        assert!(staged.path().starts_with(dir.path().canonicalize().expect("absolute").join("tmp")));
        drop(staged);
        assert_eq!(tmp_entries(&dir), 0);
        assert!(storage.adopt(&path).await.is_err(), "a missing file cannot be adopted");
        assert_eq!(tmp_entries(&dir), 0);
    }

    #[tokio::test]
    async fn opening_keeps_unfinished_uploads() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let storage = Storage::open(dir.path()).expect("open");
        let path = storage.upload_path(uuid::Uuid::now_v7());
        std::fs::write(&path, b"first half").expect("upload");

        Storage::open(dir.path()).expect("open again");

        assert_eq!(std::fs::read(&path).expect("still there"), b"first half");
    }

    #[tokio::test]
    async fn checks_an_original_against_its_size_and_hash() {
        let (_dir, storage) = storage();
        let placed = storage.place(storage.stage(&b"original"[..], 100).await.expect("stage")).await.expect("place");
        let other = Sha256::of(b"never stored");

        assert!(storage.check(placed.sha256, 8).is_ok());
        assert!(matches!(storage.check(placed.sha256, 9), Err(Problem::Size { found: 8 })));
        assert!(matches!(storage.check(other, 8), Err(Problem::Missing)));

        let path = storage.original_path(placed.sha256);
        std::fs::write(&path, b"0riginal").expect("damage");
        assert!(matches!(storage.check(placed.sha256, 8), Err(Problem::Hash)));
    }

    #[test]
    fn an_original_that_is_a_directory_cannot_be_read() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let storage = Storage::at(dir.path());
        let sha256 = Sha256::of(b"x");
        let path = storage.original_path(sha256);
        std::fs::create_dir_all(&path).expect("a directory in its place");
        let size = std::fs::metadata(&path).expect("metadata").len();

        assert!(matches!(storage.check(sha256, size), Err(Problem::Unreadable(_))));
    }

    #[tokio::test]
    async fn opening_removes_what_a_crash_left_in_tmp() {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::create_dir_all(dir.path().join("tmp/work")).expect("leftover directory");
        std::fs::write(dir.path().join("tmp/.tmpabc"), b"half an upload").expect("leftover file");
        std::fs::write(dir.path().join("tmp/work/x"), b"x").expect("leftover nested file");

        Storage::open(dir.path()).expect("open");

        assert_eq!(tmp_entries(&dir), 0);
    }
}
