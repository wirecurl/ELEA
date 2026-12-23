//! A prototype of light that depends on the place in the photo, to see on the sheets what it would gain. Nothing but
//! this development command draws it.
//!
//! A small map tells for every place how the light of the area around it follows from the light of a pixel there: the
//! two coefficients of a guided filter over stops (He and Sun, "Fast Guided Filter"), weighted at edges against halos.
//! Applied to the full photo, edges are those of the photo itself, and every size of it gets the same light.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use std::thread;

/// The longer side of the map.
const SIDE: usize = 256;
/// The areas are about this part of the longer side.
const AREA: usize = 14;
/// Differences below this many stops, squared, are detail and no areas of their own.
const DETAIL: f32 = 0.35;
/// 18 % grey in stops.
const MIDDLE: f32 = -2.47;
const FINE: usize = 4096;

/// In stops but for the last, which is a part.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Amount {
    /// How much dark areas are brightened.
    lift: f32,
    /// How much bright areas are darkened.
    hold: f32,
    /// How much stronger differences within an area get, since those between areas get weaker.
    detail: f32,
}

#[derive(Debug)]
pub struct Map {
    width: usize,
    height: usize,
    /// The light of the area is the light of the pixel times the first plus the second.
    follows: Vec<[f32; 2]>,
    /// In stops from middle grey.
    areas: Vec<f32>,
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn decoded() -> Vec<f32> {
    let decode = |value: f32| if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    (0..=u8::MAX).map(|level| decode(f32::from(level) / 255.0)).collect()
}

/// Channels of 8 bits by the root of their light.
fn encoded() -> Vec<u8> {
    let encode = |light: f32| if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 };
    (0..FINE).map(|step| (encode((step as f32 / (FINE - 1) as f32).powi(2)) * 255.0).round() as u8).collect()
}

fn stops([red, green, blue]: [f32; 3]) -> f32 {
    // What is added keeps noise in black from counting.
    (0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.002).log2()
}

/// The mean of the square around each value, less of it at the borders.
fn blurred(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let across = |values: &[f32], width: usize| -> Vec<f32> {
        let height = values.len() / width;
        // Turned by a quarter, so doing it twice blurs both ways.
        let mut result = vec![0.0; values.len()];
        for (row, line) in values.chunks(width).enumerate() {
            let mut sums = vec![0.0_f64];
            sums.extend(line.iter().scan(0.0, |sum, value| {
                *sum += f64::from(*value);
                Some(*sum)
            }));
            for column in 0..width {
                let (from, to) = (column.saturating_sub(radius), (column + radius + 1).min(width));
                result[column * height + row] = ((sums[to] - sums[from]) / (to - from) as f64) as f32;
            }
        }
        result
    };
    let height = values.len() / width;
    across(&across(values, width), height)
}

impl Map {
    pub fn new(pixels: &[u8], full_width: usize) -> Self {
        let full_height = pixels.len() / 3 / full_width;
        let long = full_width.max(full_height);
        let side = SIDE.min(long);
        let (width, height) = ((full_width * side / long).max(1), (full_height * side / long).max(1));
        let light = decoded();
        let within = |at: usize, of: usize, full: usize| at * full / of..((at + 1) * full / of).max(at * full / of + 1);
        let mean = |at: usize| {
            let (mut sum, mut count) = ([0.0; 3], 0.0);
            for row in within(at / width, height, full_height) {
                for column in within(at % width, width, full_width) {
                    let pixel = &pixels[(row * full_width + column) * 3..][..3];
                    for (sum, channel) in sum.iter_mut().zip(pixel) {
                        *sum += light[usize::from(*channel)];
                    }
                    count += 1.0;
                }
            }
            stops(sum.map(|channel| channel / count)) - MIDDLE
        };
        let lights: Vec<f32> = (0..width * height).map(mean).collect();
        let squares: Vec<f32> = lights.iter().map(|light| light * light).collect();
        let varied = |radius: usize| -> (Vec<f32>, Vec<f32>) {
            let means = blurred(&lights, width, radius);
            let varied = blurred(&squares, width, radius)
                .iter()
                .zip(&means)
                .map(|(square, mean)| (square - mean * mean).max(0.0))
                .collect();
            (means, varied)
        };
        let radius = (side / AREA).max(2);
        let (means, varied_far) = varied(radius);
        let (_, varied_near) = varied(2);
        let usual = varied_near.iter().sum::<f32>() / varied_near.len() as f32 + 0.02;
        let (slopes, offsets): (Vec<f32>, Vec<f32>) = means
            .iter()
            .zip(varied_far.iter().zip(&varied_near))
            .map(|(mean, (far, near))| {
                let edge = ((near + 0.02) / usual).clamp(0.3, 8.0);
                let slope = far / (far + DETAIL / edge);
                (slope, mean * (1.0 - slope))
            })
            .unzip();
        let soft = |values: &[f32]| blurred(&blurred(values, width, radius / 2), width, radius / 2);
        let follows: Vec<[f32; 2]> = soft(&slopes).into_iter().zip(soft(&offsets)).map(|(a, b)| [a, b]).collect();
        let areas = lights.iter().zip(&follows).map(|(light, [slope, offset])| slope * light + offset).collect();
        Self { width, height, follows, areas }
    }

