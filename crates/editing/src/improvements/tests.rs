use elea_color::{Subject, leave_light};
use elea_protocol::{Adjustments, MaskAdjustments, PhotoEdit};
use serde_json::{Value, json};

use super::*;

/// Inputs with what comes of them, for every implementation.
#[derive(Serialize, Deserialize)]
struct Cases {
    laid: Vec<LaidCase>,
    starts: Vec<StartCase>,
    skies: Vec<SkyCase>,
}

/// What `masks` become with the `next` improvement, or why they cannot, and which one they have before.
#[derive(Serialize, Deserialize)]
struct LaidCase {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw: Option<u8>,
    masks: Vec<Mask>,
    sky: MaskSubject,
    next: Option<Chosen>,
    #[serde(default)]
    before: Option<Chosen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Vec<Mask>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    full: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Chosen {
    improvement: Improvement,
    strength: u8,
}

#[derive(Serialize, Deserialize)]
struct StartCase {
    name: String,
    tones: Tones,
    #[serde(default)]
    starts: BTreeMap<Improvement, Value>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Tones {
    lightness: f64,
    clouds: f64,
    chroma: f64,
    red: f64,
    yellow: f64,
    blue: f64,
    warm: f64,
    lost: f64,
}

/// A picture with a map of its sky, both row by row, and what is measured in it.
#[derive(Serialize, Deserialize)]
struct SkyCase {
    name: String,
    size: (u32, u32),
    pixels: Vec<u8>,
    map: Map,
    #[serde(default)]
    tones: Option<Tones>,
}

#[derive(Serialize, Deserialize)]
struct Map {
    size: (u32, u32),
    cells: Vec<u8>,
}

impl From<Tones> for SkyTones {
    fn from(Tones { lightness, clouds, chroma, red, yellow, blue, warm, lost }: Tones) -> Self {
        Self { lightness, clouds, chroma, red, yellow, blue, warm, lost }
    }
}

impl From<SkyTones> for Tones {
    fn from(SkyTones { lightness, clouds, chroma, red, yellow, blue, warm, lost }: SkyTones) -> Self {
        let short = |value: f64| (value * 1e7).round() / 1e7;
        let [lightness, clouds, chroma, red] = [lightness, clouds, chroma, red].map(short);
        let [yellow, blue, warm, lost] = [yellow, blue, warm, lost].map(short);
        Self { lightness, clouds, chroma, red, yellow, blue, warm, lost }
    }
}

const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/improvement-cases.json");

fn sky() -> MaskSubject {
    MaskSubject { map: "5b".repeat(32), kind: SubjectKind::Sky }
}

fn worked_out(mut cases: Cases) -> Cases {
    for case in &mut cases.laid {
        let base = if case.raw.is_some() { Base::Light } else { Base::Picture };
        case.before = improvement_in(&case.masks, base)
            .map(|Laid { improvement, strength, .. }| Chosen { improvement, strength });
        let next = case.next.map(|next| (next.improvement, next.strength));
        (case.result, case.full) = match with_improvement(&case.masks, next, &case.sky, base) {
            Ok(masks) => (Some(masks), None),
            Err(full) => (None, Some(format!("{full:?}").to_lowercase())),
        };
    }
    for case in &mut cases.starts {
        let start = |improvement: Improvement| match improvement.start(&case.tones.into()) {
            Ok(strength) => json!(strength),
            Err(unsuited) => json!(unsuited),
        };
        case.starts = Improvement::ALL.into_iter().map(|improvement| (improvement, start(improvement))).collect();
    }
    for case in &mut cases.skies {
        let map = Subject::new(case.map.size, case.map.cells.clone()).expect("a map");
        case.tones = SkyTones::new(&case.pixels, case.size, &map).map(Tones::from);
    }
    cases
}

/// Run with `ELEA_UPDATE_IMPROVEMENT_CASES=1` after a change to the rules, or for a new case without its results.
#[test]
fn the_cases_hold() {
    let text = std::fs::read_to_string(CASES).expect("the cases");
    let worked = worked_out(serde_json::from_str(&text).expect("the cases are readable"));
    if std::env::var_os("ELEA_UPDATE_IMPROVEMENT_CASES").is_some() {
        let lines = |cases: Value| {
            let cases: Vec<_> = cases.as_array().expect("a list").iter().map(|case| format!("    {case}")).collect();
            cases.join(",\n")
        };
        let list = |cases: Result<Value, serde_json::Error>| lines(cases.expect("written"));
        let text = format!(
            "{{\n  \"laid\": [\n{}\n  ],\n  \"starts\": [\n{}\n  ],\n  \"skies\": [\n{}\n  ]\n}}\n",
            list(serde_json::to_value(&worked.laid)),
            list(serde_json::to_value(&worked.starts)),
            list(serde_json::to_value(&worked.skies)),
        );
        std::fs::write(CASES, text).expect("written");
        return;
    }
    let known: Value = serde_json::from_str(&text).expect("the cases are readable");
    let worked = serde_json::to_value(worked).expect("written");
    for part in ["laid", "starts", "skies"] {
        let (worked, known) = (worked[part].as_array().expect("a list"), known[part].as_array().expect("a list"));
        assert_eq!(worked.len(), known.len());
        for (worked, known) in worked.iter().zip(known) {
            assert_eq!(worked, known, "{}", known["name"]);
        }
    }
}

/// Photos have them, which would not be told any more.
#[test]
fn what_an_improvement_does_never_changes() {
    let blue = |tolerance: u8| json!({ "red": -5.0, "yellow": -20.0, "tolerance": f64::from(tolerance) });
    let subject = json!({ "map": "5b".repeat(32), "kind": "sky" });
    let mut others = blue(35);
    others["inverted"] = json!(true);
    let expected = [
        (
            Improvement::Bluer,
            json!([{
                "subject": subject, "color": blue(55),
                "adjustments": { "exposure": -0.85, "temperature": -23.8, "tint": -5.1, "saturation": 51.0, "dehaze": 25.5 }
            }]),
        ),
        (
            Improvement::Dramatic,
            json!([{
                "subject": subject, "brightness": { "low": 0.0, "high": 80.0 },
                "adjustments": { "exposure": -1.28, "contrast": 68.0, "saturation": 4.25, "clarity": 85.0, "dehaze": 63.75 }
            }]),
        ),
        (
            Improvement::Evening,
            json!([
                {
                    "subject": subject, "color": others,
                    "adjustments": { "exposure": -0.34, "temperature": 80.75, "tint": 28.9, "saturation": 34.0 }
                },
                {
                    "subject": subject, "inverted": true,
                    "adjustments": { "exposure": -0.21, "temperature": 30.6, "tint": 6.8 }
                },
            ]),
        ),
    ];
    assert_eq!(expected.len(), Improvement::ALL.len());
    for (improvement, masks) in expected {
        assert_eq!(serde_json::to_value(improvement.masks(85, &sky(), Base::Picture)).expect("written"), masks);
    }
}

#[test]
fn every_improvement_is_told_at_every_strength() {
    assert_eq!(recipes().keys().copied().collect::<Vec<_>>(), Improvement::ALL);
    for base in [Base::Picture, Base::Light] {
        for improvement in Improvement::ALL {
            for strength in 1..=100 {
                let masks = improvement.masks(strength, &sky(), base);
                assert!(
                    !masks.is_empty()
                        && Mask::are_valid(&masks)
                        && masks.iter().all(|mask| !mask.adjustments.is_neutral())
                );
                let places = (0..masks.len()).collect();
                assert_eq!(improvement_in(&masks, base), Some(Laid { improvement, strength, masks: places }));
            }
        }
    }
}

/// The closest to a wrong answer that there is: no slider moves by less.
#[test]
fn a_mask_that_was_changed_by_hand_is_one_like_all_others() {
    for improvement in Improvement::ALL {
        let masks = improvement.masks(60, &sky(), Base::Picture);
        for index in 0..masks.len() {
            for setting in MASK_SETTINGS {
                for more in [-0.01, 0.01] {
                    let mut changed = masks.clone();
                    *place_of(&mut changed[index].adjustments, setting).expect("masks have it") += more;
                    assert_eq!(improvement_in(&changed, Base::Picture), None, "{improvement:?} {setting:?}");
                }
            }
        }
    }
}

fn edit_from_light(temperature: f64, masks: Vec<Mask>) -> PhotoEdit {
    PhotoEdit {
        adjustments: Adjustments { temperature, ..Adjustments::default() },
        masks: Some(masks),
        raw: Some(1),
        ..serde_json::from_value(json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0,
            "crop": { "left": 0, "top": 0, "width": 1, "height": 1 }
        }))
        .expect("an edit")
    }
}

