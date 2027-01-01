//! Masks. `mask-cases.json` holds what they make of a picture that is made up of areas, for the tests of every other
//! implementation.

use std::collections::HashMap;
use std::sync::Arc;

use elea_color::{
    BrightnessMap, BrightnessSurvey, DetailSurvey, Develop, LocalLight, Lut, Maps, MaskLayer, MissingSubject, Needs,
    NotDrawn, Space, Subject, SubjectMap, SubjectSurvey, Survey, TintMap, TintSurvey,
};
use elea_protocol::{Adjustments, Mask};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::scene::{Area, Scene, area, at};

mod scene;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/mask-cases.json");

type Pixels = Vec<([usize; 2], [u8; 3])>;

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    adjustments: Value,
    masks: Value,
    /// Places in the picture and their colours in it.
    pixels: Pixels,
}

/// A map of a subject that is made up of areas, each over those before it.
#[derive(Debug, Serialize, Deserialize)]
struct Found {
    width: u32,
    height: u32,
    /// Left, top, width, height and how much of the subject is there, 0 to 255.
    areas: Vec<[u32; 5]>,
}

impl Found {
    fn subject(&self) -> Subject {
        let within = |at: u32, from: u32, length: u32| (from..from + length).contains(&at);
        let cell = |index: u32| {
            let (column, row) = (index % self.width, index / self.width);
            let last = self
                .areas
                .iter()
                .rfind(|[left, top, width, height, _]| within(column, *left, *width) && within(row, *top, *height));
            u8::try_from(last.map_or(0, |[.., part]| *part)).expect("a byte")
        };
        let cells = (0..self.width * self.height).map(cell).collect();
        Subject::new((self.width, self.height), cells).expect("a map")
    }
}

/// The house, not quite where it is and with a soft edge, and a cloud that nobody is sure of.
fn found() -> Found {
    Found {
        width: 512,
        height: 341,
        areas: vec![
            [101, 110, 181, 173, 90],
            [103, 112, 177, 169, 255],
            [305, 30, 40, 40, 127],
            [345, 30, 40, 40, 128],
            [385, 30, 30, 40, 129],
        ],
    }
}

/// What is above the house and the meadow, with a soft edge that reaches into both, and less of it in the cloud.
fn sky() -> Found {
    Found {
        width: 512,
        height: 341,
        areas: vec![
            [0, 0, 512, 284, 110],
            [0, 0, 512, 280, 255],
            [300, 26, 126, 50, 170],
            [101, 109, 183, 232, 70],
            [104, 112, 177, 229, 0],
        ],
    }
}

/// The names of the maps of [`found`] and [`sky`].
fn names() -> [String; 2] {
    ["0a", "5b"].map(|name| name.repeat(32))
}

#[derive(Debug, Serialize, Deserialize)]
struct Cases {
    scene: Scene,
    subject: Found,
    masks: Vec<Case>,
    /// Those of a photo whose masks are of two subjects.
    sky: Found,
    skies: Vec<Case>,
}

/// A house in front of the evening sky, larger than a mask has cells.
fn evening() -> Scene {
    Scene {
        field: 6,
        width: 1200,
        height: 800,
        areas: vec![
            area("sky", [0, 0, 1200, 800], [[196, 178, 170], [204, 188, 182]]),
            area("cloud", [700, 60, 300, 120], [[238, 226, 214], [246, 236, 228]]),
            area("house", [240, 260, 420, 400], [[62, 54, 50], [78, 70, 64]]),
            area("window", [360, 380, 120, 100], [[232, 190, 110], [244, 208, 134]]),
            area("lamp", [820, 200, 12, 460], [[30, 30, 32], [38, 38, 40]]),
            area("meadow", [0, 660, 1200, 140], [[44, 58, 34], [62, 80, 48]]),
        ],
    }
}

