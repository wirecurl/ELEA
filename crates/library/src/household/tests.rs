//! The shared library against a real server, with the other members at work through the API.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use elea_protocol::{ContributionRule, LibraryKind};
use time::{Date, Month};
use uuid::Uuid;

use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, wait_for, wait_until};
use crate::{Error, ErrorKind, Event, Household, Library, LibraryFilter, Scope, SharedLibrary, SharingRule};

/// The library of a device of `user`, once its first refresh is done.
fn signed_in(server: &TestServer, user: &User) -> (Library, Receiver<Event>, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.url, &user.username, PASSWORD, "test-host").expect("sign in");
    wait_until(&events, || household(&library).rules.is_some());
    (library, events, directory)
}

fn household(library: &Library) -> Household {
    library.household().expect("household")
}

fn members(library: &Library) -> Vec<(String, bool)> {
    let shared = household(library).library.map(|library| library.members).unwrap_or_default();
    shared.into_iter().map(|member| (member.name, member.is_user)).collect()
}

fn shared(library: &Library) -> usize {
    library.set_library_filter(LibraryFilter::Shared);
    library.timeline(&Scope::Library).expect("timeline").len()
}

fn personal(library: &Library) -> usize {
    library.set_library_filter(LibraryFilter::Personal);
    library.timeline(&Scope::Library).expect("timeline").len()
}

#[test]
fn a_household_shares_a_library() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.add_user("clara");
    let (library, events, _directory) = signed_in(&server, &anna);
    assert_eq!(household(&library), Household { rules: Some(Vec::new()), ..Household::default() });

    // Each change shows as soon as the call returns.
    library.create_shared_library("  Family ").expect("create");
    let created = household(&library).library.expect("a library");
    assert_eq!(created.name, "Family");
    assert_eq!(members(&library), [("ANNA".to_owned(), true)]);
    assert!(library.has_shared_library().expect("has"));
    library.rename_shared_library("Home").expect("rename");
    assert_eq!(household(&library).library.expect("a library").name, "Home");

    let mut people = library.invitable().expect("people");
    people.sort_by(|one, other| one.name.cmp(&other.name));
    assert_eq!(people.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["BOB", "CLARA"]);
    library.invite(&people[0].id).expect("invite");
    let sent = household(&library).sent;
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].user.as_str(), sent[0].invited_by.as_str()), ("BOB", "ANNA"));
    assert_eq!(household(&library).received, []);
    let left: Vec<String> = library.invitable().expect("people").into_iter().map(|person| person.name).collect();
    assert_eq!(left, ["CLARA"], "neither the user, nor a member, nor who is invited");
    assert_eq!(library.invite(&people[0].id).expect_err("invited").kind(), ErrorKind::AlreadyInvited);

    // The other side answers; the server's events bring it here.
    let id = Uuid::parse_str(&sent[0].id).expect("an id");
    server.answer_invitation(&bob, id, true);
    wait_until(&events, || members(&library).len() == 2 && household(&library).sent.is_empty());
    assert_eq!(members(&library), [("ANNA".to_owned(), true), ("BOB".to_owned(), false)]);
    assert_eq!(library.invite(&people[0].id).expect_err("a member").kind(), ErrorKind::AlreadyMember);
    assert_eq!(library.create_shared_library("Other").expect_err("exists").kind(), ErrorKind::SharedLibraryExists);
}

#[test]
fn an_invitation_shows_by_itself_and_is_declined_or_accepted() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[]);
    let photo = server.upload(&anna, 1);
    server.move_to(&anna, &[photo], LibraryKind::Shared);
    let (library, events, _directory) = signed_in(&server, &bob);
    assert_eq!(household(&library).library, None);

    server.invite(&anna, &bob);
    wait_for(&events, |event| *event == Event::SharingChanged);
    let received = household(&library).received;
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].invited_by, "ANNA");
    assert_eq!(household(&library).sent, []);

    library.answer_invitation(&received[0].id, false).expect("decline");
    assert_eq!(household(&library).received, []);
    assert_eq!(household(&library).library, None);
    let gone = library.answer_invitation(&received[0].id, true).expect_err("answered");
    assert_eq!(gone.kind(), ErrorKind::InvitationGone);

    let again = server.invite(&anna, &bob);
    wait_until(&events, || household(&library).received.len() == 1);
    library.answer_invitation(&again.to_string(), true).expect("accept");
    assert_eq!(household(&library).received, []);
    assert_eq!(members(&library), [("ANNA".to_owned(), false), ("BOB".to_owned(), true)]);
    assert_eq!(shared(&library), 1);
}

