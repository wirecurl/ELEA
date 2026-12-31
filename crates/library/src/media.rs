use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use base64ct::{Base64, Encoding};
use elea_editing::{Image, raster, scaled};
use elea_protocol::FacePlace;
use image::imageops::FilterType;
use image::{DynamicImage, ImageReader};

use crate::error::{Error, Result};
use crate::map::Tile;

/// What a cached file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaKind {
    Thumbnail,
    Preview,
    /// The preview of a photo without its edit in Display P3, where sRGB has not all its colours.
    WidePreview,
    /// The light on the sensor behind a photo with a RAW, in codes that are no colours.
    Light,
    /// How the picture of the camera comes from that light, as JSON. Without it the light is not all there.
    Rendering,
    /// Of what the user sees through an album alone, apart so that it goes when they do not any more.
    SeenThumbnail,
    SeenPreview,
    /// A file as it was uploaded.
    Original,
    /// A photo in full size, in what this computer can read, named by the asset. The version tells which file it is of.
    Full,
    Face,
    /// A user's profile picture.
    Picture,
    /// The table of an imported look, named by its SHA-256, so it never changes.
    Look,
    /// Where the server found the subject of a photo, named by the asset. The version is the start of its SHA-256.
    Subject,
}

impl MediaKind {
    const ALL: [Self; 13] = [
        Self::Thumbnail,
        Self::Preview,
        Self::WidePreview,
        Self::Light,
        Self::Rendering,
        Self::SeenThumbnail,
        Self::SeenPreview,
        Self::Original,
        Self::Full,
        Self::Face,
        Self::Picture,
        Self::Look,
        Self::Subject,
    ];

    /// Those that show what is in the library or in an album.
    pub const OF_ASSETS: [Self; 11] = [
        Self::Thumbnail,
        Self::Preview,
        Self::WidePreview,
        Self::Light,
        Self::Rendering,
        Self::SeenThumbnail,
        Self::SeenPreview,
        Self::Original,
        Self::Full,
        Self::Face,
        Self::Subject,
    ];

    fn directory(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumbnails",
            Self::Preview => "previews",
            Self::WidePreview => "wide-previews",
            Self::Light => "light",
            Self::Rendering => "renderings",
            Self::SeenThumbnail => "album-thumbnails",
            Self::SeenPreview => "album-previews",
            Self::Original => "originals",
            Self::Full => "full",
            Self::Face => "faces",
            Self::Picture => "pictures",
            Self::Look => "looks",
            Self::Subject => "subjects",
        }
    }

    fn is_name(self, id: &str) -> bool {
        match self {
            Self::Look => id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit()),
            _ => elea_immich::is_id(id),
        }
    }
}

/// Where the tiles of the map are.
const TILES: &str = "tiles";

/// Files the server rendered, kept on disk up to a size limit. The least recently used files are
/// removed first; a file's modification time records its last use, that of a tile when it was fetched. Maps of subjects
/// stay, as no edit with one, which may have yet to be sent, can be shown without it. They take a few kilobytes each.
#[derive(Debug)]
pub(crate) struct MediaCache {
    root: PathBuf,
    limit: u64,
    used: AtomicU64,
    evicting: AtomicBool,
    /// Numbers the temporary files of writes, which may run at once for the same file.
    writes: AtomicU64,
}

/// Reading a file refreshes its time only when it is older than this, to keep reads cheap.
const TOUCH_AFTER: Duration = Duration::from_secs(24 * 3600);

/// A temporary file this old was left behind by a write that never finished.
const ABANDONED_AFTER: Duration = Duration::from_secs(3600);

impl MediaCache {
    pub fn open(root: PathBuf, limit: u64) -> Result<Self> {
        fs::create_dir_all(&root)?;
        let used = files(&root)?.iter().map(|file| file.size).sum();
        Ok(Self {
            root,
            limit,
            used: AtomicU64::new(used),
            evicting: AtomicBool::new(false),
            writes: AtomicU64::new(0),
        })
    }

