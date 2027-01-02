use std::ops::Deref;

use elea_library::{Improved, Improvement, PresetNote, PresetNoteKind, Unsuited};

use super::*;

/// As the sync has an edit with these settings beside a whole photo that lies as its file does.
fn edit(further: &Value, state: &str) -> Value {
    let mut settings = json!({
        "mirrored": false, "quarterTurns": 0, "straighten": 0,
        "crop": { "left": 0, "top": 0, "width": 1, "height": 1 },
    });
    for (name, field) in further.as_object().into_iter().flatten() {
        settings[name] = field.clone();
    }
    json!({ "settings": settings, "state": state, "rendering": null })
}

fn status(app: &App) -> EditStatus {
    app.engine.edit_status(only_photo(app)).expect("the status")
}

#[test]
fn a_photo_tells_how_far_its_edit_is() {
    let brighter = json!({ "adjustments": { "exposure": 1 } });
    assert_eq!(status(&refreshed(&with_photo())), EditStatus::None);
    assert_eq!(status(&refreshed(&with_edited(&edit(&brighter, "pending")))), EditStatus::Pending);
    assert_eq!(status(&refreshed(&with_edited(&edit(&brighter, "failed")))), EditStatus::Failed);
    let server = with_photo();
    let app = refreshed(&server);
    assert!(app.engine.edit_status(-1).is_err(), "there is no such photo");
}

#[test]
fn an_edit_goes_and_comes_back_whole_whatever_is_in_it() {
    let mask = json!({ "gradient": { "from": [2, 0], "to": [3, 0] }, "adjustments": { "exposure": 1 } });
    for further in [json!({ "adjustments": { "exposure": 1 } }), json!({ "masks": [mask] }), json!({ "lens": 3 })] {
        let server = with_edited(&edit(&further, "pending"));
        let app = refreshed(&server);
        let key = only_photo(&app);
        let shown = || app.engine.library.shown_state(key).expect("the edit");
        let before = shown();
        assert!(before.is_some());

        let reset = app.engine.reset_edits(vec![key]).expect("reset");
        assert_eq!((reset.count, status(&app)), (1, EditStatus::None), "{further}");
        let again = app.engine.reset_edits(vec![key]).expect("reset");
        assert_eq!(again, Edited { count: 0, undo: String::new() }, "there is nothing left to reset");

        app.engine.undo_edits(reset.undo).expect("undone");
        assert_eq!((status(&app), shown()), (EditStatus::Pending, before), "{further}");
    }
}

#[test]
fn what_is_no_undo_is_refused() {
    let server = with_photo();
    let app = refreshed(&server);
    assert!(app.engine.undo_edits("nothing of the kind".into()).is_err());
}

/// The server with one photo that has such an edit, and its file as a picture.
fn with_pictures(further: &Value) -> Server {
    let server = with_edited(&edit(further, "pending"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    server
}

fn answers_once(server: &Server, address: &str, answer: ResponseTemplate) {
    let once = Mock::given(method("GET")).and(path(address)).respond_with(answer);
    server.runtime.block_on(once.up_to_n_times(1).mount(&server.mock));
}

/// What the server says while it makes a picture.
fn making() -> ResponseTemplate {
    ResponseTemplate::new(409).set_body_json(json!({ "error": "not_ready", "message": "" }))
}

/// An editor that may ask the server, which has to be there as long.
struct Opened<'server> {
    editor: Arc<PhotoEditor>,
    server: PhantomData<&'server Server>,
}

impl Deref for Opened<'_> {
    type Target = PhotoEditor;

    fn deref(&self) -> &PhotoEditor {
        &self.editor
    }
}

fn opened<'server>(app: &App<'server>) -> Opened<'server> {
    match app.engine.open_editor(only_photo(app)).expect("an answer") {
        Opening::Ready { editor } => Opened { editor, server: app.server },
        instead => panic!("{instead:?}"),
    }
}

fn lock_in(app: &App) -> Option<EditLock> {
    match app.engine.open_editor(only_photo(app)).expect("an answer") {
        Opening::Ready { .. } => None,
        Opening::Locked { lock } => Some(lock),
        Opening::Making => panic!("nothing is made"),
    }
}

#[test]
fn a_photo_that_cannot_be_edited_here_says_why() {
    for (further, lock) in [
        // Another app made it from the sensor data of a file that is not there any more.
        (json!({ "raw": 1, "adjustments": { "temperature": 30 } }), EditLock::LightAway),
        (json!({ "adjustments": { "haze": 3 } }), EditLock::Later),
        (json!({ "adjustments": { "contrast": { "low": 5 } } }), EditLock::Later),
        // The server of the test has no table of it.
        (
            json!({ "adjustments": { "look": { "name": "Film", "lut": "0a".repeat(32), "strength": 100 } } }),
            EditLock::LookAway,
        ),
    ] {
        let server = with_pictures(&further);
        assert_eq!(lock_in(&refreshed(&server)), Some(lock), "{further}");
    }
}

#[test]
fn masks_are_drawn_with_the_light_and_colour_of_the_photo() {
    let circle = json!({ "centre": [0.5, 0.4], "radii": [0.2, 0.2], "angle": 0, "feather": 50 });
    let dark = json!({ "circle": circle, "adjustments": { "exposure": -1, "clarity": 20 },
        "brightness": { "low": 20, "high": 100 }, "color": { "red": 10, "yellow": 5, "tolerance": 50 } });
    let idle = json!({ "circle": circle, "adjustments": {} });
    let server = with_pictures(&json!({ "masks": [idle, dark], "adjustments": { "clarity": 30 } }));
    let editor = opened(&refreshed(&server));
    let layer = |is_fine| {
        let mut layers = editor.drawing(is_fine).development.masks;
        assert_eq!(layers.len(), 1, "one changes nothing");
        layers.remove(0)
    };
    let before = layer(false);
    assert_eq!(before.more, [0.0, 0.2, 0.0, -1.0]);
    assert_eq!(before.brightness, Some(BrightnessLeft { low: 0.2, high: 1.0, is_inverted: false }));
    assert!(before.tints.is_some_and(|tints| tints.rows.len() == 6 && !tints.is_inverted));
    let Cells { width, height, bytes } = before.cover.cells();
    assert_eq!(bytes.len(), (width * height * 2) as usize);
    assert!(bytes.contains(&0) && bytes.contains(&255) && bytes.as_chunks().0.iter().all(|[none, all]| none == all));
    assert!(before.subject.is_none());

    editor.set_amount(Amount::Exposure, 2.0);
    let after = layer(true);
    assert!(after.cover.is_same(&before.cover) && after.more == [0.0, 0.2, 0.0, -1.0] && after.table != before.table);
    assert!(editor.plain_drawing().development.masks.is_empty());
    editor.set_amount(Amount::Exposure, 0.0);
    editor.set_amount(Amount::Clarity, 0.0);
    assert!(editor.state().has_colour, "that of the mask");
    let [red, yellow] = <[Texels; 2]>::try_from(editor.negative().tints()).expect("two maps");
    assert_eq!((red.width, red.height), (yellow.width, yellow.height));
    assert_eq!(red.halves.len(), (red.width * red.height * 8) as usize);
}

/// The photo of 400 x 200 with such an edit, open.
/// For what asks the server for nothing.
fn opened_with(further: &Value) -> Arc<PhotoEditor> {
    opened(&refreshed(&with_pictures(further))).editor
}

fn shape_at(mask: u32, shape: u32) -> MaskPlace {
    MaskPlace { mask, shape }
}

/// That of its first shape.
fn circle_of(mask: &MaskState) -> Option<MaskCircle> {
    mask.shapes[0].circle
}

fn handle(editor: &PhotoEditor, index: u32, grip: MaskGrip) -> [f64; 2] {
    let outline = editor.mask_outline(shape_at(index, 0)).expect("a shape");
    let MaskPoint { x, y } = outline.handles.iter().find(|handle| handle.grip == grip).expect("a handle").at;
    [x, y]
}

fn assert_at(editor: &PhotoEditor, grip: MaskGrip, expected: [f64; 2]) {
    let at = handle(editor, 0, grip);
    assert!(at.iter().zip(expected).all(|(one, other)| (one - other).abs() < 1e-3), "{grip:?}: {at:?}, {expected:?}");
}

#[test]
fn a_mask_is_made_changed_copied_and_removed_step_by_step() {
    let editor = opened_with(&json!({}));
    assert_eq!(editor.masks(), MaskList { masks: Vec::new(), limit: None });
    assert_eq!((editor.add_mask(NewMask::Gradient), editor.add_mask(NewMask::Circle)), (Some(0), Some(1)));
    let all = editor.masks().masks;
    assert_eq!([all[0].kind, all[1].kind], [MaskKind::Gradient, MaskKind::Circle]);
    assert_eq!((circle_of(&all[0]), circle_of(&all[1])), (None, Some(MaskCircle { feather: 50.0, angle: 0.0 })));
    assert!(!editor.state().has_colour && editor.state().is_changed);
    assert!(mask_amounts().iter().all(|amount| all[1].amounts[amount] == 0.0));

    for value in [10.0, 30.0] {
        editor.set_mask_feather(shape_at(1, 0), value);
    }
    editor.let_go();
    for value in [1.0, 99.0] {
        editor.set_mask_amount(1, Amount::Exposure, value);
    }
    editor.let_go();
    editor.set_mask_amount(1, Amount::Straighten, 5.0);
    editor.set_mask_amount(1, Amount::Vignette, 5.0);
    let changed = editor.masks().masks.remove(1);
    assert_eq!(changed.amounts[&Amount::Exposure], scale_of(Amount::Exposure).greatest);
    assert_eq!(circle_of(&changed).map(|circle| circle.feather), Some(30.0));

    editor.invert_mask(1);
    assert_eq!(editor.copy_mask(1), Some(2));
    let all = editor.masks().masks;
    assert!(all[1].is_inverted && all[2] == MaskState { number: 2, ..all[1].clone() });
    editor.remove_mask(0);
    assert_eq!(editor.masks().masks.len(), 2);
    for _ in 0..4 {
        editor.undo();
    }
    assert_eq!(editor.masks().masks[1].amounts[&Amount::Exposure], 0.0, "all of the slider was one step");
    assert_eq!(circle_of(&editor.masks().masks[1]).map(|circle| circle.feather), Some(30.0));
}

#[test]
fn what_is_around_a_subject_is_told_by_its_kind_alone() {
    let server = with_pictures(&brighter_subject("subject"));
    server.answers("GET", &map_address(), left_half());
    let editor = opened(&refreshed(&server));
    editor.add_shape(0, NewMask::Circle, MaskJoining::Add);
    for index in 0..2 {
        editor.invert_shape(shape_at(0, index));
    }
    let called: Vec<_> =
        editor.masks().masks.remove(0).shapes.iter().map(|shape| (shape.kind, shape.is_around)).collect();
    assert_eq!(called, [(MaskKind::Background, false), (MaskKind::Circle, true)]);
}

#[test]
fn there_is_an_end_to_masks_and_to_their_shapes() {
    let editor = opened_with(&json!({}));
    for index in 0..8 {
        assert_eq!((editor.masks().limit, editor.add_mask(NewMask::Circle)), (None, Some(index)));
    }
    assert_eq!(editor.masks().limit, Some(MaskLimit::Masks { most: 8 }));
    assert!(editor.masks().masks.iter().all(|mask| !mask.can_copy));
    assert_eq!((editor.add_mask(NewMask::Circle), editor.copy_mask(0)), (None, None));

    let shape = json!({ "gradient": { "from": [0, 0], "to": [0, 1] } });
    let large = json!({ "gradient": { "from": [0, 0], "to": [1, 0] }, "parts": vec![shape; 7] });
    let small = json!({ "gradient": { "from": [0, 0], "to": [1, 0] } });
    let editor = opened_with(&json!({ "masks": [large, large, small] }));
    let all = editor.masks();
    assert_eq!((all.limit, all.masks[0].shapes.len()), (None, 8));
    assert!(!all.masks[0].can_copy && all.masks[2].can_copy);
    assert_eq!(editor.copy_mask(0), None, "24 is the most of them");
    for _ in 0..5 {
        editor.add_mask(NewMask::Circle).expect("room");
    }
    assert_eq!(editor.masks().limit, Some(MaskLimit::Masks { most: 8 }));
    let editor = opened_with(&json!({ "masks": [large, large, large] }));
    assert_eq!(editor.masks().limit, Some(MaskLimit::Shapes { most: 24 }));
}

#[test]
fn a_mask_is_dragged_by_its_handles_where_the_crop_shows_it() {
    let crop = json!({ "left": 0.5, "top": 0, "width": 0.5, "height": 1 });
    for turns in 0..4 {
        let editor = opened_with(&json!({ "crop": crop, "quarterTurns": turns, "mirrored": turns == 2 }));
        editor.add_mask(NewMask::Circle);
        assert_at(&editor, MaskGrip::Middle, [0.5, 0.5]);
        editor.drag_mask(shape_at(0, 0), MaskGrip::Middle, 0.4, 0.6);
        editor.drag_mask(shape_at(0, 0), MaskGrip::Middle, 0.25, 0.5);
        assert_at(&editor, MaskGrip::Middle, [0.25, 0.5]);
        editor.let_go();
        editor.undo();
        assert_at(&editor, MaskGrip::Middle, [0.5, 0.5]);

        let [x, y] = handle(&editor, 0, MaskGrip::Right);
        editor.drag_mask(shape_at(0, 0), MaskGrip::Right, 0.5 + (x - 0.5) * 1.5, 0.5 + (y - 0.5) * 1.5);
        assert_at(&editor, MaskGrip::Right, [0.5 + (x - 0.5) * 1.5, 0.5 + (y - 0.5) * 1.5]);
        assert_at(&editor, MaskGrip::Left, [0.5 - (x - 0.5) * 1.5, 0.5 - (y - 0.5) * 1.5]);
        let before = handle(&editor, 0, MaskGrip::Bottom);
        editor.drag_mask(shape_at(0, 0), MaskGrip::Edge, 0.5 + (x - 0.5) * 3.0, 0.5 + (y - 0.5) * 3.0);
        assert_at(&editor, MaskGrip::Right, [0.5 + (x - 0.5) * 3.0, 0.5 + (y - 0.5) * 3.0]);
        assert_at(&editor, MaskGrip::Bottom, before.map(|side| 0.5 + (side - 0.5) * 2.0));
        editor.drag_mask(shape_at(0, 0), MaskGrip::Turn, 0.9, 0.5);
        let [x, y] = handle(&editor, 0, MaskGrip::Turn);
        assert!(x > 0.55 && (y - 0.5).abs() < 2e-3, "its top is to the right now: {x}, {y}");
        editor.let_go();
        let angle = |editor: &PhotoEditor| circle_of(&editor.masks().masks[0]).expect("a circle").angle;
        let before = angle(&editor);
        editor.turn_mask(shape_at(0, 0), 15.0);
        assert_eq!((angle(&editor) - before).rem_euclid(360.0), 15.0);
    }
}

