//! Versions of photos, against a real server and against one from before them.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use elea_editing::Settings;
use elea_protocol::{
    Adjustments, Command, LibraryKind, MAX_VERSIONS, PhotoEdit, PhotoEditChange, PhotoVersionDrop, VersionNames as Kept,
};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::path;
use wiremock::{Mock, ResponseTemplate};

use super::server_tests::{DEVICE, drawn, key_of, one_user, quit, sent, signed_in};
use super::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, queue, wait_for, wait_until};
use crate::changes::EditRequest;
use crate::{Editor, Error, ErrorKind, Event, ImageSize, Library, Scope, Setting, VersionNames};

fn names(name: &str, earlier: Option<&str>) -> VersionNames {
    VersionNames { name: name.to_owned(), earlier: earlier.map(str::to_owned) }
}

/// Each version, and whether it shows.
pub(crate) fn versions(library: &Library, key: i64) -> Vec<(String, bool)> {
    let versions = library.versions(key).expect("versions");
    versions.into_iter().map(|version| (version.name, version.is_shown)).collect()
}

fn is_kept(library: &Library, key: i64, wanted: &[(&str, bool)]) -> bool {
    versions(library, key).iter().map(|(name, shown)| (name.as_str(), *shown)).eq(wanted.iter().copied())
}

fn darker(library: &Library, key: i64, exposure: f64) -> Editor {
    let mut editor = library.editor(key).expect("the editor");
    editor.set_amount(Setting::Exposure, exposure);
    editor
}

/// Saves the photo with this contrast on the server, under a name.
pub(crate) fn keep_there(server: &TestServer, user: &User, asset_id: Uuid, name: &str, contrast: f64) {
    let edit = PhotoEdit { adjustments: Adjustments { contrast, ..Adjustments::default() }, ..PhotoEdit::none() };
    let keep = Some(Kept { name: name.to_owned(), earlier: None });
    let change = PhotoEditChange { asset_id, edit, style: None, steps: Vec::new(), keep };
    assert_eq!(server.command(user, Command::SetPhotoEdit(Box::new(change))), 200);
}

fn drop_there(server: &TestServer, user: &User, asset_id: Uuid, name: &str) {
    let version = PhotoVersionDrop { asset_id, name: name.to_owned() };
    assert_eq!(server.command(user, Command::DropPhotoVersion(version)), 200);
}

