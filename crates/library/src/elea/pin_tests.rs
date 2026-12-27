//! What is pinned to the top of the collections: here, on another device and at a server that does not know it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use elea_protocol::{Collection, Command, Pin as ServerPin, PinSelection};
use reqwest::Method;
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::path;
use wiremock::{Mock, Request, ResponseTemplate};

use super::server_tests::{DEVICE, one_user, quit, sent};
use super::testing::{MemorySecrets, PASSWORD, TestServer, open, paths, wait_for, wait_until};
use crate::{ErrorKind, Event, Library, Pin};

fn pins(library: &Library) -> Vec<Pin> {
    library.pins().expect("pins").unwrap_or_default()
}

#[test]
fn a_pin_made_offline_joins_those_of_another_device() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]);
    let munich = server.upload_at(&anna, 1, 48.1374, 11.5755);
    let person = server.find_people(&anna, false, &[(Some("Pat"), &[munich])])[0];
    let pin = |pin| assert_eq!(server.command(&anna, Command::Pin(PinSelection { pin })), 200);
    pin(ServerPin::Album { album_id: album });
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, DEVICE).expect("sign in");
    let lake = Pin::Album(album.to_string());
    wait_until(&events, || pins(&library) == [lake.clone()] && !library.places().expect("places").is_empty());
    quit(library, &events);
    pin(ServerPin::Collection { collection: Collection::Raw });
    server.stop();

    let (library, events) = open(&paths(&directory), &secrets);
    let (city, pat) = (Pin::Place("Munich".to_owned()), Pin::Person(person.to_string()));
    library.pin(&city).expect("pin");
    library.pin(&pat).expect("pin");
    library.move_pin(&pat, Some(&lake)).expect("move");
    assert_eq!(pins(&library), [pat.clone(), lake.clone(), city.clone()], "at once");
    server.restart();
    library.refresh();
    let expected = [pat.clone(), lake.clone(), Pin::Collection(Collection::Raw), city.clone()];
    wait_until(&events, || pins(&library) == expected);
    sent(&library, &events);
    assert_eq!(pins(&library), expected);

    library.unpin(&lake).expect("unpin");
    sent(&library, &events);
    let told = server.call(&anna, Method::GET, "pins", None);
    let kinds: Vec<_> = told.as_array().expect("pins").iter().map(|pin| pin["kind"].clone()).collect();
    assert_eq!(json!(kinds), json!(["person", "collection", "place"]));

    // What the server refuses goes again.
    let gone = Pin::Album(Uuid::now_v7().to_string());
    library.pin(&gone).expect("pin");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::AlbumGone, _)), "{failed:?}");
    assert!(!pins(&library).contains(&gone));
}

#[test]
fn a_change_shows_until_the_list_that_tells_of_it_comes() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let album = Uuid::now_v7();
    let user = json!({ "id": Uuid::now_v7(), "name": "Anna" });
    let told = [
        ("pins", json!([])),
        (
            "albums",
            json!([{
                "id": album, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z", "assetCount": 0,
                "coverAssetId": null, "coverThumbhash": null, "coverInLibrary": false, "coverChosen": false,
                "owner": user, "role": "owner", "memberCount": 0, "smart": true, "criteriaGone": false,
                "newestLocal": null,
            }]),
        ),
    ];
    let fails = Arc::new(AtomicBool::new(false));
    runtime.block_on(async {
        for (list, told) in told {
            let fails = Arc::clone(&fails);
            let answer = move |_: &Request| {
                let fails = fails.load(Ordering::SeqCst);
                if fails { ResponseTemplate::new(500) } else { ResponseTemplate::new(200).set_body_json(&told) }
            };
            Mock::given(path(format!("/api/{list}"))).respond_with(answer).mount(&server).await;
        }
        let taken =
            ResponseTemplate::new(200).set_body_json(json!({ "id": album, "appliedAt": "2026-12-01T10:00:00Z" }));
        Mock::given(path("/api/commands")).respond_with(taken).mount(&server).await;
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    let shown = || {
        let albums = library.albums().expect("albums").into_iter().map(|album| album.name);
        (pins(&library), albums.collect::<Vec<_>>())
    };
    let told = (vec![], vec!["Lake".to_owned()]);
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(shown(), told);

    fails.store(true, Ordering::SeqCst);
    library.pin(&Pin::Favorites).expect("pin");
    library.rename_album(&album.to_string(), "Sea").expect("rename");
    let changed = (vec![Pin::Favorites], vec!["Sea".to_owned()]);
    assert_eq!(shown(), changed);
    let seen = sent(&library, &events);
    assert!(seen.contains(&Event::RefreshFinished), "{seen:?}");
    assert_eq!(shown(), changed);
    library.refresh();
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(shown(), changed);

    // The server took the changes and tells nothing of them, so it knows better.
    fails.store(false, Ordering::SeqCst);
    library.refresh();
    wait_until(&events, || shown() == told);
}

#[test]
fn a_server_from_before_pins_has_none() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(library.pins().expect("pins"), None);
    let refused = library.pin(&Pin::Favorites).expect_err("no pins");
    assert_eq!(refused.kind(), ErrorKind::Unsupported);
}