/// Two neighbours in the middle of each area and two at its edge.
fn places(scene: &Scene) -> Vec<[usize; 2]> {
    let places = |area: &Area| {
        let (column, row) = (area.left + area.width / 2, area.top + area.height / 2);
        [[column, row], [column + 6, row], [area.left, row], [area.left + 7, row]]
    };
    let sky = [[30, 30], [560, 100], [239, 400], [232, 400], [661, 400], [819, 400], [833, 400], [1190, 500]];
    scene.areas.iter().skip(1).flat_map(places).chain(sky).collect()
}

fn gradient() -> Value {
    json!({"from": [0.4, 0.05], "to": [0.45, 0.4]})
}

fn circle() -> Value {
    json!({"centre": [0.4, 0.4], "radii": [0.3, 0.15], "angle": 30, "feather": 60})
}

/// Masks with a subject: alone and inverted, painted on, before and after other shapes, and several times in one mask.
fn of_subjects() -> Vec<(Value, Value)> {
    let subject = json!({"map": "0a".repeat(32)});
    let stroke = json!({"radius": 0.06, "softness": 60, "points": [[0.15, 0.35], [0.3, 0.35], [0.7, 0.1]]});
    let rubber = json!({"radius": 0.05, "softness": 80, "erases": true, "points": [[0.35, 0.3], [0.6, 0.45]]});
    let darker = json!({"exposure": -1.5, "temperature": 30});
    let of = |masks: Value| (json!({}), masks);
    vec![
        of(json!([{"subject": subject, "adjustments": darker}])),
        (
            json!({"clarity": 20, "evenLight": 30}),
            json!([{"subject": subject, "inverted": true, "adjustments": {"texture": 60, "exposure": 0.8, "dehaze": 30}}]),
        ),
        of(json!([{"subject": subject, "strokes": [&stroke, &rubber], "adjustments": darker}])),
        of(json!([{"strokes": [&stroke, &rubber], "parts": [{"subject": subject}], "adjustments": darker}])),
        of(
            json!([{"subject": subject, "inverted": true, "strokes": [&stroke], "parts": [{"strokes": [&stroke], "subtracts": true}], "adjustments": darker}]),
        ),
        of(json!([{"circle": circle(), "parts": [{"subject": subject, "subtracts": true}], "adjustments": darker}])),
        of(json!([{"circle": circle(), "parts": [{"subject": subject, "subtracts": true, "inverted": true}],
            "brightness": {"low": 0, "high": 60}, "adjustments": darker}])),
        of(json!([{"gradient": gradient(), "inverted": true, "parts": [{"subject": subject, "inverted": true}],
            "color": {"red": 1.6, "yellow": 10.4, "tolerance": 30, "inverted": true}, "adjustments": darker}])),
        of(json!([{"subject": subject, "parts": [{"subject": subject}], "adjustments": darker}])),
        of(json!([{"subject": subject, "parts": [{"subject": subject, "subtracts": true}], "adjustments": darker}])),
        of(
            json!([{"subject": subject, "parts": [{"circle": circle()}, {"subject": subject, "subtracts": true}], "adjustments": darker}]),
        ),
        of(json!([
            {"subject": subject, "adjustments": {"exposure": 1}},
            {"subject": subject, "inverted": true, "adjustments": {"exposure": -1, "saturation": -60}},
            {"gradient": gradient(), "adjustments": {"tint": 30}},
        ])),
    ]
}

