//! Maps of a photo, which say of each place how much of it is what a model looked for, and photos as such models take
//! them.

use std::io::Cursor;

use base64ct::{Base64, Encoding};
use elea_ml_protocol::MAP_SIDE;
use image::codecs::png::{CompressionType, FilterType as RowFilter, PngEncoder};
use image::imageops::{FilterType, resize};
use image::{GrayImage, ImageBuffer, ImageEncoder, Luma};

use crate::models::{Failed, runtime};

const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];

/// How much of each place it is, from 0 to 1.
pub type Shares = ImageBuffer<Luma<f32>, Vec<f32>>;

/// The pixels of a photo as the models take them, channel by channel.
pub fn planes(pixels: &[u8]) -> Vec<f32> {
    let mut values = vec![0.0; pixels.len()];
    let plane = pixels.len() / 3;
    for (index, pixel) in pixels.as_chunks::<3>().0.iter().enumerate() {
        for (channel, &value) in pixel.iter().enumerate() {
            values[channel * plane + index] = (f32::from(value) / 255.0 - MEAN[channel]) / DEVIATION[channel];
        }
    }
    values
}

/// How large the map of a photo is: of its shape, and no larger than it is.
pub fn size((width, height): (u32, u32)) -> (u32, u32) {
    if width.max(height) <= MAP_SIDE { (width, height) } else { fitted((width, height), MAP_SIDE) }
}

/// The shape of a photo with a longer side of `side`.
pub fn fitted((width, height): (u32, u32), side: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    let scaled = |length: u32| ((length * side + long / 2) / long).max(1);
    (scaled(width), scaled(height))
}

pub fn shares((width, height): (u32, u32), values: Vec<f32>) -> Result<Shares, Failed> {
    Shares::from_raw(width, height, values).ok_or_else(|| runtime("the map has another size"))
}

pub fn scaled(shares: &Shares, (width, height): (u32, u32)) -> Shares {
    resize(shares, width, height, FilterType::Triangle)
}

/// From 0 at `from` and below to 1 at `to` and above, without a bend.
pub fn step(value: f32, from: f32, to: f32) -> f32 {
    let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// The map as a PNG in 8-bit grey, as base64.
pub fn encoded(shares: &Shares) -> Result<String, Failed> {
    let map = GrayImage::from_fn(shares.width(), shares.height(), |x, y| Luma([grey(shares.get_pixel(x, y).0[0])]));
    let mut png = Cursor::new(Vec::new());
    PngEncoder::new_with_quality(&mut png, CompressionType::Best, RowFilter::Adaptive)
        .write_image(map.as_raw(), map.width(), map.height(), image::ExtendedColorType::L8)
        .map_err(runtime)?;
    Ok(Base64::encode_string(png.get_ref()))
}

// Clamped to the range of a byte, with nothing behind the point.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn grey(share: f32) -> u8 {
    (share * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_has_the_shape_of_the_photo_and_is_no_larger() {
        for (photo, map) in [
            ((2048, 1536), (512, 384)),
            ((1365, 2048), (341, 512)),
            ((513, 300), (512, 299)),
            ((300, 200), (300, 200)),
            ((4096, 1), (512, 1)),
            ((1, 1), (1, 1)),
        ] {
            assert_eq!(size(photo), map, "{photo:?}");
        }
    }

    #[test]
    fn a_photo_becomes_the_values_the_model_was_trained_with() {
        let values = planes(&[255, 0, 0, 0, 255, 0]);
        let expected = [2.2489, -2.1179, -2.0357, 2.4286, -1.8044, -1.8044];
        assert!(values.iter().zip(expected).all(|(value, expected)| (value - expected).abs() < 1e-3), "{values:?}");
    }
}
