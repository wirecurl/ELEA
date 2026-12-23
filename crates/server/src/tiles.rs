//! Map tiles of OpenStreetMap, fetched by the server and kept in the derived directory, so browsers never ask the tile
//! server themselves and tell it, with their address, which areas a user looks at.
//!
//! A tile is fresh for [`FRESH_FOR`] after it was fetched, the minimum the tile server's usage policy asks for, and is
//! then revalidated with `If-Modified-Since`. When the tile server cannot be reached, a stale copy is served. The tiles
//! together take at most [`CAP_BYTES`]; beyond that, the least recently served go first.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use axum::body::Bytes;
use reqwest::{StatusCode, header, redirect};
use tokio::sync::{OnceCell, Semaphore};
use uuid::Uuid;

use crate::space::Space;

/// The tile server, with `{z}/{x}/{y}.png` below it.
pub const TILE_SERVER: &str = "https://tile.openstreetmap.org/";
/// The highest zoom level the tile server renders.
pub const MAX_ZOOM: u8 = 19;
const FRESH_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// About ten thousand tiles: the places of a household at every zoom level they are looked at.
const CAP_BYTES: u64 = 256 * 1024 * 1024;
/// Eviction makes this much room at once, so not every new tile evicts one.
const EVICT_TO_PERCENT: u64 = 75;
/// Far above any tile, which is a 256 x 256 PNG.
const MOST_TILE_BYTES: usize = 1024 * 1024;
/// The fetches to the tile server at a time, however many browsers ask.
const FETCHES_AT_ONCE: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(10);
const TMP_DIR: &str = "tmp";

/// A tile of the Web Mercator grid: at zoom level `z` there are 2^z by 2^z of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Tile {
    z: u8,
    x: u32,
    y: u32,
}

impl Tile {
    /// The tile, when it exists at that zoom level.
    #[must_use]
    pub fn new(z: u8, x: u32, y: u32) -> Option<Self> {
        let size = 1u32 << z.min(MAX_ZOOM);
        (z <= MAX_ZOOM && x < size && y < size).then_some(Self { z, x, y })
    }

    fn relative_path(self) -> PathBuf {
        PathBuf::from(self.z.to_string()).join(self.x.to_string()).join(format!("{}.png", self.y))
    }
}

/// Why a tile cannot be served.
#[derive(Debug)]
pub enum Failure {
    Network(reqwest::Error),
    Status(StatusCode),
    /// The answer is not a PNG of a plausible size.
    NotATile,
    Io(io::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(error) => write!(f, "the tile server cannot be reached: {error}"),
            Self::Status(status) => write!(f, "the tile server answered with {status}"),
            Self::NotATile => f.write_str("the tile server's answer is not a tile"),
            Self::Io(error) => write!(f, "the tile cache failed: {error}"),
        }
    }
}

impl std::error::Error for Failure {}

/// The cached tiles and the way to fetch more.
#[derive(Debug)]
pub struct Tiles {
    dir: PathBuf,
    space: Space,
    upstream: String,
    cap: u64,
    client: reqwest::Client,
    fetches: Semaphore,
    /// Read from the directory on first use, so start-up does not wait for a walk of it.
    index: OnceCell<Mutex<Index>>,
}

#[derive(Debug, Default)]
struct Index {
    entries: HashMap<Tile, Entry>,
    total: u64,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    bytes: u64,
    served: SystemTime,
}

impl Index {
    fn insert(&mut self, tile: Tile, entry: Entry) {
        if let Some(old) = self.entries.insert(tile, entry) {
            self.total -= old.bytes;
        }
        self.total += entry.bytes;
    }

    /// Forgets the least recently served tiles other than `keep` until the rest fit well within `cap`, and returns
    /// them.
    fn evict(&mut self, cap: u64, keep: Tile) -> Vec<Tile> {
        if self.total <= cap {
            return Vec::new();
        }
        let target = cap / 100 * EVICT_TO_PERCENT;
        let mut oldest: Vec<(Tile, Entry)> =
            self.entries.iter().filter(|(tile, _)| **tile != keep).map(|(tile, entry)| (*tile, *entry)).collect();
        oldest.sort_unstable_by_key(|(_, entry)| entry.served);
        let mut evicted = Vec::new();
        for (tile, entry) in oldest {
            if self.total <= target {
                break;
            }
            self.entries.remove(&tile);
            self.total -= entry.bytes;
            evicted.push(tile);
        }
        evicted
    }
}

/// A copy of a tile on disk.
struct Copy {
    bytes: Bytes,
    fetched: SystemTime,
}

impl Tiles {
    /// Tiles of [`TILE_SERVER`], cached in `dir`.
    #[must_use]
    pub fn new(dir: PathBuf, space: Space) -> Self {
        Self::with(dir, space, TILE_SERVER.to_owned(), CAP_BYTES)
    }

