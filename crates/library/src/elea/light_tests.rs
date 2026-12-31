//! The light on the sensor behind the RAW of a photo: got, kept and drawn from.

use elea_color::Base;
use elea_editing::SensorLight;
use elea_protocol::{Mask, MaskAdjustments, MaskCircle, RAW_SINCE};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, key_of, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, wait_for, wait_until};
use crate::{Editor, Event, ImageSize, Library, LightBehind, Scope, Setting};

/// Beside [`ASSET`], which has a RAW, one that has none.
const PLAIN: &str = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6e";

struct Home {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
    library: Library,
    events: std::sync::mpsc::Receiver<Event>,
    raw: i64,
    plain: i64,
    directory: tempfile::TempDir,
}

/// A wall under a lamp, brighter by `more`.
fn wall(more: u8) -> Vec<u8> {
    let light = |x: u32, y: u32| u8::try_from(220 - (x.abs_diff(12) + y.abs_diff(9)) * 4).expect("a byte");
    let wall = image::RgbImage::from_fn(40, 30, |x, y| {
        let light = light(x, y);
        image::Rgb([light + more, light / 4 * 3 + more, light / 2 + more])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    wall.write_to(&mut bytes, image::ImageFormat::Png).expect("encoded");
    bytes.into_inner()
}

fn png(bytes: Vec<u8>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(bytes, "image/png")
}

fn problem(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }))
}

/// How the camera of `raw-cases.json` makes its pictures.
fn rendering() -> Value {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../color/raw-cases.json");
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(file).expect("the cases")).expect("cases");
    cases["rendering"].clone()
}

fn ready(rendering: &Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "state": "ready", "process": 1, "rendering": rendering }))
}

impl Home {
    fn new(editing: u32) -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let server = runtime.block_on(async {
            let server = one_user().await;
            let address = format!("{}/api/sync", server.uri());
            let mut page = reqwest::get(address).await.expect("a page").json::<Value>().await.expect("JSON");
            let file = |raw: bool| {
                json!({
                    "id": Uuid::now_v7(), "role": "photo", "sha256": "00", "size": 1, "originalFilename": null,
                    "mimeType": if raw { "image/x-adobe-dng" } else { "image/png" }, "width": 40, "height": 30,
                    "durationMs": null, "cameraRaw": raw, "createdAt": "2026-12-20T10:00:00Z",
                })
            };
            let shot = page["assets"][0].clone();
            page["assets"] = json!([(ASSET, true), (PLAIN, false)].map(|(id, has_raw)| {
                let mut asset = shot.clone();
                let picture = file(false);
                (asset["id"], asset["width"], asset["height"]) = (json!(id), json!(40), json!(30));
                (asset["takenByContributor"], asset["traits"]) = (json!(true), json!({}));
                asset["primaryResourceId"] = picture["id"].clone();
                asset["resources"] = if has_raw { json!([picture, file(true)]) } else { json!([picture]) };
                asset
            }));
            let info = json!({ "version": "0.1.0", "needsSetup": false, "passkeys": true, "editing": editing });
            for (address, answer) in [("sync", page), ("server", info)] {
                let given = Mock::given(path(format!("/api/{address}")));
                let given = given.respond_with(ResponseTemplate::new(200).set_body_json(answer));
                given.with_priority(1).mount(&server).await;
            }
            for id in [ASSET, PLAIN] {
                let given = Mock::given(path(format!("/api/assets/{id}/preview")));
                given.respond_with(png(wall(0))).mount(&server).await;
            }
            server
        });
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
        wait_for(&events, |event| *event == Event::RefreshFinished);
        let key = |id: &str| key_of(&library, &Scope::Library, id.parse().expect("an id"));
        let (raw, plain) = (key(ASSET), key(PLAIN));
        Self { runtime, server, library, events, raw, plain, directory }
    }

    /// What the library says of the light while the server answers so, and how often it fetches the picture for that.
    fn behind(&self, is_held: bool, told: ResponseTemplate, picture: ResponseTemplate, times: u64) -> LightBehind {
        let address = format!("/api/assets/{ASSET}/sensor-light");
        let _given = self.runtime.block_on(async {
            let picture = Mock::given(path(format!("{address}/picture"))).respond_with(picture).expect(times);
            let told = Mock::given(path(address.clone())).respond_with(told).expect(1);
            (told.mount_as_scoped(&self.server).await, picture.mount_as_scoped(&self.server).await)
        });
        self.library.light_behind(self.raw, is_held)
    }

    fn have_light(&self) -> SensorLight {
        let LightBehind::Ready(light) = self.behind(false, ready(&rendering()), png(wall(20)), 1) else {
            panic!("a light")
        };
        light
    }

    /// Saves an edit of the photo with the RAW and returns the command that the server gets of what `ask` queues.
    fn sent(&self, ask: impl FnOnce(&Library)) -> Value {
        let before = self.commands().len();
        ask(&self.library);
        self.library.refresh();
        wait_until(&self.events, || self.commands().len() > before);
        self.commands().swap_remove(before)["command"].clone()
    }

    /// Has edits wait for the server, which otherwise refuses them, so that they are undone.
    fn keep_waiting(&self) {
        let busy = Mock::given(path("/api/commands")).respond_with(problem(503, "busy")).with_priority(1);
        self.runtime.block_on(busy.mount(&self.server));
    }

    fn commands(&self) -> Vec<Value> {
        let requests = self.runtime.block_on(self.server.received_requests()).expect("recorded");
        let is_command = |request: &&Request| request.url.path() == "/api/commands";
        requests.iter().filter(is_command).map(|request| request.body_json().expect("JSON")).collect()
    }
}