fn settings() -> Vec<(Value, Value)> {
    let stroke = json!({"radius": 0.05, "softness": 40, "points": [[0.25, 0.3], [0.5, 0.45], [0.45, 0.5]]});
    let rubber = json!({"radius": 0.03, "softness": 100, "erases": true, "points": [[0.4, 0.35]]});
    vec![
        (json!({}), json!([{"gradient": gradient(), "adjustments": {"exposure": -1.5, "temperature": 30}}])),
        (json!({}), json!([{"circle": circle(), "adjustments": {"shadows": 80, "saturation": -60, "tint": 20}}])),
        (json!({}), json!([{"circle": circle(), "inverted": true, "adjustments": {"exposure": -1, "contrast": 40}}])),
        (
            json!({}),
            json!([{"gradient": gradient(), "brightness": {"low": 60, "high": 100}, "adjustments": {"exposure": -2}}]),
        ),
        (
            json!({}),
            json!([{"circle": circle(), "brightness": {"low": 0, "high": 35}, "adjustments": {"exposure": 1.5}}]),
        ),
        (
            json!({}),
            json!([{"strokes": [&stroke, &rubber], "adjustments": {"exposure": 1, "whites": 50, "blacks": -40}}]),
        ),
        (
            json!({"clarity": 20}),
            json!([{"circle": circle(), "adjustments": {"texture": -80, "clarity": 60, "dehaze": 50}}]),
        ),
        (
            json!({"look": {"name": "soft", "strength": 80}, "exposure": 0.4, "evenLight": 40, "vibrance": 25, "dehaze": 10}),
            json!([
                {"gradient": gradient(), "brightness": {"low": 50, "high": 90}, "adjustments": {"highlights": -70, "dehaze": 40}},
                {"circle": circle(), "adjustments": {"exposure": 1.2, "temperature": -40, "texture": 50}},
            ]),
        ),
        (
            json!({}),
            json!([{"circle": circle(), "color": {"red": 1.6, "yellow": 10.4, "tolerance": 30}, "adjustments": {"exposure": -1.5}}]),
        ),
        (
            json!({"clarity": 20}),
            json!([
                {"gradient": gradient(), "inverted": true, "color": {"red": -4.8, "yellow": 6.6, "tolerance": 0}, "adjustments": {"saturation": 80}},
                {"circle": circle(), "brightness": {"low": 30, "high": 100}, "color": {"red": 1.5, "yellow": 1.5, "tolerance": 60},
                    "adjustments": {"exposure": -1, "temperature": -30}},
            ]),
        ),
        (
            json!({}),
            json!([{"gradient": gradient(), "inverted": true, "parts": [
                {"circle": circle(), "inverted": true, "subtracts": true},
                {"circle": {"centre": [0.7, 0.12], "radii": [0.1, 0.1], "feather": 80}},
                {"strokes": [stroke, rubber], "subtracts": true},
            ], "adjustments": {"exposure": -1.5, "temperature": 30}}]),
        ),
        (
            json!({}),
            json!([
                {"circle": circle(), "inverted": true, "parts": [{"gradient": gradient()}, {"circle": circle(), "inverted": true}],
                    "brightness": {"low": 20, "high": 60, "inverted": true}, "adjustments": {"exposure": -1}},
                {"circle": circle(), "color": {"red": 1.6, "yellow": 10.4, "tolerance": 30, "inverted": true}, "adjustments": {"saturation": 60}},
            ]),
        ),
        (
            json!({"clarity": 20, "evenLight": 30}),
            json!([{"gradient": gradient(), "parts": [{"strokes": [stroke], "subtracts": true}],
                "brightness": {"low": 0, "high": 35, "inverted": true},
                "color": {"red": 1.5, "yellow": 1.5, "tolerance": 20, "inverted": true},
                "adjustments": {"texture": 60, "exposure": 0.8, "dehaze": 30}}]),
        ),
    ]
}

fn adjustments(value: &Value) -> Adjustments {
    let adjustments: Adjustments = serde_json::from_value(value.clone()).expect("adjustments");
    assert!(adjustments.is_valid());
    adjustments
}

fn masks(value: &Value) -> Vec<Mask> {
    let masks: Vec<Mask> = serde_json::from_value(value.clone()).expect("masks");
    assert!(masks.iter().all(Mask::is_valid), "{value}");
    masks
}

fn brightness(pixels: &[u8], full: (u32, u32)) -> BrightnessMap {
    let mut survey = BrightnessSurvey::new(full, Space::Srgb);
    survey.add_8(pixels);
    survey.map()
}

