//! How the map of a subject is carried to the edges of a photo.

use std::sync::Arc;

use elea_color::{BrightnessSurvey, Coverage, Space, Subject, SubjectMap, SubjectSurvey, TintSurvey};
use elea_protocol::{BrightnessRange, BrushStroke, Mask, TintRange};
use serde_json::{Value, json};

const RED: [u8; 3] = [190, 60, 60];
const GREEN: [u8; 3] = [40, 130, 60];

/// A photo that has `color` at each column and row.
fn photo((width, height): (u32, u32), color: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
    let color = &color;
    (0..height).flat_map(|row| (0..width).flat_map(move |column| color(column, row))).collect()
}

/// A map with the subject left of a column, over so many of which it fades.
fn left_of(edge: u32, fading: u32) -> Subject {
    let cell = |column: u32| {
        let part = (f64::from(edge) - f64::from(column) - 0.5) / f64::from(fading) + 0.5;
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "0 to 255")]
        let part = (part.clamp(0.0, 1.0) * 255.0).round() as u8;
        part
    };
    Subject::new((512, 384), (0..384).flat_map(|_| (0..512).map(cell)).collect()).expect("a map")
}

fn map(subject: &Subject, full: (u32, u32), pixels: &[u8]) -> Arc<SubjectMap> {
    let mut survey = SubjectSurvey::new(full);
    survey.add_8(pixels);
    Arc::new(survey.edges().map(subject))
}

fn of_subject(more: Value) -> Mask {
    let mut mask = more;
    mask["subject"] = json!({ "map": "0a".repeat(32) });
    serde_json::from_value(mask).expect("a mask")
}

/// What is in the cells of a row in the middle, 0 to 255.
fn across(full: (u32, u32), pixels: &[u8], subject: &Subject) -> Vec<u8> {
    let map = map(subject, full, pixels);
    let coverage = Coverage::new(&of_subject(json!({})), full, Some(&map)).expect("its map");
    let (width, height) = coverage.size();
    coverage.cells()[height / 2 * width..][..width].to_vec()
}

#[test]
fn it_ends_at_the_edge_of_the_photo_in_every_size() {
    // Equally bright on both sides, with the edge between cells 511 and 512, two of which are one of the map.
    let row = |full: (u32, u32), edge: u32| {
        let pixels = photo(full, |column, _| if column < full.0 / 2 { RED } else { GREEN });
        across(full, &pixels, &left_of(edge, 4))
    };
    for full in [(4000, 3000), (2048, 1536), (1024, 768)] {
        let cells = row(full, 256);
        assert!(cells[..508].iter().all(|part| *part > 250) && cells[511] > 220, "{full:?}: {:?}", &cells[500..524]);
        assert!(cells[516..].iter().all(|part| *part < 5) && cells[512] < 35, "{full:?}: {:?}", &cells[500..524]);
        // Also where the map is wrong by two of its cells.
        for edge in [254, 258] {
            let cells = row(full, edge);
            assert!(cells[511] - cells[512] > 100, "{full:?} at {edge}: {:?}", &cells[500..524]);
        }
    }
}

#[test]
fn what_a_photo_shows_beside_the_edge_does_not_show_in_the_mask() {
    // A shining shoe on a pavement with joints.
    let full = (2048, 1536);
    let pixels = photo(full, |column, row| match (column < 1024, (column / 24 + row / 24) % 2 == 0) {
        (true, true) => [40, 36, 34],
        (true, false) => [120, 116, 112],
        (false, true) => [205, 190, 180],
        (false, false) => [170, 158, 150],
    });
    let cells = across(full, &pixels, &left_of(256, 3));
    let far = |cells: &[u8], of: u8| cells.iter().map(|part| part.abs_diff(of)).max();
    assert_eq!((far(&cells[..496], 255), far(&cells[528..], 0)), (Some(0), Some(0)));
    assert!(far(&cells[..510], 255) < Some(40) && far(&cells[514..], 0) < Some(40), "{:?}", &cells[496..528]);
}

