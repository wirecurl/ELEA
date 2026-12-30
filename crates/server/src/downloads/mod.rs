//! Downloads of several assets as one ZIP archive. A download is asked for first, which checks the assets and keeps
//! them for a while under an id; fetching that id streams the archive as it is written, without a copy on disk.

use std::collections::{HashMap, HashSet};
use std::io::{self, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use futures_util::stream;
use rusqlite::Connection;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::Credential;
use crate::db;
use crate::db::assets::ShownOriginal;
use crate::derived::Derived;
use crate::error::Error;
use crate::export::names::{self, Name};
use crate::jobs::{CopyPart, CutVideo, Job};
use crate::originals::reach::{Aside, Away, Reach};
use crate::state::AppState;
use crate::storage::{Sha256, Storage};
use zip::{Archive, DosTime, Entry};

pub mod zip;

/// The most bytes of originals in one download, so a selection cannot keep the server reading for hours.
pub const MAX_BYTES: u64 = 32 << 30;
/// How long a download can be fetched after it was asked for.
const LIFETIME: Duration = Duration::from_secs(10 * 60);
const DOWNLOADS_PER_USER: usize = 16;
const STREAMS_PER_USER: usize = 4;
const CHUNK: usize = 256 * 1024;

/// The downloads users asked for and the archives being streamed.
#[derive(Debug, Default)]
pub struct Downloads(Arc<Mutex<Open>>);

#[derive(Debug, Default)]
struct Open {
    downloads: HashMap<Uuid, Download>,
    streams: HashMap<Uuid, usize>,
}

#[derive(Debug)]
struct Download {
    user: Uuid,
    assets: Vec<Uuid>,
    expires: Instant,
}

impl Downloads {
    /// Keeps `assets` for `user` under a new id; `None` when the user has too many downloads waiting.
    pub fn create(&self, user: Uuid, assets: Vec<Uuid>) -> Option<Uuid> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        open.downloads.retain(|_, download| download.expires > now);
        if open.downloads.values().filter(|download| download.user == user).count() >= DOWNLOADS_PER_USER {
            return None;
        }
        let id = Uuid::now_v7();
        open.downloads.insert(id, Download { user, assets, expires: now + LIFETIME });
        Some(id)
    }

    /// The assets of download `id`, when it belongs to `user` and has not run out.
    pub fn assets(&self, user: Uuid, id: Uuid) -> Option<Vec<Uuid>> {
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.downloads
            .get(&id)
            .filter(|download| download.user == user && download.expires > Instant::now())
            .map(|download| download.assets.clone())
    }

    /// A place for one more archive of `user` to stream, until dropped; `None` when the user streams too many.
    fn stream(&self, user: Uuid) -> Option<Streaming> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.streams.entry(user).or_default();
        if *count >= STREAMS_PER_USER {
            return None;
        }
        *count += 1;
        Some(Streaming { open: Arc::clone(&self.0), user })
    }
}

#[derive(Debug)]
struct Streaming {
    open: Arc<Mutex<Open>>,
    user: Uuid,
}

impl Drop for Streaming {
    fn drop(&mut self) {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.streams.get_mut(&self.user) {
            *count -= 1;
            if *count == 0 {
                open.streams.remove(&self.user);
            }
        }
    }
}

/// A file of an archive and where its bytes are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub source: Source,
    pub entry: Entry,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// An original, or a file the server made, such as an edited photo in full size.
    Stored {
        path: PathBuf,
        sha256: Sha256,
    },
    Text(Bytes),
}

impl File {
    pub fn text(name: String, text: String, modified: DosTime) -> Self {
        // A `usize` always fits in a `u64` on the platforms the server builds for.
        let entry = Entry { name, size: text.len() as u64, modified };
        Self { source: Source::Text(Bytes::from(text)), entry }
    }
}

