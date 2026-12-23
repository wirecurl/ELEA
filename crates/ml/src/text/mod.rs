//! Text: a PP-OCR detector finds the lines in a photo and a PP-OCR recogniser reads each, in the languages written in
//! Latin letters and more.
//!
//! Pre- and postprocessing follow `PaddleOCR`, which published the models. Both take blue, green and red in that
//! order: the detector with the mean and deviation of `ImageNet`, the recogniser a line laid flat and 48 pixels high as
//! `v / 127.5 - 1`.

mod characters;
mod order;
mod region;

use std::path::Path;
use std::time::{Duration, Instant};

use elea_ml_protocol::{Failure, MAX_CHARACTERS, MAX_LINES, Outcome, TextLine};
use image::RgbImage;
use image::imageops::FilterType;
use ort::session::Session;
use ort::value::Tensor;

use self::characters::{Characters, Reading};
use self::order::Entry;
use self::region::{Map, Region, regions};
use crate::models::{Failed, PhotoModel, runtime};
use crate::photo::{self, Point, cells, pixels, sampled};

/// The longest side the detector sees the photo at. On photographed receipts, letters, signs and screenshots the lines
/// it finds hold more of the words than at 960, 1600 or 2048 pixels.
const LONGEST: u32 = 1280;
/// Every side the detector takes is a multiple of this.
const GRID: u32 = 32;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const DEVIATION: [f32; 3] = [0.229, 0.224, 0.225];

/// The height the recogniser takes a line at, and the longest it is laid out to.
const LINE: usize = 48;
const MAX_WIDTH: f32 = 3200.0;
const MIN_WIDTH: f32 = 8.0;
/// A line read with less than this may be upside down.
const DOUBTFUL: f32 = 0.8;
/// How much surer the other way up has to be.
const SURER: f32 = 0.05;
/// What the recogniser makes of patterns that are no text is short and unsure.
const MIN_CONFIDENCE: f32 = 0.6;
const MIN_CONFIDENCE_SHORT: f32 = 0.85;
const SHORT: usize = 3;
/// How long one photo may be read; what a page of small print takes many times over on a small computer.
const PATIENCE: Duration = Duration::from_secs(60);

pub struct TextModels {
    detector: Session,
    recogniser: Session,
    characters: Characters,
}

impl TextModels {
    pub fn new(detector: Session, recogniser: Session, characters: &Path) -> Result<Self, Failed> {
        Ok(Self { detector, recogniser, characters: Characters::load(characters)? })
    }

    fn detect(&mut self, photo: &RgbImage) -> Result<Vec<Region>, Failed> {
        let (width, height) = (fitted(photo.width(), photo), fitted(photo.height(), photo));
        // Triangle averages over what it leaves out, so thin letters stay.
        let scaled = image::imageops::resize(photo, width, height, FilterType::Triangle);
        let scale = Point { x: pixels(photo.width()) / pixels(width), y: pixels(photo.height()) / pixels(height) };
        let side = |side: u32| usize::try_from(side).unwrap_or(usize::MAX);
        let (columns, rows) = (side(width), side(height));
        let tensor = Tensor::from_array(([1, 3, rows, columns], normalised(&scaled))).map_err(runtime)?;
        drop(scaled);
        let outputs = self.detector.run(ort::inputs![tensor]).map_err(runtime)?;
        let (_, values) = outputs[0].try_extract_tensor::<f32>().map_err(runtime)?;
        if values.len() != rows * columns {
            return Err(runtime(format!("the detector answered {} values for {columns} x {rows}", values.len())));
        }
        Ok(regions(&Map { values, width: columns, scale }, MAX_LINES))
    }

    fn read(&mut self, photo: &RgbImage, region: &Region) -> Result<Reading, Failed> {
        let line = flat(photo, region);
        let input = Tensor::from_array(([1, 3, LINE, line.len() / (3 * LINE)], line)).map_err(runtime)?;
        let outputs = self.recogniser.run(ort::inputs![input]).map_err(runtime)?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(runtime)?;
        let classes = self.characters.classes();
        if shape.last().and_then(|&last| usize::try_from(last).ok()) != Some(classes) {
            let message = format!("the recogniser answers {shape:?} and not for {classes} characters");
            return Err(Failed::new(Failure::ModelDamaged, message));
        }
        Ok(self.characters.read(values))
    }

