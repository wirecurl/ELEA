//! The settings as a table to look pixels up in.

use crate::cube::{cell, tetrahedral};
use crate::develop::Develop;
use crate::share::shared;
use crate::space::{Rgb, Space};

/// The steps the table's sides are measured in.
const SHAPER: usize = 256;

/// What [`Develop`] makes of the encoded colours of a space, sampled in a cube.
///
/// Its steps are not equal: along each side they lie closer where the settings change grey the most, for example in the
/// dark when the exposure rises by far. [`shape`](Self::shape) leads from a channel to its place along a side.
#[derive(Debug, Clone)]
pub struct Lut {
    size: usize,
    shaper: Vec<f64>,
    values: Vec<[f32; 3]>,
}

impl Lut {
    /// The size every client draws a photo with. Smaller ones serve while a slider moves.
    pub const SIZE: usize = 65;

    /// Samples the settings `size` times along each side, on a few cores, for mostly somebody waits for it.
    #[must_use]
    pub fn new(develop: &Develop, space: Space, size: usize) -> Self {
        Self::of(develop.in_space(space), size)
    }

    /// Samples any function from colours to colours, all of them from 0 to 1.
    #[must_use]
    pub fn of(function: impl Fn(Rgb) -> Rgb + Sync, size: usize) -> Self {
        let shaper = shaper(&function);
        let steps: Vec<f64> = (0..size).map(|step| place_of(&shaper, part(step, size - 1))).collect();
        let mut values = vec![[0.0; 3]; size * size * size];
        shared(values.chunks_mut(size * size).zip(&steps), |(layer, blue)| {
            for (row, green) in layer.chunks_mut(size).zip(&steps) {
                for (value, red) in row.iter_mut().zip(&steps) {
                    *value = function([*red, *green, *blue]).map(narrow);
                }
            }
        });
        Self { size, shaper, values }
    }

    /// How many samples there are along each side.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// The places along a side of channels at equal distances from 0 to 1, for drawing on a graphics card; between them
    /// they are mixed.
    #[must_use]
    pub fn shaper(&self) -> &[f64] {
        &self.shaper
    }

    /// The samples, red changing first and blue last.
    #[must_use]
    pub fn values(&self) -> &[[f32; 3]] {
        &self.values
    }

    /// Where a channel, 0 to 1, lies along a side, 0 to 1.
    #[must_use]
    pub fn shape(&self, channel: f64) -> f64 {
        let (index, part) = cell(channel.clamp(0.0, 1.0) * part(SHAPER, 1), self.shaper.len());
        self.shaper[index] + (self.shaper[index + 1] - self.shaper[index]) * part
    }

    /// The colour at a place that [`shape`](Self::shape) gave.
    #[must_use]
    pub fn at(&self, place: Rgb) -> Rgb {
        let last = part(self.size - 1, 1);
        tetrahedral(place.map(|channel| channel * last), self.size, |index| self.values[index].map(f64::from))
    }

    /// Changes pixels of 8 bits per channel, red, green and blue in turn.
    pub fn apply_8(&self, pixels: &mut [u8]) {
        let shapes = self.shapes(u8::MAX.into());
        for pixel in pixels.as_chunks_mut::<3>().0 {
            *pixel = self.fast(pixel.map(|channel| shapes[usize::from(channel)]));
        }
    }

    /// Changes pixels of 16 bits per channel in the byte order of this machine. The results are whole steps of 8 bits:
    /// all that is made of them is a JPEG, and cutting off the lower byte of others would darken it.
    pub fn apply_16(&self, pixels: &mut [u8]) {
        let shapes = self.shapes(u16::MAX.into());
        for pixel in pixels.as_chunks_mut::<6>().0 {
            let [r0, r1, g0, g1, b0, b1] = *pixel;
            let place = [[r0, r1], [g0, g1], [b0, b1]].map(|bytes| shapes[usize::from(u16::from_ne_bytes(bytes))]);
            let [red, green, blue] = self.fast(place);
            *pixel = [red, red, green, green, blue, blue];
        }
    }

    /// The places of all channels from 0 to `last`, in steps of the table.
    pub(crate) fn shapes(&self, last: usize) -> Vec<f32> {
        (0..=last).map(|level| self.place(part(level, last))).collect()
    }

    /// Where a channel lies, in steps of the table.
    pub(crate) fn place(&self, channel: f64) -> f32 {
        narrow(self.shape(channel) * part(self.size - 1, 1))
    }

    /// [`at`](Self::at) for millions of pixels, in steps of 8 bits.
    pub(crate) fn fast(&self, place: [f32; 3]) -> [u8; 3] {
        self.color(place).map(byte)
    }

