//! Texture, clarity, dehazing and vignettes. `detail-cases.json` holds what the settings make of a picture that is made
//! up of areas, for the tests of every other implementation.

use elea_color::{Corners, DetailMap, DetailSurvey, Develop, LocalLight, Lut, Maps, Needs, Space, Survey};
use elea_protocol::{Adjustments, Vignette};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::scene::{Area, Scene, area, at};

mod scene;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/detail-cases.json");

type Pixels = Vec<([usize; 2], [u8; 3])>;

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    adjustments: Value,
    /// Places in the picture and their colours in it.
    pixels: Pixels,
}

/// A vignette on a picture of one colour.
#[derive(Debug, Serialize, Deserialize)]
struct CornerCase {
    vignette: Value,
    width: u32,
    height: u32,
    color: [u8; 3],
    pixels: Pixels,
}

#[derive(Debug, Serialize, Deserialize)]
struct Cases {
    scene: Scene,
    details: Vec<Case>,
    vignettes: Vec<CornerCase>,
}

/// Two hills in the haze, people and a sign.
fn valley() -> Scene {
    Scene {
        field: 6,
        width: 960,
        height: 640,
        areas: vec![
            area("sky", [0, 0, 960, 640], [[190, 200, 212], [194, 204, 215]]),
            area("far hill", [500, 220, 460, 180], [[150, 160, 172], [162, 170, 181]]),
            area("near hill", [0, 260, 420, 140], [[44, 52, 40], [66, 74, 56]]),
            area("meadow", [0, 400, 960, 240], [[96, 120, 60], [124, 146, 82]]),
            area("light skin", [600, 440, 120, 140], [[222, 184, 158], [238, 204, 180]]),
            area("dark skin", [760, 440, 120, 140], [[78, 52, 42], [98, 68, 54]]),
            area("shade", [800, 520, 50, 40], [[38, 43, 42], [60, 67, 65]]),
            area("sign", [100, 460, 90, 90], [[8, 8, 8], [252, 252, 252]]),
        ],
    }
}

/// Two neighbours in the middle of each area and two at its edge.
fn places(scene: &Scene) -> Vec<[usize; 2]> {
    let places = |area: &Area| {
        let (column, row) = (area.left + area.width / 2, area.top + area.height / 2);
        [[column, row], [column + 6, row], [area.left + 1, row], [area.left + 7, row]]
    };
    scene.areas.iter().skip(1).flat_map(places).chain([[30, 30], [36, 30], [470, 300], [958, 210]]).collect()
}

fn settings() -> Vec<Value> {
    vec![
        json!({"texture": 100}),
        json!({"texture": -60}),
        json!({"clarity": 100}),
        json!({"clarity": -60}),
        json!({"dehaze": 80}),
        json!({"dehaze": -50}),
        json!({
            "texture": 40, "clarity": 60, "dehaze": 30, "evenLight": 50, "exposure": 0.6, "contrast": 20, "vibrance": 15,
        }),
    ]
}

fn vignettes() -> Vec<(Value, [u32; 2])> {
    vec![
        (json!({"amount": -100}), [300, 200]),
        (json!({"amount": 70, "midpoint": 20, "feather": 100}), [200, 300]),
        (json!({"amount": -60, "midpoint": 80, "feather": 0, "roundness": 100}), [320, 180]),
        (json!({"amount": -80, "midpoint": 10, "feather": 30, "roundness": -100}), [300, 200]),
        (json!({"amount": -50, "roundness": 40}), [1, 7]),
    ]
}

fn adjustments(value: &Value) -> Adjustments {
    let adjustments: Adjustments = serde_json::from_value(value.clone()).expect("adjustments");
    assert!(adjustments.is_valid());
    adjustments
}

fn table(adjustments: &Adjustments, space: Space) -> Lut {
    Lut::new(&Develop::new(adjustments, None).expect("no look"), space, Lut::SIZE)
}

fn map(pixels: &[u8], full: (u32, u32)) -> DetailMap {
    let mut survey = DetailSurvey::new(full, Space::Srgb);
    survey.add_8(pixels);
    survey.map()
}

fn drawn(pixels: &[u8], full: (u32, u32), settings: &Value) -> Vec<u8> {
    let settings = adjustments(settings);
    let mut light = Survey::new(full, Space::Srgb);
    light.add_8(pixels);
    let (light, detail) = (light.map(), map(pixels, full));
    let lut = table(&settings, Space::Srgb);
    let maps = Maps { light: Some(&light), detail: Some(&detail), ..Maps::default() };
    let mut pixels = pixels.to_vec();
    LocalLight::new(&settings, Space::Srgb, &lut, &[], maps, full).apply_8(&mut pixels, 0);
    pixels
}