/// What the temperatures of masks are where all of them is, on the scale of a picture.
fn acting(edit: &PhotoEdit) -> Vec<f64> {
    let masks = edit.masks.as_deref().unwrap_or_default();
    masks.iter().map(|mask| Base::of(edit).acting(&mask.adjustments.on(&edit.adjustments)).temperature).collect()
}

/// Such as when the sensor data of a photo is not to be had any more.
#[test]
fn without_the_light_of_the_sensor_the_photo_looks_the_same_and_has_the_improvement_where_its_values_stay() {
    let evening = Improvement::Evening.masks(35, &sky(), Base::Light);
    let as_on_a_picture = Improvement::Evening.masks(35, &sky(), Base::Picture);
    assert_ne!(evening, as_on_a_picture);

    let mut edit = edit_from_light(0.0, evening.clone());
    let before = acting(&edit);
    leave_light(&mut edit, None);
    for (now, before) in acting(&edit).iter().zip(before) {
        assert!((now - before).abs() < 1e-9);
    }
    let masks = edit.masks.as_deref().unwrap_or_default();
    assert_eq!(improvement_in(masks, Base::Picture).map(|laid| laid.strength), Some(35));

    // In a photo that is warm itself the masks get other values for the same look, which are those of no strength.
    let mut edit = edit_from_light(30.0, evening);
    let before = acting(&edit);
    leave_light(&mut edit, None);
    for (now, before) in acting(&edit).iter().zip(before) {
        assert!((now - before).abs() < 1e-9);
    }
    let masks = edit.masks.as_deref().unwrap_or_default();
    assert_eq!(improvement_in(masks, Base::Picture), None);
    assert_eq!(with_improvement(masks, None, &sky(), Base::Picture).as_deref(), Ok(masks));
}

#[test]
fn nothing_else_of_a_mask_is_overlooked() {
    let [mask] = &Improvement::Bluer.masks(50, &sky(), Base::Picture)[..] else { panic!("one mask") };
    let person = MaskSubject { kind: SubjectKind::Person, ..sky() };
    for other in [
        Mask { inverted: true, ..mask.clone() },
        Mask { color: None, ..mask.clone() },
        Mask { subject: Some(person), ..mask.clone() },
        Mask { adjustments: MaskAdjustments::default(), ..mask.clone() },
        Mask { parts: vec![elea_protocol::MaskPart { subject: Some(sky()), ..Default::default() }], ..mask.clone() },
    ] {
        assert_eq!(improvement_in(&[other], Base::Picture), None);
    }
}