fn tints(pixels: &[u8], full: (u32, u32)) -> TintMap {
    let mut survey = TintSurvey::new(full, Space::Srgb);
    survey.add_8(pixels);
    survey.map()
}

/// Masks of two subjects: side by side, where both fade, all around them, with other shapes, and one of them twice.
fn of_two_subjects() -> Vec<(Value, Value)> {
    let [subject, sky] = names().map(|map| json!({"map": map}));
    let (darker, warmer) = (json!({"exposure": -1.5}), json!({"exposure": 0.6, "temperature": 40, "saturation": 30}));
    let line = json!({"radius": 0.08, "softness": 40, "points": [[0.1, 0.1], [0.65, 0.12], [0.5, 0.5]]});
    let of = |masks: Value| (json!({}), masks);
    vec![
        of(json!([{"subject": subject, "adjustments": warmer}, {"subject": sky, "adjustments": darker}])),
        of(json!([{"subject": sky, "adjustments": darker}, {"subject": subject, "adjustments": warmer}])),
        of(json!([
            {"subject": sky, "inverted": true, "adjustments": warmer},
            {"subject": subject, "inverted": true, "adjustments": darker},
        ])),
        of(json!([
            {"subject": sky, "strokes": [line], "parts": [{"circle": circle(), "subtracts": true}], "adjustments": darker},
            {"gradient": gradient(), "parts": [{"subject": subject, "subtracts": true, "inverted": true}],
                "adjustments": warmer},
            {"circle": circle(), "adjustments": {"tint": 30}},
            {"circle": circle(), "parts": [{"subject": sky}], "adjustments": {"exposure": 0.3}},
            {"subject": sky, "inverted": true, "adjustments": {"saturation": -40}},
        ])),
        (
            json!({"exposure": 0.2, "clarity": 20, "evenLight": 30}),
            json!([
                {"subject": sky, "brightness": {"low": 60, "high": 100}, "adjustments": {"dehaze": 40, "exposure": -0.5}},
                {"subject": subject, "color": {"red": 0, "yellow": 0, "tolerance": 40}, "adjustments": {"texture": 50}},
            ]),
        ),
    ]
}

fn subject_map(pixels: &[u8], full: (u32, u32), found: &Found) -> Arc<SubjectMap> {
    let mut survey = SubjectSurvey::new(full);
    // In pieces that end within a row.
    pixels.chunks(3 * 1000).for_each(|piece| survey.add_8(piece));
    Arc::new(survey.edges().map(&found.subject()))
}

