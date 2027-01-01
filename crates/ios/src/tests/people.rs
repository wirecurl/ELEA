use super::*;

const LIBRARY: &str = "0197a5f2-7c1b-7000-8000-000000000001";
const ADA: &str = "0197a5f2-7c1b-7000-8000-00000000ada0";
/// Nobody named her yet.
const GIRL: &str = "0197a5f2-7c1b-7000-8000-00000000ada1";
const ADAS_FACE: &str = "0197a5f2-7c1b-7000-8000-00000000fac0";
const GIRLS_FACE: &str = "0197a5f2-7c1b-7000-8000-00000000fac1";

const LEFT: Frame = Frame { left: 0.1, top: 0.2, width: 0.2, height: 0.4 };
const RIGHT: Frame = Frame { left: 0.7, top: 0.2, width: 0.2, height: 0.4 };
/// Where nobody is yet.
const MIDDLE: Frame = Frame { left: 0.4, top: 0.2, width: 0.2, height: 0.4 };

/// Anna's photo of Ada and a girl who may be her, too.
fn with_people() -> Server {
    let person = |id: &str, name: Option<&str>, face: &str| json!({ "id": id, "libraryId": LIBRARY, "name": name, "hidden": false, "coverFaceId": face });
    let face = |id: &str, person: &str, frame: Frame| {
        json!({
            "id": id, "assetId": PHOTO, "personId": person,
            "left": frame.left, "top": frame.top, "width": frame.width, "height": frame.height,
        })
    };
    let ada = json!({ "id": ADA, "name": "Ada", "hidden": false });
    let girl = json!({ "id": GIRL, "name": null, "hidden": false });
    let known = |id: &str, frame: Frame, drawn: bool, person: &Value, suggestion: &Value| {
        json!({
            "id": id, "left": frame.left, "top": frame.top, "width": frame.width, "height": frame.height,
            "drawn": drawn, "person": person, "suggestion": suggestion,
        })
    };
    with_faces_in(
        &json!(null),
        &[person(ADA, Some("Ada"), ADAS_FACE), person(GIRL, None, GIRLS_FACE)],
        &[face(ADAS_FACE, ADA, LEFT), face(GIRLS_FACE, GIRL, RIGHT)],
        &[known(ADAS_FACE, LEFT, true, &ada, &json!(null)), known(GIRLS_FACE, RIGHT, false, &girl, &ada)],
    )
}

fn names(app: &App) -> Vec<String> {
    app.engine.people(LibraryPart::All).expect("people").into_iter().map(|person| person.name).collect()
}

/// Whom the faces of the photo show by their names, from left to right.
fn seen(app: &App, key: i64) -> Vec<String> {
    app.engine.faces_in(key).expect("faces").faces.into_iter().map(|face| face.name).collect()
}

fn only_photo(app: &App) -> i64 {
    app.engine.photos(PhotoScope::Library).expect("photos")[0].key
}

fn these(face: &str) -> Faces {
    Faces::These { ids: vec![face.into()] }
}

#[test]
fn people_show_with_their_photos_and_where_they_are_in_them() {
    let server = with_people();
    let app = refreshed(&server);
    let key = only_photo(&app);
    let ada = Person {
        id: ADA.into(),
        name: "Ada".into(),
        is_hidden: false,
        is_shared: false,
        count: 1,
        face: Some(ADAS_FACE.into()),
    };
    let girl = Person { id: GIRL.into(), name: String::new(), face: Some(GIRLS_FACE.into()), ..ada.clone() };
    assert_eq!(app.engine.people(LibraryPart::All), Ok(vec![ada.clone(), girl.clone()]));
    assert_eq!(app.engine.people(LibraryPart::Personal), Ok(vec![ada, girl]));
    assert_eq!(app.engine.people(LibraryPart::Shared), Ok(Vec::new()));

    let shown = app.engine.photos(PhotoScope::Person { id: ADA.into() }).expect("photos");
    assert_eq!(shown.iter().map(|photo| photo.key).collect::<Vec<_>>(), [key]);
    assert_eq!(app.engine.photos(PhotoScope::Person { id: PHOTO.into() }), Ok(Vec::new()), "nobody with this id");
    assert_eq!(app.engine.faces_of(ADA.into()), Ok(vec![ADAS_FACE.into()]));

    let face = |id: &str, person: &str, name: &str, frame| Face {
        id: id.into(),
        person: Some(person.into()),
        name: name.into(),
        frame: Some(frame),
        is_drawn: false,
    };
    let faces = vec![face(ADAS_FACE, ADA, "Ada", LEFT), face(GIRLS_FACE, GIRL, "", RIGHT)];
    assert_eq!(app.engine.faces_in(key), Ok(PhotoFaces { geometry: None, takes_frames: true, faces }));

    let details = app.engine.details(key, None).expect("details");
    assert_eq!(details.guesses, [Guess { face: GIRLS_FACE.into(), person: ADA.into(), name: "Ada".into() }]);
    assert_eq!(details.drawn_faces, [ADAS_FACE.to_owned()]);
}

