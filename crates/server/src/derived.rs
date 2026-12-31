//! Derived files: thumbnails, previews and video transcodes, rebuilt from the originals whenever they are missing.
//!
//! An asset's files are `<derived>/assets/<last 2 hex of the id>/<id>/`: UUIDv7 ids start with their creation time, so
//! the random end spreads them over the directories. No path comes from client input.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use elea_media::{Clip, Media, Probe, RawProcess};
use uuid::Uuid;

use crate::faces::{Area, Turn};
use crate::originals::files;
use crate::storage::Sha256;

const THUMBNAIL: &str = "thumbnail.jpg";
const PREVIEW: &str = "preview.jpg";
const FULL: &str = "full.jpg";
const TRANSCODE_PREFIX: &str = "transcode-";
/// Counted up when light versions are made in another way or other videos count as light, so that all are looked at
/// again. The first ones had neither a number nor a bound on their size.
const LIGHT_VERSION: u32 = 2;
const EDITED_PREFIX: &str = "edited-";
const TRIMMED_PREFIX: &str = "trimmed-";
const RESOURCE_PREFIX: &str = "resource-";
const WIDE_PREVIEW_SUFFIX: &str = "-wide";
/// Marks what is made of a RAW in [`RawProcess::Developed`].
const DEVELOPED_SUFFIX: &str = "-developed";
const LIGHT_SUFFIX: &str = "-light-";
/// Probes are small; this many cover the videos a household watches at once.
const MAX_PROBES: usize = 1024;
/// How long after its last use a file made for others is not removed to make room.
const BARE_IN_USE: Duration = Duration::from_secs(60 * 60);

/// The directory of derived files.
#[derive(Debug, Clone)]
pub struct Derived {
    root: PathBuf,
}

/// The rendition of an asset that a client asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendition {
    /// Fits 512 x 512 pixels.
    Thumbnail,
    /// Fits 2048 x 2048 pixels.
    Preview,
}

impl Rendition {
    fn name(self) -> &'static str {
        match self {
            Self::Thumbnail => THUMBNAIL,
            Self::Preview => PREVIEW,
        }
    }
}

/// Whether the file at `path` in an asset's directory is a transcode of its video or of a part of it.
pub fn is_transcode(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
        name.starts_with(TRANSCODE_PREFIX) || name.starts_with(TRIMMED_PREFIX) && !name.ends_with("jpg")
    })
}

impl Derived {
    /// Opens the directory, creating it when missing, and removes unfinished files a crash left behind. The media tools
    /// need absolute paths, so the root is resolved. Blocks; call it at start-up, before anything is made.
    pub fn open(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let derived = Self { root: dir.canonicalize()? };
        files::empty(&derived.tmp_dir())?;
        files::empty(&derived.copies_dir())?;
        // Version 0.2.0 made parts of videos that told the offset from UTC, and some of them the place.
        let told_too_much = derived.root.join("trimmed");
        if told_too_much.is_dir() {
            files::empty(&told_too_much)?;
        }
        Ok(derived)
    }

    /// The directory at `dir`, without creating or cleaning anything, for use beside a running server.
    #[must_use]
    pub fn at(dir: &Path) -> Self {
        Self { root: dir.to_owned() }
    }

