//! Links to albums against a real server.

use std::sync::mpsc::Receiver;

use elea_protocol::LinkAccess;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, wait_until};
use crate::{AlbumLink, Error, ErrorKind, Event, Library, NewAlbumLink};

fn signed_in(server: &TestServer, user: &User) -> (Library, Receiver<Event>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.url, &user.username, PASSWORD, "test-host").expect("sign in");
    (library, events, directory)
}

fn knows(library: &Library, album: &str) -> bool {
    library.albums().expect("albums").iter().any(|known| known.id == album)
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[test]
fn a_link_shows_the_album_until_it_is_revoked() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[server.upload(&anna, 1)]).to_string();
    let (library, _events, _directory) = signed_in(&server, &anna);
    let none = library.album_links(&album).expect("links");
    assert_eq!((none.links, none.is_shareable), (vec![], true));

    let address = library.create_album_link(&album, NewAlbumLink::default()).expect("create");
    assert_eq!(server.open_link(&address), 200);
    let found = library.album_links(&album).expect("links").links.remove(0);
    let AlbumLink { id, created_at, .. } = found.clone();
    assert!((now() - created_at).abs() < 60, "{created_at}");
    let plain = AlbumLink {
        id: id.clone(),
        label: None,
        created_at,
        expires_at: None,
        has_password: false,
        allows_downloads: false,
        gives_originals: false,
        access: LinkAccess::View,
    };
    assert_eq!(found, plain);

    library.revoke_album_link(&album, &id).expect("revoke");

    assert_eq!(server.open_link(&address), 404);
    assert_eq!(library.album_links(&album).expect("links").links, []);
    let again = library.revoke_album_link(&album, &id).expect_err("revoked");
    assert_eq!(again.kind(), ErrorKind::LinkGone);
}

#[test]
fn a_link_is_made_as_wished() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]).to_string();
    let (library, _events, _directory) = signed_in(&server, &anna);
    let expires_at = now() + 86_400;
    let wished = NewAlbumLink {
        label: Some("Grandma".to_owned()),
        expires_at: Some(expires_at),
        password: Some("open sesame".to_owned()),
        allows_downloads: true,
        gives_originals: true,
        accepts_future_photos: false,
    };
    library.create_album_link(&album, NewAlbumLink::default()).expect("create");
    let address = library.create_album_link(&album, wished).expect("create");

    assert_eq!(server.unlock_link(&address, "open says me"), 401);
    assert_eq!(server.unlock_link(&address, "open sesame"), 204);
    let links = library.album_links(&album).expect("links").links;
    let labels: Vec<_> = links.iter().map(|link| link.label.as_deref()).collect();
    assert_eq!(labels, [Some("Grandma"), None], "the newest comes first");
    let link = &links[0];
    assert_eq!((link.expires_at, link.has_password, link.allows_downloads), (Some(expires_at), true, true));
    assert!(link.gives_originals);
}

#[test]
fn downloads_tell_no_place_unless_the_user_wants_it() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]).to_string();
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || library.account().is_some_and(|account| account.chooses_link_files()));

    let link = NewAlbumLink { allows_downloads: true, ..NewAlbumLink::default() };
    library.create_album_link(&album, link).expect("create");

    let link = library.album_links(&album).expect("links").links.remove(0);
    assert_eq!((link.allows_downloads, link.gives_originals), (true, false));
}

#[test]
fn what_guests_add_to_is_told_apart() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]);
    server.guest_link(&anna, album, LinkAccess::Add);
    server.guest_link(&anna, album, LinkAccess::ViewAndAdd);
    let (library, _events, _directory) = signed_in(&server, &anna);

    let links = library.album_links(&album.to_string()).expect("links").links;

    let access: Vec<_> = links.iter().map(|link| link.access).collect();
    assert_eq!(access, [LinkAccess::ViewAndAdd, LinkAccess::Add]);
}

#[test]
fn a_smart_album_gets_a_link_once_the_user_accepts_what_comes_later() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let person = server.find_people(&anna, false, &[(Some("Cleo"), &[server.upload(&anna, 1)])]).remove(0);
    let smart = |rule: serde_json::Value| server.smart_album(&anna, "Photos", &rule).to_string();
    let photos = smart(json!({ "version": 1, "scope": "all", "kind": "image" }));
    let without = smart(json!({ "version": 1, "scope": "all", "kind": "image", "withoutPeople": [person] }));
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || knows(&library, &without));
    let accepted = || NewAlbumLink { accepts_future_photos: true, ..NewAlbumLink::default() };

    let refused = library.create_album_link(&photos, NewAlbumLink::default()).expect_err("nobody accepted");
    assert_eq!(refused.kind(), ErrorKind::FuturePhotosNotAccepted);
    let address = library.create_album_link(&photos, accepted()).expect("create");
    assert_eq!(server.open_link(&address), 200);
    assert!(library.album_links(&photos).expect("links").is_shareable);

    assert!(!library.album_links(&without).expect("links").is_shareable);
    let blocked = library.create_album_link(&without, accepted()).expect_err("it leaves somebody out");
    assert_eq!(blocked.kind(), ErrorKind::AlbumNotShareable);
}

#[test]
fn what_the_server_does_not_take_is_told() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let album = server.album(&anna, "Lake", &[]).to_string();
    let foreign = server.album(&ben, "Garden", &[]);
    server.share_album(&ben, foreign, &anna, elea_protocol::AlbumMemberRole::Contributor);
    let (library, _events, _directory) = signed_in(&server, &anna);
    let create = |album: &str, link| library.create_album_link(album, link).expect_err("refused").kind();

    let past = NewAlbumLink { expires_at: Some(now() - 60), ..NewAlbumLink::default() };
    assert_eq!(create(&album, past), ErrorKind::LinkExpiryPast);
    let beyond = NewAlbumLink { expires_at: Some(i64::MAX), ..NewAlbumLink::default() };
    assert!(matches!(library.create_album_link(&album, beyond), Err(Error::InvalidDay)));
    let short = NewAlbumLink { password: Some("sesame".to_owned()), ..NewAlbumLink::default() };
    assert_eq!(create(&album, short), ErrorKind::Other);
    assert_eq!(library.album_links(&album).expect("links").links, []);

    assert_eq!(create(&foreign.to_string(), NewAlbumLink::default()), ErrorKind::AlbumForbidden);
    let theirs = library.album_links(&foreign.to_string()).expect_err("somebody else's");
    assert_eq!(theirs.kind(), ErrorKind::AlbumForbidden);
    assert_eq!(create(&Uuid::now_v7().to_string(), NewAlbumLink::default()), ErrorKind::AlbumGone);
    assert_eq!(library.revoke_album_link(&album, "nothing").expect_err("no id").kind(), ErrorKind::LinkGone);
}

#[test]
fn nothing_waits_for_the_server() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]).to_string();
    let (library, _events, _directory) = signed_in(&server, &anna);
    library.create_album_link(&album, NewAlbumLink::default()).expect("create");
    let link = library.album_links(&album).expect("links").links.remove(0).id;
    server.stop();

    let refused = [
        library.album_links(&album).map(drop),
        library.create_album_link(&album, NewAlbumLink::default()).map(drop),
        library.revoke_album_link(&album, &link),
    ];
    for refused in refused {
        assert_eq!(refused.expect_err("offline").kind(), ErrorKind::Offline);
    }
    assert_eq!(library.queue().expect("queue").pending, 0);

    server.restart();
    assert_eq!(library.album_links(&album).expect("links").links.len(), 1);
    library.sign_out().expect("sign out");
    assert!(matches!(library.album_links(&album), Err(Error::SignedOut)));
}