/// An archive to stream.
#[derive(Debug, Default)]
pub struct Contents {
    pub files: Vec<File>,
    /// The first and last byte to send; all of them without.
    pub range: Option<(u64, u64)>,
    pub checksums: Checksums,
    /// An empty file that is created once the last byte was sent.
    pub mark: Option<PathBuf>,
    /// The directory of files that go once nobody holds it.
    pub held: Option<Arc<TempDir>>,
}

impl Contents {
    /// The length of the whole archive.
    pub fn length(&self) -> u64 {
        let entries: Vec<Entry> = self.files.iter().map(|file| file.entry.clone()).collect();
        zip::length(&entries)
    }
}

/// The CRC-32 checksums of stored files that were read before. With them a download that broke off goes on without
/// reading everything before that point again.
#[derive(Debug, Default)]
pub struct Checksums {
    known: HashMap<Sha256, u32>,
    /// Where they are kept, one a line.
    kept_in: Option<PathBuf>,
}

impl Checksums {
    /// Those kept in the file at `path`, which gets new ones added. Blocks.
    pub fn kept_in(path: PathBuf) -> io::Result<Self> {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        // A line that a crash cut short is no checksum.
        let line = |line: &str| {
            let (sha256, crc) = line.split_once(' ')?;
            (crc.len() == 8).then_some((sha256.parse().ok()?, u32::from_str_radix(crc, 16).ok()?))
        };
        Ok(Self { known: text.lines().filter_map(line).collect(), kept_in: Some(path) })
    }

    async fn add(&mut self, sha256: Sha256, crc: u32) {
        self.known.insert(sha256, crc);
        let Some(path) = &self.kept_in else { return };
        let line = format!("{sha256} {crc:08x}\n");
        let added = async {
            let mut file = tokio::fs::OpenOptions::new().create(true).append(true).open(path).await?;
            file.write_all(line.as_bytes()).await?;
            file.flush().await
        };
        // The export may have been deleted meanwhile; the checksum only saves time.
        if let Err(error) = added.await {
            tracing::debug!(%error, "a checksum was not kept");
        }
    }
}

/// What an archive of some assets holds.
#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<File>,
    /// The assets the user does not see.
    pub hidden: Vec<Uuid>,
    /// What the server has to make for the parts of trimmed videos, if it can.
    pub to_make: Vec<Job>,
}

/// The files for `assets` that `user` sees, in that order, with names unique regardless of case. An edited photo is
/// given as edited and a trimmed video as the part it shows, or as their files are when those are not made.
pub fn files(
    conn: &Connection,
    storage: &Storage,
    derived: &Derived,
    user: Uuid,
    assets: &[Uuid],
) -> rusqlite::Result<Listing> {
    let mut listing = Listing::default();
    let mut taken = HashSet::new();
    for &asset in assets {
        let shown =
            if db::assets::is_visible(conn, user, asset)? { db::assets::shown_original(conn, asset)? } else { None };
        let Some(shown) = shown else {
            listing.hidden.push(asset);
            continue;
        };
        let edited = db::edits::rendering(conn, asset)?
            .map(|drawn| (derived.edited_path(asset, drawn.id, None), drawn.sha256, drawn.size))
            .filter(|(path, ..)| path.is_file());
        let mut name = name(asset, &shown);
        let (path, sha256, size) = if let Some((part, path)) = part(conn, derived, asset, &mut listing.to_make)? {
            name = part.named(name.stem);
            path
        } else if let Some(edited) = edited {
            name = Name { extension: Some("jpg".to_owned()), ..name }.tagged("edited");
            edited
        } else {
            (storage.original_path(shown.sha256), shown.sha256, shown.size)
        };
        let entry = Entry { name: name.unique(&mut taken), size, modified: DosTime::from_local(shown.captured_local) };
        listing.files.push(File { source: Source::Stored { path, sha256 }, entry });
    }
    Ok(listing)
}

type Stored = (PathBuf, Sha256, u64);