#[test]
fn a_gradient_has_lines_across_what_shows_of_the_photo() {
    let editor = opened_with(&json!({ "straighten": 10, "perspective": { "vertical": 30, "horizontal": 0 } }));
    editor.add_mask(NewMask::Gradient);
    assert_at(&editor, MaskGrip::From, [0.5, 0.15]);
    assert_at(&editor, MaskGrip::To, [0.5, 0.6]);
    editor.drag_mask(shape_at(0, 0), MaskGrip::From, 0.2, 0.3);
    editor.drag_mask(shape_at(0, 0), MaskGrip::To, 0.7, 0.9);
    assert_at(&editor, MaskGrip::From, [0.2, 0.3]);
    assert_at(&editor, MaskGrip::To, [0.7, 0.9]);
    let MaskOutline { handles, lines, is_closed } = editor.mask_outline(shape_at(0, 0)).expect("an outline");
    assert!(!is_closed && lines.len() == 3);
    for (MaskHandle { at, .. }, line) in handles.iter().zip(&lines) {
        let [from, to] = line[..] else { panic!("{line:?}") };
        let off = (to.x - from.x) * (at.y - from.y) - (to.y - from.y) * (at.x - from.x);
        assert!(off.abs() < 1e-3 * (to.x - from.x).hypot(to.y - from.y), "the line leads through the handle");
        assert!([from, to].iter().all(|end| !(0.0..1.0).contains(&end.x) || !(0.0..1.0).contains(&end.y)));
    }
}

#[test]
fn what_is_painted_or_found_has_no_outline_and_stays_where_it_is() {
    let strokes = json!([{ "radius": 0.1, "softness": 50, "points": [[0.5, 0.25]] }]);
    let gradient = json!({ "gradient": { "from": [0, 0], "to": [0, 0.5] }, "subtracts": true });
    let painted = json!({ "strokes": strokes, "parts": [gradient], "adjustments": { "exposure": 1 } });
    let editor = opened_with(&json!({ "masks": [painted] }));
    let before = editor.masks();
    assert_eq!((before.masks[0].kind, before.masks[0].shapes.len()), (MaskKind::Brush, 2));
    assert!(editor.mask_outline(shape_at(0, 0)).is_none() && editor.mask_outline(shape_at(0, 1)).is_some());
    assert!(editor.mask_outline(shape_at(0, 2)).is_none() && editor.mask_outline(shape_at(1, 0)).is_none());
    editor.drag_mask(shape_at(0, 0), MaskGrip::Middle, 0.1, 0.1);
    for act in [PhotoEditor::remove_mask, PhotoEditor::invert_mask] {
        act(&editor, 1);
    }
    editor.set_mask_amount(1, Amount::Exposure, 1.0);
    editor.turn_mask(shape_at(1, 0), 15.0);
    assert_eq!((editor.masks(), editor.copy_mask(1), editor.mask_area(1)), (before, None, None));
    assert!(!editor.state().is_changed);
}

/// How much of a mask is at a place.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "places among a few cells")]
fn part_at(area: &MaskArea, x: f64, y: f64) -> u8 {
    let cell = |part: f64, count: u32| (part * f64::from(count)) as usize;
    area.bytes[cell(y, area.height) * area.width as usize + cell(x, area.width)]
}

#[test]
fn the_area_of_a_mask_lies_as_the_crop_shows_it() {
    let crop = json!({ "left": 0.5, "top": 0, "width": 0.5, "height": 0.5 });
    for turns in 0..4 {
        let editor = opened_with(&json!({ "crop": crop, "quarterTurns": turns }));
        editor.add_mask(NewMask::Gradient);
        editor.drag_mask(shape_at(0, 0), MaskGrip::From, 0.25, 0.5);
        editor.drag_mask(shape_at(0, 0), MaskGrip::To, 0.75, 0.5);
        let area = editor.mask_area(0).expect("an area");
        let CropBox { width: across, height: down, .. } = editor.crop().crop;
        assert_eq!(f64::from(area.width) / f64::from(area.height), across / down);
        assert_eq!((area.width.max(area.height), area.bytes.len()), (1024, (area.width * area.height) as usize));
        for y in [0.0, 0.5, 0.99] {
            assert_eq!([0.1, 0.9].map(|x| part_at(&area, x, y)), [255, 0], "{turns} turns");
            let middle = part_at(&area, 0.5, y);
            assert!((120..=135).contains(&middle), "{turns} turns: {middle}");
        }
    }
    let dark = json!({ "circle": { "centre": [0.5, 0.25], "radii": [0.1, 0.1], "angle": 0, "feather": 0 },
        "brightness": { "low": 0, "high": 10 } });
    let editor = opened_with(&json!({ "masks": [dark] }));
    assert!(editor.mask_area(0).expect("an area").bytes.iter().all(|cell| *cell == 0), "nothing there is so dark");
}

#[test]
fn a_mask_gets_further_shapes_which_join_the_others_step_by_step() {
    let editor = opened_with(&json!({}));
    assert_eq!(editor.add_shape(0, NewMask::Circle, MaskJoining::Add), None, "there is no mask yet");
    editor.add_mask(NewMask::Gradient);
    for (joining, place) in [(MaskJoining::Subtract, 1), (MaskJoining::Subtract, 2), (MaskJoining::Within, 3)] {
        assert_eq!(editor.add_shape(0, NewMask::Circle, joining), Some(place));
    }
    let shapes = || editor.masks().masks.remove(0).shapes;
    let called = |shape: &ShapeState| (shape.kind, shape.joining, shape.number);
    assert_eq!(
        shapes().iter().map(called).collect::<Vec<_>>(),
        [
            (MaskKind::Gradient, None, None),
            (MaskKind::Circle, Some(MaskJoining::Subtract), Some(1)),
            (MaskKind::Circle, Some(MaskJoining::Subtract), Some(2)),
            (MaskKind::Circle, Some(MaskJoining::Within), None),
        ]
    );
    editor.join_shape(shape_at(0, 1), MaskJoining::Add);
    editor.invert_shape(shape_at(0, 1));
    editor.invert_shape(shape_at(0, 0));
    assert!(shapes()[..2].iter().all(|shape| shape.is_around));
    assert!(!shapes()[3].is_around, "what the mask is only within is still that");
    editor.join_shape(shape_at(0, 0), MaskJoining::Subtract);
    assert_eq!(shapes()[0].joining, None, "there is nothing before the first one");

    editor.set_mask_feather(shape_at(0, 2), 10.0);
    editor.drag_mask(shape_at(0, 2), MaskGrip::Middle, 0.25, 0.25);
    editor.let_go();
    let feathers: Vec<_> = shapes().iter().filter_map(|shape| Some(shape.circle?.feather)).collect();
    assert_eq!(feathers, [50.0, 10.0, 50.0]);
    let middle = |shape| editor.mask_outline(shape_at(0, shape)).expect("a shape").handles[0].at;
    assert!((middle(2).x - 0.25).abs() < 1e-3 && (middle(1).x - 0.5).abs() < 1e-3);

    editor.remove_shape(shape_at(0, 1));
    assert_eq!(shapes().iter().map(|shape| shape.number).collect::<Vec<_>>(), [None; 3]);
    editor.remove_shape(shape_at(0, 7));
    assert_eq!(shapes().len(), 3);
    editor.remove_shape(shape_at(0, 0));
    assert!(editor.masks().masks.is_empty(), "the others only change the first one");
    editor.undo();
    assert_eq!(shapes().len(), 3);
}

#[test]
fn there_is_an_end_to_the_shapes_of_a_mask() {
    let editor = opened_with(&json!({}));
    let limit = || editor.masks().masks[0].limit;
    editor.add_mask(NewMask::Circle);
    for shape in 1..8 {
        assert_eq!((limit(), editor.add_shape(0, NewMask::Circle, MaskJoining::Add)), (None, Some(shape)));
    }
    assert_eq!(limit(), Some(MaskLimit::Parts { most: 8 }));
    assert_eq!(editor.add_shape(0, NewMask::Circle, MaskJoining::Add), None);
    assert!(editor.copy_mask(0).is_some() && editor.copy_mask(0).is_some());
    editor.remove_shape(shape_at(0, 7));
    editor.copy_mask(0).ok_or(()).expect_err("24 is the most of all");
    editor.add_mask(NewMask::Circle).expect("the last one");
    assert_eq!(limit(), Some(MaskLimit::Shapes { most: 24 }));
}

/// Reaches 20 pixels of the screen far.
const BRUSH: MaskBrush = MaskBrush { size: 50.0, softness: 0.0, erases: false };

#[test]
fn a_stroke_begins_a_mask_and_shows_before_it_is_one() {
    let crop = json!({ "left": 0.5, "top": 0, "width": 0.5, "height": 1 });
    for turns in 0..4 {
        let editor = opened_with(&json!({ "crop": crop, "quarterTurns": turns }));
        let begun = editor.begun_mask(shape_at(0, 0), None).expect("the first one");
        assert_eq!((begun.kind, begun.number, begun.shapes.len()), (MaskKind::Brush, 1, 1));
        assert!(editor.begun_mask(shape_at(1, 0), None).is_none() && editor.begun_mask(shape_at(0, 1), None).is_none());

        // A tenth of the photo, which has but 8 x 4 cells.
        let width = editor.crop().crop.width / 2.0;
        let painting = editor.begin_stroke(shape_at(0, 0), None, BRUSH, 0.5, 0.5, width);
        assert!((painting.radius_at(0.5, 0.5, width) - 20.0).abs() < 1e-9);
        assert!((painting.radius_at(0.5, 0.5, 2.0 * width) - 40.0).abs() < 1e-9, "it grows with the photo");
        assert!((editor.brush_radius(BRUSH, 0.5, 0.5, 2.0 * width) - 20.0).abs() < 1e-9);
        for step in 1..=30 {
            painting.go_to(0.5 + f64::from(step) / 100.0, 0.5);
        }
        let area = editor.painted_area(&painting).expect("an area");
        assert_eq!([0.5, 0.9].map(|y| part_at(&area, 0.5, y)), [255, 0], "{turns} turns");
        if turns % 2 == 0 {
            assert_eq!([0.05, 0.8].map(|x| part_at(&area, x, 0.5)), [0, 255], "{turns} turns");
        }
        assert!(editor.masks().masks.is_empty() && !editor.state().is_changed);

        assert!(editor.keep_stroke(&painting));
        assert_eq!(editor.masks().masks, [begun]);
        assert_eq!(editor.mask_area(0), Some(area));
        editor.undo();
        assert_eq!(editor.masks().masks.len(), 0);
    }
}

#[test]
fn strokes_add_to_the_shape_they_are_on_and_take_from_it() {
    let editor = opened_with(&json!({}));
    // In the middle of a cell.
    let (left, right) = (0.3125, 0.6875);
    let paint =
        |place, joining, brush, x| editor.keep_stroke(&editor.begin_stroke(place, joining, brush, x, 0.5, 200.0));
    let is_at = |xs: [f64; 2]| {
        let area = editor.mask_area(0).expect("an area");
        xs.map(|x| part_at(&area, x, 0.5) > 250)
    };
    assert!(paint(shape_at(0, 0), None, BRUSH, left) && paint(shape_at(0, 0), None, BRUSH, right));
    assert_eq!(is_at([left, right]), [true; 2]);
    assert!(paint(shape_at(0, 0), None, MaskBrush { erases: true, ..BRUSH }, right));
    assert_eq!(is_at([left, right]), [true, false]);

    let begun = editor.begun_mask(shape_at(0, 1), Some(MaskJoining::Subtract)).expect("a further shape");
    assert_eq!((begun.shapes[1].kind, begun.shapes[1].joining), (MaskKind::Brush, Some(MaskJoining::Subtract)));
    assert!(paint(shape_at(0, 1), Some(MaskJoining::Subtract), BRUSH, left));
    assert_eq!((editor.masks().masks.remove(0), is_at([left, right])), (begun, [false; 2]));

    editor.remove_shape(shape_at(0, 1));
    editor.invert_mask(0);
    assert_eq!(is_at([left, right]), [false, true]);
    assert!(paint(shape_at(0, 0), None, BRUSH, left));
    assert_eq!(is_at([left, right]), [true; 2], "it paints what the mask stands for");
    assert!(
        !paint(shape_at(2, 0), None, BRUSH, left) && !paint(shape_at(0, 2), None, BRUSH, left),
        "there is no such place"
    );
}

#[test]
fn a_shape_takes_no_more_strokes_than_it_can_have() {
    let stroke = json!({ "radius": 0.1, "softness": 50, "points": [[0.5, 0.25]] });
    let editor = opened_with(&json!({ "masks": [{ "strokes": vec![stroke; 100] }] }));
    assert!(
        !editor.takes_stroke(shape_at(0, 0))
            && editor.takes_stroke(shape_at(0, 1))
            && editor.takes_stroke(shape_at(1, 0))
    );
    let painting = editor.begin_stroke(shape_at(0, 0), None, BRUSH, 0.5, 0.5, 400.0);
    assert!(!editor.keep_stroke(&painting) && editor.painted_area(&painting).is_none());
    assert!(!editor.state().is_changed);
}

#[test]
fn a_mask_is_left_only_where_the_photo_is_so_bright() {
    let editor = opened_with(&json!({}));
    editor.add_mask(NewMask::Circle);
    let range = || editor.masks().masks[0].range;
    for low in [10.0, 30.4] {
        editor.set_mask_range(0, low, 80.0);
    }
    editor.let_go();
    assert_eq!(range(), Some(MaskRange { low: 30.0, high: 80.0, is_inverted: false }));
    editor.undo();
    assert_eq!(range(), None, "all of the slider was one step");
    editor.invert_mask_range(0);
    assert_eq!(range(), None, "there is nothing to turn round");

    editor.set_mask_range(0, 90.0, 20.0);
    editor.let_go();
    editor.invert_mask_range(0);
    assert_eq!(range(), Some(MaskRange { low: 90.0, high: 90.0, is_inverted: true }));
    editor.set_mask_range(0, 0.0, 100.0);
    assert_eq!(range(), Some(MaskRange { low: 0.0, high: 100.0, is_inverted: true }), "that leaves nothing");
    editor.clear_mask_range(0);
    assert_eq!(range(), None);
}

#[test]
fn a_mask_is_left_in_the_colour_of_a_place() {
    let server = plain([200, 60, 50]);
    let editor = opened(&refreshed(&server));
    let tint = || editor.masks().masks[0].tint;
    editor.add_mask(NewMask::Circle);
    assert_eq!((editor.pick_mask_tint(0, 1.5, 0.5), tint()), (Picking::Beside, None));
    editor.set_mask_tolerance(0, 70.0);
    editor.invert_mask_tint(0);
    assert_eq!(tint(), None, "there is no colour yet");

    assert_eq!(editor.pick_mask_tint(0, 0.5, 0.5), Picking::Picked);
    let MaskTint { red, green, blue, tolerance, is_inverted } = tint().expect("a colour");
    assert!(red > 200 && red > green && red > blue, "{red} {green} {blue}");
    assert_eq!((tolerance, is_inverted), (usual_tolerance(), false));
    for tolerance in [20.0, 70.0] {
        editor.set_mask_tolerance(0, tolerance);
    }
    editor.let_go();
    editor.invert_mask_tint(0);
    assert_eq!(editor.pick_mask_tint(0, 0.2, 0.5), Picking::Picked);
    let kept = tint().map(|tint| (tint.tolerance, tint.is_inverted));
    assert_eq!(kept, Some((70.0, true)), "it stays as it was");
    assert!(editor.mask_area(0).expect("an area").bytes.iter().all(|cell| *cell == 0), "all of it has the colour");
    editor.clear_mask_tint(0);
    assert_eq!(tint(), None);
    assert!(!editor.state().has_colour);
}

