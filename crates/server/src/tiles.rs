//! The tiles of the map: pictures the server draws from the vector tiles of `OpenFreeMap`, so that browsers and apps
//! never ask a stranger, who would learn with their address which areas a user looks at.
//!
//! The vector tiles come in editions, about one a week. Pictures of two editions do not fit together, so everything
//! kept belongs to one and is only shown while that is the current one, or while nothing newer can be had.

mod cache;
mod source;

use std::collections::HashMap;
use std::hash::Hash;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, SystemTime};

use axum::body::Bytes;
use elea_map::{Artist, BadTile, Block, Style, Tile};
use reqwest::StatusCode;
use tokio::sync::{OwnedMutexGuard, Semaphore};
use tokio::task::JoinError;

use crate::space::Space;
use cache::{Cache, Kept, Key};
use source::{SERVER, Source, unpack};

/// How long an edition is taken for the current one before the server asks again.
const ASK_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// Enough for the places of a household at every zoom level they are looked at.
const CAP_BYTES: u64 = 256 * 1024 * 1024;

static ARTIST: LazyLock<Artist> = LazyLock::new(Artist::new);

/// Why a tile cannot be served.
#[derive(Debug)]
pub enum Failure {
    Network(reqwest::Error),
    Status(StatusCode),
    /// The answer is not a tile of a plausible size.
    NotATile,
    /// The answer does not say where the current vector tiles are.
    NoEdition,
    /// The server failed a moment ago and is not asked again yet.
    Paused,
    Broken(BadTile),
    Drawing(JoinError),
    Io(io::Error),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(error) => write!(f, "the tile server cannot be reached: {error}"),
            Self::Status(status) => write!(f, "the tile server answered with {status}"),
            Self::NotATile => f.write_str("the tile server's answer is not a tile"),
            Self::NoEdition => f.write_str("the tile server does not say where its tiles are"),
            Self::Paused => f.write_str("the tile server failed a moment ago"),
            Self::Broken(error) => write!(f, "the tile server's tile cannot be drawn: {error}"),
            Self::Drawing(error) => write!(f, "drawing a tile failed: {error}"),
            Self::Io(error) => write!(f, "the tile cache failed: {error}"),
        }
    }
}

impl std::error::Error for Failure {}

/// The cached tiles and the way to more.
#[derive(Debug)]
pub struct Tiles {
    cache: Cache,
    source: Source,
    edition: tokio::sync::Mutex<Option<Edition>>,
    /// Drawing keeps a processor busy. Half of them stay free for the rest.
    drawings: Arc<Semaphore>,
    turns: Turns<Work>,
}

#[derive(Debug, Clone)]
struct Edition {
    name: Arc<str>,
    asked: SystemTime,
}