    /// The line at `region` the way up that reads better, with what its order depends on, unless it is no text.
    fn line(&mut self, photo: &RgbImage, region: &Region) -> Result<Option<(Entry, TextLine)>, Failed> {
        let (mut region, mut reading) = (region.clone(), self.read(photo, region)?);
        if reading.confidence < DOUBTFUL {
            let turned = region.turned();
            let other = self.read(photo, &turned)?;
            if other.confidence > reading.confidence + SURER {
                (region, reading) = (turned, other);
            }
        }
        if !readable(&reading) {
            return Ok(None);
        }
        let (width, height) = (pixels(photo.width()), pixels(photo.height()));
        let entry = Entry {
            middle: region.at(region.length / 2.0, region.height / 2.0),
            along: region.along,
            length: region.length,
            height: region.height,
            characters: reading.text.chars().count(),
        };
        let line = TextLine {
            text: reading.text,
            confidence: reading.confidence,
            corners: region.corners().map(|corner| [corner.x / width, corner.y / height]),
            words: reading.words,
            goes_on: false,
        };
        Ok(Some((entry, line)))
    }
}

impl PhotoModel for TextModels {
    fn answer(&mut self, image: &Path) -> Result<Outcome, Failed> {
        let photo = photo::decode(image)?;
        let begun = Instant::now();
        let regions = self.detect(&photo)?;
        let (mut entries, mut lines, mut length) = (Vec::new(), Vec::new(), 0);
        for region in regions {
            if begun.elapsed() > PATIENCE {
                break;
            }
            let Some((entry, line)) = self.line(&photo, &region)? else { continue };
            length += entry.characters;
            if length > MAX_CHARACTERS {
                break;
            }
            entries.push(entry);
            lines.push(line);
        }
        // Single letters all by themselves are ornaments, bolts and windows.
        if !lines.iter().any(|line| significant(&line.text) > 1) {
            return Ok(Outcome::Text { lines: Vec::new() });
        }
        let ordered =
            order::reading(&entries).into_iter().map(|(index, goes_on)| TextLine { goes_on, ..lines[index].clone() });
        Ok(Outcome::Text { lines: ordered.collect() })
    }
}

/// The letters and digits in a text.
fn significant(text: &str) -> usize {
    text.chars().filter(|character| character.is_alphanumeric()).count()
}

fn readable(reading: &Reading) -> bool {
    match significant(&reading.text) {
        0 => false,
        1..=SHORT => reading.confidence >= MIN_CONFIDENCE_SHORT,
        _ => reading.confidence >= MIN_CONFIDENCE,
    }
}

/// A side of the photo as the detector takes it.
fn fitted(side: u32, photo: &RgbImage) -> u32 {
    let scale = (pixels(LONGEST) / pixels(photo.width().max(photo.height()))).min(1.0);
    // At most `LONGEST`.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (pixels(side) * scale / pixels(GRID)).round() as u32;
    steps.max(1) * GRID
}

/// The photo as the detector takes it, channel by channel.
fn normalised(photo: &RgbImage) -> Vec<f32> {
    let channels = [2, 1, 0].into_iter().zip(MEAN.into_iter().zip(DEVIATION));
    channels
        .flat_map(|(channel, (mean, deviation))| {
            photo.pixels().map(move |pixel| (f32::from(pixel.0[channel]) / 255.0 - mean) / deviation)
        })
        .collect()
}

/// The line laid flat, as the recogniser takes it: 48 pixels high, channel by channel.
fn flat(photo: &RgbImage, region: &Region) -> Vec<f32> {
    let bow = region.bend.map(|bend| Bow::new(region, bend));
    let (length, height) = bow.as_ref().map_or((region.length, region.height), |bow| (bow.length(), bow.bend.height));
    let scale = height / cells(LINE);
    // Between `MIN_WIDTH` and `MAX_WIDTH`.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let width = (length / scale).ceil().clamp(MIN_WIDTH, MAX_WIDTH) as usize;
    // Large letters have several pixels of the photo in one of the line; their mean keeps them from fraying.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let samples = scale.ceil().clamp(1.0, 16.0) as usize;
    let (columns, rows) = (width * samples, LINE * samples);
    let edge = Point { x: pixels(photo.width() - 1), y: pixels(photo.height() - 1) };
    let share = 1.0 / (127.5 * cells(samples * samples));
    let plane = width * LINE;
    let mut values = vec![-1.0; 3 * plane];
    for column in 0..columns {
        let x = (cells(column) + 0.5) / cells(columns) * length;
        let middle = bow.as_ref().map(|bow| bow.place(x));
        for row in 0..rows {
            let y = (cells(row) + 0.5) / cells(rows) * height;
            let point = match &middle {
                Some((middle, down)) => {
                    let off = y - height / 2.0;
                    region.at(middle.x + off * down.x, middle.y + off * down.y)
                }
                None => region.at(x, y),
            };
            let inside = Point { x: (point.x - 0.5).clamp(0.0, edge.x), y: (point.y - 0.5).clamp(0.0, edge.y) };
            let [red, green, blue] = sampled(photo, inside);
            let cell = row / samples * width + column / samples;
            for (channel, value) in [blue, green, red].into_iter().enumerate() {
                values[channel * plane + cell] += value * share;
            }
        }
    }
    values
}

/// The middle of a bent line by the way along it.
struct Bow<'a> {
    region: &'a Region,
    bend: region::Bend,
    /// How far it is to the end of each of the equal steps from the start of the bend.
    ways: Vec<f32>,
}