    /// The file of `id`, in the given version of its rendition when it has versions.
    pub fn read(&self, kind: MediaKind, id: &str, version: Option<u32>) -> Result<Option<Vec<u8>>> {
        let path = self.path(kind, id, version)?;
        match fs::read(&path) {
            Ok(bytes) => {
                touch(&path);
                Ok(Some(bytes))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether [`Self::read`] would find something.
    pub fn has(&self, kind: MediaKind, id: &str, version: Option<u32>) -> Result<bool> {
        Ok(self.path(kind, id, version)?.exists())
    }

    pub fn write(&self, kind: MediaKind, id: &str, version: Option<u32>, bytes: &[u8]) -> Result<()> {
        self.keep(&self.path(kind, id, version)?, bytes)
    }

    /// The tile of the map and how long ago it was fetched.
    pub fn tile(&self, tile: Tile) -> Result<Option<(Vec<u8>, Duration)>> {
        let path = self.tile_path(tile);
        match fs::read(&path) {
            Ok(bytes) => {
                let fetched = fs::metadata(&path).and_then(|metadata| metadata.modified());
                // A time in the future says nothing about the age.
                let age = fetched.ok().and_then(|fetched| fetched.elapsed().ok()).unwrap_or(Duration::MAX);
                Ok(Some((bytes, age)))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn keep_tile(&self, tile: Tile, bytes: &[u8]) -> Result<()> {
        self.keep(&self.tile_path(tile), bytes)
    }

    fn keep(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let directory = path.parent().unwrap_or(&self.root);
        fs::create_dir_all(directory)?;
        // Written under a temporary name and renamed, so a reader never sees half a file.
        let write = self.writes.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let temporary = directory.join(format!(".{name}.{}.{write}", std::process::id()));
        let mut file = fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        drop(file);
        fs::rename(&temporary, path)?;
        let used = self.used.fetch_add(bytes.len() as u64, Ordering::Relaxed) + bytes.len() as u64;
        if used > self.limit {
            self.evict()?;
        }
        Ok(())
    }

    pub fn remove(&self, kind: MediaKind, id: &str, version: Option<u32>) -> Result<()> {
        let path = self.path(kind, id, version)?;
        let size = match fs::metadata(&path) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        fs::remove_file(&path)?;
        self.used.fetch_sub(size.min(self.used.load(Ordering::Relaxed)), Ordering::Relaxed);
        Ok(())
    }

    /// Deletes the files of these kinds but for those whose id `is_kept`, also what a write that never finished left.
    pub fn retain(&self, kinds: &[MediaKind], is_kept: impl Fn(MediaKind, &str) -> Result<bool>) -> Result<()> {
        for &kind in kinds {
            for file in all_files(&self.root.join(kind.directory()))? {
                let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                if is_kept(kind, name.trim_start_matches('.').split('.').next().unwrap_or_default())? {
                    continue;
                }
                match fs::remove_file(&file.path) {
                    // Evicted meanwhile.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                    Ok(()) => {
                        self.used.fetch_sub(file.size.min(self.used.load(Ordering::Relaxed)), Ordering::Relaxed);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn clear(&self) -> Result<()> {
        for directory in MediaKind::ALL.map(MediaKind::directory).into_iter().chain([TILES]) {
            match fs::remove_dir_all(self.root.join(directory)) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        self.used.store(0, Ordering::Relaxed);
        Ok(())
    }

    /// Ids come from the server and name files, so anything but a well-formed id is refused. A new version of a
    /// rendition gets a file of its own; the old one is evicted in time like any file no longer read.
    fn path(&self, kind: MediaKind, id: &str, version: Option<u32>) -> Result<PathBuf> {
        if !kind.is_name(id) {
            return Err(Error::Server(elea_immich::Error::Malformed(format!("{id:?} is not an id"))));
        }
        let directory = self.root.join(kind.directory()).join(&id[..2]);
        Ok(match version {
            Some(version) => directory.join(format!("{id}.{version:08x}")),
            None => directory.join(id),
        })
    }

    fn tile_path(&self, Tile { style, z, x, y }: Tile) -> PathBuf {
        self.root.join(TILES).join(style.name()).join(z.to_string()).join(x.to_string()).join(format!("{y}.png"))
    }

    fn evict(&self) -> Result<()> {
        if self.evicting.swap(true, Ordering::Acquire) {
            return Ok(());
        }
        let result = (|| {
            let mut files = files(&self.root)?;
            files.sort_by_key(|file| file.modified);
            let mut used: u64 = files.iter().map(|file| file.size).sum();
            let target = self.limit / 10 * 9;
            let subjects = self.root.join(MediaKind::Subject.directory());
            files.retain(|file| !file.path.starts_with(&subjects));
            for file in files {
                if used <= target {
                    break;
                }
                match fs::remove_file(&file.path) {
                    Ok(()) => used -= file.size,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => used -= file.size,
                    Err(error) => return Err(error.into()),
                }
            }
            self.used.store(used, Ordering::Relaxed);
            Ok(())
        })();
        self.evicting.store(false, Ordering::Release);
        result
    }
}

struct CachedFile {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
    /// Under a temporary name.
    is_temporary: bool,
}

/// The files but for those being written.
fn files(root: &Path) -> Result<Vec<CachedFile>> {
    let mut files = all_files(root)?;
    let is_written = |file: &CachedFile| file.modified.elapsed().is_ok_and(|age| age < ABANDONED_AFTER);
    files.retain(|file| !file.is_temporary || !is_written(file));
    Ok(files)
}

fn all_files(root: &Path) -> Result<Vec<CachedFile>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(directory) = pending.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let entry = entry?;
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                // Evicted or renamed by another thread since the directory was read.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            if metadata.is_dir() {
                pending.push(entry.path());
                continue;
            }
            let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let is_temporary = entry.file_name().to_string_lossy().starts_with('.');
            found.push(CachedFile { path: entry.path(), size: metadata.len(), modified, is_temporary });
        }
    }
    Ok(found)
}

fn touch(path: &Path) {
    let stale = fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > TOUCH_AFTER));
    if stale {
        // Only the eviction order depends on this, so a failure is harmless.
        let _ = fs::File::options().append(true).open(path).and_then(|file| file.set_modified(SystemTime::now()));
    }
}

/// Decodes an encoded image, scaled down so that neither side exceeds `bound`.
pub(crate) fn decode(bytes: &[u8], bound: Option<u32>) -> Result<Image> {
    let decoded = ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()?
        .decode()
        .map_err(|error| Error::Decode(error.to_string()))?;
    Ok(scaled(decoded, bound).into())
}

/// The side of the picture of a face in pixels, and how much larger it is than the frame: as the server cuts them.
const FACE_SIDE: u32 = 256;
const FACE_ROOM: f64 = 1.7;

/// The square around the face at `place` of a photo, as large as the photo allows and moved inside it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "every value is clamped to the size of the photo"
)]
pub(crate) fn cut_out(photo: Image, place: FacePlace) -> Result<Image> {
    let photo = raster(photo)?;
    let (width, height) = (f64::from(photo.width()), f64::from(photo.height()));
    let face = (place.width * width).max(place.height * height);
    let side = (face * FACE_ROOM).min(width.min(height)).round().max(1.0);
    let at = |start: f64, length: f64, photo: f64| {
        ((start + length / 2.0) * photo - side / 2.0).clamp(0.0, (photo - side).max(0.0)) as u32
    };
    let (left, top) = (at(place.left, place.width, width), at(place.top, place.height, height));
    let face = DynamicImage::from(photo).crop_imm(left, top, side as u32, side as u32);
    Ok(face.resize_exact(FACE_SIDE, FACE_SIDE, FilterType::Triangle).into())
}

/// The tiny blurred preview a thumbhash encodes, about 32 pixels on the long side.
pub(crate) fn placeholder(thumbhash: &str) -> Option<Image> {
    let bytes = Base64::decode_vec(thumbhash).ok()?;
    let (width, height, pixels) = thumbhash::thumb_hash_to_rgba(&bytes).ok()?;
    Some(Image { width: u32::try_from(width).ok()?, height: u32::try_from(height).ok()?, pixels })
}

#[cfg(test)]
mod tests {
    use image::RgbaImage;

    use super::*;
    use crate::map::Style;

    fn encoded_jpeg(width: u32, height: u32) -> Vec<u8> {
        let image = DynamicImage::new_rgb8(width, height);
        let mut bytes = Vec::new();
        image.write_to(&mut io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg).expect("encode");
        bytes
    }

    #[test]
    fn writes_reads_and_clears_files() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().join("media"), 1 << 20).expect("cache");
        let id = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d";
        assert_eq!(cache.read(MediaKind::Thumbnail, id, None).expect("read"), None);
        cache.write(MediaKind::Thumbnail, id, None, b"bytes").expect("write");
        assert_eq!(cache.read(MediaKind::Thumbnail, id, None).expect("read").as_deref(), Some(&b"bytes"[..]));
        assert_eq!(cache.read(MediaKind::Preview, id, None).expect("read"), None);
        cache.clear().expect("clear");
        assert_eq!(cache.read(MediaKind::Thumbnail, id, None).expect("read"), None);
    }

    #[test]
    fn cuts_a_face_out_of_a_photo_without_leaving_it() {
        // Red to the left of the middle, blue to the right.
        let photo = |width: u32, height: u32| {
            let color = |x| if x < width / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
            let pixels = RgbaImage::from_fn(width, height, |x, _| image::Rgba(color(x)));
            Image { width, height, pixels: pixels.into_raw() }
        };
        let place = |left, width| FacePlace { left, top: 0.4, width, height: 0.2 };
        let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        for (width, height, place, expected) in [
            (400, 300, place(0.0, 0.1), [red, red]),
            (400, 300, place(0.9, 0.1), [blue, blue]),
            (400, 300, place(0.45, 0.1), [red, blue]),
            (400, 300, place(0.0, 1.0), [red, blue]),
            (4000, 20, place(0.7, 0.1), [blue, blue]),
            (2, 1, place(0.0, 0.5), [red, red]),
            (1, 1, place(0.0, 0.005), [blue, blue]),
        ] {
            let face = cut_out(photo(width, height), place).expect("a face");
            assert_eq!((face.width, face.height), (FACE_SIDE, FACE_SIDE));
            let corners = [face.pixels.first_chunk(), face.pixels.last_chunk()];
            assert_eq!(corners, expected.each_ref().map(Some), "{place:?} of {width}x{height}");
        }
        let broken = Image { width: 2, height: 2, pixels: vec![0; 4] };
        assert!(cut_out(broken, place(0.0, 1.0)).is_err());
    }

    #[test]
    fn keeps_each_version_of_a_rendition_apart() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().join("media"), 1 << 20).expect("cache");
        let id = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d";
        cache.write(MediaKind::Thumbnail, id, Some(1), b"first").expect("write");