impl Edition {
    fn is_fresh(&self) -> bool {
        self.asked.elapsed().is_ok_and(|age| age < ASK_AFTER)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Work {
    Fetch(Tile),
    Draw(Block, Style),
}

impl Tiles {
    /// Tiles of [`SERVER`], cached in `dir`.
    #[must_use]
    pub fn new(dir: PathBuf, space: Space) -> Self {
        Self::with(dir, space, SERVER.to_owned(), CAP_BYTES)
    }

    /// Tiles of `server`, which ends with a slash, cached in `dir` up to `cap` bytes.
    pub(crate) fn with(dir: PathBuf, space: Space, server: String, cap: u64) -> Self {
        let drawings = (thread::available_parallelism().map_or(1, usize::from) / 2).clamp(1, 4);
        Self {
            cache: Cache::new(dir, space, cap),
            source: Source::new(server),
            edition: tokio::sync::Mutex::default(),
            drawings: Arc::new(Semaphore::new(drawings)),
            turns: Turns::default(),
        }
    }

    /// The tile as a PNG. An older one has to do while the current one cannot be had.
    pub async fn get(&self, tile: Tile, style: Style) -> Result<Bytes, Failure> {
        match self.current(tile, style).await {
            Ok(png) => Ok(png),
            Err(failure) => match self.cache.any(Key::Picture(tile, style)).await? {
                Some(old) => {
                    tracing::warn!(error = %failure, "serving an old map tile");
                    Ok(old.bytes)
                }
                None => Err(failure),
            },
        }
    }

    async fn current(&self, tile: Tile, style: Style) -> Result<Bytes, Failure> {
        let edition = self.edition().await?;
        let key = Key::Picture(tile, style);
        if let Some(kept) = self.cache.of_edition(key, &edition).await? {
            return Ok(kept.bytes);
        }
        let block = Block::of(tile);
        let _turn = self.turns.take(Work::Draw(block, style)).await;
        // Another request may have drawn it while this one waited.
        if let Some(kept) = self.cache.of_edition(key, &edition).await? {
            return Ok(kept.bytes);
        }
        let vector = self.vector_tile(block.vector_tile(), &edition).await?;
        if vector.edition != edition
            && let Some(kept) = self.cache.of_edition(key, &vector.edition).await?
        {
            return Ok(kept.bytes);
        }
        let drawn = self.draw(block, style, vector.bytes).await;
        if let Err(Failure::NotATile | Failure::Broken(_)) = drawn {
            self.cache.forget(Key::Vector(block.vector_tile())).await;
        }
        let pictures = drawn?;
        let wanted = pictures.iter().find(|(key, _)| *key == Key::Picture(tile, style)).map(|(_, png)| png.clone());
        self.cache.keep(&vector.edition, pictures).await;
        // A block is drawn with all of its tiles.
        wanted.ok_or(Failure::NotATile)
    }

    /// The name of the current edition, asked for once a day.
    async fn edition(&self) -> Result<Arc<str>, Failure> {
        let mut edition = self.edition.lock().await;
        if edition.is_none() {
            *edition = self.cache.edition().await?.map(|(name, asked)| Edition { name, asked });
        }
        match &*edition {
            Some(known) if known.is_fresh() || self.source.is_failing() => return Ok(Arc::clone(&known.name)),
            // Those who waited for the lock would otherwise wait for one timeout after the other.
            None if self.source.is_failing() => return Err(Failure::Paused),
            _ => {}
        }
        match (self.source.edition().await, &*edition) {
            (Ok(name), _) => {
                self.cache.keep_edition(&name).await;
                *edition = Some(Edition { name: Arc::clone(&name), asked: SystemTime::now() });
                Ok(name)
            }
            (Err(failure), Some(known)) => {
                tracing::warn!(error = %failure, "cannot ask for the current edition of the map");
                Ok(Arc::clone(&known.name))
            }
            (Err(failure), None) => Err(failure),
        }
    }

    /// The vector tile as the server packed it, of an older edition if the current one cannot be had.
    async fn vector_tile(&self, tile: Tile, edition: &Arc<str>) -> Result<Kept, Failure> {
        let key = Key::Vector(tile);
        let _turn = self.turns.take(Work::Fetch(tile)).await;
        let old = match self.cache.any(key).await? {
            Some(kept) if kept.edition == *edition || self.source.is_failing() => return Ok(kept),
            old => old,
        };
        match (self.source.tile(edition, tile).await, old) {
            (Ok(bytes), _) => {
                self.cache.keep(edition, vec![(key, bytes.clone())]).await;
                Ok(Kept { bytes, edition: Arc::clone(edition) })
            }
            (Err(failure), Some(old)) => {
                tracing::warn!(error = %failure, "drawing the map from an old vector tile");
                Ok(old)
            }
            (Err(failure), None) => Err(failure),
        }
    }

    async fn draw(&self, block: Block, style: Style, packed: Bytes) -> Result<Vec<(Key, Bytes)>, Failure> {
        // Closed never: the semaphore lives as long as `self`.
        let permit =
            Arc::clone(&self.drawings).acquire_owned().await.map_err(|error| Failure::Io(io::Error::other(error)))?;
        let drawn = tokio::task::spawn_blocking(move || {
            // Kept to the end of the work, which goes on when nobody waits for it any more.
            let _permit = permit;
            let bytes = unpack(&packed).ok_or(Failure::NotATile)?;
            ARTIST.draw(block, style, &bytes).map_err(Failure::Broken)
        });
        let tiles = drawn.await.map_err(Failure::Drawing)??;
        Ok(tiles.into_iter().map(|(tile, png)| (Key::Picture(tile, style), Bytes::from(png))).collect())
    }
}

/// Lets only one at a time do the same work, so that the others find it done.
#[derive(Debug)]
struct Turns<K>(Mutex<HashMap<K, Weak<tokio::sync::Mutex<()>>>>);

impl<K> Default for Turns<K> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: Eq + Hash> Turns<K> {
    async fn take(&self, work: K) -> OwnedMutexGuard<()> {
        let turn = {
            let mut turns = lock(&self.0);
            turns.retain(|_, turn| turn.strong_count() > 0);
            let known = turns.get(&work).and_then(Weak::upgrade);
            known.unwrap_or_else(|| {
                let turn = Arc::default();
                turns.insert(work, Arc::downgrade(&turn));
                turn
            })
        };
        turn.lock_owned().await
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
