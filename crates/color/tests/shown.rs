//! Wide colours in sRGB. `shown-cases.json` holds what they become, for the tests of every other implementation and of
//! what the server's libvips makes of them.

use elea_color::Space;
use serde::{Deserialize, Serialize};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/shown-cases.json");

/// The same encoded colour in both spaces.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    display_p3: [f64; 3],
    srgb: [f64; 3],
}

/// Greys, colours both spaces have, among them of skin, and those only the wide one has: its primaries, flames, leaves
/// and water.
const COLORS: [[u8; 3]; 20] = [
    [0, 0, 0],
    [10, 10, 10],
    [128, 128, 128],
    [255, 255, 255],
    [214, 181, 160],
    [150, 104, 84],
    [78, 53, 44],
    [90, 120, 80],
    [100, 130, 170],
    [30, 22, 18],
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [0, 255, 255],
    [255, 0, 255],
    [255, 255, 0],
    [255, 160, 40],
    [250, 90, 20],
    [60, 160, 30],
    [0, 150, 180],
];

fn rounded(value: f64) -> f64 {
    (value * 1e9).round() / 1e9
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_wide_colours_become() {
    let actual = COLORS.map(|color| {
        let display_p3 = color.map(|channel| rounded(f64::from(channel) / 255.0));
        Case { display_p3, srgb: Space::DisplayP3.shown_in_srgb(display_p3).map(rounded) }
    });
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let text = actual.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect::<Vec<_>>();
        std::fs::write(FILE, format!("[\n{}\n]\n", text.join(",\n"))).expect("writable");
        return;
    }
    let expected: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("shown-cases.json")).expect("readable cases");
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(&expected) {
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-7);
        assert!(near(actual.display_p3, expected.display_p3) && near(actual.srgb, expected.srgb), "{actual:?}");
    }
}

#[test]
fn greys_stay_and_what_srgb_has_not_is_cut_off() {
    for level in 0..=255 {
        let grey = [f64::from(level) / 255.0; 3];
        let shown = Space::DisplayP3.shown_in_srgb(grey);
        assert!(shown.iter().zip(grey).all(|(a, b)| (a - b).abs() < 1e-6), "{grey:?} is {shown:?}");
    }
    let [red, green, blue] = Space::DisplayP3.shown_in_srgb([1.0, 0.0, 0.0]);
    assert!((red - 1.0).abs() < 1e-12 && green.abs() < 1e-12 && blue.abs() < 1e-12);
    let color = [0.31, 0.47, 0.99];
    assert!(Space::Srgb.shown_in_srgb(color).iter().zip(color).all(|(a, b)| (a - b).abs() < f64::EPSILON));
}

#[test]
fn pixels_become_the_nearest_of_8_bits() {
    let levels = || (0..=255_u8).step_by(5).chain(0..12);
    let mut most = 0.0_f64;
    for red in levels() {
        for green in levels() {
            for blue in levels() {
                let mut pixel = [red, green, blue, 77];
                Space::DisplayP3.show_8(&mut pixel, 4);
                let exact =
                    Space::DisplayP3.shown_in_srgb([red, green, blue].map(|channel| f64::from(channel) / 255.0));
                assert_eq!(pixel[3], 77);
                if red == green && green == blue {
                    assert_eq!(pixel[..3], [red, green, blue]);
                }
                most = pixel.iter().zip(exact).map(|(a, b)| (f64::from(*a) - b * 255.0).abs()).fold(most, f64::max);
            }
        }
    }
    assert!(most < 0.65, "off by {most}");

    let mut pixels = [200, 10, 30, 1, 2, 3];
    Space::Srgb.show_8(&mut pixels, 3);
    assert_eq!(pixels, [200, 10, 30, 1, 2, 3]);
}
