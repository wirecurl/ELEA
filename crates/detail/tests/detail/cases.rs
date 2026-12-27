//! `cases.json` holds what amounts make of a picture that is made up of areas, for the tests of every other place that
//! draws them.

use elea_detail::{Amounts, Detail};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::scene::{Scene, area, at};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json");

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    sharpness: f64,
    radius: f64,
    protection: f64,
    noise: f64,
    color_noise: f64,
    /// How large the picture is beside its file.
    scale: f64,
    /// Places in the picture and their colours in it.
    pixels: Vec<([usize; 2], [u8; 3])>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Cases {
    scene: Scene,
    cases: Vec<Case>,
}

/// Fields of one pixel, which are noise where they are weak and structure where they are strong.
fn fields() -> Scene {
    Scene {
        field: 1,
        width: 120,
        height: 90,
        areas: vec![
            area("sky", [0, 0, 120, 30], [[120, 160, 208], [128, 168, 216]]),
            area("skin", [0, 30, 60, 60], [[205, 160, 136], [210, 165, 141]]),
            area("dark skin", [60, 30, 60, 60], [[70, 50, 42], [80, 59, 50]]),
            area("lash", [20, 45, 24, 1], [[40, 34, 34], [44, 36, 36]]),
            area("cloth", [30, 60, 60, 30], [[186, 70, 66], [120, 40, 38]]),
            area("specks", [70, 36, 24, 14], [[90, 50, 42], [58, 58, 50]]),
        ],
    }
}

fn case(name: &str, [sharpness, radius, protection, noise, color_noise]: [f64; 5], scale: f64) -> Case {
    Case { name: name.into(), sharpness, radius, protection, noise, color_noise, scale, pixels: Vec::new() }
}

fn settings() -> Vec<Case> {
    vec![
        case("sharper", [60.0, 1.0, 30.0, 0.0, 0.0], 1.0),
        case("sharper far around", [60.0, 3.0, 30.0, 0.0, 0.0], 1.0),
        case("much protected", [60.0, 1.0, 100.0, 0.0, 0.0], 1.0),
        case("less noise", [0.0, 1.0, 30.0, 55.0, 0.0], 1.0),
        case("less noise in the colour", [0.0, 1.0, 30.0, 0.0, 60.0], 1.0),
        case("all together", [60.0, 1.0, 30.0, 55.0, 60.0], 1.0),
        case("in a copy", [60.0, 1.0, 30.0, 55.0, 60.0], 0.4),
        case("as much as there is", [100.0, 3.0, 0.0, 100.0, 100.0], 1.0),
    ]
}

fn drawn(scene: &Scene, case: &Case) -> Vec<u8> {
    let Case { sharpness, radius, protection, noise, color_noise, .. } = *case;
    let amounts = Amounts { sharpness, radius, protection, noise, color_noise };
    let detail = Detail::new(&amounts, case.scale).expect("something to do");
    detail.draw(scene.pixels().as_chunks::<3>().0, scene.width as usize).into_flattened()
}

/// Places all over, and more of them where the areas meet.
fn places() -> impl Iterator<Item = [usize; 2]> {
    let rows = [0, 9, 28, 31, 44, 45, 46, 59, 61, 75, 89];
    let columns = [0, 13, 29, 31, 45, 58, 59, 60, 61, 77, 89, 91, 119];
    rows.into_iter().flat_map(move |row| columns.map(|column| [column, row]))
}

fn made() -> Cases {
    let scene = fields();
    let mut cases = settings();
    for case in &mut cases {
        let drawn = drawn(&scene, case);
        case.pixels = places().map(|place| (place, at(&drawn, scene.width, place))).collect();
    }
    Cases { scene, cases }
}

/// Run with `ELEA_UPDATE_DETAIL_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_amounts_make_of_the_picture() {
    let made = made();
    if std::env::var_os("ELEA_UPDATE_DETAIL_CASES").is_some() {
        let cases: Vec<_> = made.cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
        let scene = serde_json::to_string(&made.scene).expect("JSON");
        let text = format!("{{\"scene\":{scene},\n\"cases\":[\n{}\n]}}\n", cases.join(",\n"));
        std::fs::write(FILE, text).expect("a writable crate");
    }
    let kept: Cases = serde_json::from_str(&std::fs::read_to_string(FILE).expect("cases")).expect("cases");
    assert_eq!(json!(kept.scene), json!(made.scene));
    assert_eq!(kept.cases.len(), made.cases.len());
    for (kept, made) in kept.cases.iter().zip(&made.cases) {
        let settings = |case: &Case| Case { pixels: Vec::new(), ..case.clone() };
        assert_eq!(settings(kept), settings(made));
        assert_eq!(kept.pixels.len(), made.pixels.len(), "{}", kept.name);
        // Other processors round otherwise.
        for ((place, kept), (_, made)) in kept.pixels.iter().zip(&made.pixels) {
            assert!(
                kept.iter().zip(made).all(|(kept, made)| kept.abs_diff(*made) <= 1),
                "{place:?}: {made:?}, not {kept:?}"
            );
        }
    }
}

/// So that they would tell if one of the amounts, or the size, did not count.
#[test]
fn cases_differ_from_each_other_and_from_the_picture() {
    let Cases { scene, cases } = made();
    let pixels = scene.pixels();
    let before: Vec<_> = places().map(|place| (place, at(&pixels, scene.width, place))).collect();
    let all: Vec<_> = std::iter::once(&before).chain(cases.iter().map(|case| &case.pixels)).collect();
    for (index, one) in all.iter().enumerate() {
        for other in &all[..index] {
            let apart = one
                .iter()
                .zip(*other)
                .filter(|((_, one), (_, other))| one.iter().zip(other).any(|(one, other)| one.abs_diff(*other) > 1));
            assert!(apart.count() >= 10, "case {index}");
        }
    }
}
