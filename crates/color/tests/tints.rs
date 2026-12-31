//! Where a photo has a colour, for the colour ranges of masks.

use elea_color::{Coverage, Patch, Space, TintMap, TintSurvey};
use elea_protocol::{Mask, TintRange};
use serde_json::json;

const FULL: (u32, u32) = (900, 600);

/// The ten tones of the scale by Ellis Monk, <https://skintone.google>.
const MONK: [[u8; 3]; 10] = [
    [0xf6, 0xed, 0xe4],
    [0xf3, 0xe7, 0xdb],
    [0xf7, 0xea, 0xd0],
    [0xea, 0xda, 0xba],
    [0xd7, 0xbd, 0x96],
    [0xa0, 0x7e, 0x56],
    [0x82, 0x5c, 0x43],
    [0x60, 0x41, 0x34],
    [0x3a, 0x31, 0x2a],
    [0x29, 0x24, 0x20],
];

/// Noise that is the same every time: -1 to 1 for each channel.
fn noise() -> impl FnMut() -> f64 {
    let mut state = 7u32;
    move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 16) / 32_768.0 - 1.0
    }
}

/// A photo that has `color` at each column and row, as bright as `light` says, with so much noise.
fn photo(color: impl Fn(u32, u32) -> [u8; 3], light: impl Fn(u32) -> f64, rough: f64) -> Vec<u8> {
    let mut noise = noise();
    let mut pixels = Vec::new();
    for row in 0..FULL.1 {
        for column in 0..FULL.0 {
            for channel in color(column, row) {
                let value = f64::from(channel) / 255.0;
                let lit = (value.powf(2.2) * light(row)).powf(1.0 / 2.2) * 255.0 + noise() * rough;
                #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
                pixels.push(lit.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    pixels
}

fn map(pixels: &[u8]) -> TintMap {
    let mut survey = TintSurvey::new(FULL, Space::Srgb);
    // In pieces that end within a row.
    pixels.chunks(3 * 1000).for_each(|piece| survey.add_8(piece));
    survey.map()
}

fn range(color: [u8; 3], tolerance: f64) -> TintRange {
    let pixels = [color[0], color[1], color[2], 255].repeat(25);
    TintRange { tolerance, ..Patch::range(&pixels, Space::Srgb).expect("a colour") }
}

/// What a range leaves of a mask over all of a photo, 0 to 255 for each cell, which is a pixel here.
fn left(pixels: &[u8], range: TintRange) -> Vec<u8> {
    let everything: Mask = serde_json::from_value(json!({"gradient": {"from": [0, 2], "to": [0, 3]}})).expect("a mask");
    let left = Coverage::new(&everything, FULL, None).expect("no subject").tinted(range, &map(pixels));
    assert_eq!(left.size(), (900, 600));
    left.cells().to_vec()
}

/// The mean of the cells in some columns and rows, 0 to 1.
fn mean(cells: &[u8], columns: std::ops::Range<usize>, rows: std::ops::Range<usize>) -> f64 {
    let picked = rows.flat_map(|row| cells[row * 900..][columns.clone()].to_vec()).map(f64::from).collect::<Vec<_>>();
    #[expect(clippy::cast_precision_loss, reason = "a few cells")]
    let count = picked.len() as f64;
    picked.iter().sum::<f64>() / count / 255.0
}

#[test]
fn a_colour_is_the_same_in_the_sun_and_in_the_shade() {
    let shirt = [175, 40, 45];
    let pixels =
        photo(|column, _| if column < 450 { shirt } else { [60, 90, 170] }, |row| 1.0 - f64::from(row) / 750.0, 3.0);
    let left = left(&pixels, range(shirt, 30.0));
    assert!(mean(&left, 0..440, 0..600) > 0.99);
    assert!(mean(&left, 460..900, 0..600) < 0.01);
}

#[test]
fn colours_of_the_same_brightness_part_at_the_edge() {
    let (red, green) = ([190, 60, 60], [40, 130, 60]);
    let pixels = photo(|column, _| if column < 450 { red } else { green }, |_| 1.0, 3.0);
    for (range, wanted) in [(range(red, 30.0), [1.0, 0.0]), (range(green, 30.0), [0.0, 1.0])] {
        let left = left(&pixels, range);
        let near = [mean(&left, 440..448, 20..580), mean(&left, 452..460, 20..580)];
        assert!(near.iter().zip(wanted).all(|(found, wanted)| (found - wanted).abs() < 0.02), "{range:?}: {near:?}");
    }
}

#[test]
fn noise_makes_no_holes_in_skin_of_any_tone() {
    for skin in MONK {
        let pixels = photo(|column, _| if column < 450 { skin } else { [70, 110, 190] }, |_| 1.0, 8.0);
        let left = left(&pixels, range(skin, 30.0));
        let (inside, outside) = (mean(&left, 0..440, 0..600), mean(&left, 460..900, 0..600));
        assert!(inside > 0.97 && outside < 0.01, "{skin:?}: {inside} and {outside}");
    }
}

#[test]
fn more_tolerance_takes_in_more() {
    // From grey to a strong orange.
    let color = |column: u32| {
        let part = f64::from(column) / 900.0;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
        [150.0 + 60.0 * part, 150.0 - 20.0 * part, 150.0 - 110.0 * part].map(|channel| channel as u8)
    };
    let pixels = photo(|column, _| color(column), |_| 1.0, 0.0);
    let taken = [0.0, 25.0, 50.0, 75.0, 100.0]
        .map(|tolerance| mean(&left(&pixels, range(color(450), tolerance)), 0..900, 0..600));
    assert!(taken.is_sorted() && taken[0] > 0.02 && taken[0] < 0.4 && taken[4] > 0.9, "{taken:?}");
}

#[test]
fn the_smallest_photos_have_a_map() {
    for full in [(1, 1), (1, 7), (3, 2)] {
        let mut survey = TintSurvey::new(full, Space::DisplayP3);
        survey.add_16(&vec![0x40; (full.0 * full.1 * 6) as usize]);
        let map = survey.map();
        assert_eq!(map.size(), (full.0 as usize, full.1 as usize));
        assert_eq!(map.texels().count(), map.size().0 * map.size().1 * 2);
        assert!(map.texels().flatten().all(f32::is_finite));
    }
}
