//! The temperatures of edits that start from the light on the sensor, and the way back to the picture. `base-cases.json`
//! holds what becomes of some, for the tests of every other implementation.

use elea_color::{Base, asks_for_light, leave_light};
use elea_protocol::{Adjustments, EditStyle, Mask, MaskAdjustments, PhotoEdit};
use serde::{Deserialize, Serialize};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/base-cases.json");

/// An edit that starts from the picture or the light, and the same as it looks from the other.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Case {
    edit: PhotoEdit,
    style: Option<EditStyle>,
    asks: bool,
    carried: PhotoEdit,
    carried_style: Option<EditStyle>,
}

fn warm(temperature: f64) -> Adjustments {
    Adjustments { temperature, contrast: 5.0, ..Adjustments::default() }
}

fn masked(temperature: f64) -> Mask {
    Mask {
        adjustments: MaskAdjustments { temperature, contrast: 9.0, ..MaskAdjustments::default() },
        ..Mask::default()
    }
}

fn from_light(adjustments: Adjustments, masks: &[f64]) -> PhotoEdit {
    let masks = Some(masks.iter().map(|&temperature| masked(temperature)).collect());
    PhotoEdit { raw: Some(1), adjustments, masks, ..PhotoEdit::none() }
}

fn acting(temperature: f64) -> f64 {
    Base::Light.acting(&warm(temperature)).temperature
}

fn close(one: f64, other: f64) -> bool {
    (one - other).abs() < 1e-9
}

#[test]
fn the_temperature_reaches_further_without_a_kink_and_leads_back() {
    let acting = |temperature: f64| {
        Base::Light.acting(&Adjustments { temperature, tint: 7.0, ..Adjustments::default() }).temperature
    };
    let mut last = [acting(-100.5), acting(-100.0)];
    for step in -199..=200 {
        let slider = f64::from(step) / 2.0;
        let now = acting(slider);
        assert!((Base::Light.slider(now) - slider).abs() < 1e-9, "{slider}: {now}");
        let [before, after] = [last[1] - last[0], now - last[1]];
        assert!(after >= 0.5 && (after - before).abs() < 0.01, "{slider}: a step of {before}, then of {after}");
        last = [last[1], now];
        if slider.abs() <= 25.0 {
            assert!((now - slider).abs() < 1e-12, "{slider} acts as {now}");
        }
        assert!((Base::Picture.slider(slider) - slider).abs() < 1e-12);
    }
    assert!((acting(100.0) - 180.0).abs() < 1e-9 && (acting(-100.0) + 180.0).abs() < 1e-9);
}

#[test]
fn an_edit_that_leaves_the_light_looks_as_it_did() {
    let mut edit = from_light(warm(60.0), &[-30.0, 0.0, 15.0]);
    leave_light(&mut edit, None);
    assert_eq!((edit.raw, edit.adjustments.contrast), (None, 5.0));
    assert!(close(edit.adjustments.temperature, acting(60.0)));
    let there = edit.masks().iter().map(|mask| mask.adjustments.on(&edit.adjustments).temperature);
    for (there, before) in there.zip([30.0, 60.0, 75.0]) {
        // As far as a picture goes.
        assert!(close(there, acting(before).min(100.0)), "{before}: {there}");
    }
    assert_eq!(edit.masks()[1].adjustments, masked(0.0).adjustments);

    let small = from_light(warm(-20.0), &[-5.0]);
    let mut left = small.clone();
    leave_light(&mut left, None);
    assert_eq!(left, PhotoEdit { raw: None, ..small }, "up to 25 both are the same");

    let picture = PhotoEdit { raw: None, ..from_light(warm(60.0), &[40.0]) };
    let mut left = picture.clone();
    leave_light(&mut left, None);
    assert_eq!(left, picture);
}

#[test]
fn a_temperature_beyond_those_of_a_picture_ends_there() {
    let mut edit = from_light(warm(-100.0), &[-40.0, 100.0]);
    leave_light(&mut edit, None);
    assert_eq!(edit.adjustments.temperature, -100.0);
    let masks: Vec<f64> = edit.masks().iter().map(|mask| mask.adjustments.temperature).collect();
    assert_eq!(masks, [0.0, 100.0]);
}