/// The file a download of the trimmed video holds, or what there is to do for it in `to_make`.
fn part(
    conn: &Connection,
    derived: &Derived,
    asset: Uuid,
    to_make: &mut Vec<Job>,
) -> rusqlite::Result<Option<(db::trims::Download, Stored)>> {
    if db::trims::current(conn, asset)?.is_none() {
        return Ok(None);
    }
    let Some(part) = db::trims::download(conn, asset)? else {
        to_make.push(Job::CutVideo(CutVideo { asset }));
        return Ok(None);
    };
    let path = part.path(derived, asset);
    let Ok(metadata) = path.metadata() else {
        to_make.push(Job::CopyPart(CopyPart { asset }));
        return Ok(None);
    };
    // Another file never gets the same path, so that tells it from others as its hash would.
    let identity = Sha256::of(path.as_os_str().as_encoded_bytes());
    Ok(Some((part, (path, identity, metadata.len()))))
}

/// The name the asset arrived with and the extension of the file it shows: `IMG_0001.jpg` for the edited JPEG of
/// `IMG_0001.HEIC`.
pub fn name(asset: Uuid, shown: &ShownOriginal) -> Name {
    let own = shown.filename.as_deref().and_then(names::sanitize);
    let arrived = shown.primary_filename.as_deref().and_then(names::sanitize);
    let stem = arrived.or_else(|| own.clone()).map_or_else(|| asset.to_string(), |name| name.stem);
    let extension =
        own.and_then(|name| name.extension).unwrap_or_else(|| names::extension_for(shown.mime_type.as_deref()));
    Name { stem, extension: Some(extension) }
}

/// Refuses `files` when they hold more than [`MAX_BYTES`].
pub fn check_size(files: &[File]) -> Result<(), Error> {
    let total = files.iter().map(|file| file.entry.size).fold(0u64, u64::saturating_add);
    if total > MAX_BYTES {
        return Err(Error::bad_request("download_too_large", "the download holds more than 32 GiB"));
    }
    Ok(())
}

/// Whether some of `files` lie with the originals.
pub fn needs_originals(storage: &Storage, files: &[File]) -> bool {
    files
        .iter()
        .any(|file| matches!(&file.source, Source::Stored { path, .. } if path.starts_with(storage.originals_dir())))
}

/// The bytes of an archive that `contents` asks for, streamed for as long as `credential` stays signed in.
pub async fn archive(state: &AppState, user: Uuid, credential: Credential, contents: Contents) -> Result<Body, Error> {
    let needs_originals = needs_originals(state.storage(), &contents.files);
    if needs_originals {
        state.storage().reach().visit().await?;
    }
    let streaming = state.downloads().stream(user).ok_or_else(|| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_downloads", "too many downloads are running")
    })?;
    let (sender, receiver) = mpsc::channel(4);
    let state = state.clone();
    tokio::spawn(async move {
        let _streaming = streaming;
        let ended = tokio::select! {
            written = write(contents, state.storage().reach(), &sender) => written,
            () = state.storage().reach().gone(), if needs_originals => Err(Stop::Failed(Away.into())),
            () = state.stopped() => Err(Stop::Failed(io::Error::other("the server stops"))),
            () = signed_out(&state, credential) => Err(Stop::Failed(io::Error::other("signed out"))),
        };
        if let Err(Stop::Failed(error)) = ended {
            tracing::warn!(%error, "a download ends early");
            // Ending the body with an error aborts the response, so the client does not take it as complete.
            let _ = sender.send(Err(error)).await;
        }
    });
    let chunks = stream::unfold(receiver, |mut receiver| async move { Some((receiver.recv().await?, receiver)) });
    Ok(Body::from_stream(chunks))
}

enum Stop {
    /// The client went away.
    Gone,
    Failed(io::Error),
}

type Sender = mpsc::Sender<io::Result<Bytes>>;