#[test]
fn what_another_device_did_while_a_photo_opened_counts() {
    let server = with_edited(&edit(&json!({}), "pending"));
    let slow = drawn([120; 3]).set_delay(Duration::from_millis(300));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), slow);
    let app = refreshed(&server);
    let (key, engine) = (only_photo(&app), &app.engine);
    let opening = std::thread::scope(|scope| {
        let opening = scope.spawn(|| engine.open_editor(key));
        std::thread::sleep(Duration::from_millis(100));
        let brighter = json!({ "adjustments": { "exposure": 1 } });
        let brighter = elea_library::Settings::of(edit(&brighter, "")["settings"].clone());
        engine.library.show_state(key, brighter.as_ref()).expect("edited");
        opening.join().expect("an end")
    });
    let Ok(Opening::Ready { editor }) = opening else { panic!("{opening:?}") };
    assert_eq!((editor.amount(Amount::Exposure), editor.state().is_changed), (1.0, false));
}

#[test]
fn what_a_newer_app_did_while_a_photo_was_open_is_not_overwritten() {
    let server = with_edited(&edit(&json!({ "adjustments": { "haze": 3 } }), "pending"));
    let app = refreshed(&server);
    let (key, library) = (only_photo(&app), &app.engine.library);
    let before = library.shown_state(key).expect("the edit");
    // As it was opened before that came.
    let mut editor = elea_library::Editor::new((400, 200), None, false);
    editor.set_amount(elea_library::Setting::Contrast, 5.0);
    let refused = library.save_edit(key, &editor, None).expect_err("it would be lost");
    assert!(matches!(refused, elea_library::Error::LaterEdit), "{refused}");
    assert_eq!(library.shown_state(key).expect("the edit"), before);

    let mut turned = elea_library::Editor::new((400, 200), None, false);
    turned.turn(1);
    library.save_edit(key, &turned, None).expect("saved");
    let after = library.shown_state(key).expect("the edit");
    assert_eq!(after.map(|edit| edit.colour()), before.map(|edit| edit.colour()), "nobody touched that here");
}

/// The server answers nothing but that it is away.
fn is_away(server: &Server) {
    server.runtime.block_on(server.mock.reset());
    // Whatever is answered from now on goes before it.
    let answer = Mock::given(wiremock::matchers::any()).respond_with(ResponseTemplate::new(503)).with_priority(10);
    server.runtime.block_on(answer.mount(&server.mock));
}

/// The server is there again and has this edit of the photo by now.
fn is_back(server: &Server, edit: &Value) {
    server.runtime.block_on(server.mock.reset());
    server.know_anna();
    tell(server, edit, &[], &[], &[]);
    let done = json!({ "id": PHOTO, "appliedAt": "2026-12-24T20:00:00Z", "seq": 1 });
    server.answers("POST", "/api/commands", ResponseTemplate::new(200).set_body_json(done));
}

/// What was asked of the server about photos and edits, in order.
fn asked_of(server: &Server) -> Vec<String> {
    let requests = server.runtime.block_on(server.mock.received_requests()).expect("recorded");
    let paths = requests.iter().map(|request| request.url.path().trim_start_matches("/api/").to_owned());
    paths.filter(|path| path == "sync" || path == "commands").collect()
}

/// Gives the photo so much contrast, as the editor does, which waits as the server is away.
fn save_contrast(app: &App, amount: f64) {
    let (key, library) = (only_photo(app), &app.engine.library);
    let mut editor = elea_library::Editor::new((400, 200), library.shown_state(key).expect("the edit"), false);
    editor.set_amount(elea_library::Setting::Contrast, amount);
    library.save_edit(key, &editor, None).expect("saved");
}

/// The app with two edits that wait, as the server is away.
fn with_waiting<'server>(server: &'server Server, vault: &Arc<MemoryVault>) -> App<'server> {
    let app = App::open(vault);
    app.sign_in(&server.mock.uri()).expect("sign in");
    app.wait_for(|event| *event == Event::RefreshFinished);
    is_away(server);
    save_contrast(&app, 5.0);
    save_contrast(&app, 6.0);
    held_up(&app);
    app
}

/// Turns the photo, which also has the app try what waits once more.
fn turn(app: &App) {
    app.engine.library.turn(&[only_photo(app)], 1).expect("turned");
}

/// Waits until something holds up the changes, which the app then shows.
fn held_up(app: &App) {
    let queue = || app.engine.library.queue().expect("the queue");
    app.wait_for(|_| queue().held_up.is_some());
    assert_eq!(queue().pending, 2);
}

#[test]
fn what_a_newer_app_did_while_an_edit_waited_is_known_before_that_is_sent() {
    for is_restarted in [false, true] {
        let server = with_photo();
        let vault = Arc::default();
        let mut app = with_waiting(&server, &vault);
        if is_restarted {
            let App { engine, directory, .. } = app;
            drop(engine);
            is_back(&server, &edit(&json!({ "adjustments": { "haze": 3 } }), "pending"));
            app = App::open_in(directory, &vault);
        } else {
            is_back(&server, &edit(&json!({ "adjustments": { "haze": 3 } }), "pending"));
        }
        turn(&app);
        for _ in 0..2 {
            app.wait_for(|event| matches!(event, Event::ChangeRefused { .. }));
        }
        app.wait_for(|_| app.engine.unsent_changes() == Ok(0));
        let asked = asked_of(&server);
        assert_eq!(asked.iter().filter(|path| *path == "commands").count(), 1, "only the turn: {asked:?}");
        // The turn was made of the photo as it was with the edits, so that it shows once the server told.
        app.wait_for(|_| {
            let shown = app.engine.library.shown_state(only_photo(&app)).expect("the edit");
            json!(shown)["adjustments"] == json!({ "haze": 3 })
        });
    }
}

#[test]
fn what_a_newer_app_did_while_the_server_was_out_of_sight_is_known_before_an_edit_is_sent() {
    let server = Server::start();
    let breaks_off = ResponseTemplate::new(200).set_delay(Duration::from_millis(300));
    server.answers("GET", "/api/events", breaks_off);
    server.know_anna();
    tell(&server, &json!(null), &[], &[], &[]);
    let app = refreshed(&server);
    let is_followed_again = || {
        let requests = server.runtime.block_on(server.mock.received_requests()).expect("recorded");
        requests.iter().filter(|request| request.url.path() == "/api/events").count() > 1
    };
    while !is_followed_again() {
        std::thread::sleep(Duration::from_millis(20));
    }
    is_back(&server, &edit(&json!({ "adjustments": { "haze": 3 } }), "pending"));
    save_contrast(&app, 5.0);
    app.wait_for(|event| matches!(event, Event::ChangeRefused { .. }));
    assert!(!asked_of(&server).contains(&"commands".to_owned()));
}

#[test]
fn edits_that_waited_are_sent_in_their_order_after_one_refresh() {
    let server = with_photo();
    let app = with_waiting(&server, &Arc::default());
    is_back(&server, &edit(&json!({ "adjustments": { "contrast": 9.0 } }), "pending"));
    turn(&app);
    app.wait_for(|_| app.engine.unsent_changes() == Ok(0));
    let asked = asked_of(&server);
    let first = asked.iter().position(|path| path == "commands").expect("sent");
    assert!(first > 0, "the edits went before a refresh");
    assert_eq!(asked[first..first + 3], ["commands", "commands", "commands"], "one refresh is enough");
}

#[test]
fn a_server_that_syncs_and_takes_no_edits_is_not_asked_without_a_pause() {
    let server = with_photo();
    let app = with_waiting(&server, &Arc::default());
    server.runtime.block_on(server.mock.reset());
    server.know_anna();
    tell(&server, &json!(null), &[], &[], &[]);
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));
    turn(&app);
    while !asked_of(&server).contains(&"commands".to_owned()) {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(asked_of(&server), ["sync", "commands"]);
}

#[test]
fn an_edit_waits_and_says_why_while_nobody_can_read_what_the_server_tells() {
    let server = with_photo();
    let app = with_waiting(&server, &Arc::default());
    server.runtime.block_on(server.mock.reset());
    server.know_anna();
    server.answers("GET", "/api/sync", ResponseTemplate::new(200).set_body_string("<html>"));
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));
    app.engine.refresh();
    app.wait_for(|event| matches!(event, Event::RefreshFailed { .. }));
    held_up(&app);
    assert!(!asked_of(&server).contains(&"commands".to_owned()));

    is_back(&server, &json!(null));
    app.engine.refresh();
    app.wait_for(|_| app.engine.unsent_changes() == Ok(0));
}

#[test]
fn a_photo_without_its_picture_does_not_open() {
    let server = with_photo();
    let app = refreshed(&server);
    assert!(app.engine.open_editor(only_photo(&app)).is_err());
    assert!(app.engine.open_editor(-1).is_err(), "there is no such photo");
}

#[test]
fn an_edit_is_changed_and_saved_offline() {
    let server = with_pictures(&json!({ "adjustments": { "exposure": 1 } }));
    let app = refreshed(&server);
    let editor = opened(&app);
    let untouched = EditState {
        can_undo: false,
        can_redo: false,
        is_changed: false,
        is_worth_saving: false,
        is_plain: false,
        has_colour: true,
    };
    assert_eq!(editor.state(), untouched);

    editor.reset();
    let reset = EditState {
        can_undo: true,
        is_changed: true,
        is_worth_saving: true,
        is_plain: true,
        has_colour: false,
        ..untouched
    };
    assert_eq!(editor.state(), reset);
    editor.undo();
    assert_eq!(editor.state(), EditState { can_redo: true, ..untouched });
    editor.redo();
    assert_eq!(status(&app), EditStatus::Pending, "nothing happens before it is saved");

    server.runtime.block_on(server.mock.reset());
    // Else it says that it knows no such thing, which takes the change back.
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));
    let saved = editor.save().expect("saved");
    assert_eq!((saved.count, status(&app)), (1, EditStatus::None));
    app.engine.undo_edits(saved.undo).expect("undone");
    assert_eq!(status(&app), EditStatus::Pending);
}

#[test]
fn what_a_later_version_made_of_a_photo_is_not_lost() {
    let server = with_pictures(&json!({ "adjustments": { "exposure": 1 } }));
    let app = refreshed(&server);
    let editor = opened(&app);
    is_away(&server);
    editor.set_amount(Amount::Contrast, 20.0);
    editor.let_go();
    editor.save().expect("queued");
    app.wait_for(|_| app.engine.library.queue().expect("the queue").held_up.is_some());
    assert_eq!(app.engine.unsent_changes(), Ok(1));

    let later = edit(&json!({ "adjustments": { "contrast": { "low": 5 } } }), "pending");
    is_back(&server, &later);
    app.engine.refresh();
    let refused = app.wait_for(|event| matches!(event, Event::ChangeRefused { .. }));
    assert_eq!(refused, Event::ChangeRefused { problem: Problem::LaterEdit }, "the change that waited");
    assert_eq!(app.engine.unsent_changes(), Ok(0));

    editor.set_amount(Amount::Contrast, 30.0);
    assert_eq!(editor.save(), Err(Problem::LaterEdit), "a change from now on");
    let shown = app.engine.library.shown_state(only_photo(&app)).expect("the edit");
    assert_eq!(shown, elea_library::Settings::of(later["settings"].clone()));
}

