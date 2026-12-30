//! How bright a RAW is shown when no picture of its camera tells.

use crate::space::decode;

/// How much of a photo may end as white, as one part of this many.
const WHITE: u64 = 100;
/// Five stops. Photos that a camera left dark on purpose needed three, and in more light the noise of a frame taken with
/// the lens covered would be brighter than ever.
const MOST: f64 = 32.0;

/// Counts the numbers of a developed RAW, in pieces of any length.
#[derive(Debug)]
pub struct WhiteSurvey {
    /// How often each channel has a number.
    counts: Vec<[u64; 3]>,
}

impl Default for WhiteSurvey {
    fn default() -> Self {
        Self { counts: vec![[0; 3]; usize::from(u16::MAX) + 1] }
    }
}

impl WhiteSurvey {
    /// The next pixels of 16 bits per channel in the byte order of this machine, red, green and blue in turn, in sRGB.
    pub fn add_16(&mut self, pixels: &[u8]) {
        for [r0, r1, g0, g1, b0, b1] in pixels.as_chunks::<6>().0 {
            for (channel, bytes) in [[*r0, *r1], [*g0, *g1], [*b0, *b1]].into_iter().enumerate() {
                self.counts[usize::from(u16::from_ne_bytes(bytes))][channel] += 1;
            }
        }
    }

    /// How many times as much light the photo is shown with, at least 1: a hundredth of it ends as white, in the channel
    /// that has the most light.
    ///
    /// Nothing in the file tells how bright the photo is meant to be, and a camera that is careful with the highlights
    /// leaves it dark.
    #[must_use]
    pub fn gain(&self) -> f64 {
        let pixels: u64 = self.counts.iter().map(|counts| counts[0]).sum();
        let mut above = [0; 3];
        let white = self.counts.iter().zip(0..=u16::MAX).rev().find(|(counts, _)| {
            above.iter_mut().zip(*counts).for_each(|(above, count)| *above += count);
            above.iter().any(|above| *above > pixels / WHITE)
        });
        let light = white.map_or(1.0, |(_, number)| decode(f64::from(number) / f64::from(u16::MAX)));
        light.max(1.0 / MOST).recip()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::encode;

    fn gain(pixels: impl IntoIterator<Item = [f64; 3]>) -> f64 {
        let mut survey = WhiteSurvey::default();
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
        let number = |light: f64| ((encode(light) * 65535.0).round() as u16).to_ne_bytes();
        let bytes: Vec<u8> = pixels.into_iter().flatten().flat_map(number).collect();
        bytes.chunks(600).for_each(|part| survey.add_16(part));
        survey.gain()
    }

    fn mostly(most: [f64; 3], few: [f64; 3], count: usize) -> Vec<[f64; 3]> {
        (0..1000).map(|at| if at < count { few } else { most }).collect()
    }

    fn assert_near(gain: f64, wanted: f64) {
        assert!((gain / wanted - 1.0).abs() < 1e-3, "{gain} for {wanted}");
    }

    #[test]
    fn a_hundredth_of_the_brightest_channel_ends_as_white() {
        assert_near(gain((1..=1000).map(|at| [0.1, 0.2, 0.05].map(|most| most * f64::from(at) / 1000.0))), 5.0 / 0.99);
        assert_near(gain(mostly([0.1; 3], [0.5; 3], 11)), 2.0);
    }

    #[test]
    fn a_photo_never_gets_darker() {
        assert_near(gain(mostly([1.0; 3], [0.0; 3], 0)), 1.0);
        assert_near(gain(mostly([0.1; 3], [1.0; 3], 11)), 1.0);
        assert_near(gain(mostly([0.1; 3], [0.0, 0.0, 1.0], 11)), 1.0);
    }

    #[test]
    fn a_few_hot_pixels_do_not_count() {
        assert_near(gain(mostly([0.1; 3], [1.0; 3], 10)), 10.0);
    }

    #[test]
    fn what_is_black_has_an_end() {
        assert_near(gain(mostly([0.0; 3], [0.0; 3], 0)), MOST);
        assert_near(gain(mostly([0.0; 3], [1.0; 3], 10)), MOST);
        assert_near(gain(mostly([1e-5; 3], [0.0; 3], 0)), MOST);
    }

    #[test]
    fn a_tiny_picture_has_a_gain_too() {
        assert_near(gain([[0.25, 0.1, 0.5]]), 2.0);
        assert_near(gain([[0.0; 3], [0.1; 3]]), 10.0);
        assert_near(gain([]), 1.0);
    }
}
