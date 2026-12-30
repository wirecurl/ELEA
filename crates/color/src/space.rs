//! Colour spaces: matrices between linear light, and the curve of sRGB.

use std::sync::LazyLock;

pub type Rgb = [f64; 3];
pub type Matrix = [Rgb; 3];

/// The space the numbers of a picture are in. Both have the white of D65 and the curve of sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Space {
    Srgb,
    DisplayP3,
}

// Each row adds up to 1, so that grey stays grey. All are made from the published chromaticities, with the Bradford
// transform from the white of ProPhoto RGB, D50, to D65.
const SRGB_TO_WORKING: Matrix = [
    [0.529_276_977_622_611_6, 0.330_154_501_978_492_83, 0.140_568_520_398_895_59],
    [0.098_365_859_540_449_17, 0.873_470_712_906_961_9, 0.028_163_427_552_589_004],
    [0.016_875_340_921_386_844, 0.117_659_414_256_120_84, 0.865_465_244_822_492_3],
];
const P3_TO_WORKING: Matrix = [
    [0.631_686_919_340_358_9, 0.213_930_385_694_657_22, 0.154_382_694_964_983_9],
    [0.083_203_714_266_484_58, 0.885_865_136_763_024_3, 0.030_931_148_970_491_21],
    [-0.001_272_734_564_738_812_5, 0.050_755_104_336_657_36, 0.950_517_630_228_081_4],
];
/// To the cones of the Bradford transform, each 1 for white.
pub const WORKING_TO_CONES: Matrix = [
    [0.793_705_863_652_301_8, 0.311_765_651_563_992_1, -0.105_471_515_216_293_87],
    [-0.102_775_125_368_787_52, 1.095_994_841_808_699_3, 0.006_780_283_560_088_161],
    [0.013_805_083_772_210_208, -0.053_146_119_703_841_05, 1.039_341_035_931_630_9],
];
/// The light each channel adds.
const WORKING_LUMINANCE: Rgb = [0.268_321_843_578_572, 0.715_115_256_661_791_2, 0.016_562_899_759_636_852];
const SRGB_LUMINANCE: Rgb = [0.212_639_005_871_510_36, 0.715_168_678_767_755_9, 0.072_192_315_360_733_71];
const P3_LUMINANCE: Rgb = [0.228_974_564_069_748_84, 0.691_738_521_836_506_2, 0.079_286_914_093_745];

impl Space {
    #[must_use]
    pub fn to_working(self) -> Matrix {
        match self {
            Self::Srgb => SRGB_TO_WORKING,
            Self::DisplayP3 => P3_TO_WORKING,
        }
    }

    /// The light each channel adds.
    #[must_use]
    pub fn luminance(self) -> Rgb {
        match self {
            Self::Srgb => SRGB_LUMINANCE,
            Self::DisplayP3 => P3_LUMINANCE,
        }
    }

    /// What an encoded colour of this space is in sRGB: the server's previews are, and so is the picture an editor shows. A
    /// channel sRGB has not is cut off, as libvips does.
    #[must_use]
    pub fn shown_in_srgb(self, color: Rgb) -> Rgb {
        match self {
            Self::Srgb => color,
            Self::DisplayP3 => {
                let light = apply(&p3_to_srgb(), color.map(decode));
                light.map(|channel| encode(channel.clamp(0.0, 1.0)))
            }
        }
    }

    /// As [`shown_in_srgb`](Self::shown_in_srgb), for pixels of `channels` numbers of 8 bits that begin with red, green
    /// and blue.
    pub fn show_8(self, pixels: &mut [u8], channels: usize) {
        if self == Self::Srgb {
            return;
        }
        let Shown { decoded, matrix, encoded } = &*SHOWN;
        for pixel in pixels.chunks_exact_mut(channels) {
            let light = [0, 1, 2].map(|channel| decoded[usize::from(pixel[channel])]);
            for (channel, row) in pixel.iter_mut().zip(matrix) {
                let place = (row[0] * light[0] + row[1] * light[1] + row[2] * light[2]).clamp(0.0, 1.0) * STEPS;
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to the last step")]
                let place = (place + 0.5) as usize;
                *channel = encoded[place];
            }
        }
    }

    /// The part of the way from the grey of the same brightness to a colour, in linear light, at which this space can
    /// still show it, with that grey: 1 when it shows the colour itself.
    pub fn reach(self, color: Rgb) -> (f64, f64) {
        let grey = dot(self.luminance(), color).clamp(0.0, 1.0);
        let part = color
            .into_iter()
            .map(|channel| {
                if channel > 1.0 {
                    (1.0 - grey) / (channel - grey)
                } else if channel < 0.0 {
                    grey / (grey - channel)
                } else {
                    1.0
                }
            })
            .fold(1.0, f64::min);
        (part, grey)
    }
}