#[test]
fn what_the_server_could_not_draw_can_be_saved_again() {
    let server = with_edited(&edit(&json!({ "adjustments": { "exposure": 1 } }), "failed"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    let app = refreshed(&server);
    let editor = opened(&app);
    let EditState { is_changed, is_worth_saving, .. } = editor.state();
    assert_eq!((is_changed, is_worth_saving), (false, true), "closing loses nothing");
    editor.save().expect("saved");
    assert_eq!(status(&app), EditStatus::Pending);
}

const AMOUNTS: [Amount; 11] = [
    Amount::Exposure,
    Amount::Contrast,
    Amount::Highlights,
    Amount::Shadows,
    Amount::Whites,
    Amount::Blacks,
    Amount::EvenLight,
    Amount::Temperature,
    Amount::Tint,
    Amount::Vibrance,
    Amount::Saturation,
];

#[test]
fn each_slider_sets_a_number_of_its_own_and_stops_at_its_ends() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    for (place, amount) in AMOUNTS.into_iter().enumerate() {
        let Scale { least, greatest, neutral, .. } = scale_of(amount);
        assert!(least <= neutral && neutral < greatest, "{amount:?}");
        assert_eq!(editor.amount(amount), neutral, "{amount:?} was set by another one");
        for (wanted, set) in [(greatest * 2.0, greatest), (least - 1.0, least), (f64::NAN, neutral)] {
            editor.set_amount(amount, wanted);
            assert_eq!(editor.amount(amount), set, "{amount:?} to {wanted}");
        }
        editor.set_amount(amount, 1.0 + f64::from(u8::try_from(place).expect("few")) / 10.0);
    }
    let set: Vec<_> = AMOUNTS.map(|amount| (editor.amount(amount) * 10.0).round()).into();
    assert_eq!(set, (10..21).map(f64::from).collect::<Vec<_>>());
}

#[test]
fn ranges_and_tones_are_set_by_their_names() {
    use {ColourPart as Part, ColourRange as Hues};
    let ranges = [
        (Hues::Red, "red"),
        (Hues::Orange, "orange"),
        (Hues::Yellow, "yellow"),
        (Hues::Green, "green"),
        (Hues::Aqua, "aqua"),
        (Hues::Blue, "blue"),
        (Hues::Purple, "purple"),
        (Hues::Magenta, "magenta"),
    ];
    let tones = [
        (Tone::Shadows, "shadows"),
        (Tone::Midtones, "midtones"),
        (Tone::Highlights, "highlights"),
        (Tone::All, "global"),
    ];
    let parts = [(Part::Hue, "hue"), (Part::Saturation, "saturation"), (Part::Luminance, "luminance")];
    let mut amounts = vec![(Amount::Balance, "/grading/balance".to_owned())];
    amounts.push((Amount::Blending, "/grading/blending".to_owned()));
    for (part, named) in parts {
        amounts.extend(ranges.map(|(range, name)| (Amount::Range { range, part }, format!("/ranges/{name}/{named}"))));
        amounts.extend(tones.map(|(tone, name)| (Amount::Tone { tone, part }, format!("/grading/{name}/{named}"))));
    }
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    for (amount, place) in amounts {
        let Scale { greatest, neutral, .. } = scale_of(amount);
        editor.set_amount(amount, greatest);
        editor.let_go();
        editor.save().expect("saved");
        let saved = json!(app.engine.library.shown_state(only_photo(&app)).expect("the edit"));
        assert_eq!(saved["adjustments"].pointer(&place), Some(&json!(greatest)), "{amount:?} in {saved}");
        editor.undo();
        assert_eq!(editor.amount(amount), neutral);
    }
}

#[test]
fn details_are_set_by_their_names() {
    let amounts = [
        (Amount::Texture, "/texture"),
        (Amount::Clarity, "/clarity"),
        (Amount::Dehaze, "/dehaze"),
        (Amount::Sharpness, "/sharpness/amount"),
        (Amount::SharpnessRadius, "/sharpness/radius"),
        (Amount::SharpnessProtection, "/sharpness/protection"),
        (Amount::Noise, "/noise"),
        (Amount::ColourNoise, "/colorNoise"),
        (Amount::Vignette, "/vignette/amount"),
        (Amount::VignetteMidpoint, "/vignette/midpoint"),
        (Amount::VignetteFeather, "/vignette/feather"),
        (Amount::VignetteRoundness, "/vignette/roundness"),
        (Amount::Grain, "/grain/amount"),
        (Amount::GrainSize, "/grain/size"),
        (Amount::GrainRoughness, "/grain/roughness"),
    ];
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    // A shape is only told of something that has one.
    for amount in [Amount::Sharpness, Amount::Vignette, Amount::Grain] {
        editor.set_amount(amount, 50.0);
    }
    editor.let_go();
    for (amount, place) in amounts {
        let before = editor.amount(amount);
        let Scale { greatest, .. } = scale_of(amount);
        editor.set_amount(amount, greatest);
        editor.let_go();
        editor.save().expect("saved");
        let saved = json!(app.engine.library.shown_state(only_photo(&app)).expect("the edit"));
        assert_eq!(saved["adjustments"].pointer(place), Some(&json!(greatest)), "{amount:?} in {saved}");
        editor.undo();
        assert_eq!(editor.amount(amount), before);
    }
}

#[test]
fn sliders_go_in_steps_from_mark_to_mark() {
    let hue = |tone| Amount::Tone { tone, part: ColourPart::Hue };
    for (amount, step, mark) in [
        (Amount::Exposure, 0.05, 0.25),
        (Amount::Contrast, 1.0, 5.0),
        (Amount::SharpnessRadius, 0.1, 0.5),
        (Amount::Straighten, 0.1, 1.0),
        (hue(Tone::All), 1.0, 15.0),
        (Amount::Range { range: ColourRange::Red, part: ColourPart::Hue }, 1.0, 5.0),
    ] {
        let scale = scale_of(amount);
        assert_eq!((scale.step, scale.mark), (step, mark), "{amount:?}");
    }
}

#[test]
fn what_an_older_server_does_not_draw_is_told_and_stays_in_the_edit() {
    let refining =
        [Amount::Sharpness, Amount::SharpnessRadius, Amount::SharpnessProtection, Amount::Noise, Amount::ColourNoise];
    let grain = [Amount::Grain, Amount::GrainSize, Amount::GrainRoughness];
    for (level, grains, refines, tilts) in
        [(1, false, false, false), (2, true, false, false), (5, true, false, true), (6, true, true, true)]
    {
        let server = with_leaning(level);
        let editor = opened(&refreshed(&server));
        assert!(grain.iter().all(|&amount| editor.draws(amount) == grains), "grain at {level}");
        assert!(refining.iter().all(|&amount| editor.draws(amount) == refines), "sharpness and noise at {level}");
        assert_eq!(editor.draws(Amount::Vertical), tilts);
        assert_eq!(editor.draws_masks(), level >= 4, "masks at {level}");
        assert_eq!(editor.draws_shapes(), level >= 10, "shapes at {level}");
        assert_eq!(editor.draws_tints(), level >= 8, "colours of masks at {level}");
        assert!([Amount::Exposure, Amount::Dehaze, Amount::Vignette].iter().all(|&amount| editor.draws(amount)));
    }

    let detail = json!({ "sharpness": { "amount": 30 }, "noise": 20, "grain": { "amount": 40 } });
    let server = with_edited(&edit(&json!({ "adjustments": detail }), "ready"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    let app = refreshed(&server);
    let editor = opened(&app);
    assert!(!editor.draws(Amount::Sharpness) && !editor.draws(Amount::Grain), "a server of the first version");
    assert!(editor.drawing(true).grain.is_some(), "and still it shows");
    editor.set_amount(Amount::Exposure, 1.0);
    editor.save().expect("saved");
    let saved = json!(app.engine.library.shown_state(only_photo(&app)).expect("the edit"));
    for (place, value) in [("/sharpness/amount", 30.0), ("/noise", 20.0), ("/grain/amount", 40.0), ("/exposure", 1.0)] {
        assert_eq!(saved["adjustments"].pointer(place).and_then(Value::as_f64), Some(value), "{place} in {saved}");
    }
}

const ALL: CropGrip = CropGrip { across: 0, down: 0 };

fn assert_crop(editor: &PhotoEditor, expected: [f64; 4]) {
    let CropBox { left, top, width, height } = editor.crop().crop;
    let near = [left, top, width, height].iter().zip(expected).all(|(one, other)| (one - other).abs() < 1e-6);
    assert!(near, "{:?} is not {expected:?}", editor.crop().crop);
}

/// Where a place in the frame is in the photo.
fn in_photo(editor: &PhotoEditor, x: f32, y: f32) -> (f32, f32) {
    let rows = editor.crop().rows;
    let [across, down, depth] = [0, 3, 6].map(|row| rows[row] * x + rows[row + 1] * y + rows[row + 2]);
    (across / depth, down / depth)
}

fn assert_near((x, y): (f32, f32), expected: (f32, f32)) {
    assert!((x - expected.0).abs() < 1e-3 && (y - expected.1).abs() < 1e-3, "{:?} is not {expected:?}", (x, y));
}

#[test]
fn a_photo_is_straightened_and_tilted_as_far_as_it_is_large_enough_for() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    for (amount, greatest) in [(Amount::Straighten, 45.0), (Amount::Vertical, 100.0), (Amount::Horizontal, 100.0)] {
        let Scale { least, greatest: most, neutral, .. } = scale_of(amount);
        assert_eq!((least, most, neutral), (-greatest, greatest, 0.0));
        editor.set_amount(amount, f64::NAN);
        assert_eq!(editor.amount(amount), 0.0);
        editor.set_amount(amount, -2.0 * greatest);
        let reached = editor.amount(amount);
        assert!((-greatest..-greatest / 2.0).contains(&reached), "{amount:?}: {reached}");
        editor.let_go();
        editor.undo();
        assert_eq!(editor.amount(amount), 0.0);
    }
    editor.set_amount(Amount::Straighten, 2.5);
    editor.set_amount(Amount::Vertical, 30.0);
    editor.turn(1);
    assert_eq!(editor.amount(Amount::Vertical), 0.0, "what was above is at the right now");
    assert_eq!((editor.amount(Amount::Horizontal).abs(), editor.amount(Amount::Straighten)), (30.0, 2.5));
}

#[test]
fn a_crop_tells_what_of_the_photo_is_where() {
    let crop = json!({ "left": 0.25, "top": 0.25, "width": 0.5, "height": 0.5 });
    let server = with_pictures(&json!({ "crop": crop }));
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!((editor.crop().frame_width, editor.crop().frame_height), (400.0, 200.0));
    assert_crop(&editor, [100.0, 50.0, 200.0, 100.0]);
    assert_near(in_photo(&editor, 0.25, 1.0), (0.25, 1.0));

    editor.turn(1);
    assert_eq!((editor.crop().frame_width, editor.crop().frame_height), (200.0, 400.0));
    assert_near(in_photo(&editor, 0.0, 0.0), (0.0, 1.0));
    editor.mirror();
    assert_near(in_photo(&editor, 1.0, 0.0), (0.0, 1.0));
    editor.mirror();
    editor.turn(3);
    assert_near(in_photo(&editor, 0.0, 0.0), (0.0, 0.0));

    editor.set_amount(Amount::Straighten, 30.0);
    assert_near(in_photo(&editor, 0.5, 0.5), (0.5, 0.5));
    let (x, y) = in_photo(&editor, 0.0, 0.0);
    assert!(x < 0.0 && y > 0.5, "clockwise, so there is nothing of the photo in the corner: {x}, {y}");
    editor.set_amount(Amount::Straighten, 0.0);
    editor.set_amount(Amount::Vertical, 60.0);
    let ((left, _), (right, _)) = (in_photo(&editor, 0.0, 0.0), in_photo(&editor, 1.0, 0.0));
    let ((under, _), (beside, _)) = (in_photo(&editor, 0.0, 1.0), in_photo(&editor, 1.0, 1.0));
    assert!(right - left < beside - under, "it leans back: larger above");
}

#[test]
fn a_crop_is_dragged_and_zoomed_in_one_step_and_saved() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    let corner = CropGrip { across: 1, down: 1 };
    editor.grab_crop();
    editor.drag_crop(corner, -900.0, 0.0);
    assert_crop(&editor, [0.0, 0.0, 64.0, 200.0]);
    editor.drag_crop(corner, -100.0, 0.0);
    assert_crop(&editor, [0.0, 0.0, 300.0, 200.0]);
    assert_eq!((editor.crop().ratio, editor.crop().near_ratio), (Ratio::Free, Some(Ratio::ThreeToTwo)));
    editor.grab_crop();
    editor.drag_crop(CropGrip { across: -1, down: -1 }, 60.0, 50.0);
    assert_crop(&editor, [60.0, 50.0, 240.0, 150.0]);
    editor.drag_crop(CropGrip { across: -1, down: -1 }, 0.0, 0.0);
    editor.let_go();
    for _ in 0..2 {
        editor.drag_crop(ALL, 20.0, 0.0);
    }
    assert_crop(&editor, [40.0, 0.0, 300.0, 200.0]);
    editor.zoom_crop(2.0, 40.0, 200.0);
    assert_crop(&editor, [40.0, 100.0, 150.0, 100.0]);
    editor.let_go();
    editor.undo();
    assert_crop(&editor, [0.0, 0.0, 400.0, 200.0]);
    editor.redo();
    editor.save().expect("saved");
    let saved = json!(app.engine.library.shown_state(only_photo(&app)).expect("the edit"));
    assert_eq!(saved["crop"], json!({ "left": 0.1, "top": 0.5, "width": 0.375, "height": 0.5 }));
}

/// The server with a photo of stripes that lean a little to the right, by an app version that draws `editing`.
fn with_leaning(editing: u32) -> Server {
    let server = with_edited(&edit(&json!({}), "pending"));
    let info = json!({ "version": "0.6.0", "needsSetup": false, "passkeys": true, "editing": editing });
    let info = Mock::given(path("/api/server")).respond_with(ResponseTemplate::new(200).set_body_json(info));
    server.runtime.block_on(info.with_priority(1).mount(&server.mock));
    let leaning = image::RgbImage::from_fn(800, 400, |x, y| {
        let across = f64::from(x) + f64::from(y) * 3_f64.to_radians().tan();
        image::Rgb(if (across / 50.0).floor().rem_euclid(2.0) == 0.0 { [30; 3] } else { [220; 3] })
    });
    let mut jpeg = std::io::Cursor::new(Vec::new());
    leaning.write_to(&mut jpeg, image::ImageFormat::Jpeg).expect("a picture");
    let picture = ResponseTemplate::new(200).set_body_raw(jpeg.into_inner(), "image/jpeg");
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), picture);
    server
}

#[test]
fn a_photo_is_levelled_by_its_lines_in_one_step() {
    let server = with_leaning(0);
    let app = refreshed(&server);
    let editor = opened(&app);
    assert!(!editor.draws(Amount::Vertical));
    assert_eq!(editor.level(), Levelling::Changed);
    let degrees = editor.amount(Amount::Straighten);
    assert!((degrees.abs() - 3.0).abs() < 0.5, "{degrees}");
    assert_eq!((editor.amount(Amount::Vertical), editor.amount(Amount::Horizontal)), (0.0, 0.0), "none is drawn");
    assert_eq!(editor.level(), Levelling::Level);
    editor.undo();
    assert_eq!((editor.amount(Amount::Straighten), editor.state().can_undo), (0.0, false));

    assert!(opened(&refreshed(&with_leaning(99))).draws(Amount::Vertical));
    let server = with_pictures(&json!({}));
    assert_eq!(opened(&refreshed(&server)).level(), Levelling::Unclear);
}

#[test]
fn a_crop_keeps_to_a_ratio() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    let kept = || (editor.crop().ratio, editor.crop().is_upright, editor.crop().has_orientation);
    assert_eq!(kept(), (Ratio::Free, false, false));
    for ratio in [Ratio::Original, Ratio::FourToThree, Ratio::ThreeToTwo, Ratio::SixteenToNine] {
        assert!(editor.takes_ratio(ratio), "{ratio:?}");
        editor.set_ratio(ratio);
        assert_eq!(kept(), (ratio, false, true));
    }
    editor.set_upright(true);
    assert_eq!(kept(), (Ratio::SixteenToNine, true, true));
    let CropBox { width, height, .. } = editor.crop().crop;
    assert!((height / width - 16.0 / 9.0).abs() < 1e-6);
    editor.set_ratio(Ratio::Square);
    assert_eq!((editor.crop().ratio, editor.crop().has_orientation), (Ratio::Square, false));
    editor.undo();
    assert_eq!(kept(), (Ratio::SixteenToNine, true, true));
}

#[test]
fn a_drag_is_one_step() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    for value in [10.0, 20.0, 30.0] {
        editor.set_amount(Amount::Contrast, value);
    }
    editor.let_go();
    for value in [5.0, 15.0] {
        editor.set_amount(Amount::Tint, value);
    }
    editor.let_go();
    let values = || (editor.amount(Amount::Contrast), editor.amount(Amount::Tint));
    editor.undo();
    assert_eq!(values(), (30.0, 0.0));
    editor.undo();
    assert_eq!((values(), editor.state().can_undo), ((0.0, 0.0), false));
    editor.redo();
    editor.redo();
    assert_eq!(values(), (30.0, 15.0));
}

#[test]
fn a_drag_that_was_none_leaves_no_step() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    editor.set_amount(Amount::Tint, 5.0);
    editor.let_go();
    editor.undo();
    let moment = editor.moment();
    let before = editor.state();
    editor.set_amount(Amount::Contrast, 20.0);
    assert!(!editor.state().can_redo);
    editor.return_to(&moment);
    assert_eq!(editor.amount(Amount::Contrast), 0.0);
    assert_eq!(editor.state(), before);
    editor.redo();
    assert_eq!(editor.amount(Amount::Tint), 5.0);
}

/// What light and colour start from must bind nothing once they are back, be it the camera's picture or the light.
#[test]
fn a_temperature_taken_back_leaves_a_photo_as_it_was() {
    for adjustments in [json!({}), json!({ "exposure": 1, "tint": 5 })] {
        for has_light in [false, true] {
            let case = format!("{adjustments}, light: {has_light}");
            let server = with_raw(&json!({ "adjustments": adjustments }));
            server.answers("GET", &light(), if has_light { rendered() } else { ResponseTemplate::new(404) });
            let app = refreshed(&server);
            let key = only_photo(&app);
            let shown = || app.engine.library.shown_state(key).expect("the edit");
            let before = shown();
            // What asked for other light before the light was there stays with the picture.
            let is_lit = has_light && adjustments == json!({});

            let editor = opened(&app);
            assert_eq!(found(&editor), has_light, "{case}");
            editor.set_amount(Amount::Temperature, 30.0);
            editor.let_go();
            editor.undo();
            assert!(!editor.state().is_changed, "{case}");
            editor.redo();
            editor.save().expect("saved");
            let warmer = json!(shown());
            assert_eq!(warmer["adjustments"]["temperature"], json!(30.0), "{case}");
            assert_eq!(warmer.get("raw").is_some(), is_lit, "{case}: {warmer}");

            let editor = opened(&app);
            editor.set_amount(Amount::Temperature, 0.0);
            editor.save().expect("saved");
            assert!(elea_library::Settings::is_same_state(shown().as_ref(), before.as_ref()), "{case}: {:?}", shown());
        }
    }
}

/// Takes the light that the server has behind the photo, and says whether there was some.
fn found(editor: &PhotoEditor) -> bool {
    let LightSearch::Found { light } = editor.search_light() else { return false };
    editor.start_from(&light);
    true
}

