//! Making the copies that users pass on, one for each run, so that others who wait get their turn in between.

use std::path::PathBuf;

use elea_media::{CopyFormat, Cut, Facts, Metadata, PhotoCopy, PhotoSource, Recorded, VideoFacts};
use elea_protocol::Coordinates;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use uuid::Uuid;

use super::trim::uncopied;
use super::{CutVideo, DrawCopy, DrawEdit, Job, JobError, Priority, Transcode, edit, enqueue_at, is_coming};
use crate::copies::subject::{self, Picture, Subject};
use crate::copies::{Next, Outcome, Stop, Then};
use crate::db;
use crate::db::assets::{DisplaySource, VideoSource};
use crate::db::copies::Known;
use crate::db::jobs::Status;
use crate::derived::Rendition;
use crate::downloads;
use crate::export::names::Name;
use crate::originals::reach::{Away, Reach, Visit};
use crate::space;
use crate::state::AppState;

/// The longer side of a preview.
const PREVIEW_SIDE: u32 = 2048;
/// In seconds, how long an order waits whose videos are all still being made.
const LOOK_AGAIN: i64 = 2;

pub(super) async fn run(state: &AppState, copy: Uuid) -> Result<(), JobError> {
    let Some(next) = state.copies().next(copy) else { return Ok(()) };
    let reach = state.storage().reach();
    // Without them there are still copies of what the server made of a photo before.
    let visit = reach.visit().await.ok();
    let made = tokio::select! {
        made = make(state, &next) => made,
        () = reach.gone(), if visit.is_some() => Err(Away.into()),
        // What works on it ends with it, and what it wrote goes.
        () = next.unwanted() => return Ok(()),
    };
    let mut outcome = made.unwrap_or_else(|error| {
        tracing::warn!(asset = %next.asset, %error, "a copy could not be made");
        if space::ran_out(&*error) { Outcome::Stopped(Stop::NoSpace) } else { Outcome::Failed }
    });
    // The tools do not say why they could not read or write.
    if outcome == Outcome::Failed && is_away(reach, visit).await {
        outcome = Outcome::Stopped(Stop::Away);
    }
    if outcome == Outcome::Failed && !state.space().fits_derived(0).await {
        outcome = Outcome::Stopped(Stop::NoSpace);
    }
    drop(next);
    let recorder = state.clone();
    let then = tokio::task::spawn_blocking(move || recorder.copies().record(copy, outcome)).await?;
    let wait = match then {
        Then::AtOnce => 0,
        Then::Later => LOOK_AGAIN,
        Then::Never => return Ok(()),
    };
    let job = Job::DrawCopy(DrawCopy { copy });
    state.store().write(move |tx| enqueue_at(tx, &job, Priority::Edit, db::now() + wait)).await?;
    state.jobs_queued();
    Ok(())
}

/// Whether the originals are out of reach or were since `visit`.
async fn is_away(reach: &Reach, visit: Option<Visit>) -> bool {
    match visit {
        Some(visit) => reach.still(visit).await.is_err(),
        None => true,
    }
}

