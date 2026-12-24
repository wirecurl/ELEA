//! Light by place. `even-cases.json` holds what the settings make of a picture that is made up of areas, for the tests
//! of every other implementation.

use elea_color::{Develop, EvenLight, LightMap, Lut, Space, Survey};
use elea_protocol::Adjustments;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/even-cases.json");

/// The side of the fields. Finer ones would be one grey for the map and nothing to show.
const FIELD: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Scene {
    /// The side of the fields of the areas.
    field: usize,
    width: u32,
    height: u32,
    /// Each lies over those before it.
    areas: Vec<Area>,
}

/// A chequerboard with fields of [`FIELD`] pixels.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Area {
    name: String,
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    colors: [[u8; 3]; 2],
}

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    adjustments: Value,
    /// Places in the picture and their colours in it.
    pixels: Vec<([usize; 2], [u8; 3])>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Cases {
    scene: Scene,
    cases: Vec<Case>,
}

fn area(name: &str, [left, top, width, height]: [usize; 4], colors: [[u8; 3]; 2]) -> Area {
    Area { name: name.into(), left, top, width, height, colors }
}

/// A room with a window, before which someone stands with their back to the light.
fn room() -> Scene {
    Scene {
        field: FIELD,
        width: 480,
        height: 320,
        areas: vec![
            area("room", [0, 0, 480, 320], [[34, 30, 26], [66, 58, 50]]),
            area("sky", [220, 20, 240, 220], [[214, 226, 244], [206, 219, 240]]),
            area("lamp", [40, 40, 40, 40], [[255, 255, 255], [255, 255, 255]]),
            area("outline", [330, 90, 70, 150], [[14, 14, 15], [15, 14, 14]]),
        ],
    }
}

impl Scene {
    fn color(&self, column: usize, row: usize) -> [u8; 3] {
        let within = |start: usize, length: usize, at: usize| (start..start + length).contains(&at);
        let area =
            self.areas.iter().rfind(|area| within(area.left, area.width, column) && within(area.top, area.height, row));
        area.map_or([0; 3], |area| area.colors[(column / FIELD + row / FIELD) % 2])
    }

    fn pixels(&self) -> Vec<u8> {
        (0..self.height as usize)
            .flat_map(|row| (0..self.width as usize).flat_map(move |column| self.color(column, row)))
            .collect()
    }

    /// Four neighbours in the middle of each area and at the edge of it, of each colour one.
    fn places(&self) -> Vec<[usize; 2]> {
        let places = |area: &Area| {
            let (column, row) = (area.left + area.width / 2, area.top + area.height / 2);
            [[column, row], [column + FIELD, row], [area.left + 1, row], [area.left + 1 + FIELD, row]]
        };
        // The middle of the room is behind the window.
        self.areas.iter().skip(1).flat_map(places).chain([[100, 280], [110, 280], [2, 2], [477, 160]]).collect()
    }
}

fn settings() -> Vec<Value> {
    vec![
        json!({"evenLight": 100}),
        json!({"evenLight": 40}),
        json!({"evenLight": 70, "exposure": 1.2, "contrast": 20, "vibrance": 25}),
        json!({"evenLight": 100, "exposure": -1.5}),
    ]
}

fn map(pixels: &[u8], full: (u32, u32)) -> LightMap {
    let mut survey = Survey::new(full, Space::Srgb);
    survey.add_8(pixels);
    survey.map()
}

fn table(adjustments: &Value) -> (Adjustments, Lut) {
    let adjustments: Adjustments = serde_json::from_value(adjustments.clone()).expect("adjustments");
    assert!(adjustments.is_valid());
    let develop = Develop::new(&adjustments, None).expect("no look");
    let lut = Lut::new(&develop, Space::Srgb, Lut::SIZE);
    (adjustments, lut)
}

fn drawn(pixels: &[u8], full: (u32, u32), adjustments: &Value) -> Vec<u8> {
    let (adjustments, lut) = table(adjustments);
    let map = map(pixels, full);
    let mut pixels = pixels.to_vec();
    EvenLight::new(&adjustments, Space::Srgb, &lut, &map, full).apply_8(&mut pixels, 0);
    pixels
}

fn at(pixels: &[u8], width: u32, [column, row]: [usize; 2]) -> [u8; 3] {
    pixels.as_chunks::<3>().0[row * width as usize + column]
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_the_settings_make() {
    let scene = room();
    let (pixels, places) = (scene.pixels(), scene.places());
    let cases = settings().into_iter().map(|adjustments| {
        let drawn = drawn(&pixels, (scene.width, scene.height), &adjustments);
        Case { adjustments, pixels: places.iter().map(|place| (*place, at(&drawn, scene.width, *place))).collect() }
    });
    let actual = Cases { cases: cases.collect(), scene };
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let cases = actual.cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect::<Vec<_>>();
        let scene = serde_json::to_string(&actual.scene).expect("JSON");
        let text = format!("{{\"scene\":{scene},\n\"cases\":[\n{}\n]}}\n", cases.join(",\n"));
        std::fs::write(FILE, text).expect("writable");
        return;
    }
    let expected: Cases =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("even-cases.json")).expect("readable cases");
    assert_eq!(actual.cases.len(), expected.cases.len());
    for (actual, expected) in actual.cases.iter().zip(&expected.cases) {
        assert_eq!(actual.adjustments, expected.adjustments);
        for ((place, found), (wanted_place, wanted)) in actual.pixels.iter().zip(&expected.pixels) {
            assert_eq!(place, wanted_place);
            // Another machine may round the last bit of a number the other way.
            let near = found.iter().zip(wanted).all(|(a, b)| a.abs_diff(*b) <= 1);
            assert!(near, "{} at {place:?}: {found:?} instead of {wanted:?}", actual.adjustments);
        }
    }
}

