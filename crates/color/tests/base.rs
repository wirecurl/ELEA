//! The temperatures of edits that start from the light on the sensor, and the way back to the picture.

use elea_color::{Base, asks_for_light, leave_light};
use elea_protocol::{Adjustments, EditStyle, Mask, MaskAdjustments, PhotoEdit};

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
    let plain = || from_light(Adjustments { exposure: 1.0, ..warm(0.0) }, &[0.0]);
    assert!(!asks_for_light(&plain(), None));
    assert!(asks_for_light(&PhotoEdit { adjustments: warm(1.0), ..plain() }, None));
    assert!(asks_for_light(&PhotoEdit { masks: Some(vec![masked(-1.0)]), ..plain() }, None));
    let style = |own, fitted| EditStyle {
        strength: 0.0,
        own: warm(own),
        fitted: warm(fitted),
        ..EditStyle::exactly(Adjustments::default(), None, Adjustments::default())
    };
    assert!(!asks_for_light(&plain(), Some(&style(0.0, 0.0))));
    // It has none of its colour now, but may get it.
    assert!(asks_for_light(&plain(), Some(&style(0.0, 40.0))));
    assert!(asks_for_light(&plain(), Some(&style(40.0, 0.0))));
}
