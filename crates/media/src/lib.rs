//! Media for Elea: metadata through exiftool, thumbnails, previews and hashes through vips, video
//! posters and transcodes through ffmpeg.
//!
//! Every tool runs as a subprocess with a timeout and is killed when it overruns or its future is
//! dropped. File paths are made absolute before they reach a tool, so a name starting with `-`
//! cannot become an option. [`Media`] is the entry point; share one per process.

mod capture_time;
mod edit;
mod error;
mod exiftool;
mod facts;
mod files;
mod limits;
mod metadata;
mod motion;
mod netpbm;
mod phash;
mod process;
mod raster;
mod render;
mod video;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use capture_time::{CaptureTime, CaptureTimeSource, local_time_at};
pub use edit::{EditedFiles, EditedPicture};
pub use error::{Error, Tool};
pub use facts::Facts;
pub use limits::Limits;
pub use metadata::{Exposure, Gps, MediaKind, Metadata, Orientation, Parsed, VideoFields, parse};
pub use motion::{Clip, speaks_of_clip};
pub use phash::PerceptualHash;
pub use render::{Rendered, Renditions};
pub use video::{AudioCodec, Container, Hdr, Playback, Probe, VideoCodec, needs_transcode};

use crate::exiftool::ExifTool;

const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Where the tools are. By default their names, looked up on `PATH`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tools {
    pub exiftool: PathBuf,
    pub vips: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Default for Tools {
    fn default() -> Self {
        Self { exiftool: "exiftool".into(), vips: "vips".into(), ffmpeg: "ffmpeg".into(), ffprobe: "ffprobe".into() }
    }
}

/// Runs the media tools. Callers keep to [`Limits::jobs`] calls at a time; each call then keeps
/// to its share of the processors.
#[derive(Debug)]
pub struct Media {
    tools: Tools,
    limits: Limits,
    exiftool: ExifTool,
    /// Whether the files come from strangers.
    confined: bool,
}

impl Media {
    #[must_use]
    pub fn new(tools: Tools, limits: Limits) -> Self {
        let exiftool = ExifTool::new(tools.exiftool.clone(), false);
        Self { tools, limits, exiftool, confined: false }
    }

    /// The same tools for files of strangers: with less memory, without RAW decoders and formats that were
    /// not tested against hostile files, and with processes of their own, so none holds up the others. The tools still
    /// run as the user of the server.
    #[must_use]
    pub fn for_strangers(&self) -> Self {
        let exiftool = ExifTool::new(self.tools.exiftool.clone(), true);
        Self { tools: self.tools.clone(), limits: self.limits, exiftool, confined: true }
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
        ];
        for (tool, program, version) in tools {
            process::run(tool, program, self.confined, &[OsString::from(version)], &[], CHECK_TIMEOUT).await?;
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

    /// Probes the streams of a video, or of the clip inside a motion photo, with ffprobe.
    pub async fn probe(&self, path: &Path, clip: Option<Clip>) -> Result<Probe, Error> {
        let path = files::regular_file(path).await?;
        let args: Vec<OsString> = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]
            .into_iter()
            .chain(self.video_input().iter().copied())
            .map(OsString::from)
            .chain([files::ffmpeg_input(&path, clip)])
            .collect();
        let json = process::run(Tool::Ffprobe, &self.tools.ffprobe, self.confined, &args, &[], PROBE_TIMEOUT).await?;
        let mut probe = video::parse_probe(&json)?;
        probe.index_last = probe.container == Container::Mp4 && motion::index_last(path, clip).await?;
        Ok(probe)
    }

    /// The options before a video ffmpeg and ffprobe open.
    pub(crate) fn video_input(&self) -> &'static [&'static str] {
        if self.confined { video::STRANGERS_INPUT } else { &[] }
    }
}
