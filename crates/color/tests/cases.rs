//! `cases.json` holds what the settings make of single colours, for the tests of every other implementation. It also
//! keeps the built-in looks as they are.

use std::sync::Arc;

use elea_color::{Cube, Develop, Lut, Space, built_in_looks};
use elea_protocol::Adjustments;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json");
/// How far another run may be off: far below what 8 bits can show.
const TOLERANCE: f64 = 1e-7;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    /// `srgb` or `displayP3`.
    space: String,
    adjustments: Value,
    /// The `.cube` file of the look, when it is an imported one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cube: Option<String>,
    /// Encoded colours of the space, 0 to 1, and what they become.
    colors: Vec<[[f64; 3]; 2]>,
    /// A channel and its place along a side of the table.
    shape: Vec<[f64; 2]>,
}

const COLORS: [[f64; 3]; 14] = [
    [0.0, 0.0, 0.0],
    [0.02, 0.02, 0.02],
    [0.5, 0.5, 0.5],
    [1.0, 1.0, 1.0],
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 1.0, 0.1],
    [0.85, 0.65, 0.55],
    [0.35, 0.22, 0.16],
    [0.45, 0.65, 0.9],
    [0.3, 0.45, 0.15],
    [0.1, 0.12, 0.2],
    [0.7, 0.2, 0.6],
];

fn settings() -> Vec<(String, Value, Option<String>)> {
    let named = |name: &str, value: Value| (name.to_owned(), value, None);
    let range = |hue: i32, saturation: i32, luminance: i32| json!({"hue": hue, "saturation": saturation, "luminance": luminance});
    let mut settings = vec![
        named("neutral", json!({})),
        named("brighter", json!({"exposure": 1.5})),
        named("darker", json!({"exposure": -2})),
        named("light", json!({"contrast": 40, "highlights": -60, "shadows": 60, "whites": 15, "blacks": -20})),
        named(
            "light the other way",
            json!({
                "contrast": -30, "highlights": 50, "shadows": -40, "whites": -25, "blacks": 35,
            }),
        ),
        named("white balance", json!({"temperature": 60, "tint": -25})),
        named("vibrance", json!({"vibrance": 70, "saturation": -20})),
        named("pale", json!({"vibrance": -60, "saturation": 30})),
        named(
            "curves",
            json!({"curves": {
                "master": [{"x": 0, "y": 12.5}, {"x": 64, "y": 50}, {"x": 190, "y": 215}, {"x": 255, "y": 250}],
                "red": [{"x": 0, "y": 0}, {"x": 128, "y": 140}, {"x": 255, "y": 255}],
                "blue": [{"x": 20, "y": 30}, {"x": 230, "y": 220}],
            }}),
        ),
        named(
            "ranges",
            json!({"ranges": {
                "red": range(-40, 20, 10), "orange": range(15, -20, 25), "yellow": range(-60, -30, 5),
                "green": range(70, -50, -20), "aqua": range(-100, 100, 0), "blue": range(35, 40, -45),
                "purple": range(100, 0, 100), "magenta": range(-20, -100, 0),
            }}),
        ),
        named(
            "grading",
            json!({"grading": {
                "shadows": {"hue": 215, "saturation": 40, "luminance": 20}, "midtones": {"hue": 95, "saturation": 15},
                "highlights": {"hue": 40, "saturation": 35, "luminance": -10}, "global": {"hue": 330, "saturation": 10},
                "balance": -30, "blending": 80,
            }}),
        ),
        (
            "an imported look".to_owned(),
            json!({"exposure": 0.3, "look": {"name": "Swap", "lut": "0".repeat(64), "strength": 65}}),
            Some("LUT_3D_SIZE 2\n0 0 .1\n0 1 0\n1 .2 0\n1 1 0\n0 0 1\n.1 1 1\n.9 0 1\n1 1 .9\n".to_owned()),
        ),
        (
            "an imported line".to_owned(),
            json!({"look": {"name": "Line", "lut": "0".repeat(64), "strength": 100}}),
            Some("LUT_1D_SIZE 3\nDOMAIN_MAX 1 1 0.9\n0.1 0 0\n0.5 0.6 0.4\n1 0.9 1.1\n".to_owned()),
        ),
    ];
    for stops in [-5.0, -1.5, -0.05, 0.05, 1.5, 5.0] {
        settings.push(named(&format!("exposure {stops} as in the camera"), json!({"exposure": stops, "process": 2})));
    }
    settings.push(named(
        "exposure as in the camera with more",
        json!({"exposure": -0.8, "process": 2, "temperature": 30, "highlights": -40, "contrast": 15, "vibrance": 20}),
    ));
    settings.extend(built_in_looks().keys().map(|name| named(name, json!({"look": {"name": name, "strength": 100}}))));
    settings
}

fn cases() -> Vec<Case> {
    let spaces = [("srgb", Space::Srgb), ("displayP3", Space::DisplayP3)];
    let mut cases = Vec::new();
    for (name, value, cube) in settings() {
        let adjustments: Adjustments = serde_json::from_value(value.clone()).expect("adjustments");
        assert!(adjustments.is_valid(), "{name}");
        let imported = cube.as_ref().map(|text| Arc::new(Cube::parse(text.as_bytes()).expect("a table").0));
        let develop = Develop::new(&adjustments, imported).expect("a known look");
        for (space_name, space) in spaces {
            let (function, lut) = (develop.in_space(space), Lut::new(&develop, space, 2));
            let shape = |channel: &f64| [*channel, rounded(lut.shape(*channel))];
            cases.push(Case {
                name: name.clone(),
                space: space_name.to_owned(),
                adjustments: value.clone(),
                cube: cube.clone(),
                colors: COLORS.iter().map(|color| [*color, function(*color).map(rounded)]).collect(),
                shape: [0.0, 0.03, 0.3, 0.77, 1.0].iter().map(shape).collect(),
            });
        }
    }
    cases
}

fn rounded(value: f64) -> f64 {
    (value * 1e9).round() / 1e9
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition, or to add a look. The cases of looks that are
/// released stay as they are.
#[test]
fn the_cases_are_what_the_settings_make() {
    let actual = cases();
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let text = actual.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect::<Vec<_>>();
        std::fs::write(FILE, format!("[\n{}\n]\n", text.join(",\n"))).expect("writable");
        return;
    }
    let expected: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("cases.json")).expect("readable cases");
    let names = |cases: &[Case]| cases.iter().map(|case| case.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&actual), names(&expected));
    for (actual, expected) in actual.iter().zip(&expected) {
        let numbers = |case: &Case| {
            let colors = case.colors.iter().flatten().flatten();
            colors.chain(case.shape.iter().flatten()).copied().collect::<Vec<_>>()
        };
        let (found, wanted) = (numbers(actual), numbers(expected));
        assert_eq!(found.len(), wanted.len(), "{}", actual.name);
        let near = found.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < TOLERANCE);
        assert!(near && actual.adjustments == expected.adjustments, "{}: {actual:?}", actual.name);
    }
}