async fn write(contents: Contents, reach: &Reach, sender: &Sender) -> Result<(), Stop> {
    let length = contents.length();
    let Contents { files, range, mut checksums, mark, held: _held } = contents;
    let (first, last) = range.unwrap_or((0, u64::MAX));
    let mut out = Output { sender, at: 0, first, last };
    let mut archive = Archive::default();
    let mut unread = false;
    for file in &files {
        out.put(archive.begin(&file.entry)).await?;
        let crc = match &file.source {
            Source::Text(text) => {
                out.put(text.clone()).await?;
                crc32fast::hash(text)
            }
            Source::Stored { path, sha256 } => {
                let known = checksums.known.get(sha256).copied();
                if known.is_none() && out.at + file.entry.size + zip::MAX_DESCRIPTOR <= first {
                    // The client has it already. Its checksum comes at the very end, which does not keep it waiting now.
                    unread = true;
                    out.at += file.entry.size;
                    0
                } else {
                    match (known, copy(file, reach.aside(open(path).await?), known.is_some(), &mut out).await?) {
                        (Some(crc), _) => crc,
                        (None, Some(crc)) => {
                            checksums.add(*sha256, crc).await;
                            crc
                        }
                        (None, None) => return Ok(()),
                    }
                }
            }
        };
        out.put(archive.finish(&file.entry, crc)).await?;
        if out.is_done() {
            return Ok(());
        }
    }
    let end = if unread { end(&files, reach, &mut checksums).await? } else { archive.end() };
    out.put(end).await?;
    if last >= length - 1
        && let Some(mark) = mark
        && let Err(error) = tokio::fs::write(mark, b"").await
    {
        tracing::debug!(%error, "a download was not marked");
    }
    Ok(())
}

async fn open(path: &Path) -> Result<tokio::fs::File, Stop> {
    tokio::fs::File::open(path).await.map_err(Stop::Failed)
}

/// Sends what the output wants of the file `stored` and returns its CRC-32, `None` when it stopped before the end. With
/// `skip`, what comes before the wanted bytes is not read, and the checksum means nothing.
async fn copy(
    file: &File,
    mut stored: Aside<tokio::fs::File>,
    skip: bool,
    out: &mut Output<'_>,
) -> Result<Option<u32>, Stop> {
    let mut left = file.entry.size;
    if skip {
        let before = out.first.saturating_sub(out.at).min(left);
        stored.seek(SeekFrom::Start(before)).await.map_err(Stop::Failed)?;
        out.at += before;
        left -= before;
    }
    let mut crc = crc32fast::Hasher::new();
    loop {
        let mut chunk = vec![0; CHUNK];
        let read = stored.read(&mut chunk).await.map_err(Stop::Failed)?;
        if read == 0 {
            break;
        }
        chunk.truncate(read);
        left = u64::try_from(read).ok().and_then(|read| left.checked_sub(read)).ok_or_else(|| changed(file))?;
        crc.update(&chunk);
        out.put(chunk).await?;
        if out.is_done() && left > 0 {
            return Ok(None);
        }
    }
    if left > 0 {
        return Err(changed(file));
    }
    Ok(Some(crc.finalize()))
}

/// The end of the archive of `files`, for which those whose checksum is not known yet are read.
async fn end(files: &[File], reach: &Reach, checksums: &mut Checksums) -> Result<Vec<u8>, Stop> {
    let mut archive = Archive::default();
    for file in files {
        archive.begin(&file.entry);
        let crc = match &file.source {
            Source::Text(text) => crc32fast::hash(text),
            Source::Stored { path, sha256 } => {
                if let Some(crc) = checksums.known.get(sha256) {
                    *crc
                } else {
                    let crc = checksum(file, reach.aside(open(path).await?)).await?;
                    checksums.add(*sha256, crc).await;
                    crc
                }
            }
        };
        archive.finish(&file.entry, crc);
    }
    Ok(archive.end())
}

/// The CRC-32 of the file `stored`.
async fn checksum(file: &File, stored: Aside<tokio::fs::File>) -> Result<u32, Stop> {
    let (sender, _) = mpsc::channel(1);
    let mut nowhere = Output { sender: &sender, at: 0, first: u64::MAX, last: u64::MAX };
    copy(file, stored, false, &mut nowhere).await?.ok_or_else(|| changed(file))
}

