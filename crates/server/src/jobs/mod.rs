//! Background work from the persistent job table.
//!
//! Each kind of work is a [`Job`] variant with a typed payload and one handler in [`handle`]. Jobs run with bounded
//! concurrency, most urgent first, are retried with growing delays and survive restarts: a job that was running when
//! the server stopped runs again.

use std::collections::HashMap;
use std::future::Future;
use std::num::NonZeroUsize;
use std::path::Path;
use std::time::Duration;

use elea_protocol::{SpaceLevel, SubjectKind};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tokio::task::{JoinError, JoinSet};
use uuid::Uuid;

use crate::db;
use crate::db::jobs::{Claimed, Eligible, Status};
use crate::error::Error;
use crate::originals::reach;
use crate::state::AppState;
use crate::{ml, scrub, snapshots};

pub mod bare;
mod clips;
pub mod codes;
pub mod contents;
mod copies;
mod derive;
mod duplicates;
mod edit;
mod expire_upload;
pub mod faces;
mod labels;
mod light;
mod places;
mod preview;
mod prune;
pub mod queues;
mod raws;
mod reading;
pub mod search;
mod subjects;
pub mod texts;
mod traits;
mod transcode;
mod trash;
mod trim;
pub mod trips;
mod unedited;

#[cfg(test)]
pub(crate) use places::run as find_places;

/// The error a handler fails with; its text is kept with the job.
pub type JobError = Box<dyn std::error::Error + Send + Sync>;

/// The error of a job that found too little space for its work. It runs again later as if it had not begun.
#[derive(Debug)]
struct Postponed;

impl std::fmt::Display for Postponed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("too little space is left for this now")
    }
}

impl std::error::Error for Postponed {}

