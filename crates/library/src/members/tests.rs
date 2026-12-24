//! Sharing albums against a real server.

use std::sync::mpsc::Receiver;

use elea_protocol::AlbumMemberRole;
use serde_json::json;
use uuid::Uuid;

use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, wait_until};
use crate::{AlbumMember, AlbumRole, AlbumSharing, AlbumSummary, Error, ErrorKind, Event, Library, Member};

fn signed_in(server: &TestServer, user: &User) -> (Library, Receiver<Event>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.url, &user.username, PASSWORD, "test-host").expect("sign in");
    (library, events, directory)
}

fn listed(library: &Library, album: &str) -> Option<AlbumSummary> {
    library.albums().expect("albums").into_iter().find(|summary| summary.id == album)
}

fn member(user: &User, name: &str, can_add: bool, count: u32) -> AlbumMember {
    AlbumMember { id: user.id.to_string(), name: name.to_owned(), is_user: false, can_add, count }
}

/// What the library lists of the album at once after a change says so too.
fn members(library: &Library, album: &str) -> (Vec<(String, bool)>, u32) {
    let sharing = library.album_sharing(album).expect("sharing");
    let members = sharing.members.into_iter().map(|member| (member.name, member.can_add)).collect();
    (members, listed(library, album).expect("the album").members)
}

#[test]
fn the_owner_shares_changes_and_ends() {
    let server = TestServer::start();
    let (anna, ben, clara) = (server.admin().clone(), server.add_user("ben"), server.add_user("clara"));
    let id = server.album(&anna, "Lake", &[server.upload(&anna, 1)]);
    let album = id.to_string();
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || listed(&library, &album).is_some());

    let alone = library.album_sharing(&album).expect("sharing");
    let (owner, members_of) = (alone.owner.clone(), alone.members.len());
    assert!(owner.is_user);
    assert_eq!((members_of, alone.allows_downloads, alone.is_shareable), (0, false, true));
    let candidates = library.album_candidates(&album).expect("candidates");
    let mut names: Vec<_> = candidates.into_iter().map(|person| person.name).collect();
    names.sort();
    assert_eq!(names, ["BEN", "CLARA"]);

    library.share_album(&album, &ben.id.to_string(), false, false).expect("share");
    assert_eq!(members(&library, &album), (vec![("BEN".to_owned(), false)], 1));
    library.share_album(&album, &ben.id.to_string(), true, false).expect("change");
    library.share_album(&album, &clara.id.to_string(), false, false).expect("share");
    server.put_into_album(&ben, id, &[server.upload(&ben, 2), server.upload(&ben, 3)]);
    library.allow_album_downloads(&album, true).expect("allow");

    let shared = library.album_sharing(&album).expect("sharing");
    let all = vec![member(&ben, "BEN", true, 2), member(&clara, "CLARA", false, 0)];
    assert_eq!(shared, AlbumSharing { owner, members: all, allows_downloads: true, is_shareable: true });
    assert_eq!(library.album_candidates(&album).expect("candidates"), []);
    assert_eq!(listed(&library, &album).expect("the album").count, 3);

    library.unshare_album(&album, &ben.id.to_string()).expect("end");

    // What Ben added went with them, and the library shows that at once.
    assert_eq!(members(&library, &album), (vec![("CLARA".to_owned(), false)], 1));
    assert_eq!(listed(&library, &album).expect("the album").count, 1);
    let again = library.unshare_album(&album, &ben.id.to_string()).expect_err("no member any more");
    assert_eq!(again.kind(), ErrorKind::NotAlbumMember);
}

