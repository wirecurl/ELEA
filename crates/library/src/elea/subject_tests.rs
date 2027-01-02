//! Masks of the subject of a photo in an app that draws them: the map of it, and having the server look for it.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use elea_protocol::{
    Adjustments, Command, Mask, MaskAdjustments, MaskSubject, PhotoEdit, PhotoEditChange, SubjectKind,
};
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, drawn, key_of, one_user, quarters, quit, sent, signed_in, stand_in};
use super::testing::{
    MemorySecrets, PASSWORD, TestServer, User, either_half, left_half, named, open, open_for, paths, upper_half,
    wait_for, wait_until,
};
use crate::media::{MediaCache, MediaKind};
use crate::{
    Darkroom, EditStatus, ErrorKind, Event, FoundPersons, ImageSize, Library, Paths, PersonsAnswer, Scope, Settings,
    Sought, SubjectAnswer, SubjectSearch, Subjects, masks,
};

/// A mask around each of these.
fn dark_around(subjects: Vec<MaskSubject>) -> Vec<Mask> {
    let adjustments = MaskAdjustments { exposure: -5.0, ..MaskAdjustments::default() };
    let mask = |subject| Mask { adjustments, ..masks::new_subject(subject, true) };
    subjects.into_iter().map(mask).collect()
}

fn dark_background(map: &str) -> Vec<Mask> {
    dark_around(vec![MaskSubject { map: map.to_owned(), kind: SubjectKind::Subject }])
}

/// All but the upper left quarter is dark with them, which are of `left` and the sky.
fn dark_around_both(server: &TestServer, asset: Uuid, left: SubjectKind) -> Vec<Mask> {
    dark_around([left, SubjectKind::Sky].map(|kind| server.find_subject(asset, kind)).to_vec())
}

fn edit_there(server: &TestServer, user: &User, asset_id: Uuid, masks: Vec<Mask>) {
    let edit = PhotoEdit { masks: Some(masks), ..PhotoEdit::none() };
    let change = PhotoEditChange { asset_id, edit, style: None, steps: Vec::new(), keep: None };
    assert_eq!(server.command(user, Command::SetPhotoEdit(Box::new(change))), 200);
    drawn(server, user, asset_id);
}

/// Fills the cache until it keeps nothing but what it never lets go, then puts the pictures of files back.
fn overflow(paths: &Paths) {
    let media = paths.cache.join("media");
    let mut previews = Vec::new();
    collect(&media.join("previews"), &mut previews);
    assert_ne!(previews.len(), 0);
    let small = MediaCache::open(media.clone(), 1000).expect("the cache");
    small.write(MediaKind::Thumbnail, ASSET, None, &[0; 2000]).expect("write");
    assert!(previews.iter().all(|(preview, _)| !preview.exists()), "the least recently used go");
    for (preview, bytes) in previews {
        std::fs::write(preview, bytes).expect("put back");
    }
}

fn collect(directory: &Path, found: &mut Vec<(std::path::PathBuf, Vec<u8>)>) {
    for entry in std::fs::read_dir(directory).expect("a directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            collect(&path, found);
        } else {
            let bytes = std::fs::read(&path).expect("a file");
            found.push((path, bytes));
        }
    }
}

