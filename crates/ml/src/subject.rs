//! Finding the subject of a photo with `BiRefNet`, which tells for every pixel how sure it is that it belongs to it.

use std::path::Path;

use elea_ml_protocol::Outcome;
use image::imageops::{FilterType, resize};
use ort::session::Session;
use ort::value::Tensor;

use crate::map;
use crate::models::{Failed, PhotoModel, runtime};
use crate::photo;

/// The model takes a square of this side, whatever the shape of the photo.
const SIDE: u32 = 1024;
const CELLS: usize = 1024 * 1024;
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
        let size = map::size(photo.dimensions());
        let squashed = resize(&photo, SIDE, SIDE, FilterType::Triangle);
        drop(photo);
        let input = Tensor::from_array(([1, 3, CELLS / 1024, CELLS / 1024], map::planes(squashed.as_raw())))
            .map_err(runtime)?;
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
        Ok(Outcome::Subject { map: Some(map::encoded(&map::scaled(&map::shares((SIDE, SIDE), shares)?, size))?) })
    }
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
}