    /// Tiles of `upstream`, which ends with a slash, cached in `dir` up to `cap` bytes.
    pub(crate) fn with(dir: PathBuf, space: Space, upstream: String, cap: u64) -> Self {
        let client = reqwest::Client::builder()
            .no_proxy()
            .https_only(upstream.starts_with("https:"))
            .redirect(redirect::Policy::none())
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            // The usage policy asks for a name of the app that is the same across releases but for the version.
            .user_agent(format!("{}/{} (self-hosted photo library)", crate::DISPLAY_NAME, env!("CARGO_PKG_VERSION")))
            .build()
            // Fails only when TLS cannot be set up, as without a crypto provider; the server is useless without it.
            .unwrap_or_else(|error| panic!("cannot set up the HTTP client for map tiles: {error}"));
        Self { dir, space, upstream, cap, client, fetches: Semaphore::new(FETCHES_AT_ONCE), index: OnceCell::new() }
    }

    /// The tile as a PNG, from the cache while it is fresh.
    pub async fn get(&self, tile: Tile) -> Result<Bytes, Failure> {
        let index = self.index().await?;
        let path = self.dir.join(tile.relative_path());
        let copy = match read(&path).await.map_err(Failure::Io)? {
            Some(copy) if is_fresh(&copy) => copy,
            _ => {
                // Closed never: the semaphore lives as long as `self`.
                let _permit = self.fetches.acquire().await.map_err(|error| Failure::Io(io::Error::other(error)))?;
                // Another request may have fetched it while this one waited.
                match read(&path).await.map_err(Failure::Io)? {
                    Some(copy) if is_fresh(&copy) => copy,
                    stale => self.refresh(tile, &path, stale, index).await?,
                }
            }
        };
        if let Some(entry) = lock(index).entries.get_mut(&tile) {
            entry.served = SystemTime::now();
        }
        Ok(copy.bytes)
    }

    /// Fetches the tile, or revalidates the stale `copy`; when the tile server fails, the stale copy will do.
    async fn refresh(
        &self,
        tile: Tile,
        path: &Path,
        stale: Option<Copy>,
        index: &Mutex<Index>,
    ) -> Result<Copy, Failure> {
        match self.fetch(tile, stale.as_ref().map(|copy| copy.fetched)).await {
            Ok(Some(bytes)) => {
                if self.space.fits_derived(0).await {
                    self.store(tile, path, &bytes, index).await.map_err(Failure::Io)?;
                }
                Ok(Copy { bytes, fetched: SystemTime::now() })
            }
            Ok(None) => {
                let Some(stale) = stale else { return Err(Failure::Status(StatusCode::NOT_MODIFIED)) };
                renew(path).await.map_err(Failure::Io)?;
                Ok(Copy { fetched: SystemTime::now(), ..stale })
            }
            Err(failure) => match stale {
                Some(stale) => {
                    tracing::warn!(error = %failure, "serving a stale map tile");
                    Ok(stale)
                }
                None => Err(failure),
            },
        }
    }

