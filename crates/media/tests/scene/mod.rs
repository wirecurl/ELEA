//! A camera file with the picture of it, made from scratch, also for the tests of the server. The sensor lies on its side,
//! and the camera straightened and cut its picture.

use super::dng::{Sensor, dng_of};

type Rgb = [f64; 3];

const SENSOR: (u16, u16) = (1600, 1200);
pub const PICTURE: (u32, u32) = (1160, 1560);
/// From the light of a camera that sees XYZ to linear sRGB, white to white.
const CAMERA: [Rgb; 3] = [[2.69, -1.28, -0.41], [-1.02, 1.98, 0.04], [0.06, -0.22, 1.16]];
/// The middle of the sun in the picture and the light it has. It burns out far around it.
pub const SUN: [f64; 2] = [800.0, 400.0];
const SUNLIGHT: Rgb = [2.17, 2.0, 1.12];
/// The middle of a small lamp of the same light, for a spot to take away.
pub const LAMP: [f64; 2] = [300.0, 1200.0];

/// Numbers from 0 to 1 that change from place to place, over about `size` pixels.
fn blob([x, y]: [f64; 2], size: f64) -> f64 {
    let (column, row) = ((x / size).floor(), (y / size).floor());
    let corner = |right: f64, low: f64| {
        let number = (column + right) * 127.1 + (row + low) * 311.7 + size;
        (number.sin() * 43_758.545_3).rem_euclid(1.0)
    };
    let [along, down] = [x / size - column, y / size - row].map(|part| part * part * (3.0 - 2.0 * part));
    let row = |low: f64| corner(0.0, low) * (1.0 - along) + corner(1.0, low) * along;
    row(0.0) * (1.0 - down) + row(1.0) * down
}

/// The light at a place of the picture, in its pixels, whether or not the sensor holds it.
pub fn light([x, y]: [f64; 2]) -> Rgb {
    let level = [7.0, 23.0, 61.0].map(|size| blob([x + 5000.0, y + 5000.0], size)).iter().sum::<f64>() / 3.0;
    let level = 2_f64.powf(7.0 * level - 6.5);
    let glow = |[column, row]: [f64; 2], size: f64| (-((x - column).powi(2) + (y - row).powi(2)) / (size * size)).exp();
    let bright = 1.5 * glow(SUN, 160.0) + 0.8 * glow(LAMP, 9.0).min(0.5);
    let channel =
        |index: usize, apart: f64| level * (0.88 + 0.24 * blob([x + apart, y], 90.0)) + bright * SUNLIGHT[index];
    [channel(0, 900.0), channel(1, 1800.0), channel(2, 2700.0)]
}

/// Where the sensor has what a place of the picture shows.
fn straightened([x, y]: [f64; 2]) -> [f64; 2] {
    let [right, down] = [(x - 579.5) / 780.0, (y - 779.5) / 780.0];
    let scale = 0.96 + 0.03 * (right * right + down * down);
    // What is right on the picture is up on the sensor.
    [(down * scale) * 800.0 + 799.5, 599.5 - (right * scale) * 800.0]
}

/// The place of the picture that a pixel of the sensor is shown at.
fn shown_at([column, row]: [f64; 2]) -> [f64; 2] {
    let mut place = [580.0, 780.0];
    for _ in 0..12 {
        let there = straightened(place);
        place = [place[0] - (row - there[1]) / 0.96, place[1] + (column - there[0]) / 0.96];
    }
    place
}

/// The curve of the camera, encoded.
fn curve(light: f64) -> f64 {
    let light = light.clamp(0.0, 1.0).powf(0.45);
    light * light * (3.0 - 2.0 * light) * 0.5 + light * 0.5
}

/// The camera file and, as a PPM, the picture. `brightened` tells by how much the camera made a place brighter.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "light and colours are 0 to 1")]
pub fn photo(brightened: impl Fn([f64; 2]) -> f64) -> [Vec<u8>; 2] {
    let mut sensor = Vec::new();
    for row in 0..SENSOR.1 {
        for column in 0..SENSOR.0 {
            let light = light(shown_at([column, row].map(f64::from)));
            sensor.extend(light.map(|light| (light.min(1.0) * 65_535.0) as u16).iter().flat_map(|v| v.to_le_bytes()));
        }
    }
    let mut ppm = format!("P6\n{} {}\n255\n", PICTURE.0, PICTURE.1).into_bytes();
    for row in 0..PICTURE.1 {
        for column in 0..PICTURE.0 {
            let place = [column, row].map(f64::from);
            // The camera sees no more than its sensor.
            let light = light(place).map(|light| light.min(1.0) * brightened(place));
            let color = CAMERA.map(|row| curve(row.iter().zip(light).map(|(part, light)| part * light).sum()));
            ppm.extend(color.map(|channel| (channel * 255.0).round() as u8));
        }
    }
    let sensor = Sensor { channels: 3, filters: &[], ..Sensor::bayer(&sensor) };
    [dng_of([SENSOR.0, SENSOR.1], 6, Some(sensor), None), ppm]
}