/// An edit in the light of a lamp with a cool circle in it.
fn relit(library: &Library, key: i64, light: Option<&SensorLight>) -> Editor {
    let mut editor = library.editor(key).expect("the editor");
    if light.is_some() {
        editor.start_from_light();
    }
    editor.set_amount(Setting::Temperature, -80.0);
    editor.set_amount(Setting::Exposure, -1.0);
    let circle = MaskCircle { centre: [0.3, 0.3], radii: [0.2, 0.2], angle: 0.0, feather: 50.0 };
    let adjustments = MaskAdjustments { temperature: 30.0, ..MaskAdjustments::default() };
    editor.add_mask(Mask { circle: Some(circle), adjustments, ..Mask::default() });
    editor
}

#[test]
fn the_light_behind_a_raw_is_kept_until_the_server_has_another_or_none() {
    let home = Home::new(RAW_SINCE);
    let (library, raw) = (&home.library, home.raw);
    let none = || problem(500, "internal_error");
    assert!(library.kept_light(raw).is_none());
    assert!(matches!(home.behind(false, problem(404, "not_ready"), none(), 0), LightBehind::Making));
    assert!(matches!(home.behind(false, ready(&rendering()), problem(404, "not_ready"), 1), LightBehind::Making));
    assert!(library.kept_light(raw).is_none(), "half of it is none");

    home.have_light();
    assert!(library.kept_light(raw).is_some());
    assert!(matches!(home.behind(true, ready(&rendering()), none(), 0), LightBehind::Same));
    assert!(matches!(home.behind(false, ready(&rendering()), none(), 0), LightBehind::Ready(_)), "the kept one");
    // What says nothing of the light leaves it.
    let later = json!({ "state": "ready", "process": 2, "rendering": {} });
    let answers = [
        problem(404, "raw_not_found"),
        problem(404, "rendition_unavailable"),
        ready(&json!({ "curve": [] })),
        ResponseTemplate::new(200).set_body_json(later),
    ];
    for answer in answers {
        assert!(matches!(home.behind(true, answer, none(), 0), LightBehind::Same));
    }
    for answer in [none(), problem(507, "originals_unavailable"), ResponseTemplate::new(200).set_body_string("no")] {
        assert!(matches!(home.behind(true, answer, none(), 0), LightBehind::Unknown));
    }
    assert!(library.kept_light(raw).is_some());

    // The server developed the RAW anew.
    let mut other = rendering();
    other["rim"] = json!([0.01, 0.0]);
    assert!(matches!(home.behind(true, ready(&other), png(b"no picture".to_vec()), 1), LightBehind::Same));
    assert!(matches!(home.behind(true, ready(&other), png(wall(30)), 1), LightBehind::Ready(_)));
    assert!(matches!(home.behind(true, ready(&other), none(), 0), LightBehind::Same));

    let refused = || ResponseTemplate::new(200).set_body_json(json!({ "state": "refused", "reason": "unlike" }));
    assert!(matches!(home.behind(true, refused(), none(), 0), LightBehind::Refused));
    assert!(library.kept_light(raw).is_none());
}

#[test]
fn only_a_server_that_knows_of_light_is_asked_and_only_for_a_photo_with_a_raw() {
    for (editing, has_raw) in [(RAW_SINCE - 1, true), (RAW_SINCE, false)] {
        let home = Home::new(editing);
        let key = if has_raw { home.raw } else { home.plain };
        assert!(matches!(home.library.light_behind(key, false), LightBehind::Same));
        let asked = home.runtime.block_on(home.server.received_requests()).expect("recorded");
        assert!(!asked.iter().any(|request| request.url.path().contains("sensor-light")), "{editing}");
    }
}