async fn make(state: &AppState, next: &Next) -> Result<Outcome, JobError> {
    if !state.space().fits_derived(0).await {
        return Ok(Outcome::Stopped(Stop::NoSpace));
    }
    let (user, asset) = (next.order.user, next.asset);
    let Some(subject) = state.store().read(move |conn| subject::of(conn, user, asset)).await? else {
        return Ok(Outcome::Failed);
    };
    let Subject { shown, known, picture } = subject;
    let work = Work { state, next, known };
    let made = match picture {
        Picture::Photo { source, has_preview } => work.photo(&source, has_preview).await?,
        Picture::Edited(rendering) => work.edited(rendering).await?,
        Picture::Video(source) => work.video(&source, None).await?,
        Picture::Part { source, cut, rendering } => work.video(&source, Some((cut, rendering))).await?,
        Picture::Awaited(job) => work.wait_for(job).await?,
        Picture::Missing => Copied::No(Outcome::Failed),
    };
    let (path, tag, extension, mime_type) = match made {
        Copied::Photo(path) => (path, next.order.longest_side.map(|side| side.to_string()), "jpg", "image/jpeg"),
        Copied::Streams(path, format) => (path, None, format.extension(), format.mime_type()),
        Copied::LightVideo(path) => (path, Some("light".to_owned()), "mp4", "video/mp4"),
        Copied::No(outcome) => return Ok(outcome),
    };
    let size = tokio::fs::metadata(&path).await?.len();
    if size > next.left {
        return Ok(Outcome::Stopped(Stop::TooLarge));
    }
    let name = Name { extension: Some(extension.to_owned()), ..downloads::name(asset, &shown) };
    let name = tag.map_or_else(|| name.clone(), |tag| name.tagged(&tag));
    Ok(Outcome::Made { path, name, size, mime_type, captured_local: shown.captured_local })
}

enum Copied {
    Photo(PathBuf),
    /// The picture and the sound of a video as they were recorded.
    Streams(PathBuf, CopyFormat),
    LightVideo(PathBuf),
    No(Outcome),
}

struct Work<'a> {
    state: &'a AppState,
    next: &'a Next,
    known: Known,
}