#[test]
fn what_is_said_about_a_person_shows_at_once_and_can_be_taken_back() {
    let server = with_people();
    let app = refreshed(&server);
    let engine = &app.engine;

    let undo = engine.rename_person(GIRL.into(), "Grace".into()).expect("a name");
    assert_eq!(names(&app), ["Ada", "Grace"]);
    engine.undo_about_people(undo).expect("undone");
    assert_eq!(names(&app), ["Ada", ""]);
    assert_eq!(engine.rename_person(ADA.into(), "Ada".into()), Ok(String::new()), "nothing changed");

    let undo = engine.set_person_hidden(ADA.into(), true).expect("hidden");
    let hidden = |app: &App| app.engine.people(LibraryPart::All).expect("people").iter().any(|person| person.is_hidden);
    assert!(hidden(&app));
    engine.undo_about_people(undo).expect("undone");
    assert!(!hidden(&app));

    let undo = engine.merge_people(ADA.into(), GIRL.into()).expect("one");
    assert_eq!(names(&app), ["Ada"]);
    assert_eq!(engine.faces_of(ADA.into()).expect("faces").len(), 2);
    engine.set_person_face(ADA.into(), GIRLS_FACE.into()).expect("another face");
    assert_eq!(engine.people(LibraryPart::All).expect("people")[0].face.as_deref(), Some(GIRLS_FACE));
    engine.undo_about_people(undo).expect("undone");
    assert_eq!(names(&app), ["Ada", ""]);
}

#[test]
fn whose_a_face_is_can_be_corrected() {
    let server = with_people();
    let app = refreshed(&server);
    let (engine, key) = (&app.engine, only_photo(&app));

    let undo = engine.assign_faces(these(GIRLS_FACE), Somebody::New { name: "Grace".into() }).expect("somebody new");
    assert_eq!(seen(&app, key), ["Ada", "Grace"]);
    engine.undo_about_people(undo).expect("undone");
    assert_eq!(seen(&app, key), ["Ada", ""]);

    let photos = Faces::InPhotos { person: GIRL.into(), keys: vec![key] };
    engine.assign_faces(photos, Somebody::Known { person: ADA.into() }).expect("somebody known");
    assert_eq!(seen(&app, key), ["Ada", "Ada"]);

    let undo = engine.reject_faces(these(ADAS_FACE), ADA.into()).expect("not them");
    assert_eq!(seen(&app, key), ["", "Ada"]);
    engine.undo_about_people(undo).expect("undone");

    let undo = engine.dismiss_face(ADAS_FACE.into()).expect("no face");
    assert_eq!(seen(&app, key), ["Ada"]);
    engine.undo_about_people(undo).expect("undone");
    assert_eq!(seen(&app, key), ["Ada", "Ada"]);
}

#[test]
fn somebody_nobody_found_gets_a_frame_where_there_is_room() {
    let server = with_people();
    let app = refreshed(&server);
    let (engine, key) = (&app.engine, only_photo(&app));
    let ada = || Somebody::Known { person: ADA.into() };

    assert_eq!(engine.add_face(key, LEFT, None, ada()), Err(Problem::PlaceTaken));
    let turned = Some(PHOTO.to_owned());
    assert_eq!(engine.add_face(key, MIDDLE, turned, ada()), Err(Problem::PictureChanged));

    let undo = engine.add_face(key, MIDDLE, None, Somebody::New { name: "Grace".into() }).expect("a frame");
    assert_eq!(seen(&app, key), ["Ada", "Grace", ""]);
    let added = engine.faces_in(key).expect("faces").faces.remove(1);
    assert_eq!((added.frame, added.is_drawn), (Some(MIDDLE), true));

    let wider = Frame { width: 0.25, ..MIDDLE };
    let back = engine.move_face(added.id.clone(), wider, None).expect("moved");
    assert_eq!(engine.faces_in(key).expect("faces").faces[1].frame, Some(wider));
    engine.undo_about_people(back).expect("undone");
    assert_eq!(engine.move_face(added.id.clone(), RIGHT, None), Err(Problem::PlaceTaken));

    engine.undo_about_people(undo).expect("undone");
    assert_eq!(seen(&app, key), ["Ada", ""]);
    assert_eq!(engine.move_face(added.id, MIDDLE, None), Err(Problem::FacesGone));
}

#[test]
fn the_server_says_what_it_is_not_sure_about() {
    let server = with_people();
    let app = refreshed(&server);
    let person = |id: &str, name: Option<&str>, face: &str| {
        json!({
            "id": id, "libraryId": LIBRARY, "name": name, "hidden": false, "coverFaceId": face, "photoCount": 1,
        })
    };
    let people = json!([person(ADA, Some("Ada"), ADAS_FACE), person(GIRL, None, GIRLS_FACE)]);
    let list = json!({ "enabled": true, "people": people, "suggestionCount": 2 });
    server.answers("GET", "/api/people", ResponseTemplate::new(200).set_body_json(list));
    let open = json!({
        "people": people, "alike": [{ "personId": ADA, "otherId": GIRL }],
        "faces": [{ "personId": ADA, "faces": [{ "id": GIRLS_FACE, "assetId": PHOTO }], "count": 3 }],
    });
    server.answers("GET", "/api/people/suggestions", ResponseTemplate::new(200).set_body_json(open));

    assert_eq!(app.engine.people_status(), Ok(PeopleStatus { is_on: true, is_admin: false, questions: 2 }));
    let questions = app.engine.people_questions().expect("questions");
    assert_eq!((questions.alike[0].one.id.as_str(), questions.alike[0].other.id.as_str()), (ADA, GIRL));
    assert_eq!(
        (questions.faces[0].faces.as_slice(), questions.faces[0].count),
        ([GIRLS_FACE.to_owned()].as_slice(), 3)
    );

    // What is answered here is not asked again, though the server has yet to hear of it.
    app.engine.keep_people_apart(ADA.into(), GIRL.into()).expect("two people");
    app.engine.reject_faces(these(GIRLS_FACE), ADA.into()).expect("not them");
    assert_eq!(app.engine.people_questions(), Ok(PeopleQuestions::default()));
}

#[test]
fn what_the_server_refuses_is_told() {
    let gone = LibraryEvent::ChangeFailed(elea_library::ErrorKind::PersonGone, String::new());
    assert_eq!(told(gone), Some(Event::ChangeRefused { problem: Problem::PersonGone }));
}
