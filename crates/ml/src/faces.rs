//! Faces: a SCRFD model finds them with five landmarks each, an `ArcFace` model embeds each into a space where the
//! cosine of two faces says how alike they are.
//!
//! Pre- and postprocessing follow `InsightFace`, which published the models: the detector takes RGB as `(v - 127.5) / 128`
//! and answers for strides 8, 16 and 32 with two anchors per cell; the recogniser takes a face turned and scaled so
//! its landmarks lie on a fixed template of 112 x 112 pixels, as `(v - 127.5) / 127.5`.

use std::path::Path;

use elea_ml_protocol::{Face, MAX_FACES, Outcome};
use image::imageops::FilterType;
use image::{Rgb, RgbImage};
use ort::session::Session;
use ort::value::Tensor;

use crate::models::{Failed, PhotoModel, normalised, runtime};
use crate::photo;

/// The longest side the detector sees the photo at. It finds most faces, also those that fill the photo.
const FIRST_PASS: u32 = 640;
/// The longest side for a second look at the faces of a group, which takes four times as long.
const SECOND_PASS: u32 = 1280;
/// Who is with somebody whose face is smaller than this, in pixels of the photo, may have been too small for the first
/// pass. On photos of crowds the second look then finds 99 % of the faces it would find if every photo got one.
const SMALL: f32 = 80.0;
/// Every side the detector takes is a multiple of its largest stride.
const GRID: u32 = 32;
const STRIDES: [usize; 3] = [8, 16, 32];
const ANCHORS: usize = 2;
/// Below, SCRFD's boxes are mostly not faces; `InsightFace` uses the same value.
const MIN_SCORE: f32 = 0.5;
/// Two boxes that overlap more than this are the same face.
const MAX_OVERLAP: f32 = 0.4;
/// Smaller faces have too little to tell people apart by.
const MIN_PIXELS: f32 = 32.0;

const FACE_SIZE: usize = 112;
/// Where the eyes, the nose and the corners of the mouth lie in what the recogniser takes.
const TEMPLATE: [Point; 5] = [
    Point { x: 38.2946, y: 51.6963 },
    Point { x: 73.5318, y: 51.5014 },
    Point { x: 56.0252, y: 71.7366 },
    Point { x: 41.5493, y: 92.3655 },
    Point { x: 70.7299, y: 92.2041 },
];

pub struct FaceModels {
    detector: Session,
    recogniser: Session,
}

impl FaceModels {
    pub fn new(detector: Session, recogniser: Session) -> Self {
        Self { detector, recogniser }
    }

    fn detect(&mut self, photo: &RgbImage) -> Result<Vec<Detection>, Failed> {
        let first = Input::new(photo, FIRST_PASS);
        let size = first.size;
        let mut found = self.pass(first)?;
        if may_miss_some(&found) {
            let second = Input::new(photo, SECOND_PASS);
            // A photo that fits the first pass would only be seen the same again.
            if second.size != size {
                found.extend(self.pass(second)?);
            }
        }
        Ok(distinct(found))
    }

    fn pass(&mut self, input: Input) -> Result<Vec<Detection>, Failed> {
        let Input { size: (width, height), scale, values } = input;
        let tensor = Tensor::from_array(([1, 3, height, width], values)).map_err(runtime)?;
        let outputs = self.detector.run(ort::inputs![tensor]).map_err(runtime)?;
        if outputs.len() != 3 * STRIDES.len() {
            return Err(runtime(format!("the detector has {} outputs", outputs.len())));
        }
        let mut found = Vec::new();
        for (index, stride) in STRIDES.into_iter().enumerate() {
            let values = |kind: usize| {
                outputs[kind * STRIDES.len() + index].try_extract_tensor::<f32>().map(|(_, v)| v).map_err(runtime)
            };
            let level = Level { stride, columns: width.div_ceil(stride), scale };
            level.read(values(0)?, values(1)?, values(2)?, &mut found);
        }
        Ok(found)
    }

    fn embed(&mut self, photo: &RgbImage, landmarks: &[Point; 5]) -> Result<(Vec<f32>, f32), Failed> {
        let input = Tensor::from_array(([1, 3, FACE_SIZE, FACE_SIZE], aligned(photo, landmarks))).map_err(runtime)?;
        let outputs = self.recogniser.run(ort::inputs![input]).map_err(runtime)?;
        let (_, values) = outputs[0].try_extract_tensor::<f32>().map_err(runtime)?;
        normalised(values)
    }
}

