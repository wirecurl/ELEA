//! The text and the QR codes in photos and what a search tells of them, against a server that answers as it is told.

use serde_json::{Value, json};
use wiremock::matchers::{path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, wait_for};
use crate::{
    Error, Event, FoundIn, FoundNote, FoundPart, FoundRow, ImageSize, Library, PhotoPoint, PictureSearch, Ratio, Scope,
    Setting, Strip, TextSheet,
};

/// A library signed in at a server of one photo of 400 by 300 pixels, and the key of that.
struct Home {
    library: Library,
    server: MockServer,
    runtime: tokio::runtime::Runtime,
    key: i64,
    events: std::sync::mpsc::Receiver<Event>,
    _directory: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let mut photo = Vec::new();
        let image = image::RgbImage::from_pixel(400, 300, image::Rgb([80, 90, 100]));
        image.write_to(&mut std::io::Cursor::new(&mut photo), image::ImageFormat::Jpeg).expect("a picture");
        let server = runtime.block_on(async {
            let server = one_user().await;
            let picture = ResponseTemplate::new(200).set_body_raw(photo, "image/jpeg");
            for size in ["preview", "thumbnail"] {
                Mock::given(path(format!("/api/assets/{ASSET}/{size}")))
                    .respond_with(picture.clone())
                    .mount(&server)
                    .await;
            }
            // What is queued stays queued.
            Mock::given(path("/api/commands")).respond_with(ResponseTemplate::new(503)).mount(&server).await;
            server
        });
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
        wait_for(&events, |event| *event == Event::RefreshFinished);
        let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
        Self { library, server, runtime, key, events, _directory: directory }
    }

    /// The server found a QR code in the photo.
    fn find_code(&self) {
        self.runtime.block_on(async {
            let sync = reqwest::get(format!("{}/api/sync", self.server.uri())).await.expect("an answer");
            let mut page: Value = sync.json().await.expect("a page");
            page["assets"][0]["takenByContributor"] = json!(false);
            page["assets"][0]["traits"] = json!({ "document": false, "qrCode": true });
            let answer = ResponseTemplate::new(200).set_body_json(page);
            Mock::given(path("/api/sync")).respond_with(answer).with_priority(1).mount(&self.server).await;
        });
        self.library.refresh();
        wait_for(&self.events, |event| *event == Event::RefreshFinished);
    }

    /// The codes shown and where their middle is, or those of the original.
    fn codes(&self, original: bool, aspect: f64) -> Vec<(String, Strip)> {
        let codes = self.library.codes(self.key, original).expect("the codes");
        let place = |corners: &[PhotoPoint]| Strip::between(corners, aspect).expect("a place");
        codes.into_iter().map(|code| (code.text, place(&code.corners))).collect()
    }

    /// Answers with one line in the server's picture and another in the file.
    fn tell(&self, shown: &Value, in_file: &Value) {
        let address = format!("/api/assets/{ASSET}/text");
        let answer = |lines: &Value| ResponseTemplate::new(200).set_body_json(json!({ "lines": lines }));
        self.runtime.block_on(async {
            let shown =
                Mock::given(path(address.clone())).and(query_param_is_missing("original")).respond_with(answer(shown));
            shown.mount(&self.server).await;
            let in_file = Mock::given(path(address)).and(query_param("original", "true")).respond_with(answer(in_file));
            in_file.mount(&self.server).await;
        });
    }

    /// The text shown and where its lines are, or those of the original.
    fn text(&self, original: bool, aspect: f64) -> (String, Vec<Strip>) {
        let mut sheet = TextSheet::new(self.library.text(self.key, "", original).expect("the text"));
        sheet.lay_on(aspect);
        (sheet.whole_text(), sheet.lines())
    }
}

/// An upright line, each word as long as the others.
fn line(text: &str, [left, top, right, bottom]: [f64; 4], goes_on: bool) -> Value {
    let words: Vec<&str> = text.split(' ').collect();
    let part = 1.0 / f64::from(u32::try_from(words.len()).expect("few"));
    let words = (0..).zip(words).map(|(at, word)| {
        let start = f64::from(at) * part;
        json!({ "text": word, "start": start, "end": start + part, "found": false })
    });
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| json!({ "x": x, "y": y }));
    json!({ "corners": corners, "words": words.collect::<Vec<_>>(), "goesOn": goes_on })
}