#[test]
fn an_edit_goes_over_to_the_light_and_back_in_steps_that_look_alike() {
    let server = with_raw(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    editor.set_amount(Amount::Temperature, 60.0);
    editor.let_go();
    for (answer, said) in [(ResponseTemplate::new(503), "Unknown"), (making(), "Making")] {
        answers_once(&server, &light(), answer);
        assert_eq!(format!("{:?}", editor.search_light()), said);
    }
    answers_once(&server, &light(), rendered());
    let before = editor.drawing(true);
    assert!(found(&editor));
    let lit = editor.drawing(true);
    assert!(!before.development.is_lit && lit.development.is_lit && lit.sensor != before.sensor);
    let there = editor.amount(Amount::Temperature);
    assert!(there < 60.0, "its steps are longer on the light: {there}");

    answers_once(&server, &light(), rendered());
    assert!(matches!(editor.search_light(), LightSearch::Done), "it is the one that is held");
    editor.undo();
    assert_eq!((editor.amount(Amount::Temperature), editor.drawing(true).development.is_lit), (60.0, false));
    editor.redo();
    assert_eq!((editor.amount(Amount::Temperature), editor.drawing(true).development.is_lit), (there, true));
    editor.undo();
    editor.undo();
    editor.set_amount(Amount::Exposure, -1.0);
    assert!(editor.drawing(true).development.is_lit, "what is asked for anew starts from the light");
    editor.undo();
    editor.redo();

    let refused = ResponseTemplate::new(200).set_body_json(json!({ "state": "refused", "reason": "damaged" }));
    server.answers("GET", &light(), refused);
    assert!(matches!(editor.search_light(), LightSearch::Refused));
    editor.leave_light();
    let left = editor.drawing(true);
    assert!(!left.development.is_lit && left.sensor != lit.sensor && editor.negative().codes().is_none());
    assert!(left.development.exposure < 0.0, "what was asked for stays");
}

#[test]
fn light_that_is_kept_is_there_from_the_start() {
    let server = with_raw(&json!({}));
    let app = refreshed(&server);
    answers_once(&server, &light(), rendered());
    assert!(found(&opened(&app)));
    let editor = opened(&app);
    assert!(editor.negative().codes().is_some() && !editor.state().is_changed);
    editor.set_amount(Amount::Temperature, 20.0);
    assert!(editor.drawing(false).development.is_lit);
}

#[test]
fn a_photo_without_a_raw_has_no_light() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    server.answers("GET", &light(), rendered());
    assert!(matches!(opened(&app).search_light(), LightSearch::Done));
}

#[test]
fn a_drawing_tells_all_of_an_edit() {
    let adjustments = json!({
        "exposure": 1, "clarity": 50, "sharpness": { "amount": 40 }, "vignette": { "amount": -50 }, "grain": { "amount": 30, "size": 60 },
    });
    let crop = json!({ "left": 0, "top": 0, "width": 0.5, "height": 1 });
    let server = with_pictures(&json!({ "adjustments": adjustments, "crop": crop }));
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!(editor.drawing(false).development.table.size, 33, "while something moves");
    let drawing = editor.drawing(true);
    let Development { table, exposure, clarity, even_light, .. } = drawing.development;
    assert_eq!((table.size, exposure, clarity, even_light), (65, 1.0, 0.5, 0.0));
    assert_eq!((drawing.framing.width, drawing.framing.height), (4, 4), "half of eight by four");
    assert!(drawing.corners.is_some_and(|corners| corners.depth > 0.0));
    let shape = GrainShape { size: 60.0, roughness: 50.0 };
    assert_eq!((drawing.grain, drawing.grain_amount, drawing.needs_negative), (Some(shape), 0.3, false));
    assert_eq!(editor.grain(shape, 4, 4).expect("a pattern").len(), 4 * 4 * 4);

    let plain = editor.plain_drawing();
    assert_eq!((plain.framing, plain.corners, plain.grain), (drawing.framing, None, None));
    assert!(plain.development.exposure == 0.0 && !plain.needs_negative);

    editor.reset();
    assert!(editor.drawing(true).needs_negative, "it is to be as sharp as its file again");
    editor.negative();
    assert!(!editor.drawing(true).needs_negative);
}

#[test]
fn a_photo_gets_all_its_colours_when_the_server_has_them() {
    let server = with_pictures(&json!({ "adjustments": { "sharpness": { "amount": 40 } } }));
    let app = refreshed(&server);
    let editor = opened(&app);
    let wide = format!("/api/assets/{PHOTO}/unedited/preview");
    answers_once(&server, &wide, making());
    server.answers("GET", &wide, drawn([90; 3]));
    assert_eq!((editor.widen(), editor.negative().is_wide()), (Widening::Making, false));
    assert_eq!((editor.widen(), editor.negative().is_wide()), (Widening::Widened, true));
    assert_eq!(editor.widen(), Widening::Done);
    assert!(!editor.drawing(false).needs_negative, "it is as sharp as the edit wants");
}

#[test]
fn a_photo_with_all_its_colours_still_has_what_its_masks_are_of() {
    let server = with_pictures(&brighter_subject("subject"));
    server.answers("GET", &map_address(), left_half());
    let editor = opened(&refreshed(&server));
    server.answers("GET", &format!("/api/assets/{PHOTO}/unedited/preview"), drawn([90; 3]));
    assert_eq!(editor.widen(), Widening::Widened);
    assert!(editor.drawing(true).development.masks.remove(0).subject.is_some());
}

/// The server with a photo whose file came with a RAW.
fn with_raw(further: &Value) -> Server {
    let mut photo = photo_with(&edit(further, "ready"));
    let mut raw = photo["resources"][0].clone();
    (raw["id"], raw["cameraRaw"]) = (json!("0197a5f2-7c1b-7000-8000-000000000009"), json!(true));
    (photo["takenByContributor"], photo["traits"]) = (json!(true), json!({}));
    photo["resources"].as_array_mut().expect("resources").push(raw);
    let server = with_pictures(&json!({}));
    let info =
        json!({ "version": "0.9.0", "needsSetup": false, "passkeys": true, "editing": elea_protocol::RAW_SINCE });
    for (address, answer) in [("server", info), ("sync", synced(&photo, &[], &[]))] {
        let answer = ResponseTemplate::new(200).set_body_json(answer);
        let given = Mock::given(path(format!("/api/{address}"))).respond_with(answer).with_priority(1);
        server.runtime.block_on(given.mount(&server.mock));
    }
    server.answers("GET", &format!("{}/picture", light()), drawn([60; 3]));
    server
}

fn light() -> String {
    format!("/api/assets/{PHOTO}/sensor-light")
}

/// How the camera of the cases of the core makes its pictures.
fn rendered() -> ResponseTemplate {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../color/raw-cases.json");
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(file).expect("the cases")).expect("cases");
    let told = json!({ "state": "ready", "process": 1, "rendering": cases["rendering"] });
    ResponseTemplate::new(200).set_body_json(told)
}

#[test]
fn an_edit_from_the_light_of_the_sensor_opens_with_that_alone() {
    let server = with_raw(&json!({
        "raw": 1, "adjustments": { "temperature": 40, "exposure": -1, "process": 2, "sharpness": { "amount": 40 } },
    }));
    let app = refreshed(&server);
    answers_once(&server, &light(), ResponseTemplate::new(503));
    assert_eq!(lock_in(&app), Some(EditLock::LightAway), "nobody can say whether there is light");
    answers_once(&server, &light(), making());
    assert!(matches!(app.engine.open_editor(only_photo(&app)), Ok(Opening::Making)));
    answers_once(&server, &light(), rendered());

    for from in ["the server", "what is kept"] {
        let editor = opened(&app);
        assert!(!editor.state().is_changed, "{from}");
        let development = editor.drawing(true).development;
        let relight = development.relight.expect("a change of the light");
        assert!(development.is_lit && relight.size == 65 && relight != development.table, "{from}");
        let codes = editor.negative().codes().expect("the light");
        assert_eq!((codes.width, codes.height), (8, 4), "{from}");

        editor.set_amount(Amount::Sharpness, 80.0);
        editor.let_go();
        assert_eq!(editor.negative().codes(), Some(codes.clone()), "behind a sharper photo");
        server.answers("GET", &format!("/api/assets/{PHOTO}/unedited/preview"), drawn([90; 3]));
        editor.widen();
        assert!(editor.negative().is_wide() && editor.negative().codes() == Some(codes), "and behind a wider one");
        assert!(editor.drawing(false).development.is_lit && !editor.plain_drawing().development.is_lit);
    }
}

#[test]
fn an_edit_from_light_that_is_of_no_use_goes_on_from_the_picture() {
    let server = with_raw(&json!({ "raw": 1, "adjustments": { "temperature": 40 } }));
    let app = refreshed(&server);
    let refused = ResponseTemplate::new(200).set_body_json(json!({ "state": "refused", "reason": "unlike" }));
    server.answers("GET", &light(), refused);
    let editor = opened(&app);
    assert!(editor.negative().codes().is_none() && !editor.drawing(true).development.is_lit);
    assert!(editor.amount(Amount::Temperature) > 40.0, "its steps are shorter there");
    editor.set_amount(Amount::Contrast, 10.0);
    editor.save().expect("saved");
    let saved = json!(app.engine.library.shown_state(only_photo(&app)).expect("the edit"));
    assert!(saved.get("raw").is_none(), "{saved}");
}

#[test]
fn a_photo_keeps_all_its_colours_while_it_is_sharpened() {
    let server =
        with_edited(&edit(&json!({ "adjustments": { "sharpness": { "amount": 40 }, "noise": 40 } }), "pending"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), pictured((1600, 1200), [120; 3]));
    server.answers("GET", &format!("/api/assets/{PHOTO}/unedited/preview"), drawn([90; 3]));
    let app = refreshed(&server);
    let editor = opened(&app);
    editor.reset();
    editor.negative();
    editor.undo();
    std::thread::scope(|scope| {
        scope.spawn(|| editor.negative());
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(editor.widen(), Widening::Widened);
    });
    assert!(editor.negative().is_wide());
}

fn offers(app: &App) -> Vec<LookOffer> {
    app.engine.look_offers().expect("offers").offers
}

/// What an offer becomes on the photo, with nothing in the way.
fn fitted(editor: &PhotoEditor, offer: &str) -> Arc<FittedLook> {
    let Fitted { look, tile, problem } = editor.fit(offer.into(), 2).expect("an answer").expect("the offer");
    let tile = tile.expect("a tile");
    assert_eq!((problem, tile.width, tile.height), (None, 2, 2));
    look.expect("a look")
}

/// The server of [`with_pictures`] with the small picture looks are fitted by.
fn with_looks(further: &Value) -> Server {
    let server = with_pictures(further);
    server.answers("GET", &format!("/api/assets/{PHOTO}/thumbnail"), drawn([120; 3]));
    server
}

#[test]
fn a_look_takes_the_place_of_the_one_before_and_leaves_the_rest() {
    let crop = json!({ "left": 0, "top": 0, "width": 0.5, "height": 1 });
    let server = with_looks(&json!({ "adjustments": { "exposure": 1 }, "crop": crop }));
    let app = refreshed(&server);
    let editor = opened(&app);
    let (before, framing) = (editor.drawing(true).development.table, editor.drawing(true).framing);
    assert_eq!(editor.look(), None);

    let (clear, golden) = (fitted(&editor, "look:clear"), fitted(&editor, "look:golden"));
    assert!(editor.lay(&clear, 100.0) && editor.fits(&golden), "a look changes nothing of what others are laid on");
    assert!(editor.lay(&golden, 100.0));
    editor.set_strength(40.0);
    editor.set_strength(30.0);
    editor.let_go();
    let look = editor.look().expect("the look");
    assert_eq!((look.offer.as_deref(), look.strength), (Some("look:golden"), 30.0));
    assert!(look.is_mixable && !look.is_exact);
    editor.lay_exactly();
    assert!(editor.look().is_some_and(|look| look.is_exact));
    editor.undo();

    editor.save().expect("saved");
    let again = opened(&app);
    assert_eq!(again.look(), Some(look));
    assert_eq!(again.drawing(true).framing, framing);
    assert_ne!(again.drawing(true).development.table, before);
    again.remove_look();
    assert_eq!((again.look(), again.drawing(true).development.table), (None, before), "its own light is as it was");

    editor.undo();
    assert_eq!(editor.look().map(|look| look.strength), Some(100.0), "a drag is one step");
    editor.undo();
    assert_eq!(editor.look().and_then(|look| look.offer).as_deref(), Some("look:clear"));
    editor.reset();
    assert!(!editor.fits(&golden) && !editor.lay(&golden, 100.0) && editor.look().is_none());
}

#[test]
fn a_look_is_laid_on_as_it_is_until_it_can_be_fitted() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    let Fitted { look, tile, problem } = editor.fit("look:clear".into(), 2).expect("an answer").expect("the offer");
    assert!(look.is_some() && tile.is_some() && problem.is_some());
    assert!(look.is_some_and(|look| editor.lay(&look, 100.0)) && editor.look().is_some_and(|look| look.is_exact));
    let Fitted { look, tile, .. } = editor.fit("auto".into(), 2).expect("an answer").expect("the offer");
    assert!(look.is_none() && tile.is_none(), "the correction is nothing but fitted");
    assert!(editor.fit("look:gone".into(), 2).expect("an answer").is_none());
    assert_eq!(editor.plain_tile(3).expect("a tile").width, 3);
}

#[test]
fn presets_are_told_kept_and_made() {
    let server = with_looks(&json!({ "adjustments": { "exposure": 1, "contrast": 20 } }));
    let app = refreshed(&server);
    let built_in = offers(&app);
    assert_eq!(built_in[0], LookOffer { id: "auto".into(), kind: LookKind::Correction });
    assert!(built_in.iter().skip(1).all(|offer| matches!(offer.kind, LookKind::BuiltIn { .. })));

    let id = "0197a5f2-7c1b-7000-8000-0000000000bb";
    let preset = json!({
        "id": id, "name": "Evening", "group": "Film", "adjustments": { "contrast": 20 },
        "notes": [{ "kind": "profile", "detail": "Camera" }], "createdAt": "2026-12-24T18:30:00Z",
    });
    let later = json!({ "id": PHOTO, "name": "Later", "group": null, "adjustments": { "haze": 3 }, "notes": [] });
    let presets = ResponseTemplate::new(200).set_body_json(json!([preset, later]));
    // Before the none there are at first.
    let presets = Mock::given(method("GET")).and(path("/api/presets")).respond_with(presets).with_priority(1);
    server.runtime.block_on(presets.mount(&server.mock));
    server.answers("POST", "/api/presets", ResponseTemplate::new(201).set_body_json(&preset));
    let editor = opened(&app);
    editor.create_preset(" Evening ".into(), Some("Film".into()), false).expect("made");
    app.wait_for(|event| *event == Event::PresetsChanged);
    let LookOffers { offers, later } = app.engine.look_offers().expect("offers");
    let notes = vec![PresetNote { kind: PresetNoteKind::Profile, detail: Some("Camera".into()) }];
    let kind = LookKind::Preset { name: "Evening".into(), group: Some("Film".into()), notes };
    assert_eq!((offers.last(), later), (Some(&LookOffer { id: id.into(), kind }), 1));
    let sent = server.runtime.block_on(server.mock.received_requests()).expect("requests");
    let sent = sent.iter().find(|request| request.method == "POST" && request.url.path() == "/api/presets");
    let sent: Value = sent.expect("a request").body_json().expect("a preset");
    assert_eq!(sent, json!({ "name": "Evening", "group": "Film", "adjustments": { "contrast": 20.0 } }));

    assert!(editor.lay(&fitted(&editor, id), 100.0));
    assert_eq!(editor.look().and_then(|look| look.name).as_deref(), Some("Evening"));
    server.runtime.block_on(server.mock.reset());
    let full = json!({ "error": "too_many_presets", "message": "" });
    server.answers("POST", "/api/presets", ResponseTemplate::new(409).set_body_json(full));
    assert_eq!(editor.create_preset("Night".into(), None, true), Err(Problem::TooManyPresets));
    server.runtime.block_on(server.mock.reset());
    server.answers("POST", "/api/presets", ResponseTemplate::new(503));
    assert_eq!(editor.create_preset("Night".into(), None, true), Err(Problem::UnreachableNearby));
}