#[test]
fn what_is_kept_offline_reaches_everyone_in_the_library_and_is_there_to_be_chosen() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[&bob]);
    let photo = server.upload_quarters(&anna);
    server.move_to(&anna, &[photo], LibraryKind::Shared);
    server.wait_for_picture(&anna, photo);
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, photo);
    assert!(library.keeps_versions());
    let original = library.original(key).expect("the original");
    library.editor(key).expect("the editor");
    quit(library, &events);
    server.stop();

    let (library, events) = open(&paths(&directory), &secrets);
    library.save_edit(key, &darker(&library, key, -1.0), Some(&names("Dark", None))).expect("save");
    let dark = library.shown_state(key).expect("state").expect("edited");
    library.save_edit(key, &darker(&library, key, 1.0), Some(&names("Bright", Some("Version 1")))).expect("save");
    assert!(is_kept(&library, key, &[("Dark", false), ("Bright", true)]), "what was before has a name");
    assert!(library.rename_version(key, "Bright", "Light").expect("rename"));
    let here = library.picture_in(key, Some(&dark), ImageSize::Full).expect("without the server");
    assert!(here.pixels[0] + 20 < original.pixels[0], "drawn as that version, not as what shows");
    assert_eq!(library.picture_in(key, None, ImageSize::Full).expect("the original").pixels, original.pixels);
    quit(library, &events);

    server.restart();
    let (library, events) = open(&paths(&directory), &secrets);
    assert!(is_kept(&library, key, &[("Dark", false), ("Light", true)]), "kept over a restart");
    library.refresh();
    let seen = sent(&library, &events);
    assert!(!seen.iter().any(|event| matches!(event, Event::ChangeFailed(..) | Event::SavedUnnamed(_))), "{seen:?}");
    let (theirs, their_events, _their_directory, _their_secrets) = signed_in(&server, &bob, 1);
    let their_key = key_of(&theirs, &Scope::Library, photo);
    assert!(is_kept(&theirs, their_key, &[("Dark", false), ("Light", true)]));

    // One shows it for all, the other lets go of a name.
    let undo = theirs.show_state(their_key, Some(&dark)).expect("show").undo;
    let dropped = theirs.drop_version(their_key, "Light").expect("drop").expect("there was one");
    assert_eq!(theirs.drop_version(their_key, "Light").expect("gone already"), None);
    wait_until(&events, || is_kept(&library, key, &[("Dark", true)]));
    assert!((drawn(&server, &anna, photo).adjustments.exposure + 1.0).abs() < 1e-9);
    assert_eq!(theirs.show_state(their_key, Some(&dark)).expect("show").count, 0, "it does already");
    let there = library.picture_in(key, Some(&dark), ImageSize::Full).expect("the picture");
    assert!(here.pixels[0].abs_diff(there.pixels[0]) < 8, "as the server draws it");
    theirs.undo_edits(&undo).expect("undo");
    wait_until(&events, || is_kept(&library, key, &[("Dark", false)]));
    assert!(theirs.restore_version(&dropped).expect("restore"));
    assert!(matches!(theirs.restore_version("{}"), Err(Error::Unsupported)));
    wait_until(&events, || versions(&library, key).contains(&("Light".to_owned(), true)));
    assert_eq!(theirs.show_state(their_key, None).expect("show").count, 1);
    wait_until(&events, || library.shown_state(key).expect("state").is_none());
    sent(&theirs, &their_events);
    assert_eq!(library.image(key, ImageSize::Full).expect("the photo").image.pixels, original.pixels);
}

#[test]
fn undoing_a_save_takes_the_names_back_here_and_there() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_quarters(&anna);
    server.wait_for_picture(&anna, photo);
    keep_there(&server, &anna, photo, "Mine", 20.0);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, photo);
    assert!(is_kept(&library, key, &[("Mine", true)]));
    let undo = library.save_edit(key, &darker(&library, key, -1.0), Some(&names("Mine", None))).expect("save").undo;
    assert!(is_kept(&library, key, &[("Mine", true)]));
    sent(&library, &events);
    library.undo_edits(&undo).expect("undo");
    assert!(is_kept(&library, key, &[("Mine", true)]));
    sent(&library, &events);
    let version = |asset: elea_protocol::AssetSummary| asset.versions.into_iter().next().map(|version| version.edit);
    let edit = server.asset(&anna, photo).and_then(version).expect("the version");
    assert_eq!((edit.adjustments.exposure, edit.adjustments.contrast), (0.0, 20.0), "the name went back");
}

#[test]
fn a_name_too_many_is_told_while_the_edit_stays() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_quarters(&anna);
    server.wait_for_picture(&anna, photo);
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, photo);
    library.editor(key).expect("the editor");
    quit(library, &events);
    server.stop();
    let (library, events) = open(&paths(&directory), &secrets);
    library.save_edit(key, &darker(&library, key, -1.0), Some(&names("Dark", None))).expect("save");
    quit(library, &events);

    server.restart();
    for number in 1..=MAX_VERSIONS {
        let contrast = f64::from(u8::try_from(number).expect("few"));
        keep_there(&server, &anna, photo, &format!("Version {number}"), contrast);
    }
    let (library, events) = open(&paths(&directory), &secrets);
    library.refresh();
    let told = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..) | Event::SavedUnnamed(_)));
    assert_eq!(told, Event::SavedUnnamed(ErrorKind::TooManyVersions));
    sent(&library, &events);
    let kept = versions(&library, key);
    assert_eq!((kept.len(), kept.iter().any(|(name, shown)| name == "Dark" || *shown)), (MAX_VERSIONS, false));
    assert!(library.shown_state(key).expect("state").is_some_and(|edit| edit.adjustments().exposure < 0.0));
    assert!(matches!(
        library.keep_version(key, "Dark", library.shown_state(key).expect("state")),
        Err(Error::TooManyVersions)
    ));
}