fn assert_middle(strip: &Strip, (x, y): (f64, f64), turn: f64) {
    let is_near = (strip.x - x).abs() < 1e-3 && (strip.y - y).abs() < 1e-3 && (strip.turn - turn).abs() < 1e-3;
    assert!(is_near, "{strip:?} is not around {x} {y}, turned by {turn}");
}

#[test]
fn text_is_where_the_picture_shown_has_it() {
    let home = Home::new();
    home.tell(
        &json!([line("shown", [0.1, 0.1, 0.5, 0.2], false)]),
        &json!([
            line("left right", [0.0, 0.1, 1.0, 0.2], false),
            line("price", [0.6, 0.1, 0.8, 0.2], true),
            line("away", [0.0, 0.8, 0.1, 0.9], false),
            line("next", [0.4, 0.8, 0.6, 0.9], true),
        ]),
    );
    let (text, lines) = home.text(false, 4.0 / 3.0);
    assert_eq!(text, "shown");
    assert_middle(&lines[0], (0.3, 0.15 * 0.75), 0.0);

    // The server has to draw the turn yet, and tells of the file.
    home.library.turn(&[home.key], 1).expect("turn");
    let (text, lines) = home.text(false, 3.0 / 4.0);
    assert_eq!(text, "shown");
    assert_middle(&lines[0], (0.85, 0.3 / 0.75), 90.0);
    assert_eq!(home.text(true, 4.0 / 3.0).0, "left right price\naway next", "the original lies as it did");

    // The middle of the photo as a square with other colours, which only this library draws.
    let mut editor = home.library.editor(home.key).expect("the editor");
    editor.set_ratio(Ratio::Square);
    editor.settle();
    editor.set_amount(Setting::Tint, 20.0);
    home.library.save_edit(home.key, &editor, None).expect("save");
    assert_eq!(home.library.image(home.key, ImageSize::Full).expect("drawn").image.width, 300);
    let (text, lines) = home.text(false, 1.0);
    assert_eq!(text, "left right price\nnext", "the first of a row is cut away, the rest begins one");
    assert_eq!(lines.len(), 3);
    assert_middle(&lines[1], (0.85, (0.7 - 0.125) / 0.75), 90.0);
}

fn code(text: &str, [left, top, right, bottom]: [f64; 4]) -> Value {
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| json!({ "x": x, "y": y }));
    json!({ "text": text, "corners": corners })
}

#[test]
fn codes_are_where_the_picture_shown_has_them() {
    let home = Home::new();
    let address = format!("/api/assets/{ASSET}/codes");
    let answer = |codes: Value| ResponseTemplate::new(200).set_body_json(json!({ "codes": codes }));
    home.runtime.block_on(async {
        let shown = answer(json!([code("shown", [0.1, 0.1, 0.4, 0.5])]));
        let shown = Mock::given(path(address.clone())).and(query_param_is_missing("original")).respond_with(shown);
        shown.expect(1).mount(&home.server).await;
        let in_file = answer(json!([code("middle", [0.4, 0.4, 0.55, 0.6]), code("away", [0.0, 0.0, 0.2, 0.2])]));
        Mock::given(path(address)).and(query_param("original", "true")).respond_with(in_file).mount(&home.server).await;
    });
    assert_eq!(home.library.codes(home.key, false).expect("none"), [], "nobody found any, so nobody is asked");
    home.find_code();
    let shown = home.codes(false, 4.0 / 3.0);
    assert_eq!((shown.len(), shown[0].0.as_str()), (1, "shown"));
    assert_middle(&shown[0].1, (0.25, 0.3 * 0.75), 0.0);

    // As a square, which the server has to draw yet.
    let mut editor = home.library.editor(home.key).expect("the editor");
    editor.set_ratio(Ratio::Square);
    home.library.save_edit(home.key, &editor, None).expect("save");
    let left = home.codes(false, 1.0);
    assert_eq!((left.len(), left[0].0.as_str()), (1, "middle"), "the other is cut away");
    assert_middle(&left[0].1, ((0.475 - 0.125) / 0.75, 0.5), 0.0);
    assert_eq!(home.codes(true, 4.0 / 3.0).len(), 2, "the original has both");
}

