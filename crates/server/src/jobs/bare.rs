//! Light videos without what their files tell beside the picture and the sound, for those who see them through an album
//! alone. Phones and cameras write where they are into the files, some of them with every picture.

use std::io;
use std::path::{Path, PathBuf};

use elea_media::{Clip, Error as MediaError, VideoFacts};
use uuid::Uuid;

use super::{JobError, Postponed, trash};
use crate::db;
use crate::db::assets::VideoSource;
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

/// How much space it takes to make a bare video of one of `size` bytes, which is written more than once on the way.
pub(crate) fn needs(size: u64) -> u64 {
    size.saturating_mul(2)
}

/// Makes the one of the video that `asset` plays, unless there is nothing to make it of: whoever waits asks again and
/// has the light version made first.
pub(super) async fn run(state: &AppState, asset: Uuid) -> Result<(), JobError> {
    let source = state.store().read(move |conn| Ok::<_, Error>(db::assets::video_source(conn, asset)?)).await?;
    if let Some(source) = source {
        let bare = state.derived().bare_path(asset, source.sha256);
        if !tokio::fs::try_exists(&bare).await? {
            make(state, Origin::of(state, asset, &source).await?, &source, &bare).await?;
        }
    }
    if state.store().write(move |tx| trash::remove_derived_if_gone(tx, asset)).await? {
        state.jobs_queued();
    }
    Ok(())
}

async fn make(state: &AppState, origin: Origin, source: &VideoSource, bare: &Path) -> Result<(), JobError> {
    let (Origin::Kept { size, .. } | Origin::Original { size, .. }) = origin else { return Ok(()) };
    if !state.space().fits_derived(needs(size)).await {
        return Err(Postponed.into());
    }
    tokio::fs::create_dir_all(state.derived().bare_dir()).await?;
    let media = state.media();
    match origin {
        Origin::Kept { path, .. } => media.copy_light_video(&path, VideoFacts::default(), bare).await?,
        Origin::Original { path, clip, .. } => {
            let probe = state.probes().get(media, source.sha256, &path, clip).await?;
            media.copy_bare_video(&path, clip, &probe, bare).await?;
        }
        Origin::Light(_) | Origin::Unmade(_) => {}
    }
    Ok(())
}
