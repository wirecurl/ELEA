//! Reading the photos the server hands over.

use std::path::Path;

use elea_ml_protocol::Failure;
use image::{ImageReader, Limits, Rgb, RgbImage};

use crate::models::Failed;

/// Previews fit 2048 px; these bound what a damaged or unexpected file may make the decoder allocate.
const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;

pub fn decode(path: &Path) -> Result<RgbImage, Failed> {
    let unreadable =
        |error: &dyn std::fmt::Display| Failed::new(Failure::ImageUnreadable, format!("{}: {error}", path.display()));
    let mut reader = ImageReader::open(path)
        .map_err(|error| unreadable(&error))?
        .with_guessed_format()
        .map_err(|error| unreadable(&error))?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    Ok(reader.decode().map_err(|error| unreadable(&error))?.into_rgb8())
}

/// A place in a photo, in its pixels; the middle of the first is at 0, 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Side lengths and coordinates of photos are far below 2^24, where `f32` stops counting.
#[expect(clippy::cast_precision_loss)]
pub fn pixels(value: u32) -> f32 {
    value as f32
}

#[expect(clippy::cast_precision_loss)]
pub fn cells(value: usize) -> f32 {
    value as f32
}

/// The colour between the four pixels around `point`; black outside the photo.
pub fn sampled(photo: &RgbImage, point: Point) -> [f32; 3] {
    let (left, top) = (point.x.floor(), point.y.floor());
    let (right_share, bottom_share) = (point.x - left, point.y - top);
    let mut colour = [0.0; 3];
    for (x, y, share) in [
        (left, top, (1.0 - right_share) * (1.0 - bottom_share)),
        (left + 1.0, top, right_share * (1.0 - bottom_share)),
        (left, top + 1.0, (1.0 - right_share) * bottom_share),
        (left + 1.0, top + 1.0, right_share * bottom_share),
    ] {
        if x < 0.0 || y < 0.0 {
            continue;
        }
        // Not negative, and beyond the photo there is no pixel.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        if let Some(Rgb(pixel)) = photo.get_pixel_checked(x as u32, y as u32) {
            for (sum, &value) in colour.iter_mut().zip(pixel) {
                *sum += share * f32::from(value);
            }
        }
    }
    colour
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