impl Work<'_> {
    fn out(&self, extension: &str) -> PathBuf {
        self.next.files.path().join(format!("{}.{extension}", self.next.asset))
    }

    async fn photo(&self, source: &DisplaySource, has_preview: bool) -> Result<Copied, JobError> {
        let preview = self.state.derived().path(self.next.asset, Rendition::Preview);
        if self.next.order.longest_side == Some(PREVIEW_SIDE) && has_preview && tokio::fs::try_exists(&preview).await? {
            return self.draw(PhotoSource::Made(&preview), None).await;
        }
        let raw = serde_json::from_str(&source.metadata)?;
        let metadata = Metadata { parsed: elea_media::parse(&raw)?, raw };
        let path = edit::intact(self.state, source.sha256).await?;
        self.draw(PhotoSource::Original { path: &path, metadata: &metadata }, self.next.order.longest_side).await
    }

    async fn edited(&self, rendering: Uuid) -> Result<Copied, JobError> {
        let asset = self.next.asset;
        let (rendition, edge) = match self.next.order.longest_side {
            Some(PREVIEW_SIDE) => (Some(Rendition::Preview), None),
            side => (None, side),
        };
        let path = self.state.derived().edited_path(asset, rendering, rendition);
        if !tokio::fs::try_exists(&path).await? {
            return self.wait_for(Job::DrawEdit(DrawEdit { asset })).await;
        }
        self.draw(PhotoSource::Made(&path), edge).await
    }

    async fn draw(&self, source: PhotoSource<'_>, edge: Option<u32>) -> Result<Copied, JobError> {
        let (order, out) = (&self.next.order, self.out("jpg"));
        let (taken, position) = self.told();
        let facts = Facts {
            taken: taken.map(|(local, offset)| (local, offset.map(Offset::seconds))),
            position,
            camera: None,
            credit: Some(&self.known.credit),
        };
        let copy = PhotoCopy { edge, text: order.text.as_ref(), facts };
        self.state.media().copy_photo(source, copy, &out).await?;
        Ok(Copied::Photo(out))
    }

    /// Copies a video or the `part` of it, for which there is a light video of its own. In full size that is how it was
    /// recorded, else or where that cannot be copied its light version. Both stand in for each other.
    async fn video(&self, source: &VideoSource, part: Option<(Cut, Uuid)>) -> Result<Copied, JobError> {
        let (derived, asset) = (self.state.derived(), self.next.asset);
        let is_full = self.next.order.longest_side.is_none();
        let cut = part.map(|(cut, _)| cut);
        if is_full
            && !self.next.light_only
            && let Some(copied) = self.streams(source, cut).await?
        {
            return Ok(copied);
        }
        let (light, job) = if let Some((_, rendering)) = part {
            (derived.trimmed_path(asset, rendering, None), Some(Job::CutVideo(CutVideo { asset })))
        } else {
            let is_light = tokio::fs::try_exists(derived.light_original_path(asset, source.sha256)).await?;
            let job = (!is_light).then_some(Job::Transcode(Transcode { asset }));
            (derived.transcode_path(asset, source.sha256), job)
        };
        if tokio::fs::try_exists(&light).await? {
            if let Some(stop) = self.stops(tokio::fs::metadata(&light).await?.len()).await {
                return Ok(Copied::No(Outcome::Stopped(stop)));
            }
            let out = self.out("mp4");
            self.state.media().copy_light_video(&light, self.video_facts(), &out).await?;
            return Ok(Copied::LightVideo(out));
        }
        if let Some(job) = job
            && self.comes(job).await?
        {
            return Ok(Copied::No(Outcome::Awaited { light_only: is_full }));
        }
        let copied = if is_full { None } else { self.streams(source, cut).await? };
        Ok(copied.unwrap_or(Copied::No(Outcome::Failed)))
    }

    /// `None` when they cannot be copied.
    async fn streams(&self, source: &VideoSource, cut: Option<Cut>) -> Result<Option<Copied>, JobError> {
        let (state, media) = (self.state, self.state.media());
        let original = state.storage().original_path(source.sha256);
        let probe = state.probes().get(media, source.sha256, &original, source.clip).await?;
        if !elea_media::copies_codec(&probe.video_codec) {
            return Ok(None);
        }
        if cut.is_none()
            && let Some(stop) = self.stops(tokio::fs::metadata(&original).await?.len()).await
        {
            return Ok(Some(Copied::No(Outcome::Stopped(stop))));
        }
        let out = self.out(probe.copy_format().extension());
        let copy = async {
            match media.copy_video(&original, &probe, cut, self.video_facts(), &out).await {
                Ok(format) => Ok(format),
                Err(error) => uncopied(self.next.asset, error).map(|()| None).map_err(JobError::from),
            }
        };
        // ffmpeg takes a file it can read no further for one that ends there.
        let format = state.storage().reach().judging(copy).await?;
        Ok(format.map(|format| Copied::Streams(out, format)))
    }

    /// When and where the asset was taken as far as the copy may tell. The offset from UTC goes with the place, for it
    /// says in which part of the world that is.
    fn told(&self) -> (Option<(DateTime, Option<Offset>)>, Option<Coordinates>) {
        let keep = self.next.order.keep_place;
        let taken = self.known.taken.map(|(local, offset)| (local, offset.filter(|_| keep)));
        (taken, self.known.position.filter(|_| keep))
    }

    fn video_facts(&self) -> VideoFacts {
        let (taken, position) = self.told();
        VideoFacts { recorded: taken.map(|(local, offset)| Recorded { local, offset }), position }
    }

    /// Why a video of `size` bytes cannot be copied. It is written twice on the way.
    async fn stops(&self, size: u64) -> Option<Stop> {
        if size > self.next.left {
            Some(Stop::TooLarge)
        } else {
            (!self.state.space().fits_derived(size.saturating_mul(2)).await).then_some(Stop::NoSpace)
        }
    }

    async fn wait_for(&self, job: Job) -> Result<Copied, JobError> {
        let comes = self.comes(job).await?;
        Ok(Copied::No(if comes { Outcome::Awaited { light_only: false } } else { Outcome::Failed }))
    }

    /// Whether what `job` makes is on its way, or was made by now. What failed before is not waited for.
    async fn comes(&self, job: Job) -> Result<bool, JobError> {
        let checked = job.clone();
        let status = self.state.store().read(move |conn| super::status(conn, &checked)).await?;
        let failed = matches!(status, Status::Queued { failed: true, .. });
        Ok(!failed && is_coming(self.state, job, Priority::Upload).await?)
    }
}