#[test]
fn masks_of_the_subject_and_the_sky_are_drawn_here_as_on_the_server_even_when_the_cache_overflows() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload_quarters(&anna);
    edit_there(&server, &anna, asset, dark_around_both(&server, asset, SubjectKind::Subject));
    // First with an app that draws none, as before an update.
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, asset);
    wait_until(&events, || library.edit_summary(key).expect("edit").status == EditStatus::Ready);
    quit(library, &events);

    let (library, events) = open_for(&paths(&directory), &secrets, Subjects::All);
    let mut editor = library.editor(key).expect("the editor opens");
    let room = library.darkroom(key).expect("the photo");
    let knows = |room: &Darkroom| editor.masks().iter().filter_map(Mask::subject).all(|of| room.knows_subject(&of.map));
    assert!(knows(&room));
    let history = library.edit_history(key, (320, 240)).expect("the history");
    let latest = &history.last().expect("an edit").stage;
    assert!(latest.is_known);
    let bare = Darkroom::new(library.original(key).expect("the file"));
    let tile = library.stage_tile(key, &bare, latest, 40).expect("a tile");
    let at = |column: usize, row: usize| tile.pixels[(row * 40 + column) * 4];
    assert!(at(0, 0) > 100, "bright where both are");
    assert!([at(39, 0), at(0, 39)].iter().all(|channel| *channel < 60), "dark around each of them");
    let state = library.shown_state(key).expect("the photo");
    library.picture_in(key, state.as_ref(), ImageSize::Regular).expect("the state as a picture");

    server.stop();
    editor.set_amount(crate::Setting::Exposure, 0.4);
    library.save_edit(key, &editor, None).expect("saved");
    let is_dark = |library: &Library| {
        let (quarters, _) = quarters(library, key);
        quarters.map(|quarter| quarter.into_iter().all(|channel| channel < 60))
    };
    assert_eq!(is_dark(&library), [false, true, true, true]);
    let (here, _) = quarters(&library, key);
    quit(library, &events);

    overflow(&paths(&directory));
    let (library, events) = open_for(&paths(&directory), &secrets, Subjects::All);
    assert_eq!(quarters(&library, key).0, here, "what was not sent yet still shows");
    library.editor(key).expect("the editor opens without the server");

    server.restart();
    library.refresh();
    sent(&library, &events);
    drawn(&server, &anna, asset);
    wait_until(&events, || library.edit_summary(key).expect("edit").status == EditStatus::Ready);
    let (there, _) = quarters(&library, key);
    let is_near = here.iter().flatten().zip(there.iter().flatten()).all(|(one, other)| one.abs_diff(*other) < 8);
    assert!(is_near, "{here:?} {there:?}");
}

#[test]
fn a_photo_is_never_shown_without_a_mask_whose_map_is_missing() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload_quarters(&anna);
    edit_there(&server, &anna, asset, dark_around_both(&server, asset, SubjectKind::Everyone));
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open_for(&paths(&directory), &secrets, Subjects::All);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || library.timeline(&Scope::Library).expect("timeline").len() == 1);
    let key = key_of(&library, &Scope::Library, asset);
    wait_until(&events, || library.edit_summary(key).expect("edit").status == EditStatus::Ready);
    library.original(key).expect("the file");
    let before = library.image(key, ImageSize::Full).expect("the server's").image;
    server.stop();

    assert_eq!(library.editor(key).map(drop).expect_err("no editor").kind(), ErrorKind::SubjectNotKept);
    let shown = library.shown_state(key).expect("the photo");
    let light = [json!(Adjustments { exposure: 1.0, ..Adjustments::default() }), serde_json::Value::Null];
    let brighter = Settings::made(shown.as_ref(), &PhotoEdit::none(), light);
    library.show_state(key, brighter.as_ref()).expect("another state");
    assert_eq!(stand_in(&library, key, ImageSize::Full), before);

    server.restart();
    let (there, _) = quarters(&library, key);
    assert!(there[1].iter().all(|channel| *channel < 60), "with its maps it can be drawn: {there:?}");

    server.stop();
    library.editor(key).expect("both maps are here");
    let sky = library.editor(key).expect("the editor").masks()[1].subject().expect("the sky").map.clone();
    let mut maps = Vec::new();
    collect(&paths(&directory).cache.join("media/subjects"), &mut maps);
    assert_eq!(maps.len(), 2);
    let (kept, _) = maps.iter().find(|(_, bytes)| named(bytes) == sky).expect("that of the sky");
    std::fs::remove_file(kept).expect("remove");
    assert_eq!(library.editor(key).map(drop).expect_err("no editor").kind(), ErrorKind::SubjectNotKept);
    assert_eq!(library.darkroom(key).map(drop).expect_err("nor a room").kind(), ErrorKind::SubjectNotKept);
    assert_eq!(stand_in(&library, key, ImageSize::Full), before, "one of them is not enough");
    quit(library, &events);
}