    /// The tile from the tile server, or `None` when it did not change since `since`.
    async fn fetch(&self, tile: Tile, since: Option<SystemTime>) -> Result<Option<Bytes>, Failure> {
        let url = format!("{}{}/{}/{}.png", self.upstream, tile.z, tile.x, tile.y);
        let mut request = self.client.get(url);
        if let Some(date) = since.and_then(http_date) {
            request = request.header(header::IF_MODIFIED_SINCE, date);
        }
        let mut response = request.send().await.map_err(Failure::Network)?;
        match response.status() {
            StatusCode::OK => {}
            StatusCode::NOT_MODIFIED if since.is_some() => return Ok(None),
            status => return Err(Failure::Status(status)),
        }
        let is_png = response.headers().get(header::CONTENT_TYPE).is_some_and(|value| value == "image/png");
        let too_long = |length: u64| usize::try_from(length).map_or(true, |length| length > MOST_TILE_BYTES);
        if !is_png || response.content_length().is_some_and(too_long) {
            return Err(Failure::NotATile);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(Failure::Network)? {
            if body.len() + chunk.len() > MOST_TILE_BYTES {
                return Err(Failure::NotATile);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Some(Bytes::from(body)))
    }

    /// Writes the tile into place and makes room for it.
    async fn store(&self, tile: Tile, path: &Path, bytes: &Bytes, index: &Mutex<Index>) -> io::Result<()> {
        let tmp_dir = self.dir.join(TMP_DIR);
        // Gone when the derived directory was deleted while the server runs.
        tokio::fs::create_dir_all(&tmp_dir).await?;
        let tmp = tmp_dir.join(Uuid::now_v7().to_string());
        tokio::fs::write(&tmp, bytes).await?;
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if let Err(error) = tokio::fs::rename(&tmp, path).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(error);
        }
        let evicted = {
            let mut index = lock(index);
            index.insert(tile, Entry { bytes: len(bytes), served: SystemTime::now() });
            index.evict(self.cap, tile)
        };
        for tile in evicted {
            match tokio::fs::remove_file(self.dir.join(tile.relative_path())).await {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    tracing::warn!(%error, "cannot remove an evicted map tile");
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn index(&self) -> Result<&Mutex<Index>, Failure> {
        self.index
            .get_or_try_init(|| async {
                let dir = self.dir.clone();
                let scanned = tokio::task::spawn_blocking(move || scan(&dir)).await.map_err(io::Error::other)?;
                scanned.map(Mutex::new)
            })
            .await
            .map_err(Failure::Io)
    }
}

/// Walks the cache: every tile with its size, served when it was last fetched. Empties the directory of temporary
/// files, which an interrupted write leaves behind.
fn scan(dir: &Path) -> io::Result<Index> {
    let tmp = dir.join(TMP_DIR);
    match std::fs::remove_dir_all(&tmp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::create_dir_all(&tmp)?;
    let mut index = Index::default();
    for (z, z_dir) in numbered(dir)? {
        for (x, x_dir) in numbered(&z_dir)? {
            for entry in std::fs::read_dir(&x_dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let y = name.to_str().and_then(|name| name.strip_suffix(".png")).and_then(|y| y.parse().ok());
                let tile = u8::try_from(z).ok().zip(y).and_then(|(z, y)| Tile::new(z, x, y));
                let metadata = entry.metadata()?;
                if let (Some(tile), true) = (tile, metadata.is_file()) {
                    index.insert(tile, Entry { bytes: metadata.len(), served: metadata.modified()? });
                }
            }
        }
    }
    Ok(index)
}

/// The subdirectories of `dir` named by a number.
fn numbered(dir: &Path) -> io::Result<Vec<(u32, PathBuf)>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if let (Some(number), true) =
            (entry.file_name().to_str().and_then(|name| name.parse().ok()), entry.file_type()?.is_dir())
        {
            found.push((number, entry.path()));
        }
    }
    Ok(found)
}

async fn read(path: &Path) -> io::Result<Option<Copy>> {
    let metadata = match tokio::fs::metadata(path).await {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    match tokio::fs::read(path).await {
        Ok(bytes) => Ok(Some(Copy { bytes: Bytes::from(bytes), fetched: metadata.modified()? })),
        // Evicted in between.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Marks the copy as fetched now: the tile server confirmed it.
async fn renew(path: &Path) -> io::Result<()> {
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || {
        std::fs::File::options().append(true).open(&path)?.set_modified(SystemTime::now())
    })
    .await
    .map_err(io::Error::other)?
}

fn is_fresh(copy: &Copy) -> bool {
    copy.fetched.elapsed().is_ok_and(|age| age < FRESH_FOR)
}

fn http_date(time: SystemTime) -> Option<String> {
    let timestamp = jiff::Timestamp::try_from(time).ok()?;
    Some(timestamp.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
}

fn len(bytes: &Bytes) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
}

fn lock(index: &Mutex<Index>) -> std::sync::MutexGuard<'_, Index> {
    index.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{Tile, scan};

    #[test]
    fn a_tile_lies_within_the_grid_of_its_zoom_level() {
        assert!(Tile::new(0, 0, 0).is_some());
        assert!(Tile::new(19, 524_287, 524_287).is_some());
        assert!(Tile::new(0, 1, 0).is_none());
        assert!(Tile::new(3, 0, 8).is_none());
        assert!(Tile::new(20, 0, 0).is_none());
        assert!(Tile::new(u8::MAX, 0, 0).is_none());
    }

    #[test]
    fn finds_the_cached_tiles_and_clears_what_an_interrupted_write_left() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let write = |relative: &str, bytes: usize| {
            let path = dir.path().join(relative);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(&path, vec![0; bytes]).expect("file");
            path
        };
        let old = write("3/2/1.png", 10);
        std::fs::File::options()
            .append(true)
            .open(&old)
            .and_then(|file| file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)))
            .expect("time");
        write("3/2/2.png", 20);
        write("3/2/9.png", 40);
        write("3/2/notes.txt", 80);
        write("x/2/1.png", 160);
        let tmp = write("tmp/0193", 320);

        let index = scan(dir.path()).expect("scanned");

        assert_eq!(index.total, 30);
        assert_eq!(index.entries.len(), 2);
        let served = index.entries.get(&Tile::new(3, 2, 1).expect("tile")).map(|entry| entry.served);
        assert_eq!(served, Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)));
        assert!(!tmp.exists());
        assert!(dir.path().join("tmp").is_dir());
        assert_eq!(scan(&dir.path().join("missing")).map(|index| index.total).ok(), Some(0));
    }
}