/// A picture that is grey, as bright as `grey` says for each column and row.
fn greys(width: usize, height: usize, grey: impl Fn(usize, usize) -> u8) -> Vec<u8> {
    (0..width * height).flat_map(|index| [grey(index % width, index / width); 3]).collect()
}

fn near(a: &[u8], b: &[u8], most: u8) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= most)
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_the_settings_make() {
    let scene = valley();
    let full = (scene.width, scene.height);
    let (pixels, places) = (scene.pixels(), places(&scene));
    let cases = settings().into_iter().map(|adjustments| {
        let drawn = drawn(&pixels, full, &adjustments);
        Case { adjustments, pixels: places.iter().map(|place| (*place, at(&drawn, scene.width, *place))).collect() }
    });
    let vignettes = vignettes().into_iter().map(|(value, [width, height])| {
        let vignette: Vignette = serde_json::from_value(value.clone()).expect("a vignette");
        let color = [90, 140, 220];
        let mut drawn = color.repeat((width * height) as usize);
        Corners::new(&vignette, (width, height)).expect("an amount").apply_8(&mut drawn, 3, 0);
        let [right, below] = [width, height].map(|side| side as usize - 1);
        let pixels =
            [[0, 0], [right, 0], [right / 2, below / 2], [right / 2, 0], [0, below / 2], [right / 5, below / 5]]
                .map(|place| (place, at(&drawn, width, place)));
        CornerCase { vignette: value, width, height, color, pixels: pixels.to_vec() }
    });
    let actual = Cases { details: cases.collect(), vignettes: vignettes.collect(), scene };
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let lines = |cases: Vec<String>| cases.join(",\n");
        let text = format!(
            "{{\"scene\":{},\n\"details\":[\n{}\n],\n\"vignettes\":[\n{}\n]}}\n",
            serde_json::to_string(&actual.scene).expect("JSON"),
            lines(actual.details.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect()),
            lines(actual.vignettes.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect()),
        );
        std::fs::write(FILE, text).expect("writable");
        return;
    }
    let expected: Cases =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("detail-cases.json")).expect("readable cases");
    let same = |name: &Value, actual: &Pixels, expected: &Pixels| {
        assert_eq!(actual.len(), expected.len());
        for ((place, found), (wanted_place, wanted)) in actual.iter().zip(expected) {
            assert_eq!(place, wanted_place);
            // Another machine may round the last bit of a number the other way.
            assert!(near(found, wanted, 1), "{name} at {place:?}: {found:?} instead of {wanted:?}");
        }
    };
    assert_eq!(actual.details.len(), expected.details.len());
    for (actual, expected) in actual.details.iter().zip(&expected.details) {
        assert_eq!(actual.adjustments, expected.adjustments);
        same(&actual.adjustments, &actual.pixels, &expected.pixels);
    }
    assert_eq!(actual.vignettes.len(), expected.vignettes.len());
    for (actual, expected) in actual.vignettes.iter().zip(&expected.vignettes) {
        assert_eq!(actual.vignette, expected.vignette);
        same(&actual.vignette, &actual.pixels, &expected.pixels);
    }
}

#[test]
fn only_what_is_set_needs_a_map() {
    let needs = |value: Value| Needs::of(&adjustments(&value), &[]);
    assert!(needs(json!({"exposure": 1, "vignette": {"amount": -50}})).nothing());
    assert_eq!(needs(json!({"evenLight": 1})), Needs { light: true, ..needs(json!({})) });
    for name in ["texture", "clarity", "dehaze"] {
        assert_eq!(needs(json!({ name: -1 })), Needs { detail: true, ..needs(json!({})) });
    }
}