#[test]
fn a_preset_of_exposure_alone_has_to_be_whole() {
    for (adjustments, has_more) in [
        (json!({ "exposure": 1, "temperature": 10, "process": 2 }), false),
        (json!({ "exposure": 1, "contrast": 5 }), true),
    ] {
        let server = with_pictures(&json!({ "adjustments": adjustments }));
        assert_eq!(opened(&refreshed(&server)).has_more_than_exposure(), has_more, "{adjustments}");
    }
}

fn at(from: f64, to: f64) -> CurvePoint {
    CurvePoint { from, to }
}

#[test]
fn a_tone_curve_is_bent_by_its_points() {
    let server = with_pictures(&json!({}));
    let app = refreshed(&server);
    let editor = opened(&app);
    let straight = editor.curve(Channel::All);
    assert_eq!(straight.points, [at(0.0, 0.0), at(255.0, 255.0)]);
    assert_eq!((straight.line.first(), straight.line.last()), (straight.points.first(), straight.points.last()));

    assert_eq!(editor.add_curve_point(Channel::Red, at(100.0, 120.0)), Some(1));
    editor.move_curve_point(Channel::Red, 1, at(300.0, 140.0));
    editor.let_go();
    assert_eq!(editor.curve(Channel::Red).points[1], at(251.0, 140.0));
    assert_eq!(editor.curve(Channel::All), straight, "each channel has its own");
    assert_eq!(editor.add_curve_point(Channel::Red, at(253.0, 10.0)), None, "there is no room");
    assert!(editor.has_section(EditSection::Curves) && !editor.has_section(EditSection::Grading));
    editor.reset_section(EditSection::Curves);
    assert!(!editor.has_section(EditSection::Curves));
    editor.undo();
    editor.undo();
    assert!(!editor.state().can_undo, "setting and dragging a point is one step");

    assert_eq!(editor.split_curve(Channel::All), Some(1));
    for index in [0, 2, u32::MAX] {
        editor.remove_curve_point(Channel::All, index);
        assert_eq!(editor.curve(Channel::All).points.len(), 3, "the ends stay");
    }
    editor.remove_curve_point(Channel::All, 1);
    assert_eq!(editor.curve(Channel::All), straight);

    while editor.can_split_curve(Channel::Blue) {
        editor.split_curve(Channel::Blue).expect("there was room");
    }
    assert_eq!(editor.split_curve(Channel::Blue), None);
    assert!(editor.can_split_curve(Channel::Green));
}

/// The server with one cropped photo that has one colour all over.
fn plain(colour: [u8; 3]) -> Server {
    let crop = json!({ "left": 0.5, "top": 0.5, "width": 0.5, "height": 0.5 });
    let server = with_edited(&edit(&json!({ "crop": crop }), "pending"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn(colour));
    server
}

#[test]
fn the_white_balance_is_taken_from_a_place_in_the_crop() {
    let server = plain([140, 120, 100]);
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!(editor.pick_white(1.5, 0.5), Picking::Beside);
    assert_eq!(editor.pick_white(0.9, 0.9), Picking::Picked);
    assert!(editor.amount(Amount::Temperature) < 0.0, "what was too warm gets colder");
    editor.undo();
    assert!(!editor.state().can_undo, "temperature and tint are one step");

    for (colour, problem) in
        [([255, 255, 255], Picking::TooBright), ([0, 0, 0], Picking::TooDark), ([30, 30, 220], Picking::TooColourful)]
    {
        let server = plain(colour);
        let app = refreshed(&server);
        let editor = opened(&app);
        assert_eq!(editor.pick_white(0.5, 0.5), problem);
        assert!(!editor.state().is_changed);
    }
}

#[test]
fn a_colour_in_the_photo_is_changed_by_its_ranges() {
    let server = plain([200, 60, 50]);
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!(editor.aim(ColourPart::Saturation, -0.9, 3.0), []);
    let ranges = editor.aim(ColourPart::Saturation, 0.5, 0.5);
    assert_eq!(ranges.first(), Some(&ColourRange::Red));
    let amount = Amount::Range { range: ColourRange::Red, part: ColourPart::Saturation };
    for by in [-10.0, -30.0] {
        editor.move_aimed(by);
        assert_eq!(editor.amount(amount), by, "from where it was, not from the last move");
    }
    editor.let_go();
    editor.undo();
    assert!(!editor.state().can_undo && editor.amount(amount) == 0.0);

    let server = plain([120; 3]);
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!(editor.aim(ColourPart::Hue, 0.5, 0.5), []);
    editor.move_aimed(20.0);
    assert!(!editor.state().is_changed, "there is nothing to hold");
}

#[test]
fn the_file_of_a_photo_comes_as_it_is_if_the_phone_reads_that() {
    let server = with_pictures(&json!(null));
    let app = refreshed(&server);
    let editor = opened(&app);
    let unedited = || editor.unedited(vec!["image/heic".into()]);
    assert!(unedited().is_err(), "nobody has it yet");
    let path = format!("/api/assets/{PHOTO}/resources/0197a5f2-7c1b-7000-8000-000000000001/original");
    answers_once(&server, &path, ResponseTemplate::new(200).set_body_bytes(*b"heic"));
    for asked in ["first", "again"] {
        assert_eq!(unedited(), Ok(Unedited::File { bytes: b"heic".to_vec() }), "{asked}");
    }
}

#[test]
fn another_file_comes_as_the_server_makes_it_which_may_take_a_moment() {
    let server = with_pictures(&json!(null));
    let app = refreshed(&server);
    let editor = opened(&app);
    let unedited = || editor.unedited(vec!["image/jpeg".into()]);
    let path = format!("/api/assets/{PHOTO}/unedited");
    answers_once(&server, &path, making());
    server.answers("GET", &path, ResponseTemplate::new(200).set_body_bytes(*b"jpeg"));
    assert_eq!(unedited(), Ok(Unedited::Making));
    assert_eq!(unedited(), Ok(Unedited::File { bytes: b"jpeg".to_vec() }));
}

#[test]
fn a_part_is_drawn_as_in_the_whole_picture() {
    let (width, height) = (300_u32, 200_u32);
    let pixels: Vec<u8> = (0..width * height * 4).map(|at| (at.wrapping_mul(2_654_435_761) >> 25) as u8 | 1).collect();
    let cut = |area: PixelArea| -> ReadPixels {
        let row = |row: u32| (row * width + area.left) as usize * 4..(row * width + area.right) as usize * 4;
        ReadPixels { area, pixels: (area.top..area.bottom).flat_map(|at| pixels[row(at)].to_vec()).collect() }
    };
    let ground = |area| close_up_ground(cut(area), width, height).expect("a part of it");
    let whole = PixelArea { left: 0, top: 0, right: width, bottom: height };
    let part = PixelArea { left: 130, top: 90, right: 180, bottom: 120 };
    let refinement = Refinement { sharpness: 70.0, radius: 2.0, protection: 20.0, noise: 60.0, colour_noise: 60.0 };
    let spot = json!({ "radius": 0.02, "pieces": [{ "points": [[0.5, 0.35]], "from": [-0.4, -0.25] }] });
    let edit = elea_library::Settings::of(edit(&json!({ "retouch": [spot] }), "")["settings"].clone());
    let retouch = Retouch(edit.expect("an edit").retouching());
    for scale in [1.0, 0.5] {
        let needed = needed_to_refine(part, width, height, scale).expect("a part of it");
        assert!(needed != whole && needed.left.is_multiple_of(16) && needed.top.is_multiple_of(16));
        let (some, all) = (ground(needed), ground(whole));
        let others = some.needed(&retouch);
        assert_eq!((others.len(), all.needed(&retouch)), (1, vec![]));
        assert!(some.retouched(&retouch, vec![]).is_none(), "nobody read what the spot shows");
        let healed = some.retouched(&retouch, others.into_iter().map(cut).collect()).expect("all it takes");
        let whole_healed = all.retouched(&retouch, vec![]).expect("all it takes");
        let drawn = [&some, &healed].map(|ground| ground.pixels(part, Some(refinement), scale).expect("the part"));
        assert_eq!(drawn[0], all.pixels(part, Some(refinement), scale).expect("the part"));
        assert_eq!(drawn[1], whole_healed.pixels(part, Some(refinement), scale).expect("the part"));
        assert_ne!(drawn[0], drawn[1]);
        assert!(drawn[0] != cut(part).pixels && some.pixels(part, None, scale) == Some(cut(part).pixels));
        assert_eq!(ground(part).pixels(part, Some(refinement), scale), None, "there is not enough around it");
    }
    let beyond = PixelArea { right: width + 1, ..part };
    assert_eq!(needed_to_refine(beyond, width, height, 1.0), None);
    assert!(close_up_ground(ReadPixels { area: beyond, ..cut(part) }, width, height).is_none());
}

/// A wall that gets brighter to the right, with a red pupil and dark dust on it.
fn dusty(light: u8) -> ResponseTemplate {
    let is_near = |x: u32, y: u32, [across, down]: [u32; 2]| x.abs_diff(across).max(y.abs_diff(down)) < 5;
    let wall = image::RgbImage::from_fn(400, 200, |x, y| {
        let wall = light + u8::try_from(x / 8).expect("a byte");
        image::Rgb(match () {
            () if is_near(x, y, [100, 60]) => [10; 3],
            () if is_near(x, y, [300, 100]) => [200, 40, 50],
            () => [wall; 3],
        })
    });
    let mut jpeg = Cursor::new(Vec::new());
    wall.write_to(&mut jpeg, image::ImageFormat::Jpeg).expect("a picture");
    ResponseTemplate::new(200).set_body_raw(jpeg.into_inner(), "image/jpeg")
}

#[test]
fn spots_and_eyes_are_drawn_in_the_photo_and_spots_in_the_light_behind_it() {
    let further = json!({
        "raw": 1, "adjustments": { "temperature": 40, "process": 2 },
        "retouch": [{ "radius": 0.03, "pieces": [{ "points": [[0.25, 0.15]], "from": [0.1, 0.1] }] }],
        "eyes": [{ "at": [0.75, 0.25], "radius": 0.02, "least": 1.5 }],
    });
    let server = with_raw(&further);
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), dusty(100));
    server.answers("GET", &format!("/api/assets/{PHOTO}/unedited/preview"), dusty(90));
    server.answers("GET", &format!("{}/picture", light()), dusty(60));
    server.answers("GET", &light(), rendered());
    let editor = opened(&refreshed(&server));
    let retouching = elea_library::Settings::of(edit(&further, "")["settings"].clone()).expect("an edit").retouching();
    let healed = |Picture { width, height, pixels, .. }: Picture, retouching: &elea_editing::Retouching| {
        let mut image = elea_editing::Image { width, height, pixels };
        elea_editing::retouch(&mut image, retouching);
        image.pixels
    };
    let needs = || (editor.drawing(true).needs_retouch, editor.drawing(true).needs_negative);
    let drawn = || (editor.negative().picture().pixels, editor.negative().codes().expect("the light").pixels);
    assert_eq!(needs(), (false, false));
    let (shown, sensor, retouch) = (drawn(), editor.drawing(true).sensor, editor.retouch());

    editor.reset();
    assert_eq!(needs(), (true, false));
    assert_eq!(editor.drawing(true).sensor, sensor, "the codes are the same until the photo is drawn");
    let (file, codes) = (editor.negative().picture(), editor.negative().codes().expect("the light"));
    assert_eq!(needs(), (false, false));
    assert_ne!(editor.drawing(true).sensor, sensor);
    assert!(!editor.retouch().is_same(Arc::clone(&retouch)));
    assert_eq!(shown.0, healed(file, &retouching));
    let spots = elea_editing::Retouching { eyes: vec![], ..retouching.clone() };
    assert_eq!(shown.1, healed(codes, &spots), "an eye is no light");

    editor.undo();
    assert!(editor.retouch().is_same(retouch) && drawn() == shown);
    let sensor = editor.drawing(true).sensor;
    editor.set_amount(Amount::Sharpness, 40.0);
    editor.let_go();
    assert_eq!(needs(), (false, true));
    assert_eq!((drawn().1, editor.drawing(true).sensor), (shown.1.clone(), sensor), "behind a sharper photo");
    editor.undo();

    assert_eq!(editor.widen(), Widening::Widened);
    let wide = drawn();
    assert_eq!((wide.1, editor.drawing(true).sensor), (shown.1, sensor), "and behind a wider one");
    editor.reset();
    assert_eq!(wide.0, healed(editor.negative().picture(), &retouching));
}

#[test]
fn a_drawing_tells_how_sharp_it_is_to_be() {
    let server = with_pictures(&json!({ "adjustments": { "sharpness": { "amount": 40 } } }));
    let app = refreshed(&server);
    let editor = opened(&app);
    let sharp = editor.drawing(false).refinement.expect("it is sharper");
    assert_eq!((sharp.sharpness, sharp.noise, sharp.colour_noise), (40.0, 0.0, 0.0));
    editor.set_amount(Amount::Sharpness, 0.0);
    assert_eq!(editor.drawing(false).refinement, None);
}

/// Names the map below, as its SHA-256.
const LEFT: &str = "3becfef5f8b3aff37987bb2be14407b51d8d9a172e4c8776746248dfb0b9e293";

/// The subject is the left half of the photo: a PNG of 8 by 4 cells.
fn left_half() -> ResponseTemplate {
    let map = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x08\x00\x00\x00\x04\x08\x00\x00\x00\x00\x96\xa6!,\x00\x00\x00\x10\
        IDATx\xdac\xf8\x0f\x04\x0c \x80\x9b\x01\x00>\xf3\x0f\xf1t\x08)\x9e\x00\x00\x00\x00IEND\xaeB`\x82";
    ResponseTemplate::new(200).set_body_raw(map, "image/png")
}

fn map_address() -> String {
    format!("/api/assets/{PHOTO}/subject/{LEFT}")
}

/// Names the map below.
const WHOLE: &str = "ab7dce3ef6284b38f15b65f4973f44ebdedd0eaa3680afb4879d84c43fbf7877";

/// All of the photo, in as many cells.
fn all_of_it() -> ResponseTemplate {
    let map = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x08\x00\x00\x00\x04\x08\x00\x00\x00\x00\x96\xa6!,\x00\x00\x00\x0e\
        IDATx\xdac\xf8\x0f\x05\x0c\xb8\x19\x00>\x02\x1f\xe1{:<\xb6\x00\x00\x00\x00IEND\xaeB`\x82";
    ResponseTemplate::new(200).set_body_raw(map, "image/png")
}

fn whole_address() -> String {
    format!("/api/assets/{PHOTO}/subject/{WHOLE}")
}

/// An edit that makes what the server found in the photo much brighter.
fn brighter_subject(kind: &str) -> Value {
    json!({ "masks": [{ "subject": { "map": LEFT, "kind": kind }, "adjustments": { "exposure": 5 } }] })
}

#[test]
fn masks_of_what_the_server_found_open_with_their_map_and_then_without_the_server() {
    for kind in ["subject", "sky", "person", "everyone"] {
        let server = with_pictures(&brighter_subject(kind));
        server.answers("GET", &map_address(), left_half());
        let app = refreshed(&server);
        let of = |editor: &PhotoEditor| {
            let layer = editor.drawing(true).development.masks.remove(0);
            layer.subject.expect("what it is of")
        };
        let editor = opened(&app);
        let found = of(&editor);
        let Texels { width, height, halves } = found.edges();
        assert_eq!(halves.len(), (width * height * 8) as usize);
        let Cells { bytes, .. } = editor.drawing(true).development.masks[0].cover.cells();
        assert!(bytes.as_chunks().0.iter().all(|cell| *cell == [0, 255]), "none of it beside the {kind}");
        assert!(of(&editor).is_same(&found));

        server.runtime.block_on(server.mock.reset());
        server.answers("POST", "/api/commands", ResponseTemplate::new(503));
        assert_eq!(lock_in(&app), None, "the {kind} is kept");
    }
}

