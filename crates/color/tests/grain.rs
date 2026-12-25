//! Grain. `grain-cases.json` holds what the settings make of pictures of one colour, for the tests of every other
//! implementation.

use elea_color::{GrainPattern, Grains};
use elea_protocol::Grain;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/grain-cases.json");
const GREY: [u8; 3] = [128; 3];

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    grain: Value,
    width: u32,
    height: u32,
    color: [u8; 3],
    /// Places in the picture and their colours in it.
    pixels: Vec<([u32; 2], [u8; 3])>,
}

/// A small picture, a detailed one, both ends of the sliders and all kinds of colours.
fn settings() -> Vec<(Value, [u32; 2], [u8; 3])> {
    vec![
        (json!({"amount": 100}), [300, 200], GREY),
        (json!({"amount": 60, "size": 0, "roughness": 0}), [200, 300], [222, 184, 158]),
        (json!({"amount": 100, "size": 100, "roughness": 100}), [2400, 60], [78, 52, 42]),
        (json!({"amount": 80, "size": 60, "roughness": 20}), [40, 3000], [0, 70, 255]),
        (json!({"amount": 100, "size": 40}), [1, 7], [12, 8, 9]),
    ]
}

fn grain(amount: f64) -> Grain {
    Grain { amount, ..Grain::default() }
}

/// A picture of one colour with grain.
fn grained(grain: &Grain, full: (u32, u32), color: [u8; 3]) -> Vec<u8> {
    let mut pixels = color.repeat((full.0 * full.1) as usize);
    Grains::new(grain, full).expect("an amount").apply_8(&mut pixels, 3, 0);
    pixels
}

fn at(pixels: &[u8], width: u32, [column, row]: [u32; 2]) -> [u8; 3] {
    pixels.as_chunks::<3>().0[(row * width + column) as usize]
}

/// The green of each pixel.
fn levels(pixels: &[u8]) -> Vec<f64> {
    pixels.as_chunks::<3>().0.iter().map(|pixel| f64::from(pixel[1])).collect()
}

#[expect(clippy::cast_precision_loss, reason = "few pixels")]
fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn spread(values: &[f64]) -> f64 {
    let middle = mean(values);
    mean(&values.iter().map(|value| (value - middle).powi(2)).collect::<Vec<_>>()).sqrt()
}

/// How alike each value is to the one `apart` further on, 1 for the same.
fn likeness(values: &[f64], apart: usize) -> f64 {
    let middle = mean(values);
    let both: Vec<_> = values.iter().zip(&values[apart..]).map(|(a, b)| (a - middle) * (b - middle)).collect();
    mean(&both) / spread(values).powi(2)
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_the_settings_make() {
    let actual = settings().into_iter().map(|(value, [width, height], color)| {
        let settings: Grain = serde_json::from_value(value.clone()).expect("grain");
        let drawn = grained(&settings, (width, height), color);
        let place = |part: u32| [part * 7 % width, part * 11 % height];
        let pixels = (0..12).map(place).chain([[width - 1, height - 1]]);
        let pixels = pixels.map(|place| (place, at(&drawn, width, place))).collect();
        Case { grain: value, width, height, color, pixels }
    });
    let actual: Vec<_> = actual.collect();
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let lines: Vec<_> = actual.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
        std::fs::write(FILE, format!("[\n{}\n]\n", lines.join(",\n"))).expect("writable");
        return;
    }
    let expected: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("grain-cases.json")).expect("readable cases");
    assert_eq!(actual.len(), expected.len());
    for (actual, expected) in actual.iter().zip(&expected) {
        assert_eq!((&actual.grain, actual.pixels.len()), (&expected.grain, expected.pixels.len()));
        for ((place, found), (_, wanted)) in actual.pixels.iter().zip(&expected.pixels) {
            // Another machine may round the last bit of a number the other way.
            let near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(*b) <= 1);
            assert!(near, "{} at {place:?}: {found:?} instead of {wanted:?}", actual.grain);
        }
    }
}

#[test]
fn more_of_it_is_stronger_and_none_is_nothing() {
    let full = (900, 600);
    assert!(Grains::new(&Grain { size: 80.0, roughness: 0.0, ..grain(0.0) }, full).is_none());
    let [weak, strong] = [30.0, 90.0].map(|amount| levels(&grained(&grain(amount), full, GREY)));
    assert!((spread(&strong) / spread(&weak) - 3.0).abs() < 0.1);
    // Neither brighter nor darker as a whole.
    assert!((mean(&strong) - 128.0).abs() < 0.3, "{}", mean(&strong));
}

#[test]
fn it_has_no_colour_and_spares_black_white_and_what_is_at_its_end() {
    let full = (300, 200);
    let steps_on = |color: [u8; 3]| {
        let drawn = grained(&grain(50.0), full, color);
        let moves =
            |pixel: &[u8; 3]| std::array::from_fn(|channel| i16::from(pixel[channel]) - i16::from(color[channel]));
        drawn.as_chunks::<3>().0.iter().map(moves).collect::<Vec<[i16; 3]>>()
    };
    for skin in [[222, 184, 158], [160, 110, 80], [78, 52, 42]] {
        let moves = steps_on(skin);
        assert!(moves.iter().all(|[red, green, blue]| red == green && green == blue), "{skin:?}");
        assert!(moves.iter().any(|[red, ..]| red.abs() > 6), "{skin:?}");
    }
    for end in [[0; 3], [255; 3]] {
        assert!(steps_on(end).iter().all(|step| *step == [0; 3]));
    }
    // No red comes into a deep green, or it would fade.
    assert!(steps_on([0, 90, 60]).iter().all(|[red, ..]| *red == 0));
}