#[test]
fn each_slider_does_what_its_name_says() {
    let scene = valley();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    // How far two neighbours in an area are apart.
    let apart = |pixels: &[u8], place: [usize; 2]| {
        at(pixels, full.0, place)[1].abs_diff(at(pixels, full.0, [place[0] + 6, place[1]])[1])
    };
    let far = [730, 310];
    for name in ["texture", "clarity"] {
        let steps = [-100, -50, 0, 50, 100].map(|amount| apart(&drawn(&pixels, full, &json!({ name: amount })), far));
        assert!(steps.windows(2).all(|pair| pair[0] < pair[1]), "{name}: {steps:?}");
    }
    let haze = [-100, -50, 0, 50, 100].map(|amount| at(&drawn(&pixels, full, &json!({"dehaze": amount})), full.0, far));
    // The hill gets darker and its colours come out.
    assert!(haze[2..].windows(2).all(|pair| pair[1][0] < pair[0][0]), "{haze:?}");
    let sky = |amount: i32| at(&drawn(&pixels, full, &json!({"dehaze": amount})), full.0, [30, 30])[1];
    assert!(sky(100) - haze[4][1] > sky(0) - haze[2][1] + 15 && sky(-100) - haze[0][1] < sky(0) - haze[2][1]);
}

#[test]
fn every_way_of_reading_gets_the_same_picture() {
    let scene = valley();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let value = json!({"texture": 60, "clarity": 50, "dehaze": 70, "exposure": 0.4});
    let whole = drawn(&pixels, full, &value);

    let settings = adjustments(&value);
    for space in [Space::Srgb, Space::DisplayP3] {
        let lut = table(&settings, space);
        let mut survey = DetailSurvey::new(full, space);
        survey.add_8(&pixels);
        let at_once = survey.map();
        let mut survey = DetailSurvey::new(full, space);
        pixels.chunks(3 * 1001).for_each(|part| survey.add_8(part));
        let detail = survey.map();
        assert!(at_once == detail, "{space:?}");
        let light =
            LocalLight::new(&settings, space, &lut, &[], Maps { detail: Some(&detail), ..Maps::default() }, full);
        let mut parts = pixels.clone();
        for (index, part) in parts.chunks_mut(3 * 1001).enumerate() {
            light.apply_8(part, index * 1001);
        }
        assert_eq!(parts == whole, space == Space::Srgb);

        let wide = |pixels: &[u8]| -> Vec<u8> {
            pixels.iter().flat_map(|level| (u16::from(*level) * 257).to_ne_bytes()).collect()
        };
        let mut deep = wide(&pixels);
        let mut survey = DetailSurvey::new(full, space);
        survey.add_16(&deep);
        let detail = survey.map();
        LocalLight::new(&settings, space, &lut, &[], Maps { detail: Some(&detail), ..Maps::default() }, full)
            .apply_16(&mut deep, 0);
        assert!(near(&deep, &wide(&parts), 1));
    }
}

/// The scene three times as large, and photos of this and of its own size that are drawn by the map of the other.
#[test]
fn every_size_gets_the_same_picture() {
    let scene = valley();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let thrice = (3 * full.0, 3 * full.1);
    let large: Vec<u8> = (0..thrice.1 as usize)
        .flat_map(|row| (0..thrice.0 as usize).map(move |column| [column / 3, row / 3]))
        .flat_map(|place| at(&pixels, full.0, place))
        .collect();
    let detail = map(&large, thrice);
    for value in settings().iter().take(6) {
        let settings = adjustments(value);
        let lut = table(&settings, Space::Srgb);
        let draw = |pixels: &[u8], full: (u32, u32)| {
            let mut pixels = pixels.to_vec();
            let maps = Maps { detail: Some(&detail), ..Maps::default() };
            LocalLight::new(&settings, Space::Srgb, &lut, &[], maps, full).apply_8(&mut pixels, 0);
            pixels
        };
        let (small, large) = (draw(&pixels, full), draw(&large, thrice));
        let means = small.as_chunks::<3>().0.iter().enumerate().map(|(index, small)| {
            let (column, row) = (index % full.0 as usize, index / full.0 as usize);
            at(&large, thrice.0, [3 * column + 1, 3 * row + 1])[1].abs_diff(small[1])
        });
        let mut apart: Vec<u8> = means.collect();
        apart.sort_unstable();
        let nearly_all = apart[apart.len() / 100 * 99];
        assert!(nearly_all <= 6, "{value}: {nearly_all}");
    }
}