#[test]
fn dark_areas_gain_light_and_outlines_stay_black() {
    let scene = room();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let drawn = drawn(&pixels, full, &json!({"evenLight": 100}));
    let pair = |place: [usize; 2]| (at(&pixels, scene.width, place), at(&drawn, scene.width, place));

    let (before, after) = pair([100, 280]);
    assert!(after.iter().zip(before).all(|(after, before)| *after > before + 20), "the room: {before:?} {after:?}");
    let (before, after) = pair([260, 60]);
    assert!(after.iter().zip(before).all(|(after, before)| *after < before - 3), "the sky: {before:?} {after:?}");
    for place in [[365, 165], [365, 100], [332, 165], [398, 165]] {
        let (before, after) = pair(place);
        assert!(after.iter().zip(before).all(|(after, before)| after.abs_diff(before) <= 6), "{before:?} {after:?}");
    }
    assert_eq!(pair([60, 60]).1, [255; 3], "white stays white");
}

#[test]
fn even_light_grows_with_its_slider_and_is_nothing_at_0() {
    let scene = room();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let light = |amount: i32| at(&drawn(&pixels, full, &json!({"evenLight": amount})), scene.width, [100, 280])[1];
    let steps: Vec<u8> = (0..=10).map(|step| light(step * 10)).collect();
    assert!(steps.windows(2).all(|pair| (1..=9).contains(&(pair[1] - pair[0]))), "{steps:?}");
    let same = drawn(&pixels, full, &json!({}));
    assert!(same.iter().zip(&pixels).all(|(a, b)| a.abs_diff(*b) <= 1));
}

#[test]
fn every_size_and_every_way_of_reading_gets_the_same_light() {
    let scene = room();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let settings = json!({"evenLight": 100, "exposure": 0.4});
    let whole = drawn(&pixels, full, &settings);

    let (adjustments, lut) = table(&settings);
    let mut survey = Survey::new(full, Space::Srgb);
    pixels.chunks(3 * 1001).for_each(|part| survey.add_8(part));
    let in_parts = survey.map();
    assert_eq!(in_parts, map(&pixels, full));
    let light = EvenLight::new(&adjustments, Space::Srgb, &lut, &in_parts, full);
    let mut parts = pixels.clone();
    for (index, part) in parts.chunks_mut(3 * 1001).enumerate() {
        light.apply_8(part, index * 1001);
    }
    assert_eq!(parts, whole);

    let wide = |pixels: &[u8]| -> Vec<u8> {
        pixels.iter().flat_map(|level| (u16::from(*level) * 257).to_ne_bytes()).collect()
    };
    let mut deep = wide(&pixels);
    let mut survey = Survey::new(full, Space::Srgb);
    survey.add_16(&deep);
    EvenLight::new(&adjustments, Space::Srgb, &lut, &survey.map(), full).apply_16(&mut deep, 0);
    let near = |a: &[u8], b: &[u8]| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 1);
    assert!(near(&deep, &wide(&whole)));

    let twice = (2 * full.0, 2 * full.1);
    let large: Vec<u8> = (0..twice.1 as usize)
        .flat_map(|row| (0..twice.0 as usize).map(move |column| [column / 2, row / 2]))
        .flat_map(|place| at(&pixels, full.0, place))
        .collect();
    let large = drawn(&large, twice, &settings);
    for place in scene.places() {
        let (small, large) = (at(&whole, full.0, place), at(&large, twice.0, place.map(|at| at * 2)));
        assert!(small.iter().zip(large).all(|(a, b)| a.abs_diff(b) <= 2), "{place:?}: {small:?} {large:?}");
    }
}

#[test]
fn pictures_of_any_shape_can_be_drawn() {
    for full in [(1, 1), (1, 300), (3000, 1), (5, 4)] {
        let pixels: Vec<u8> =
            (0..full.0 * full.1).flat_map(|index| [if index % 3 == 0 { 20 } else { 200 }; 3]).collect();
        assert_eq!(drawn(&pixels, full, &json!({"evenLight": 100})).len(), pixels.len());
    }
}

#[test]
fn a_gradient_goes_on_without_a_turn() {
    // Black to white in columns, beside a pattern that gives the dark ones something to show.
    let grey = |index: usize| {
        let (row, column) = (index / 512, index % 512);
        u8::try_from(if row % 64 < 32 { column / 2 } else { column / 2 * (column / 32 % 2) }).expect("a byte")
    };
    let pixels: Vec<u8> = (0..512 * 512).flat_map(|index| [grey(index); 3]).collect();
    let drawn = drawn(&pixels, (512, 512), &json!({"evenLight": 100}));
    let line: Vec<u8> = (0..512).step_by(8).map(|column| at(&drawn, 512, [column, 208])[1]).collect();
    assert!(line.windows(2).all(|pair| pair[1] >= pair[0]), "{line:?}");
    assert!(line[8] > 45, "32 of 255 gains light: {line:?}");
}
