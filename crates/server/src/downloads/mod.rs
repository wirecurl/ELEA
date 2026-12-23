//! Downloads of several assets as one ZIP archive. A download is asked for first, which checks the assets and keeps
//! them for a while under an id; fetching that id streams the archive as it is written, without a copy on disk.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use futures_util::stream;
use rusqlite::Connection;
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth::Credential;
use crate::db;
use crate::db::assets::ShownOriginal;
use crate::derived::Derived;
use crate::error::Error;
use crate::export::names::{self, Name};
use crate::state::AppState;
use crate::storage::Sha256;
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
    source: Source,
    entry: Entry,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Source {
    Original(Sha256),
    /// An edited photo in full size.
    Edited(PathBuf),
}

/// The files for `assets` that `user` sees, in that order, with names unique regardless of case, and the assets the
/// user does not see. An edited photo is given as edited, or as its file is when that picture is not drawn.
pub fn files(
    conn: &Connection,
    derived: &Derived,
    user: Uuid,
    assets: &[Uuid],
) -> rusqlite::Result<(Vec<File>, Vec<Uuid>)> {
    let mut files = Vec::with_capacity(assets.len());
    let mut hidden = Vec::new();
    let mut taken = HashSet::new();
    for &asset in assets {
        let shown =
            if db::assets::is_visible(conn, user, asset)? { db::assets::shown_original(conn, asset)? } else { None };
        let Some(shown) = shown else {
            hidden.push(asset);
            continue;
        };
        let edited = db::edits::rendering(conn, asset)?
            .map(|drawn| (derived.edited_path(asset, drawn.id, None), drawn.size))
            .filter(|(path, _)| path.is_file());
        let mut name = name(asset, &shown);
        let (source, size) = match edited {
            Some((path, size)) => {
                name = Name { extension: Some("jpg".to_owned()), ..name }.tagged("edited");
                (Source::Edited(path), size)
            }
            None => (Source::Original(shown.sha256), shown.size),
        };
        let mut n = 1;
        let name = loop {
            let candidate = name.numbered(n);
            if taken.insert(candidate.to_lowercase()) {
                break candidate;
            }
            n += 1;
        };
        let entry = Entry { name, size, modified: DosTime::from_local(shown.captured_local) };
        files.push(File { source, entry });
    }
    Ok((files, hidden))
}

/// The name the asset arrived with and the extension of the file it shows: `IMG_0001.jpg` for the edited JPEG of
/// `IMG_0001.HEIC`.
fn name(asset: Uuid, shown: &ShownOriginal) -> Name {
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

/// The archive of `files` as a body of known length, streamed for as long as `credential` stays signed in.
pub fn archive(state: &AppState, user: Uuid, credential: Credential, files: Vec<File>) -> Result<(Body, u64), Error> {
    let streaming = state.downloads().stream(user).ok_or_else(|| {
        Error::client(StatusCode::TOO_MANY_REQUESTS, "too_many_downloads", "too many downloads are running")
    })?;
    let entries: Vec<Entry> = files.iter().map(|file| file.entry.clone()).collect();
    let length = zip::length(&entries);
    let (sender, receiver) = mpsc::channel(4);
    let state = state.clone();
    tokio::spawn(async move {
        let _streaming = streaming;
        let ended = tokio::select! {
            written = write(&state, &files, &sender) => written,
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
    Ok((Body::from_stream(chunks), length))
}

enum Stop {
    /// The client went away.
    Gone,
    Failed(io::Error),
}

type Sender = mpsc::Sender<io::Result<Bytes>>;

async fn write(state: &AppState, files: &[File], sender: &Sender) -> Result<(), Stop> {
    let mut archive = Archive::default();
    for file in files {
        send(sender, archive.begin(&file.entry)).await?;
        let path = match &file.source {
            Source::Original(sha256) => state.storage().original_path(*sha256),
            Source::Edited(path) => path.clone(),
        };
        let mut original = tokio::fs::File::open(&path).await.map_err(Stop::Failed)?;
        let mut crc = crc32fast::Hasher::new();
        let mut left = file.entry.size;
        loop {
            let mut chunk = vec![0; CHUNK];
            let read = original.read(&mut chunk).await.map_err(Stop::Failed)?;
            if read == 0 {
                break;
            }
            chunk.truncate(read);
            left = u64::try_from(read).ok().and_then(|read| left.checked_sub(read)).ok_or_else(|| changed(file))?;
            crc.update(&chunk);
            send(sender, chunk).await?;
        }
        if left > 0 {
            return Err(changed(file));
        }
        send(sender, archive.finish(&file.entry, crc.finalize())).await?;
    }
    send(sender, archive.end()).await
}

fn changed(file: &File) -> Stop {
    Stop::Failed(io::Error::other(format!("{:?} does not have its recorded size", file.source)))
}

async fn send(sender: &Sender, bytes: Vec<u8>) -> Result<(), Stop> {
    sender.send(Ok(Bytes::from(bytes))).await.map_err(|_| Stop::Gone)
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