#[test]
fn a_server_that_reads_no_codes_has_none_and_a_failure_is_an_error() {
    let home = Home::new();
    home.find_code();
    assert_eq!(home.library.codes(home.key, false).expect("an older server"), []);
    home.runtime.block_on(async {
        let answer = ResponseTemplate::new(503);
        Mock::given(path(format!("/api/assets/{ASSET}/codes"))).respond_with(answer).mount(&home.server).await;
    });
    home.library.codes(home.key, false).expect_err("it cannot say now");
}

#[test]
fn asks_for_the_words_of_a_search() {
    let home = Home::new();
    home.runtime.block_on(async {
        let mut found = line("Hafer Milch", [0.0, 0.0, 1.0, 0.1], false);
        found["words"][1]["found"] = json!(true);
        Mock::given(path(format!("/api/assets/{ASSET}/text")))
            .and(query_param("find", "milch & käse"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "lines": [found] })))
            .mount(&home.server)
            .await;
    });
    let sheet = TextSheet::new(home.library.text(home.key, "milch & käse", false).expect("the text"));
    assert_eq!(sheet.found().len(), 1);
    assert_middle(&sheet.found()[0], (0.75, 0.05), 0.0);
}

#[test]
fn a_server_without_text_or_with_a_broken_answer_is_an_error() {
    let home = Home::new();
    home.library.text(home.key, "", false).expect_err("an older server does not know the address");
    home.tell(&json!([{ "corners": "none" }]), &json!([]));
    home.library.text(home.key, "", false).expect_err("no lines");
    assert_eq!(home.text(true, 1.0), (String::new(), Vec::new()));
    home.library.sign_out().expect("sign out");
    assert!(matches!(home.library.text(home.key, "", false), Err(Error::SignedOut)));
}

#[test]
fn a_search_tells_by_which_text_it_found_what() {
    let home = Home::new();
    let row = json!({ "source": "photo", "parts": [{ "text": "Hafer ", "found": false }, { "text": "Milch", "found": true }] });
    let unknown = "0b6c9a3e-8f2d-4a71-9c55-000000000000";
    let search = |body: Value| {
        home.runtime.block_on(async {
            let answer = ResponseTemplate::new(200).set_body_json(body);
            Mock::given(path("/api/search")).respond_with(answer).up_to_n_times(1).mount(&home.server).await;
        });
        home.library.search("milch", "de", 10).expect("found")
    };
    let texts = json!([{ "assetId": ASSET, "rows": [row], "keyword": [{ "text": "Milch", "found": true }] }, { "assetId": unknown, "rows": [row] }]);

    let assets = json!([asset(ASSET), asset(unknown)]);
    let found = search(json!({ "assets": assets, "total": 2, "texts": texts, "pictures": "notReady" }));

    let part = |text: &str, found| FoundPart { text: text.to_owned(), found };
    let row = FoundRow { source: FoundIn::Photo, parts: vec![part("Hafer ", false), part("Milch", true)] };
    let note = FoundNote { key: home.key, rows: vec![row], keyword: vec![part("Milch", true)] };
    assert_eq!(found.notes, [note], "what is not in the library yet shows nowhere");
    assert_eq!(found.pictures, PictureSearch::NotReady);

    let older = search(json!({ "assets": [asset(ASSET)], "total": 1 }));
    let found = crate::Found { total: 1, ..crate::Found::default() };
    assert_eq!(older, found, "a server from before texts were read");
}

/// An asset as a search answers with it.
fn asset(id: &str) -> Value {
    json!({
        "id": id, "libraryId": id, "contributorId": id, "kind": "image", "aspectRatio": 1.5, "thumbhash": null,
        "capture": null, "durationMs": null, "favourite": false, "livePhoto": false, "raw": false, "stack": null,
    })
}