#[test]
fn a_mask_of_one_person_from_elsewhere_opens_whole_before_the_server_has_drawn_it_and_stays() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let map = named(&left_half());
    let masks =
        json!([{ "subject": { "map": map, "kind": "person" }, "inverted": true, "adjustments": { "exposure": -5.0 } }]);
    let server = runtime.block_on(async {
        let server = one_user().await;
        let page = reqwest::get(format!("{}/api/sync", server.uri())).await.expect("a page");
        let mut page = page.json::<serde_json::Value>().await.expect("JSON");
        let mut settings = json!(PhotoEdit::none());
        settings["masks"] = masks.clone();
        page["assets"][0]["edit"] = json!({ "settings": settings, "state": "pending", "rendering": null });
        let picture = ResponseTemplate::new(200).set_body_raw(super::testing::jpeg(1), "image/jpeg");
        for (address, answer) in [
            ("server".to_owned(), finding(true)),
            ("sync".to_owned(), ResponseTemplate::new(200).set_body_json(page)),
            ("commands".to_owned(), ResponseTemplate::new(200).set_body_json(json!({}))),
            (format!("assets/{ASSET}/preview"), picture),
            (format!("assets/{ASSET}/subject/{map}"), png(left_half())),
        ] {
            let given = Mock::given(path(format!("/api/{address}"))).respond_with(answer).with_priority(1);
            given.mount(&server).await;
        }
        server
    });
    let (directory, secrets) = (tempfile::tempdir().expect("temp dir"), MemorySecrets::default());
    // First with an app that draws none, as before an update.
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let key = key_of(&library, &Scope::Library, ASSET.parse().expect("an id"));
    assert_eq!(library.editor(key).map(drop).expect_err("no editor").kind(), ErrorKind::LaterEdit);
    quit(library, &events);

    let (library, events) = open_for(&paths(&directory), &secrets, Subjects::All);
    let mut editor = library.editor(key).expect("the editor opens");
    assert_eq!(json!(editor.masks()), json!(serde_json::from_value::<Vec<Mask>>(masks).expect("masks")));
    assert!(library.darkroom(key).expect("the photo").knows_subject(&map), "where the person is");
    let before = editor.masks().to_vec();
    editor.set_amount(crate::Setting::Exposure, 0.4);
    library.save_edit(key, &editor, None).expect("saved");
    assert_eq!(library.editor(key).expect("the editor").masks(), before);
    sent(&library, &events);
    let asked = runtime.block_on(server.received_requests()).expect("recorded");
    let command = asked.iter().rfind(|request| request.url.path() == "/api/commands").expect("a command");
    let command = command.body_json::<serde_json::Value>().expect("JSON");
    let told: Vec<Mask> = serde_json::from_value(command["command"]["edit"]["masks"].clone()).expect("masks");
    assert_eq!(told, before, "{command}");
    quit(library, &events);
}