/// Draws a picture with everything it may need. `draw` gets what changes the pixels.
fn with_masks(
    pixels: &[u8],
    full: (u32, u32),
    (settings, masked): (&Value, &Value),
    draw: impl FnOnce(&LocalLight<'_>),
) {
    let settings = adjustments(settings);
    let mut light = Survey::new(full, Space::Srgb);
    light.add_8(pixels);
    let mut detail = DetailSurvey::new(full, Space::Srgb);
    detail.add_8(pixels);
    let (light, detail, brightness) = (light.map(), detail.map(), brightness(pixels, full));
    let tints = tints(pixels, full);
    let maps = Maps { light: Some(&light), detail: Some(&detail), brightness: Some(&brightness), tints: Some(&tints) };
    let lut = Lut::new(&Develop::new(&settings, None).expect("a known look"), Space::Srgb, Lut::SIZE);
    let maps_of = [found(), sky()].map(|found| subject_map(pixels, full, &found));
    let subjects = names().into_iter().zip(maps_of).collect();
    let layers = MaskLayer::all(&masks(masked), &settings, None, None, Space::Srgb, Lut::SIZE, full, &subjects)
        .expect("a known look");
    draw(&LocalLight::new(&settings, Space::Srgb, &lut, &layers, maps, full));
}

fn drawn(pixels: &[u8], full: (u32, u32), settings: (&Value, &Value)) -> Vec<u8> {
    let mut drawn = pixels.to_vec();
    with_masks(pixels, full, settings, |local| local.apply_8(&mut drawn, 0));
    drawn
}

fn assert_near(actual: &[u8], expected: &[u8], most: u8, name: &str) {
    assert_eq!(actual.len(), expected.len());
    let far = actual.iter().zip(expected).position(|(a, b)| a.abs_diff(*b) > most);
    if let Some(at) = far {
        panic!("{name}: {} instead of {} at byte {at}", actual[at], expected[at]);
    }
}

/// A smaller picture with everything between black and white, for what holds for every colour.
fn colors() -> (Vec<u8>, (u32, u32)) {
    let pixels = (0..90u32).flat_map(|row| {
        (0..120u32).map(move |column| [column * 255 / 119, row * 255 / 89, (column * 7 + row * 13) % 256])
    });
    (pixels.flatten().map(|channel| u8::try_from(channel).expect("a byte")).collect(), (120, 90))
}

/// Covers all of any photo.
fn everywhere(adjustments: &Value) -> Value {
    json!({"gradient": {"from": [0, 2], "to": [0, 3]}, "adjustments": adjustments})
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_masks_make() {
    let scene = evening();
    let full = (scene.width, scene.height);
    let (pixels, places) = (scene.pixels(), places(&scene));
    let case = |(adjustments, masks): (Value, Value)| {
        let drawn = drawn(&pixels, full, (&adjustments, &masks));
        let pixels = places.iter().map(|place| (*place, at(&drawn, scene.width, *place))).collect();
        Case { adjustments, masks, pixels }
    };
    let cases = settings().into_iter().chain(of_subjects()).map(case).collect();
    let skies = of_two_subjects().into_iter().map(case).collect();
    let actual = Cases { masks: cases, subject: found(), sky: sky(), skies, scene };
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let lines = |cases: &[Case]| {
            let cases: Vec<_> = cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
            cases.join(",\n")
        };
        let scene = serde_json::to_string(&actual.scene).expect("JSON");
        let [subject, sky] = [&actual.subject, &actual.sky].map(|found| serde_json::to_string(found).expect("JSON"));
        let (cases, skies) = (lines(&actual.masks), lines(&actual.skies));
        std::fs::write(
            FILE,
            format!(
                "{{\"scene\":{scene},\n\"subject\":{subject},\n\"masks\":[\n{cases}\n],\n\"sky\":{sky},\n\"skies\":[\n{skies}\n]}}\n"
            ),
        )
        .expect("writable");
        return;
    }
    let expected: Cases =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("mask-cases.json")).expect("readable cases");
    assert_eq!((actual.masks.len(), actual.skies.len()), (expected.masks.len(), expected.skies.len()));
    let expected = expected.masks.iter().chain(&expected.skies);
    for (actual, expected) in actual.masks.iter().chain(&actual.skies).zip(expected) {
        assert_eq!((&actual.adjustments, &actual.masks), (&expected.adjustments, &expected.masks));
        assert_eq!(actual.pixels.len(), expected.pixels.len());
        for ((place, found), (wanted_place, wanted)) in actual.pixels.iter().zip(&expected.pixels) {
            assert_eq!(place, wanted_place);
            // Another machine may round the last bit of a number the other way.
            assert_near(found, wanted, 1, &format!("{} at {place:?}", actual.masks));
        }
    }
}

#[test]
fn a_mask_over_everything_does_what_the_settings_of_the_photo_do() {
    let (pixels, full) = colors();
    let photo =
        json!({"look": {"name": "soft", "strength": 70}, "exposure": 0.3, "evenLight": 30, "clarity": 10, "tint": 5});
    let more = [
        ("exposure", 1.2),
        ("exposure", -2.0),
        ("contrast", 40.0),
        ("highlights", -80.0),
        ("shadows", 70.0),
        ("whites", 30.0),
        ("blacks", -30.0),
        ("temperature", 45.0),
        ("tint", -35.0),
        ("saturation", -100.0),
        ("texture", 60.0),
        ("clarity", -50.0),
        ("dehaze", 45.0),
        ("dehaze", -45.0),
    ];
    for (name, amount) in more {
        let mut whole = photo.clone();
        whole[name] = json!(photo[name].as_f64().unwrap_or(0.0) + amount);
        let masked = drawn(&pixels, full, (&photo, &json!([everywhere(&json!({ name: amount }))])));
        assert_near(&masked, &drawn(&pixels, full, (&whole, &json!([]))), 1, name);
    }
}

