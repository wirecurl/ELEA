//! QR codes in photos. No model takes part: `rxing` looks for them, code that works on whatever a stranger put into a
//! picture, so a panic in it only fails the photo.

use std::collections::HashSet;
use std::panic;
use std::path::Path;

use elea_ml_protocol::{Code, Failure, MAX_CODE_CHARACTERS, MAX_CODES, Outcome};
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage};
use rxing::common::HybridBinarizer;
use rxing::multi::MultipleBarcodeReader;
use rxing::qrcode::cpp_port::QrReader;
use rxing::{BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource, RXingResult};

use crate::models::Failed;
use crate::photo::{self, pixels};

pub fn read(image: &Path) -> Result<Outcome, Failed> {
    let photo = DynamicImage::from(photo::decode(image)?).into_luma8();
    let codes = panic::catch_unwind(|| find(&photo))
        .map_err(|_| Failed::new(Failure::Runtime, "looking for QR codes panicked"))?;
    Ok(Outcome::Codes { codes })
}

/// At half the size the noise of a large code is gone, which finds some that the full size misses.
fn find(photo: &GrayImage) -> Vec<Code> {
    let mut codes = found(photo);
    let (width, height) = (photo.width() / 2, photo.height() / 2);
    if width > 0 && height > 0 {
        for code in found(&imageops::resize(photo, width, height, FilterType::Triangle)) {
            if codes.iter().all(|known| known.text != code.text) {
                codes.push(code);
            }
        }
    }
    codes.truncate(MAX_CODES);
    codes
}

fn found(photo: &GrayImage) -> Vec<Code> {
    let (width, height) = photo.dimensions();
    let hints = DecodeHints {
        TryHarder: Some(true),
        PossibleFormats: Some(HashSet::from([BarcodeFormat::QR_CODE])),
        ..DecodeHints::default()
    };
    // What fails here is a photo too small to hold a code.
    let results = Luma8LuminanceSource::new(photo.as_raw().clone(), width, height)
        .map(|luminance| BinaryBitmap::new(HybridBinarizer::new(luminance)))
        .and_then(|mut bitmap| QrReader.decode_multiple_with_hints(&mut bitmap, &hints))
        .unwrap_or_default();
    results.iter().filter_map(|result| code(result, pixels(width), pixels(height))).collect()
}

fn code(result: &RXingResult, width: f32, height: f32) -> Option<Code> {
    let text = result.getText();
    if text.is_empty() || text.chars().count() > MAX_CODE_CHARACTERS {
        return None;
    }
    let &[top_left, top_right, bottom_left, bottom_right] = result.getPoints() else { return None };
    let corners = [top_left, top_right, bottom_right, bottom_left].map(|corner| [corner.x / width, corner.y / height]);
    corners.iter().flatten().all(|value| value.is_finite()).then(|| Code { text: text.to_owned(), corners })
}