    /// [`at`](Self::at) for millions of pixels.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "places and colours are in range"
    )]
    pub(crate) fn color(&self, place: [f32; 3]) -> [f32; 3] {
        let last = self.size - 2;
        let cells = place.map(|place| (place as usize).min(last));
        let [red, green, blue] = [0, 1, 2].map(|axis| place[axis] - cells[axis] as f32);
        let (on_green, on_blue) = (self.size, self.size * self.size);
        let start = cells[0] + on_green * cells[1] + on_blue * cells[2];
        // The two corners between the first and the last one, and the parts in falling order.
        let (one, two, parts) = if red >= green {
            if green >= blue {
                (1, 1 + on_green, [red, green, blue])
            } else if red >= blue {
                (1, 1 + on_blue, [red, blue, green])
            } else {
                (on_blue, 1 + on_blue, [blue, red, green])
            }
        } else if red >= blue {
            (on_green, 1 + on_green, [green, red, blue])
        } else if green >= blue {
            (on_green, on_green + on_blue, [green, blue, red])
        } else {
            (on_blue, on_green + on_blue, [blue, green, red])
        };
        let corners = [start, start + one, start + two, start + 1 + on_green + on_blue].map(|index| self.values[index]);
        let weights = [1.0 - parts[0], parts[0] - parts[1], parts[1] - parts[2], parts[2]];
        [0, 1, 2].map(|channel| corners.iter().zip(weights).map(|(corner, weight)| corner[channel] * weight).sum())
    }
}

/// A channel, 0 to 1, in steps of 8 bits.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "cut off at both ends")]
pub fn byte(value: f32) -> u8 {
    value.mul_add(255.0, 0.5) as u8
}

/// Half of a side goes by the channel itself, the other half by how much grey changes along it.
fn shaper(function: &impl Fn(Rgb) -> Rgb) -> Vec<f64> {
    let greys: Vec<Rgb> = (0..=SHAPER).map(|step| function([part(step, SHAPER); 3])).collect();
    let mut change = 0.0;
    let mut changes = vec![0.0];
    for pair in greys.windows(2) {
        change += pair[0].into_iter().zip(pair[1]).map(|(before, after)| (after - before).abs()).sum::<f64>();
        changes.push(change);
    }
    let place = |(step, so_far): (usize, f64)| {
        let even = part(step, SHAPER);
        if change > 0.0 { f64::midpoint(even, so_far / change) } else { even }
    };
    changes.into_iter().enumerate().map(place).collect()
}

/// The channel that the shaper leads to `place`.
fn place_of(shaper: &[f64], place: f64) -> f64 {
    let index = shaper.partition_point(|value| *value <= place).clamp(1, SHAPER) - 1;
    let (low, high) = (shaper[index], shaper[index + 1]);
    ((part(index, 1) + (place - low) / (high - low)) / part(SHAPER, 1)).clamp(0.0, 1.0)
}