#[test]
fn a_style_leads_to_the_light_and_colour_as_it_did() {
    for strength in [0.0, 1.0, 30.0, 50.0, 80.0, 99.0, 100.0] {
        for [own, fitted] in [[0.0, 80.0], [100.0, -100.0], [-30.0, 60.0], [90.0, 100.0], [40.0, 40.0]] {
            let preset = warm(77.0);
            let mut style = EditStyle {
                strength,
                own: warm(own),
                fitted: warm(fitted),
                exact: false,
                ..EditStyle::exactly(preset.clone(), Some("Lamp".to_owned()), Adjustments::default())
            };
            let mut edit = from_light(style.result(), &[]);
            let before = edit.adjustments.temperature;
            leave_light(&mut edit, Some(&mut style));
            let at = format!("{own} to {fitted} at {strength}: {edit:?} {style:?}");
            assert!((edit.adjustments.temperature - acting(before).clamp(-100.0, 100.0)).abs() < 1e-6, "{at}");
            assert!((style.result().temperature - edit.adjustments.temperature).abs() < 1e-6, "{at}");
            assert!(style.is_valid(&edit.adjustments), "{at}");
            assert_eq!(style.adjustments, preset, "a preset is on the scale of pictures anyway");
        }
    }
}

#[test]
fn what_goes_to_the_light_comes_back_the_same() {
    let (mut settings, mut masks) = (warm(90.0), [masked(-50.0)]);
    let mut style = EditStyle { strength: 60.0, ..EditStyle::exactly(warm(90.0), None, warm(90.0)) };
    Base::Picture.carry(Base::Light, &mut settings, Some(&mut style), &mut masks);
    assert!(settings.temperature < 70.0 && close(acting(settings.temperature), 90.0));
    Base::Light.carry(Base::Picture, &mut settings, Some(&mut style), &mut masks);
    let there =
        [settings.temperature, masks[0].adjustments.temperature, style.own.temperature, style.fitted.temperature];
    assert!(there.into_iter().zip([90.0, -50.0, 90.0, 90.0]).all(|(there, before)| close(there, before)), "{there:?}");
}

#[test]
fn a_preset_does_to_the_light_what_it_does_to_a_picture() {
    for temperature in [-100.0, -20.0, 0.0, 70.0] {
        assert!(close(acting(Base::Light.laid(&warm(temperature)).temperature), temperature));
        assert_eq!(Base::Picture.laid(&warm(temperature)), warm(temperature));
    }
}

#[test]
fn other_light_is_asked_for_by_the_photo_its_masks_and_its_style() {
    let asks = |edit: &PhotoEdit, style: Option<&EditStyle>| asks_for_light(&edit.adjustments, style, edit.masks());
    let plain = || from_light(Adjustments { exposure: 1.0, ..warm(0.0) }, &[0.0]);
    assert!(!asks(&plain(), None));
    assert!(asks(&PhotoEdit { adjustments: warm(1.0), ..plain() }, None));
    assert!(asks(&PhotoEdit { masks: Some(vec![masked(-1.0)]), ..plain() }, None));
    let style = |own, fitted| EditStyle {
        strength: 0.0,
        own: warm(own),
        fitted: warm(fitted),
        ..EditStyle::exactly(Adjustments::default(), None, Adjustments::default())
    };
    assert!(!asks(&plain(), Some(&style(0.0, 0.0))));
    // It has none of its colour now, but may get it.
    assert!(asks(&plain(), Some(&style(0.0, 40.0))));
    assert!(asks(&plain(), Some(&style(40.0, 0.0))));
}