    /// Something only where dark areas and bright ones each cover much of the photo.
    pub fn wanted(&self) -> Amount {
        let part = |is: &dyn Fn(f32) -> f32| {
            self.areas.iter().map(|area| is(*area)).sum::<f32>() / self.areas.len().max(1) as f32
        };
        let dark = part(&|area| smooth((-area - 1.0) / 1.2));
        let bright = part(&|area| smooth(area + 0.2));
        let split = smooth((dark - 0.08) / 0.3) * smooth((bright - 0.1) / 0.25);
        Amount { lift: 1.5 * split, hold: 0.7 * split, detail: 0.15 * split }
    }

    fn at(&self, across: f32, down: f32) -> [f32; 2] {
        let place = |part: f32, of: usize| {
            let place = (part * of as f32 - 0.5).clamp(0.0, (of - 1) as f32);
            (place as usize, (place as usize + 1).min(of - 1), place.fract())
        };
        let ((left, right, x), (top, bottom, y)) = (place(across, self.width), place(down, self.height));
        let row = |row: usize| {
            let (left, right) = (self.follows[row * self.width + left], self.follows[row * self.width + right]);
            [left[0] + (right[0] - left[0]) * x, left[1] + (right[1] - left[1]) * x]
        };
        let (above, below) = (row(top), row(bottom));
        [above[0] + (below[0] - above[0]) * y, above[1] + (below[1] - above[1]) * y]
    }

    pub fn apply(&self, pixels: &mut [u8], full_width: usize, amount: Amount) {
        if amount == Amount::default() {
            return;
        }
        let (light, encoded) = (decoded(), encoded());
        let full_height = pixels.len() / 3 / full_width;
        let rows = full_height.div_ceil(thread::available_parallelism().map_or(1, Into::into));
        thread::scope(|scope| {
            for (part, pixels) in pixels.chunks_mut(rows * full_width * 3).enumerate() {
                let (light, encoded) = (&light, &encoded);
                scope.spawn(move || {
                    for (at, pixel) in pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let (row, column) = (part * rows + at / full_width, at % full_width);
                        let across = (column as f32 + 0.5) / full_width as f32;
                        let [slope, offset] = self.at(across, (row as f32 + 0.5) / full_height as f32);
                        let color = pixel.map(|channel| light[usize::from(channel)]);
                        let own = stops(color) - MIDDLE;
                        let gain = amount.gain(slope * own + offset, own).exp2();
                        // White stays white, whatever the gain.
                        let most = color[0].max(color[1]).max(color[2]);
                        let factor = gain / (1.0 + most * (gain - 1.0));
                        *pixel = color.map(|channel| encoded[((channel * factor).sqrt() * (FINE - 1) as f32) as usize]);
                    }
                });
            }
        });
    }
}

impl Amount {
    fn gain(self, area: f32, own: f32) -> f32 {
        // What is next to black, such as an outline against the sky, is to stay so.
        let lift = self.lift * smooth(-area / 2.6) * (1.0 - smooth((-area - 2.9) / 2.2));
        lift - self.hold * smooth(area / 2.2) + self.detail * (own - area).clamp(-1.5, 1.5)
    }
}
