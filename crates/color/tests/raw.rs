//! What the light on the sensor is good for, on a camera and photos made up here. `raw-cases.json` holds what becomes of
//! one of them, for the tests of every other implementation.

use std::collections::HashMap;

use elea_color::{
    DetailSurvey, Develop, FullMap, FullSurvey, LocalLight, Lut, MOST_LIGHT, Maps, MaskLayer, Miss, Relight, Rendering,
    Sample, Space, Survey, beside_light, coded, uncoded,
};
use elea_protocol::{Adjustments, Mask, PROCESS};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::scene::{Scene, area, at};

mod scene;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/raw-cases.json");

type Rgb = [f64; 3];

/// The light a sensor holds in each channel.
const FULL: Rgb = [1.0, 0.8, 0.9];
const CAMERA: [Rgb; 3] = [[1.7, -0.6, -0.1], [-0.2, 1.5, -0.3], [0.0, -0.5, 1.5]];
/// A maker's own idea of colours, a bit off what it measured.
const TASTE: [Rgb; 3] = [[1.6, -0.45, -0.15], [-0.15, 1.35, -0.2], [0.05, -0.45, 1.4]];

fn light_of(matrix: &[Rgb; 3], light: Rgb) -> Rgb {
    matrix.map(|row| row.iter().zip(light).map(|(a, b)| a * b).sum())
}

fn decoded(value: f64) -> f64 {
    if value <= 0.040_45 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

/// The curve of the camera: contrast in the middle, soft towards both ends, white at light of 1.
fn curve(light: f64) -> f64 {
    let light = light.clamp(0.0, 1.0).powf(0.55);
    light * light * (3.0 - 2.0 * light) * 0.55 + light * 0.45
}

fn shown(light: Rgb, [x, y]: [f64; 2]) -> Rgb {
    let square = x * x + y * y;
    light_of(&TASTE, light).map(|channel| curve(channel * (0.3 * square).exp()))
}

/// Numbers from 0 to 1, the same ones every time.
fn random() -> impl FnMut() -> f64 {
    let mut state = 1_u32;
    move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 8) / f64::from(1 << 24)
    }
}

/// Places of a photo with colours of all kinds, as the sensor and the camera's picture have them.
fn places(count: usize) -> Vec<Sample> {
    let mut random = random();
    let mut place = || {
        let level = 2_f64.powf(-9.0 + 9.5 * random());
        let light = [0, 1, 2].map(|_| level * 2_f64.powf(1.2 * random() - 0.6));
        let place = [0.8, 0.6].map(|side| side * (2.0 * random() - 1.0));
        let light = [0, 1, 2].map(|channel| light[channel].min(FULL[channel]));
        Sample { light, shown: shown(light, place), place }
    };
    (0..count).map(|_| place()).collect()
}

fn fitted() -> (Rendering, Miss) {
    Rendering::fitted(CAMERA, FULL, &places(20_000), Space::Srgb).expect("enough to learn from")
}

/// The camera's picture in 8 bits once the settings changed it, where the sensor saw `light` in its middle.
fn drawn(rendering: &Rendering, adjustments: &Adjustments, masks: &[Mask], light: &[Rgb]) -> Vec<[u8; 3]> {
    let picture: Vec<u8> = light.iter().flat_map(|light| shown(*light, [0.0; 2]).map(byte)).collect();
    drawn_on(picture, rendering, adjustments, masks, light)
}

