//! Light videos without what their files tell beside the picture and the sound, and photos drawn anew, for those who
//! see them through an album alone. Phones and cameras write where they are into the files, some of them with every
//! picture.

use std::io;
use std::path::{Path, PathBuf};

use elea_media::{Clip, Error as MediaError, Facts, Metadata, PhotoCopy, PhotoSource, RawProcess, VideoFacts};
use uuid::Uuid;

use super::{JobError, Postponed, edit, make_of_original, trash};
use crate::copies::subject::{self, Picture, Subject};
use crate::db;
use crate::db::assets::VideoSource;
use crate::derived::Derived;
use crate::error::Error;
use crate::state::AppState;

/// Where the video that tells nothing comes from.
pub(crate) enum Origin {
    /// Its light version was encoded anew and tells nothing itself.
    Light(PathBuf),
    /// Its light version has to be made first.
    Unmade(PathBuf),
    /// It is made of its light version, which has the picture as it was recorded.
    Kept { path: PathBuf, size: u64 },
    /// It is made of the original, which is light itself.
    Original { path: PathBuf, clip: Option<Clip>, size: u64 },
}

impl Origin {
    pub async fn of(state: &AppState, asset: Uuid, source: &VideoSource) -> Result<Self, MediaError> {
        let VideoSource { sha256, clip, .. } = *source;
        let path = state.storage().original_path(sha256);
        let probe = state.probes().get(state.media(), sha256, &path, clip).await?;
        if probe.is_light() {
            let size = match clip {
                Some(clip) => clip.length,
                None => tokio::fs::metadata(&path).await?.len(),
            };
            return Ok(Self::Original { path, clip, size });
        }
        let light = state.derived().transcode_path(asset, sha256);
        match tokio::fs::metadata(&light).await {
            Ok(file) if probe.has_light_picture() => Ok(Self::Kept { path: light, size: file.len() }),
            Ok(_) => Ok(Self::Light(light)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::Unmade(light)),
            Err(error) => Err(error.into()),
        }
    }
}

/// How much space it takes to make a file of `size` bytes, which is written more than once on the way.
pub(crate) fn needs(size: u64) -> u64 {
    size.saturating_mul(2)
}

/// Makes the one of the video that `asset` plays, unless there is nothing to make it of: whoever waits asks again and
/// has the light version made first.
pub(super) async fn video(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let source = state.store().read(move |conn| Ok::<_, Error>(db::assets::video_source(conn, asset)?)).await?;
    if let Some(source) = source {
        let bare = state.derived().bare_path(asset, source.sha256);
        if !tokio::fs::try_exists(&bare).await? {
            make(state, Origin::of(state, asset, &source).await?, &source, &bare).await?;
        }
    }
    removed_if_gone(state, asset).await
}

async fn make(state: &AppState, origin: Origin, source: &VideoSource, bare: &Path) -> Result<(), JobError> {
    let (Origin::Kept { size, .. } | Origin::Original { size, .. }) = origin else { return Ok(()) };
    make_room(state, size).await?;
    let media = state.media();
    match origin {
        Origin::Kept { path, .. } => media.copy_light_video(&path, VideoFacts::default(), bare).await?,
        Origin::Original { path, clip, .. } => {
            let probe = state.probes().get(media, source.sha256, &path, clip).await?;
            make_of_original(state, bare, async |file| {
                Ok(media.copy_bare_video(&path, clip, &probe, file).await.map(|()| true)?)
            })
            .await?;
        }
        Origin::Light(_) | Origin::Unmade(_) => {}
    }
    Ok(())
}

/// Makes room for a file of about `size` bytes, or fails until the disk has some. Files in use may take more than their
/// share for a while: whether another is made for a guest was decided before.
async fn make_room(state: &AppState, size: u64) -> Result<(), JobError> {
    if !state.space().fits_derived(needs(size)).await {
        return Err(Postponed.into());
    }
    let (derived, most) = (state.derived().clone(), state.space().most_bare().await);
    tokio::task::spawn_blocking(move || {
        std::fs::create_dir_all(derived.bare_dir())?;
        derived.make_bare_fit(most, size)
    })
    .await??;
    Ok(())
}

/// Where the photo drawn anew of what an asset shows lies once it is made; `None` for a video, and as long as an edit
/// is not drawn.
pub(crate) fn photo_path(derived: &Derived, asset: Uuid, subject: &Subject) -> Option<PathBuf> {
    let (source, raw) = match &subject.picture {
        Picture::Photo { source, .. } => (source.sha256.to_string(), source.raw),
        Picture::Edited(rendering) => (rendering.to_string(), RawProcess::Plain),
        Picture::Video(_) | Picture::Part { .. } | Picture::Awaited(_) | Picture::Missing => return None,
    };
    let taken = subject.known.taken.map(|(local, _)| local.strftime("%Y%m%dT%H%M%S").to_string());
    Some(derived.bare_photo_path(asset, &source, raw, taken.as_deref().unwrap_or("unknown")))
}

/// Draws the photo that `asset` shows in full size, with the time by the clock there, the artist and the copyright.
/// Where there is nothing to draw it from, whoever waits asks again and has that made first.
pub(super) async fn photo(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let subject = state.store().read(move |conn| subject::shown(conn, asset)).await?;
    if let Some(subject) = subject
        && let Some(path) = photo_path(state.derived(), asset, &subject)
        && !tokio::fs::try_exists(&path).await?
    {
        make_room(state, subject.shown.size).await?;
        let taken = subject.known.taken.map(|(local, _)| (local, None));
        let facts = Facts { taken, position: None, camera: None, credit: Some(&subject.known.credit) };
        let copy = PhotoCopy { edge: None, text: None, facts };
        match subject.picture {
            Picture::Photo { source, .. } => {
                let raw = serde_json::from_str(&source.metadata)?;
                let metadata = Metadata { parsed: elea_media::parse(&raw)?, raw };
                let original = edit::intact(state, source.sha256).await?;
                let source = PhotoSource::Original { path: &original, metadata: &metadata, raw: source.raw };
                state.media().copy_photo(source, copy, &path).await?;
            }
            Picture::Edited(rendering) => {
                let drawn = state.derived().edited_path(asset, rendering, None);
                if tokio::fs::try_exists(&drawn).await? {
                    state.media().copy_photo(PhotoSource::Made(&drawn), copy, &path).await?;
                }
            }
            Picture::Video(_) | Picture::Part { .. } | Picture::Awaited(_) | Picture::Missing => {}
        }
    }
    removed_if_gone(state, asset).await
}

/// The asset may have been deleted while its file was made.
async fn removed_if_gone(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}
