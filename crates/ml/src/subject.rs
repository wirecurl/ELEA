//! Finding the subject of a photo with `BiRefNet`, which tells for every pixel how sure it is that it belongs to it.

use std::io::Cursor;
use std::path::Path;

use base64ct::{Base64, Encoding};
use elea_ml_protocol::{MAP_SIDE, Outcome};
use image::codecs::png::{CompressionType, FilterType as RowFilter, PngEncoder};
use image::imageops::{FilterType, resize};
use image::{GrayImage, ImageBuffer, ImageEncoder, Luma};
use ort::session::Session;
use ort::value::Tensor;

use crate::models::{Failed, PhotoModel, runtime};
use crate::photo;

/// The model takes a square of this side, whatever the shape of the photo.
const SIDE: u32 = 1024;
const CELLS: usize = 1024 * 1024;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];
/// Less of a photo than this is no subject.
const LEAST_AREA: f32 = 0.01;
/// How much of what the model holds possible it has to be sure of. In a photo without a subject, such as a landscape,
/// it is half sure of much.
const LEAST_SURE: f32 = 0.9;

pub struct SubjectModel {
    session: Session,
}

impl SubjectModel {
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl PhotoModel for SubjectModel {
    fn answer(&mut self, image: &Path) -> Result<Outcome, Failed> {
        let photo = photo::decode(image)?;
        let size = map_size(photo.dimensions());
        let squashed = resize(&photo, SIDE, SIDE, FilterType::Triangle);
        drop(photo);
        let input =
            Tensor::from_array(([1, 3, CELLS / 1024, CELLS / 1024], planes(squashed.as_raw()))).map_err(runtime)?;
        drop(squashed);
        let outputs = self.session.run(ort::inputs!["input_image" => input]).map_err(runtime)?;
        let output = outputs.get("output_image").ok_or_else(|| runtime("the model has no output_image"))?;
        let (_, values) = output.try_extract_tensor::<f32>().map_err(runtime)?;
        let shares: Vec<f32> = values.iter().map(|&value| 1.0 / (1.0 + (-value).exp())).collect();
        if shares.len() != CELLS || shares.iter().any(|share| share.is_nan()) {
            return Err(runtime("the model answered without a map"));
        }
        if !is_clear(&shares) {
            return Ok(Outcome::Subject { map: None });
        }
        Ok(Outcome::Subject { map: Some(Base64::encode_string(&png(&map(shares, size)?)?)) })
    }
}

/// The photo as the model takes it, channel by channel.
fn planes(squashed: &[u8]) -> Vec<f32> {
    let mut values = vec![0.0; squashed.len()];
    let plane = squashed.len() / 3;
    for (index, pixel) in squashed.as_chunks::<3>().0.iter().enumerate() {
        for (channel, &value) in pixel.iter().enumerate() {
            values[channel * plane + index] = (f32::from(value) / 255.0 - MEAN[channel]) / DEVIATION[channel];
        }
    }
    values
}

/// Whether what the model found is a subject: large enough, and with hardly anything it is unsure of.
fn is_clear(shares: &[f32]) -> bool {
    // The part it holds possible of what it takes for subject, that part, and what it holds possible beyond.
    let (mut area, mut inside, mut beyond) = (0_usize, 0.0_f32, 0.0_f32);
    // In rows, as a single sum of a million numbers loses digits.
    for row in shares.chunks(1024) {
        let (mut within, mut without) = (0.0, 0.0);
        for &share in row {
            if share > 0.5 {
                area += 1;
                within += share;
            } else {
                without += share;
            }
        }
        inside += within;
        beyond += without;
    }
    let area = photo::cells(area);
    area >= LEAST_AREA * photo::cells(shares.len()) && inside >= LEAST_SURE * (area + beyond)
}

/// The shape of the photo, no larger than it is.
fn map_size((width, height): (u32, u32)) -> (u32, u32) {
    let long = width.max(height).max(1);
    let scaled = |side: u32| if long <= MAP_SIDE { side } else { ((side * MAP_SIDE + long / 2) / long).max(1) };
    (scaled(width), scaled(height))
}

fn map(shares: Vec<f32>, (width, height): (u32, u32)) -> Result<GrayImage, Failed> {
    let shares: ImageBuffer<Luma<f32>, _> =
        ImageBuffer::from_raw(SIDE, SIDE, shares).ok_or_else(|| runtime("the map has another size"))?;
    let scaled = resize(&shares, width, height, FilterType::Triangle);
    // Clamped to the range of a byte, with nothing behind the point.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let grey = |share: f32| (share * 255.0).round().clamp(0.0, 255.0) as u8;
    Ok(GrayImage::from_fn(width, height, |x, y| Luma([grey(scaled.get_pixel(x, y).0[0])])))
}

fn png(map: &GrayImage) -> Result<Vec<u8>, Failed> {
    let mut png = Cursor::new(Vec::new());
    PngEncoder::new_with_quality(&mut png, CompressionType::Best, RowFilter::Adaptive)
        .write_image(map.as_raw(), map.width(), map.height(), image::ExtendedColorType::L8)
        .map_err(runtime)?;
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map where the first `sure` of a thousand cells are subject, the next `unsure` halfway below it.
    fn shares(sure: usize, unsure: usize) -> Vec<f32> {
        (0..CELLS)
            .map(|index| index % 1000)
            .map(|cell| {
                if cell < sure {
                    0.99
                } else if cell < sure + unsure {
                    0.4
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn a_subject_is_large_enough_and_the_model_sure_of_it() {
        assert!(is_clear(&shares(300, 0)));
        assert!(is_clear(&shares(300, 60)), "a little it is unsure of");
        assert!(!is_clear(&shares(300, 90)), "much it is unsure of");
        assert!(is_clear(&shares(11, 0)), "a bird in the sky");
        assert!(!is_clear(&shares(9, 0)), "a speck");
        assert!(!is_clear(&shares(0, 500)));
        assert!(!is_clear(&shares(0, 0)));
        assert!(is_clear(&vec![1.0; CELLS]), "nothing but subject");
        assert!(!is_clear(&vec![0.6; CELLS]), "it holds everything possible");
    }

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
            assert_eq!(map_size(photo), map, "{photo:?}");
        }
    }

    #[test]
    fn a_photo_becomes_the_values_the_model_was_trained_with() {
        let values = planes(&[255, 0, 0, 0, 255, 0]);
        let expected = [2.2489, -2.1179, -2.0357, 2.4286, -1.8044, -1.8044];
        assert!(values.iter().zip(expected).all(|(value, expected)| (value - expected).abs() < 1e-3), "{values:?}");
    }
}
