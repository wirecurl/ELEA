//! The light on the sensor behind the RAW of a photo: got and kept.

use elea_editing::SensorLight;
use elea_protocol::RAW_SINCE;
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, key_of, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, wait_for};
use crate::{Event, Library, LightBehind, Scope};

/// Beside [`ASSET`], which has a RAW, one that has none.
const PLAIN: &str = "0b6c9a3e-8f2d-4a71-9c55-1e2f3a4b5c6e";

struct Home {
    runtime: tokio::runtime::Runtime,
    server: MockServer,
    library: Library,
    raw: i64,
    plain: i64,
    _directory: tempfile::TempDir,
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
        Self { runtime, server, library, raw, plain, _directory: directory }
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