#[test]
fn a_photo_says_whether_the_map_of_a_mask_may_still_come() {
    let missing = ResponseTemplate::new(404).set_body_json(json!({ "error": "map_not_found", "message": "" }));
    for (answer, lock) in [(missing, EditLock::MapGone), (ResponseTemplate::new(503), EditLock::MapAway)] {
        let server = with_pictures(&brighter_subject("subject"));
        answers_once(&server, &map_address(), answer);
        server.answers("GET", &map_address(), left_half());
        let app = refreshed(&server);
        assert_eq!(lock_in(&app), Some(lock));
        assert_eq!(lock_in(&app), None, "it was here the next time");
    }
}

#[test]
fn a_photo_is_not_shown_without_a_mask_whose_map_is_missing() {
    let server = with_pictures(&brighter_subject("subject"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/thumbnail"), drawn([100; 3]));
    answers_once(&server, &map_address(), ResponseTemplate::new(503));
    server.answers("GET", &map_address(), left_half());
    let app = refreshed(&server);
    let key = only_photo(&app);
    assert!(app.engine.picture(key, PictureSize::Tile).is_err());
    assert!(app.engine.kept_picture(key, PictureSize::Tile).expect("an answer").is_none_or(|kept| kept.stands_in));
    let shown = app.engine.picture(key, PictureSize::Tile).expect("the picture");
    let at = |column: usize| shown.pixels[column * 4];
    assert!(at(0) > 200 && at(7).abs_diff(100) < 4, "drawn here until the server has done it: {:?}", shown.pixels);
    assert!(!shown.stands_in);
}

/// What `does` leaves behind in an app that draws no masks of what the server found. Of a photo that the server has yet to
/// draw it stores the shape of the server's picture.
fn before_the_update<T>(
    server: &Server,
    vault: &Arc<MemoryVault>,
    does: impl FnOnce(&App) -> T,
) -> (tempfile::TempDir, T) {
    let app = App::open(vault);
    app.sign_in(&server.mock.uri()).expect("sign in");
    app.wait_for(|event| *event == Event::RefreshFinished);
    let done = does(&app);
    let App { engine, directory, .. } = app;
    drop(engine);
    let store = rusqlite::Connection::open(directory.path().join("data/library.sqlite3")).expect("the store");
    let photos = store.execute("UPDATE assets SET made = 0, ratio = server_ratio", []).expect("as it was");
    assert_eq!(photos, 1);
    (directory, done)
}

/// The settings the only command so far sent.
fn sent_edit(server: &Server) -> Value {
    let requests = server.runtime.block_on(server.mock.received_requests()).expect("recorded");
    let mut commands = requests.iter().filter(|request| request.url.path() == "/api/commands");
    let sent: Value = commands.next().expect("a command").body_json().expect("JSON");
    assert!(commands.next().is_none());
    sent["command"]["edit"].clone()
}

#[test]
fn an_edit_from_before_an_update_opens_after_it_and_is_saved_with_all_there_is() {
    let mut further = brighter_subject("person");
    further["crop"] = json!({ "left": 0, "top": 0, "width": 0.5, "height": 1 });
    let server = with_pictures(&further);
    let vault = Arc::default();
    let shown = |app: &App| app.engine.library.shown_state(only_photo(app)).expect("the photo").expect("an edit");
    let (directory, before) = before_the_update(&server, &vault, shown);

    is_back(&server, &edit(&further, "pending"));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    server.answers("GET", &map_address(), left_half());
    let app = App::open_in(directory, &vault);
    assert_eq!(shown(&app), before);
    let editor = opened(&app);
    editor.set_amount(Amount::Contrast, 20.0);
    editor.save().expect("saved");
    let after = shown(&app);
    assert_eq!((after.masks(), after.adjustments().contrast), (before.masks(), 20.0));
    app.wait_for(|_| app.engine.unsent_changes() == Ok(0));
    let sent = sent_edit(&server);
    assert_eq!((&sent["masks"], &sent["adjustments"]["contrast"]), (&json!(after)["masks"], &json!(20.0)), "{sent}");
}

#[test]
fn a_photo_turned_offline_before_an_update_keeps_its_masks_after_it() {
    let server = with_pictures(&brighter_subject("subject"));
    let vault = Arc::default();
    let (directory, before) = before_the_update(&server, &vault, |app| {
        is_away(&server);
        let (key, library) = (only_photo(app), &app.engine.library);
        library.turn(&[key], 1).expect("turned");
        library.shown_state(key).expect("the photo").expect("an edit")
    });
    assert_eq!((elea_library::Settings::geometry_of(Some(&before)).quarter_turns, before.masks().len()), (1, 1));

    let app = App::open_in(directory, &vault);
    let (key, library) = (only_photo(&app), &app.engine.library);
    assert_eq!(app.engine.unsent_changes(), Ok(1));
    assert_eq!(library.shown_state(key).expect("the photo").as_ref(), Some(&before));
    assert!(app.engine.open_editor(key).is_err(), "neither the photo nor the map is here");
    // It takes no changes yet, and is not reset, as the turn would be refused meanwhile.
    server.know_anna();
    tell(&server, &edit(&brighter_subject("subject"), "pending"), &[], &[], &[]);
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    server.answers("GET", &map_address(), left_half());
    let editor = opened(&app);
    assert_eq!(editor.drawing(false).framing.width, 4, "it lies on its side");
    assert!(editor.drawing(false).development.masks.remove(0).subject.is_some());
}

/// What the server says of itself while it finds the subject and the sky of photos, or nothing.
fn finding(finds: bool) -> ResponseTemplate {
    let info = json!({
        "version": "0.9.0", "needsSetup": false, "passkeys": true, "editing": elea_protocol::PERSONS_SINCE,
        "subjects": finds, "sky": finds, "persons": finds,
    });
    ResponseTemplate::new(200).set_body_json(info)
}

fn search_address() -> String {
    format!("/api/assets/{PHOTO}/subject")
}

fn refusing(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }))
}

/// The server with a photo of which it finds the left half, and what it says of itself.
fn with_found(info: ResponseTemplate) -> Server {
    let server = with_pictures(&json!({}));
    answers_first(&server, "GET", "/api/server", info);
    server.answers("POST", &search_address(), ResponseTemplate::new(200).set_body_json(json!({ "map": LEFT })));
    server.answers("GET", &map_address(), left_half());
    server
}

fn answers_first(server: &Server, verb: &str, address: &str, answer: ResponseTemplate) {
    let first = Mock::given(method(verb)).and(path(address)).respond_with(answer);
    server.runtime.block_on(first.with_priority(1).mount(&server.mock));
}

#[test]
fn what_the_server_finds_is_drawn_and_looked_for_once() {
    let server = with_found(finding(true));
    let app = refreshed(&server);
    let editor = opened(&app);
    assert_eq!((editor.offer(Sought::Subject), editor.knows(Sought::Subject, None)), (Offer::Ready, false));
    assert_eq!(editor.add_mask(NewMask::Subject), None, "it is not found yet");

    assert_eq!(editor.find(Sought::Subject, &SubjectSearch::new()), Finding::Found);
    assert!(editor.knows(Sought::Subject, None) && !editor.knows(Sought::Sky, None));
    assert!(!editor.state().can_undo, "nothing is made of it yet");
    assert_eq!((editor.add_mask(NewMask::Subject), editor.add_mask(NewMask::Background)), (Some(0), Some(1)));
    editor.set_mask_amount(0, Amount::Exposure, 2.0);
    let kinds: Vec<_> = editor.masks().masks.into_iter().map(|mask| mask.kind).collect();
    assert_eq!(kinds, [MaskKind::Subject, MaskKind::Background]);
    let of = |index| {
        let area = editor.mask_area(index).expect("an area");
        (area.bytes[0], area.bytes[area.width as usize - 1])
    };
    assert_eq!((of(0), of(1)), ((255, 0), (0, 255)));
    assert!(editor.drawing(true).development.masks.remove(0).subject.is_some());

    editor.save().expect("saved");
    server.runtime.block_on(server.mock.reset());
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));
    let again = opened(&app);
    assert!(again.knows(Sought::Subject, None), "a mask is of it");
    assert_eq!(again.add_mask(NewMask::Subject), Some(2));
}

#[test]
fn a_mask_is_of_one_thing_that_was_found_and_a_photo_of_two() {
    let server = with_found(finding(true));
    let app = refreshed(&server);
    let editor = opened(&app);
    for sought in [Sought::Subject, Sought::Sky] {
        assert_eq!(
            (editor.limit_for(sought, None), editor.find(sought, &SubjectSearch::new())),
            (None, Finding::Found)
        );
    }
    assert_eq!(editor.add_mask(NewMask::Sky), Some(0));
    assert_eq!(editor.limit_for(Sought::Subject, Some(0)), Some(MaskLimit::OtherSubject));
    assert_eq!(editor.add_shape(0, NewMask::AroundSky, MaskJoining::Add), Some(1));
    assert_eq!(editor.limit_for(Sought::Sky, Some(0)), None);
    assert_eq!(editor.add_shape(0, NewMask::Subject, MaskJoining::Add), None);
    let shapes: Vec<_> = editor.masks().masks.remove(0).shapes.into_iter().map(|shape| shape.kind).collect();
    assert_eq!(shapes, [MaskKind::Sky, MaskKind::AroundSky]);
}

#[test]
fn why_nothing_was_found_is_told_apart() {
    let refusals = [
        (refusing(409, "subjects_disabled"), SearchProblem::TurnedOff),
        (refusing(503, "model_not_ready"), SearchProblem::NoModel),
        (refusing(429, "too_many_subjects"), SearchProblem::Busy),
        (refusing(503, "not_enough_memory"), SearchProblem::NoMemory),
        (refusing(503, "originals_unavailable"), SearchProblem::OriginalsAway),
        (refusing(500, "subject_failed"), SearchProblem::Failed),
        (ResponseTemplate::new(503), SearchProblem::Offline),
    ];
    let nothing = ResponseTemplate::new(200).set_body_json(json!({ "map": null }));
    let refusals = refusals.map(|(answer, problem)| (answer, Finding::Failed { problem }));
    for (answer, finding) in refusals.into_iter().chain([(nothing, Finding::NothingClear)]) {
        let server = with_found(self::finding(true));
        answers_first(&server, "POST", &search_address(), answer);
        let app = refreshed(&server);
        let editor = opened(&app);
        assert_eq!(
            (editor.find(Sought::Sky, &SubjectSearch::new()), editor.knows(Sought::Sky, None)),
            (finding, false)
        );
    }
}

#[test]
fn a_search_that_somebody_gave_up_is_over() {
    let server = with_found(finding(true));
    let waits = ResponseTemplate::new(200).set_delay(Duration::from_secs(3600));
    answers_first(&server, "POST", &search_address(), waits);
    let app = refreshed(&server);
    let (editor, search) = (opened(&app), SubjectSearch::new());
    std::thread::scope(|scope| {
        let found = scope.spawn(|| editor.find(Sought::Subject, &search));
        search.stop();
        assert_eq!(found.join().expect("an answer"), Finding::Stopped);
    });
}

#[test]
fn what_cannot_be_looked_for_is_offered_to_nobody_who_could_not_change_that() {
    for (is_admin, offer) in [(false, Offer::None), (true, Offer::TurnedOff)] {
        let server = with_found(finding(false));
        let id = "0197a5f2-7c1b-7000-8000-000000000001";
        let me = json!({ "id": id, "username": "anna", "name": "Anna", "isAdmin": is_admin, "personalLibraryId": id });
        answers_first(&server, "GET", "/api/me", ResponseTemplate::new(200).set_body_json(me));
        let editor = opened(&refreshed(&server));
        let offers = [Sought::Subject, Sought::Sky, Sought::Person].map(|sought| editor.offer(sought));
        assert_eq!(offers, [offer, Offer::None, Offer::None], "{is_admin}");
    }
    let server = with_photo();
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), drawn([120; 3]));
    assert_eq!(opened(&refreshed(&server)).offer(Sought::Subject), Offer::None, "the server is too old");
}

/// Names the map below.
const RIGHT: &str = "bc1e0e9cf626b87031edee9a0ab290c4f15b12e8d8d349884844b57a6ec0f409";

/// Somebody in the last three of the 8 columns of a photo.
fn right_end() -> ResponseTemplate {
    let map = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x08\x00\x00\x00\x04\x08\x00\x00\x00\x00\x96\xa6!,\x00\x00\x00\x14\
        IDATx\x9ccd\x00\x81\xff\x0c\x0cL`\x06\x036\x06\x00\x1e\x96\x01\x07\xe1\xb3#z\x00\x00\x00\x00IEND\xaeB`\x82";
    ResponseTemplate::new(200).set_body_raw(map, "image/png")
}

fn persons_address() -> String {
    format!("/api/assets/{PHOTO}/persons")
}

/// The server with a photo in which it finds the first so many of two persons.
fn with_persons(count: usize) -> Server {
    let server = with_found(finding(true));
    let mut persons = vec![
        json!({ "map": LEFT, "left": 0, "top": 0, "width": 0.5, "height": 1 }),
        json!({ "map": RIGHT, "left": 0.625, "top": 0, "width": 0.375, "height": 1 }),
    ];
    persons.truncate(count);
    let answer = json!({ "persons": persons, "everyone": null });
    server.answers("POST", &persons_address(), ResponseTemplate::new(200).set_body_json(answer));
    server.answers("GET", &format!("/api/assets/{PHOTO}/subject/{RIGHT}"), right_end());
    server
}

fn who(editor: &PhotoEditor, index: Option<u32>) -> Vec<(String, Option<MaskLimit>, PersonSide)> {
    editor.persons(index).into_iter().map(|person| (person.map, person.limit, person.side)).collect()
}

#[test]
fn one_of_several_persons_is_chosen_for_a_mask() {
    let server = with_persons(2);
    let editor = opened(&refreshed(&server));
    let (one, other) = (|| NewMask::Person { map: LEFT.into() }, || NewMask::AroundPerson { map: RIGHT.into() });
    assert_eq!((editor.offer(Sought::Person), editor.knows(Sought::Person, None)), (Offer::Ready, false));
    assert_eq!((editor.persons(None), editor.add_mask(one())), (vec![], None), "they are not found yet");

    assert_eq!(editor.find(Sought::Person, &SubjectSearch::new()), Finding::Found);
    assert!(editor.knows(Sought::Person, None) && !editor.state().can_undo);
    assert_eq!(who(&editor, None), [(LEFT.into(), None, PersonSide::Left), (RIGHT.into(), None, PersonSide::Right)]);
    assert_eq!((editor.add_mask(one()), editor.add_mask(other())), (Some(0), Some(1)));
    let names: Vec<_> = editor.masks().masks.into_iter().map(|mask| (mask.kind, mask.number)).collect();
    assert_eq!(names, [(MaskKind::Person, 1), (MaskKind::AroundPerson, 2)]);
    let of = |index| {
        let area = editor.mask_area(index).expect("an area");
        (area.bytes[0], area.bytes[area.width as usize - 1])
    };
    assert_eq!((of(0), of(1)), ((255, 0), (255, 0)));
    assert_eq!(editor.add_mask(NewMask::Person { map: "ab".repeat(32) }), None, "nobody of them");
}