#[test]
fn it_is_the_same_part_of_a_picture_in_every_size() {
    let (large, small) = ((2400, 1600), (600, 400));
    for settings in [grain(100.0), Grain { size: 100.0, roughness: 0.0, ..grain(100.0) }] {
        let [detailed, drawn] = [large, small].map(|full| levels(&grained(&settings, full, GREY)));
        let shrunk: Vec<_> = (0..600 * 400)
            .map(|index| {
                let (column, row) = (index % 600 * 4, index / 600 * 4);
                mean(&(0..16).map(|part| detailed[(row + part / 4) * 2400 + column + part % 4]).collect::<Vec<_>>())
            })
            .collect();
        let apart: Vec<_> = shrunk.iter().zip(&drawn).map(|(a, b)| a - b).collect();
        // What is left is rounding.
        assert!(spread(&apart) < 0.5 && spread(&drawn) > 5.0, "{settings:?}: {}, {}", spread(&apart), spread(&drawn));
    }
}

#[test]
fn it_is_larger_and_rougher_when_asked_and_never_repeats() {
    let full = (3000, 400);
    let drawn = |size: f64, roughness: f64| levels(&grained(&Grain { amount: 100.0, size, roughness }, full, GREY));
    let near = |size, roughness, apart| likeness(&drawn(size, roughness), apart);
    assert!(near(0.0, 50.0, 2) < near(50.0, 50.0, 2) && near(50.0, 50.0, 2) < near(100.0, 50.0, 2));
    assert!(near(25.0, 0.0, 4) < 0.05 && near(25.0, 100.0, 4) > 0.1);
    // Rough or even, it is as strong.
    assert!((spread(&drawn(60.0, 0.0)) / spread(&drawn(60.0, 100.0)) - 1.0).abs() < 0.08);
    let levels = drawn(25.0, 50.0);
    // To the side, and down as many rows as it is not yet the same grain.
    for apart in (40..2960).step_by(7).chain((10..390).step_by(3).map(|rows| rows * 3000)) {
        let found = likeness(&levels, apart);
        assert!(found.abs() < 0.03, "{apart} pixels apart: {found}");
    }
}

#[test]
fn it_is_the_same_whole_in_parts_and_in_other_formats() {
    let full = (301, 97);
    let settings = Grain { amount: 100.0, size: 70.0, roughness: 80.0 };
    let color = [90, 140, 220];
    let whole = grained(&settings, full, color);
    let grains = Grains::new(&settings, full).expect("an amount");

    let mut parts = color.repeat(301 * 97);
    let mut first = 0;
    for part in parts.chunks_mut(3 * 1009) {
        grains.apply_8(part, 3, first);
        first += part.len() / 3;
    }
    assert_eq!(parts, whole);

    let mut four = [90, 140, 220, 77].repeat(301 * 97);
    grains.apply_8(&mut four, 4, 0);
    let mut wide = [90, 90, 140, 140, 220, 220].repeat(301 * 97);
    grains.apply_16(&mut wide, 0);
    for ((four, wide), whole) in
        four.as_chunks::<4>().0.iter().zip(wide.as_chunks::<6>().0).zip(whole.as_chunks::<3>().0)
    {
        assert_eq!((&four[..3], four[3]), (&whole[..], 77));
        assert_eq!([wide[0], wide[2], wide[4]], *whole);
        assert_eq!([wide[1], wide[3], wide[5]], *whole);
    }
}

#[test]
fn pictures_of_any_shape_can_have_it() {
    for full in [(1, 1), (1, 300), (700, 1), (9000, 3)] {
        let drawn = grained(&Grain { size: 0.0, ..grain(100.0) }, full, GREY);
        assert_eq!(drawn.len(), (3 * full.0 * full.1) as usize);
    }
}

#[test]
fn a_pattern_draws_the_same_in_every_strength() {
    let photo: Vec<u8> = (0..300 * 200 * 4_u32).map(|at| u8::try_from(at * 31 % 251).expect("a channel")).collect();
    for shape in [grain(100.0), Grain { size: 0.0, roughness: 100.0, ..grain(100.0) }] {
        let pattern = GrainPattern::new(&shape, (300, 200)).expect("an amount");
        assert_eq!(pattern.texels().len(), photo.len());
        for amount in [1.0, 35.0, 100.0] {
            let (mut whole, mut parts) = (photo.clone(), photo.clone());
            Grains::new(&Grain { amount, ..shape }, (300, 200)).expect("an amount").apply_8(&mut whole, 4, 0);
            for (index, part) in parts.chunks_mut(300 * 4 * 70).enumerate() {
                pattern.apply_8(amount, part, 4, index * 300 * 70);
            }
            let apart = whole.iter().zip(&parts).filter(|(one, other)| one != other);
            // The numbers of the pattern are rounded.
            assert!(apart.clone().all(|(one, other)| one.abs_diff(*other) == 1));
            assert!(apart.count() < whole.len() / 100, "{amount} {shape:?}");
        }
    }
    assert!(GrainPattern::new(&grain(0.0), (30, 20)).is_none());
}

#[test]
fn a_pattern_holds_the_strongest_grain() {
    let pattern = GrainPattern::new(&Grain { size: 100.0, ..grain(1.0) }, (3000, 1500)).expect("an amount");
    let numbers = pattern.texels().as_chunks::<4>().0.iter().map(|texel| u16::from_be_bytes([texel[0], texel[1]]));
    let (least, most) = (numbers.clone().min(), numbers.max());
    assert!(least > Some(0) && most < Some(u16::MAX), "{least:?} {most:?}");
}