#[test]
fn a_member_sees_who_is_in_it_and_leaves() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let id = server.album(&ben, "Lake", &[server.upload(&ben, 1)]);
    server.share_album(&ben, id, &anna, AlbumMemberRole::Contributor);
    let own = server.upload(&anna, 2);
    server.put_into_album(&anna, id, &[own]);
    let album = id.to_string();
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || listed(&library, &album).is_some_and(|album| album.role == AlbumRole::Contributor));

    let sharing = library.album_sharing(&album).expect("sharing");
    assert_eq!(sharing.owner, Member { name: "BEN".to_owned(), is_user: false });
    assert!(sharing.members.iter().all(|member| member.is_user && member.count == 1));
    assert!(!sharing.is_shareable);
    let ben_id = ben.id.to_string();
    for refused in [library.share_album(&album, &ben_id, true, false), library.allow_album_downloads(&album, true)] {
        assert_eq!(refused.expect_err("not the owner").kind(), ErrorKind::AlbumForbidden);
    }

    library.leave_album(&album).expect("leave");

    assert_eq!(listed(&library, &album), None);
    assert_eq!(library.album_sharing(&album).expect_err("left").kind(), ErrorKind::AlbumGone);
    assert!(server.asset(&anna, own).is_some(), "it stays in the library");
}

#[test]
fn a_smart_album_is_shared_once_the_user_accepts_what_comes_later() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    server.upload(&anna, 1);
    let person = server.find_people(&anna, false, &[(Some("Cleo"), &[server.upload(&anna, 2)])]).remove(0);
    let smart = |rule: serde_json::Value| server.smart_album(&anna, "Photos", &rule).to_string();
    let photos = smart(json!({ "version": 1, "scope": "all", "kind": "image" }));
    let without = smart(json!({ "version": 1, "scope": "all", "kind": "image", "withoutPeople": [person] }));
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || listed(&library, &without).is_some());
    let ben = ben.id.to_string();

    assert!(library.album_sharing(&photos).expect("sharing").is_shareable);
    library.share_album(&photos, &ben, false, false).expect_err("nobody accepted");
    let adding = library.share_album(&photos, &ben, true, true).expect_err("it fills itself");
    assert_eq!(adding.kind(), ErrorKind::SmartAlbum);
    library.share_album(&photos, &ben, false, true).expect("share");
    assert_eq!(members(&library, &photos), (vec![("BEN".to_owned(), false)], 1));

    assert!(!library.album_sharing(&without).expect("sharing").is_shareable);
    let blocked = library.share_album(&without, &ben, false, true).expect_err("it leaves somebody out");
    assert_eq!(blocked.kind(), ErrorKind::AlbumNotShareable);
}

#[test]
fn nothing_waits_for_the_server() {
    let mut server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let id = server.album(&anna, "Lake", &[]);
    server.share_album(&anna, id, &ben, AlbumMemberRole::Viewer);
    let (album, ben) = (id.to_string(), ben.id.to_string());
    let (library, events, _directory) = signed_in(&server, &anna);
    wait_until(&events, || listed(&library, &album).is_some());
    server.stop();

    let refused = [
        library.album_sharing(&album).map(drop),
        library.album_candidates(&album).map(drop),
        library.share_album(&album, &ben, true, false),
        library.unshare_album(&album, &ben),
        library.leave_album(&album),
        library.allow_album_downloads(&album, true),
    ];
    for refused in refused {
        assert_eq!(refused.expect_err("offline").kind(), ErrorKind::Offline);
    }
    assert_eq!(library.queue().expect("queue").pending, 0);
    assert_eq!(listed(&library, &album).expect("the album").members, 1);

    server.restart();
    library.unshare_album(&album, &ben).expect("back");
    assert_eq!(members(&library, &album), (vec![], 0));
}

#[test]
fn what_is_gone_is_not_shared() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let album = server.album(&anna, "Lake", &[]).to_string();
    let (library, _events, _directory) = signed_in(&server, &anna);

    for user in ["nobody", &Uuid::now_v7().to_string()] {
        let unknown = library.share_album(&album, user, false, false).expect_err("nobody");
        assert_eq!(unknown.kind(), ErrorKind::UnknownUser, "{user}");
    }
    let gone = Uuid::now_v7().to_string();
    assert_eq!(library.album_sharing(&gone).expect_err("no album").kind(), ErrorKind::AlbumGone);
    library.sign_out().expect("sign out");
    assert!(matches!(library.leave_album(&album), Err(Error::SignedOut)));
}
