use elea_color::{Subject, Surroundings, leave_light};
use elea_protocol::{Adjustments, MaskAdjustments, PhotoEdit};
use serde_json::{Value, json};

use super::*;
use crate::masks::MaskKind;
use crate::{Colour, Phrase, Stage, words_of};

/// Inputs with what comes of them, for every implementation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cases {
    laid: Vec<LaidCase>,
    starts: Vec<StartCase<Tones>>,
    subject_starts: Vec<StartCase<Compared>>,
    skies: Vec<PictureCase<Tones>>,
    subjects: Vec<PictureCase<Compared>>,
}

/// What `masks` become with the `next` improvement of `subject`, or why they cannot, and which one they have before.
#[derive(Serialize, Deserialize)]
struct LaidCase {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    raw: Option<u8>,
    masks: Vec<Mask>,
    subject: MaskSubject,
    next: Option<Chosen>,
    #[serde(default)]
    before: Option<Chosen>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Vec<Mask>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    full: Option<String>,
    /// What the history says of the step to the `result`.
    #[serde(default)]
    told: Vec<Told>,
}

/// What became of one in the history; without a `strength` it is gone.
#[derive(Serialize, Deserialize)]
struct Told {
    of: SubjectKind,
    improvement: Improvement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    strength: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Chosen {
    improvement: Improvement,
    strength: u8,
}

#[derive(Serialize, Deserialize)]
struct StartCase<T> {
    name: String,
    tones: T,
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

/// How light a subject is, and how light and how colourful what is around it.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Compared {
    lightness: f64,
    around: Option<Around>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Around {
    lightness: f64,
    chroma: f64,
}

/// A picture with a map of its sky or its subject, both row by row, and what is measured in it.
#[derive(Serialize, Deserialize)]
struct PictureCase<T> {
    name: String,
    size: (u32, u32),
    pixels: Vec<u8>,
    map: Map,
    #[serde(default = "Option::default")]
    tones: Option<T>,
    /// None where there are no tones.
    #[serde(default)]
    starts: BTreeMap<Improvement, Value>,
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

fn short(value: f64) -> f64 {
    (value * 1e7).round() / 1e7
}

impl From<SkyTones> for Tones {
    fn from(SkyTones { lightness, clouds, chroma, red, yellow, blue, warm, lost }: SkyTones) -> Self {
        let [lightness, clouds, chroma, red] = [lightness, clouds, chroma, red].map(short);
        let [yellow, blue, warm, lost] = [yellow, blue, warm, lost].map(short);
        Self { lightness, clouds, chroma, red, yellow, blue, warm, lost }
    }
}

impl From<Compared> for SubjectTones {
    fn from(Compared { lightness, around }: Compared) -> Self {
        Self { lightness, around: around.map(|Around { lightness, chroma }| Surroundings { lightness, chroma }) }
    }
}

impl From<SubjectTones> for Compared {
    fn from(SubjectTones { lightness, around }: SubjectTones) -> Self {
        let around = around.map(|around| Around { lightness: short(around.lightness), chroma: short(around.chroma) });
        Self { lightness: short(lightness), around }
    }
}

const CASES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/improvement-cases.json");

const ALL: [Improved; 2] = [Improved::Sky, Improved::Subject];

fn of(kind: SubjectKind) -> MaskSubject {
    MaskSubject { map: "5b".repeat(32), kind }
}

fn sky() -> MaskSubject {
    of(SubjectKind::Sky)
}

/// Something that `improved` stands for.
fn one_of(improved: Improved) -> MaskSubject {
    of(match improved {
        Improved::Sky => SubjectKind::Sky,
        Improved::Subject => SubjectKind::Everyone,
    })
}

fn values(starts: [(Improvement, Result<u8, Unsuited>); 3]) -> BTreeMap<Improvement, Value> {
    let value = |start: Result<u8, Unsuited>| start.map_or_else(|unsuited| json!(unsuited), |strength| json!(strength));
    starts.into_iter().map(|(improvement, start)| (improvement, value(start))).collect()
}

fn told(before: &[Mask], after: &[Mask], base: Base) -> Vec<Told> {
    let stage = |masks: &[Mask]| {
        Stage::new(PhotoEdit::none(), Colour::default().starting_from(base)).with_masks(masks.to_vec())
    };
    let subject_of = |kind| match kind {
        MaskKind::Sky => SubjectKind::Sky,
        MaskKind::Person => SubjectKind::Person,
        MaskKind::Everyone => SubjectKind::Everyone,
        _ => SubjectKind::Subject,
    };
    let words = words_of(&[stage(before), stage(after)], (3000, 2000)).swap_remove(1);
    let told = words.phrases.into_iter().filter_map(|phrase| match phrase {
        Phrase::Improved(kind, improvement, strength) => Some((kind, improvement, Some(strength))),
        Phrase::ImprovementRemoved(kind, improvement) => Some((kind, improvement, None)),
        _ => None,
    });
    told.map(|(kind, improvement, strength)| Told { of: subject_of(kind), improvement, strength }).collect()
}

fn worked_out(mut cases: Cases) -> Cases {
    for case in &mut cases.laid {
        let base = if case.raw.is_some() { Base::Light } else { Base::Picture };
        case.before = improvement_in(&case.masks, Improved::of(case.subject.kind), base)
            .map(|Laid { improvement, strength, .. }| Chosen { improvement, strength });
        let next = case.next.map(|next| (next.improvement, next.strength));
        (case.result, case.full) = match with_improvement(&case.masks, next, &case.subject, base) {
            Ok(masks) => (Some(masks), None),
            Err(full) => (None, Some(format!("{full:?}").to_lowercase())),
        };
        case.told = case.result.as_ref().map(|result| told(&case.masks, result, base)).unwrap_or_default();
    }
    for case in &mut cases.starts {
        case.starts = values(starts_on_sky(&case.tones.into()));
    }
    for case in &mut cases.subject_starts {
        case.starts = values(starts_on_subject(&case.tones.into()));
    }
    for case in &mut cases.skies {
        let map = Subject::new(case.map.size, case.map.cells.clone()).expect("a map");
        let tones = SkyTones::new(&case.pixels, case.size, &map);
        case.starts = tones.as_ref().map(|sky| values(starts_on_sky(sky))).unwrap_or_default();
        case.tones = tones.map(Tones::from);
    }
    for case in &mut cases.subjects {
        let map = Subject::new(case.map.size, case.map.cells.clone()).expect("a map");
        let tones = SubjectTones::new(&case.pixels, case.size, &map);
        case.starts = tones.as_ref().map(|subject| values(starts_on_subject(subject))).unwrap_or_default();
        case.tones = tones.map(Compared::from);
    }
    cases
}

const PARTS: [&str; 5] = ["laid", "starts", "subjectStarts", "skies", "subjects"];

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
        let worked = serde_json::to_value(worked).expect("written");
        let parts = PARTS.map(|part| format!("  \"{part}\": [\n{}\n  ]", lines(worked[part].clone())));
        std::fs::write(CASES, format!("{{\n{}\n}}\n", parts.join(",\n"))).expect("written");
        return;
    }
    let known: Value = serde_json::from_str(&text).expect("the cases are readable");
    let worked = serde_json::to_value(worked).expect("written");
    for part in PARTS {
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
    let all = json!({ "map": "5b".repeat(32), "kind": "everyone" });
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
        (
            Improvement::Brighter,
            json!([{ "subject": all, "adjustments": { "exposure": 0.85, "shadows": 17.0, "saturation": 6.8 } }]),
        ),
        (
            Improvement::StandOut,
            json!([
                { "subject": all, "adjustments": { "exposure": 0.51, "shadows": 10.2, "saturation": 5.1 } },
                {
                    "subject": all, "inverted": true, "brightness": { "low": 0.0, "high": 80.0 },
                    "adjustments": { "exposure": -1.06, "saturation": -28.05 }
                },
            ]),
        ),
        (
            Improvement::GreyAround,
            json!([{ "subject": all, "inverted": true, "adjustments": { "saturation": -85.0 } }]),
        ),
    ];
    assert_eq!(
        expected.each_ref().map(|(improvement, _)| *improvement).as_slice(),
        ALL.map(Improved::improvements).concat()
    );
    for (index, (improvement, masks)) in expected.into_iter().enumerate() {
        let subject = one_of(ALL[index / 3]);
        assert_eq!(serde_json::to_value(improvement.masks(85, &subject, Base::Picture)).expect("written"), masks);
    }
}

#[test]
fn every_improvement_is_told_at_every_strength() {
    assert_eq!(recipes().keys().copied().collect::<Vec<_>>(), ALL.map(Improved::improvements).concat());
    let kinds = [SubjectKind::Sky, SubjectKind::Subject, SubjectKind::Person, SubjectKind::Everyone];
    for (kind, base) in kinds.into_iter().flat_map(|kind| [(kind, Base::Picture), (kind, Base::Light)]) {
        let improved = Improved::of(kind);
        for improvement in improved.improvements() {
            for strength in 1..=100 {
                let masks = improvement.masks(strength, &of(kind), base);
                assert!(
                    !masks.is_empty()
                        && Mask::are_valid(&masks)
                        && masks.iter().all(|mask| !mask.adjustments.is_neutral())
                );
                let places = (0..masks.len()).collect();
                assert_eq!(
                    improvement_in(&masks, improved, base),
                    Some(Laid { improvement, strength, subject: of(kind), masks: places })
                );
                let other = if improved == Improved::Sky { Improved::Subject } else { Improved::Sky };
                assert_eq!(improvement_in(&masks, other, base), None);
            }
        }
    }
}

/// The closest to a wrong answer that there is: no slider moves by less.
#[test]
fn a_mask_that_was_changed_by_hand_is_one_like_all_others() {
    for (improved, improvement) in ALL.into_iter().flat_map(|one| one.improvements().map(|each| (one, each))) {
        let masks = improvement.masks(60, &one_of(improved), Base::Picture);
        for index in 0..masks.len() {
            for setting in MASK_SETTINGS {
                for more in [-0.01, 0.01] {
                    let mut changed = masks.clone();
                    *place_of(&mut changed[index].adjustments, setting).expect("masks have it") += more;
                    assert_eq!(improvement_in(&changed, improved, Base::Picture), None, "{improvement:?} {setting:?}");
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
    assert_eq!(improvement_in(masks, Improved::Sky, Base::Picture).map(|laid| laid.strength), Some(35));

    // In a photo that is warm itself the masks get other values for the same look, which are those of no strength.
    let mut edit = edit_from_light(30.0, evening);
    let before = acting(&edit);
    leave_light(&mut edit, None);
    for (now, before) in acting(&edit).iter().zip(before) {
        assert!((now - before).abs() < 1e-9);
    }
    let masks = edit.masks.as_deref().unwrap_or_default();
    assert_eq!(improvement_in(masks, Improved::Sky, Base::Picture), None);
    assert_eq!(with_improvement(masks, None, &sky(), Base::Picture).as_deref(), Ok(masks));
}

#[test]
fn nothing_else_of_a_mask_is_overlooked() {
    let [mask] = &Improvement::Bluer.masks(50, &sky(), Base::Picture)[..] else { panic!("one mask") };
    for other in [
        Mask { inverted: true, ..mask.clone() },
        Mask { color: None, ..mask.clone() },
        Mask { subject: Some(of(SubjectKind::Person)), ..mask.clone() },
        Mask { adjustments: MaskAdjustments::default(), ..mask.clone() },
        Mask { parts: vec![elea_protocol::MaskPart { subject: Some(sky()), ..Default::default() }], ..mask.clone() },
    ] {
        assert_eq!(improvement_in(&[other], Improved::Sky, Base::Picture), None);
    }
}

/// Somebody gets as much light as it takes to match what is around them, by the same rule however dark their skin is.
#[test]
fn how_strong_light_begins_depends_on_the_surroundings_alone() {
    let brighter = |lightness: f64, around: f64| {
        let around = Some(Surroundings { lightness: around, chroma: 0.05 });
        let [(Improvement::Brighter, start), ..] = starts_on_subject(&SubjectTones { lightness, around }) else {
            panic!("the first one")
        };
        start.expect("light suits everybody")
    };
    for [dark, light] in [[0.2, 0.4], [0.3, 0.6], [0.35, 0.5]] {
        for darker in [-0.3, 0.0, 0.1, 0.2, 0.25] {
            assert_eq!(brighter(dark, dark + darker), brighter(light, light + darker), "{dark} {light} {darker}");
        }
    }
    assert!(brighter(0.3, 0.3) < brighter(0.6, 0.85));
}

#[test]
fn an_improvement_is_for_whom_there_is_room() {
    let of = |map: &str, kind| MaskSubject { map: map.repeat(32), kind };
    let everyone = of("ee", SubjectKind::Everyone);
    let [one, other] = ["0a", "0b"].map(|map| of(map, SubjectKind::Person));
    let (thing, sky) = (of("5b", SubjectKind::Subject), sky());
    let all = [everyone.clone(), one.clone(), other.clone()];
    let by_hand = |subject: &MaskSubject| Mask { subject: Some(subject.clone()), ..Mask::default() };
    let whom = |masks: &[Mask], somebody| {
        let ForWhom { subject, free, is_full } = for_whom(masks, somebody, Base::Picture);
        (subject, free, is_full)
    };
    let known = Somebody { persons: Some(&all), ..Somebody::default() };
    let held = |held| Somebody { held: Some(held), ..known };

    assert_eq!(whom(&[], Somebody::default()), (None, vec![], false), "nobody was looked for yet");
    assert_eq!(whom(&[], known), (Some(everyone.clone()), vec![true; 3], false));
    assert_eq!(whom(&[], held(&other)).0.as_ref(), Some(&other));

    // The one that has it, and no other takes a place beside that.
    let mut masks = Improvement::StandOut.masks(60, &one, Base::Picture);
    masks.push(by_hand(&sky));
    assert_eq!(whom(&masks, held(&other)), (Some(one.clone()), vec![true; 3], false));

    let full = [by_hand(&sky), by_hand(&other)];
    assert_eq!(whom(&full, held(&one)), (Some(other.clone()), vec![false, false, true], true));
    assert_eq!(whom(&full, Somebody::default()).0.as_ref(), Some(&other), "masks tell where somebody is as well");
    let elsewhere = [by_hand(&sky), by_hand(&thing)];
    assert_eq!(whom(&elsewhere, held(&one)), (None, vec![false; 3], true));

    // What else the photo is of counts only once it is clear that nobody is there.
    let of_thing = |persons| Somebody { persons, held: None, subject: Some(&thing) };
    assert_eq!(whom(&[], of_thing(None)).0, None);
    assert_eq!(whom(&[], of_thing(Some(&[]))).0.as_ref(), Some(&thing));
    assert_eq!(whom(&elsewhere, of_thing(Some(&[]))).0.as_ref(), Some(&thing));
    assert_eq!(whom(&[by_hand(&sky), by_hand(&everyone)], of_thing(Some(&[]))).0, Some(everyone));
}
