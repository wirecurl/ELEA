//! How the trips the server found come here, whatever it answers, and what the user says of them goes there.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{path, query_param};
use wiremock::{Mock, Request, ResponseTemplate};

use super::server_tests::{DEVICE, one_user};
use super::testing::{MemorySecrets, PASSWORD, open, paths, wait_for, wait_until};
use crate::{ErrorKind, Event, Library};

fn names(library: &Library) -> Vec<(Option<String>, bool)> {
    library.trips().expect("trips").into_iter().map(|trip| (trip.name, trip.is_hidden)).collect()
}

#[test]
fn trips_follow_the_server_and_stay_without_an_answer() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let [user, photo, trip] = std::array::from_fn(|_| Uuid::now_v7());
    let found = |name: Option<&str>| {
        let part = json!({
            "contributorId": user, "from": "2026-05-15T08:00:00.000000000", "to": "2026-05-17T20:00:00.000000000",
        });
        ResponseTemplate::new(200).set_body_json(json!([{
            "id": trip, "name": name, "hidden": false, "parts": [part], "coverAssetId": photo,
            "destination": { "kind": "countries", "countryCodes": ["AT", "IT"] }, "coverThumbhash": null,
        }]))
    };
    let sync = json!({
        "users": [], "stacks": [], "albums": [], "albumAssets": [], "tombstones": [], "cursor": "1", "hasMore": false,
        "trashDays": 30, "libraries": [{ "id": user, "kind": "personal", "name": null, "members": [] }],
        "assets": [{
            "id": photo, "libraryId": user, "contributorId": user, "kind": "image", "place": null,
            "capture": { "local": "2026-05-16T12:00:00.000000000", "offsetSeconds": 7200, "source": "offset" },
            "width": 4, "height": 3, "durationMs": null, "livePhoto": false, "cameraPhoto": true, "favourite": false,
            "archived": false, "caption": null, "trashedAt": null, "trashedBy": null, "display": "processed",
            "primaryResourceId": photo, "stackId": null, "thumbhash": null, "createdAt": "2026-05-16T10:00:00Z",
            "resources": [], "takenByContributor": true, "traits": {},
        }],
    });
    let answer = Arc::new(Mutex::new(found(None)));
    let refusal = |status, code| ResponseTemplate::new(status).set_body_json(json!({ "error": code, "message": "" }));
    let commands: Arc<Mutex<Vec<Value>>> = Arc::default();
    runtime.block_on(async {
        let said = Arc::clone(&answer);
        let trips = Mock::given(path("/api/trips")).and(query_param("scope", "all"));
        trips.respond_with(move |_: &Request| said.lock().expect("lock").clone()).mount(&server).await;
        let all = Mock::given(path("/api/sync")).respond_with(ResponseTemplate::new(200).set_body_json(sync));
        all.with_priority(1).mount(&server).await;
        let (sent, gone) = (Arc::clone(&commands), refusal(404, "trip_not_found"));
        let refused = Mock::given(path("/api/commands")).respond_with(move |request: &Request| {
            sent.lock().expect("lock").push(request.body_json().expect("a command"));
            gone.clone()
        });
        refused.mount(&server).await;
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || names(&library) == [(None, false)]);
    wait_for(&events, |event| *event == Event::RefreshFinished);

    let refresh = |said: ResponseTemplate| {
        *answer.lock().expect("lock") = said;
        library.refresh();
        wait_for(&events, |event| *event == Event::RefreshFinished);
        names(&library)
    };
    assert_eq!(refresh(found(Some("Alps"))), [(Some("Alps".to_owned()), false)]);
    assert_eq!(refresh(refusal(500, "internal")), [(Some("Alps".to_owned()), false)]);

    // What the server refuses goes again.
    library.rename_trip(&trip.to_string(), " Dolomites ").expect("rename");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::TripGone, _)), "{failed:?}");
    assert_eq!(names(&library), [(Some("Alps".to_owned()), false)]);
    library.rename_trip(&trip.to_string(), " ").expect("rename");
    wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    library.hide_trip(&trip.to_string(), true).expect("hide");
    wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    let commands: Vec<Value> = commands.lock().expect("lock").iter().map(|sent| sent["command"].clone()).collect();
    assert_eq!(
        commands,
        [
            json!({ "type": "renameTrip", "tripId": trip, "name": "Dolomites" }),
            json!({ "type": "renameTrip", "tripId": trip, "name": null }),
            json!({ "type": "setTripHidden", "tripId": trip, "hidden": true }),
        ]
    );
    library.hide_trip("no id", true).expect_err("no Elea id");

    // As after going back to an older server. Each refusal set off a refresh as well, which may end only now.
    *answer.lock().expect("lock") = refusal(404, "not_found");
    library.refresh();
    wait_until(&events, || names(&library).is_empty());
}
