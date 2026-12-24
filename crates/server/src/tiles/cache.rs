//! Vector tiles and drawn pictures in the derived directory. Together they take at most a set size; beyond that, those
//! least recently used go first.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use axum::body::Bytes;
use elea_map::{EDITION, Language, Look, Style, Tile};
use tokio::sync::OnceCell;
use uuid::Uuid;

use super::lock;
use super::source::is_edition;
use crate::space::Space;

/// Eviction makes this much room at once, so not every new tile evicts one.
const EVICT_TO_PERCENT: u64 = 75;
/// A directory for each edition, with one for the vector tiles and one for each style.
const PLANET_DIR: &str = "planet";
/// Holds the name of the current edition and was written when the server asked for it.
const EDITION_FILE: &str = "edition";
const TMP_DIR: &str = "tmp";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Vector(Tile),
    Picture(Tile, Style),
}

impl Key {
    fn path(self, edition: &str) -> PathBuf {
        let (kind, Tile { z, x, y }) = match self {
            Self::Vector(tile) => (Kind::Vector, tile),
            Self::Picture(tile, style) => (Kind::Picture(style), tile),
        };
        let file = format!("{y}.{}", kind.ending());
        PathBuf::from(PLANET_DIR).join(edition).join(kind.dir()).join(z.to_string()).join(x.to_string()).join(file)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Vector,
    Picture(Style),
}

impl Kind {
    fn all() -> impl Iterator<Item = Self> {
        let pictures = [Look::Light, Look::Dark].into_iter().flat_map(|look| {
            [Language::German, Language::English].into_iter().flat_map(move |language| {
                [false, true].map(|is_double| Self::Picture(Style { look, language, is_double }))
            })
        });
        std::iter::once(Self::Vector).chain(pictures)
    }

    fn dir(self) -> String {
        let Self::Picture(Style { look, language, is_double }) = self else { return "vector".to_owned() };
        let look = match look {
            Look::Light => "light",
            Look::Dark => "dark",
        };
        let language = match language {
            Language::German => "de",
            Language::English => "en",
        };
        // Pictures drawn by another release may look different.
        format!("{EDITION}-{look}-{language}-{}", if is_double { 2 } else { 1 })
    }

    fn ending(self) -> &'static str {
        match self {
            Self::Vector => "mvt",
            Self::Picture(_) => "png",
        }
    }

    fn key(self, tile: Tile) -> Key {
        match self {
            Self::Vector => Key::Vector(tile),
            Self::Picture(style) => Key::Picture(tile, style),
        }
    }
}

/// What the cache holds for a key.
#[derive(Debug)]
pub struct Kept {
    pub bytes: Bytes,
    pub edition: Arc<str>,
}

#[derive(Debug)]
pub struct Cache {
    dir: PathBuf,
    space: Space,
    cap: u64,
    /// Read from the directory on first use, so start-up does not wait for a walk of it.
    index: OnceCell<Mutex<Index>>,
}

#[derive(Debug, Default)]
struct Index {
    entries: HashMap<Key, Entry>,
    total: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    edition: Arc<str>,
    bytes: u64,
    used: SystemTime,
}

impl Index {
    /// Puts the entry in place of an older one, of which it returns the edition.
    fn insert(&mut self, key: Key, entry: Entry) -> Option<Arc<str>> {
        self.total += entry.bytes;
        let old = self.entries.insert(key, entry)?;
        self.total -= old.bytes;
        Some(old.edition)
    }

    fn remove(&mut self, key: Key) -> Option<Entry> {
        let entry = self.entries.remove(&key)?;
        self.total -= entry.bytes;
        Some(entry)
    }

    /// Forgets what was least recently used until the rest fits well within `cap`, and returns its paths.
    fn evict(&mut self, cap: u64) -> Vec<PathBuf> {
        if self.total <= cap {
            return Vec::new();
        }
        let target = cap / 100 * EVICT_TO_PERCENT;
        let mut oldest: Vec<_> = self.entries.iter().map(|(key, entry)| (entry.used, *key)).collect();
        oldest.sort_unstable_by_key(|(used, _)| *used);
        let mut evicted = Vec::new();
        for (_, key) in oldest {
            if self.total <= target {
                break;
            }
            evicted.extend(self.remove(key).map(|entry| key.path(&entry.edition)));
        }
        evicted
    }
}

impl Cache {
    pub fn new(dir: PathBuf, space: Space, cap: u64) -> Self {
        Self { dir, space, cap, index: OnceCell::new() }
    }