fn drawn_on(
    mut picture: Vec<u8>,
    rendering: &Rendering,
    adjustments: &Adjustments,
    masks: &[Mask],
    light: &[Rgb],
) -> Vec<[u8; 3]> {
    let full = (u32::try_from(light.len()).expect("small"), 1);
    let codes: Vec<[u16; 3]> = light.iter().map(|light| light.map(sixteen)).collect();
    let develop = Develop::new(&beside_light(adjustments), None).expect("no look");
    let lut = Lut::new(&develop, Space::Srgb, Lut::SIZE);
    let relight = Relight::new(rendering, Space::Srgb, adjustments).map(|relight| relight.table(Lut::SIZE));
    let masks =
        MaskLayer::all(masks, adjustments, None, Some(rendering), Space::Srgb, Lut::SIZE, full, &HashMap::new())
            .expect("no look");
    let local = LocalLight::new(adjustments, Space::Srgb, &lut, &masks, Maps::default(), full).relit(relight.as_ref());
    let mut deep: Vec<u8> = picture.iter().flat_map(|level| (u16::from(*level) * 257).to_ne_bytes()).collect();
    local.relight_8(&mut picture, &codes, 0);
    local.relight_16(&mut deep, &codes, 0);
    assert_eq!(picture, deep.iter().step_by(2).copied().collect::<Vec<_>>(), "the same with both depths");
    picture.as_chunks::<3>().0.to_vec()
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 1")]
fn byte(value: f64) -> u8 {
    (value * 255.0).round() as u8
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 1")]
fn sixteen(light: f64) -> u16 {
    (coded(light) * 65535.0).round() as u16
}

/// The colour that comes out for light in the middle, encoded, before all that [`beside_light`] leaves.
fn relit(rendering: &Rendering, adjustments: &Adjustments, light: Rgb) -> Rgb {
    let picture = shown(light, [0.0; 2]).map(decoded);
    let Some(relight) = Relight::new(rendering, Space::Srgb, adjustments) else { return picture.map(encoded) };
    let change = relight.function()(light.map(coded));
    [0, 1, 2].map(|channel| encoded(((picture[channel] + 0.002) * change[channel] - 0.002).clamp(0.0, 1.0)))
}

fn encoded(light: f64) -> f64 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

fn exposed(stops: f64) -> Adjustments {
    Adjustments { exposure: stops, process: Some(PROCESS), ..Adjustments::default() }
}

fn off(one: Rgb, other: Rgb) -> f64 {
    one.iter().zip(other).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max)
}

#[test]
fn eight_bits_hold_all_light() {
    assert!(coded(0.0).abs() < 1e-12);
    assert!((coded(MOST_LIGHT) - 1.0).abs() < 1e-12);
    assert!((coded(2.0 * MOST_LIGHT) - 1.0).abs() < 1e-12);
    for step in 0..255_u8 {
        let [here, next] = [step, step + 1].map(|step| uncoded(f64::from(step) / 255.0));
        assert!((coded(here) * 255.0 - f64::from(step)).abs() < 1e-9);
        assert!(next - here < 0.03 * (here + 1.0 / 256.0), "{step}: {here} {next}");
    }
}

#[test]
fn finds_what_the_camera_did() {
    let (rendering, miss) = fitted();
    assert!(miss.places < 0.3 && miss.areas < 0.1, "{miss:?}");
    let light = [[0.18; 3], [0.3, 0.2, 0.1], [0.05, 0.08, 0.1], [0.02, 0.01, 0.01], [0.5, 0.5, 0.45]];
    let mut found: Vec<u8> = light.iter().flatten().flat_map(|light| sixteen(*light).to_ne_bytes()).collect();
    rendering.table(Lut::SIZE).apply_16(&mut found);
    for (light, found) in light.into_iter().zip(found.as_chunks::<6>().0) {
        let found = [0, 2, 4].map(|channel| f64::from(found[channel]) / 255.0);
        assert!(off(found, shown(light, [0.0; 2])) < 0.018, "{light:?}: {found:?} {:?}", shown(light, [0.0; 2]));
    }
    assert!((rendering.rim([0.0; 2]) - 1.0).abs() < 1e-12);
    assert!((rendering.rim([0.8, 0.6]).ln() - 0.3).abs() < 0.05, "{}", rendering.rim([0.8, 0.6]));
}

#[test]
fn learns_nothing_from_too_little() {
    let fitted = |places: &[Sample]| Rendering::fitted(CAMERA, FULL, places, Space::Srgb);
    assert_eq!(fitted(&[]), None);
    assert_eq!(fitted(&places(1000)), None);
    let white: Vec<Sample> = places(5000).into_iter().map(|place| Sample { shown: [1.0; 3], ..place }).collect();
    assert_eq!(fitted(&white), None);
    let full: Vec<Sample> = places(5000).into_iter().map(|place| Sample { light: FULL, ..place }).collect();
    assert_eq!(fitted(&full), None);
    // The sensor tells nothing where the camera shows a picture.
    let dark: Vec<Sample> = places(5000).into_iter().map(|place| Sample { light: [0.0; 3], ..place }).collect();
    assert_eq!(fitted(&dark), None);
}

#[test]
fn a_picture_that_does_not_belong_to_the_light_misses_it() {
    let mut other = places(5000);
    let turned: Vec<Rgb> = other.iter().map(|place| place.shown).collect();
    other.iter_mut().zip(turned.iter().rev()).for_each(|(place, shown)| place.shown = *shown);
    let (_, miss) = Rendering::fitted(CAMERA, FULL, &other, Space::Srgb).expect("enough to learn from");
    assert!(miss.places > 5.0, "{miss:?}");
}

#[test]
fn areas_that_the_camera_brightened_miss_it() {
    let mut local = places(20_000);
    for place in &mut local {
        let gain = if place.place[0] > 0.0 { 1.3 } else { 0.8 };
        place.shown = shown(place.light.map(|channel| channel * gain), place.place);
    }
    let (_, miss) = Rendering::fitted(CAMERA, FULL, &local, Space::Srgb).expect("enough to learn from");
    assert!(miss.areas > 1.0, "{miss:?}");
}

#[test]
fn what_asks_for_no_other_light_leaves_the_picture_alone() {
    let (rendering, _) = fitted();
    for adjustments in [Adjustments::default(), exposed(2.0), Adjustments { contrast: 40.0, ..Adjustments::default() }]
    {
        assert!(Relight::new(&rendering, Space::Srgb, &adjustments).is_none(), "{adjustments:?}");
        assert_eq!(beside_light(&adjustments), adjustments);
    }
}

#[test]
fn a_small_change_is_a_small_change() {
    let (rendering, _) = fitted();
    let little = [
        exposed(-0.01),
        Adjustments { temperature: 0.2, ..Adjustments::default() },
        Adjustments { tint: -0.2, ..Adjustments::default() },
    ];
    let light: Vec<Rgb> = places(3000).iter().map(|place| place.light).collect();
    let before = drawn(&rendering, &Adjustments::default(), &[], &light);
    for adjustments in little {
        for (is, was) in drawn(&rendering, &adjustments, &[], &light).iter().zip(&before) {
            assert!((0..3).all(|channel| is[channel].abs_diff(was[channel]) <= 2), "{adjustments:?}: {was:?} {is:?}");
        }
    }
}

#[test]
fn dark_skin_keeps_its_colour_when_it_gets_darker() {
    let (rendering, _) = fitted();
    for light in [[0.018, 0.008, 0.007], [0.039, 0.021, 0.013], [0.1, 0.06, 0.04]] {
        let before = shown(light, [0.0; 2]).map(decoded);
        let after = relit(&rendering, &exposed(-1.0), light).map(decoded);
        let parts = [0, 1, 2].map(|channel| after[channel] / before[channel]);
        assert!(off(parts, [parts[1]; 3]) < 0.03 && parts[1] >= 0.49, "{light:?}: {parts:?}");
    }
}

#[test]
fn darker_light_gives_white_its_colour_back() {
    let (rendering, _) = fitted();
    let sun = [3.0, 1.8, 1.0];
    let [red, green, blue] = shown(sun, [0.0; 2]);
    assert!(red > 0.99 && green > 0.99 && blue > 0.85, "{red} {green} {blue}");
    let [red, green, blue] = relit(&rendering, &exposed(-2.0), sun);
    assert!(red > green + 0.1 && green > blue + 0.1, "{red} {green} {blue}");
}

/// The camera's picture has 8 bits and is white long before the light ends.
#[test]
fn a_sky_that_burns_out_gets_darker_without_a_step() {
    let (rendering, _) = fitted();
    for stops in [-1.0, -2.0, -3.0] {
        for color in [[1.0; 3], [1.5, 1.0, 0.7], [0.7, 1.0, 1.4]] {
            let light: Vec<Rgb> = (0..4000_u16)
                .map(|step| 2_f64.powf(-3.0 + 5.0 * f64::from(step) / 4000.0))
                .map(|light| color.map(|channel| channel * light))
                .collect();
            let sky = drawn(&rendering, &exposed(stops), &[], &light);
            for (index, pair) in sky.windows(2).enumerate() {
                let steps = [0, 1, 2].map(|channel| pair[1][channel].abs_diff(pair[0][channel]));
                assert!(steps.iter().all(|step| *step <= 2), "{stops} {color:?} at {:?}: {pair:?}", light[index]);
            }
            // One step of the picture may go the wrong way by its rounding, a stretch of them may not.
            let brightness = |pixels: &[[u8; 3]]| {
                pixels
                    .iter()
                    .map(|[red, green, blue]| 2 * u32::from(*red) + 7 * u32::from(*green) + u32::from(*blue))
                    .sum::<u32>()
            };
            let means: Vec<u32> = sky.chunks(100).map(brightness).collect();
            assert!(means.is_sorted_by(|one, next| *next + 300 >= *one), "{stops} {color:?}: {means:?}");
            assert!(means[39] > means[0]);
        }
    }
}

#[test]
fn next_to_no_light_neither_divides_nor_lifts_noise() {
    let (rendering, _) = fitted();
    let settings = [
        exposed(-5.0),
        Adjustments { temperature: 100.0, tint: 100.0, ..Adjustments::default() },
        Adjustments { temperature: -100.0, tint: -100.0, ..Adjustments::default() },
    ];
    for adjustments in &settings {
        let relight = Relight::new(&rendering, Space::Srgb, adjustments).expect("a change");
        let function = relight.function();
        for light in places(3000).iter().map(|place| place.light).chain([[0.0; 3], [1e-9; 3], [0.0, 4.0, 0.0]]) {
            let change = function(light.map(coded));
            assert!(change.iter().all(|change| (0.0..=16.0).contains(change)), "{adjustments:?} {light:?}: {change:?}");
        }
        // Black of a camera is never quite black.
        let noise = drawn_on(vec![0, 3, 1, 2, 2, 5], &rendering, adjustments, &[], &[[0.0; 3], [1e-5, 1e-4, 0.0]]);
        assert!(noise.iter().flatten().all(|level| *level <= 8), "{adjustments:?}: {noise:?}");
    }
}

#[test]
fn a_mask_over_all_of_the_photo_does_what_the_photo_would() {
    let (rendering, _) = fitted();
    let light: Vec<Rgb> = places(500).iter().map(|place| place.light).chain([[3.0, 1.8, 1.0]; 12]).collect();
    let everywhere = |adjustments: serde_json::Value| -> Mask {
        let mask = json!({
            "inverted": true, "adjustments": adjustments
        });
        serde_json::from_value(mask).expect("a mask")
    };
    let mask = everywhere(json!({"exposure": -1.5, "temperature": 35.0, "process": 2}));
    let photo = Adjustments { contrast: 10.0, temperature: -5.0, ..Adjustments::default() };
    let together = mask.adjustments.on(&photo);
    let masked = drawn(&rendering, &photo, &[mask], &light);
    for (is, right) in masked.iter().zip(drawn(&rendering, &together, &[], &light)) {
        assert!((0..3).all(|channel| is[channel].abs_diff(right[channel]) <= 1), "{is:?} {right:?}");
    }
    // One that asks for nothing of the light takes nothing from that of the photo.
    let other = everywhere(json!({"contrast": 10.0}));
    let darker = Adjustments { exposure: -2.0, process: Some(PROCESS), ..Adjustments::default() };
    let masked = drawn(&rendering, &darker, &[other], &light);
    let [red, green, blue] = masked[505];
    assert!(red > green + 25 && green > blue + 25, "{red} {green} {blue}");
}

#[test]
fn a_table_of_it_is_as_good() {
    let (rendering, _) = fitted();
    for adjustments in [exposed(-2.0), Adjustments { temperature: 40.0, ..Adjustments::default() }] {
        let light: Vec<Rgb> = places(2000).iter().map(|place| place.light).collect();
        let mut offs: Vec<f64> = drawn(&rendering, &adjustments, &[], &light)
            .iter()
            .zip(&light)
            .map(|(is, light)| off(is.map(|level| f64::from(level) / 255.0), relit(&rendering, &adjustments, *light)))
            .collect();
        offs.sort_by(f64::total_cmp);
        assert!(offs[1000] < 1.0 / 255.0 && offs[1980] < 4.0 / 255.0, "{} {}", offs[1000], offs[1980]);
    }
}

#[test]
fn white_balance_is_that_of_the_light() {
    let (rendering, _) = fitted();
    let warm = Adjustments { temperature: 30.0, ..Adjustments::default() };
    let cool = Adjustments { temperature: -30.0, ..Adjustments::default() };
    let grey = [0.18; 3];
    let [red, _, blue] = relit(&rendering, &warm, grey);
    assert!(red > blue + 0.05, "{red} {blue}");
    let [red, _, blue] = relit(&rendering, &cool, grey);
    assert!(blue > red + 0.05, "{red} {blue}");
    // What came out white still has the light to change.
    let [red, _, blue] = relit(&rendering, &Adjustments { exposure: -2.0, ..warm }, [1.2; 3]);
    assert!(red > blue + 0.05, "{red} {blue}");
}

/// Where the middle channel lies between the others, 0 at the least and 1 at the most, in linear light.
fn middle(color: Rgb) -> f64 {
    let mut channels = color.map(decoded);
    channels.sort_by(f64::total_cmp);
    (channels[1] - channels[0]) / (channels[2] - channels[0])
}

#[test]
fn white_takes_the_same_hue_in_bright_light_as_in_shade() {
    let (rendering, _) = fitted();
    for temperature in [-60.0, -30.0, 30.0, 60.0] {
        let balance = Adjustments { temperature, ..Adjustments::default() };
        let shade = middle(relit(&rendering, &balance, [0.1; 3]));
        for level in [0.3, 0.5, 0.65, 0.8] {
            let bright = middle(relit(&rendering, &balance, [level; 3]));
            assert!((bright - shade).abs() < 0.08, "{temperature} {level}: {shade} {bright}");
        }
    }
}

#[test]
fn what_burnt_out_stays_white_when_it_gets_cooler() {
    let (rendering, _) = fitted();
    let cool = Adjustments { temperature: -60.0, ..Adjustments::default() };
    for light in [[4.0, 4.0, 4.0], [4.0, 2.6, 2.0]] {
        assert!(relit(&rendering, &cool, light).iter().all(|channel| *channel > 0.99), "{light:?}");
    }
    // Beside a low sun only red burnt out, and there is more of it than was shown.
    let [red, green, blue] = relit(&rendering, &cool, [2.2, 1.0, 0.5]);
    assert!(red > 0.97, "{red} {green} {blue}");
}

/// What a lamp of 2856 K makes of a photo that was meant for daylight is undone within the slider.
#[test]
fn the_temperature_reaches_beyond_a_light_bulb() {
    let (rendering, _) = fitted();
    let balance = |temperature: f64| {
        let [red, _, blue] = relit(&rendering, &Adjustments { temperature, ..Adjustments::default() }, [0.18; 3]);
        decoded(red) / decoded(blue)
    };
    let temperatures: Vec<f64> = (-20..=20).map(|step| f64::from(step) * 5.0).collect();
    let balances: Vec<f64> = temperatures.iter().map(|temperature| balance(*temperature).ln()).collect();
    let steps: Vec<f64> = balances.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(steps.iter().all(|step| *step > 0.0), "{steps:?}");
    // The further out, the longer the steps, and none is much longer than the one before.
    assert!(steps[20..].windows(2).take(16).all(|pair| pair[1] < 1.35 * pair[0]), "{steps:?}");
    assert!(balance(100.0) / balance(50.0) > 1.8 * balance(25.0), "{balances:?}");
}

const SIZE: (u32, u32) = (300, 200);

fn map(photo: &[[f32; 3]], size: (u32, u32), full: [f32; 3]) -> FullMap {
    let mut survey = FullSurvey::new(size, full);
    for light in photo {
        survey.add(*light);
    }
    survey.map()
}

fn filled(photo: &[[f32; 3]], size: (u32, u32), full: [f32; 3]) -> Vec<[f32; 3]> {
    let map = map(photo, size, full);
    let mut photo = photo.to_vec();
    for (row, light) in photo.chunks_mut(size.0 as usize).enumerate() {
        map.fill(row, size.1 as usize, light);
    }
    photo
}

/// A light in the middle that fades to the rim, of one colour.
fn glow(color: [f32; 3], most: f32) -> Vec<[f32; 3]> {
    let place = |index: u32| {
        let [x, y] = [index % SIZE.0, index / SIZE.0].map(|at| f32::from(u16::try_from(at).expect("small")));
        let far = ((x - 150.0) / 60.0).powi(2) + ((y - 100.0) / 60.0).powi(2);
        color.map(|channel| channel * most * (-far).exp())
    };
    (0..SIZE.0 * SIZE.1).map(place).collect()
}

#[test]
fn what_filled_the_sensor_gets_the_colour_around_it() {
    let full = [1.0, 0.8, 0.9];
    for color in [[1.0, 0.6, 0.35], [0.7, 0.85, 1.0], [0.9, 0.9, 0.9]] {
        let light = glow(color, 2.0);
        let cut: Vec<[f32; 3]> =
            light.iter().map(|light| [0, 1, 2].map(|channel| light[channel].min(full[channel]))).collect();
        let mut open = 0;
        for ((is, cut), light) in filled(&cut, SIZE, full).iter().zip(&cut).zip(&light) {
            assert!((0..3).all(|channel| is[channel] >= cut[channel] * 0.999), "{cut:?} became {is:?}");
            let shut = (0..3).filter(|channel| light[*channel] >= full[*channel]).count();
            if shut < 3 {
                open += 1;
                let far = (0..3).map(|channel| (is[channel] / light[channel]).log2().abs()).fold(0.0, f32::max);
                assert!(far < 0.15 || light[1] < 1e-3, "{light:?} became {is:?}");
            }
        }
        assert!(open > 1000);
    }
}

#[test]
fn what_did_not_fill_the_sensor_stays_as_it_is() {
    let photo = glow([0.8, 0.6, 0.5], 1.0);
    assert_eq!(filled(&photo, SIZE, [1.0; 3]), photo);
}

#[test]
fn a_photo_all_full_is_white() {
    let full = [1.0, 0.8, 0.9];
    for size in [(1, 1), (7, 3)] {
        for light in filled(&vec![full; (size.0 * size.1) as usize], size, full) {
            assert!(light.iter().all(|channel| (channel - 1.0).abs() < 1e-3), "{light:?}");
        }
    }
}

#[test]
fn light_that_cannot_be_fills_nothing_with_nonsense() {
    // One channel says nothing, as with a broken file, and one holds more than it can.
    let photo = vec![[1.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0; 3], [1.0, 1.0, 0.0]];
    let most = 5.0;
    for light in filled(&photo, (2, 2), [1.0; 3]) {
        assert!(light.iter().all(|channel| (0.0..=most).contains(channel)), "{light:?}");
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    adjustments: Value,
    masks: Value,
    /// Places in the picture and their colours in it.
    pixels: Vec<([usize; 2], [u8; 3])>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Examples {
    rendering: Value,
    /// The camera's picture, and the coded light of the sensor in its place.
    picture: Scene,
    sensor: Scene,
    cases: Vec<Case>,
}

/// A window in the evening as the sensor saw it, in two amounts of light by turns.
fn evening() -> Scene {
    let lit = |light: Rgb| {
        [1.0, 1.15].map(|more| [0, 1, 2].map(|channel| byte(coded((light[channel] * more).min(FULL[channel])))))
    };
    Scene {
        field: 6,
        width: 240,
        height: 160,
        areas: vec![
            area("sky", [0, 0, 240, 160], lit([0.35, 0.36, 0.5])),
            area("cloud", [140, 10, 80, 40], lit([0.8, 0.7, 0.75])),
            area("sun", [200, 60, 20, 20], lit(FULL)),
            area("house", [40, 50, 84, 80], lit([0.02, 0.018, 0.016])),
            area("window", [70, 76, 24, 20], lit([0.5, 0.3, 0.12])),
            area("face", [130, 90, 40, 40], lit([0.16, 0.09, 0.06])),
            area("meadow", [0, 132, 240, 28], lit([0.05, 0.08, 0.02])),
        ],
    }
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_other_light_makes() {
    let sensor = evening();
    let mut picture = sensor.clone();
    for color in picture.areas.iter_mut().flat_map(|area| &mut area.colors) {
        *color = shown(color.map(|code| uncoded(f64::from(code) / 255.0)), [0.0; 2]).map(byte);
    }
    let rendering = serde_json::to_value(fitted().0).expect("JSON");
    let full = (picture.width, picture.height);
    let gradient = json!({"from": [0.3, 0.1], "to": [0.6, 0.3]});
    let settings = [
        (json!({"temperature": 60}), json!([])),
        (json!({"temperature": -100, "tint": 20, "contrast": 15}), json!([])),
        (json!({"exposure": -2, "process": 2}), json!([])),
        (json!({"exposure": 0.7, "process": 2, "temperature": -40, "saturation": 20}), json!([])),
        (json!({"exposure": -1, "process": 2, "evenLight": 40, "clarity": 30, "dehaze": 25}), json!([])),
        (json!({}), json!([{"gradient": gradient, "adjustments": {"temperature": 50}}])),
        (
            json!({"exposure": 1, "process": 2, "temperature": 20}),
            json!([
                {"gradient": gradient, "adjustments": {"exposure": -2.5, "temperature": -20}},
                {"circle": {"centre": [0.6, 0.45], "radii": [0.2, 0.2], "feather": 50}, "adjustments": {"shadows": 40, "tint": -30}},
            ]),
        ),
    ];
    let pixels = picture.pixels();
    let codes: Vec<[u16; 3]> =
        sensor.pixels().as_chunks::<3>().0.iter().map(|code| code.map(|code| u16::from(code) * 257)).collect();
    let (mut light, mut detail) = (Survey::new(full, Space::Srgb), DetailSurvey::new(full, Space::Srgb));
    light.add_8(&pixels);
    detail.add_8(&pixels);
    let (light, detail) = (light.map(), detail.map());
    let maps = Maps { light: Some(&light), detail: Some(&detail), ..Maps::default() };
    let camera: Rendering = serde_json::from_value(rendering.clone()).expect("what was written");
    let cases = settings.into_iter().map(|(adjustments, masks)| {
        let own: Adjustments = serde_json::from_value(adjustments.clone()).expect("adjustments");
        let masked: Vec<Mask> = serde_json::from_value(masks.clone()).expect("masks");
        let develop = Develop::new(&beside_light(&own), None).expect("no look");
        let lut = Lut::new(&develop, Space::Srgb, Lut::SIZE);
        let relight = Relight::new(&camera, Space::Srgb, &own).map(|relight| relight.table(Lut::SIZE));
        let layers = MaskLayer::all(&masked, &own, None, Some(&camera), Space::Srgb, Lut::SIZE, full, &HashMap::new())
            .expect("no look");
        let mut drawn = pixels.clone();
        LocalLight::new(&own, Space::Srgb, &lut, &layers, maps, full)
            .relit(relight.as_ref())
            .relight_8(&mut drawn, &codes, 0);
        let places = picture.areas.iter().flat_map(|area| {
            let (column, row) = (area.left + area.width / 2, area.top + area.height / 2);
            [[column, row], [column + 6, row], [area.left, row]]
        });
        let pixels = places.map(|place| (place, at(&drawn, picture.width, place))).collect();
        Case { adjustments, masks, pixels }
    });
    let cases = cases.collect();
    let actual = Examples { rendering, picture, sensor, cases };
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let text: Vec<_> = actual.cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
        let [picture, sensor] =
            [&actual.picture, &actual.sensor].map(|scene| serde_json::to_string(scene).expect("JSON"));
        let head = format!("\"rendering\":{},\n\"picture\":{picture},\n\"sensor\":{sensor}", actual.rendering);
        std::fs::write(FILE, format!("{{{head},\n\"cases\":[\n{}\n]}}\n", text.join(",\n"))).expect("writable");
        return;
    }
    let expected: Examples =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("raw-cases.json")).expect("readable cases");
    assert_eq!(actual.cases.len(), expected.cases.len());
    for (actual, expected) in actual.cases.iter().zip(&expected.cases) {
        assert_eq!((&actual.adjustments, &actual.masks), (&expected.adjustments, &expected.masks));
        for ((place, found), (wanted_place, wanted)) in actual.pixels.iter().zip(&expected.pixels) {
            assert_eq!(place, wanted_place);
            let near = found.iter().zip(wanted).all(|(found, wanted)| found.abs_diff(*wanted) <= 1);
            assert!(near, "{} at {place:?}: {found:?} instead of {wanted:?}", actual.adjustments);
        }
    }
}