/// Whether the first pass found somebody small enough for others to be too small for it.
fn may_miss_some(found: &[Detection]) -> bool {
    found.iter().any(|face| face.area.shorter() < SMALL)
}

impl PhotoModel for FaceModels {
    fn answer(&mut self, image: &Path) -> Result<Outcome, Failed> {
        let photo = photo::decode(image)?;
        let (width, height) = (pixels(photo.width()), pixels(photo.height()));
        let mut found: Vec<_> = self
            .detect(&photo)?
            .into_iter()
            .map(|found| Detection { area: found.area.within(width, height), ..found })
            .filter(|found| found.area.shorter() >= MIN_PIXELS)
            .collect();
        found.sort_by(|a, b| b.area.size().total_cmp(&a.area.size()));
        found.truncate(MAX_FACES);
        let faces = found
            .into_iter()
            .map(|Detection { area, score, landmarks }| {
                let (embedding, clarity) = self.embed(&photo, &landmarks)?;
                Ok(Face {
                    left: area.left / width,
                    top: area.top / height,
                    width: (area.right - area.left) / width,
                    height: (area.bottom - area.top) / height,
                    pixels: area.shorter(),
                    score,
                    clarity,
                    embedding,
                })
            })
            .collect::<Result<_, Failed>>()?;
        Ok(Outcome::Faces { faces })
    }
}

/// Side lengths and coordinates of photos are far below 2^24, where `f32` stops counting.
#[expect(clippy::cast_precision_loss)]
fn pixels(value: u32) -> f32 {
    value as f32
}

#[expect(clippy::cast_precision_loss)]
fn cells(value: usize) -> f32 {
    value as f32
}

/// The photo as the detector takes it: scaled down to fit, in the top left corner, the rest black.
struct Input {
    /// Width and height.
    size: (usize, usize),
    /// How much smaller it is than the photo, at most 1.
    scale: f32,
    values: Vec<f32>,
}