    /// What is kept for the key, of whichever edition.
    pub async fn any(&self, key: Key) -> io::Result<Option<Kept>> {
        let index = self.index().await?;
        let Some(edition) = lock(index).entries.get_mut(&key).map(|entry| {
            entry.used = SystemTime::now();
            Arc::clone(&entry.edition)
        }) else {
            return Ok(None);
        };
        match tokio::fs::read(self.dir.join(key.path(&edition))).await {
            Ok(bytes) => Ok(Some(Kept { bytes: Bytes::from(bytes), edition })),
            // Evicted in between, or deleted by hand.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let mut index = lock(index);
                if index.entries.get(&key).is_some_and(|entry| entry.edition == edition) {
                    index.remove(key);
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// What is kept for the key if it is of this edition.
    pub async fn of_edition(&self, key: Key, edition: &str) -> io::Result<Option<Kept>> {
        let is_kept = lock(self.index().await?).entries.get(&key).is_some_and(|entry| &*entry.edition == edition);
        if is_kept { self.any(key).await } else { Ok(None) }
    }

    /// Keeps these and makes room for them. What cannot be kept is only made again next time, so that is no failure.
    pub async fn keep(&self, edition: &Arc<str>, tiles: Vec<(Key, Bytes)>) {
        if !self.space.fits_derived(0).await {
            return;
        }
        if let Err(error) = self.store(edition, tiles).await {
            tracing::warn!(%error, "cannot keep a map tile");
        }
    }

    async fn store(&self, edition: &Arc<str>, tiles: Vec<(Key, Bytes)>) -> io::Result<()> {
        let index = self.index().await?;
        for (key, bytes) in tiles {
            self.write(&key.path(edition), &bytes).await?;
            let entry = Entry {
                edition: Arc::clone(edition),
                bytes: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                used: SystemTime::now(),
            };
            let replaced = lock(index).insert(key, entry);
            if let Some(old) = replaced.filter(|old| old != edition) {
                self.delete(&key.path(&old)).await;
            }
        }
        let evicted = lock(index).evict(self.cap);
        for path in evicted {
            self.delete(&path).await;
        }
        Ok(())
    }

    pub async fn forget(&self, key: Key) {
        let Ok(index) = self.index().await else { return };
        let removed = lock(index).remove(key);
        if let Some(entry) = removed {
            self.delete(&key.path(&entry.edition)).await;
        }
    }

    /// The current edition as it was last kept, and when.
    pub async fn edition(&self) -> io::Result<Option<(Arc<str>, SystemTime)>> {
        self.index().await?;
        let path = self.dir.join(EDITION_FILE);
        let read = async {
            let name = tokio::fs::read_to_string(&path).await?;
            let asked = tokio::fs::metadata(&path).await?.modified()?;
            io::Result::Ok((name, asked))
        };
        match read.await {
            Ok((name, asked)) => Ok(is_edition(&name).then(|| (name.into(), asked))),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidData) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub async fn keep_edition(&self, name: &str) {
        if let Err(error) = self.write(Path::new(EDITION_FILE), name.as_bytes()).await {
            tracing::warn!(%error, "cannot keep the edition of the map");
        }
    }

    /// Writes a file into place.
    async fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let tmp_dir = self.dir.join(TMP_DIR);
        // Gone when the derived directory was deleted while the server runs.
        tokio::fs::create_dir_all(&tmp_dir).await?;
        let tmp = tmp_dir.join(Uuid::now_v7().to_string());
        tokio::fs::write(&tmp, bytes).await?;
        let path = self.dir.join(path);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        if let Err(error) = tokio::fs::rename(&tmp, path).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(error);
        }
        Ok(())
    }

    /// Deletes a file and the directories it leaves empty.
    async fn delete(&self, path: &Path) {
        match tokio::fs::remove_file(self.dir.join(path)).await {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(%error, "cannot remove a map tile");
            }
            _ => {}
        }
        for parent in path.ancestors().skip(1).take_while(|parent| *parent != Path::new(PLANET_DIR)) {
            // Fails where something is left.
            if tokio::fs::remove_dir(self.dir.join(parent)).await.is_err() {
                break;
            }
        }
    }

    async fn index(&self) -> io::Result<&Mutex<Index>> {
        self.index
            .get_or_try_init(|| async {
                let dir = self.dir.clone();
                tokio::task::spawn_blocking(move || scan(&dir)).await.map_err(io::Error::other)?.map(Mutex::new)
            })
            .await
    }
}

/// Walks the cache: every tile with its size, used when it was last written. Deletes what is not of this cache, such as
/// what an interrupted write left, pictures as another release drew them or tiles as earlier ones kept them.
fn scan(dir: &Path) -> io::Result<Index> {
    std::fs::create_dir_all(dir.join(PLANET_DIR))?;
    for (name, path) in children(dir)? {
        if name != PLANET_DIR && name != EDITION_FILE {
            remove(&path)?;
        }
    }
    let kinds: HashMap<String, Kind> = Kind::all().map(|kind| (kind.dir(), kind)).collect();
    let mut index = Index::default();
    for (edition, edition_dir) in children(&dir.join(PLANET_DIR))? {
        if !is_edition(&edition) || !edition_dir.is_dir() {
            remove(&edition_dir)?;
            continue;
        }
        let edition: Arc<str> = edition.into();
        for (name, kind_dir) in children(&edition_dir)? {
            match kinds.get(&name) {
                Some(kind) => scan_kind(&mut index, dir, &edition, *kind, &kind_dir)?,
                None => remove(&kind_dir)?,
            }
        }
    }
    Ok(index)
}

fn scan_kind(index: &mut Index, dir: &Path, edition: &Arc<str>, kind: Kind, kind_dir: &Path) -> io::Result<()> {
    for (z, z_dir) in children(kind_dir)? {
        for (x, x_dir) in children(&z_dir)? {
            for (file, path) in children(&x_dir)? {
                let y = file.strip_suffix(kind.ending()).and_then(|y| y.strip_suffix('.'));
                let tile = z.parse().ok().zip(x.parse().ok()).zip(y.and_then(|y| y.parse().ok()));
                let key = tile.and_then(|((z, x), y)| Tile::new(z, x, y)).map(|tile| kind.key(tile));
                let Some(key) = key.filter(|key| dir.join(key.path(edition)) == path) else {
                    remove(&path)?;
                    continue;
                };
                let metadata = std::fs::metadata(&path)?;
                let entry = Entry { edition: Arc::clone(edition), bytes: metadata.len(), used: metadata.modified()? };
                // An interrupted write may have left the tile in two editions.
                match index.entries.get(&key).cloned() {
                    Some(kept) if kept.used >= entry.used => remove(&path)?,
                    Some(old) => {
                        index.insert(key, entry);
                        remove(&dir.join(key.path(&old.edition)))?;
                    }
                    None => {
                        index.insert(key, entry);
                    }
                }
            }
        }
    }
    Ok(())
}

/// What is in a directory by name, nothing if it is a file.
fn children(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    entries.map(|entry| entry.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path()))).collect()
}