#[test]
fn the_order_of_masks_does_not_matter() {
    let (pixels, full) = colors();
    let photo = json!({"evenLight": 40, "contrast": 20});
    let masks = [
        json!({"gradient": gradient(), "adjustments": {"exposure": -1.5, "dehaze": 40}}),
        json!({"circle": circle(), "brightness": {"low": 20, "high": 60}, "adjustments": {"exposure": 1, "tint": 40}}),
        json!({"circle": circle(), "inverted": true, "adjustments": {"saturation": -80, "clarity": 50}}),
    ];
    let [first, second, third] = masks.clone();
    let forwards = drawn(&pixels, full, (&photo, &json!(masks)));
    assert_near(&drawn(&pixels, full, (&photo, &json!([third, first, second]))), &forwards, 1, "turned");
}

#[test]
fn a_mask_changes_nothing_where_it_is_not() {
    let (pixels, full) = colors();
    let photo = json!({"exposure": 0.4, "clarity": 30, "evenLight": 20});
    let plain = drawn(&pixels, full, (&photo, &json!([])));
    let left = json!([{"gradient": {"from": [0.2, 0], "to": [0.4, 0]}, "adjustments": {"exposure": 2, "dehaze": 60}}]);
    let masked = drawn(&pixels, full, (&photo, &left));
    let halves = |pixels: &[u8]| -> [Vec<u8>; 2] {
        [0, 60].map(|from| pixels.chunks(360).flat_map(|row| row[from * 3..(from + 60) * 3].to_vec()).collect())
    };
    let ([before, untouched], [after, beyond]) = (halves(&plain), halves(&masked));
    assert_eq!(untouched, beyond);
    assert_ne!(before, after);
    let outside = json!([{"gradient": {"from": [-2, 0], "to": [-1, 0]}, "adjustments": {"exposure": 2}}]);
    assert_eq!(drawn(&pixels, full, (&photo, &outside)), plain);
}

#[test]
fn many_masks_together_stay_within_black_and_white() {
    let (pixels, full) = colors();
    let bright = json!({"exposure": 5, "whites": 100, "dehaze": 100, "texture": 100, "clarity": 100});
    let photo = drawn(&pixels, full, (&bright, &json!(vec![everywhere(&bright); 8])));
    // Black stays black and white white, so nothing went around the ends.
    assert_eq!((at(&photo, full.0, [0, 0])[0], at(&photo, full.0, [119, 89])[0]), (0, 255));
}

#[test]
fn a_photo_in_pieces_and_with_16_bits_looks_the_same() {
    let (pixels, full) = colors();
    let photo = json!({"evenLight": 30, "exposure": 0.2});
    let masks = json!([
        {"circle": circle(), "brightness": {"low": 30, "high": 100}, "adjustments": {"exposure": -1, "texture": 50}},
        {"circle": circle(), "color": {"red": 10, "yellow": 5, "tolerance": 80}, "adjustments": {"exposure": 1}},
        {"subject": {"map": "0a".repeat(32)}, "adjustments": {"exposure": -1}},
    ]);
    let whole = drawn(&pixels, full, (&photo, &masks));
    let mut pieces = pixels.clone();
    let mut wide: Vec<u8> = pixels.iter().flat_map(|channel| (u16::from(*channel) * 257).to_ne_bytes()).collect();
    with_masks(&pixels, full, (&photo, &masks), |local| {
        for (index, piece) in pieces.chunks_mut(77 * 3).enumerate() {
            local.apply_8(piece, index * 77);
        }
        local.apply_16(&mut wide, 0);
    });
    assert_eq!(pieces, whole);
    let narrow: Vec<u8> =
        wide.as_chunks::<2>().0.iter().map(|bytes| u16::from_ne_bytes(*bytes).to_be_bytes()[0]).collect();
    assert_near(&narrow, &whole, 1, "16 bits");
}