#[test]
fn it_stays_where_it_is_under_a_photo_of_another_shape() {
    // How many cells across and down there is some of it in.
    let covered = |full: (u32, u32), subject: (u32, u32)| {
        let pixels = photo(full, |_, _| [128; 3]);
        let whole = Subject::new(subject, vec![255; (subject.0 * subject.1) as usize]).expect("a map");
        let coverage = Coverage::new(&of_subject(json!({})), full, Some(&map(&whole, full, &pixels))).expect("its map");
        let (width, cells) = (coverage.size().0, coverage.cells());
        let is_there = |part: &&u8| **part > 127;
        (cells[..width].iter().filter(is_there).count(), cells.iter().step_by(width).filter(is_there).count())
    };
    assert_eq!(covered((512, 1024), (256, 512)), (512, 1024));
    assert_eq!(covered((1024, 1024), (256, 512)), (512, 1024));
    assert_eq!(covered((1024, 700), (256, 512)), (512, 700));
    assert_eq!(covered((700, 1024), (512, 256)), (700, 512));
    // Rounding is no other shape.
    for width in [511, 512, 513] {
        assert_eq!(covered((width, 1024), (256, 512)), (width as usize, 1024));
    }
    assert_eq!(covered((1024, 1014), (512, 512)), (1024, 1014));
    assert_eq!(covered((1014, 1024), (512, 512)), (1014, 1024));
}

#[test]
fn a_brush_goes_over_it_and_ranges_narrow_it() {
    let full = (1000, 750);
    let pixels = photo(full, |column, _| if column < 500 { [200, 60, 60] } else { [40, 60, 130] });
    let map = map(&left_of(256, 4), full, &pixels);
    let new = |mask: &Mask| Coverage::new(mask, full, Some(&map)).expect("its map");
    let at = |coverage: &Coverage, column: usize, row: usize| coverage.cells()[row * 1000 + column];
    let stroke = |erases| BrushStroke { radius: 0.1, softness: 0.0, erases, points: vec![[0.5, 0.2]] };
    for inverted in [false, true] {
        let before = new(&of_subject(json!({ "inverted": inverted })));
        assert_eq!(before.subject(), Some(&map));
        for erases in [false, true] {
            let mut painted = of_subject(json!({ "inverted": inverted }));
            painted.strokes.push(stroke(erases));
            let (shown, drawn) = (before.with_stroke(&painted.strokes[0], inverted, full), new(&painted));
            assert!(shown.cells().iter().zip(drawn.cells().iter()).all(|(one, other)| one.abs_diff(*other) <= 1));
            let brush = if inverted == erases { 255 } else { 0 };
            assert_eq!([at(&drawn, 450, 200), at(&drawn, 550, 200)], [brush; 2]);
            let beside = if inverted { [0, 255] } else { [255, 0] };
            assert_eq!([at(&drawn, 450, 600), at(&drawn, 550, 600)], beside);
        }
    }

    let everywhere = new(&serde_json::from_value(json!({
        "subject": { "map": "0a".repeat(32) }, "parts": [{ "gradient": { "from": [0, 2], "to": [0, 3] } }],
    }))
    .expect("a mask"));
    assert!(everywhere.cells().iter().all(|part| *part == 255));
    let mut brightness = BrightnessSurvey::new(full, Space::Srgb);
    brightness.add_8(&pixels);
    let mut tints = TintSurvey::new(full, Space::Srgb);
    tints.add_8(&pixels);
    let bright = BrightnessRange { low: 45.0, high: 100.0, inverted: true };
    let left = new(&of_subject(json!({ "inverted": true }))).within(bright, &brightness.map());
    assert_eq!([at(&left, 100, 300), at(&left, 900, 300)], [0, 255]);
    let grey = TintRange { red: 0.0, yellow: 0.0, tolerance: 0.0, inverted: true };
    let left = new(&of_subject(json!({}))).tinted(grey, &tints.map());
    assert_eq!([at(&left, 100, 300), at(&left, 900, 300)], [255, 0]);
}

