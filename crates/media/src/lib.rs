//! Media for Elea: metadata through exiftool, thumbnails, previews and hashes through vips, video
//! posters and transcodes through ffmpeg.
//!
//! Every tool runs as a subprocess with a timeout and is killed when it overruns or its future is
//! dropped. File paths are made absolute before they reach a tool, so a name starting with `-`
//! cannot become an option. [`Media`] is the entry point; share one per process.

mod capture_time;
mod error;
mod exiftool;
mod files;
mod limits;
mod metadata;
mod netpbm;
mod phash;
mod process;
mod render;

use std::path::{Path, PathBuf};

pub use capture_time::{CaptureTime, CaptureTimeSource};
pub use error::{Error, Tool};
pub use limits::Limits;
pub use metadata::{Gps, MediaKind, Metadata, Orientation, Parsed, VideoFields, parse};
pub use phash::PerceptualHash;
pub use render::{Rendered, Renditions};

use crate::exiftool::ExifTool;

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
}

impl Media {
    #[must_use]
    pub fn new(tools: Tools, limits: Limits) -> Self {
        let exiftool = ExifTool::new(tools.exiftool.clone());
        Self { tools, limits, exiftool }
    }

    #[must_use]
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Reads a file's metadata. Fails with [`Error::Unsupported`] for files that are neither an
    /// image nor a video and with [`Error::Unreadable`] for files exiftool cannot read at all.
    pub async fn read(&self, path: &Path) -> Result<Metadata, Error> {
        let path = files::regular_file(path).await?;
        let raw = self.exiftool.read(&path).await?;
        let parsed = parse(&raw)?;
        Ok(Metadata { raw, parsed })
    }
}