struct Home {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
    library: Library,
    events: Receiver<Event>,
    key: i64,
    directory: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let server = runtime.block_on(async {
            let server = one_user().await;
            Mock::given(path("/api/server")).respond_with(finding(true)).with_priority(2).mount(&server).await;
            server
        });
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open_for(&paths(&directory), &MemorySecrets::default(), Subjects::All);
        library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
        wait_for(&events, |event| *event == Event::RefreshFinished);
        assert!(
            library
                .account()
                .is_some_and(|account| { account.finds_subjects() && account.finds_sky() && account.finds_persons() })
        );
        let key = key_of(&library, &Scope::Library, ASSET.parse().expect("an id"));
        Self { runtime, server, library, events, key, directory }
    }

    /// Has the server answer a search for the subject so, `times` before what it answered until then.
    fn answer(&self, answer: ResponseTemplate, times: u64) {
        let asked = Mock::given(method("POST")).and(path(format!("/api/assets/{ASSET}/subject")));
        let asked = asked.and(query_param_is_missing("kind"));
        let given = asked.respond_with(answer).up_to_n_times(times).with_priority(1);
        self.runtime.block_on(given.mount(&self.server));
    }

    fn give_map(&self, map: &str, answer: ResponseTemplate, times: u64) {
        let asked = Mock::given(method("GET")).and(path(format!("/api/assets/{ASSET}/subject/{map}")));
        self.runtime.block_on(asked.respond_with(answer).expect(times).mount(&self.server));
    }

    fn find(&self) -> crate::Result<SubjectAnswer> {
        self.library.find_subject(self.key, Sought::Subject, &SubjectSearch::default())
    }

    /// The same for a search for the persons.
    fn answer_persons(&self, answer: ResponseTemplate, times: u64) {
        let asked = Mock::given(method("POST")).and(path(format!("/api/assets/{ASSET}/persons")));
        let given = asked.respond_with(answer).up_to_n_times(times).with_priority(1);
        self.runtime.block_on(given.mount(&self.server));
    }

    fn find_persons(&self) -> crate::Result<PersonsAnswer> {
        self.library.find_persons(self.key, &SubjectSearch::default())
    }

    /// How often it was asked for the subject or the persons.
    fn searches(&self) -> usize {
        let requests = self.runtime.block_on(self.server.received_requests()).expect("recorded");
        let is_search = |path: &str| path.ends_with("/subject") || path.ends_with("/persons");
        requests.iter().filter(|request| request.method == "POST" && is_search(request.url.path())).count()
    }
}

/// What the server says of itself while it finds the subject, the sky and the persons, or nothing.
fn finding(finds: bool) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "version": "0.1.0", "needsSetup": false, "passkeys": true, "editing": 16, "subjects": finds, "sky": finds,
        "persons": finds,
    }))
}

fn room() -> Darkroom {
    Darkroom::new(crate::Image { width: 64, height: 48, pixels: vec![128; 64 * 48 * 4] })
}

fn found(map: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "map": map }))
}

fn png(bytes: Vec<u8>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(bytes, "image/png")
}

fn problem(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }))
}

#[test]
fn a_subject_is_found_once_the_server_has_a_picture_and_its_map_is_fetched_once() {
    let home = Home::new();
    let map = named(&left_half());
    home.give_map(&map, png(left_half()), 1);
    home.answer(problem(404, "not_ready"), 1);
    home.answer(found(&map), 2);
    let room = room();
    for searches in [2, 3] {
        let Ok(SubjectAnswer::Found(subject)) = home.find() else { panic!("a subject") };
        assert_eq!((subject.subject.map.as_str(), home.searches()), (map.as_str(), searches));
        subject.teach(&room);
    }
    assert!(room.knows_subject(&map));

    home.answer(ResponseTemplate::new(200).set_body_json(json!({ "map": null })), 1);
    assert!(matches!(home.find(), Ok(SubjectAnswer::NothingClear)));
}

#[test]
fn the_sky_is_asked_for_by_name_and_its_map_says_so() {
    let home = Home::new();
    let map = named(&left_half());
    home.give_map(&map, png(left_half()), 1);
    home.answer(ResponseTemplate::new(200).set_body_json(json!({ "map": null })), 1);
    let asked = Mock::given(method("POST")).and(path(format!("/api/assets/{ASSET}/subject")));
    let given = asked.and(query_param("kind", "sky")).respond_with(found(&map)).expect(1);
    home.runtime.block_on(given.mount(&home.server));
    assert!(matches!(home.find(), Ok(SubjectAnswer::NothingClear)), "the subject is something else");
    let answer = home.library.find_subject(home.key, Sought::Sky, &SubjectSearch::default());
    let Ok(SubjectAnswer::Found(sky)) = answer else { panic!("a sky") };
    assert_eq!(sky.subject, MaskSubject { map, kind: SubjectKind::Sky });
}

