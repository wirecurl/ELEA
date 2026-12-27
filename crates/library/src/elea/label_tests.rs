//! Stars and keywords: changed on this computer and by others, told by a server.

use std::sync::mpsc::Receiver;

use elea_protocol::LibraryKind;

use super::server_tests::{DEVICE, quit};
use super::testing::{MemorySecrets, PASSWORD, TestServer, open, paths, queue, wait_for, wait_until};
use crate::{Error, ErrorKind, Event, Labels, Library, Scope};

fn labels(stars: Option<u8>, keywords: &[&str]) -> Labels {
    Labels { stars, keywords: keywords.iter().map(ToString::to_string).collect() }
}

/// The key of the only photo.
fn only(library: &Library, events: &Receiver<Event>) -> i64 {
    wait_until(events, || library.timeline(&Scope::Library).expect("timeline").len() == 1);
    library.timeline(&Scope::Library).expect("timeline")[0].key
}

#[test]
fn what_is_said_offline_reaches_everyone_in_the_library() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[&bob]);
    let photo = server.upload(&anna, 1);
    server.move_to(&anna, &[photo], LibraryKind::Shared);

    let (directories, secrets) = ([(); 2].map(|()| tempfile::tempdir().expect("temp dir")), MemorySecrets::default());
    let (library, events) = open(&paths(&directories[0]), &secrets);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, DEVICE).expect("sign in");
    let key = only(&library, &events);
    assert!(library.tells_labels().expect("tells"));
    assert_eq!(library.labels(key).expect("labels"), Some(Labels::default()));

    server.stop();
    library.rate(key, Some(4)).expect("rate");
    library.label(key, " Strand ", true).expect("label");
    library.label(key, "Berge", true).expect("label");
    library.label(key, "berge", false).expect("label");
    assert!(matches!(library.label(key, " ", true), Err(Error::Unsupported)));
    assert_eq!(library.labels(key).expect("labels"), Some(labels(Some(4), &["Strand"])), "at once");
    wait_until(&events, || queue(&library).held_up.is_some_and(|(kind, _)| kind == ErrorKind::Offline));
    quit(library, &events);
    let (library, events) = open(&paths(&directories[0]), &secrets);
    assert_eq!(library.labels(key).expect("labels"), Some(labels(Some(4), &["Strand"])), "kept over a restart");

    server.restart();
    library.refresh();
    while queue(&library).pending > 0 {
        let event = wait_for(&events, |_| true);
        assert!(!matches!(event, Event::ChangeFailed(..) | Event::LeftOut(_)), "{event:?}");
    }
    let (theirs, their_events) = open(&paths(&directories[1]), &MemorySecrets::default());
    theirs.sign_in_elea(&server.url, &bob.username, PASSWORD, DEVICE).expect("sign in");
    let their_key = only(&theirs, &their_events);
    assert_eq!(theirs.labels(their_key).expect("labels"), Some(labels(Some(4), &["Strand"])));
    theirs.rate(their_key, None).expect("rate");
    theirs.label(their_key, "STRAND", false).expect("label");
    wait_until(&events, || library.labels(key).expect("labels") == Some(Labels::default()));
}
