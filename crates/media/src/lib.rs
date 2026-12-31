//! Media for Elea: metadata through exiftool, thumbnails, previews and hashes through vips, video
//! posters and transcodes through ffmpeg, the sensor data of camera files through `elea-raw`.
//!
//! Every tool runs as a subprocess with a timeout and is killed when it overruns or its future is
//! dropped. File paths are made absolute before they reach a tool, so a name starting with `-`
//! cannot become an option. It starts through [`Confine`] and reaches the file it works on, a directory for what it
//! makes and nothing else. [`Media`] is the entry point; share one per process.

mod align;
mod camera_text;
mod capture_time;
mod confine;
mod copies;
mod detail;
mod edit;
mod error;
mod exiftool;
mod facts;
mod files;
mod hevc;
mod labels;
mod lettering;
mod light;
mod limits;
mod metadata;
mod motion;
mod netpbm;
mod phash;
mod pixels;
mod process;
mod raster;
mod raw;
mod raw_picture;
mod render;
mod retouch;
mod sidecar;
mod subject;
mod traits;
mod trim;
mod video;
mod warp;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use camera_text::is_camera_text;
pub use capture_time::{CaptureTime, CaptureTimeSource, local_time_at};
pub use confine::{Confine, Reach, Share};
pub use copies::{PhotoCopy, PhotoSource, VideoFacts, copies_codec};
pub use edit::{EditedFiles, EditedPicture, Named, Start};
pub use elea_align::Warp;
pub use error::{Error, Tool};
pub use facts::{Credit, Facts};
pub use labels::Labels;
pub use lettering::{NoTextLine, TextLine};
pub use light::{Origin, SensorData};
pub use limits::{Limits, memory_cgroup};
pub use metadata::{Exposure, Gps, MediaKind, Metadata, Orientation, Parsed, VideoFields, parse};
pub use motion::{Clip, speaks_of_clip};
pub use phash::PerceptualHash;
pub use raw::{Developed, Refusal, Scale};
pub use raw_picture::RawProcess;
pub use render::{Rendered, Renditions};
pub use sidecar::Sidecar;
pub use subject::read_subject;
pub use traits::Trait;
pub use trim::{CopyFormat, Cut, Recorded};
pub use video::{AudioCodec, Container, Hdr, Playback, Probe, VideoCodec, needs_transcode};

use tempfile::TempDir;