/// Somebody in the left half of a photo.
fn person(map: &str) -> serde_json::Value {
    json!({ "map": map, "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 })
}

fn persons(persons: &[serde_json::Value]) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "persons": persons }))
}

#[test]
fn persons_are_told_in_the_order_of_the_server_once_all_their_maps_are_here() {
    let home = Home::new();
    let maps = [left_half(), upper_half()];
    let names = maps.each_ref().map(|map| named(map));
    for (name, map) in names.iter().zip(maps) {
        home.give_map(name, png(map), 1);
    }
    let together = named(&either_half());
    home.give_map(&together, png(either_half()), 1);
    home.answer_persons(problem(404, "not_ready"), 1);
    let told = names.each_ref().map(|name| person(name));
    home.answer_persons(persons(&told), 1);
    // An earlier server says nothing of everyone together.
    let all = json!({ "persons": told, "everyone": together });
    home.answer_persons(ResponseTemplate::new(200).set_body_json(all), 1);
    for (searches, map) in [(2, None), (3, Some(together))] {
        let Ok(PersonsAnswer::Found(FoundPersons { persons: found, everyone })) = home.find_persons() else {
            panic!("persons")
        };
        let everyone = everyone.map(|everyone| everyone.subject);
        assert_eq!(everyone, map.map(|map| MaskSubject { map, kind: SubjectKind::Everyone }));
        let subjects: Vec<_> = found.iter().map(|person| person.found.subject.clone()).collect();
        assert_eq!(subjects, names.each_ref().map(|map| MaskSubject { map: map.clone(), kind: SubjectKind::Person }));
        assert_eq!(home.searches(), searches);
        let room = room();
        found[1].found.teach(&room);
        assert!(room.knows_subject(&names[1]) && !room.knows_subject(&names[0]));
    }

    home.answer_persons(persons(&[]), 1);
    assert!(
        matches!(home.find_persons(), Ok(PersonsAnswer::Found(found)) if found.persons.is_empty() && found.everyone.is_none())
    );
}

#[test]
fn nobody_is_told_where_one_of_the_persons_cannot_be_shown() {
    let home = Home::new();
    let (here, gone) = (named(&left_half()), "0c".repeat(32));
    home.give_map(&here, png(left_half()), 1);
    home.give_map(&gone, problem(404, "map_not_found"), 1);
    let beside = json!({ "map": here, "left": 0.9, "top": 0.0, "width": 0.5, "height": 1.0 });
    for (answer, kind) in [
        (persons(&[person(&here), person(&gone)]), ErrorKind::SubjectGone),
        (persons(&[person("../../me")]), ErrorKind::Other),
        (persons(&[beside]), ErrorKind::Other),
        (problem(503, "not_enough_memory"), ErrorKind::ServerMemoryLow),
        (problem(502, ""), ErrorKind::Offline),
        (
            ResponseTemplate::new(200).set_body_json(json!({ "persons": [person(&here)], "everyone": "../../me" })),
            ErrorKind::Other,
        ),
    ] {
        home.answer_persons(answer, 1);
        assert_eq!(home.find_persons().map(drop).expect_err("nobody").kind(), kind);
    }
    let stopped = SubjectSearch::default();
    stopped.stop();
    let searches = home.searches();
    assert!(matches!(home.library.find_persons(home.key, &stopped), Ok(PersonsAnswer::Stopped)));
    assert_eq!(home.searches(), searches);
}