fn remove(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use elea_map::{EDITION, Language, Look, Style, Tile};

    use super::{Key, Kind, scan};

    const LIGHT: Style = Style { look: Look::Light, language: Language::German, is_double: false };

    fn write(dir: &Path, relative: &str, bytes: usize, second: u64) -> std::path::PathBuf {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(&path, vec![0; bytes]).expect("file");
        let file = std::fs::File::options().append(true).open(&path).expect("open");
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(second)).expect("time");
        path
    }

    #[test]
    fn every_kind_has_a_directory_of_its_own() {
        let dirs: std::collections::HashSet<_> = Kind::all().map(Kind::dir).collect();

        assert_eq!(dirs.len(), 9);
        assert!(dirs.contains(&format!("{EDITION}-dark-en-2")));
    }

    #[test]
    fn finds_what_is_cached_and_deletes_the_rest() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let light = format!("planet/new/{EDITION}-light-de-1");
        let kept = [
            write(dir.path(), "edition", 3, 1),
            write(dir.path(), "planet/new/vector/3/2/1.mvt", 10, 5),
            write(dir.path(), &format!("{light}/3/2/1.png"), 20, 6),
            write(dir.path(), "planet/old/vector/3/2/2.mvt", 40, 2),
        ];
        let deleted = [
            write(dir.path(), "3/2/1.png", 80, 9),
            write(dir.path(), "tmp/0193", 80, 9),
            write(dir.path(), "planet/not an edition/vector/3/2/1.mvt", 80, 9),
            write(dir.path(), "planet/file", 80, 9),
            write(dir.path(), "planet/new/0-light-de-1/3/2/1.png", 80, 9),
            write(dir.path(), "planet/old/vector/3/2/1.mvt", 80, 4),
            write(dir.path(), "planet/new/vector/3/2/9.mvt", 80, 9),
            write(dir.path(), "planet/new/vector/3/2/01.mvt", 80, 9),
            write(dir.path(), "planet/new/vector/3/2/3.png", 80, 9),
        ];

        let index = scan(dir.path()).expect("scanned");

        assert_eq!((index.total, index.entries.len()), (70, 3));
        let tile = |y| Tile::new(3, 2, y).expect("tile");
        let entry = |key| index.entries.get(&key).map(|entry| (&*entry.edition, entry.used));
        let at = |second| SystemTime::UNIX_EPOCH + Duration::from_secs(second);
        assert_eq!(entry(Key::Vector(tile(1))), Some(("new", at(5))));
        assert_eq!(entry(Key::Vector(tile(2))), Some(("old", at(2))));
        assert_eq!(entry(Key::Picture(tile(1), LIGHT)), Some(("new", at(6))));
        assert!(kept.iter().all(|path| path.exists()));
        assert!(deleted.iter().all(|path| !path.exists()));
        assert_eq!(scan(&dir.path().join("missing")).map(|index| index.total).ok(), Some(0));
    }
}
