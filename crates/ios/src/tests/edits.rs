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

        let reset = app.engine.reset_edits(vec![key]).expect("reset");
        assert_eq!((reset.count, status(&app)), (1, EditStatus::None), "{further}");
        let again = app.engine.reset_edits(vec![key]).expect("reset");
        assert_eq!(again, Edited { count: 0, undo: String::new() }, "there is nothing left to reset");

        app.engine.undo_edits(reset.undo).expect("undone");
        assert_eq!(status(&app), EditStatus::Pending, "{further}");
    }
}

#[test]
fn what_is_no_undo_is_refused() {
    let server = with_photo();
    let app = refreshed(&server);
    assert!(app.engine.undo_edits("nothing of the kind".into()).is_err());
}