#[test]
fn an_edit_from_the_light_is_drawn_here_as_the_editor_shows_it() {
    let home = Home::new(RAW_SINCE);
    let (library, raw) = (&home.library, home.raw);
    let light = home.have_light();
    let editor = relit(library, raw, Some(&light));
    let room = library.darkroom(raw).expect("the photo").lit(Some(light));
    let masks = editor.masks().to_vec();
    let development = library.development(&room, editor.base(), editor.adjustments(), &masks, true);
    let shown = room.drawn_whole(&development);
    assert!(development.is_lit());

    home.keep_waiting();
    library.save_edit(raw, &editor, None).expect("saved");
    let drawn = |size| library.image(raw, size).expect("the photo").image;
    assert_eq!(drawn(ImageSize::Full), shown);
    assert_eq!(drawn(ImageSize::Large), shown, "it has fewer pixels than either");
    std::fs::remove_dir_all(home.directory.path().join("cache/media/renderings")).expect("evicted");
    let without = drawn(ImageSize::Full);
    assert_ne!(without, shown, "only close to it");
    let picture = library.darkroom(raw).expect("the photo");
    let near = library.development(&picture, Base::Light, editor.adjustments(), &masks, true);
    assert!(without == picture.drawn_whole(&near) && !near.is_lit());
}

#[test]
fn the_server_is_told_what_an_edit_starts_from() {
    let home = Home::new(RAW_SINCE);
    let light = home.have_light();
    let command = home.sent(|library| {
        let editor = relit(library, home.raw, Some(&light));
        library.save_edit(home.raw, &editor, None).expect("saved");
    });
    assert_eq!((&command["type"], &command["edit"]["raw"]), (&json!("setPhotoEdit"), &json!(1)));
    let steps = command["steps"].as_array().expect("steps");
    assert!(steps.len() > 1 && steps.iter().all(|step| step["edit"]["raw"] == 1), "{steps:?}");

    // Another one, as the edit from before may still be there.
    let home = Home::new(RAW_SINCE);
    let command = home.sent(|library| {
        let mut editor = library.editor(home.raw).expect("the editor");
        editor.turn(1);
        library.save_edit(home.raw, &editor, None).expect("saved");
    });
    assert_eq!(command["edit"]["raw"], 0, "leaving it out would say nothing of it");

    let old = Home::new(RAW_SINCE - 1);
    let command = old.sent(|library| {
        library.save_edit(old.raw, &relit(library, old.raw, None), None).expect("saved");
    });
    assert_eq!(command["edit"].get("raw"), None, "it refuses the word");
}

#[test]
fn copied_light_does_the_same_to_photos_with_and_without_a_raw() {
    let home = Home::new(RAW_SINCE);
    let (library, both) = (&home.library, [home.plain, home.raw]);
    home.keep_waiting();
    let mut editor = library.editor(home.raw).expect("the editor");
    editor.start_from_light();
    editor.set_amount(Setting::Temperature, -80.0);
    assert!(library.copy_colour(&editor));
    let mut shown = Vec::new();
    let command = home.sent(|library| {
        assert_eq!(library.paste_colour_into(&both).expect("pasted").count, 2);
        shown = both.map(|key| library.shown_state(key).expect("the photo").expect("an edit")).to_vec();
    });
    assert_eq!((&command["type"], &command["raw"]), (&json!("adjustPhotos"), &json!(1)));
    assert_eq!(command["adjustments"], json!({ "temperature": -80.0 }), "on the scale it was copied on");

    let there = |of: usize| (shown[of].base(), shown[of].adjustments().temperature);
    assert_eq!(there(1), (Base::Light, -80.0));
    let acting = Base::Light.acting(editor.adjustments()).temperature;
    assert_eq!(there(0), (Base::Picture, acting.max(-100.0)));
}

#[test]
fn a_preset_is_on_the_scale_of_a_picture() {
    let home = Home::new(RAW_SINCE);
    let created = Mock::given(method("POST")).and(path("/api/presets"));
    home.runtime.block_on(created.respond_with(problem(400, "invalid_request")).with_priority(1).mount(&home.server));
    let mut editor = home.library.editor(home.raw).expect("the editor");
    editor.start_from_light();
    for temperature in [40.0, 100.0] {
        editor.set_amount(Setting::Temperature, temperature);
        let made = home.library.create_preset(editor.base(), editor.adjustments(), "Warm", None, true);
        assert!(made.is_err());
    }
    let requests = home.runtime.block_on(home.server.received_requests()).expect("recorded");
    let asked = requests.iter().filter(|request| request.method == "POST" && request.url.path() == "/api/presets");
    let asked = asked.map(|request| request.body_json::<Value>().expect("JSON")["adjustments"]["temperature"].clone());
    let acting = |temperature: f64| {
        let adjustments = elea_protocol::Adjustments { temperature, ..elea_protocol::Adjustments::default() };
        json!(Base::Light.acting(&adjustments).temperature)
    };
    assert_eq!(asked.collect::<Vec<_>>(), [acting(40.0), json!(100.0)]);
}