#[test]
fn only_persons_there_is_room_for_can_be_chosen() {
    let server = with_persons(2);
    let editor = opened(&refreshed(&server));
    for sought in [Sought::Person, Sought::Sky] {
        assert_eq!(editor.find(sought, &SubjectSearch::new()), Finding::Found);
    }
    let limits = |index| who(&editor, index).into_iter().map(|(_, limit, _)| limit).collect::<Vec<_>>();
    let (other, most) = (Some(MaskLimit::OtherSubject), Some(MaskLimit::Subjects { most: 2 }));
    assert_eq!(editor.add_mask(NewMask::Sky), Some(0));
    assert_eq!((limits(None), limits(Some(0))), (vec![None, None], vec![other, other]), "that one is of the sky");
    assert_eq!(editor.add_mask(NewMask::Person { map: RIGHT.into() }), Some(1));
    assert_eq!((limits(None), limits(Some(1))), (vec![most, None], vec![other, None]));
    assert_eq!(editor.limit_for(Sought::Person, None), None, "there is still one to choose");
    assert_eq!(
        [0, 1].map(|mask| editor.limit_for(Sought::Person, Some(mask))),
        [other, other],
        "nobody is left for these"
    );
    assert_eq!(editor.add_mask(NewMask::Circle), Some(2));
    assert_eq!(editor.limit_for(Sought::Person, Some(2)), None, "it is of nobody yet");
    assert_eq!(editor.add_mask(NewMask::Person { map: LEFT.into() }), None);
    assert_eq!(editor.add_shape(1, NewMask::AroundPerson { map: LEFT.into() }, MaskJoining::Add), None);
    assert_eq!(editor.add_shape(1, NewMask::AroundPerson { map: RIGHT.into() }, MaskJoining::Add), Some(1));
}

#[test]
fn persons_are_shown_where_the_photo_lies() {
    let server = with_persons(2);
    let editor = opened(&refreshed(&server));
    assert_eq!(editor.find(Sought::Person, &SubjectSearch::new()), Finding::Found);
    let area = editor.person_area(RIGHT).expect("an area");
    let row = &area.bytes[..area.width as usize];
    assert_eq!((row[0], row[row.len() / 2], row[row.len() - 1]), (0, 0, 255));
    let picture = editor.person_picture(RIGHT, 0.75, 240).expect("a picture");
    assert_eq!((picture.width, picture.height), (3, 4));
    assert!(picture.pixels[..3].iter().all(|channel| channel.abs_diff(120) < 3), "{:?}", picture.pixels);
    let small = editor.person_picture(LEFT, 0.75, 2).expect("a picture");
    assert_eq!((small.width, small.height), (2, 2), "all there is of the photo above and below them");
    assert_eq!((editor.person_area("ab"), editor.person_picture("ab", 0.75, 240)), (None, None));
    for person in editor.persons(None) {
        let MaskPoint { x, y } = person.middle.expect("they show");
        assert_eq!(editor.person_at(x, y), Some(person.map));
    }
    assert_eq!((editor.person_at(0.55, 0.5), editor.person_at(1.1, 0.5)), (None, None));

    editor.mirror();
    editor.let_go();
    assert_eq!(who(&editor, None), [(RIGHT.into(), None, PersonSide::Left), (LEFT.into(), None, PersonSide::Right)]);
    assert_eq!(editor.person_at(0.1, 0.5).as_deref(), Some(RIGHT));

    editor.grab_crop();
    editor.drag_crop(CropGrip { across: -1, down: 0 }, 150.0, 0.0);
    editor.let_go();
    let shown: Vec<_> = editor.persons(None).iter().map(|person| person.middle.is_some()).collect();
    assert_eq!(shown, [false, true]);
}

#[test]
fn a_photo_without_several_persons_has_nobody_to_choose() {
    for (count, finding) in [(0, Finding::NothingClear), (1, Finding::Alone)] {
        let server = with_persons(count);
        let editor = opened(&refreshed(&server));
        assert_eq!(editor.find(Sought::Person, &SubjectSearch::new()), finding);
        assert_eq!((editor.knows(Sought::Person, None), editor.persons(None)), (false, vec![]));
    }
    let server = with_persons(2);
    answers_first(&server, "POST", &persons_address(), refusing(429, "too_many_subjects"));
    let editor = opened(&refreshed(&server));
    let busy = Finding::Failed { problem: SearchProblem::Busy };
    assert_eq!(editor.find(Sought::Person, &SubjectSearch::new()), busy);
}

/// The server with a photo in one colour, the left half of which it takes for the sky.
fn with_sky(colour: [u8; 3]) -> Server {
    let server = with_found(finding(true));
    answers_first(&server, "GET", &format!("/api/assets/{PHOTO}/preview"), drawn(colour));
    server
}

fn look_for(editor: &PhotoEditor, sought: Sought) {
    assert_eq!(editor.find(sought, &SubjectSearch::new()), Finding::Found);
}

fn stage(editor: &PhotoEditor, improvement: Option<Improvement>, strength: u8) -> Arc<ImprovedStage> {
    match editor.improving(LEFT, improvement, strength) {
        Some(Improving::Stage { stage }) => stage,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_sky_is_improved_by_what_suits_it() {
    let server = with_sky([70, 130, 220]);
    let editor = opened(&refreshed(&server));
    let before = editor.improvable(Improved::Sky);
    let nothing = Improvable { map: None, is_of_persons: false, is_full: false, laid: None, choices: vec![] };
    assert_eq!((before, editor.improvement_starts(LEFT)), (nothing, None), "it is not found yet");
    assert!(editor.improving(LEFT, None, 50).is_none());

    look_for(&editor, Sought::Sky);
    assert_eq!(editor.improvable(Improved::Sky).map.as_deref(), Some(LEFT));
    let starts = editor.improvement_starts(LEFT).expect("a sky");
    assert_eq!(starts.iter().map(|start| start.improvement).collect::<Vec<_>>(), improvements_of(Improved::Sky));
    let Suit::Suits { strength } = starts[0].suit else { panic!("{starts:?}") };
    let unsuited = [Unsuited::NoClouds, Unsuited::OnlyBlue].map(|reason| Suit::Not { reason });
    assert_eq!([starts[1].suit, starts[2].suit], unsuited);

    let (plain, bluer) = (stage(&editor, None, 0), stage(&editor, Some(Improvement::Bluer), strength));
    assert!(!plain.is_same(&bluer) && plain.is_same(&stage(&editor, None, 0)));
    let [plain, bluer] = [plain, bluer].map(|stage| editor.improved_tile(&stage, 2).expect("a tile"));
    assert_eq!((bluer.width, bluer.height), (2, 2));
    assert!(bluer.pixels[0] < plain.pixels[0], "{:?} {:?}", bluer.pixels, plain.pixels);
    assert!(!editor.state().can_undo, "nothing was laid on yet");
}

#[test]
fn an_improvement_is_laid_on_turned_and_taken_away_beside_other_masks() {
    let server = with_sky([70, 130, 220]);
    let editor = opened(&refreshed(&server));
    look_for(&editor, Sought::Sky);
    assert_eq!(editor.add_mask(NewMask::Circle), Some(0));
    let laid = || editor.improvable(Improved::Sky).laid.map(|laid| (laid.improvement, laid.strength, laid.mask));

    editor.set_improvement_strength(Improved::Sky, 30);
    assert_eq!(laid(), None, "there is none to set");
    editor.improve(LEFT, Some(Improvement::Bluer), 40);
    assert_eq!(laid(), Some((Improvement::Bluer, 40, 1)));
    for strength in [55, 0] {
        editor.set_improvement_strength(Improved::Sky, strength);
    }
    editor.let_go();
    assert_eq!(laid(), Some((Improvement::Bluer, 1, 1)), "at 0 nothing would tell which one it is");
    editor.undo();
    assert_eq!(laid(), Some((Improvement::Bluer, 40, 1)), "a drag is one step and no part of the one before");

    editor.improve(LEFT, Some(Improvement::Dramatic), 200);
    assert_eq!(laid(), Some((Improvement::Dramatic, 100, 1)), "it takes the place of the other");
    editor.improve(LEFT, None, 0);
    assert_eq!((laid(), editor.masks().masks.len()), (None, 1));
    editor.improve("ab", Some(Improvement::Bluer), 40);
    assert_eq!(editor.masks().masks.len(), 1, "there is no such thing in the photo");
}

#[test]
fn an_improvement_is_known_again_and_changed_without_the_server() {
    let server = with_sky([70, 130, 220]);
    let app = refreshed(&server);
    let editor = opened(&app);
    look_for(&editor, Sought::Sky);
    editor.improve(LEFT, Some(Improvement::Bluer), 40);
    editor.save().expect("saved");
    server.runtime.block_on(server.mock.reset());
    server.answers("POST", "/api/commands", ResponseTemplate::new(503));

    let again = opened(&app);
    let state = again.improvable(Improved::Sky);
    assert_eq!(state.laid.map(|laid| (laid.improvement, laid.strength)), Some((Improvement::Bluer, 40)));
    assert_eq!(state.map.as_deref(), Some(LEFT));
    assert!(again.improvement_starts(LEFT).is_some());
    again.improved_tile(&stage(&again, None, 0), 2).expect("a tile");
}

#[test]
fn a_photo_that_is_full_says_what_is_in_the_way_of_an_improvement() {
    let server = with_sky([70, 130, 220]);
    let editor = opened(&refreshed(&server));
    look_for(&editor, Sought::Sky);
    while editor.add_mask(NewMask::Gradient).is_some() {}
    let made = editor.masks().masks.len();
    let Some(Improving::Full { limit: MaskLimit::Masks { .. } }) = editor.improving(LEFT, Some(Improvement::Bluer), 40)
    else {
        panic!("there is no room");
    };
    editor.improve(LEFT, Some(Improvement::Bluer), 40);
    assert_eq!(editor.masks().masks.len(), made);

    let server = with_persons(2);
    let editor = opened(&refreshed(&server));
    look_for(&editor, Sought::Person);
    for map in [LEFT, RIGHT] {
        editor.add_mask(NewMask::Person { map: map.into() });
    }
    look_for(&editor, Sought::Sky);
    let Improvable { map, is_full, .. } = editor.improvable(Improved::Sky);
    assert_eq!((map, is_full), (None, true), "its masks are of two others");
}

fn choices(editor: &PhotoEditor) -> Vec<(String, Option<PersonSide>, bool, bool)> {
    let all = editor.improvable(Improved::Subject).choices.into_iter();
    all.map(|one| (one.map, one.side, one.is_free, one.is_chosen)).collect()
}

#[test]
fn those_who_are_improved_are_chosen_of_several() {
    let server = with_persons(2);
    let editor = opened(&refreshed(&server));
    assert_eq!(editor.improvable(Improved::Subject).map, None, "nobody knows who is there");
    look_for(&editor, Sought::Person);
    let (left, right) = (Some(PersonSide::Left), Some(PersonSide::Right));
    assert_eq!(choices(&editor), [(LEFT.into(), left, true, true), (RIGHT.into(), right, true, false)]);
    let state = editor.improvable(Improved::Subject);
    assert!(state.is_of_persons && state.map.as_deref() == Some(LEFT));

    editor.choose_somebody(RIGHT);
    assert!(!editor.state().can_undo && choices(&editor)[1].3, "only the next one is of them");
    editor.improve(RIGHT, Some(Improvement::Brighter), 30);
    editor.choose_somebody(LEFT);
    let state = editor.improvable(Improved::Subject);
    let laid = state.laid.map(|laid| (laid.improvement, laid.strength));
    assert_eq!((state.map.as_deref(), laid), (Some(LEFT), Some((Improvement::Brighter, 30))), "it went over");
    assert_eq!(editor.masks().masks.len(), 1);
    editor.improve(LEFT, None, 0);
    assert_eq!(editor.improvable(Improved::Subject).map.as_deref(), Some(LEFT), "the next one is for the same");

    editor.mirror();
    editor.let_go();
    assert_eq!(choices(&editor), [(RIGHT.into(), left, true, false), (LEFT.into(), right, true, true)]);
}

#[test]
fn nobody_is_improved_whom_the_masks_have_no_room_for() {
    let server = with_persons(2);
    let sky = ResponseTemplate::new(200).set_body_json(json!({ "map": WHOLE }));
    answers_first(&server, "POST", &search_address(), sky);
    server.answers("GET", &whole_address(), all_of_it());
    let editor = opened(&refreshed(&server));
    for sought in [Sought::Person, Sought::Sky] {
        look_for(&editor, sought);
    }
    editor.add_mask(NewMask::Sky);
    editor.add_mask(NewMask::Person { map: RIGHT.into() });
    let free: Vec<_> =
        choices(&editor).into_iter().map(|(map, _, is_free, is_chosen)| (map, is_free, is_chosen)).collect();
    assert_eq!(free, [(LEFT.into(), false, false), (RIGHT.into(), true, true)]);
    assert!(matches!(
        editor.improving(LEFT, Some(Improvement::Brighter), 30),
        Some(Improving::Full { limit: MaskLimit::Subjects { most: 2 } })
    ));
    editor.improve(RIGHT, Some(Improvement::Brighter), 30);
    editor.choose_somebody(LEFT);
    let laid = editor.improvable(Improved::Subject);
    assert_eq!(laid.map.as_deref(), Some(RIGHT), "it stays with whom there is room for");
}

#[test]
fn all_persons_are_improved_together_and_the_subject_without_any() {
    let server = with_persons(2);
    let persons = json!({
        "persons": [
            { "map": LEFT, "left": 0, "top": 0, "width": 0.5, "height": 1 },
            { "map": RIGHT, "left": 0.625, "top": 0, "width": 0.375, "height": 1 },
        ],
        "everyone": WHOLE,
    });
    answers_first(&server, "POST", &persons_address(), ResponseTemplate::new(200).set_body_json(persons));
    server.answers("GET", &whole_address(), all_of_it());
    let editor = opened(&refreshed(&server));
    look_for(&editor, Sought::Person);
    assert_eq!(choices(&editor)[0], (WHOLE.into(), None, true, true));
    assert_eq!(editor.persons(None).len(), 2, "a mask is made of one of them");

    let server = with_persons(0);
    let editor = opened(&refreshed(&server));
    look_for(&editor, Sought::Subject);
    assert_eq!(editor.improvable(Improved::Subject).map, None, "there may be somebody");
    assert_eq!(editor.find(Sought::Person, &SubjectSearch::new()), Finding::NothingClear);
    let state = editor.improvable(Improved::Subject);
    assert_eq!((state.map.as_deref(), state.is_of_persons, state.choices), (Some(LEFT), false, vec![]));
}

#[test]
fn an_admin_is_told_what_is_missing_to_improve_the_sky() {
    let info = |subjects: bool, sky: bool| {
        let info = json!({
            "version": "0.9.0", "needsSetup": false, "passkeys": true, "editing": elea_protocol::PERSONS_SINCE,
            "subjects": subjects, "sky": sky,
        });
        ResponseTemplate::new(200).set_body_json(info)
    };
    let lack = |info, is_admin: bool| {
        let server = with_found(info);
        let id = "0197a5f2-7c1b-7000-8000-000000000001";
        let me = json!({ "id": id, "username": "anna", "name": "Anna", "isAdmin": is_admin, "personalLibraryId": id });
        answers_first(&server, "GET", "/api/me", ResponseTemplate::new(200).set_body_json(me));
        opened(&refreshed(&server)).improvement_lack()
    };
    assert_eq!(lack(info(false, false), true), Some(ImprovementLack::TurnedOff));
    assert_eq!(lack(info(true, false), true), Some(ImprovementLack::NoModel));
    assert_eq!((lack(info(true, true), true), lack(info(false, false), false)), (None, None));
}
