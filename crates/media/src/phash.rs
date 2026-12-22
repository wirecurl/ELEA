//! A 64-bit perceptual hash: the signs of the low DCT frequencies of a 32 x 32 greyscale image.

use std::f64::consts::PI;

pub(crate) const SIZE: usize = 32;
const LOW: usize = 8;

/// A perceptual hash of an image's pixels. Similar images have hashes a small Hamming distance
/// apart; a few bits of 64 is "probably the same picture".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PerceptualHash(pub u64);

impl PerceptualHash {
    /// The number of bits in which two hashes differ, 0 to 64.
    #[must_use]
    pub fn distance(self, other: Self) -> u32 {
        (self.0 ^ other.0).count_ones()
    }

    /// Hashes 32 x 32 greyscale pixels, row by row.
    ///
    /// As in pHash: the 8 x 8 lowest frequencies after the DC row and column, each compared with
    /// their median; the first coefficient is the most significant bit.
    pub(crate) fn from_grey(pixels: &[u8; SIZE * SIZE]) -> Self {
        let cosines: Vec<[f64; SIZE]> = (1..=8u32)
            .map(|frequency| {
                let mut row = [0.0; SIZE];
                for (x, value) in (0u32..).zip(&mut row) {
                    *value = (f64::from(2 * x + 1) * f64::from(frequency) * PI / 64.0).cos();
                }
                row
            })
            .collect();
        // Separable DCT: transform the rows, then the columns of the result.
        let rows: Vec<Vec<f64>> = pixels
            .as_chunks::<SIZE>()
            .0
            .iter()
            .map(|row| {
                cosines.iter().map(|cos| row.iter().zip(cos).map(|(&pixel, c)| f64::from(pixel) * c).sum()).collect()
            })
            .collect();
        let coefficients: Vec<f64> = cosines
            .iter()
            .flat_map(|cos| {
                let rows = &rows;
                (0..LOW).map(move |u| rows.iter().zip(cos).map(|(row, c)| row[u] * c).sum::<f64>())
            })
            .collect();
        let mut sorted = coefficients.clone();
        sorted.sort_by(f64::total_cmp);
        let median = f64::midpoint(sorted[31], sorted[32]);
        Self(coefficients.iter().fold(0, |hash, &coefficient| (hash << 1) | u64::from(coefficient > median)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(pixel: impl Fn(u32, u32) -> u32) -> [u8; SIZE * SIZE] {
        let mut pixels = [0; SIZE * SIZE];
        for ((x, y), value) in (0..32).flat_map(|y| (0..32).map(move |x| (x, y))).zip(&mut pixels) {
            *value = u8::try_from(pixel(x, y)).expect("the pattern stays below 256");
        }
        pixels
    }

    /// Irregular detail at every frequency, below 235 so 20 can be added.
    fn scene(x: u32, y: u32) -> u32 {
        ((x * 31 + y * 17) ^ (x * y)) % 200
    }

    #[test]
    fn distance_counts_differing_bits() {
        assert_eq!(PerceptualHash(0).distance(PerceptualHash(u64::MAX)), 64);
        assert_eq!(PerceptualHash(0b1010).distance(PerceptualHash(0b0110)), 2);
        assert_eq!(PerceptualHash(7).distance(PerceptualHash(7)), 0);
    }

    #[test]
    fn small_changes_keep_the_hash_close_and_different_images_far() {
        let base = PerceptualHash::from_grey(&image(scene));
        let brighter = PerceptualHash::from_grey(&image(|x, y| scene(x, y) + 20));
        let noisy = PerceptualHash::from_grey(&image(|x, y| scene(x, y) ^ u32::from((x * 7 + y * 13) % 11 == 0)));
        let inverted = PerceptualHash::from_grey(&image(|x, y| 255 - scene(x, y)));
        let checker = PerceptualHash::from_grey(&image(|x, y| if (x / 4 + y / 4) % 2 == 0 { 0 } else { 255 }));
        assert!(base.distance(brighter) <= 2, "{}", base.distance(brighter));
        assert!(base.distance(noisy) <= 6, "{}", base.distance(noisy));
        assert!(base.distance(inverted) >= 56, "{}", base.distance(inverted));
        assert!(base.distance(checker) >= 16, "{}", base.distance(checker));
    }
}