/// Sends the bytes of an archive from `first` to `last` and drops the others.
struct Output<'a> {
    sender: &'a Sender,
    /// Where in the archive the next bytes belong.
    at: u64,
    first: u64,
    last: u64,
}

impl Output<'_> {
    async fn put(&mut self, bytes: impl Into<Bytes>) -> Result<(), Stop> {
        let mut bytes = bytes.into();
        let start = self.at;
        // A `usize` always fits in a `u64` on the platforms the server builds for.
        self.at += bytes.len() as u64;
        if self.at <= self.first || start > self.last {
            return Ok(());
        }
        let within = |position: u64| usize::try_from(position - start).unwrap_or(usize::MAX);
        if self.at - 1 > self.last {
            bytes.truncate(within(self.last + 1));
        }
        if start < self.first {
            bytes = bytes.split_off(within(self.first));
        }
        self.sender.send(Ok(bytes)).await.map_err(|_| Stop::Gone)
    }

    fn is_done(&self) -> bool {
        self.at > self.last
    }
}

fn changed(file: &File) -> Stop {
    Stop::Failed(io::Error::other(format!("a file does not have its recorded size: {}", file.entry.name)))
}

/// Completes once `credential` is signed out or its user disabled.
async fn signed_out(state: &AppState, credential: Credential) {
    // Checking once after subscribing also catches a sign-out that came before this task ran, which the
    // subscription alone never reports.
    let mut sign_outs = state.sign_outs();
    loop {
        let now = db::now();
        let live = state.store().read(move |conn| Ok::<_, Error>(credential.is_live(conn, now)?)).await;
        match live {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => tracing::warn!(%error, "could not check whether a download may go on"),
        }
        if sign_outs.changed().await.is_err() {
            break;
        }
    }
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use uuid::Uuid;

    use super::{DOWNLOADS_PER_USER, Downloads, LIFETIME, STREAMS_PER_USER, signed_out};
    use crate::auth::Credential;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn a_stream_notices_a_sign_out_that_came_before_it_watched() {
        let app = TestApp::new();
        app.state().signed_out();

        let watched =
            tokio::time::timeout(Duration::from_secs(10), signed_out(app.state(), Credential::Session(Uuid::now_v7())))
                .await;

        assert!(watched.is_ok(), "the ended session stops the stream");
    }

    #[tokio::test(start_paused = true)]
    async fn a_download_is_kept_for_its_user_until_it_runs_out() {
        let downloads = Downloads::default();
        let (anna, ben, asset) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let id = downloads.create(anna, vec![asset]).expect("a download");

        assert_eq!(downloads.assets(anna, id), Some(vec![asset]));
        assert_eq!(downloads.assets(ben, id), None);
        assert_eq!(downloads.assets(anna, Uuid::now_v7()), None);
        tokio::time::advance(LIFETIME).await;
        assert_eq!(downloads.assets(anna, id), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_user_has_a_limited_number_of_downloads_waiting() {
        let downloads = Downloads::default();
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        for _ in 0..DOWNLOADS_PER_USER {
            downloads.create(anna, vec![Uuid::now_v7()]).expect("a download");
        }

        assert_eq!(downloads.create(anna, vec![Uuid::now_v7()]), None);
        assert!(downloads.create(ben, vec![Uuid::now_v7()]).is_some(), "other users are not affected");
        tokio::time::advance(LIFETIME).await;
        assert!(downloads.create(anna, vec![Uuid::now_v7()]).is_some(), "downloads that ran out are let go");
    }

    #[test]
    fn a_user_streams_a_limited_number_of_archives_at_once() {
        let downloads = Downloads::default();
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut streams: Vec<_> = (0..STREAMS_PER_USER).map(|_| downloads.stream(anna).expect("a stream")).collect();

        assert!(downloads.stream(anna).is_none());
        assert!(downloads.stream(ben).is_some());
        streams.pop();
        assert!(downloads.stream(anna).is_some(), "a finished stream makes room");
        drop(streams);
        assert!(downloads.0.lock().expect("unpoisoned").streams.is_empty());
    }
}