#[test]
fn only_a_map_is_taken_for_one() {
    let new = |size, count| Subject::new(size, vec![0; count]).is_some();
    assert!(new((1, 1), 1) && new((1024, 3), 3072));
    assert!(!new((0, 0), 0) && !new((0, 5), 0) && !new((1025, 1), 1025) && !new((3, 2), 5) && !new((3, 2), 7));
}

#[test]
fn the_smallest_photos_have_a_map() {
    for full in [(1, 1), (1, 7), (3, 2)] {
        let subject = Subject::new((512, 3), vec![200; 1536]).expect("a map");
        let mut survey = SubjectSurvey::new(full);
        survey.add_16(&vec![0x40; (full.0 * full.1 * 6) as usize]);
        let map = survey.edges().map(&subject);
        assert_eq!(map.size(), (full.0 as usize, full.1 as usize));
        assert!(map.texels().iter().flatten().all(|number| number.is_finite()));
    }
}

#[test]
fn a_graphics_card_gets_what_is_there_without_the_subject_and_with_all_of_it() {
    let full = (400, 300);
    let map = map(&left_of(256, 4), full, &photo(full, |_, _| GREEN));
    let coverage = |mask: &Mask| Coverage::new(mask, full, Some(&map)).expect("its map");
    let circle = json!({ "centre": [0.5, 0.375], "radii": [0.1, 0.1], "angle": 0.0, "feather": 50.0 });
    let round = coverage(&serde_json::from_value(json!({ "circle": circle })).expect("a mask"));
    let [none, all] = round.ends();
    assert!(none == all && none == &*round.cells() && none.contains(&255) && none.contains(&0));

    let is_all = |cells: &[u8], value: u8| cells.iter().all(|cell| *cell == value);
    for (inverted, ends) in [(false, [0, 255]), (true, [255, 0])] {
        let coverage = coverage(&of_subject(json!({ "inverted": inverted })));
        assert!(coverage.ends().into_iter().zip(ends).all(|(cells, value)| is_all(cells, value)), "{inverted}");
    }

    for inverted in [false, true] {
        let taken = json!({ "inverted": inverted, "parts": [{ "subtracts": true, "circle": circle }] });
        let coverage = coverage(&of_subject(taken));
        let [none, all] = coverage.ends();
        let (whole, nothing) = if inverted { (none, all) } else { (all, none) };
        assert!(is_all(nothing, 0) && whole.iter().zip(round.cells().iter()).all(|(cell, taken)| *cell == 255 - taken));
    }
}

#[test]
fn a_place_belongs_to_a_subject_as_its_cell_does() {
    // Two columns that go around something in the middle.
    let cells = vec![0, 0, 0, 0, 0, 200, 0, 200, 0, 200, 9, 200];
    let subject = Subject::new((4, 3), cells).expect("a map");
    assert_eq!((subject.size(), subject.cells()[5]), ((4, 3), 200));
    for (place, part) in [
        ([0.3, 0.3], 200),
        ([0.55, 0.6], 9),
        ([0.3, 0.1], 0),
        ([0.99, 0.74], 200),
        ([1.0, 0.5], 0),
        ([0.3, 0.75], 0),
        ([-0.01, 0.5], 0),
        ([0.3, f64::NAN], 0),
    ] {
        assert_eq!(subject.part_at(place), part, "{place:?}");
    }
    let middle = subject.middle().expect("somewhere");
    assert_eq!(subject.part_at(middle), 200, "on it and not in the gap: {middle:?}");
    assert_eq!(Subject::new((2, 1), vec![127, 0]).expect("a map").middle(), None, "nowhere for sure");
}
