use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use crate::raw::Refusal;

/// The external program an error came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    ExifTool,
    Vips,
    Ffmpeg,
    Ffprobe,
    /// `elea-raw`, which develops camera files.
    Raw,
    /// `elea-confine`, which starts the others.
    Confine,
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Tool::ExifTool => "exiftool",
            Tool::Vips => "vips",
            Tool::Ffmpeg => "ffmpeg",
            Tool::Ffprobe => "ffprobe",
            Tool::Raw => "elea-raw",
            Tool::Confine => "elea-confine",
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{tool} was not found at {}", path.display())]
    ToolMissing { tool: Tool, path: PathBuf },
    #[error("{tool} could not be started")]
    Spawn {
        tool: Tool,
        #[source]
        source: io::Error,
    },
    #[error("{tool} did not finish within {} s", timeout.as_secs())]
    Timeout { tool: Tool, timeout: Duration },
    #[error("{tool} failed ({status}): {stderr}")]
    Failed { tool: Tool, status: String, stderr: String },
    #[error("{tool} gave unexpected output: {message}")]
    Output { tool: Tool, message: String },
    /// exiftool could not read the file at all, for example because its type is unknown.
    #[error("the file cannot be read: {message}")]
    Unreadable { message: String },
    #[error("not an image or video: {mime_type}")]
    Unsupported { mime_type: String },
    #[error("the sensor data is not developed: {0}")]
    Undeveloped(#[from] Refusal),
    #[error("not an XMP file")]
    NotXmp,
    #[error("the file has no video stream")]
    NoVideoStream,
    #[error("not a regular file: {}", path.display())]
    NotAFile { path: PathBuf },
    /// The path cannot be handed to a tool safely, for example because it contains a line break.
    #[error("the path cannot be passed to the media tools: {}", path.display())]
    UnsafePath { path: PathBuf },
    #[error(transparent)]
    UnknownLook(#[from] elea_color::UnknownLook),
    #[error(transparent)]
    MissingSubject(#[from] elea_color::MissingSubject),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<elea_color::NotDrawn> for Error {
    fn from(problem: elea_color::NotDrawn) -> Self {
        match problem {
            elea_color::NotDrawn::Look(problem) => problem.into(),
            elea_color::NotDrawn::Subject(problem) => problem.into(),
        }
    }
}