/// Run with `ELEA_UPDATE_COLOR_CASES=1` after a change to the definition.
#[test]
fn a_photo_starts_from_the_light_that_is_copied_to_it_unless_it_has_reasons_of_its_own() {
    let copied = |to: Base, other, masks: &[Mask], has_light| to.after_copy(other, masks, || Ok::<_, ()>(has_light));
    let (plain, warm) = (vec![masked(0.0)], vec![masked(0.0), masked(8.0)]);
    assert_eq!(copied(Base::Picture, Base::Light, &plain, true), Ok(Base::Light));
    assert_eq!(copied(Base::Picture, Base::Light, &plain, false), Ok(Base::Picture));
    assert_eq!(copied(Base::Picture, Base::Light, &warm, true), Ok(Base::Picture), "its masks look as they did");
    assert_eq!(copied(Base::Light, Base::Picture, &plain, true), Ok(Base::Light), "it stays with what it has");
    // Whether there is any is only asked where it matters.
    let unasked = || Err::<bool, _>(());
    assert_eq!(Base::Picture.after_copy(Base::Picture, &plain, unasked), Ok(Base::Picture));
    assert_eq!(Base::Light.after_copy(Base::Light, &warm, unasked), Ok(Base::Light));
    assert_eq!(Base::Picture.after_copy(Base::Light, &plain, unasked), Err(()));
}

#[test]
fn the_cases_are_what_becomes_of_edits() {
    let style = |strength, own, fitted| EditStyle {
        strength,
        own: warm(own),
        fitted: warm(fitted),
        exact: false,
        ..EditStyle::exactly(warm(77.0), Some("Lamp".to_owned()), Adjustments::default())
    };
    let from = |raw, temperature, masks: &[f64]| PhotoEdit { raw, ..from_light(warm(temperature), masks) };
    let styled = |raw, style: EditStyle| (PhotoEdit { raw, ..from_light(style.result(), &[]) }, Some(style));
    let edits = vec![
        (from(Some(1), 60.0, &[-30.0, 0.0, 15.0]), None),
        (from(Some(1), -100.0, &[-40.0, 100.0]), None),
        (from(Some(1), 20.0, &[]), None),
        (from(Some(1), 0.0, &[]), None),
        (from(None, 80.0, &[-90.0, 20.0]), None),
        (from(None, -35.0, &[]), None),
        styled(Some(1), style(30.0, 0.0, 80.0)),
        styled(Some(1), style(80.0, 100.0, -100.0)),
        styled(Some(1), style(0.0, 0.0, 90.0)),
        styled(None, style(50.0, -30.0, 60.0)),
        styled(None, style(100.0, 40.0, 100.0)),
    ];
    let round = |adjustments: &mut Adjustments| {
        adjustments.temperature = (adjustments.temperature * 1e9).round() / 1e9;
    };
    let actual = edits.into_iter().map(|(edit, style)| {
        let (mut carried, mut carried_style) = (edit.clone(), style.clone());
        let from = Base::of(&edit);
        let to = if from == Base::Light { Base::Picture } else { Base::Light };
        let masks = carried.masks.as_deref_mut().unwrap_or_default();
        from.carry(to, &mut carried.adjustments, carried_style.as_mut(), masks);
        for mask in masks {
            mask.adjustments.temperature = (mask.adjustments.temperature * 1e9).round() / 1e9;
        }
        round(&mut carried.adjustments);
        if let Some(EditStyle { own, fitted, .. }) = &mut carried_style {
            round(own);
            round(fitted);
        }
        carried.raw = (to == Base::Light).then_some(1);
        Case {
            asks: asks_for_light(&edit.adjustments, style.as_ref(), edit.masks()),
            edit,
            style,
            carried,
            carried_style,
        }
    });
    let actual: Vec<_> = actual.collect();
    if std::env::var_os("ELEA_UPDATE_COLOR_CASES").is_some() {
        let text = actual.iter().map(|case| serde_json::to_string(case).expect("JSON")).collect::<Vec<_>>();
        std::fs::write(FILE, format!("[\n{}\n]\n", text.join(",\n"))).expect("writable");
        return;
    }
    let expected: Vec<Case> =
        serde_json::from_str(&std::fs::read_to_string(FILE).expect("base-cases.json")).expect("readable cases");
    assert_eq!(actual, expected);
}