#[test]
fn a_server_that_finds_nothing_any_more_is_asked_what_it_does() {
    for (code, persons) in [("subjects_disabled", false), ("model_not_ready", false), ("model_not_ready", true)] {
        let home = Home::new();
        let find = || if persons { home.find_persons().map(drop) } else { home.find().map(drop) };
        let answer = |answer| if persons { home.answer_persons(answer, 1) } else { home.answer(answer, 1) };
        home.runtime.block_on(async {
            Mock::given(path("/api/server")).respond_with(finding(false)).with_priority(1).mount(&home.server).await;
        });
        answer(problem(429, "too_many_subjects"));
        find().expect_err("no subject");
        assert!(home.library.account().is_some_and(|account| account.finds_subjects()), "that passes");
        answer(problem(409, code));
        find().expect_err("no subject");
        wait_until(&home.events, || {
            home.library
                .account()
                .is_some_and(|account| !account.finds_subjects() && !account.finds_sky() && !account.finds_persons())
        });
    }
}

#[test]
fn why_no_subject_was_found_is_told() {
    let home = Home::new();
    let cases = [
        (409, "subjects_disabled", ErrorKind::SubjectsDisabled),
        (409, "model_not_ready", ErrorKind::SubjectsNotReady),
        (409, "asset_trashed", ErrorKind::AssetTrashed),
        (429, "too_many_subjects", ErrorKind::TooManySubjects),
        (503, "not_enough_memory", ErrorKind::ServerMemoryLow),
        (503, "subject_failed", ErrorKind::SubjectFailed),
        (404, "asset_not_found", ErrorKind::AssetsGone),
        (404, "rendition_unavailable", ErrorKind::RenditionUnavailable),
        (502, "", ErrorKind::Offline),
    ];
    for (status, code, kind) in cases {
        home.answer(problem(status, code), 1);
        assert_eq!(home.find().map(drop).expect_err(code).kind(), kind, "{code}");
    }
    for name in ["", "../../me", &"A".repeat(64)] {
        home.answer(found(name), 1);
        assert_eq!(home.find().map(drop).expect_err("no name").kind(), ErrorKind::Other, "{name:?}");
    }
}

#[test]
fn only_the_map_a_mask_names_is_drawn_and_kept() {
    let home = Home::new();
    let (other, gone) = ("0b".repeat(32), "0c".repeat(32));
    home.give_map(&other, png(left_half()), 1);
    home.give_map(&gone, problem(404, "map_not_found"), 1);
    for (map, kind) in [(&other, ErrorKind::Other), (&gone, ErrorKind::SubjectGone)] {
        let learnt = home.library.learn_subject(home.key, &room(), &dark_background(map));
        assert_eq!(learnt.expect_err("no such map").kind(), kind);
    }

    let map = named(&left_half());
    home.give_map(&map, png(left_half()), 2);
    let learn = || home.library.learn_subject(home.key, &room(), &dark_background(&map)).expect("the map");
    learn();
    learn();
    let mut kept = Vec::new();
    collect(&paths(&home.directory).cache.join("media/subjects"), &mut kept);
    let [(file, _)] = &kept[..] else { panic!("one map: {kept:?}") };
    std::fs::write(file, b"damaged").expect("write");
    learn();
}

#[test]
fn a_search_ends_at_once_when_it_is_stopped() {
    let home = Home::new();
    let begun = SubjectSearch::default();
    begun.stop();
    assert!(matches!(home.library.find_subject(home.key, Sought::Subject, &begun), Ok(SubjectAnswer::Stopped)));
    assert_eq!(home.searches(), 0);

    home.answer(found(&named(&left_half())).set_delay(Duration::from_secs(60)), 1);
    let (search, started) = (SubjectSearch::default(), Instant::now());
    std::thread::scope(|scope| {
        let answer = scope.spawn(|| home.library.find_subject(home.key, Sought::Subject, &search));
        while home.searches() == 0 {
            assert!(started.elapsed() < Duration::from_secs(20), "the server is asked");
            std::thread::sleep(Duration::from_millis(10));
        }
        search.stop();
        assert!(matches!(answer.join().expect("no panic"), Ok(SubjectAnswer::Stopped)));
    });
    assert!(started.elapsed() < Duration::from_secs(30), "nobody waits for the answer");
}