/// The hard edge between a dark house and the bright sky.
#[test]
fn a_brightness_range_ends_at_the_edges_of_the_photo() {
    let scene = evening();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let mut sky = everywhere(&json!({"exposure": -2}));
    sky["brightness"] = json!({"low": 65, "high": 100});
    let drawn = drawn(&pixels, full, (&json!({}), &json!([sky])));
    let red = |column: usize| (at(&pixels, full.0, [column, 330])[0], at(&drawn, full.0, [column, 330])[0]);
    for column in 200..240 {
        let (before, after) = red(column);
        assert!(after < before / 2 + 12, "sky at {column}: {before} to {after}");
    }
    for column in 240..280 {
        let (before, after) = red(column);
        let most = if column < 243 { 12 } else { 2 };
        assert!(after.abs_diff(before) <= most, "house at {column}: {before} to {after}");
    }
}

#[test]
fn a_mask_with_a_range_waits_for_the_map() {
    let (pixels, full) = colors();
    let (settings, mut mask) = (Adjustments::default(), everywhere(&json!({"exposure": 1})));
    let mut tinted = mask.clone();
    mask["brightness"] = json!({"low": 0, "high": 40});
    tinted["color"] = json!({"red": 0, "yellow": 0, "tolerance": 100});
    let layers =
        MaskLayer::all(&masks(&json!([mask, tinted])), &settings, None, None, Space::Srgb, 17, full, &HashMap::new())
            .expect("no look");
    let lut = Lut::new(&Develop::new(&settings, None).expect("no look"), Space::Srgb, 17);
    let mut drawn = pixels.clone();
    LocalLight::new(&settings, Space::Srgb, &lut, &layers, Maps::default(), full).apply_8(&mut drawn, 0);
    let mut plain = pixels;
    lut.apply_8(&mut plain);
    assert_near(&drawn, &plain, 1, "without a map");
}

#[test]
fn only_masks_that_change_something_need_a_map() {
    let needs = |more: Value| Needs::of(&Adjustments::default(), &masks(&json!([everywhere(&more)])));
    assert!(needs(json!({})).nothing());
    let plain = needs(json!({"exposure": 1}));
    assert_eq!(
        plain,
        Needs { light: false, detail: false, brightness: false, tints: false, subject: false, masks: true }
    );
    assert!(!plain.nothing());
    for name in ["texture", "clarity", "dehaze"] {
        assert_eq!(needs(json!({ name: -1 })), Needs { detail: true, ..plain });
    }
    let mut ranged = everywhere(&json!({"exposure": 1}));
    let mut tinted = ranged.clone();
    let mut cut = ranged.clone();
    cut["parts"] = json!([{"subject": {"map": "0a".repeat(32)}, "subtracts": true}]);
    assert_eq!(Needs::of(&Adjustments::default(), &masks(&json!([cut]))), Needs { subject: true, ..plain });
    ranged["brightness"] = json!({"low": 10, "high": 20});
    tinted["color"] = json!({"red": 10, "yellow": 20, "tolerance": 0});
    assert_eq!(Needs::of(&Adjustments::default(), &masks(&json!([tinted]))), Needs { tints: true, ..plain });
    assert_eq!(Needs::of(&Adjustments::default(), &masks(&json!([ranged]))), Needs { brightness: true, ..plain });
}

