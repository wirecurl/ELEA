//! Media for Elea: metadata through exiftool, thumbnails, previews and hashes through vips, video
//! posters and transcodes through ffmpeg.

mod capture_time;
mod error;
mod limits;
mod metadata;

pub use capture_time::{CaptureTime, CaptureTimeSource};
pub use error::{Error, Tool};
pub use limits::Limits;
pub use metadata::{Gps, MediaKind, Metadata, Orientation, Parsed, VideoFields, parse};