    /// The directory where the media tools make the files, which then only need a rename.
    #[must_use]
    pub fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// The directory that holds the files of the search model.
    #[must_use]
    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    /// The thumbnails, previews and transcodes of every asset.
    #[must_use]
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }

    /// The directory that holds the asset's derived files.
    #[must_use]
    pub fn asset_dir(&self, asset: Uuid) -> PathBuf {
        let id = asset.simple().to_string();
        self.assets_dir().join(&id[id.len() - 2..]).join(asset.to_string())
    }

    #[must_use]
    pub fn path(&self, asset: Uuid, rendition: Rendition) -> PathBuf {
        self.asset_dir(asset).join(rendition.name())
    }

    /// The picture drawn of the asset's edit under the id `rendering`, in full size without a rendition.
    #[must_use]
    pub fn edited_path(&self, asset: Uuid, rendering: Uuid, rendition: Option<Rendition>) -> PathBuf {
        let name = rendition.map_or(FULL, Rendition::name);
        self.asset_dir(asset).join(format!("{EDITED_PREFIX}{rendering}-{name}"))
    }

    /// The preview of one resource of the asset, for one the asset does not show.
    #[must_use]
    pub fn resource_preview_path(&self, asset: Uuid, resource: Uuid, raw: RawProcess) -> PathBuf {
        let raw = raw_suffix(raw);
        self.asset_dir(asset).join(format!("{RESOURCE_PREFIX}{resource}{raw}-{PREVIEW}"))
    }

    /// Whether the pictures of the rendering are all there.
    pub async fn has_edited(&self, asset: Uuid, rendering: Uuid) -> io::Result<bool> {
        for rendition in [None, Some(Rendition::Thumbnail), Some(Rendition::Preview)] {
            if !tokio::fs::try_exists(self.edited_path(asset, rendering, rendition)).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Removes the pictures of the asset's edits under the ids that `which` picks.
    pub async fn remove_edited(&self, asset: Uuid, which: impl Fn(Uuid) -> bool) -> io::Result<()> {
        remove(&self.asset_dir(asset), |name| {
            name.strip_prefix(EDITED_PREFIX)
                .and_then(|rest| rest.rsplit_once('-'))
                .and_then(|(id, _)| id.parse().ok())
                .is_some_and(&which)
        })
        .await
    }

    /// The video made of a part of the asset's under the id `rendering`, to be played, or a rendition of its poster.
    #[must_use]
    pub fn trimmed_path(&self, asset: Uuid, rendering: Uuid, rendition: Option<Rendition>) -> PathBuf {
        let name = match rendition {
            None => format!("{TRIMMED_PREFIX}{rendering}.mp4"),
            Some(rendition) => format!("{TRIMMED_PREFIX}{rendering}-{}", rendition.name()),
        };
        self.asset_dir(asset).join(name)
    }

    /// Whether the video of the part and its pictures are all there.
    pub async fn has_trimmed(&self, asset: Uuid, rendering: Uuid) -> io::Result<bool> {
        for rendition in [None, Some(Rendition::Thumbnail), Some(Rendition::Preview)] {
            if !tokio::fs::try_exists(self.trimmed_path(asset, rendering, rendition)).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Removes what was made of parts of the asset's video under the ids that `which` picks, their copies included.
    pub async fn remove_trimmed(&self, asset: Uuid, which: impl Fn(Uuid) -> bool) -> io::Result<()> {
        remove(&self.asset_dir(asset), |name| {
            name.strip_prefix(TRIMMED_PREFIX)
                .and_then(|rest| rest.get(..uuid::fmt::Hyphenated::LENGTH)?.parse().ok())
                .is_some_and(&which)
        })
        .await?;
        remove(&self.trimmed_dir(), |name| {
            trimmed_copy(name).is_some_and(|(of, rendering)| of == asset && which(rendering))
        })
        .await
    }

    /// The parts of videos as they were recorded, copied for whoever downloads one. They are as large as the originals
    /// and go after a while, as those in [`unedited_dir`](Self::unedited_dir).
    #[must_use]
    pub fn trimmed_dir(&self) -> PathBuf {
        self.root.join("parts")
    }

    /// The copy of the part that the video `rendering` shows. `recorded` names the time that is written in it.
    #[must_use]
    pub fn trimmed_copy_path(&self, asset: Uuid, rendering: Uuid, recorded: &str, extension: &str) -> PathBuf {
        self.trimmed_dir().join(format!("{asset}_{rendering}_{recorded}.{extension}"))
    }

    /// Removes the copies of parts that `which` picks by their asset and the time they were made. Blocks.
    pub fn remove_trimmed_copies(&self, which: impl Fn(Uuid, SystemTime) -> bool) -> io::Result<()> {
        remove_made(&self.trimmed_dir(), |name| trimmed_copy(name).map(|(asset, _)| asset), which)
    }

    /// Light videos without what their files tell beside the picture and the sound, and photos drawn anew, made for
    /// those who see them through an album alone. They go when nobody used them for a while.
    #[must_use]
    pub fn bare_dir(&self) -> PathBuf {
        self.root.join("bare")
    }

    /// The video with this hash, as the asset shows it.
    #[must_use]
    pub fn bare_path(&self, asset: Uuid, sha256: Sha256) -> PathBuf {
        self.bare_dir().join(format!("{asset}_{sha256}.mp4"))
    }

    /// The photo made of `source`, the hash of an original or the id of an edit's picture. `taken` names the time that
    /// is written in it.
    #[must_use]
    pub fn bare_photo_path(&self, asset: Uuid, source: &str, raw: RawProcess, taken: &str) -> PathBuf {
        let raw = raw_suffix(raw);
        self.bare_dir().join(format!("{asset}_{source}{raw}_{taken}.jpg"))
    }

    /// Whether `bytes` more fit into [`bare_dir`](Self::bare_dir), which holds up to `most`, once all is gone that
    /// nobody uses at the moment. A file larger than that may be there alone. Blocks.
    pub fn bare_would_fit(&self, most: u64, bytes: u64) -> io::Result<bool> {
        let used = self.bare_files()?.iter().filter(|file| file.is_in_use()).map(|file| file.size).sum();
        Ok(fits_beside(used, bytes, most))
    }

    /// Makes that room as far as it can by removing what was not used for the longest time. Blocks.
    pub fn make_bare_fit(&self, most: u64, bytes: u64) -> io::Result<()> {
        let mut files = self.bare_files()?;
        files.sort_by_key(|file| file.used);
        let mut taken: u64 = files.iter().map(|file| file.size).sum();
        for file in files.iter().filter(|file| !file.is_in_use()) {
            if fits_beside(taken, bytes, most) {
                break;
            }
            match std::fs::remove_file(&file.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => taken = taken.saturating_sub(file.size),
            }
        }
        Ok(())
    }

    fn bare_files(&self) -> io::Result<Vec<Bare>> {
        let entries = match std::fs::read_dir(self.bare_dir()) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut files = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Some(_) = entry.file_name().to_str().and_then(bare_asset) else { continue };
            match entry.metadata() {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                metadata => {
                    let metadata = metadata?;
                    files.push(Bare { path: entry.path(), size: metadata.len(), used: metadata.modified()? });
                }
            }
        }
        Ok(files)
    }

    /// Removes the files in [`bare_dir`](Self::bare_dir) that `which` picks by their asset and the time they were last
    /// used. Blocks.
    pub fn remove_bare(&self, which: impl Fn(Uuid, SystemTime) -> bool) -> io::Result<()> {
        remove_made(&self.bare_dir(), bare_asset, which)
    }

    /// Photos as their files are, in full size, made for clients that cannot read these. They are large and wanted for a
    /// moment, so they go again after a while and lie apart: finding the old ones reads this directory alone.
    #[must_use]
    pub fn unedited_dir(&self) -> PathBuf {
        self.root.join("unedited")
    }

    /// The one of `resource`, a photo of the asset.
    #[must_use]
    pub fn unedited_path(&self, asset: Uuid, resource: Uuid, raw: RawProcess) -> PathBuf {
        let raw = raw_suffix(raw);
        self.unedited_dir().join(format!("{asset}_{resource}{raw}.jpg"))
    }

    /// Its preview in the colours of its file, which goes like the one in full size. An empty file says that its other
    /// preview has all of them.
    #[must_use]
    pub fn wide_preview_path(&self, asset: Uuid, resource: Uuid, raw: RawProcess) -> PathBuf {
        let raw = raw_suffix(raw);
        self.unedited_dir().join(format!("{asset}_{resource}{raw}{WIDE_PREVIEW_SUFFIX}.jpg"))
    }

    /// The light in the file `raw` under its preview, which goes like that one.
    #[must_use]
    pub fn light_path(&self, asset: Uuid, resource: Uuid, process: RawProcess, raw: Sha256) -> PathBuf {
        let process = raw_suffix(process);
        self.unedited_dir().join(format!("{asset}_{resource}{process}{LIGHT_SUFFIX}{raw}.png"))
    }

    /// Removes the photos made without their edits that `which` picks by their asset and the time they were made. Blocks.
    pub fn remove_unedited(&self, which: impl Fn(Uuid, SystemTime) -> bool) -> io::Result<()> {
        remove_made(&self.unedited_dir(), unedited_asset, which)
    }

    /// The copies being made for users to pass on, a directory for each order. Nothing in it outlasts the server.
    #[must_use]
    pub fn copies_dir(&self) -> PathBuf {
        self.root.join("copies")
    }

    /// The cut-outs of the faces of every asset, made as clients ask for them.
    #[must_use]
    pub fn all_faces_dir(&self) -> PathBuf {
        self.root.join("faces")
    }

    /// The directory that holds the cut-outs of the asset's faces.
    #[must_use]
    pub fn faces_dir(&self, asset: Uuid) -> PathBuf {
        let id = asset.simple().to_string();
        self.all_faces_dir().join(&id[id.len() - 2..]).join(asset.to_string())
    }

    /// The cut-out of a face at `place` of the asset; a frame that moves gets another file, as does one whose photo is turned.
    #[must_use]
    pub fn face_path(&self, asset: Uuid, face: Uuid, place: Area, turn: Turn) -> PathBuf {
        let Area { left, top, width, height } = place;
        let Turn { mirrored, quarters } = turn;
        let mirrored = if mirrored { "m" } else { "" };
        self.faces_dir(asset).join(format!("{face}-{left:.4}-{top:.4}-{width:.4}-{height:.4}-{mirrored}{quarters}.jpg"))
    }

    /// Removes the cut-outs of the face other than `keep`.
    pub async fn remove_other_cut_outs(&self, asset: Uuid, face: Uuid, keep: &Path) -> io::Result<()> {
        let face = face.to_string();
        let other = |name: &str| name.starts_with(&face) && keep.file_name() != Some(name.as_ref());
        remove(&self.faces_dir(asset), other).await
    }

    /// The thumbnails and previews of what guests sent, apart from those of assets.
    #[must_use]
    pub fn guests_dir(&self) -> PathBuf {
        self.root.join("guests")
    }

    /// The directory that holds the thumbnail and the preview of a guest's file.
    #[must_use]
    pub fn guest_dir(&self, file: Uuid) -> PathBuf {
        self.guests_dir().join(file.to_string())
    }

    #[must_use]
    pub fn guest_path(&self, file: Uuid, rendition: Rendition) -> PathBuf {
        self.guest_dir(file).join(rendition.name())
    }

    /// The cached tiles of the map.
    #[must_use]
    pub fn map_tiles_dir(&self) -> PathBuf {
        self.root.join("map-tiles")
    }

    /// The exports users prepared.
    #[must_use]
    pub fn exports_dir(&self) -> PathBuf {
        self.root.join("exports")
    }

    /// The light version of the video with this hash, as the asset shows it. Named by the hash, so an edit that
    /// changes the file the asset shows gets one of its own.
    #[must_use]
    pub fn transcode_path(&self, asset: Uuid, sha256: Sha256) -> PathBuf {
        self.asset_dir(asset).join(format!("{TRANSCODE_PREFIX}{sha256}-{LIGHT_VERSION}.mp4"))
    }

    /// The transcode an earlier release made of the video. It plays until the light version takes its place.
    #[must_use]
    pub fn first_transcode_path(&self, asset: Uuid, sha256: Sha256) -> PathBuf {
        self.asset_dir(asset).join(format!("{TRANSCODE_PREFIX}{sha256}.mp4"))
    }

    /// An empty file that tells that the video with this hash is light itself.
    #[must_use]
    pub fn light_original_path(&self, asset: Uuid, sha256: Sha256) -> PathBuf {
        self.asset_dir(asset).join(format!("{TRANSCODE_PREFIX}{sha256}-{LIGHT_VERSION}.original"))
    }

    /// Whether it is settled how the video plays lightly.
    pub async fn is_light_settled(&self, asset: Uuid, sha256: Sha256) -> io::Result<bool> {
        Ok(tokio::fs::try_exists(self.transcode_path(asset, sha256)).await?
            || tokio::fs::try_exists(self.light_original_path(asset, sha256)).await?)
    }

    /// Removes the asset's transcodes other than `keep`.
    pub async fn remove_other_transcodes(&self, asset: Uuid, keep: &Path) -> io::Result<()> {
        let other = |name: &str| name.starts_with(TRANSCODE_PREFIX) && keep.file_name() != Some(name.as_ref());
        remove(&self.asset_dir(asset), other).await
    }
}

fn raw_suffix(raw: RawProcess) -> &'static str {
    match raw {
        RawProcess::Plain => "",
        RawProcess::Developed => DEVELOPED_SUFFIX,
    }
}

/// The asset of a file named as [`Derived::unedited_path`], [`Derived::wide_preview_path`] or [`Derived::light_path`]
/// does.
fn unedited_asset(name: &str) -> Option<Uuid> {
    let (stem, extension) = name.rsplit_once('.')?;
    let (asset, resource) = stem.split_once('_')?;
    let light = resource.split_once(LIGHT_SUFFIX);
    (extension == if light.is_some() { "png" } else { "jpg" }).then_some(())?;
    let resource = match light {
        Some((resource, raw)) => raw.parse::<Sha256>().is_ok().then_some(resource)?,
        None => resource.strip_suffix(WIDE_PREVIEW_SUFFIX).unwrap_or(resource),
    };
    resource.strip_suffix(DEVELOPED_SUFFIX).unwrap_or(resource).parse::<Uuid>().ok()?;
    asset.parse().ok()
}

/// The asset of a file named as [`Derived::bare_path`] or [`Derived::bare_photo_path`] does.
fn bare_asset(name: &str) -> Option<Uuid> {
    let (stem, extension) = name.rsplit_once('.')?;
    let (asset, made_of) = stem.split_once('_')?;
    let is_ours = match extension {
        "mp4" => made_of.parse::<Sha256>().is_ok(),
        "jpg" => made_of.split_once('_').is_some_and(|(source, _)| {
            let source = source.strip_suffix(DEVELOPED_SUFFIX).unwrap_or(source);
            source.parse::<Sha256>().is_ok() || source.parse::<Uuid>().is_ok()
        }),
        _ => false,
    };
    is_ours.then(|| asset.parse().ok())?
}

/// A file of [`Derived::bare_dir`].
struct Bare {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

impl Bare {
    /// Whoever plays a video asks for the next part of it only now and then.
    fn is_in_use(&self) -> bool {
        self.used.elapsed().map_or(true, |unused| unused < BARE_IN_USE)
    }
}

/// Whether `bytes` more beside what is `taken` stay within `most`, or are alone.
fn fits_beside(taken: u64, bytes: u64, most: u64) -> bool {
    taken == 0 || taken.saturating_add(bytes) <= most
}

/// The asset and the rendering of a file named as [`Derived::trimmed_copy_path`] does.
fn trimmed_copy(name: &str) -> Option<(Uuid, Uuid)> {
    let (asset, rest) = name.split_once('_')?;
    Some((asset.parse().ok()?, rest.split_once('_')?.0.parse().ok()?))
}

/// Removes the files in `dir` that `which` picks by the asset that `asset` reads from their names and the time they were
/// made. Blocks.
fn remove_made(
    dir: &Path,
    asset: impl Fn(&str) -> Option<Uuid>,
    which: impl Fn(Uuid, SystemTime) -> bool,
) -> io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let Some(asset) = entry.file_name().to_str().and_then(&asset) else { continue };
        let metadata = match entry.metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            metadata => metadata?,
        };
        if metadata.is_file() && which(asset, metadata.modified()?) {
            match std::fs::remove_file(entry.path()) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Removes the files in `dir` whose names `which` picks.
async fn remove(dir: &Path, which: impl Fn(&str) -> bool) -> io::Result<()> {
    let mut entries = match tokio::fs::read_dir(dir).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    while let Some(entry) = entries.next_entry().await? {
        if entry.file_name().to_str().is_some_and(&which) {
            match tokio::fs::remove_file(entry.path()).await {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
    }
    Ok(())
}

/// ffprobe's findings by the hash of the video, so the many range requests of one playback run it once. A hash names
/// fixed bytes, so an entry never goes stale.
#[derive(Debug, Default)]
pub struct Probes {
    known: Mutex<HashMap<Sha256, Arc<Probe>>>,
}

impl Probes {
    /// `clip` is the video inside the motion photo at `path`, whose hash then stands for the clip.
    pub async fn get(
        &self,
        media: &Media,
        sha256: Sha256,
        path: &Path,
        clip: Option<Clip>,
    ) -> Result<Arc<Probe>, elea_media::Error> {
        if let Some(probe) = self.known.lock().unwrap_or_else(PoisonError::into_inner).get(&sha256) {
            return Ok(Arc::clone(probe));
        }
        let probe = Arc::new(media.probe(path, clip).await?);
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.len() >= MAX_PROBES {
            known.clear();
        }
        known.insert(sha256, Arc::clone(&probe));
        Ok(probe)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use uuid::Uuid;

    use super::{Derived, Rendition};
    use crate::storage::Sha256;

    #[test]
    fn paths_follow_the_asset_id_below_an_absolute_root() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let derived = Derived::open(&dir.path().join("derived")).expect("open");
        let asset = Uuid::parse_str("01936b2e-0000-7000-8000-0000000000ab").expect("id");

        let thumbnail = derived.path(asset, Rendition::Thumbnail);

        assert!(thumbnail.is_absolute());
        assert!(thumbnail.ends_with("derived/assets/ab/01936b2e-0000-7000-8000-0000000000ab/thumbnail.jpg"));
        assert_eq!(derived.path(asset, Rendition::Preview).with_file_name("thumbnail.jpg"), thumbnail);
        let sha256 = Sha256::of(b"video");
        for (path, name) in [
            (derived.transcode_path(asset, sha256), format!("transcode-{sha256}-2.mp4")),
            (derived.first_transcode_path(asset, sha256), format!("transcode-{sha256}.mp4")),
            (derived.light_original_path(asset, sha256), format!("transcode-{sha256}-2.original")),
        ] {
            assert_eq!(path, thumbnail.with_file_name(name));
        }
    }

    #[test]
    fn only_a_start_removes_unfinished_files() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let root = dir.path().join("derived");
        let derived = Derived::open(&root).expect("open");
        let thumbnail = derived.path(Uuid::now_v7(), Rendition::Thumbnail);
        let (work, own) = (derived.tmp_dir().join("a1B2c3"), dir.path().join("own"));
        let copy = derived.copies_dir().join("d4E5f6/photo.jpg");
        let unfinished = derived.tmp_dir().join("file");
        for file in [&work.join("transcode.mp4"), &unfinished, &copy, &own.join("file"), &thumbnail] {
            std::fs::create_dir_all(file.parent().expect("a parent")).expect("directory");
            std::fs::write(file, b"x").expect("file");
        }
        let old = root.join("trimmed/part.mp4");
        std::fs::create_dir_all(root.join("trimmed")).expect("directory");
        std::fs::write(&old, b"x").expect("file");
        let part = derived.trimmed_copy_path(Uuid::now_v7(), Uuid::now_v7(), "unknown", "mp4");
        std::fs::create_dir_all(derived.trimmed_dir()).expect("directory");
        std::fs::write(&part, b"x").expect("file");
        std::os::unix::fs::symlink(&own, derived.tmp_dir().join("link")).expect("link");

        assert_eq!(Derived::at(&root).tmp_dir(), root.join("tmp"));
        assert!(work.join("transcode.mp4").exists());

        Derived::open(&root).expect("open again");
        for dir in [derived.tmp_dir(), derived.copies_dir()] {
            assert_eq!(std::fs::read_dir(dir).expect("kept").count(), 0);
        }
        assert!(own.join("file").exists() && thumbnail.exists());
        assert!(!old.exists() && part.exists(), "the parts of an earlier version told too much");
    }

    #[tokio::test]
    async fn probes_a_video_once_per_hash() {
        let app = crate::testing::TestApp::new();
        let dir = tempfile::tempdir().expect("temporary directory");
        let video = crate::testing::fixtures::video(dir.path(), "a.mp4");
        let sha256 = Sha256::of(b"video");
        let probes = super::Probes::default();

        let first = probes.get(app.state().media(), sha256, &video, None).await.expect("probe");
        std::fs::write(&video, b"no longer a video").expect("overwritten");
        let again = probes.get(app.state().media(), sha256, &video, None).await.expect("remembered");

        assert!(std::sync::Arc::ptr_eq(&first, &again));
        assert!(probes.get(app.state().media(), Sha256::of(b"other"), &video, None).await.is_err());
    }

    #[tokio::test]
    async fn removes_only_the_other_transcodes() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let derived = Derived::open(dir.path()).expect("open");
        let asset = Uuid::now_v7();
        let (old, new) =
            (derived.light_original_path(asset, Sha256::of(b"old")), derived.transcode_path(asset, Sha256::of(b"new")));
        let first = derived.first_transcode_path(asset, Sha256::of(b"new"));
        let thumbnail = derived.path(asset, Rendition::Thumbnail);
        std::fs::create_dir_all(derived.asset_dir(asset)).expect("directory");
        for path in [&old, &first, &new, &thumbnail] {
            std::fs::write(path, b"x").expect("file");
        }

        derived.remove_other_transcodes(asset, &new).await.expect("removed");

        assert_eq!((old.exists(), first.exists(), new.exists(), thumbnail.exists()), (false, false, true, true));
    }

    #[test]
    fn makes_room_for_others_by_what_was_not_used_for_longest() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let derived = Derived::open(&dir.path().join("derived")).expect("open");
        assert!(derived.bare_would_fit(100, 100).expect("nothing there"));
        derived.make_bare_fit(100, 100).expect("nothing to remove");
        std::fs::create_dir_all(derived.bare_dir()).expect("directory");
        let left = |name: String, size: usize, minutes: u64| {
            let path = derived.bare_dir().join(name);
            std::fs::write(&path, vec![0; size]).expect("written");
            let file = std::fs::File::options().write(true).open(&path).expect("the file");
            file.set_modified(SystemTime::now() - Duration::from_mins(minutes)).expect("a time");
            path
        };
        let (hash, id) = ("a".repeat(64), Uuid::now_v7());
        let old = left(format!("{id}_{hash}.mp4"), 40, 300);
        let older = left(format!("{id}_{hash}_unknown.jpg"), 30, 400);
        let playing = left(format!("{id}_{}_20240102T030405.jpg", Uuid::now_v7()), 20, 50);
        let foreign = left("notes.txt".to_owned(), 1000, 5000);

        derived.make_bare_fit(100, 10).expect("room");
        assert!([&old, &older, &playing].iter().all(|path| path.exists()), "there was enough");
        assert!(derived.bare_would_fit(100, 80).expect("asked"));
        assert!(!derived.bare_would_fit(100, 81).expect("asked"));
        assert!(older.exists(), "asking removes nothing");
        derived.make_bare_fit(100, 40).expect("room");
        assert!(!older.exists() && old.exists());
        derived.make_bare_fit(100, 81).expect("as much as goes");
        assert!(!old.exists() && playing.exists() && foreign.exists(), "what is loaded at the moment stays");
        std::fs::remove_file(&playing).expect("removed");
        assert!(derived.bare_would_fit(100, 500).expect("asked"), "a larger file may be there alone");
    }
}