/// A dark hill before a bright sky, whose edge is in the middle.
#[test]
fn nothing_shines_around_an_edge() {
    const SIDE: usize = 1024;
    let hill = |column: usize| column >= SIDE / 2;
    let pixels = greys(SIDE, SIDE, |column, row| match (hill(column), (column / 8 + row / 8) % 2) {
        (true, 0) => 40,
        (true, _) => 60,
        (false, _) => 205,
    });
    let full = (1024, 1024);
    for value in [
        json!({"texture": 100}),
        json!({"texture": -100}),
        json!({"clarity": 100}),
        json!({"clarity": -100}),
        json!({"dehaze": 100}),
        json!({"dehaze": 80, "clarity": 60, "texture": 60}),
    ] {
        let drawn = drawn(&pixels, full, &value);
        let sky: Vec<u8> = (0..SIDE / 2).map(|column| at(&drawn, full.0, [column, 512])[1]).collect();
        let (least, most) = (sky.iter().min().expect("a sky"), sky.iter().max().expect("a sky"));
        assert!(most - least <= 10, "{value}: the sky goes from {least} to {most}");
        let steepest = sky.windows(2).map(|pair| pair[0].abs_diff(pair[1])).max().expect("a sky");
        assert!(steepest <= 3, "{value}: {steepest}");
    }
}

#[test]
fn a_smooth_sky_stays_smooth_without_its_haze() {
    // Two rows of each grey, as fine as 8 bits can be.
    let (width, height) = (640, 400);
    let pixels = greys(width, height, |_, row| u8::try_from(140 + row / 4).expect("a byte"));
    let drawn = drawn(&pixels, (640, 400), &json!({"dehaze": 80}));
    let line: Vec<u8> = (0..height).map(|row| at(&drawn, 640, [320, row])[1]).collect();
    assert!(line.windows(2).all(|pair| pair[1] + 1 >= pair[0] && pair[1] <= pair[0] + 3), "{line:?}");
}

#[test]
fn a_night_has_no_haze_and_nothing_drowns() {
    let night = greys(600, 400, |column, row| match (column / 5 + row / 5) % 2 {
        _ if column.abs_diff(300) < 8 && row.abs_diff(100) < 8 => 255,
        0 => 12,
        _ => 26,
    });
    let clear = drawn(&night, (600, 400), &json!({"dehaze": 100}));
    assert!(near(&night, &clear, 3));

    let scene = valley();
    let pixels = scene.pixels();
    let clear = drawn(&pixels, (scene.width, scene.height), &json!({"dehaze": 100}));
    let black = |pixels: &[u8]| pixels.iter().filter(|channel| **channel < 4).count();
    assert_eq!(black(&clear), black(&pixels));
}

#[test]
fn white_stays_white() {
    let white = vec![255; 3 * 300 * 200];
    for name in ["texture", "clarity", "dehaze"] {
        assert!(near(&drawn(&white, (300, 200), &json!({ name: 100 })), &white, 0), "{name}");
    }
}

/// The ten tones of the scale by Ellis Monk, <https://skintone.google>.
const TONES: [[u8; 3]; 10] = [
    [246, 237, 228],
    [243, 231, 219],
    [247, 234, 208],
    [234, 218, 186],
    [215, 189, 150],
    [160, 126, 86],
    [130, 92, 67],
    [96, 65, 52],
    [58, 49, 42],
    [41, 36, 32],
];

