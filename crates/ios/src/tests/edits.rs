use super::*;
use elea_library::{PresetNote, PresetNoteKind};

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

fn opened(app: &App) -> Arc<PhotoEditor> {
    match app.engine.open_editor(only_photo(app)).expect("an answer") {
        Opening::Ready { editor } => editor,
        Opening::Locked { lock } => panic!("{lock:?}"),
    }
}

fn lock_in(app: &App) -> Option<EditLock> {
    match app.engine.open_editor(only_photo(app)).expect("an answer") {
        Opening::Ready { .. } => None,
        Opening::Locked { lock } => Some(lock),
    }
}

#[test]
fn a_photo_that_cannot_be_edited_here_says_why() {
    let mask = json!({ "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": 1 } });
    for (further, lock) in [
        (json!({ "masks": [mask] }), EditLock::NotYet),
        // Another app made it from the sensor data of the file.
        (json!({ "raw": 1, "adjustments": { "temperature": 30 } }), EditLock::NotYet),
        (json!({ "adjustments": { "haze": 3 } }), EditLock::Later),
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
fn what_another_device_did_while_a_photo_opened_counts() {
    let server = with_edited(&edit(&json!({}), "pending"));
    let slow = drawn([120; 3]).set_delay(Duration::from_millis(300));
    server.answers("GET", &format!("/api/assets/{PHOTO}/preview"), slow);
    let app = refreshed(&server);
    let (key, engine) = (only_photo(&app), &app.engine);
    let opening = std::thread::scope(|scope| {
        let opening = scope.spawn(|| engine.open_editor(key));
        std::thread::sleep(Duration::from_millis(100));
        let mask = json!({ "gradient": { "from": [2, 0], "to": [3, 0] }, "adjustments": { "exposure": 1 } });
        let masked = elea_library::Settings::of(edit(&json!({ "masks": [mask] }), "")["settings"].clone());
        engine.library.show_state(key, masked.as_ref()).expect("edited");
        opening.join().expect("an end")
    });
    assert!(matches!(opening, Ok(Opening::Locked { lock: EditLock::NotYet })), "{opening:?}");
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
    let saved = editor.save().expect("saved");
    assert_eq!((saved.count, status(&app)), (1, EditStatus::None));
    app.engine.undo_edits(saved.undo).expect("undone");
    assert_eq!(status(&app), EditStatus::Pending);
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
        let Scale { least, greatest, neutral } = scale_of(amount);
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

/// The camera's picture is what light and colour start from here, which must bind nothing once they are back.
#[test]
fn a_temperature_taken_back_leaves_a_photo_as_it_was() {
    for further in [json!({}), json!({ "adjustments": { "exposure": 1, "tint": 5 } })] {
        let server = with_pictures(&further);
        let app = refreshed(&server);
        let key = only_photo(&app);
        let shown = || app.engine.library.shown_state(key).expect("the edit");
        let before = shown();

        let editor = opened(&app);
        editor.set_amount(Amount::Temperature, 30.0);
        editor.let_go();
        editor.undo();
        assert!(!editor.state().is_changed, "{further}");
        editor.redo();
        editor.save().expect("saved");
        let warmer = json!(shown());
        assert_eq!(warmer["adjustments"]["temperature"], json!(30.0), "{further}");
        assert!(warmer.get("raw").is_none(), "{warmer}");

        let editor = opened(&app);
        editor.set_amount(Amount::Temperature, 0.0);
        editor.save().expect("saved");
        assert!(elea_library::Settings::is_same_state(shown().as_ref(), before.as_ref()), "{:?}", shown());
    }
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
    assert_eq!(editor.drawing(false).development.size, 33, "while something moves");
    let drawing = editor.drawing(true);
    let Development { size, exposure, clarity, even_light, .. } = drawing.development;
    assert_eq!((size, exposure, clarity, even_light), (65, 1.0, 0.5, 0.0));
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
    let making = json!({ "error": "not_ready", "message": "" });
    let once =
        Mock::given(method("GET")).and(path(&wide)).respond_with(ResponseTemplate::new(409).set_body_json(making));
    server.runtime.block_on(once.up_to_n_times(1).mount(&server.mock));
    server.answers("GET", &wide, drawn([90; 3]));
    assert_eq!((editor.widen(), editor.negative().is_wide()), (Widening::Making, false));
    assert_eq!((editor.widen(), editor.negative().is_wide()), (Widening::Widened, true));
    assert_eq!(editor.widen(), Widening::Done);
    assert!(!editor.drawing(false).needs_negative, "it is as sharp as the edit wants");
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
