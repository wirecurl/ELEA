//! Reading the photos the server hands over.

use std::path::Path;

use elea_ml_protocol::Failure;
use image::{ImageReader, Limits, RgbImage};

use crate::models::Failed;

/// Previews fit 2048 px; this bounds what a damaged or unexpected file may make the decoder allocate.
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;

pub fn decode(path: &Path) -> Result<RgbImage, Failed> {
    let unreadable =
        |error: &dyn std::fmt::Display| Failed::new(Failure::ImageUnreadable, format!("{}: {error}", path.display()));
    let mut reader = ImageReader::open(path)
        .map_err(|error| unreadable(&error))?
        .with_guessed_format()
        .map_err(|error| unreadable(&error))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    Ok(reader.decode().map_err(|error| unreadable(&error))?.into_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_no_image_is_unreadable() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("preview.jpg");
        std::fs::write(&path, b"not a jpeg").expect("written");

        for path in [path, dir.path().join("missing.jpg")] {
            assert_eq!(decode(&path).map_err(|failed| failed.failure), Err(Failure::ImageUnreadable));
        }
    }
}