/// Steps of light that are told apart in the darkest tones of 8 bits too.
const STEPS: f32 = 16_383.0;

/// What takes a colour of Display P3 to sRGB.
struct Shown {
    decoded: [f32; 256],
    matrix: [[f32; 3]; 3],
    encoded: Vec<u8>,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "numbers of 0 to 1, and of 0 to 255"
)]
static SHOWN: LazyLock<Shown> = LazyLock::new(|| Shown {
    decoded: std::array::from_fn(|value| decode(value as f64 / 255.0) as f32),
    matrix: p3_to_srgb().map(|row| row.map(|part| part as f32)),
    encoded: (0..=STEPS as u32)
        .map(|step| (encode(f64::from(step) / f64::from(STEPS)) * 255.0).round() as u8)
        .collect(),
});

fn p3_to_srgb() -> Matrix {
    product(&inverse(&SRGB_TO_WORKING), &P3_TO_WORKING)
}

pub fn luminance(working: Rgb) -> f64 {
    dot(WORKING_LUMINANCE, working)
}

pub fn dot(a: Rgb, b: Rgb) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn apply(matrix: &Matrix, color: Rgb) -> Rgb {
    matrix.map(|row| dot(row, color))
}

/// `after` applied to what `before` makes.
pub fn product(after: &Matrix, before: &Matrix) -> Matrix {
    after.map(|row| [0, 1, 2].map(|column| dot(row, before.map(|line| line[column]))))
}

/// Of a matrix that has an inverse, as all of this module do.
pub fn inverse(m: &Matrix) -> Matrix {
    let minor = |r0: usize, c0: usize, r1: usize, c1: usize| m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0];
    let determinant = m[0][0] * minor(1, 1, 2, 2) - m[0][1] * minor(1, 0, 2, 2) + m[0][2] * minor(1, 0, 2, 1);
    [
        [minor(1, 1, 2, 2), -minor(0, 1, 2, 2), minor(0, 1, 1, 2)],
        [-minor(1, 0, 2, 2), minor(0, 0, 2, 2), -minor(0, 0, 1, 2)],
        [minor(1, 0, 2, 1), -minor(0, 0, 2, 1), minor(0, 0, 1, 1)],
    ]
    .map(|row| row.map(|value| value / determinant))
}

/// From linear light of 0 or more.
pub fn encode(light: f64) -> f64 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

pub fn decode(encoded: f64) -> f64 {
    if encoded <= 0.040_45 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) }
}

pub fn not_negative(color: Rgb) -> Rgb {
    color.map(|channel| channel.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_is_the_same_in_every_space() {
        for matrix in [SRGB_TO_WORKING, P3_TO_WORKING, WORKING_TO_CONES] {
            for line in [matrix, inverse(&matrix)].concat() {
                assert!((line.iter().sum::<f64>() - 1.0).abs() < 1e-12, "{line:?}");
            }
        }
        for weights in [WORKING_LUMINANCE, SRGB_LUMINANCE, P3_LUMINANCE] {
            assert!((weights.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn a_colour_is_as_bright_in_every_space() {
        let color = [0.2, 0.5, 0.7];
        let working = apply(&SRGB_TO_WORKING, color);
        assert!((luminance(working) - dot(SRGB_LUMINANCE, color)).abs() < 1e-9);
        let back = apply(&inverse(&SRGB_TO_WORKING), working);
        assert!(back.iter().zip(color).all(|(a, b)| (a - b).abs() < 1e-12));
    }

    #[test]
    fn the_curve_and_its_inverse_meet() {
        for step in 0..=1000 {
            let value = f64::from(step) / 1000.0;
            assert!((encode(decode(value)) - value).abs() < 1e-6, "{value}");
        }
    }

    #[test]
    fn a_colour_out_of_reach_moves_towards_its_grey() {
        assert!((Space::Srgb.reach([1.0, 0.0, 0.5]).0 - 1.0).abs() < f64::EPSILON);
        let color = [1.2, 0.4, -0.1];
        let (part, grey) = Space::Srgb.reach(color);
        let shown = color.map(|channel| grey + part * (channel - grey));
        assert!(part < 1.0 && shown.iter().all(|channel| (-1e-12..=1.0 + 1e-12).contains(channel)), "{shown:?}");
        assert!((dot(SRGB_LUMINANCE, shown) - dot(SRGB_LUMINANCE, color)).abs() < 1e-12);
    }
}