/// After this many failed runs a job is not retried.
const MAX_ATTEMPTS: u32 = 5;
/// The first retry waits this long, each further one four times as long: 30 s, 2 min, 8 min, 32 min.
const RETRY_DELAY: i64 = 30;
/// How long running jobs may finish after shutdown was requested before they are stopped and queued again.
const GRACE: Duration = Duration::from_secs(5);
/// How long the runner waits after the database failed before it tries again.
const STORE_RETRY: Duration = Duration::from_secs(1);
/// How often the runner looks whether the space or the originals came back that some jobs wait for.
const RECHECK: Duration = Duration::from_secs(60);
/// How long a job waits that found too little space for itself.
const POSTPONED: i64 = 10 * 60;
const TRANSCODE: &str = "transcode";
const CUT_VIDEO: &str = "cut_video";
const DRAW_COPY: &str = "draw_copy";
const BARE_VIDEO: &str = "bare_video";
const BARE_PHOTO: &str = "bare_photo";
/// The kinds that may take long, so they never take every place.
const LONG_KINDS: [&str; 2] = [TRANSCODE, CUT_VIDEO];
/// The kinds that make files for those who see an album alone.
const BARE_KINDS: [&str; 2] = [BARE_VIDEO, BARE_PHOTO];
/// Jobs that write derived files or what is made from them, which can wait for space. Copies to pass on are none of them:
/// they look themselves, so that whoever waits for them is told.
const DERIVED_KINDS: [&str; 19] = [
    "derive",
    "preview_resource",
    "draw_unedited",
    "draw_edit",
    TRANSCODE,
    CUT_VIDEO,
    "copy_part",
    BARE_VIDEO,
    BARE_PHOTO,
    "download_models",
    "embed",
    "download_face_models",
    "find_faces",
    "download_text_models",
    "download_subject_model",
    "download_sky_models",
    "read_texts",
    "read_codes",
    "check_guest_files",
];
/// Jobs that bring in originals, which wait once uploads are refused.
const ORIGINAL_KINDS: [&str; 1] = ["immich_import"];
/// Jobs that read or change the originals or what is to become some, which wait while they are out of reach. Copies to
/// pass on are none of them, as with the space.
const NEEDING_ORIGINALS: [&str; 22] = [
    "derive",
    "preview_resource",
    "draw_unedited",
    "draw_light",
    "draw_edit",
    "immich_import",
    "import",
    "expire_upload",
    TRANSCODE,
    CUT_VIDEO,
    "copy_part",
    BARE_VIDEO,
    BARE_PHOTO,
    "tidy_imports",
    "remove_files",
    "copy_snapshots",
    "scrub",
    "find_clips",
    "find_traits",
    "find_raws_to_redraw",
    "check_guest_files",
    "tidy_guests",
];
/// How long a job waits, in seconds, whose originals went out of reach under it.
const AWAY: i64 = 10;
/// How long a job waits, in seconds, that `elea-ml` stopped answering because of something else.
const INTERRUPTED: i64 = 10;
/// How often the maintenance jobs are queued.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// A unit of background work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// Render an asset's thumbnail and preview and compute its thumbhash and perceptual hash.
    Derive(Derive),
    /// Render the preview of a photo among an asset's resources that the asset does not show.
    PreviewResource(PreviewResource),
    /// Make a photo of an asset a JPEG in full size, for clients that cannot read its file, or a preview for editors.
    DrawUnedited(DrawUnedited),
    /// Develop the RAW of a photo for editors and find how the picture of the photo comes from it.
    DrawLight(DrawLight),
    /// Draw the edit of a photo, or remove what was drawn once it has none.
    DrawEdit(DrawEdit),
    /// Import what is new or changed in the Immich account of a source.
    ImmichImport(ImmichImport),
    /// Go on with an import of files a user brought.
    Import(Import),
    /// Import what is new in the folder an admin chose.
    FolderImport,
    /// Remove a resumable upload once it expired, or look again when it was used meanwhile.
    ExpireUpload(ExpireUpload),
    /// Make the light version of the video an asset plays, unless that is light itself.
    Transcode(Transcode),
    /// Make the video of the part that a trimmed video shows, or remove what was made once it shows all of it.
    CutVideo(CutVideo),
    /// Copy that part as it was recorded, for a download.
    CopyPart(CopyPart),
    /// Make a light video without what its file tells, for those who see it through an album alone.
    BareVideo(BareVideo),
    /// Draw a photo anew without what its file tells, for guests who download it.
    BarePhoto(BarePhoto),
    /// Make the next of the copies that a user passes on.
    DrawCopy(DrawCopy),
    /// Queue the light versions that are missing.
    FindHeavyVideos,
    /// Forget old applied commands, tombstones and notices.
    Prune,
    /// Forget imports that expired and remove the files they left.
    TidyImports,
    /// Purge the assets whose time in the trash ran out.
    PurgeTrash,
    /// Remove the files of purged assets.
    RemoveFiles,
    /// Write a snapshot of the database when snapshots are on.
    Snapshot,
    /// Copy the snapshots that are missing there to the originals.
    CopySnapshots,
    /// Read the next slice of originals and record what is missing or damaged.
    Scrub,
    /// Look for duplicates of the assets whose perceptual hash or library changed since they were checked.
    FindDuplicates,
    /// Look up the place of the assets whose position may have changed since it was looked up.
    FindPlaces,
    /// Look for trips in what each user sees.
    FindTrips,
    /// Look for the video inside the photos stored before the server did so on arrival.
    FindClips,
    /// Find out what kind of photo the assets stored before the server did so on arrival are.
    FindTraits,
    /// Look for the RAWs to be developed anew among those stored before there was a better way.
    FindRawsToRedraw,
    /// Read the stars and keywords of the assets stored before the server did so on arrival.
    ReadLabels,
    /// Download the files of the search model that are missing or damaged.
    DownloadModels,
    /// Embed the thumbnails of the assets that have no embedding of the search model.
    Embed,
    /// Find out what the photos show whose embedding the current rule has not looked at.
    SortContents,
    /// Download the files of the face models that are missing or damaged.
    DownloadFaceModels,
    /// Look for faces in the photos the face models have not looked at.
    FindFaces,
    /// Find out who the new faces are.
    GroupFaces,
    /// Remove the cut-outs of every face, after the faces were deleted.
    RemoveFaceImages,
    /// Download the files of the text models that are missing or damaged.
    DownloadTextModels,
    /// Download the file of the subject model if it is missing or damaged.
    DownloadSubjectModel,
    /// The same for the models that find the sky.
    DownloadSkyModels,
    /// Read the text in the photos the text models have not read.
    ReadTexts,
    /// Read the QR codes in the photos the reader has not looked at.
    ReadCodes,
    /// Look into the next file a guest sent.
    CheckGuestFiles,
    /// Let go the files of guests that stopped arriving or whose time ran out.
    TidyGuests,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Derive {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewResource {
    pub asset: Uuid,
    pub resource: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrawUnedited {
    pub asset: Uuid,
    pub resource: Uuid,
    /// Only its preview, in the colours of its file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preview: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrawLight {
    pub asset: Uuid,
    /// The photo among its files that the light is to lie under.
    pub resource: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrawEdit {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImmichImport {
    pub source: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Import {
    pub import: Uuid,
}

/// The payload of jobs without parameters.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

/// Work through what is there already, which gives way to everything else. Queued like [`MAINTENANCE`].
const CATCHING_UP: [Job; 3] = [Job::SortContents, Job::ReadCodes, Job::FindRawsToRedraw];

/// Maintenance that runs regularly, at backlog priority.
const MAINTENANCE: [Job; 14] = [
    Job::Prune,
    Job::TidyImports,
    Job::PurgeTrash,
    Job::RemoveFiles,
    Job::FindDuplicates,
    Job::FindPlaces,
    Job::FindTrips,
    Job::FindClips,
    Job::FindTraits,
    Job::ReadLabels,
    Job::Embed,
    Job::FindFaces,
    Job::ReadTexts,
    Job::TidyGuests,
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpireUpload {
    pub upload: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Transcode {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CutVideo {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyPart {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrawCopy {
    pub copy: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BareVideo {
    pub asset: Uuid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BarePhoto {
    pub asset: Uuid,
}

impl Job {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::Derive(_) => "derive",
            Self::PreviewResource(_) => "preview_resource",
            Self::DrawUnedited(_) => "draw_unedited",
            Self::DrawLight(_) => "draw_light",
            Self::DrawEdit(_) => "draw_edit",
            Self::ImmichImport(_) => "immich_import",
            Self::Import(_) => "import",
            Self::FolderImport => "folder_import",
            Self::ExpireUpload(_) => "expire_upload",
            Self::Transcode(_) => TRANSCODE,
            Self::CutVideo(_) => CUT_VIDEO,
            Self::CopyPart(_) => "copy_part",
            Self::BareVideo(_) => BARE_VIDEO,
            Self::BarePhoto(_) => BARE_PHOTO,
            Self::DrawCopy(_) => DRAW_COPY,
            Self::FindHeavyVideos => "find_heavy_videos",
            Self::Prune => "prune",
            Self::TidyImports => "tidy_imports",
            Self::PurgeTrash => "purge_trash",
            Self::RemoveFiles => "remove_files",
            Self::Snapshot => "snapshot",
            Self::CopySnapshots => "copy_snapshots",
            Self::Scrub => "scrub",
            Self::FindDuplicates => "find_duplicates",
            Self::FindPlaces => "find_places",
            Self::FindTrips => "find_trips",
            Self::FindClips => "find_clips",
            Self::FindTraits => "find_traits",
            Self::FindRawsToRedraw => "find_raws_to_redraw",
            Self::ReadLabels => "read_labels",
            Self::DownloadModels => "download_models",
            Self::Embed => "embed",
            Self::SortContents => "sort_contents",
            Self::DownloadFaceModels => "download_face_models",
            Self::FindFaces => "find_faces",
            Self::GroupFaces => "group_faces",
            Self::RemoveFaceImages => "remove_face_images",
            Self::DownloadTextModels => "download_text_models",
            Self::DownloadSubjectModel => "download_subject_model",
            Self::DownloadSkyModels => "download_sky_models",
            Self::ReadTexts => "read_texts",
            Self::ReadCodes => "read_codes",
            Self::CheckGuestFiles => "check_guest_files",
            Self::TidyGuests => "tidy_guests",
        }
    }

    fn payload(&self) -> serde_json::Result<String> {
        match self {
            Self::Derive(payload) => serde_json::to_string(payload),
            Self::PreviewResource(payload) => serde_json::to_string(payload),
            Self::DrawUnedited(payload) => serde_json::to_string(payload),
            Self::DrawLight(payload) => serde_json::to_string(payload),
            Self::DrawEdit(payload) => serde_json::to_string(payload),
            Self::ImmichImport(payload) => serde_json::to_string(payload),
            Self::Import(payload) => serde_json::to_string(payload),
            Self::ExpireUpload(payload) => serde_json::to_string(payload),
            Self::Transcode(payload) => serde_json::to_string(payload),
            Self::CutVideo(payload) => serde_json::to_string(payload),
            Self::CopyPart(payload) => serde_json::to_string(payload),
            Self::BareVideo(payload) => serde_json::to_string(payload),
            Self::BarePhoto(payload) => serde_json::to_string(payload),
            Self::DrawCopy(payload) => serde_json::to_string(payload),
            Self::FolderImport
            | Self::FindHeavyVideos
            | Self::Prune
            | Self::TidyImports
            | Self::PurgeTrash
            | Self::RemoveFiles
            | Self::Snapshot
            | Self::CopySnapshots
            | Self::Scrub
            | Self::FindDuplicates
            | Self::FindPlaces
            | Self::FindTrips
            | Self::FindClips
            | Self::FindTraits
            | Self::FindRawsToRedraw
            | Self::ReadLabels
            | Self::DownloadModels
            | Self::Embed
            | Self::SortContents
            | Self::DownloadFaceModels
            | Self::FindFaces
            | Self::GroupFaces
            | Self::RemoveFaceImages
            | Self::DownloadTextModels
            | Self::DownloadSubjectModel
            | Self::DownloadSkyModels
            | Self::ReadTexts
            | Self::ReadCodes
            | Self::CheckGuestFiles
            | Self::TidyGuests => serde_json::to_string(&Empty {}),
        }
    }

    fn parse(kind: &str, payload: &str) -> Result<Self, JobError> {
        let unit = |job| serde_json::from_str::<Empty>(payload).map(|Empty {}| job).map_err(JobError::from);
        match kind {
            "derive" => Ok(Self::Derive(serde_json::from_str(payload)?)),
            "preview_resource" => Ok(Self::PreviewResource(serde_json::from_str(payload)?)),
            "draw_unedited" => Ok(Self::DrawUnedited(serde_json::from_str(payload)?)),
            "draw_light" => Ok(Self::DrawLight(serde_json::from_str(payload)?)),
            "draw_edit" => Ok(Self::DrawEdit(serde_json::from_str(payload)?)),
            "immich_import" => Ok(Self::ImmichImport(serde_json::from_str(payload)?)),
            "import" => Ok(Self::Import(serde_json::from_str(payload)?)),
            "expire_upload" => Ok(Self::ExpireUpload(serde_json::from_str(payload)?)),
            TRANSCODE => Ok(Self::Transcode(serde_json::from_str(payload)?)),
            CUT_VIDEO => Ok(Self::CutVideo(serde_json::from_str(payload)?)),
            "copy_part" => Ok(Self::CopyPart(serde_json::from_str(payload)?)),
            BARE_VIDEO => Ok(Self::BareVideo(serde_json::from_str(payload)?)),
            BARE_PHOTO => Ok(Self::BarePhoto(serde_json::from_str(payload)?)),
            DRAW_COPY => Ok(Self::DrawCopy(serde_json::from_str(payload)?)),
            "folder_import" => unit(Self::FolderImport),
            "find_heavy_videos" => unit(Self::FindHeavyVideos),
            "prune" => unit(Self::Prune),
            "tidy_imports" => unit(Self::TidyImports),
            "purge_trash" => unit(Self::PurgeTrash),
            "remove_files" => unit(Self::RemoveFiles),
            "snapshot" => unit(Self::Snapshot),
            "copy_snapshots" => unit(Self::CopySnapshots),
            "scrub" => unit(Self::Scrub),
            "find_duplicates" => unit(Self::FindDuplicates),
            "find_places" => unit(Self::FindPlaces),
            "find_trips" => unit(Self::FindTrips),
            "find_clips" => unit(Self::FindClips),
            "find_traits" => unit(Self::FindTraits),
            "find_raws_to_redraw" => unit(Self::FindRawsToRedraw),
            "read_labels" => unit(Self::ReadLabels),
            "download_models" => unit(Self::DownloadModels),
            "embed" => unit(Self::Embed),
            "sort_contents" => unit(Self::SortContents),
            "download_face_models" => unit(Self::DownloadFaceModels),
            "find_faces" => unit(Self::FindFaces),
            "group_faces" => unit(Self::GroupFaces),
            "remove_face_images" => unit(Self::RemoveFaceImages),
            "download_text_models" => unit(Self::DownloadTextModels),
            "download_subject_model" => unit(Self::DownloadSubjectModel),
            "download_sky_models" => unit(Self::DownloadSkyModels),
            "read_texts" => unit(Self::ReadTexts),
            "read_codes" => unit(Self::ReadCodes),
            "check_guest_files" => unit(Self::CheckGuestFiles),
            "tidy_guests" => unit(Self::TidyGuests),
            _ => Err(format!("unknown job kind {kind}").into()),
        }
    }
}

/// How urgent a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// For the edits of photos, the trims of videos and copies to pass on, whose user looks on. One of them starts even
    /// while as many jobs run as may, where the memory takes it.
    Edit,
    /// For what a user just added or is looking at.
    Upload,
    /// For the light versions of videos that just arrived, and for what guests of an album link look at.
    Arrived,
    /// For work nobody waits for, such as the copies a member keeps when leaving the shared library, or an import.
    Backlog,
    /// For the light versions of the videos that came with such work or were there before.
    Idle,
}

impl Priority {
    fn value(self) -> i64 {
        match self {
            Self::Edit => -10,
            Self::Upload => 0,
            Self::Arrived => 5,
            Self::Backlog => 10,
            Self::Idle => 20,
        }
    }
}

/// Queues `job` in the caller's transaction. Call [`AppState::jobs_queued`] once it is committed.
pub fn enqueue(conn: &Connection, job: &Job, priority: Priority) -> Result<(), Error> {
    let now = db::now();
    enqueue_at(conn, job, priority, now)
}

/// Queues `job` to run from `run_after`, in Unix seconds, in the caller's transaction. Call
/// [`AppState::jobs_queued`] once it is committed, so the runner looks at its next start again.
pub fn enqueue_at(conn: &Connection, job: &Job, priority: Priority, run_after: i64) -> Result<(), Error> {
    let payload = job.payload().map_err(Error::internal)?;
    db::jobs::enqueue(conn, job.kind(), &payload, priority.value(), run_after, db::now())?;
    Ok(())
}

/// Queues what is made of an asset that shows another file than before: its pictures and, after them, the light
/// version of its video.
pub fn enqueue_derived(conn: &Connection, asset: Uuid, priority: Priority) -> Result<(), Error> {
    enqueue(conn, &Job::Derive(Derive { asset }), priority)?;
    if db::assets::plays(conn, asset)? {
        let behind = if priority < Priority::Backlog { Priority::Arrived } else { Priority::Idle };
        enqueue(conn, &Job::Transcode(Transcode { asset }), behind)?;
    }
    Ok(())
}

/// Where `job` stands in the queue.
pub fn status(conn: &Connection, job: &Job) -> Result<db::jobs::Status, Error> {
    let payload = job.payload().map_err(Error::internal)?;
    Ok(db::jobs::status(conn, job.kind(), &payload)?)
}

/// Takes `job` out of the queue; a run in progress finishes.
pub fn cancel(conn: &Connection, job: &Job) -> Result<(), Error> {
    let payload = job.payload().map_err(Error::internal)?;
    db::jobs::delete_queued(conn, job.kind(), &payload)?;
    Ok(())
}

/// Moves `job` up to `priority` when it is queued at a lower one.
pub fn raise(conn: &Connection, job: &Job, priority: Priority) -> Result<(), Error> {
    let payload = job.payload().map_err(Error::internal)?;
    db::jobs::raise(conn, job.kind(), &payload, priority.value())?;
    Ok(())
}

/// Whether `status` is a queued job waiting at a lower priority than `priority`.
pub fn waits_behind(status: db::jobs::Status, priority: Priority) -> bool {
    matches!(status, db::jobs::Status::Queued { priority: queued, .. } if queued > priority.value())
}

/// Has the missing files made that `job` makes, at `priority` or a more urgent one that it has already; `false` when
/// they cannot be, and an error while that has to wait for originals that are out of reach.
pub async fn is_coming(state: &AppState, job: Job, priority: Priority) -> Result<bool, Error> {
    let waits = is_kept_from(state, &job);
    let checked = job.clone();
    let status = state.store().read(move |conn| status(conn, &checked)).await?;
    match status {
        // Copies of a member who left wait in the backlog; one a client asks for moves up.
        Status::Queued { .. } if waits_behind(status, priority) => {
            state.store().write(move |tx| raise(tx, &job, priority)).await?;
        }
        Status::Queued { .. } | Status::Running => {}
        Status::Failed => return Ok(false),
        Status::Absent => {
            state.store().write(move |tx| enqueue(tx, &job, priority)).await?;
            state.jobs_queued();
        }
    }
    if waits { Err(Error::OriginalsAway) } else { Ok(true) }
}

/// Whether `job` has to wait for originals that are out of reach.
pub fn is_kept_from(state: &AppState, job: &Job) -> bool {
    NEEDING_ORIGINALS.contains(&job.kind()) && !state.storage().reach().is_here()
}

/// Runs jobs until `shutdown` completes, as many at once as the media tools allow, and queues the maintenance jobs at
/// start and every hour.
pub async fn run(state: AppState, shutdown: impl Future<Output = ()>) {
    prepare(&state).await;
    // Once is enough: what arrives from now on queues its light version itself.
    if let Err(error) = state.store().write(|tx| enqueue(tx, &Job::FindHeavyVideos, Priority::Idle)).await {
        tracing::error!(%error, "cannot look for videos without a light version");
    }
    // An update made one before anything ran, and the last ones may have missed the originals.
    if let Err(error) = snapshots::request_copies(&state).await {
        tracing::error!(%error, "cannot copy the snapshots to the originals");
    }
    let limits = state.media().limits();
    let runner = Runner { concurrency: limits.jobs, place_for_edit: limits.room_for_another, grace: GRACE };
    let maintenance = tokio::spawn(schedule_maintenance(state.clone()));
    runner.run(state, handle, shutdown).await;
    maintenance.abort();
}

/// Looks at the models of what is turned on, and downloads those that are missing.
pub(crate) async fn prepare(state: &AppState) {
    search::prepare(state).await;
    faces::prepare(state).await;
    texts::prepare(state).await;
    subjects::prepare(state).await;
}

/// Runs `job` at once, outside the queue.
#[cfg(test)]
pub(crate) async fn run_now(state: &AppState, job: Job) -> Result<(), JobError> {
    handle(state.clone(), job).await
}

async fn handle(state: AppState, job: Job) -> Result<(), JobError> {
    if NEEDING_ORIGINALS.contains(&job.kind()) {
        let storage = state.storage().clone();
        return storage.reach().using(Box::pin(perform(state, job))).await;
    }
    perform(state, job).await
}

/// Lets `work` make a file of an original, and puts it at `path` once it is known that the original was within reach all
/// along: ffmpeg takes a file it can read no further for one that ends there. Returns whether `work` made one.
async fn make_of_original(
    state: &AppState,
    path: &Path,
    work: impl AsyncFnOnce(&Path) -> Result<bool, JobError>,
) -> Result<bool, JobError> {
    let dir = tempfile::tempdir_in(state.derived().tmp_dir())?;
    let file = dir.path().join("made");
    let is_made = state.storage().reach().judging(work(&file)).await?;
    if is_made {
        tokio::fs::rename(&file, path).await?;
    }
    Ok(is_made)
}

async fn perform(state: AppState, job: Job) -> Result<(), JobError> {
    match job {
        Job::Derive(Derive { asset }) => derive::run(&state, asset).await,
        Job::PreviewResource(PreviewResource { asset, resource }) => preview::run(&state, asset, resource).await,
        Job::DrawUnedited(draw) => unedited::run(&state, draw).await,
        Job::DrawLight(draw) => light::run(&state, draw).await,
        Job::DrawEdit(DrawEdit { asset }) => edit::run(&state, asset).await,
        Job::ImmichImport(ImmichImport { source }) => crate::immich::import::run(&state, source).await,
        Job::Import(Import { import }) => crate::imports::work(&state, import).await,
        Job::FolderImport => Ok(crate::imports::automatic::start(&state).await?),
        Job::ExpireUpload(ExpireUpload { upload }) => expire_upload::run(&state, upload).await,
        Job::Transcode(Transcode { asset }) => transcode::run(&state, asset).await,
        Job::CutVideo(CutVideo { asset }) => trim::run(&state, asset).await,
        Job::CopyPart(CopyPart { asset }) => trim::copy(&state, asset).await,
        Job::BareVideo(BareVideo { asset }) => bare::video(&state, asset).await,
        Job::BarePhoto(BarePhoto { asset }) => bare::photo(&state, asset).await,
        Job::DrawCopy(DrawCopy { copy }) => copies::run(&state, copy).await,
        Job::FindHeavyVideos => transcode::find(&state).await,
        Job::Prune => prune::run(&state).await,
        Job::TidyImports => Ok(crate::imports::tidy(&state).await?),
        Job::PurgeTrash => trash::purge(&state).await,
        Job::RemoveFiles => trash::remove_files(&state).await,
        Job::Snapshot => snapshot(&state).await,
        Job::CopySnapshots => snapshots::copy_to_originals(&state).await,
        Job::Scrub => Ok(scrub::run(&state).await?),
        Job::FindDuplicates => duplicates::run(&state).await,
        Job::FindPlaces => places::run(&state).await,
        Job::FindTrips => trips::run(&state).await,
        Job::FindClips => clips::run(&state).await,
        Job::FindTraits => traits::run(&state).await,
        Job::FindRawsToRedraw => raws::run(&state).await,
        Job::ReadLabels => labels::run(&state).await,
        Job::DownloadModels => search::download(&state).await,
        Job::Embed => search::embed(&state).await,
        Job::SortContents => contents::sort(&state).await,
        Job::DownloadFaceModels => faces::download(&state).await,
        Job::FindFaces => faces::find(&state).await,
        Job::GroupFaces => faces::group(&state).await,
        Job::RemoveFaceImages => faces::remove_images(&state).await,
        Job::DownloadTextModels => texts::download(&state).await,
        Job::DownloadSubjectModel => subjects::download(&state, SubjectKind::Subject).await,
        Job::DownloadSkyModels => subjects::download(&state, SubjectKind::Sky).await,
        Job::ReadTexts => texts::read(&state).await,
        Job::ReadCodes => codes::read(&state).await,
        Job::CheckGuestFiles => crate::guests::check_next(&state).await,
        Job::TidyGuests => Ok(crate::guests::tidy(&state).await?),
    }
}

async fn schedule_maintenance(state: AppState) {
    let mut interval = tokio::time::interval(MAINTENANCE_INTERVAL);
    loop {
        interval.tick().await;
        let queued = state
            .store()
            .write(|tx| {
                MAINTENANCE.iter().try_for_each(|job| enqueue(tx, job, Priority::Backlog))?;
                CATCHING_UP.iter().try_for_each(|job| enqueue(tx, job, Priority::Idle))
            })
            .await;
        match queued {
            Ok(()) => state.jobs_queued(),
            Err(error) => tracing::error!(%error, "cannot queue the maintenance jobs"),
        }
    }
}

async fn snapshot(state: &AppState) -> Result<(), JobError> {
    if state.store().read(|conn| Ok::<_, Error>(db::settings::get(conn)?)).await?.snapshots_enabled {
        snapshots::make(state).await?;
    }
    Ok(())
}

struct Runner {
    concurrency: NonZeroUsize,
    /// Whether one edit may run beside `concurrency` jobs.
    place_for_edit: bool,
    grace: Duration,
}

/// The least urgent jobs that may start next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Room {
    any: Priority,
    /// For transcodes, none of which may start without it.
    transcode: Option<Priority>,
}

impl Runner {
    /// What may start beside the jobs that run, if anything. Transcodes may take minutes, so there is always a place for
    /// other work: they leave one free, or let one job run beside them where there is only one. Only one runs at a time
    /// of those nobody waits for.
    fn room<'a>(&self, running: impl Iterator<Item = &'a Claimed>) -> Option<Room> {
        let (mut jobs, mut transcodes) = (0, 0);
        for job in running {
            jobs += 1;
            transcodes += usize::from(LONG_KINDS.contains(&job.kind.as_str()));
        }
        let places = self.concurrency.get();
        if jobs < places {
            let transcode = match transcodes {
                0 => Some(Priority::Idle),
                _ if transcodes + 1 < places => Some(Priority::Upload),
                _ => None,
            };
            Some(Room { any: Priority::Idle, transcode })
        } else if jobs == transcodes {
            Some(Room { any: Priority::Idle, transcode: None })
        } else if jobs == places && self.place_for_edit {
            Some(Room { any: Priority::Edit, transcode: None })
        } else {
            None
        }
    }

    async fn run<H, F>(&self, state: AppState, handler: H, shutdown: impl Future<Output = ()>)
    where
        H: Fn(AppState, Job) -> F,
        F: Future<Output = Result<(), JobError>> + Send + 'static,
    {
        let now = db::now();
        if let Err(error) = state.store().write(move |tx| Ok::<_, Error>(db::jobs::requeue_running(tx, now)?)).await {
            tracing::error!(%error, "cannot queue the jobs that were running again");
        }
        let mut running = JoinSet::new();
        let mut claimed: HashMap<tokio::task::Id, Claimed> = HashMap::new();
        let mut copied_last = false;
        tokio::pin!(shutdown);
        loop {
            let mut wait = None;
            while let Some(room) = self.room(claimed.values()) {
                let now = db::now();
                let mut eligible = eligible(&state, room).await;
                // Whoever goes through an album asks for many, and nothing of the household waits for them.
                if claimed.values().any(|job| BARE_KINDS.contains(&job.kind.as_str())) {
                    eligible.waiting.extend(BARE_KINDS);
                }
                let first = without_copies(&eligible);
                if claimed.values().any(|job| job.kind == DRAW_COPY) {
                    eligible.waiting.push(DRAW_COPY);
                }
                let next = eligible.clone();
                let claim = state.store().write(move |tx| {
                    if copied_last && let Some(job) = db::jobs::claim(tx, &first, now)? {
                        return Ok::<_, Error>(Some(job));
                    }
                    Ok(db::jobs::claim(tx, &next, now)?)
                });
                let claim = claim.await;
                if let Ok(Some(job)) = &claim {
                    copied_last = job.kind == DRAW_COPY;
                }
                match claim {
                    Ok(Some(job)) => match Job::parse(&job.kind, &job.payload) {
                        Ok(parsed) => {
                            let task = running.spawn(handler(state.clone(), parsed));
                            claimed.insert(task.id(), job);
                        }
                        Err(error) => finish(&state, &job, Err(error), false).await,
                    },
                    Ok(None) => {
                        wait = next_due(&state, eligible).await;
                        break;
                    }
                    Err(error) => {
                        tracing::error!(%error, "cannot take the next job");
                        wait = Some(STORE_RETRY);
                        break;
                    }
                }
            }
            tokio::select! {
                () = &mut shutdown => break,
                Some(done) = running.join_next_with_id(), if !running.is_empty() => {
                    complete(&state, &mut claimed, done).await;
                }
                () = state.wait_for_jobs() => {}
                () = tokio::time::sleep(wait.unwrap_or_default()), if wait.is_some() => {}
            }
        }
        let drained = tokio::time::timeout(self.grace, async {
            while let Some(done) = running.join_next_with_id().await {
                complete(&state, &mut claimed, done).await;
            }
        })
        .await;
        if drained.is_err() {
            running.abort_all();
            while let Some(done) = running.join_next_with_id().await {
                complete(&state, &mut claimed, done).await;
            }
        }
    }
}

/// The jobs that may start while there is `room`.
async fn eligible(state: &AppState, room: Room) -> Eligible {
    Eligible {
        waiting: waiting(state).await,
        least: room.any.value(),
        least_of_kinds: (&LONG_KINDS, room.transcode.map(Priority::value)),
        least_of_paused: Priority::Upload.value(),
    }
}

/// What goes before the next copy to pass on. Hundreds may be wanted at once, so one is made at a time, and after each
/// one it is the turn of what a user just added, though that is less urgent.
fn without_copies(eligible: &Eligible) -> Eligible {
    let mut first = eligible.clone();
    first.waiting.push(DRAW_COPY);
    first.least = first.least.min(Priority::Upload.value());
    first
}

/// The kinds of job that wait until there is more space, or the originals are back.
async fn waiting(state: &AppState) -> Vec<&'static str> {
    let mut kinds = without_space(state).await;
    kinds.extend(without_originals(state));
    kinds
}

async fn without_space(state: &AppState) -> Vec<&'static str> {
    let (data, derived) = state.space().levels().await;
    let mut kinds = Vec::new();
    if derived >= SpaceLevel::DerivedWaits {
        kinds.extend(DERIVED_KINDS);
    }
    if data >= SpaceLevel::Full {
        kinds.extend(ORIGINAL_KINDS);
    }
    kinds
}

fn without_originals(state: &AppState) -> &'static [&'static str] {
    if state.storage().reach().is_here() { &[] } else { &NEEDING_ORIGINALS }
}

/// How long until the next of the `eligible` jobs is due; `None` when there is none and no kind of job has to wait.
async fn next_due(state: &AppState, eligible: Eligible) -> Option<Duration> {
    let recheck = (!eligible.waiting.is_empty()).then_some(RECHECK);
    match state.store().read(move |conn| Ok::<_, Error>(db::jobs::next_run_after(conn, &eligible)?)).await {
        Ok(next) => {
            let due = next.map(|at| Duration::from_secs(u64::try_from(at - db::now()).unwrap_or(0)));
            due.into_iter().chain(recheck).min()
        }
        Err(error) => {
            tracing::error!(%error, "cannot look up the next job");
            Some(STORE_RETRY)
        }
    }
}

type Done = Result<(tokio::task::Id, Result<(), JobError>), JoinError>;

async fn complete(state: &AppState, claimed: &mut HashMap<tokio::task::Id, Claimed>, done: Done) {
    let (id, result) = match done {
        Ok((id, result)) => (id, result),
        Err(error) => {
            let id = error.id();
            if error.is_cancelled() {
                if let Some(job) = claimed.remove(&id) {
                    release(state, &job).await;
                }
                return;
            }
            (id, Err(JobError::from("the job panicked")))
        }
    };
    if let Some(job) = claimed.remove(&id) {
        finish(state, &job, result, true).await;
    }
}

/// Records the result of a run. Only a failure the job may recover from (`retry`) is tried again.
async fn finish(state: &AppState, job: &Claimed, result: Result<(), JobError>, retry: bool) {
    let id = job.id;
    let now = db::now();
    let outcome = match result {
        Ok(()) => state.store().write(move |tx| Ok::<_, Error>(db::jobs::succeed(tx, id)?)).await,
        Err(error) if error.is::<Postponed>() => {
            tracing::warn!(job = %id, kind = job.kind, "job waits for more space");
            state.store().write(move |tx| Ok::<_, Error>(db::jobs::release(tx, id, now + POSTPONED, now)?)).await
        }
        Err(error) if reach::is_away(&*error) => {
            tracing::warn!(job = %id, kind = job.kind, "job waits for the originals");
            state.store().write(move |tx| Ok::<_, Error>(db::jobs::release(tx, id, now + AWAY, now)?)).await
        }
        Err(error) if matches!(error.downcast_ref(), Some(ml::Failure::Interrupted(_))) => {
            tracing::warn!(job = %id, kind = job.kind, "job was interrupted and runs again");
            state.store().write(move |tx| Ok::<_, Error>(db::jobs::release(tx, id, now + INTERRUPTED, now)?)).await
        }
        Err(error) => {
            let retry_at = (retry && job.attempts < MAX_ATTEMPTS).then(|| now + retry_delay(job.attempts));
            let message = error.to_string();
            tracing::warn!(job = %id, kind = job.kind, attempts = job.attempts, error = message, retry = retry_at.is_some(), "job failed");
            state.store().write(move |tx| Ok::<_, Error>(db::jobs::fail(tx, id, &message, retry_at, now)?)).await
        }
    };
    if let Err(error) = outcome {
        tracing::error!(job = %id, %error, "cannot record the result of a job");
    }
}

async fn release(state: &AppState, job: &Claimed) {
    let (id, now) = (job.id, db::now());
    if let Err(error) = state.store().write(move |tx| Ok::<_, Error>(db::jobs::release(tx, id, now, now)?)).await {
        tracing::error!(job = %id, %error, "cannot queue a stopped job again");
    }
}

fn retry_delay(attempts: u32) -> i64 {
    RETRY_DELAY.saturating_mul(4_i64.saturating_pow(attempts.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::time::Duration;

    use tokio::sync::{Semaphore, mpsc, oneshot};
    use uuid::Uuid;

    use super::{
        BARE_VIDEO, BarePhoto, BareVideo, CopyPart, CutVideo, Derive, DrawCopy, DrawEdit, DrawLight, DrawUnedited,
        Import, Job, JobError, PreviewResource, Priority, Room, Runner, TRANSCODE, Transcode, enqueue, handle,
    };
    use crate::db::jobs::Claimed;
    use crate::error::Error;
    use crate::state::AppState;
    use crate::testing::TestApp;

    fn derive(asset: Uuid) -> Job {
        Job::Derive(Derive { asset })
    }

    async fn queue(app: &TestApp, job: Job, priority: i64) {
        app.store()
            .write(move |tx| {
                enqueue(tx, &job, Priority::Upload)?;
                tx.execute(
                    "UPDATE jobs SET priority = ?1 WHERE payload = ?2",
                    (priority, job.payload().expect("JSON")),
                )?;
                Ok::<_, Error>(())
            })
            .await
            .expect("enqueue");
    }

    /// Runs `handler` with `concurrency` until the returned sender is used or dropped.
    fn start<H, F>(app: &TestApp, concurrency: usize, handler: H) -> (oneshot::Sender<()>, tokio::task::JoinHandle<()>)
    where
        H: Fn(AppState, Job) -> F + Send + 'static,
        F: std::future::Future<Output = Result<(), JobError>> + Send + 'static,
    {
        start_with(app, concurrency, false, handler)
    }

    fn start_with<H, F>(
        app: &TestApp,
        concurrency: usize,
        place_for_edit: bool,
        handler: H,
    ) -> (oneshot::Sender<()>, tokio::task::JoinHandle<()>)
    where
        H: Fn(AppState, Job) -> F + Send + 'static,
        F: std::future::Future<Output = Result<(), JobError>> + Send + 'static,
    {
        let (stop, stopped) = oneshot::channel::<()>();
        let state = app.state().clone();
        let concurrency = NonZeroUsize::new(concurrency).expect("non-zero");
        let runner = Runner { concurrency, place_for_edit, grace: Duration::from_millis(50) };
        let task = tokio::spawn(async move {
            runner.run(state, handler, async move { stopped.await.unwrap_or(()) }).await;
        });
        (stop, task)
    }

    /// Waits until `count` finds a row: the runner records a run just after the job returns.
    async fn until(app: &TestApp, count: &'static str) {
        for _ in 0..500 {
            if app.query_i64(count, []).await > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never found: {count}");
    }

    fn asset_of(job: &Job) -> Uuid {
        match job {
            Job::Derive(Derive { asset })
            | Job::PreviewResource(PreviewResource { asset, .. })
            | Job::DrawUnedited(DrawUnedited { asset, .. })
            | Job::DrawLight(DrawLight { asset, .. })
            | Job::DrawEdit(DrawEdit { asset }) => *asset,
            Job::ImmichImport(_)
            | Job::Import(_)
            | Job::ExpireUpload(_)
            | Job::Transcode(_)
            | Job::CutVideo(_)
            | Job::CopyPart(_)
            | Job::DrawCopy(_)
            | Job::BareVideo(_)
            | Job::BarePhoto(_)
            | Job::FolderImport
            | Job::FindHeavyVideos
            | Job::Prune
            | Job::TidyImports
            | Job::PurgeTrash
            | Job::RemoveFiles
            | Job::Snapshot
            | Job::CopySnapshots
            | Job::Scrub
            | Job::FindDuplicates
            | Job::FindPlaces
            | Job::FindTrips
            | Job::FindClips
            | Job::FindTraits
            | Job::FindRawsToRedraw
            | Job::ReadLabels
            | Job::DownloadModels
            | Job::Embed
            | Job::SortContents
            | Job::DownloadFaceModels
            | Job::FindFaces
            | Job::GroupFaces
            | Job::RemoveFaceImages
            | Job::DownloadTextModels
            | Job::DownloadSubjectModel
            | Job::DownloadSkyModels
            | Job::ReadTexts
            | Job::ReadCodes
            | Job::CheckGuestFiles
            | Job::TidyGuests => {
                panic!("only derive jobs are queued here")
            }
        }
    }

    #[test]
    fn jobs_parse_back_from_their_kind_and_payload() {
        for job in [
            derive(Uuid::now_v7()),
            Job::Import(Import { import: Uuid::now_v7() }),
            Job::CutVideo(CutVideo { asset: Uuid::now_v7() }),
            Job::CopyPart(CopyPart { asset: Uuid::now_v7() }),
            Job::BareVideo(BareVideo { asset: Uuid::now_v7() }),
            Job::BarePhoto(BarePhoto { asset: Uuid::now_v7() }),
            Job::DrawCopy(DrawCopy { copy: Uuid::now_v7() }),
            Job::FolderImport,
            Job::FindHeavyVideos,
            Job::Prune,
            Job::TidyImports,
            Job::PurgeTrash,
            Job::RemoveFiles,
            Job::CopySnapshots,
            Job::FindDuplicates,
            Job::FindPlaces,
            Job::FindClips,
            Job::FindTraits,
            Job::FindRawsToRedraw,
            Job::ReadLabels,
            Job::DownloadModels,
            Job::Embed,
            Job::SortContents,
            Job::DownloadFaceModels,
            Job::DownloadSubjectModel,
            Job::DownloadSkyModels,
            Job::FindFaces,
            Job::GroupFaces,
            Job::RemoveFaceImages,
            Job::ReadCodes,
            Job::CheckGuestFiles,
            Job::TidyGuests,
        ] {
            assert_eq!(Job::parse(job.kind(), &job.payload().expect("JSON")).expect("parsed"), job);
        }
        assert!(Job::parse("prune", r#"{"days":1}"#).is_err());
    }

    #[tokio::test]
    async fn runs_the_most_urgent_job_first_and_deletes_finished_jobs() {
        let app = TestApp::new();
        let (low, high) = (Uuid::now_v7(), Uuid::now_v7());
        queue(&app, derive(low), 5).await;
        queue(&app, derive(high), 1).await;
        let (sender, mut ran) = mpsc::unbounded_channel();

        let (stop, task) = start(&app, 1, move |_, job| {
            let sender = sender.clone();
            async move {
                sender.send(asset_of(&job)).expect("send");
                Ok(())
            }
        });
        let order = [ran.recv().await, ran.recv().await];
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(order, [Some(high), Some(low)]);
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);
    }

    #[tokio::test]
    async fn backlogs_that_queue_their_next_batch_take_turns_and_let_uploads_first() {
        let app = TestApp::new();
        let upload = Uuid::now_v7();
        app.store()
            .write(|tx| [Job::FindClips, Job::FindFaces].iter().try_for_each(|job| enqueue(tx, job, Priority::Backlog)))
            .await
            .expect("queued");
        let batches = Arc::new(AtomicUsize::new(0));
        let (sender, mut ran) = mpsc::unbounded_channel();

        let (stop, task) = start(&app, 1, move |state, job| {
            // An upload comes in while the second batch runs.
            let arrives = batches.fetch_add(1, Ordering::SeqCst) == 1;
            let sender = sender.clone();
            async move {
                sender.send(job.kind()).expect("send");
                state
                    .store()
                    .write(move |tx| {
                        if arrives {
                            enqueue(tx, &derive(upload), Priority::Upload)?;
                        }
                        if matches!(job, Job::Derive(_)) { Ok(()) } else { enqueue(tx, &job, Priority::Backlog) }
                    })
                    .await?;
                Ok(())
            }
        });
        let mut order = Vec::new();
        for _ in 0..7 {
            order.push(ran.recv().await.expect("ran"));
        }
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(
            order,
            ["find_clips", "find_faces", "derive", "find_clips", "find_faces", "find_clips", "find_faces"]
        );
    }

    #[tokio::test]
    async fn a_job_queued_while_running_wakes_the_runner() {
        let app = TestApp::new();
        let (sender, mut ran) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 1, move |_, job| {
            let sender = sender.clone();
            async move {
                sender.send(asset_of(&job)).expect("send");
                Ok(())
            }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;

        let asset = Uuid::now_v7();
        queue(&app, derive(asset), 0).await;
        app.state().jobs_queued();

        assert_eq!(tokio::time::timeout(Duration::from_secs(5), ran.recv()).await.expect("ran in time"), Some(asset));
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    #[tokio::test]
    async fn a_failing_job_is_retried_later_and_fails_for_good_after_five_attempts() {
        let app = TestApp::new();
        queue(&app, derive(Uuid::now_v7()), 0).await;
        let (sender, mut ran) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 1, move |_, _| {
            let sender = sender.clone();
            async move {
                sender.send(()).expect("send");
                Err(JobError::from("vips failed"))
            }
        });

        ran.recv().await.expect("first run");
        until(&app, "SELECT count(*) FROM jobs WHERE state = 'queued' AND attempts = 1").await;
        assert_eq!(app.query_i64("SELECT run_after - updated_at FROM jobs", []).await, 30);
        assert_eq!(app.query_text("SELECT last_error FROM jobs").await, "vips failed");
        for attempt in 2..=5 {
            app.sql("UPDATE jobs SET run_after = 0", []).await;
            app.state().jobs_queued();
            ran.recv().await.expect("another run");
            until(&app, "SELECT count(*) FROM jobs WHERE state <> 'running'").await;
            let expected = if attempt < 5 { "queued" } else { "failed" };
            assert_eq!(app.query_text("SELECT state FROM jobs").await, expected, "after attempt {attempt}");
        }
        assert_eq!(app.query_i64("SELECT attempts FROM jobs", []).await, 5);
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    #[tokio::test]
    async fn derived_work_waits_for_space_before_imports_do_and_the_rest_goes_on() {
        let free = Arc::new(AtomicU64::new(4 << 30));
        let app = TestApp::with_free_space(Arc::clone(&free));
        let import = || Job::ImmichImport(super::ImmichImport { source: Uuid::nil() });
        app.store()
            .write(move |tx| {
                [derive(Uuid::now_v7()), import(), Job::Prune]
                    .iter()
                    .try_for_each(|job| enqueue(tx, job, Priority::Backlog))
            })
            .await
            .expect("queued");
        let claim = async || {
            let room = Room { any: Priority::Idle, transcode: Some(Priority::Idle) };
            let eligible = super::eligible(app.state(), room).await;
            let next = super::next_due(app.state(), eligible.clone()).await;
            let claimed = app
                .store()
                .write(move |tx| Ok::<_, Error>(crate::db::jobs::claim(tx, &eligible, crate::db::now())?))
                .await
                .expect("claim");
            (claimed.map(|job| job.kind), next)
        };

        assert_eq!(claim().await, (Some("immich_import".to_owned()), Some(Duration::ZERO)));
        free.store(1 << 30, Ordering::SeqCst);
        app.sql("UPDATE jobs SET state = 'queued'", []).await;
        assert_eq!(claim().await, (Some("prune".to_owned()), Some(Duration::ZERO)));
        assert_eq!(claim().await, (None, Some(Duration::from_secs(60))), "the runner looks again");
        free.store(1 << 40, Ordering::SeqCst);
        assert_eq!(claim().await.0.as_deref(), Some("derive"));
    }

    #[tokio::test]
    async fn a_paused_kind_starts_only_what_a_member_waits_for() {
        let app = TestApp::new();
        let (idle, asked) = (Uuid::now_v7(), Uuid::now_v7());
        app.store()
            .write(move |tx| {
                enqueue(tx, &Job::Transcode(Transcode { asset: idle }), Priority::Arrived)?;
                enqueue(tx, &Job::Transcode(Transcode { asset: asked }), Priority::Upload)?;
                enqueue(tx, &Job::Prune, Priority::Backlog)?;
                super::queues::set_paused(tx, elea_protocol::JobQueueName::Videos, true)
            })
            .await
            .expect("queued");
        let claim = async || {
            let room = Room { any: Priority::Idle, transcode: Some(Priority::Idle) };
            let eligible = super::eligible(app.state(), room).await;
            let next = super::next_due(app.state(), eligible.clone()).await;
            let claimed = app
                .store()
                .write(move |tx| Ok::<_, Error>(crate::db::jobs::claim(tx, &eligible, crate::db::now())?))
                .await
                .expect("claim");
            (claimed.map(|job| (job.kind, job.payload.contains(&asked.to_string()))), next.is_some())
        };

        assert_eq!(claim().await, (Some((TRANSCODE.to_owned(), true)), true));
        assert_eq!(claim().await, (Some(("prune".to_owned(), false)), true));
        assert_eq!(claim().await, (None, false), "nothing wakes the runner for what is paused");

        app.store()
            .write(|tx| super::queues::set_paused(tx, elea_protocol::JobQueueName::Videos, false))
            .await
            .expect("resumed");
        assert_eq!(claim().await, (Some((TRANSCODE.to_owned(), false)), true));
    }

    #[tokio::test]
    async fn a_job_without_room_for_its_work_runs_later_as_if_it_had_not_begun() {
        let app = TestApp::new();
        queue(&app, derive(Uuid::now_v7()), 0).await;
        let (stop, task) = start(&app, 1, |_, _| async { Err(super::Postponed.into()) });

        until(&app, "SELECT count(*) FROM jobs WHERE state = 'queued' AND attempts = 0 AND run_after > updated_at")
            .await;
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(app.query_i64("SELECT run_after - updated_at FROM jobs WHERE last_error IS NULL", []).await, 600);
    }

    #[tokio::test]
    async fn a_job_that_only_shared_the_process_with_what_broke_it_runs_again_as_if_it_had_not_begun() {
        let app = TestApp::new();
        queue(&app, derive(Uuid::now_v7()), 0).await;
        let interrupted = || crate::ml::Failure::Interrupted("signal: 9".to_owned());
        let (stop, task) = start(&app, 1, move |_, _| async move { Err(interrupted().into()) });

        until(&app, "SELECT count(*) FROM jobs WHERE state = 'queued' AND attempts = 0 AND run_after > updated_at")
            .await;
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(app.query_i64("SELECT run_after - updated_at FROM jobs WHERE last_error IS NULL", []).await, 10);
    }

    #[tokio::test]
    async fn a_panicking_job_counts_as_failed() {
        let app = TestApp::new();
        queue(&app, derive(Uuid::now_v7()), 0).await;
        let (sender, mut ran) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 1, move |_, _| {
            let sender = sender.clone();
            async move {
                sender.send(()).expect("send");
                panic!("boom")
            }
        });

        ran.recv().await.expect("ran");
        until(&app, "SELECT count(*) FROM jobs WHERE state = 'queued'").await;
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(app.query_text("SELECT last_error FROM jobs WHERE state = 'queued'").await, "the job panicked");
    }

    #[tokio::test]
    async fn an_unknown_job_fails_for_good_at_once() {
        let app = TestApp::new();
        app.sql(
            "INSERT INTO jobs (id, kind, payload, priority, state, run_after, created_at, updated_at) \
             VALUES (?1, 'teleport', '{}', 0, 'queued', 0, 0, 0)",
            [Uuid::now_v7().to_string()],
        )
        .await;

        let (stop, task) = start(&app, 1, |_, _| async { Ok(()) });
        until(&app, "SELECT count(*) FROM jobs WHERE state = 'failed'").await;
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(
            app.query_text("SELECT state || ' ' || last_error FROM jobs").await,
            "failed unknown job kind teleport"
        );
    }

    #[tokio::test]
    async fn runs_no_more_jobs_at_once_than_allowed() {
        let app = TestApp::new();
        for _ in 0..6 {
            queue(&app, derive(Uuid::now_v7()), 0).await;
        }
        let running = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        // Nobody goes on before a second one runs, however long that takes to start.
        let pair = Arc::new(tokio::sync::Barrier::new(2));
        let (sender, mut ran) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 2, move |_, _| {
            let (running, most, pair, sender) =
                (Arc::clone(&running), Arc::clone(&most), Arc::clone(&pair), sender.clone());
            async move {
                most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                pair.wait().await;
                tokio::time::sleep(Duration::from_millis(20)).await;
                running.fetch_sub(1, Ordering::SeqCst);
                sender.send(most.load(Ordering::SeqCst)).expect("send");
                Ok(())
            }
        });

        let mut seen = Vec::new();
        for _ in 0..6 {
            seen.push(ran.recv().await.expect("ran"));
        }
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(seen.into_iter().max(), Some(2));
    }

    /// Two uploads run and a third waits, all that may at once, when two edits are queued. Returns the kinds of the jobs
    /// that start with the edits, then those that follow when `ended` jobs end.
    async fn starts_with_edits(place_for_edit: bool, ended: usize) -> (Vec<&'static str>, Vec<&'static str>) {
        let app = TestApp::new();
        for _ in 0..3 {
            queue(&app, derive(Uuid::now_v7()), 0).await;
        }
        let release = Arc::new(Semaphore::new(0));
        let (sender, mut started) = mpsc::unbounded_channel();
        let (stop, task) = start_with(&app, 2, place_for_edit, {
            let release = Arc::clone(&release);
            move |_, job| {
                let (release, sender) = (Arc::clone(&release), sender.clone());
                async move {
                    sender.send(job.kind()).expect("send");
                    release.acquire().await.expect("open").forget();
                    Ok(())
                }
            }
        });
        assert_eq!([started.recv().await, started.recv().await], [Some("derive"), Some("derive")]);

        app.store()
            .write(|tx| {
                [Uuid::now_v7(), Uuid::now_v7()]
                    .into_iter()
                    .try_for_each(|asset| enqueue(tx, &Job::DrawEdit(DrawEdit { asset }), Priority::Edit))
            })
            .await
            .expect("queued");
        app.state().jobs_queued();

        let at_once = next_starts(&mut started, usize::from(place_for_edit)).await;
        release.add_permits(ended);
        let next = next_starts(&mut started, 1).await;
        release.add_permits(5);
        stop.send(()).expect("stop");
        task.await.expect("runner");
        (at_once, next)
    }

    #[test]
    fn transcodes_leave_a_place_for_other_work() {
        let any = Priority::Idle;
        let all = Some(Room { any, transcode: Some(Priority::Idle) });
        let awaited = Some(Room { any, transcode: Some(Priority::Upload) });
        let others = Some(Room { any, transcode: None });
        for (places, transcodes, rest, room) in [
            (1, 0, 0, all),
            (1, 1, 0, others),
            (1, 1, 1, None),
            (1, 0, 1, None),
            (2, 0, 1, all),
            (2, 1, 0, others),
            (2, 1, 1, None),
            (4, 1, 0, awaited),
            (4, 2, 1, awaited),
            (4, 3, 0, others),
            (4, 3, 1, None),
        ] {
            let job = |kind: &str| Claimed { id: Uuid::nil(), kind: kind.into(), payload: String::new(), attempts: 1 };
            let running = [vec![job(TRANSCODE); transcodes], vec![job("derive"); rest]].concat();
            let concurrency = NonZeroUsize::new(places).expect("non-zero");
            let runner = Runner { concurrency, place_for_edit: false, grace: Duration::ZERO };
            assert_eq!(runner.room(running.iter()), room, "{transcodes} transcodes and {rest} others on {places}");
        }
    }

    #[tokio::test]
    async fn light_versions_wait_for_what_people_see_and_one_somebody_waits_for_starts_beside_them() {
        let app = TestApp::new();
        let transcode = || Job::Transcode(Transcode { asset: Uuid::now_v7() });
        app.store()
            .write(move |tx| {
                for priority in [Priority::Idle, Priority::Arrived] {
                    enqueue(tx, &transcode(), priority)?;
                }
                enqueue(tx, &derive(Uuid::now_v7()), Priority::Backlog)?;
                enqueue(tx, &derive(Uuid::now_v7()), Priority::Upload)
            })
            .await
            .expect("queued");
        let release = Arc::new(Semaphore::new(0));
        let (sender, mut started) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 3, {
            let release = Arc::clone(&release);
            move |_, job| {
                let (release, sender) = (Arc::clone(&release), sender.clone());
                async move {
                    sender.send(job.kind()).expect("send");
                    if job.kind() == TRANSCODE {
                        release.acquire().await.expect("open").forget();
                    }
                    Ok(())
                }
            }
        });

        assert_eq!(
            next_starts(&mut started, 3).await,
            ["derive", TRANSCODE, "derive"],
            "only one that nobody waits for"
        );
        app.store().write(move |tx| enqueue(tx, &transcode(), Priority::Upload)).await.expect("queued");
        app.state().jobs_queued();
        assert_eq!(next_starts(&mut started, 1).await, [TRANSCODE], "beside the other");
        release.add_permits(2);
        assert_eq!(next_starts(&mut started, 1).await, [TRANSCODE], "the one from before comes last");

        release.add_permits(1);
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    /// The kinds of the next `count` jobs that start, however long they take, and of any that wrongly start with them.
    async fn next_starts(started: &mut mpsc::UnboundedReceiver<&'static str>, count: usize) -> Vec<&'static str> {
        let mut kinds = Vec::new();
        loop {
            let patience = Duration::from_millis(if kinds.len() < count { 30_000 } else { 200 });
            match tokio::time::timeout(patience, started.recv()).await {
                Ok(Some(kind)) => kinds.push(kind),
                _ => return kinds,
            }
        }
    }

    #[tokio::test]
    async fn one_edit_starts_beside_as_many_jobs_as_may_run() {
        let (at_once, next) = starts_with_edits(true, 2).await;
        assert_eq!(at_once, ["draw_edit"], "one more than may run, not two");
        assert_eq!(next, ["draw_edit"], "before the upload that waited longer");
    }

    #[tokio::test]
    async fn an_edit_takes_the_next_place_where_there_is_no_room_for_another() {
        let (at_once, next) = starts_with_edits(false, 1).await;
        assert!(at_once.is_empty(), "{at_once:?}");
        assert_eq!(next, ["draw_edit"], "before the upload that waited longer");
    }

    /// Which of the copies and of what else is queued the runner starts, for a copy that queues itself again until it ran
    /// `copies` times. `during` queues something while the copy numbered so from 1 is made.
    async fn starts_beside_copies(
        places: usize,
        copies: usize,
        uploads: usize,
        during: Option<(usize, Job, Priority)>,
        starts: usize,
    ) -> Vec<&'static str> {
        let app = TestApp::new();
        let copy = DrawCopy { copy: Uuid::now_v7() };
        app.store()
            .write(move |tx| {
                enqueue(tx, &Job::DrawCopy(copy), Priority::Edit)?;
                (0..uploads).try_for_each(|_| enqueue(tx, &derive(Uuid::now_v7()), Priority::Upload))
            })
            .await
            .expect("queued");
        let (made, during) = (Arc::new(AtomicUsize::new(0)), Arc::new(during));
        let (sender, mut started) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, places, move |state, job| {
            let (made, during, sender) = (Arc::clone(&made), Arc::clone(&during), sender.clone());
            async move {
                // Everything is one step long.
                sender.send(job.kind()).expect("send");
                tokio::time::sleep(Duration::from_millis(20)).await;
                if !matches!(job, Job::DrawCopy(_)) {
                    return Ok(());
                }
                let number = made.fetch_add(1, Ordering::SeqCst) + 1;
                state
                    .store()
                    .write(move |tx| {
                        if let Some((at, job, priority)) = &*during
                            && *at == number
                        {
                            enqueue(tx, job, *priority)?;
                        }
                        if number < copies { enqueue(tx, &job, Priority::Edit) } else { Ok(()) }
                    })
                    .await?;
                state.jobs_queued();
                Ok(())
            }
        });
        let mut kinds = Vec::new();
        while kinds.len() < starts {
            let next = tokio::time::timeout(Duration::from_secs(30), started.recv()).await;
            kinds.push(next.expect("in time").expect("a job"));
        }
        stop.send(()).expect("stop");
        task.await.expect("runner");
        kinds
    }

    #[tokio::test]
    async fn new_photos_get_on_while_hundreds_of_copies_are_made() {
        let one_place = starts_beside_copies(1, 500, 10, None, 20).await;
        assert_eq!(one_place, ["draw_copy", "derive"].repeat(10), "they take turns");

        let two_places = starts_beside_copies(2, 500, 40, None, 40).await;
        let derived = two_places.iter().filter(|kind| **kind == "derive").count();
        assert!((20..40).contains(&derived), "{derived} of 40 on two places");
        for (index, pair) in two_places.windows(2).enumerate() {
            assert_ne!(pair, ["draw_copy", "draw_copy"], "at {index}: one after the other while others wait");
        }
    }

    #[tokio::test]
    async fn an_edit_of_somebody_else_waits_for_one_copy_at_most() {
        for places in [1, 2] {
            let edit = Job::DrawEdit(DrawEdit { asset: Uuid::now_v7() });
            let starts = starts_beside_copies(places, 500, 30, Some((3, edit, Priority::Edit)), 20).await;
            let third = starts.iter().enumerate().filter(|(_, kind)| **kind == "draw_copy").nth(2).expect("a third").0;
            let edit = starts.iter().position(|kind| *kind == "draw_edit").expect("it starts");
            let between = starts[third + 1..edit].iter().filter(|kind| **kind == "draw_copy").count();
            assert!(between <= 1, "on {places} places: {starts:?}");
            assert!(edit - third <= places + 1, "on {places} places: {starts:?}");
        }
    }

    #[tokio::test]
    async fn a_video_for_others_leaves_the_places_beside_it_to_the_household() {
        let app = TestApp::new();
        let bare = || Job::BareVideo(BareVideo { asset: Uuid::now_v7() });
        app.store()
            .write(move |tx| {
                enqueue(tx, &bare(), Priority::Arrived)?;
                enqueue(tx, &bare(), Priority::Arrived)?;
                enqueue(tx, &bare(), Priority::Upload)?;
                enqueue(tx, &derive(Uuid::now_v7()), Priority::Backlog)
            })
            .await
            .expect("queued");
        let release = Arc::new(Semaphore::new(0));
        let (sender, mut started) = mpsc::unbounded_channel();
        let (stop, task) = start_with(&app, 3, true, {
            let release = Arc::clone(&release);
            move |_, job| {
                let (release, sender) = (Arc::clone(&release), sender.clone());
                async move {
                    sender.send(job.kind()).expect("send");
                    if job.kind() == BARE_VIDEO {
                        release.acquire().await.expect("open").forget();
                    }
                    Ok(())
                }
            }
        });

        assert_eq!(next_starts(&mut started, 2).await, [BARE_VIDEO, "derive"], "one, whoever waits for the others");
        for _ in 0..2 {
            release.add_permits(1);
            assert_eq!(next_starts(&mut started, 1).await, [BARE_VIDEO], "the next once it is made");
        }

        release.add_permits(1);
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    #[tokio::test]
    async fn one_copy_is_made_at_a_time_however_many_orders_there_are() {
        let app = TestApp::new();
        let (orders, running, most) =
            ([Uuid::now_v7(), Uuid::now_v7()], Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        app.store()
            .write(move |tx| {
                orders.into_iter().try_for_each(|copy| enqueue(tx, &Job::DrawCopy(DrawCopy { copy }), Priority::Edit))
            })
            .await
            .expect("queued");
        let (sender, mut ran) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 4, {
            let most = Arc::clone(&most);
            move |state, job| {
                let (running, most, sender) = (Arc::clone(&running), Arc::clone(&most), sender.clone());
                async move {
                    most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    running.fetch_sub(1, Ordering::SeqCst);
                    let Job::DrawCopy(DrawCopy { copy }) = job else { return Ok(()) };
                    state.store().write(move |tx| enqueue(tx, &job, Priority::Edit)).await?;
                    sender.send(copy).expect("send");
                    Ok(())
                }
            }
        });
        let mut order = Vec::new();
        for _ in 0..6 {
            order.push(ran.recv().await.expect("ran"));
        }
        stop.send(()).expect("stop");
        task.await.expect("runner");

        assert_eq!(most.load(Ordering::SeqCst), 1);
        assert_eq!(order, orders.repeat(3), "each in turn");
    }

    #[tokio::test]
    async fn the_same_work_waits_for_its_run_while_others_go_on() {
        let app = TestApp::new();
        let (again, other) = (Uuid::now_v7(), Uuid::now_v7());
        let (started, mut starts) = mpsc::unbounded_channel();
        let release = Arc::new(Semaphore::new(0));
        queue(&app, derive(again), 0).await;
        let (stop, task) = start(&app, 4, {
            let release = release.clone();
            move |_, job| {
                let (started, release) = (started.clone(), release.clone());
                async move {
                    started.send(asset_of(&job)).expect("send");
                    release.acquire().await.expect("open").forget();
                    Ok(())
                }
            }
        });
        let mut next = async || tokio::time::timeout(Duration::from_secs(5), starts.recv()).await.ok().flatten();
        assert_eq!(next().await, Some(again));

        queue(&app, derive(again), 0).await;
        queue(&app, derive(other), 5).await;
        app.state().jobs_queued();
        assert_eq!(next().await, Some(other), "the more urgent one is running already");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE state = 'queued'", []).await, 1);

        release.add_permits(3);
        assert_eq!(next().await, Some(again), "its turn comes when the first run is over");
        until(&app, "SELECT count(*) = 0 FROM jobs").await;
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    #[tokio::test]
    async fn jobs_left_running_by_a_stopped_server_run_again() {
        let app = TestApp::new();
        let asset = Uuid::now_v7();
        queue(&app, derive(asset), 0).await;
        app.sql("UPDATE jobs SET state = 'running', attempts = 1", []).await;
        let (sender, mut ran) = mpsc::unbounded_channel();

        let (stop, task) = start(&app, 1, move |_, job| {
            let sender = sender.clone();
            async move {
                sender.send(asset_of(&job)).expect("send");
                Ok(())
            }
        });

        assert_eq!(tokio::time::timeout(Duration::from_secs(5), ran.recv()).await.expect("ran in time"), Some(asset));
        stop.send(()).expect("stop");
        task.await.expect("runner");
    }

    #[tokio::test]
    async fn shutdown_stops_a_long_job_and_queues_it_again_without_counting_the_attempt() {
        let app = TestApp::new();
        queue(&app, derive(Uuid::now_v7()), 0).await;
        let (sender, mut started) = mpsc::unbounded_channel();
        let (stop, task) = start(&app, 1, move |_, _| {
            let sender = sender.clone();
            async move {
                sender.send(()).expect("send");
                std::future::pending::<()>().await;
                Ok(())
            }
        });

        started.recv().await.expect("started");
        stop.send(()).expect("stop");
        tokio::time::timeout(Duration::from_secs(5), task).await.expect("stopped in time").expect("runner");

        assert_eq!(app.query_text("SELECT state || ' ' || attempts FROM jobs").await, "queued 0");
    }

    #[tokio::test]
    async fn the_same_work_is_queued_once_while_it_waits() {
        let app = TestApp::new();
        let asset = Uuid::now_v7();
        queue(&app, derive(asset), 3).await;
        app.store().write(move |tx| enqueue(tx, &derive(asset), Priority::Upload)).await.expect("enqueue again");

        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 1);
        assert_eq!(app.query_i64("SELECT priority FROM jobs", []).await, 0, "the more urgent priority wins");

        app.sql("UPDATE jobs SET state = 'running'", []).await;
        app.store().write(move |tx| enqueue(tx, &derive(asset), Priority::Upload)).await.expect("while running");
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 2, "a running job may be queued again");
    }

    #[test]
    fn payloads_round_trip_and_unknown_fields_are_refused() {
        let preview = Job::PreviewResource(PreviewResource { asset: Uuid::now_v7(), resource: Uuid::now_v7() });
        let unedited =
            Job::DrawUnedited(DrawUnedited { asset: Uuid::now_v7(), resource: Uuid::now_v7(), preview: true });
        let light = Job::DrawLight(DrawLight { asset: Uuid::now_v7(), resource: Uuid::now_v7() });
        for job in [derive(Uuid::now_v7()), preview, unedited, light, Job::Snapshot, Job::Scrub] {
            let payload = job.payload().expect("JSON");
            assert_eq!(Job::parse(job.kind(), &payload).expect("parsed"), job);
        }
        assert_eq!(Job::Snapshot.payload().expect("JSON"), "{}");
        assert!(Job::parse("snapshot", r#"{"all":true}"#).is_err());
        assert!(Job::parse("derive", "{}").is_err());
    }

    #[tokio::test]
    async fn the_snapshot_job_writes_one_only_while_snapshots_are_on() {
        let app = TestApp::new();
        let dir = app.state().config().data_dir.join("snapshots");

        app.sql("UPDATE settings SET snapshots_enabled = 0", []).await;
        handle(app.state().clone(), Job::Snapshot).await.expect("skipped");
        assert!(!dir.exists());

        app.sql("UPDATE settings SET snapshots_enabled = 1", []).await;
        handle(app.state().clone(), Job::Snapshot).await.expect("snapshot");
        assert_eq!(std::fs::read_dir(&dir).expect("snapshots").count(), 1);
    }
}
