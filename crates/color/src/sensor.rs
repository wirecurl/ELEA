//! What the sensor of a camera saw, in the colours of a screen.

use crate::grid::dot;
use crate::roots::Roots;

/// From linear light in the colours of a camera, balanced for the white of the shot, to sRGB.
#[derive(Debug, Clone)]
pub struct SensorColors {
    full: f32,
    matrix: [[f32; 3]; 3],
    encoded: Roots,
}

impl SensorColors {
    /// `full` is where each channel is full, of 1, and `matrix` takes a colour to linear sRGB.
    #[must_use]
    pub fn new(full: [f32; 3], matrix: [[f32; 3]; 3]) -> Self {
        // Where one channel is full the others may go on, and a bright sky would turn to their colour.
        let full = full.into_iter().fold(1.0, f32::min);
        Self { full, matrix, encoded: Roots::encoding() }
    }

    /// Changes pixels of 16 bits per channel in the byte order of this machine, red, green and blue in turn. White is where
    /// the first channel is full.
    pub fn apply_16(&self, pixels: &mut [u8]) {
        for pixel in pixels.as_chunks_mut::<6>().0 {
            let [r0, r1, g0, g1, b0, b1] = *pixel;
            let light = [[r0, r1], [g0, g1], [b0, b1]]
                .map(|bytes| (f32::from(u16::from_ne_bytes(bytes)) / f32::from(u16::MAX) / self.full).min(1.0));
            let [red, green, blue] = self.matrix.map(|row| {
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 0 to 65535")]
                let number = (self.encoded.at(dot(row, light)) + 0.5) as u16;
                number.to_ne_bytes()
            });
            *pixel = [red[0], red[1], green[0], green[1], blue[0], blue[1]];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::encode;

    /// The colours of a real camera, each of whose rows adds up to 1.
    const MATRIX: [[f32; 3]; 3] = [[1.7, -0.6, -0.1], [-0.2, 1.6, -0.4], [0.0, -0.5, 1.5]];

    fn applied(full: [f32; 3], light: [f32; 3]) -> [u16; 3] {
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light is from 0 to 1")]
        let mut pixel: Vec<u8> = light.iter().flat_map(|light| ((light * 65535.0) as u16).to_ne_bytes()).collect();
        SensorColors::new(full, MATRIX).apply_16(&mut pixel);
        [0, 1, 2].map(|channel| u16::from_ne_bytes([pixel[2 * channel], pixel[2 * channel + 1]]))
    }

    fn number(light: f64) -> f64 {
        encode(light) * 65535.0
    }

    #[test]
    fn colours_are_taken_to_those_of_a_screen() {
        for light in [0.0, 0.0004, 0.01, 0.18, 0.9] {
            for value in applied([1.0; 3], [light; 3]) {
                // As exact as the numbers of the sensor are.
                let off = (f64::from(value) - number(light.into())).abs();
                assert!(off <= number(f64::from(light) + 1.0 / 65535.0) - number(light.into()) + 1.0, "{light}: {off}");
            }
        }
        let [red, green, blue] = applied([1.0; 3], [0.4, 0.2, 0.1]).map(f64::from);
        assert!((red - number(0.55)).abs() < 3.0 && (green - number(0.2)).abs() < 3.0, "{red} {green}");
        assert!((blue - number(0.05)).abs() < 6.0, "{blue}");
        assert_eq!(applied([1.0; 3], [0.0, 1.0, 0.0]), [0, 65535, 0], "colours beyond the screen are cut off");
    }

    #[test]
    fn what_the_sensor_could_not_hold_is_white() {
        let full = [1.0, 0.5, 0.75];
        for sky in [full, [0.6, 0.5, 0.75], [0.5, 0.5, 0.5], [0.9, 0.5, 0.52]] {
            assert!(applied(full, sky).iter().all(|channel| *channel >= 65533), "{sky:?}");
        }
        // Below that nothing changes but the brightness.
        let [red, green, blue] = applied(full, [0.2; 3]);
        assert!(red.abs_diff(green) <= 1 && green.abs_diff(blue) <= 1 && (f64::from(red) - number(0.4)).abs() < 3.0);
    }
}
