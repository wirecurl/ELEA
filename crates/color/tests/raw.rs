//! What the light on the sensor is good for, on a camera and photos made up here.

use elea_color::{
    Develop, FullMap, FullSurvey, Lut, MOST_LIGHT, Miss, RawDevelop, Rendering, Sample, Space, coded, uncoded,
};
use elea_protocol::{Adjustments, PROCESS};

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

fn developed(rendering: &Rendering, adjustments: &Adjustments, light: Rgb) -> Rgb {
    let develop = RawDevelop::new(rendering, Space::Srgb, adjustments, None).expect("no look");
    let function = develop.function();
    function(light.map(coded))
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
    for light in [[0.18; 3], [0.3, 0.2, 0.1], [0.05, 0.08, 0.1], [0.02, 0.01, 0.01], [0.5, 0.5, 0.45]] {
        let is = developed(&rendering, &Adjustments::default(), light);
        assert!(off(is, shown(light, [0.0; 2])) < 0.015, "{light:?}: {is:?} {:?}", shown(light, [0.0; 2]));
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
fn black_and_white_stay() {
    let (rendering, _) = fitted();
    for adjustments in [exposed(0.0), exposed(2.0), exposed(-2.0)] {
        let black = developed(&rendering, &adjustments, [0.0; 3]);
        assert!(off(black, [0.0; 3]) < 1e-6, "{adjustments:?}: {black:?}");
    }
    assert!(off(developed(&rendering, &exposed(0.0), [1.5; 3]), [1.0; 3]) < 1e-3);
}

#[test]
fn brighter_light_is_that_of_the_picture() {
    let (rendering, _) = fitted();
    for stops in [0.5, 1.0, 3.0] {
        let develop = Develop::new(&exposed(stops), None).expect("no look");
        for light in [[0.02, 0.01, 0.007], [0.3, 0.2, 0.1], [0.6, 0.6, 0.7]] {
            let picture = developed(&rendering, &Adjustments::default(), light);
            let is = developed(&rendering, &exposed(stops), light);
            assert!(off(is, develop.in_space(Space::Srgb)(picture)) < 1e-9);
        }
    }
}

#[test]
fn dark_skin_keeps_its_colour_when_it_gets_darker() {
    let (rendering, _) = fitted();
    for light in [[0.018, 0.008, 0.007], [0.039, 0.021, 0.013], [0.1, 0.06, 0.04]] {
        let before = developed(&rendering, &exposed(0.0), light).map(decoded);
        let after = developed(&rendering, &exposed(-1.0), light).map(decoded);
        let parts = [0, 1, 2].map(|channel| after[channel] / before[channel]);
        assert!(off(parts, [parts[1]; 3]) < 1e-6 && parts[1] >= 0.5 - 1e-9, "{light:?}: {parts:?}");
    }
}

#[test]
fn darker_light_gives_white_its_colour_back() {
    let (rendering, _) = fitted();
    let sun = [3.0, 1.8, 1.0];
    let [red, green, blue] = developed(&rendering, &exposed(0.0), sun);
    assert!(red > 0.99 && green > 0.99 && blue > 0.85, "{red} {green} {blue}");
    let [red, green, blue] = developed(&rendering, &exposed(-2.0), sun);
    assert!(red > green + 0.1 && green > blue + 0.1, "{red} {green} {blue}");
}

#[test]
fn light_never_jumps_nor_turns_around() {
    let (rendering, _) = fitted();
    for stops in [-3.0, -1.0, 0.0, 1.0] {
        for color in [[1.0; 3], [1.5, 1.0, 0.7], [0.7, 1.0, 1.4]] {
            let develop = RawDevelop::new(&rendering, Space::Srgb, &exposed(stops), None).expect("no look");
            let function = develop.function();
            let mut last = [0.0; 3];
            for step in 0..=1000 {
                let light = uncoded(f64::from(step) / 1000.0);
                let now = function(color.map(|channel| coded(channel * light)));
                assert!(off(now, last) < 0.02, "{stops} {color:?} at {light}: {last:?} {now:?}");
                let [before, after] = [last, now].map(|color| light_of(&[[0.2126, 0.7152, 0.0722]; 3], color)[0]);
                assert!(after > before - 1e-3, "{stops} {color:?} at {light}: {before} {after}");
                last = now;
            }
        }
    }
}

#[test]
fn a_table_of_it_is_as_good() {
    let (rendering, _) = fitted();
    for adjustments in [exposed(0.0), exposed(-2.0), Adjustments { temperature: 40.0, ..Adjustments::default() }] {
        let develop = RawDevelop::new(&rendering, Space::Srgb, &adjustments, None).expect("no look");
        let function = develop.function();
        let lut = Lut::of(&function, Lut::SIZE);
        let mut offs: Vec<f64> = places(2000)
            .iter()
            .map(|place| {
                let code = place.light.map(coded);
                off(lut.at(code.map(|channel| lut.shape(channel))), function(code))
            })
            .collect();
        offs.sort_by(f64::total_cmp);
        assert!(offs[1000] < 0.5 / 255.0 && offs[1980] < 3.0 / 255.0, "{} {}", offs[1000], offs[1980]);
    }
}

#[test]
fn white_balance_is_that_of_the_light() {
    let (rendering, _) = fitted();
    let warm = Adjustments { temperature: 30.0, ..Adjustments::default() };
    let cool = Adjustments { temperature: -30.0, ..Adjustments::default() };
    let grey = [0.18; 3];
    let [red, _, blue] = developed(&rendering, &warm, grey);
    assert!(red > blue + 0.05, "{red} {blue}");
    let [red, _, blue] = developed(&rendering, &cool, grey);
    assert!(blue > red + 0.05, "{red} {blue}");
    // What came out white still has the light to change.
    let [red, _, blue] = developed(&rendering, &Adjustments { exposure: -2.0, ..warm }, [1.2; 3]);
    assert!(red > blue + 0.05, "{red} {blue}");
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