impl<'a> Bow<'a> {
    const STEPS: usize = 256;

    fn new(region: &'a Region, bend: region::Bend) -> Self {
        let step = (bend.end - bend.start) / cells(Self::STEPS);
        let ways = (0..Self::STEPS)
            .scan(0.0, |way, index| {
                *way += step * bend.slope(bend.start + (cells(index) + 0.5) * step).hypot(1.0);
                Some(*way)
            })
            .collect();
        Self { region, bend, ways }
    }

    fn length(&self) -> f32 {
        self.ways.last().copied().unwrap_or(self.region.length)
    }

    /// The middle of the line that far along it, and which way is down there.
    fn place(&self, way: f32) -> (Point, Point) {
        let index = self.ways.partition_point(|&end| end < way).min(Self::STEPS - 1);
        let from = if index == 0 { 0.0 } else { self.ways[index - 1] };
        let share = (way - from) / (self.ways[index] - from);
        let x = self.bend.start + (cells(index) + share) * (self.bend.end - self.bend.start) / cells(Self::STEPS);
        let slope = self.bend.slope(x);
        let length = slope.hypot(1.0);
        (Point { x, y: self.bend.middle(x) }, Point { x: -slope / length, y: 1.0 / length })
    }
}

#[cfg(test)]
mod tests {
    use image::Rgb;

    use super::*;

    fn reading(text: &str, confidence: f32) -> Reading {
        Reading { text: text.to_owned(), confidence, words: Vec::new() }
    }

    #[test]
    fn the_detector_sees_large_photos_smaller_and_none_larger() {
        for ((width, height), fits) in
            [((2048, 1365), (1280, 864)), ((1000, 500), (992, 512)), ((10_000, 20), (1280, 32)), ((1, 1), (32, 32))]
        {
            let photo = RgbImage::new(width, height);
            assert_eq!((fitted(width, &photo), fitted(height, &photo)), fits);
        }
    }

    #[test]
    fn short_texts_have_to_be_surer() {
        for (text, confidence, expected) in [
            ("Wien", 0.6, true),
            ("Wien", 0.59, false),
            ("12", 0.84, false),
            ("12", 0.85, true),
            ("--- . ---", 1.0, false),
            ("", 1.0, false),
            ("| 7 |", 0.7, false),
        ] {
            assert_eq!(readable(&reading(text, confidence)), expected, "{text} at {confidence}");
        }
    }

    #[test]
    fn a_line_is_laid_flat_from_the_photo_and_its_edges_go_on_beyond() {
        let mut photo = RgbImage::from_pixel(100, 60, Rgb([255, 0, 0]));
        for (x, y) in (50..100).flat_map(|x| (0..60).map(move |y| (x, y))) {
            photo.put_pixel(x, y, Rgb([0, 0, 255]));
        }
        let along = Point { x: 1.0, y: 0.0 };
        let region = Region { origin: Point { x: -50.0, y: -20.0 }, along, length: 200.0, height: 96.0, bend: None };

        let values = flat(&photo, &region);

        let (width, plane) = (100, 100 * LINE);
        assert_eq!(values.len(), 3 * plane);
        let colour = |x: usize, y: usize| [0, 1, 2].map(|channel| values[channel * plane + y * width + x]);
        for y in [0, 20, 47] {
            for (x, expected) in [(0, [-1.0, -1.0, 1.0]), (48, [-1.0, -1.0, 1.0]), (51, [1.0, -1.0, -1.0])] {
                assert!(colour(x, y).iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "blue, green, red");
            }
        }
    }

    #[test]
    fn a_bent_line_is_straight_once_flat() {
        // White between two circles around (200, 260).
        let mut photo = RgbImage::new(400, 200);
        for (x, y, pixel) in photo.enumerate_pixels_mut() {
            let away = (pixels(x) - 200.0).hypot(pixels(y) - 260.0);
            if (190.0..210.0).contains(&away) {
                *pixel = Rgb([255; 3]);
            }
        }
        // The circle of radius 200 between the two, close to its top at (200, 60).
        let parabola = [1.0 / 400.0, -1.0, 160.0];
        let bend = region::Bend { parabola, start: 130.0, end: 270.0, height: 48.0 };
        let origin = Point { x: 0.0, y: 0.0 };
        let region = Region { origin, along: Point { x: 1.0, y: 0.0 }, length: 400.0, height: 200.0, bend: Some(bend) };

        let values = flat(&photo, &region);

        let width = values.len() / 3 / LINE;
        assert!((142..150).contains(&width), "longer than its chord of 140: {width}");
        for x in [5, width / 2, width - 5] {
            assert!(values[24 * width + x] > 0.99, "the middle at {x}");
            assert!(values[2 * width + x] < -0.99 && values[45 * width + x] < -0.99, "beside it at {x}");
        }
    }
}