#[test]
fn a_version_let_go_of_elsewhere_is_no_failure_to_let_go_of_and_one_to_rename() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_quarters(&anna);
    server.wait_for_picture(&anna, photo);
    keep_there(&server, &anna, photo, "Chrome", 10.0);
    keep_there(&server, &anna, photo, "Nana", 20.0);
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, photo);
    quit(library, &events);
    server.stop();
    let (library, events) = open(&paths(&directory), &secrets);
    assert!(library.drop_version(key, "Chrome").expect("drop").is_some());
    assert!(library.rename_version(key, "Nana", "Oma").expect("rename"));
    quit(library, &events);

    server.restart();
    drop_there(&server, &anna, photo, "Chrome");
    drop_there(&server, &anna, photo, "Nana");
    let (library, events) = open(&paths(&directory), &secrets);
    library.refresh();
    let seen = sent(&library, &events);
    let failed: Vec<_> = seen.iter().filter(|event| matches!(event, Event::ChangeFailed(..))).collect();
    assert!(matches!(failed[..], [Event::ChangeFailed(ErrorKind::VersionGone, _)]), "{seen:?}");
    assert_eq!(versions(&library, key), []);
}

/// What was queued for a server that has gone back to an older version since.
#[test]
fn a_server_before_versions_gets_the_edit_alone() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (server, asked) = runtime.block_on(async {
        let server = one_user().await;
        let (ask, asked) = std::sync::mpsc::channel::<Value>();
        let answer = move |request: &wiremock::Request| {
            let _ = ask.send(request.body_json().expect("a command"));
            ResponseTemplate::new(200)
                .set_body_json(json!({ "id": Uuid::now_v7(), "appliedAt": "2026-12-29T10:00:00Z", "seq": 2 }))
        };
        Mock::given(path("/api/commands")).respond_with(answer).mount(&server).await;
        (server, asked)
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    assert!(!library.keeps_versions());
    assert!(matches!(library.keep_version(key, "Mine", Settings::turned_by(None, 1)), Err(Error::Unsupported)));

    let steps = EditRequest::Edit {
        steps: vec![],
        knows_perspective: true,
        knows_masks: true,
        knows_spots: true,
        knows_eyes: true,
        knows_light: true,
    };
    let turned = |_: Option<&Settings>| (Settings::turned_by(None, 1), steps);
    library.inner.store.enqueue_kept(key, &names("Mine", None), turned).expect("queue");
    library
        .inner
        .store
        .enqueue_naming(key, |states| states.keeping("Yours", Settings::turned_by(None, 1)))
        .expect("queue");
    library.queued();
    let told = |events: &Receiver<Event>| {
        wait_for(events, |event| matches!(event, Event::ChangeFailed(..) | Event::SavedUnnamed(_)))
    };
    assert_eq!(told(&events), Event::SavedUnnamed(ErrorKind::VersionsUnsupported));
    assert!(matches!(told(&events), Event::ChangeFailed(ErrorKind::VersionsUnsupported, _)));
    wait_until(&events, || queue(&library).pending == 0);
    let sent = asked.recv_timeout(Duration::from_secs(5)).expect("the edit");
    assert_eq!((sent["command"]["type"].as_str(), sent["command"].get("keep")), (Some("setPhotoEdit"), None));
    assert!(asked.try_recv().is_err(), "nothing about versions");
    assert_eq!(versions(&library, key), []);
    runtime.shutdown_timeout(Duration::from_secs(1));
}
