//! What a tap on a photo finds. `pick-cases.json` holds places with their patches and pixels with what they are, for the
//! tests of every other implementation.

use elea_color::{Develop, Patch, Space, Unpicked};
use elea_protocol::Adjustments;
use serde::{Deserialize, Serialize};
use serde_json::json;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/pick-cases.json");

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Cases {
    patches: Vec<PatchCase>,
    whites: Vec<WhiteCase>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct PatchCase {
    size: (u32, u32),
    /// In parts of the longer side.
    place: [f64; 2],
    /// Left, top, width and height; none beside the photo.
    patch: Option<[u32; 4]>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct WhiteCase {
    name: String,
    /// `srgb` or `displayP3`.
    space: String,
    /// The red, green and blue in the patch and how many pixels have them.
    pixels: Vec<(u8, u8, u8, usize)>,
    /// Temperature and tint, or why there are none.
    white: White,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum White {
    Found([f64; 2]),
    TooBright,
    TooDark,
    TooColourful,
}

fn patch(size: (u32, u32), place: [f64; 2]) -> PatchCase {
    let patch = Patch::around(place, size).map(|patch| [patch.left, patch.top, patch.width, patch.height]);
    PatchCase { size, place, patch }
}

fn rgba(pixels: &[([u8; 3], usize)]) -> Vec<u8> {
    let pixels = pixels.iter().flat_map(|(color, count)| std::iter::repeat_n(*color, *count));
    pixels.flat_map(|[red, green, blue]| [red, green, blue, 255]).collect()
}

fn white(pixels: &[([u8; 3], usize)], space: Space) -> White {
    match Patch::white(&rgba(pixels), space) {
        Ok(found) => White::Found(found),
        Err(Unpicked::TooBright) => White::TooBright,
        Err(Unpicked::TooDark) => White::TooDark,
        Err(Unpicked::TooColourful) => White::TooColourful,
    }
}

/// A colour with noise around it that evens out, and with pixels of something else.
fn noisy(color: [u8; 3], other: ([u8; 3], usize)) -> Vec<([u8; 3], usize)> {
    let moved = |by: [i8; 3]| [0, 1, 2].map(|channel| color[channel].saturating_add_signed(by[channel]));
    let noise = [[0, 0, 0], [6, -4, 3], [-6, 4, -3], [-3, 9, 0], [3, -9, 0], [11, 2, -14], [-11, -2, 14]];
    noise.map(|by| (moved(by), 60)).into_iter().chain([other]).collect()
}

fn cases() -> Cases {
    let plain = |color: [u8; 3]| vec![(color, 441)];
    let whites = [
        ("grey", plain([128, 128, 128])),
        ("a lamp", plain([180, 150, 110])),
        ("shade", plain([120, 135, 158])),
        ("a tube", plain([140, 160, 135])),
        ("magenta", plain([150, 128, 152])),
        ("noise", noisy([170, 150, 120], ([0, 0, 0], 0))),
        ("something red beside it", noisy([140, 145, 160], ([210, 20, 30], 150))),
        ("some of it blown", vec![([240, 225, 200], 300), ([255, 252, 236], 141)]),
        ("half of it blown", vec![([240, 225, 200], 200), ([255, 252, 236], 200)]),
        ("one channel blown", plain([254, 200, 160])),
        ("night", plain([24, 22, 30])),
        ("a red shirt", plain([190, 30, 40])),
        ("a leaf", plain([70, 130, 40])),
        ("the sky", plain([70, 130, 220])),
        ("just beyond the slider", plain([190, 150, 102])),
        ("nothing", vec![]),
    ];
    let spaces = [("srgb", Space::Srgb), ("displayP3", Space::DisplayP3)];
    let whites = whites.into_iter().flat_map(|(name, pixels)| {
        spaces.map(|(space, numbers)| WhiteCase {
            name: name.to_owned(),
            space: space.to_owned(),
            white: white(&pixels, numbers),
            pixels: pixels.iter().map(|([red, green, blue], count)| (*red, *green, *blue, *count)).collect(),
        })
    });
    let patches = [
        patch((2048, 1536), [0.5, 0.375]),
        patch((2048, 1536), [0.0, 0.0]),
        patch((1536, 2048), [0.749, 0.999]),
        patch((1536, 2048), [0.75, 0.5]),
        patch((2048, 1536), [0.2, -0.001]),
        patch((100, 60), [0.123, 0.456]),
        patch((3, 1), [0.5, 0.2]),
    ];
    Cases { patches: patches.into(), whites: whites.collect() }
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_a_tap_finds() {
    let actual = cases();
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let lines = |cases: Vec<String>| cases.join(",\n");
        let text = |case: Result<String, serde_json::Error>| case.expect("JSON");
        let patches = lines(actual.patches.iter().map(|case| text(serde_json::to_string(case))).collect());
        let whites = lines(actual.whites.iter().map(|case| text(serde_json::to_string(case))).collect());
        std::fs::write(FILE, format!("{{\"patches\": [\n{patches}\n],\n\"whites\": [\n{whites}\n]}}\n"))
            .expect("writable");
        return;
    }
    let expected: Cases =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("pick-cases.json")).expect("readable cases");
    assert_eq!(actual, expected);
}

fn develop([temperature, tint]: [f64; 2]) -> Develop {
    let adjustments: Adjustments =
        serde_json::from_value(json!({"temperature": temperature, "tint": tint})).expect("adjustments");
    Develop::new(&adjustments, None).expect("no look")
}

fn pixel(color: [f64; 3]) -> [u8; 3] {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
    color.map(|channel| (channel * 255.0).round() as u8)
}

#[test]
fn what_was_tapped_becomes_grey() {
    for space in [Space::Srgb, Space::DisplayP3] {
        for cast in [[0.0, 0.0], [35.0, 8.0], [-45.0, 0.0], [10.0, -40.0], [-60.0, 30.0]] {
            for light in [0.25, 0.45, 0.7] {
                let seen = pixel(develop(cast).in_space(space)([light; 3]));
                let White::Found(found) = white(&[(seen, 100)], space) else { panic!("{seen:?} is of no use") };
                let color = develop(found).in_space(space)(seen.map(|channel| f64::from(channel) / 255.0));
                let [red, green, blue] = color.map(|channel| channel * 255.0);
                assert!((red - green).abs().max((blue - green).abs()) < 1.5, "{cast:?} {light}: {color:?}");
            }
        }
    }
}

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

#[test]
fn every_skin_gets_its_own_colour_back_by_something_grey_beside_it() {
    for cast in [[40.0, 10.0], [-40.0, -10.0], [15.0, -30.0]] {
        let seen = |color: [u8; 3]| {
            // A little darker, so that the cast blows nothing.
            pixel(develop(cast).in_space(Space::Srgb)(color.map(|channel| f64::from(channel) / 255.0 * 0.8)))
        };
        let White::Found(found) = white(&[(seen([150; 3]), 400)], Space::Srgb) else { panic!("grey is of no use") };
        for skin in MONK {
            let back = develop(found).in_space(Space::Srgb)(seen(skin).map(|channel| f64::from(channel) / 255.0));
            let wanted = skin.map(|channel| f64::from(channel) * 0.8);
            let off = back.iter().zip(wanted).map(|(a, b)| (a * 255.0 - b).abs()).fold(0.0, f64::max);
            assert!(off < 3.0, "{cast:?} made {skin:?} {back:?}");
        }
    }
}