        assert_eq!(cache.read(MediaKind::Thumbnail, id, Some(2)).expect("read"), None);
        assert_eq!(cache.read(MediaKind::Thumbnail, id, None).expect("read"), None);
        cache.write(MediaKind::Thumbnail, id, Some(2), b"second").expect("write");
        assert_eq!(cache.read(MediaKind::Thumbnail, id, Some(2)).expect("read").as_deref(), Some(&b"second"[..]));
        assert_eq!(cache.read(MediaKind::Thumbnail, id, Some(1)).expect("read").as_deref(), Some(&b"first"[..]));
        assert_eq!(cache.used.load(Ordering::Relaxed), 11);
    }

    #[test]
    fn keeps_tiles_with_their_age_until_it_is_cleared() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().join("media"), 1 << 20).expect("cache");
        let style = Style::new("en", false);
        let tile = Tile { style, z: 3, x: 2, y: 1 };
        assert_eq!(cache.tile(tile).expect("read"), None);
        cache.keep_tile(tile, b"tile").expect("write");
        let (bytes, age) = cache.tile(tile).expect("read").expect("kept");
        assert_eq!(bytes, b"tile");
        assert!(age < Duration::from_secs(60));
        for other in [
            Tile { x: 1, y: 2, ..tile },
            Tile { style: Style::new("de", false), ..tile },
            Tile { style: Style::new("en", true), ..tile },
        ] {
            assert_eq!(cache.tile(other).expect("read"), None, "{other:?}");
        }

        let set = |modified: SystemTime| {
            let file = fs::File::options().append(true).open(cache.tile_path(tile)).expect("open");
            file.set_modified(modified).expect("time");
        };
        set(SystemTime::now() - Duration::from_secs(3 * 24 * 3600));
        // Reading it again and again leaves its age alone.
        for _ in 0..2 {
            let (_, age) = cache.tile(tile).expect("read").expect("kept");
            assert!(age >= Duration::from_secs(3 * 24 * 3600));
        }
        set(SystemTime::now() + Duration::from_secs(3600));
        assert_eq!(cache.tile(tile).expect("read").expect("kept").1, Duration::MAX);

        cache.clear().expect("clear");
        assert_eq!(cache.tile(tile).expect("read"), None);
    }

    #[test]
    fn refuses_ids_that_could_escape_the_cache() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().join("media"), 1 << 20).expect("cache");
        for id in ["../../../escape", "", "ä", "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6d/.."] {
            assert!(cache.read(MediaKind::Face, id, None).is_err(), "{id:?}");
            assert!(cache.write(MediaKind::Face, id, None, b"bytes").is_err(), "{id:?}");
        }
        assert!(!directory.path().join("escape").exists());
    }

    #[test]
    fn evicts_the_oldest_files_beyond_the_limit() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().to_owned(), 1000).expect("cache");
        let old = "aa000000-0000-0000-0000-000000000000";
        cache.write(MediaKind::Thumbnail, old, None, &[0; 600]).expect("write");
        let path = cache.path(MediaKind::Thumbnail, old, None).expect("path");
        fs::File::options()
            .append(true)
            .open(&path)
            .and_then(|file| file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1)))
            .expect("age the file");

        let new = "bb000000-0000-0000-0000-000000000000";
        cache.write(MediaKind::Thumbnail, new, None, &[0; 600]).expect("write");

        assert_eq!(cache.read(MediaKind::Thumbnail, old, None).expect("read"), None);
        assert!(cache.read(MediaKind::Thumbnail, new, None).expect("read").is_some());
        assert_eq!(cache.used.load(Ordering::Relaxed), 600);
    }

    #[test]
    fn maps_of_subjects_stay_when_the_cache_is_full_but_go_with_their_photos() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().to_owned(), 1000).expect("cache");
        let [first, second] = ["aa000000-0000-0000-0000-000000000000", "bb000000-0000-0000-0000-000000000000"];
        for id in [first, second] {
            cache.write(MediaKind::Subject, id, Some(7), &[0; 400]).expect("write");
        }
        for id in [first, second] {
            cache.write(MediaKind::Thumbnail, id, None, &[0; 600]).expect("write");
        }
        let has = |kind, id, version| cache.has(kind, id, version).expect("looked");
        assert!(!has(MediaKind::Thumbnail, first, None) && !has(MediaKind::Thumbnail, second, None));
        assert!(has(MediaKind::Subject, first, Some(7)) && has(MediaKind::Subject, second, Some(7)));
        assert_eq!(cache.used.load(Ordering::Relaxed), 800);

        cache.retain(&MediaKind::OF_ASSETS, |_, id| Ok(id == second)).expect("retain");
        assert!(!has(MediaKind::Subject, first, Some(7)) && has(MediaKind::Subject, second, Some(7)));
        cache.clear().expect("clear");
        assert!(!has(MediaKind::Subject, second, Some(7)));
    }

    #[test]
    fn writes_of_the_same_file_at_once_all_succeed() {
        let directory = tempfile::tempdir().expect("temp dir");
        let cache = MediaCache::open(directory.path().to_owned(), 1 << 20).expect("cache");
        let id = "aa000000-0000-0000-0000-000000000000";
        std::thread::scope(|scope| {
            let writers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| (0..50).try_for_each(|_| cache.write(MediaKind::Thumbnail, id, None, &[7; 4096])))
                })
                .collect();
            for writer in writers {
                writer.join().expect("writer").expect("write");
            }
        });
        assert_eq!(cache.read(MediaKind::Thumbnail, id, None).expect("read"), Some(vec![7; 4096]));
    }

    #[test]
    fn eviction_spares_writes_in_progress_but_not_abandoned_ones() {
        let directory = tempfile::tempdir().expect("temp dir");
        let thumbnails = directory.path().join(MediaKind::Thumbnail.directory());
        fs::create_dir_all(&thumbnails).expect("directory");
        let writing = thumbnails.join(".aa000000-0000-0000-0000-000000000000.1.0");
        let abandoned = thumbnails.join(".bb000000-0000-0000-0000-000000000000.1.0");
        fs::write(&writing, [0; 600]).expect("write");
        fs::write(&abandoned, [0; 600]).expect("write");
        fs::File::options()
            .append(true)
            .open(&abandoned)
            .and_then(|file| file.set_modified(SystemTime::now() - ABANDONED_AFTER * 2))
            .expect("age the file");
        let cache = MediaCache::open(directory.path().to_owned(), 1000).expect("cache");

        cache.write(MediaKind::Thumbnail, "cc000000-0000-0000-0000-000000000000", None, &[0; 600]).expect("write");

        assert!(writing.exists());
        assert!(!abandoned.exists());
    }

    #[test]
    fn decodes_and_bounds_images() {
        let image = decode(&encoded_jpeg(400, 200), Some(64)).expect("decode");
        assert_eq!((image.width, image.height), (64, 32));
        assert_eq!(image.pixels.len(), 64 * 32 * 4);
        let image = decode(&encoded_jpeg(40, 20), Some(64)).expect("decode");
        assert_eq!((image.width, image.height), (40, 20));
        assert!(matches!(decode(b"not an image", None), Err(Error::Decode(_) | Error::Io(_))));
    }

    #[test]
    fn renders_placeholders_from_thumbhashes() {
        let pixels = vec![200_u8; 8 * 6 * 4];
        let hash = Base64::encode_string(&thumbhash::rgba_to_thumb_hash(8, 6, &pixels));
        let image = placeholder(&hash).expect("placeholder");
        assert!(image.width > image.height);
        assert_eq!(image.pixels.len(), (image.width * image.height * 4) as usize);
        assert!(placeholder("not base64!").is_none());
    }
}