use crate::exiftool::ExifTool;
use crate::process::{Run, Runner};

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Where the tools are. By default their names, looked up on `PATH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    pub exiftool: PathBuf,
    pub vips: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub raw: PathBuf,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            exiftool: "exiftool".into(),
            vips: "vips".into(),
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            raw: "elea-raw".into(),
        }
    }
}

/// Runs the media tools. Callers keep to [`Limits::jobs`] calls at a time; each call then keeps
/// to its share of the processors.
#[derive(Debug)]
pub struct Media {
    tools: Tools,
    limits: Limits,
    runner: Runner,
    workplaces: Workplaces,
    exiftool: ExifTool,
}

/// Directories for unfinished work. Whoever runs the tools empties them after a crash.
#[derive(Debug, Clone)]
pub struct Workplaces {
    /// Exists, and exiftool reads copies of the files there. Some file systems share the content instead of copying it
    /// when the originals lie on the same one.
    pub copies: PathBuf,
    /// Created when missing. Pictures and videos are made there, so it lies on the file system they are for.
    pub drafts: PathBuf,
}

impl Media {
    #[must_use]
    pub fn new(tools: Tools, limits: Limits, confine: Confine, workplaces: Workplaces) -> Self {
        Self::with(tools, limits, Runner { confine, strangers: false }, workplaces)
    }

    /// The same tools for files of strangers: with less memory, without RAW decoders and formats that were
    /// not tested against hostile files, and with processes of their own, so none holds up the others.
    #[must_use]
    pub fn for_strangers(&self) -> Self {
        Self::with(
            self.tools.clone(),
            self.limits,
            Runner { strangers: true, ..self.runner.clone() },
            self.workplaces.clone(),
        )
    }

    fn with(tools: Tools, limits: Limits, runner: Runner, workplaces: Workplaces) -> Self {
        let exiftool = ExifTool::new(tools.exiftool.clone(), runner.clone(), workplaces.copies.clone());
        Self { tools, limits, runner, workplaces, exiftool }
    }

    /// How the tools are kept to the files they work on.
    #[must_use]
    pub fn confine(&self) -> &Confine {
        &self.runner.confine
    }

    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Runs each tool once, so a missing one is reported when the server starts rather than with
    /// the first upload.
    pub async fn check(&self) -> Result<(), Error> {
        let tools = [
            (Tool::ExifTool, &self.tools.exiftool, "-ver"),
            (Tool::Vips, &self.tools.vips, "--version"),
            (Tool::Ffmpeg, &self.tools.ffmpeg, "-version"),
            (Tool::Ffprobe, &self.tools.ffprobe, "-version"),
            (Tool::Raw, &self.tools.raw, "--version"),
        ];
        for (tool, program, version) in tools {
            let args = [OsString::from(version)];
            let run = Run {
                tool,
                program,
                reach: Reach::default(),
                args: &args,
                envs: &[],
                share: Share::default(),
                timeout: CHECK_TIMEOUT,
            };
            self.runner.run(run).await?;
        }
        Ok(())
    }

    /// Reads a file's metadata. Fails with [`Error::Unsupported`] for files that are neither an
    /// image nor a video and with [`Error::Unreadable`] for files exiftool cannot read at all.
    pub async fn read(&self, path: &Path) -> Result<Metadata, Error> {
        let path = files::regular_file(path).await?;
        let raw = self.exiftool.read(&path).await?;
        let parsed = parse(&raw)?;
        Ok(Metadata { raw, parsed })
    }

    /// Reads what an `.xmp` file says about a photo. Fails with [`Error::NotXmp`] for a file that is none, whatever it is
    /// called, and with [`Error::Unreadable`] for files exiftool cannot read at all.
    pub async fn read_sidecar(&self, path: &Path) -> Result<Sidecar, Error> {
        let path = files::regular_file(path).await?;
        let raw = self.exiftool.read(&path).await?;
        Sidecar::of(&raw).ok_or(Error::NotXmp)
    }

    /// Probes the streams of a video, or of the clip inside a motion photo, with ffprobe.
    pub async fn probe(&self, path: &Path, clip: Option<Clip>) -> Result<Probe, Error> {
        let path = files::regular_file(path).await?;
        let args: Vec<OsString> = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]
            .into_iter()
            .chain(self.video_input().iter().copied())
            .map(OsString::from)
            .chain([files::ffmpeg_input(&path, clip)])
            .collect();
        let run = Run {
            tool: Tool::Ffprobe,
            program: &self.tools.ffprobe,
            reach: Reach { read: &[&path], work: None },
            args: &args,
            envs: &[],
            share: Share::default(),
            timeout: PROBE_TIMEOUT,
        };
        let json = self.runner.run(run).await?;
        let mut probe = video::parse_probe(&json)?;
        probe.index_last = probe.container == Container::Mp4 && motion::index_last(path, clip).await?;
        Ok(probe)
    }

    /// The directory a tool may write to, removed with everything in it.
    pub(crate) fn work_dir(&self) -> Result<TempDir, Error> {
        // Whoever deletes the derived files beside a running server deletes the directory with them.
        std::fs::create_dir_all(&self.workplaces.drafts)?;
        Ok(TempDir::new_in(&self.workplaces.drafts)?)
    }

    /// The options before a video ffmpeg and ffprobe open.
    pub(crate) fn video_input(&self) -> &'static [&'static str] {
        if self.runner.strangers { video::STRANGERS_INPUT } else { &[] }
    }
}
