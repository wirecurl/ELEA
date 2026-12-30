//! `cases.json` holds what spots and red eyes make of a picture that is made up of areas, for the tests of every other place that
//! draws them.

use elea_protocol::{RedEye, RetouchSpot};
use elea_retouch::{Area, Eye, Photo, Picture, Spot, are_valid_eyes, darken, to_redraw};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::made::healed;
use crate::scene::{Scene, area, at};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/cases.json");

#[derive(Debug, Serialize, Deserialize)]
struct Case {
    name: String,
    /// As in an edit.
    retouch: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    eyes: Vec<RedEye>,
    /// Places in the picture and their colours in it.
    pixels: Vec<([usize; 2], [u8; 3])>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Cases {
    scene: Scene,
    cases: Vec<Case>,
}

/// A face in front of a wall, with a cable across the sky.
fn street() -> Scene {
    Scene {
        field: 4,
        width: 600,
        height: 400,
        areas: vec![
            area("sky", [0, 0, 600, 160], [[120, 160, 208], [128, 166, 212]]),
            area("wall", [0, 160, 600, 240], [[150, 132, 112], [162, 142, 120]]),
            area("cable", [0, 78, 600, 4], [[24, 24, 26], [30, 30, 32]]),
            area("face", [200, 180, 180, 200], [[214, 170, 148], [222, 178, 156]]),
            area("eye", [230, 240, 32, 14], [[40, 44, 60], [236, 234, 230]]),
            area("stain", [300, 290, 44, 30], [[186, 70, 66], [194, 80, 74]]),
            area("mole", [250, 304, 6, 6], [[90, 58, 46], [96, 62, 50]]),
        ],
    }
}

fn settings() -> Vec<(&'static str, Value)> {
    let spot = |x: f64, y: f64, radius: f64, from: [f64; 2]| json!({ "radius": radius, "pieces": [{ "points": [[x, y]], "from": from }] });
    let mole = spot(0.4217, 0.5117, 0.0125, [0.03, 0.05]);
    let (left, right) = (spot(0.5117, 0.5083, 0.025, [0.0, -0.09]), spot(0.5617, 0.5083, 0.025, [0.0, 0.075]));
    let middle = spot(0.5367, 0.5083, 0.025, [-0.03, -0.085]);
    let cable = |from: [f64; 2]| {
        json!({ "radius": 0.012, "pieces": [
            { "points": [[0.0, 0.1333], [0.4, 0.1333]], "from": [0.0, -0.05] },
            { "points": [[0.4, 0.1333], [0.7, 0.1333], [1.0, 0.1333]], "from": from },
        ] })
    };
    vec![
        ("a spot", json!([mole])),
        ("three on one thing", json!([left, right, middle])),
        ("the last of them alone", json!([middle])),
        ("beside an eye", json!([spot(0.45, 0.42, 0.02, [0.06, 0.03])])),
        ("on an edge", json!([spot(0.3333, 0.5, 0.015, [0.0, 0.06])])),
        (
            "a copy",
            json!([{ "radius": 0.02, "copies": true, "pieces": [{ "points": [[0.4, 0.4]], "from": [0.3, -0.25] }] }]),
        ),
        ("a stroke of two pieces", json!([cable([0.0, 0.06])])),
        ("another patch for the second", json!([cable([-0.1, -0.06])])),
        ("one over another", json!([spot(0.5, 0.5, 0.03, [0.0, -0.1]), spot(0.52, 0.51, 0.02, [0.07, 0.02])])),
        ("in a corner", json!([spot(0.0, 0.0, 0.05, [0.12, 0.0]), spot(1.0, 0.6667, 0.05, [-0.2, 0.0])])),
    ]
}

/// The stain taken for a pupil: alone, with what a spot has left of it and with another over it.
fn eyes() -> Vec<(&'static str, Value, Vec<RedEye>)> {
    let eye = |x: f64, radius: f64| RedEye { at: [x, 0.5083], radius, least: 1.6 };
    let spot = json!({ "radius": 0.025, "pieces": [{ "points": [[0.5117, 0.5083]], "from": [0.0, -0.09] }] });
    vec![
        ("a red eye", json!([]), vec![eye(0.5367, 0.04)]),
        ("a red eye behind a spot", json!([spot]), vec![eye(0.5367, 0.04)]),
        ("two red eyes on one another", json!([]), vec![eye(0.52, 0.03), eye(0.55, 0.03)]),
    ]
}

fn spots(retouch: &Value) -> Vec<Spot> {
    let spots: Vec<RetouchSpot> = serde_json::from_value(retouch.clone()).expect("spots");
    spots.iter().map(Spot::from).collect()
}

/// The picture with these spots in 8 bits.
fn drawn(photo: &Picture, retouch: &Value, eyes: &[RedEye]) -> Vec<u8> {
    let byte = |value: u16| ((u32::from(value) + 128) / 257) as u8;
    let mut pixels = healed(photo, &spots(retouch));
    let eyes: Vec<Eye> = eyes.iter().map(Eye::from).collect();
    assert!(are_valid_eyes(&eyes, photo.size()));
    darken(&eyes, photo.size(), Area::whole(photo.size()), &mut pixels);
    pixels.into_iter().flat_map(|pixel| pixel.map(byte)).collect()
}

fn picture(scene: &Scene) -> Picture {
    Picture::of_bytes((scene.width, scene.height), 3, &scene.pixels()).expect("as many pixels as it says")
}

/// Places all over what spots and eyes change: in their middles, where they fade and right beside them.
fn places(photo: &Picture, spots: &[Spot], eyes: &[RedEye]) -> Vec<[usize; 2]> {
    let mut areas = to_redraw(&[], spots, photo.size());
    areas.extend(eyes.iter().map(|eye| Eye::from(eye).area(photo.size())));
    let places = areas.iter().flat_map(|area| {
        let along = |from: u32, to: u32, parts: u32| (1..parts).map(move |part| from + (to - from) * part / parts);
        let down = along(area.top, area.bottom, 5);
        down.flat_map(move |row| along(area.left, area.right, 6).map(move |column| [column as usize, row as usize]))
    });
    places.collect()
}

fn made() -> Cases {
    let scene = street();
    let photo = picture(&scene);
    let case = |(name, retouch, eyes): (&str, Value, Vec<RedEye>)| {
        let drawn = drawn(&photo, &retouch, &eyes);
        let places = places(&photo, &spots(&retouch), &eyes).into_iter();
        let pixels = places.map(|place| (place, at(&drawn, scene.width, place))).collect();
        Case { name: name.into(), retouch, eyes, pixels }
    };
    let retouched = settings().into_iter().map(|(name, retouch)| (name, retouch, Vec::new()));
    let cases = retouched.chain(eyes()).map(case).collect();
    Cases { scene, cases }
}

/// Run with `ELEA_UPDATE_RETOUCH_CASES=1` after a change to the definition.
#[test]
fn the_cases_are_what_spots_and_eyes_make_of_the_picture() {
    let made = made();
    if std::env::var_os("ELEA_UPDATE_RETOUCH_CASES").is_some() {
        let cases: Vec<_> = made.cases.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect();
        let scene = serde_json::to_string(&made.scene).expect("JSON");
        let text = format!("{{\"scene\":{scene},\n\"cases\":[\n{}\n]}}\n", cases.join(",\n"));
        std::fs::write(FILE, text).expect("a writable crate");
    }
    let kept: Cases = serde_json::from_str(&std::fs::read_to_string(FILE).expect("cases")).expect("cases");
    assert_eq!(json!(kept.scene), json!(made.scene));
    assert_eq!(kept.cases.len(), made.cases.len());
    for (kept, made) in kept.cases.iter().zip(&made.cases) {
        assert_eq!((&kept.name, &kept.retouch, &kept.eyes), (&made.name, &made.retouch, &made.eyes));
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

/// So that they would tell if a neighbour, another patch or the order did not count.
#[test]
fn cases_that_differ_in_one_thing_show_it() {
    let scene = street();
    let photo = picture(&scene);
    let of = |name: &str| {
        let case = settings().into_iter().find(|(other, _)| *other == name);
        drawn(&photo, &case.expect("a case").1, &[])
    };
    let middle = |name: &str| at(&of(name), scene.width, [322, 305])[1];
    let (among, alone) = (middle("three on one thing"), middle("the last of them alone"));
    assert!(among > 150 && alone < 120, "{among} and {alone}");
    assert_ne!(of("a stroke of two pieces"), of("another patch for the second"));
    let (_, mut turned) = settings().into_iter().find(|(name, _)| *name == "one over another").expect("a case");
    turned.as_array_mut().expect("spots").reverse();
    assert_ne!(drawn(&photo, &turned, &[]), of("one over another"));
}