/// How much of each area of a photo, which are side by side on grey, looks like skin in a light of this colour.
fn skins(colors: &[[u8; 3]], light: [f64; 3]) -> Vec<f64> {
    let lit = |color: [u8; 3]| -> [u8; 3] {
        std::array::from_fn(|index| {
            let linear = (f64::from(color[index]) / 255.0).powf(2.2) * light[index];
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 1")]
            let level = (linear.min(1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            level
        })
    };
    let (side, count) = (100, colors.len());
    let width = side * count;
    let pixels: Vec<u8> = (0..width * 3 * side)
        .flat_map(|index| {
            let (column, row) = (index % width, index / width);
            lit(if row / side == 1 { colors[column / side] } else { [128; 3] })
        })
        .collect();
    let map = map(&pixels, (u32::try_from(width).expect("small"), u32::try_from(3 * side).expect("small")));
    let fine = map.fine();
    let across = fine.size.0;
    let middle = |index: usize| fine.cells[fine.size.1 / 2 * across + (2 * index + 1) * across / (2 * count)];
    (0..count).map(|index| f64::from(middle(index)[1]) / 255.0).collect()
}

#[test]
fn every_tone_of_skin_is_spared_in_every_light() {
    for light in [[1.0; 3], [1.25, 1.0, 0.62], [0.88, 1.0, 1.18]] {
        let skins = skins(&TONES, light);
        assert!(skins.iter().all(|part| *part >= 0.95), "{light:?}: {skins:.2?}");
    }
    // Dark skin in the evening sun, and flushed.
    let red = skins(&[[116, 60, 52], [96, 50, 44]], [1.0; 3]);
    assert!(red.iter().all(|part| *part >= 0.95), "{red:.2?}");
    let others = skins(&[[90, 122, 53], [127, 168, 216], [192, 32, 32], [58, 90, 106]], [1.0; 3]);
    assert!(others.iter().all(|part| *part < 0.05), "a meadow, a sky, red cloth and water: {others:.2?}");
}

/// A face in the shade of a hat, beside a grey wall, on a meadow.
#[test]
fn skin_that_the_shade_takes_the_colour_of_is_spared_too() {
    let skin = [[66, 51, 45], [84, 66, 58]];
    let scene = Scene {
        field: 5,
        width: 1000,
        height: 600,
        areas: vec![
            area("meadow", [0, 0, 1000, 600], [[96, 120, 60], [124, 146, 82]]),
            area("wall", [0, 0, 400, 600], [[120, 120, 120], [150, 150, 150]]),
            area("face", [600, 100, 300, 400], skin),
            area("eye", [650, 220, 60, 40], [[41, 42, 42], [55, 56, 56]]),
            area("cheek", [790, 300, 50, 80], [[42, 45, 46], [55, 58, 60]]),
        ],
    };
    let map = map(&scene.pixels(), (scene.width, scene.height));
    let (size, cells) = (map.fine().size, &map.fine().cells);
    let part =
        |[column, row]: [usize; 2]| f64::from(cells[row * size.1 / 600 * size.0 + column * size.0 / 1000][1]) / 255.0;
    let face = [[750, 200], [680, 240], [815, 340]].map(part);
    assert!(face.iter().all(|part| *part >= 0.95), "{face:.2?}");
    let [wall, meadow] = [[200, 300], [500, 300]].map(part);
    assert!(wall < 0.8 && meadow < 0.05, "{wall:.2} and {meadow:.2}");
}

#[test]
fn skin_gets_half_of_what_is_added_and_all_that_is_taken_away() {
    let tones = [[222, 184, 158], [98, 68, 54]];
    // Beside each a blue whose brightest channel is the same.
    for (tone, blue) in tones.into_iter().zip([[120, 150, 222], [40, 60, 98]]) {
        let darker = |color: [u8; 3]| color.map(|channel| channel - channel / 4);
        let scene = Scene {
            field: 5,
            width: 1000,
            height: 600,
            areas: vec![
                area("skin", [0, 0, 500, 600], [tone, darker(tone)]),
                area("blue", [500, 0, 500, 600], [blue, darker(blue)]),
            ],
        };
        let pixels = scene.pixels();
        let more = |value: Value, left: usize| {
            let drawn = drawn(&pixels, (1000, 600), &value);
            let apart = |pixels: &[u8]| {
                let [one, two] = [[left, 302], [left + 5, 302]].map(|place| f64::from(at(pixels, 1000, place)[1]));
                (one / two).ln().abs()
            };
            apart(&drawn) / apart(&pixels) - 1.0
        };
        for name in ["texture", "clarity"] {
            let gained = more(json!({ name: 100 }), 252) / more(json!({ name: 100 }), 752);
            assert!((0.35..0.7).contains(&gained), "{name} on {tone:?}: {gained}");
            let lost = more(json!({ name: -100 }), 252) / more(json!({ name: -100 }), 752);
            assert!((0.8..1.25).contains(&lost), "{name} on {tone:?}: {lost}");
        }
    }
}

#[test]
fn pictures_of_any_shape_can_be_drawn() {
    let all = json!({"texture": 100, "clarity": 100, "dehaze": 100, "evenLight": 100});
    for full in [(1, 1), (1, 300), (3000, 1), (5, 4)] {
        for level in [0, 255] {
            let pixels: Vec<u8> =
                (0..full.0 * full.1).flat_map(|index| [if index % 3 == 0 { level } else { 120 }; 3]).collect();
            assert_eq!(drawn(&pixels, full, &all).len(), pixels.len());
            let map = map(&pixels, full);
            assert!(map.cells().iter().flatten().chain([&map.haze().1]).all(|number| number.is_finite()), "{full:?}");
        }
    }
}

fn cornered(vignette: Vignette, full: (u32, u32)) -> Vec<u8> {
    let mut pixels = vec![200; 3 * (full.0 * full.1) as usize];
    if let Some(corners) = Corners::new(&vignette, full) {
        corners.apply_8(&mut pixels, 3, 0);
    }
    pixels
}

#[test]
fn a_vignette_changes_the_corners_and_not_the_middle() {
    let full = (300, 200);
    let vignette = |amount: f64| Vignette { amount, ..Vignette::default() };
    assert!(Corners::new(&vignette(0.0), full).is_none());
    let darker = cornered(vignette(-60.0), full);
    let level = |pixels: &[u8], place: [usize; 2]| at(pixels, full.0, place)[0];
    assert_eq!(level(&darker, [150, 100]), 200);
    assert!(level(&darker, [0, 0]) < 110);
    assert!(level(&cornered(vignette(60.0), full), [0, 0]) > 220);
    for [column, row] in [[0, 0], [20, 60], [110, 3]] {
        let same = [[299 - column, row], [column, 199 - row], [299 - column, 199 - row]];
        assert!(same.into_iter().all(|place| level(&darker, place) == level(&darker, [column, row])));
    }
    // From the middle of a side towards its corner it only gets darker.
    let edge: Vec<u8> = (0..150).rev().map(|column| level(&darker, [column, 0])).collect();
    assert!(edge.windows(2).all(|pair| pair[1] <= pair[0] && pair[0] - pair[1] <= 2), "{edge:?}");
}

#[test]
fn a_veil_over_a_picture_is_its_vignette() {
    let full = (300, 200);
    for amount in [-90.0, 60.0] {
        let vignette = Vignette { amount, midpoint: 30.0, ..Vignette::default() };
        let veil = Corners::new(&vignette, full).expect("an amount").veil();
        assert_eq!(veil.len(), 300 * 200);
        let goal = if amount < 0.0 { 0.0 } else { 255.0 };
        for (part, drawn) in veil.into_iter().zip(cornered(vignette, full).as_chunks::<3>().0) {
            let laid = 200.0 + (goal - 200.0) * f32::from(part) / 255.0;
            assert!((laid - f32::from(drawn[0])).abs() <= 1.0, "{amount}: {part} makes {laid}, not {drawn:?}");
        }
    }
}

#[test]
fn a_vignette_has_the_shape_it_is_given() {
    let full = (400, 200);
    let level = |vignette: Vignette, place: [usize; 2]| at(&cornered(vignette, full), full.0, place)[0];
    let dark = Vignette { amount: -100.0, ..Vignette::default() };
    // As far from the middle in the shape of the photo, and a circle reaches over its shorter side.
    assert!(level(dark, [200, 0]).abs_diff(level(dark, [0, 100])) <= 1);
    let circle = Vignette { roundness: 100.0, ..dark };
    assert!(level(circle, [200, 0]) > level(circle, [0, 100]) + 40);
    let rectangle = Vignette { roundness: -100.0, midpoint: 40.0, ..dark };
    assert!(level(rectangle, [200, 0]) < level(Vignette { midpoint: 40.0, ..dark }, [200, 0]));
    assert!(
        level(Vignette { midpoint: 100.0, ..dark }, [40, 20]) > level(Vignette { midpoint: 0.0, ..dark }, [40, 20])
    );
    // A hard edge changes nothing before it.
    let hard = Vignette { feather: 0.0, ..dark };
    assert_eq!(level(hard, [120, 60]), 200);
    assert!(level(dark, [120, 60]) < 200);
}

#[test]
fn a_vignette_is_the_same_whole_in_parts_and_in_other_formats() {
    let full = (300, 200);
    let vignette = Vignette { amount: -70.0, roundness: 30.0, ..Vignette::default() };
    let corners = Corners::new(&vignette, full).expect("an amount");
    let whole = cornered(vignette, full);
    let mut parts = vec![200; whole.len()];
    for (index, part) in parts.chunks_mut(3 * 1001).enumerate() {
        corners.apply_8(part, 3, index * 1001);
    }
    assert!(parts == whole, "in parts");
    let mut seen_through = [200, 200, 200, 90].repeat((full.0 * full.1) as usize);
    corners.apply_8(&mut seen_through, 4, 0);
    let mut deep = vec![200; 2 * whole.len()];
    corners.apply_16(&mut deep, 0);
    for ((one, other), deep) in
        whole.as_chunks::<3>().0.iter().zip(seen_through.as_chunks::<4>().0).zip(deep.as_chunks::<6>().0)
    {
        assert_eq!((&one[..], 90, one[1]), (&other[..3], other[3], deep[3]));
    }
}