impl Input {
    fn new(photo: &RgbImage, longest: u32) -> Self {
        let scale = (pixels(longest) / pixels(photo.width().max(photo.height()))).min(1.0);
        let scaled;
        let fitted = if scale < 1.0 {
            // The product is at most `longest`.
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let side = |side: u32| ((pixels(side) * scale).round() as u32).max(1);
            // Triangle averages over what it leaves out, so small faces keep their shape.
            scaled = image::imageops::resize(photo, side(photo.width()), side(photo.height()), FilterType::Triangle);
            &scaled
        } else {
            photo
        };
        let padded = |side: u32| usize::try_from(side.next_multiple_of(GRID)).unwrap_or(usize::MAX);
        let (width, height) = (padded(fitted.width()), padded(fitted.height()));
        let plane = width * height;
        let mut values = vec![-127.5 / 128.0; 3 * plane];
        for (row, line) in fitted.rows().enumerate() {
            for (column, pixel) in line.enumerate() {
                for (channel, &value) in pixel.0.iter().enumerate() {
                    values[channel * plane + row * width + column] = (f32::from(value) - 127.5) / 128.0;
                }
            }
        }
        Self { size: (width, height), scale, values }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: f32,
    y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Area {
    fn within(self, width: f32, height: f32) -> Self {
        Self {
            left: self.left.clamp(0.0, width),
            top: self.top.clamp(0.0, height),
            right: self.right.clamp(0.0, width),
            bottom: self.bottom.clamp(0.0, height),
        }
    }

    fn shorter(self) -> f32 {
        (self.right - self.left).min(self.bottom - self.top)
    }

    fn size(self) -> f32 {
        (self.right - self.left).max(0.0) * (self.bottom - self.top).max(0.0)
    }

    /// The shared part of the two over all they cover.
    fn overlap(self, other: Self) -> f32 {
        let shared = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
        .size();
        let covered = self.size() + other.size() - shared;
        if covered > 0.0 { shared / covered } else { 0.0 }
    }
}

/// A face in pixels of the photo.
#[derive(Debug, Clone, PartialEq)]
struct Detection {
    area: Area,
    score: f32,
    landmarks: [Point; 5],
}

/// The answers of the detector for one stride.
struct Level {
    stride: usize,
    columns: usize,
    scale: f32,
}

impl Level {
    /// Adds the faces among `scores`, `boxes` (the distances from an anchor to the four sides) and `landmarks` (offsets
    /// from the anchor), all in strides.
    fn read(&self, scores: &[f32], boxes: &[f32], landmarks: &[f32], found: &mut Vec<Detection>) {
        let stride = cells(self.stride);
        let anchors = scores.iter().zip(boxes.as_chunks::<4>().0).zip(landmarks.as_chunks::<10>().0).enumerate();
        for (index, ((&score, sides), offsets)) in anchors {
            let sure = score >= MIN_SCORE && sides.iter().all(|side| side.is_finite());
            if !sure {
                continue;
            }
            let cell = index / ANCHORS;
            let (column, row) = (cells(cell % self.columns), cells(cell / self.columns));
            let at =
                |x: f32, y: f32| Point { x: (column + x) * stride / self.scale, y: (row + y) * stride / self.scale };
            let (start, end) = (at(-sides[0], -sides[1]), at(sides[2], sides[3]));
            let point = |index: usize| at(offsets[2 * index], offsets[2 * index + 1]);
            found.push(Detection {
                area: Area { left: start.x, top: start.y, right: end.x, bottom: end.y },
                score,
                landmarks: std::array::from_fn(point),
            });
        }
    }
}

/// The detections without those that overlap a better one.
fn distinct(mut found: Vec<Detection>) -> Vec<Detection> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Detection> = Vec::new();
    for detection in found {
        if kept.iter().all(|better| better.area.overlap(detection.area) <= MAX_OVERLAP) {
            kept.push(detection);
        }
    }
    kept
}

/// Maps the template to the photo: `x' = a x - b y + dx`, `y' = b x + a y + dy`.
#[derive(Debug, Clone, Copy)]
struct Similarity {
    a: f32,
    b: f32,
    dx: f32,
    dy: f32,
}

impl Similarity {
    /// The turn, scale and shift that bring the template closest to `landmarks`, by least squares.
    fn onto(landmarks: &[Point; 5]) -> Self {
        let centre = |points: &[Point; 5]| {
            let sum = points.iter().fold((0.0, 0.0), |sum, point| (sum.0 + point.x, sum.1 + point.y));
            Point { x: sum.0 / 5.0, y: sum.1 / 5.0 }
        };
        let (from, to) = (centre(&TEMPLATE), centre(landmarks));
        let (mut a, mut b, mut spread) = (0.0, 0.0, 0.0);
        for (template, landmark) in TEMPLATE.iter().zip(landmarks) {
            let arm = Point { x: template.x - from.x, y: template.y - from.y };
            let turned = Point { x: landmark.x - to.x, y: landmark.y - to.y };
            a += arm.x * turned.x + arm.y * turned.y;
            b += arm.x * turned.y - arm.y * turned.x;
            spread += arm.x * arm.x + arm.y * arm.y;
        }
        let (a, b) = (a / spread, b / spread);
        Self { a, b, dx: to.x - a * from.x + b * from.y, dy: to.y - b * from.x - a * from.y }
    }