#[test]
fn a_mask_is_never_drawn_without_the_map_of_its_subject() {
    let [map, other] = names();
    let full = (60, 40);
    let drawn_with = |masks: &Value, subjects: &HashMap<String, Arc<SubjectMap>>| {
        MaskLayer::all(&self::masks(masks), &Adjustments::default(), None, None, Space::Srgb, 17, full, subjects)
            .map(|layers| layers.len())
    };
    let all = |masks: &Value| drawn_with(masks, &HashMap::new());
    for shapes in [
        json!({"subject": {"map": map}, "adjustments": {"exposure": 1}}),
        json!({"circle": circle(), "parts": [{"subject": {"map": map}}], "adjustments": {"exposure": 1}}),
    ] {
        assert_eq!(all(&json!([everywhere(&json!({"exposure": 1})), shapes])), Err(NotDrawn::Subject(MissingSubject)));
    }
    assert_eq!(all(&json!([{"subject": {"map": map}}])), Ok(0), "it changes nothing");

    let both = [&map, &other].map(|map| json!({"subject": {"map": map}, "adjustments": {"exposure": 1}}));
    let there = subject_map(&[90; 3 * 60 * 40], full, &found());
    for name in [&map, &other] {
        let one = HashMap::from([(name.clone(), Arc::clone(&there))]);
        assert_eq!(drawn_with(&json!(both), &one), Err(NotDrawn::Subject(MissingSubject)), "only {name} is there");
    }
    let two = HashMap::from([(map, Arc::clone(&there)), (other, there)]);
    assert_eq!(drawn_with(&json!(both), &two), Ok(2));
}

/// Whatever is between nothing and all of the subject: a mask that has it twice is not one of a fainter one.
#[test]
fn a_subject_is_the_same_wherever_a_mask_has_it() {
    let scene = evening();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let subject = json!({"map": "0a".repeat(32)});
    let drawn = |mut mask: Value| {
        mask["adjustments"] = json!({"exposure": -2});
        drawn(&pixels, full, (&json!({}), &json!([mask])))
    };
    let of = |inverted: bool, part: Value| drawn(json!({"subject": subject, "inverted": inverted, "parts": [part]}));
    let once = drawn(json!({"subject": subject}));
    let plain = self::drawn(&pixels, full, (&json!({}), &json!([])));
    assert_ne!(once, plain);
    assert_eq!(of(false, json!({"subject": subject})), once);
    assert_eq!(of(false, json!({"subject": subject, "subtracts": true, "inverted": true})), once);
    assert_eq!(of(false, json!({"subject": subject, "subtracts": true})), plain);
    let whole = drawn(json!({"gradient": {"from": [0, 2], "to": [0, 3]}}));
    assert_near(&of(true, json!({"subject": subject})), &whole, 1, "with all around it");
    let around = drawn(json!({"subject": subject, "inverted": true}));
    assert_near(
        &drawn(json!({"gradient": {"from": [0, 2], "to": [0, 3]}, "parts": [{"subject": subject, "subtracts": true}]})),
        &around,
        0,
        "all but it",
    );
}

/// Each mask does with another beside it what it does alone, whichever subject comes first.
#[test]
fn every_mask_is_of_its_own_subject() {
    let scene = evening();
    let full = (scene.width, scene.height);
    let pixels = scene.pixels();
    let drawn = |masks: &[&Value]| drawn(&pixels, full, (&json!({}), &json!(masks)));
    let [subject, sky] = names().map(|map| json!({"subject": {"map": map}, "adjustments": {"exposure": -1}}));
    let mut around = sky.clone();
    around["inverted"] = json!(true);
    let plain = drawn(&[]);
    for (one, other) in [(&subject, &sky), (&sky, &subject), (&around, &subject), (&around, &sky)] {
        let (first, second) = (drawn(&[one]), drawn(&[other]));
        assert!(first != second && first != plain && second != plain);
        for (at, both) in drawn(&[one, other]).into_iter().enumerate() {
            let [both, first, second, plain] = [both, first[at], second[at], plain[at]].map(i16::from);
            let expected = (first + second - plain).clamp(0, 255);
            assert!((both - expected).abs() <= 2, "{both} instead of {expected} at byte {at}");
        }
    }
}
