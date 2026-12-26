//! What photos show: corrected on this computer, told by a server and by one that does not know it.

use std::sync::mpsc::Receiver;

use elea_protocol::{Collection, Command, ContentChange, PhotoContent};
use serde_json::json;
use uuid::Uuid;
use wiremock::matchers::{path, query_param};
use wiremock::{Mock, ResponseTemplate};

use super::server_tests::{DEVICE, one_user, quit};
use super::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, queue, wait_for, wait_until};
use crate::{ErrorKind, Event, Library, LibraryFilter, ReadSoFar, RecognitionState, Scope};

/// The library shows as many receipts and documents.
fn counts(library: &Library) -> [usize; 2] {
    [Collection::Receipts, Collection::Documents]
        .map(|collection| library.timeline(&Scope::Collection(collection)).expect("timeline").len())
}

fn key_of(library: &Library, id: Uuid) -> i64 {
    let rows = library.timeline(&Scope::Library).expect("timeline");
    let is_it = |key: &i64| library.asset_id(*key).expect("id") == id.to_string();
    rows.iter().map(|row| row.key).find(is_it).expect("the asset")
}

fn say(server: &TestServer, user: &User, assets: &[Uuid], content: PhotoContent, belongs: bool) {
    let change = ContentChange { asset_ids: assets.to_vec(), content, belongs };
    assert_eq!(server.command(user, Command::SetContent(change)), 200);
}

/// Waits until everything is sent and read again, which fails nothing.
fn sent(library: &Library, events: &Receiver<Event>) {
    let is_wrong = |event: &Event| matches!(event, Event::ChangeFailed(..) | Event::LeftOut(_));
    while queue(library).pending > 0 {
        let event = wait_for(events, |_| true);
        assert!(!is_wrong(&event), "{event:?}");
    }
    wait_for(events, |event| *event == Event::RefreshFinished);
}

#[test]
fn a_correction_made_offline_reaches_the_server_and_everyone_in_the_library() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[&bob]);
    let [own, ours, bobs] = [1, 2, 3].map(|seed| server.upload(if seed == 3 { &bob } else { &anna }, seed));
    server.move_to(&anna, &[ours], elea_protocol::LibraryKind::Shared);
    server.move_to(&bob, &[bobs], elea_protocol::LibraryKind::Shared);
    say(&server, &anna, &[own, ours, bobs], PhotoContent::Receipt, true);

    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || counts(&library) == [3, 0]);
    let keys = [own, ours, bobs].map(|id| key_of(&library, id));
    library.set_library_filter(LibraryFilter::Shared);
    assert_eq!(counts(&library), [2, 0]);
    library.set_library_filter(LibraryFilter::All);

    server.stop();
    let denied = library.deny_content(&keys, PhotoContent::Receipt).expect("deny");
    assert_eq!((denied.count, counts(&library)), (3, [0, 0]), "at once");
    let said = library.recognise(keys[0], &[PhotoContent::Document]).expect("recognise");
    assert_eq!((said.count, counts(&library)), (1, [0, 1]));
    wait_until(&events, || queue(&library).held_up.is_some_and(|(kind, _)| kind == ErrorKind::Offline));
    quit(library, &events);
    let (library, events) = open(&paths(&directory), &secrets);
    assert_eq!((counts(&library), queue(&library).pending), ([0, 1], 2), "kept over a restart");

    server.restart();
    library.refresh();
    sent(&library, &events);
    let traits = |user: &User, id: Uuid| server.asset(user, id).expect("seen").traits;
    assert_eq!((traits(&anna, own).document, traits(&anna, own).receipt), (true, false));
    assert!(!traits(&bob, ours).receipt && !traits(&bob, bobs).receipt);
    assert_eq!(counts(&library), [0, 1]);

    // Bob says otherwise of one, which the user's taking back leaves.
    say(&server, &bob, &[ours], PhotoContent::Receipt, true);
    wait_until(&events, || counts(&library) == [1, 1]);
    library.undo_contents(&said.undo).expect("undo");
    library.undo_contents(&denied.undo).expect("undo");
    assert_eq!(counts(&library), [3, 0]);
    sent(&library, &events);
    assert!([own, ours, bobs].iter().all(|&id| traits(&anna, id).receipt));
    assert!(library.undo_contents("nothing").is_err());
}

#[test]
fn a_photo_in_the_trash_since_is_left_out_of_a_correction_and_told() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let id = server.upload(&anna, 1);
    say(&server, &anna, &[id], PhotoContent::Receipt, true);
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || counts(&library) == [1, 0]);
    let key = key_of(&library, id);
    quit(library, &events);
    server.command(&anna, Command::Trash(elea_protocol::AssetSelection { asset_ids: vec![id] }));
    server.stop();

    let (library, events) = open(&paths(&directory), &secrets);
    library.deny_content(&[key], PhotoContent::Receipt).expect("deny");
    assert_eq!(counts(&library), [0, 0]);
    server.restart();
    library.refresh();
    let told = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..) | Event::LeftOut(_)));
    assert!(matches!(told, Event::LeftOut(1)), "{told:?}");
    assert_eq!(queue(&library).pending, 0);
    assert_eq!(library.contents(key).expect("contents"), Some(vec![PhotoContent::Receipt]), "as the server has it");
}

#[test]
fn tells_how_far_recognising_is_in_what_the_library_shows() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(library.collection_progress().expect("an answer"), None, "an older server does not know the address");

    let looked = |state: &str, read: u64| json!({ "state": state, "photos": { "read": read, "total": 7 } });
    runtime.block_on(async {
        for (scope, read) in [("all", 3), ("shared", 2)] {
            let body = json!({ "contents": looked("working", read), "qrCodes": looked("modelMissing", 0) });
            let answer = ResponseTemplate::new(200).set_body_json(body);
            let asked = Mock::given(path("/api/collections/progress")).and(query_param("scope", scope));
            asked.respond_with(answer).mount(&server).await;
        }
        let failure = ResponseTemplate::new(503);
        let asked = Mock::given(path("/api/collections/progress")).and(query_param("scope", "personal"));
        asked.respond_with(failure).mount(&server).await;
    });
    for (filter, read) in [(LibraryFilter::All, 3), (LibraryFilter::Shared, 2)] {
        library.set_library_filter(filter);
        let progress = library.collection_progress().expect("an answer").expect("known");
        assert_eq!(progress.contents.photos, ReadSoFar { read, total: 7 });
        assert_eq!(progress.contents.state, RecognitionState::Working);
        assert_eq!(progress.qr_codes.state, RecognitionState::ModelMissing);
    }
    library.set_library_filter(LibraryFilter::Personal);
    library.collection_progress().expect_err("it cannot say now");
}