#[test]
fn who_leaves_keeps_what_they_choose_and_the_last_one_everything() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (bob, clara) = (server.add_user("bob"), server.add_user("clara"));
    server.share(&anna, &[&bob, &clara]);
    for (seed, user) in [(1, &anna), (2, &bob), (3, &clara)] {
        let photo = server.upload(user, seed);
        server.move_to(user, &[photo], LibraryKind::Shared);
    }
    let (annas, annas_events, _one) = signed_in(&server, &anna);
    let (bobs, _bobs_events, _two) = signed_in(&server, &bob);
    let (claras, _claras_events, _three) = signed_in(&server, &clara);
    wait_until(&annas_events, || shared(&annas) == 3);

    bobs.leave_shared_library(true).expect("leave");
    assert_eq!(household(&bobs).library, None);
    assert_eq!((personal(&bobs), shared(&bobs)), (3, 0));

    claras.leave_shared_library(false).expect("leave");
    assert_eq!(household(&claras).library, None);
    assert_eq!((personal(&claras), shared(&claras)), (1, 0));

    wait_until(&annas_events, || members(&annas).len() == 1);
    assert_eq!((personal(&annas), shared(&annas)), (0, 3), "nothing leaves with the others");
    annas.leave_shared_library(false).expect("dissolve");
    assert_eq!(household(&annas).library, None);
    assert_eq!((personal(&annas), shared(&annas)), (3, 0));
    assert_eq!(annas.leave_shared_library(true).expect_err("left").kind(), ErrorKind::NotMember);
}

#[test]
fn rules_reach_the_server_and_come_from_the_users_other_clients() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (library, events, _directory) = signed_in(&server, &anna);
    let day = Date::from_calendar_date(2026, Month::March, 1).expect("a day");
    let rules = [
        SharingRule { start_day: Some(day.to_julian_day()), camera_only: true },
        SharingRule { start_day: None, camera_only: false },
    ];
    assert_eq!(library.set_sharing_rules(&rules).expect_err("no library").kind(), ErrorKind::NotMember);

    server.share(&anna, &[]);
    library.set_sharing_rules(&rules).expect("rules");
    assert_eq!(household(&library).rules, Some(rules.to_vec()));
    let on_server = server.contribution_rules(&anna);
    assert_eq!(on_server[0], ContributionRule { start_date: Some(day), camera_only: true });
    assert_eq!(on_server.len(), 2);

    let newer = ContributionRule { start_date: None, camera_only: true };
    server.set_contribution_rules(&anna, vec![newer]);
    wait_until(&events, || household(&library).rules == Some(vec![SharingRule { start_day: None, camera_only: true }]));

    let beyond = SharingRule { start_day: Some(i32::MAX), camera_only: false };
    assert!(matches!(library.set_sharing_rules(&[beyond]), Err(Error::InvalidDay)));
}

#[test]
fn offline_the_members_still_show_and_changes_are_refused() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[&bob]);
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.url, &anna.username, PASSWORD, "test-host").expect("sign in");
    wait_until(&events, || members(&library).len() == 2);
    drop(library);
    server.stop();

    let (library, _events) = open(&paths(&directory), &secrets);
    let offline = household(&library);
    assert_eq!(offline.library.map(|SharedLibrary { members, .. }| members.len()), Some(2));
    assert_eq!(offline.rules, None, "only the server knows them");
    let changes: [(&str, crate::Result<()>); 5] = [
        ("rename", library.rename_shared_library("Home")),
        ("invite", library.invite(&bob.id.to_string())),
        ("answer", library.answer_invitation(&Uuid::now_v7().to_string(), true)),
        ("leave", library.leave_shared_library(true)),
        ("rules", library.set_sharing_rules(&[])),
    ];
    for (change, refused) in changes {
        assert_eq!(refused.expect_err(change).kind(), ErrorKind::Offline, "{change}");
    }
    assert_eq!(library.invitable().expect_err("offline").kind(), ErrorKind::Offline);
    assert_eq!(members(&library).len(), 2, "nothing was changed or queued");
    assert_eq!(library.queue().expect("queue").pending, 0);

    server.restart();
    library.rename_shared_library("Home").expect("back");
    assert_eq!(household(&library).library.expect("a library").name, "Home");
}

#[test]
fn a_signed_out_install_says_so_and_forgets_the_sharing_of_the_account() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (library, events, _directory) = signed_in(&server, &anna);
    server.revoke_devices(&anna);
    let refused = library.create_shared_library("Family").expect_err("revoked");
    assert_eq!(refused.kind(), ErrorKind::SignedOut);
    wait_until(&events, || library.account().is_some_and(|account| account.expired));
    assert_eq!(library.create_shared_library("Family").expect_err("expired").kind(), ErrorKind::SignedOut);

    library.sign_out().expect("sign out");
    assert_eq!(household(&library), Household::default());
    assert!(matches!(library.invitable(), Err(Error::SignedOut)));
}

#[test]
fn what_no_id_names_is_gone() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (library, _events, _directory) = signed_in(&server, &anna);
    library.create_shared_library("Family").expect("create");
    for user in ["not a user", &Uuid::now_v7().to_string()] {
        assert_eq!(library.invite(user).expect_err(user).kind(), ErrorKind::UnknownUser, "{user}");
    }
    let gone = library.answer_invitation("not an invitation", true).expect_err("unknown");
    assert_eq!(gone.kind(), ErrorKind::InvitationGone);
}

#[test]
fn a_change_does_not_wait_for_ever_for_a_refresh() {
    // The refresh after a change fails here at once; it must end the wait like one that succeeds.
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let (library, _events, _directory) = signed_in(&server, &anna);
    server.stop();
    let started = std::time::Instant::now();
    library.inner.runtime.block_on(super::shown(&library.inner));
    assert!(started.elapsed() < Duration::from_secs(5));
}
