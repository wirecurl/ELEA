//! Photos like another one, against a server that answers as it is told.

use std::sync::mpsc::Receiver;

use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{ASSET, DEVICE, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, wait_for};
use crate::{ErrorKind, Event, Library, Scope};

/// A library signed in at a server of three photos.
struct Home {
    library: Library,
    server: MockServer,
    runtime: tokio::runtime::Runtime,
    /// In the order they were taken.
    photos: [Uuid; 3],
    _events: Receiver<Event>,
    _directory: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let photos = [ASSET.parse().expect("an id"), Uuid::now_v7(), Uuid::now_v7()];
        let server = runtime.block_on(async {
            let server = one_user().await;
            let sync = reqwest::get(format!("{}/api/sync", server.uri())).await.expect("an answer");
            let mut page: Value = sync.json().await.expect("a page");
            let assets = photos.iter().zip(0..).map(|(id, second)| {
                let mut asset = page["assets"][0].clone();
                asset["id"] = json!(id);
                asset["createdAt"] = json!(format!("2026-12-20T10:00:0{second}Z"));
                asset
            });
            page["assets"] = assets.collect();
            let answer = ResponseTemplate::new(200).set_body_json(page);
            Mock::given(path("/api/sync")).respond_with(answer).with_priority(1).mount(&server).await;
            Mock::given(path("/api/commands")).respond_with(ResponseTemplate::new(503)).mount(&server).await;
            server
        });
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
        wait_for(&events, |event| *event == Event::RefreshFinished);
        Self { library, server, runtime, photos, _events: events, _directory: directory }
    }

    /// The keys of the photos in the order they were taken.
    fn keys(&self) -> Vec<i64> {
        self.library.timeline(&Scope::Library).expect("timeline").iter().rev().map(|row| row.key).collect()
    }

    /// Asks about the first photo and answers so.
    fn ask(&self, answer: ResponseTemplate) -> Result<Vec<i64>, ErrorKind> {
        let given = Mock::given(path(format!("/api/assets/{ASSET}/nearby"))).respond_with(answer).expect(1);
        let answered = self.runtime.block_on(given.mount_as_scoped(&self.server));
        let found = self.library.nearby(self.keys()[0]).map_err(|error| error.kind());
        drop(answered);
        found
    }
}

fn found(ids: &[Uuid]) -> ResponseTemplate {
    let photos = ids.iter().map(|id| {
        json!({
            "id": id, "libraryId": id, "contributorId": id, "kind": "image", "aspectRatio": 1.5, "thumbhash": null,
            "capture": null, "durationMs": null, "favourite": false, "livePhoto": false, "raw": false, "stack": null,
        })
    });
    ResponseTemplate::new(200).set_body_json(photos.collect::<Vec<_>>())
}

#[test]
fn those_the_server_finds_come_in_its_order_without_what_the_library_does_not_show() {
    let home = Home::new();
    let keys = home.keys();
    let [first, second, third] = home.photos;
    assert_eq!(home.ask(found(&[first, second, third])), Ok(keys.clone()));
    assert_eq!(home.ask(found(&[first, Uuid::now_v7(), third])), Ok(vec![keys[0], keys[2]]), "not synchronised yet");
    assert_eq!(home.ask(found(&[first])), Ok(vec![keys[0]]));

    home.library.trash(&keys[1..2]).expect("trash");
    assert_eq!(home.ask(found(&[first, second, third])), Ok(vec![keys[0], keys[2]]), "in the trash here already");
}

#[test]
fn what_kept_the_server_from_finding_any_is_told_apart() {
    let home = Home::new();
    let problem = |code: &str| ResponseTemplate::new(404).set_body_json(json!({ "error": code, "message": "" }));
    assert_eq!(home.ask(problem("not_found")), Err(ErrorKind::Unsupported), "an older server");
    assert_eq!(home.ask(problem("asset_not_found")), Err(ErrorKind::AssetsGone));
    assert_eq!(home.ask(ResponseTemplate::new(503)), Err(ErrorKind::Offline));
    assert!(home.library.nearby(4711).is_err(), "no photo has this key");
}