#[expect(clippy::cast_precision_loss, reason = "all of them are small")]
fn part(step: usize, of: usize) -> f64 {
    step as f64 / of as f64
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "f32 is precise enough for a place and holds far more than the 8 bits of a colour"
)]
fn narrow(value: f64) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::color::oklab;
    use crate::space::{apply, decode};

    fn develop(value: serde_json::Value) -> Develop {
        let adjustments = serde_json::from_value(value).expect("adjustments");
        Develop::new(&adjustments, None).expect("a known look")
    }

    /// Settings that bend the cube in different ways.
    fn settings() -> Vec<(&'static str, serde_json::Value)> {
        vec![
            ("neutral", json!({})),
            ("light", json!({"contrast": 40, "highlights": -60, "shadows": 60, "blacks": -20, "whites": 15})),
            ("dark photo", json!({"exposure": 3, "contrast": 20})),
            ("very dark photo", json!({"exposure": 5})),
            ("warm", json!({"temperature": 40, "tint": 10, "vibrance": 30, "exposure": -0.7})),
            (
                "colour",
                json!({
                    "saturation": 25, "vibrance": 40,
                    "ranges": {
                        "orange": {"luminance": 20, "saturation": -15},
                        "green": {"hue": 60, "saturation": -40},
                        "blue": {"hue": -30, "luminance": -30},
                    },
                    "grading": {"shadows": {"hue": 220, "saturation": 30}, "highlights": {"hue": 45, "saturation": 25}},
                }),
            ),
            (
                "curve",
                json!({"curves": {
                    "master": [{"x": 0, "y": 25}, {"x": 60, "y": 50}, {"x": 190, "y": 210}, {"x": 255, "y": 245}],
                    "blue": [{"x": 0, "y": 20}, {"x": 255, "y": 235}],
                }}),
            ),
        ]
    }

    /// Evenly spread colours, off the steps of the table.
    fn colors() -> Vec<Rgb> {
        (1..20_000)
            .map(|index| [0.754_877_7, 0.569_840_3, 0.430_159_7].map(|step| (step * part(index, 1)).fract()))
            .collect()
    }

    /// How far the table is from the function: half of the colours at most by the first number, 99 of 100 by the second,
    /// in hundredths of Oklab's lightness, of which an eye sees one or two side by side.
    fn distance(lut: &Lut, function: &impl Fn(Rgb) -> Rgb, colors: &[Rgb]) -> (f64, f64) {
        let mut distances: Vec<f64> =
            colors.iter().map(|color| seen(looked_up(lut, *color), function(*color))).collect();
        distances.sort_by(f64::total_cmp);
        (distances[distances.len() / 2], distances[distances.len() / 100 * 99])
    }

    fn seen(a: Rgb, b: Rgb) -> f64 {
        let [a, b] = [a, b].map(|color| oklab(apply(&Space::Srgb.to_working(), color.map(decode))));
        a.iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt() * 100.0
    }

    fn looked_up(lut: &Lut, color: Rgb) -> Rgb {
        lut.at(color.map(|channel| lut.shape(channel)))
    }

    /// The largest difference of a channel, in steps of 8 bits.
    fn steps_apart(a: Rgb, b: Rgb) -> f64 {
        a.iter().zip(b).map(|(a, b)| (a - b).abs() * 255.0).fold(0.0, f64::max)
    }

    #[test]
    fn the_table_is_as_good_as_the_function() {
        for (name, value) in settings() {
            let develop = develop(value);
            let function = develop.in_space(Space::Srgb);
            for (size, most, most_grey) in [(33, 2.5, 2.5), (Lut::SIZE, 1.2, 1.1)] {
                let lut = Lut::new(&develop, Space::Srgb, size);
                let (half, nearly_all) = distance(&lut, &function, &colors());
                let greys = (0..=2000).map(|step| [part(step, 2000); 3]);
                let grey = greys.map(|grey| steps_apart(looked_up(&lut, grey), function(grey))).fold(0.0, f64::max);
                println!("{name}, {size} steps: half {half:.3}, 99 % {nearly_all:.3}, grey {grey:.3}");
                assert!(nearly_all < most && grey < most_grey, "{name} {size}");
            }
        }
    }

    #[test]
    fn whole_pictures_get_the_same_colours() {
        let lut = Lut::new(&develop(json!({"contrast": 30, "temperature": 20, "vibrance": 20})), Space::Srgb, 33);
        let pixels: Vec<u8> = colors().iter().flatten().map(|channel| quantized(*channel)).collect();
        let mut small = pixels.clone();
        lut.apply_8(&mut small);
        let mut large: Vec<u8> = pixels.iter().flat_map(|level| (u16::from(*level) * 257).to_ne_bytes()).collect();
        lut.apply_16(&mut large);
        assert_eq!(large.iter().step_by(2).copied().collect::<Vec<_>>(), small);
        assert_eq!(large.iter().skip(1).step_by(2).copied().collect::<Vec<_>>(), small);
        for (pixel, result) in pixels.as_chunks::<3>().0.iter().zip(small.as_chunks::<3>().0) {
            let exact = lut.at(pixel.map(|channel| lut.shape(f64::from(channel) / 255.0)));
            assert!(exact.iter().zip(result).all(|(a, b)| (a * 255.0 - f64::from(*b)).abs() < 0.501), "{pixel:?}");
        }
    }

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 1")]
    fn quantized(channel: f64) -> u8 {
        (channel * 255.0).round() as u8
    }

    /// A sky in 4096 steps: the table follows it far closer than an eye can tell and has no edges in it.
    #[test]
    fn gradients_stay_smooth() {
        for (name, value) in settings() {
            let develop = develop(value);
            let function = develop.in_space(Space::Srgb);
            let lut = Lut::new(&develop, Space::Srgb, Lut::SIZE);
            let sky = |step: usize| {
                let level = part(step, 4095);
                [0.25 + 0.4 * level, 0.45 + 0.35 * level, 0.75 + 0.2 * level]
            };
            let mut last = looked_up(&lut, sky(0));
            for step in 1..=4095 {
                let (color, exact) = (looked_up(&lut, sky(step)), function(sky(step)));
                assert!(seen(color, exact) < 0.3, "{name} at {step}: {color:?} instead of {exact:?}");
                assert!(steps_apart(color, last) < 0.25, "{name} at {step}: {last:?} jumps to {color:?}");
                last = color;
            }
        }
    }
}
