//! SigLIP 2 at 224 px: an image tower and a text tower that embed photos and search texts into one space, where the
//! cosine of two embeddings says how well they match.
//!
//! Preprocessing follows `open_clip`, which the model was exported from: photos are squashed to 224 x 224 with bicubic
//! filtering and scaled to [-1, 1]; texts are canonicalised, tokenised with the Gemma tokenizer, end with `<eos>` and
//! are padded to 64 tokens.

use std::path::Path;

use elea_ml_protocol::{Failure, Outcome};
use image::imageops::FilterType;
use ort::session::Session;
use ort::value::Tensor;
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

use crate::models::{Failed, PhotoModel, normalised, runtime};
use crate::photo;

const IMAGE_SIZE: u32 = 224;
const CONTEXT_LENGTH: usize = 64;
const PAD: &str = "<pad>";

pub struct ImageTower {
    session: Session,
}

impl ImageTower {
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl PhotoModel for ImageTower {
    fn answer(&mut self, image: &Path) -> Result<Outcome, Failed> {
        let pixels = pixels(image)?;
        let size = usize::try_from(IMAGE_SIZE).unwrap_or(usize::MAX);
        let input = Tensor::from_array(([1, 3, size, size], pixels)).map_err(runtime)?;
        let outputs = self.session.run(ort::inputs!["image" => input]).map_err(runtime)?;
        let (_, values) = outputs["image_embedding"].try_extract_tensor::<f32>().map_err(runtime)?;
        Ok(Outcome::Embedding { values: normalised(values)?.0 })
    }
}

pub struct TextTower {
    session: Session,
    tokenizer: Tokenizer,
}

impl TextTower {
    pub fn new(session: Session, tokenizer: &Path) -> Result<Self, Failed> {
        let damaged = |error: &dyn std::fmt::Display| {
            Failed::new(Failure::ModelDamaged, format!("{}: {error}", tokenizer.display()))
        };
        let mut tokenizer = Tokenizer::from_file(tokenizer).map_err(|error| damaged(&error))?;
        let pad_id = tokenizer.token_to_id(PAD).ok_or_else(|| damaged(&"the tokenizer has no <pad>"))?;
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::Fixed(CONTEXT_LENGTH),
            pad_id,
            pad_token: PAD.to_owned(),
            ..PaddingParams::default()
        }));
        tokenizer
            .with_truncation(Some(TruncationParams { max_length: CONTEXT_LENGTH, ..TruncationParams::default() }))
            .map_err(|error| damaged(&error))?;
        Ok(Self { session, tokenizer })
    }

    pub fn embed(&mut self, text: &str) -> Result<Vec<f32>, Failed> {
        let encoding = self.tokenizer.encode(canonical(text), true).map_err(runtime)?;
        let ids: Vec<i64> = encoding.get_ids().iter().map(|&id| i64::from(id)).collect();
        let input = Tensor::from_array(([1, ids.len()], ids)).map_err(runtime)?;
        let outputs = self.session.run(ort::inputs!["text" => input]).map_err(runtime)?;
        let (_, values) = outputs["text_embedding"].try_extract_tensor::<f32>().map_err(runtime)?;
        Ok(normalised(values)?.0)
    }
}

/// The photo as the image tower takes it: 3 x 224 x 224 values in [-1, 1], channel by channel.
fn pixels(path: &Path) -> Result<Vec<f32>, Failed> {
    let decoded = photo::decode(path)?;
    let squashed = image::imageops::resize(&decoded, IMAGE_SIZE, IMAGE_SIZE, FilterType::CatmullRom);
    let plane = squashed.as_raw().len() / 3;
    let mut values = vec![0.0; squashed.as_raw().len()];
    for (index, pixel) in squashed.as_raw().as_chunks::<3>().0.iter().enumerate() {
        for (channel, &value) in pixel.iter().enumerate() {
            values[channel * plane + index] = f32::from(value) / 127.5 - 1.0;
        }
    }
    Ok(values)
}

/// `open_clip`'s `canonicalize_text`: underscores become spaces, ASCII punctuation goes, letters are lower case and
/// runs of white space one space.
fn canonical(text: &str) -> String {
    let cleaned: String =
        text.chars().map(|c| if c == '_' { ' ' } else { c }).filter(|c| !c.is_ascii_punctuation()).collect();
    cleaned.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_canonicalised_like_open_clip() {
        assert_eq!(canonical("  Hund am  Strand! "), "hund am strand");
        assert_eq!(canonical("snow_in_the-mountains?"), "snow in themountains");
        assert_eq!(canonical("Geburtstagstorte, 2024 (Ölbild)"), "geburtstagstorte 2024 ölbild");
        assert_eq!(canonical("ÄÖÜ\tß\n„Zitat“"), "äöü ß „zitat“");
        assert_eq!(canonical("?!"), "");
    }

    #[test]
    fn photos_become_planes_of_values_from_minus_one_to_one() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("red.jpg");
        image::RgbImage::from_pixel(640, 480, image::Rgb([255, 0, 0])).save(&path).expect("saved");

        let values = pixels(&path).expect("decoded");

        let plane = 224 * 224;
        assert_eq!(values.len(), 3 * plane);
        let mean = |channel: usize| values[channel * plane..(channel + 1) * plane].iter().sum::<f32>() / 50_176.0;
        assert!(mean(0) > 0.95 && mean(1) < -0.95 && mean(2) < -0.95, "{} {} {}", mean(0), mean(1), mean(2));
    }
}