    fn apply(self, x: f32, y: f32) -> Point {
        Point { x: self.a * x - self.b * y + self.dx, y: self.b * x + self.a * y + self.dy }
    }
}

/// The face as the recogniser takes it: 3 x 112 x 112 values in [-1, 1], channel by channel.
fn aligned(photo: &RgbImage, landmarks: &[Point; 5]) -> Vec<f32> {
    let similarity = Similarity::onto(landmarks);
    // A large face has several pixels of the photo in one of the template; their mean keeps it from aliasing.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let samples = similarity.a.hypot(similarity.b).ceil().clamp(1.0, 16.0) as u16;
    let step = 1.0 / f32::from(samples);
    let plane = FACE_SIZE * FACE_SIZE;
    let mut values = vec![0.0; 3 * plane];
    for row in 0..FACE_SIZE {
        for column in 0..FACE_SIZE {
            let mut sum = [0.0; 3];
            for sample in 0..samples * samples {
                let shift = |index: u16| (f32::from(index) + 0.5) * step - 0.5;
                let (x, y) = (cells(column) + shift(sample % samples), cells(row) + shift(sample / samples));
                let colour = sampled(photo, similarity.apply(x, y));
                for (sum, value) in sum.iter_mut().zip(colour) {
                    *sum += value;
                }
            }
            for (channel, sum) in sum.into_iter().enumerate() {
                values[channel * plane + row * FACE_SIZE + column] = (sum * step * step - 127.5) / 127.5;
            }
        }
    }
    values
}

/// The colour between the four pixels around `point`; black outside the photo.
fn sampled(photo: &RgbImage, point: Point) -> [f32; 3] {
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

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn detection(left: f32, top: f32, side: f32, score: f32) -> Detection {
        let area = Area { left, top, right: left + side, bottom: top + side };
        Detection { area, score, landmarks: TEMPLATE }
    }

    #[test]
    fn the_detector_sees_large_photos_smaller_and_small_ones_as_they_are() {
        let photo = RgbImage::from_pixel(2048, 1365, Rgb([255, 255, 255]));
        let input = Input::new(&photo, 640);
        assert_eq!((input.size, input.scale), ((640, 448), 0.3125));
        assert!(input.values[..640 * 426].iter().all(|&value| close(value, 127.5 / 128.0)));
        assert!(input.values[640 * 427..640 * 448].iter().all(|&value| close(value, -127.5 / 128.0)), "padding");

        let input = Input::new(&RgbImage::new(300, 33), 640);
        assert_eq!((input.size, input.scale), ((320, 64), 1.0));
        assert_eq!(Input::new(&RgbImage::new(4000, 1), 640).size, (640, 32), "a sliver keeps a row");
    }

    #[test]
    fn reads_boxes_and_landmarks_from_the_anchors_above_the_threshold() {
        let level = Level { stride: 16, columns: 4, scale: 0.5 };
        let mut scores = [0.0; 16];
        // The second anchor of the cell in column 1 and row 1.
        scores[11] = 0.9;
        scores[3] = 0.49;
        scores[4] = f32::NAN;
        let mut boxes = [0.0; 64];
        boxes[44..48].copy_from_slice(&[0.5, 1.0, 1.5, 2.0]);
        let mut landmarks = [0.0; 160];
        landmarks[110..112].copy_from_slice(&[0.25, -0.5]);

        let mut found = Vec::new();
        level.read(&scores, &boxes, &landmarks, &mut found);

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].area, Area { left: 16.0, top: 0.0, right: 80.0, bottom: 96.0 });
        assert_eq!(found[0].landmarks[..2], [Point { x: 40.0, y: 16.0 }, Point { x: 32.0, y: 32.0 }]);
    }

    #[test]
    fn only_a_small_face_asks_for_a_second_look() {
        assert!(!may_miss_some(&[]), "most photos show nobody");
        assert!(!may_miss_some(&[detection(0.0, 0.0, 80.0, 0.9)]));
        assert!(may_miss_some(&[detection(0.0, 0.0, 300.0, 0.9), detection(400.0, 0.0, 79.0, 0.6)]));
    }

    #[test]
    fn a_face_found_twice_counts_once_with_its_better_score() {
        let same = [detection(0.0, 0.0, 100.0, 0.6), detection(10.0, 0.0, 100.0, 0.9)];
        let other = detection(95.0, 0.0, 100.0, 0.7);
        let kept = distinct(same.iter().cloned().chain([other.clone()]).collect());
        assert_eq!(kept, [same[1].clone(), other]);
    }

    #[test]
    fn a_turned_and_scaled_face_comes_back_onto_the_template() {
        // A quarter turn, three times the size, somewhere in the photo.
        let landmarks = TEMPLATE.map(|point| Point { x: 500.0 - 3.0 * point.y, y: 100.0 + 3.0 * point.x });
        let similarity = Similarity::onto(&landmarks);
        for (template, landmark) in TEMPLATE.iter().zip(&landmarks) {
            let back = similarity.apply(template.x, template.y);
            assert!(close(back.x, landmark.x) && close(back.y, landmark.y), "{back:?} is not {landmark:?}");
        }
    }

    #[test]
    fn the_aligned_face_keeps_its_colours_and_is_black_beyond_the_photo() {
        let mut photo = RgbImage::from_pixel(224, 224, Rgb([255, 0, 0]));
        for (x, y) in (0..224 * 112).map(|index| (index % 224, 112 + index / 224)) {
            photo.put_pixel(x, y, Rgb([0, 0, 255]));
        }
        let twice = TEMPLATE.map(|point| Point { x: 2.0 * point.x, y: 2.0 * point.y });
        let values = aligned(&photo, &twice);
        let at = |channel: usize, row: usize| values[(channel * FACE_SIZE + row) * FACE_SIZE + 56];
        assert!(close(at(0, 20), 1.0) && close(at(2, 20), -1.0), "red above");
        assert!(close(at(0, 90), -1.0) && close(at(2, 90), 1.0), "blue below");

        let outside = aligned(&photo, &TEMPLATE.map(|point| Point { x: point.x - 1000.0, y: point.y }));
        assert!(outside.iter().all(|&value| close(value, -1.0)));
    }
}
