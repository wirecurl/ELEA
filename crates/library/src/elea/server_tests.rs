//! The Elea backend against a real server.

use std::collections::HashSet;

use elea_protocol::{AlbumAssets, AlbumName, AssetSelection, Command, LeaveKeep, LibraryKind};
use uuid::Uuid;

use super::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, queue, wait_for, wait_until};
use super::{Client, sync};
use crate::store::Store;
use crate::{BrowserPages, ErrorKind, Event, ImageSize, Library, LibraryFilter, Scope, ServerKind, flags};

const DEVICE: &str = "test-host";

/// A device of `user` and a store of its own, for syncing without a library around them.
fn mirror(server: &TestServer, user: &User) -> (Client, Store, tempfile::TempDir) {
    let base = elea_immich::parse_server_address(&server.url).expect("address");
    let device =
        server.runtime.block_on(Client::create_device(&base, &user.username, PASSWORD, DEVICE)).expect("a device");
    let client = Client::new(base, &device.token).expect("client");
    let directory = tempfile::tempdir().expect("temp dir");
    let store = Store::open(&directory.path().join("library.sqlite3")).expect("store");
    (client, store, directory)
}

fn ids(store: &Store, scope: &Scope) -> HashSet<String> {
    let rows = store.timeline(scope, LibraryFilter::All, 0).expect("timeline");
    rows.into_iter().map(|row| store.asset_id(row.key).expect("id").expect("an asset")).collect()
}

fn shown(library: &Library, scope: &Scope) -> HashSet<String> {
    let rows = library.timeline(scope).expect("timeline");
    rows.into_iter().map(|row| library.asset_id(row.key).expect("id")).collect()
}

fn key_of(library: &Library, scope: &Scope, id: Uuid) -> i64 {
    let rows = library.timeline(scope).expect("timeline");
    rows.into_iter().find(|row| library.asset_id(row.key).expect("id") == id.to_string()).expect("the asset").key
}

fn set(ids: &[Uuid]) -> HashSet<String> {
    ids.iter().map(Uuid::to_string).collect()
}

fn trash_for_good(server: &TestServer, user: &User, id: Uuid) {
    assert_eq!(server.command(user, Command::Trash(AssetSelection { asset_ids: vec![id] })), 200);
    assert_eq!(server.command(user, Command::DeletePermanently(AssetSelection { asset_ids: vec![id] })), 200);
}

/// Opens a library and signs `user` in, then waits for the first sync to show `expected` assets.
fn signed_in(
    server: &TestServer,
    user: &User,
    expected: usize,
) -> (Library, std::sync::mpsc::Receiver<Event>, tempfile::TempDir, MemorySecrets) {
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);
    library.sign_in_elea(&server.url, &user.username, PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || library.timeline(&Scope::Library).expect("timeline").len() == expected);
    (library, events, directory, secrets)
}

#[test]
fn signs_in_with_a_device_token_and_signs_out_by_revoking_it() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload(&anna, 1);
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, events) = open(&paths(&directory), &secrets);

    let wrong = library.sign_in_elea(&server.url, "anna", "not the password", DEVICE).expect_err("a wrong password");
    assert_eq!(wrong.kind(), ErrorKind::InvalidCredentials);
    assert!(library.account().is_none());
    assert_eq!(server.devices(&anna), Vec::<String>::new());

    let account = library.sign_in_elea(&server.url, "anna", PASSWORD, DEVICE).expect("sign in");
    assert_eq!((account.kind, account.login.as_str(), account.user_name.as_str()), (ServerKind::Elea, "anna", "ANNA"));
    assert!(!account.expired);
    assert_eq!(server.devices(&anna), vec![DEVICE.to_owned()]);
    let token = secrets.0.lock().expect("lock").values().next().cloned().expect("the token in the secrets");
    for entry in walk(directory.path()) {
        let bytes = std::fs::read(&entry).expect("read");
        assert!(
            !bytes.windows(token.len()).any(|window| window == token.as_bytes()),
            "{} holds the token",
            entry.display()
        );
    }
    wait_until(&events, || shown(&library, &Scope::Library) == set(&[asset]));

    library.sign_out().expect("sign out");
    assert!(library.account().is_none());
    assert!(secrets.0.lock().expect("lock").is_empty());
    assert_eq!(server.devices(&anna), Vec::<String>::new());
    assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 0);
}

fn pages() -> BrowserPages {
    BrowserPages { done: "Back to the app".to_owned(), refused: "Not for this app".to_owned() }
}

/// Starts a sign-in through the browser on a thread of its own and returns the page the app opened.
fn sign_in_with_browser(
    server: &TestServer,
    library: &Library,
) -> (String, std::thread::JoinHandle<crate::Result<crate::Account>>) {
    let (opened, page) = std::sync::mpsc::channel();
    let (library, url) = (library.clone(), server.url.clone());
    let signing_in = std::thread::spawn(move || {
        library.sign_in_elea_with_browser(&url, DEVICE, &pages(), |page| opened.send(page.to_owned()).expect("send"))
    });
    (page.recv().expect("the app opened a page"), signing_in)
}

#[test]
fn signs_in_through_the_browser() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, _events) = open(&paths(&directory), &secrets);

    let (page, signing_in) = sign_in_with_browser(&server, &library);
    assert!(page.starts_with(&format!("{}/app-sign-in?request=", server.url)), "{page}");
    let back = server.approve_app_sign_in(&anna, &page);
    let (status, refused) = server.browse(&back.replace("state=", "state=forged"));
    assert_eq!(status, 404);
    assert!(refused.contains("Not for this app"), "{refused}");
    let (status, landed) = server.browse(&back);
    assert_eq!(status, 200);
    assert!(landed.contains("Back to the app"), "{landed}");

    let account = signing_in.join().expect("joined").expect("signed in");
    assert_eq!((account.kind, account.login.as_str()), (ServerKind::Elea, "anna"));
    assert_eq!(library.account().map(|account| account.login), Some("anna".to_owned()));
    assert_eq!(server.devices(&anna), vec![DEVICE.to_owned()]);
    assert_eq!(secrets.0.lock().expect("lock").len(), 1);
}

#[test]
fn a_sign_in_cancelled_in_the_browser_ends_without_a_device() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, _events) = open(&paths(&directory), &secrets);

    let (page, signing_in) = sign_in_with_browser(&server, &library);
    let back = server.cancel_app_sign_in(&anna, &page);
    let (status, landed) = server.browse(&back);
    assert_eq!(status, 200);
    assert!(landed.contains("Back to the app"), "{landed}");

    let cancelled = signing_in.join().expect("joined").expect_err("cancelled");
    assert_eq!(cancelled.kind(), ErrorKind::Cancelled);
    assert!(library.account().is_none());
    assert_eq!(server.devices(&anna), Vec::<String>::new());
    assert!(secrets.0.lock().expect("lock").is_empty());
}

#[test]
fn a_sign_in_through_the_browser_can_be_cancelled_in_the_app() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let directory = tempfile::tempdir().expect("temp dir");
    let secrets = MemorySecrets::default();
    let (library, _events) = open(&paths(&directory), &secrets);

    let (page, signing_in) = sign_in_with_browser(&server, &library);
    library.cancel_browser_sign_in();
    let cancelled = signing_in.join().expect("joined").expect_err("cancelled");
    assert_eq!(cancelled.kind(), ErrorKind::Cancelled);

    let late = server.approve_app_sign_in(&anna, &page);
    assert!(server.try_browse(&late).is_none(), "nobody listens any more");
    assert!(library.account().is_none());
}

fn walk(directory: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory).expect("directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn syncs_page_by_page_and_buries_what_went_away() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    let assets: Vec<Uuid> = (1..=5).map(|seed| server.upload(&anna, seed)).collect();
    let album = Uuid::now_v7();
    assert_eq!(
        server.command(&anna, Command::CreateAlbum(AlbumName { album_id: album, name: "Trip".to_owned() })),
        200
    );
    let entries = AlbumAssets { album_id: album, asset_ids: assets[..2].to_vec() };
    assert_eq!(server.command(&anna, Command::AddToAlbum(entries)), 200);

    let (client, store, _directory) = mirror(&server, &anna);
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(ids(&store, &Scope::Library), set(&assets));
    let albums = store.albums().expect("albums");
    assert_eq!(albums.iter().map(|album| (album.name.as_str(), album.count)).collect::<Vec<_>>(), [("Trip", 2)]);
    assert_eq!(ids(&store, &Scope::Album(album.to_string())), set(&assets[..2]));

    let removed = AlbumAssets { album_id: album, asset_ids: vec![assets[0]] };
    assert_eq!(server.command(&anna, Command::RemoveFromAlbum(removed)), 200);
    trash_for_good(&server, &anna, assets[4]);
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(ids(&store, &Scope::Library), set(&assets[..4]));
    assert_eq!(ids(&store, &Scope::Album(album.to_string())), set(&assets[1..2]));
    assert_eq!(store.albums().expect("albums")[0].count, 1);
    assert!(ids(&store, &Scope::Trash).is_empty());

    assert_eq!(server.command(&anna, Command::DeleteAlbum(elea_protocol::AlbumSelection { album_id: album })), 200);
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(store.albums().expect("albums").len(), 0);

    server.share(&anna, &[&bob]);
    server.move_to(&anna, &assets[..2], LibraryKind::Shared);
    let (bobs_client, bobs_store, _bobs_directory) = mirror(&server, &bob);
    server.runtime.block_on(sync::run(&bobs_client, &bobs_store, 2)).expect("sync");
    assert_eq!(ids(&bobs_store, &Scope::Library), set(&assets[..2]));
    assert!(bobs_store.has_shared_library().expect("libraries"));

    server.leave(&bob, LeaveKeep::Mine);
    server.runtime.block_on(sync::run(&bobs_client, &bobs_store, 2)).expect("sync");
    assert!(ids(&bobs_store, &Scope::Library).is_empty());
    assert!(!bobs_store.has_shared_library().expect("libraries"));
}

#[test]
fn starts_over_when_the_server_cannot_continue_from_the_cursor() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let assets: Vec<Uuid> = (1..=3).map(|seed| server.upload(&anna, seed)).collect();
    let (client, store, directory) = mirror(&server, &anna);
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(ids(&store, &Scope::Library), set(&assets));

    // A cursor ahead of the server, as after it was restored from a backup, which also hides this deletion.
    let connection = rusqlite::Connection::open(directory.path().join("library.sqlite3")).expect("connection");
    connection.execute("UPDATE sync_state SET cursor = '999999999'", []).expect("cursor");
    trash_for_good(&server, &anna, assets[0]);

    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(ids(&store, &Scope::Library), set(&assets[1..]));
    let state = store.sync_state().expect("state");
    assert!(!state.resyncing);
    assert_ne!(state.cursor.as_deref(), Some("999999999"));
}

#[test]
fn follows_the_servers_changes() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let first = server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);

    // Uploaded by another client of hers; only the event stream tells the library.
    let second = server.upload(&anna, 2);
    wait_until(&events, || shown(&library, &Scope::Library) == set(&[first, second]));
    assert_eq!(
        server.command(
            &anna,
            Command::SetFavourite(elea_protocol::FavouriteChange { asset_ids: vec![first], favourite: true })
        ),
        200
    );
    wait_until(&events, || shown(&library, &Scope::Favorites) == set(&[first]));
}

/// Waits until no event came for a second, and returns the events until then.
fn settle(events: &std::sync::mpsc::Receiver<Event>) -> Vec<Event> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let mut seen = Vec::new();
    while let Ok(event) = events.recv_timeout(std::time::Duration::from_secs(1)) {
        assert!(std::time::Instant::now() < deadline, "events keep coming: {seen:?}");
        seen.push(event);
    }
    seen
}

#[test]
fn an_event_for_something_the_sync_does_not_deliver_leaves_the_library_as_it_is() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    let asset = server.upload(&bob, 1);
    server.share(&anna, &[]);
    let (library, events, _directory, _secrets) = signed_in(&server, &bob, 1);
    settle(&events);

    // An invitation moves bob's latest change, but a sync brings him no rows.
    server.invite(&anna, &bob);
    let seen = settle(&events);
    assert!(seen.contains(&Event::RefreshFinished), "{seen:?}");
    assert!(!seen.iter().any(|event| matches!(event, Event::RefreshFailed(..))), "{seen:?}");
    assert_eq!(shown(&library, &Scope::Library), set(&[asset]));
    assert!(!library.has_shared_library().expect("libraries"));
}

#[test]
fn plays_videos_through_the_local_proxy() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let video = server.upload_video(&anna);
    let (library, _events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, video);
    assert_ne!(library.timeline(&Scope::Videos).expect("videos")[0].flags & flags::VIDEO, 0);
    let fetch = |range: Option<&str>| {
        let url = library.video_url(key).expect("a video url");
        server.runtime.block_on(async {
            let request = reqwest::Client::new().get(url);
            let request = match range {
                Some(range) => request.header(reqwest::header::RANGE, range),
                None => request,
            };
            let response = request.send().await.expect("the proxy answers");
            let status = response.status().as_u16();
            let mime = response.headers().get(reqwest::header::CONTENT_TYPE).cloned();
            (status, mime, response.bytes().await.expect("body"))
        })
    };

    library.set_video_codecs("h264,aac");
    let (status, mime, body) = fetch(None);
    assert_eq!((status, mime.as_ref().and_then(|mime| mime.to_str().ok())), (200, Some("video/mp4")));
    assert_eq!(&body[4..8], b"ftyp");
    let (status, _, body) = fetch(Some("bytes=0-7"));
    assert_eq!((status, body.len()), (206, 8));

    // Nothing this player decodes: the server answers 202 until its transcode is made, and the proxy waits.
    library.set_video_codecs("vp9");
    let (status, _, body) = fetch(None);
    assert_eq!(status, 200);
    assert_eq!(&body[4..8], b"ftyp");
}

#[test]
fn a_command_resent_after_a_crash_is_applied_once() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload(&anna, 1);
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    assert_eq!(server.command(&anna, Command::Trash(AssetSelection { asset_ids: vec![asset] })), 200);
    wait_until(&events, || shown(&library, &Scope::Trash) == set(&[asset]));
    let key = key_of(&library, &Scope::Trash, asset);

    server.stop();
    library.delete_permanently(&[key]).expect("delete");
    wait_until(&events, || queue(&library).held_up.is_some_and(|(kind, _)| kind == ErrorKind::Offline));
    let (change, _) = library.inner.store.next_change().expect("change").expect("a queued change");
    let id = library.inner.store.command_id(change).expect("command id");
    drop(library);

    // The server applied the command, but the answer never arrived.
    server.restart();
    let delete = Command::DeletePermanently(AssetSelection { asset_ids: vec![asset] });
    assert_eq!(server.command_with_id(&anna, id, delete.clone()), 200);
    assert_eq!(server.command(&anna, delete), 404, "a new id is a new command, and the asset is gone");

    let (library, events) = open(&paths(&directory), &secrets);
    while queue(&library).pending > 0 {
        let event = wait_for(&events, |_| true);
        assert!(!matches!(event, Event::ChangeFailed(..)), "{event:?}");
    }
    library.refresh();
    let finished = wait_for(&events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    assert_eq!(finished, Event::RefreshFinished);
    assert!(shown(&library, &Scope::Trash).is_empty());
    assert!(server.asset(&anna, asset).is_none());
}

#[test]
fn shows_the_account_signed_out_when_the_server_revokes_the_device() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, asset);

    server.revoke_devices(&anna);
    library.refresh();
    wait_until(&events, || library.account().expect("account").expired);
    library.set_favorite(&[key], true).expect("favourite");
    assert_eq!(queue(&library).pending, 1);
    assert_eq!(shown(&library, &Scope::Library), set(&[asset]), "the local copy stays");

    let account = library.sign_in_elea(&server.url, "anna", PASSWORD, DEVICE).expect("sign in again");
    assert!(!account.expired);
    wait_until(&events, || queue(&library).pending == 0);
    assert!(server.asset(&anna, asset).expect("the asset").favourite);
    assert_eq!(shown(&library, &Scope::Favorites), set(&[asset]));
}

#[test]
fn undoes_and_reports_an_edit_of_an_asset_someone_trashed() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, asset);

    assert_eq!(server.command(&anna, Command::Trash(AssetSelection { asset_ids: vec![asset] })), 200);
    library.set_favorite(&[key], true).expect("favourite");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::AssetTrashed, _)), "{failed:?}");
    assert_eq!(queue(&library).pending, 0);
    wait_until(&events, || shown(&library, &Scope::Trash) == set(&[asset]));
    let row = library.timeline(&Scope::Trash).expect("trash").pop().expect("the asset");
    assert_eq!(row.flags & flags::FAVORITE, 0);
    assert!(!server.asset(&anna, asset).expect("the asset").favourite);
}

#[test]
fn shows_both_libraries_once_and_each_on_its_own() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let bob = server.add_user("bob");
    server.share(&anna, &[&bob]);
    let annas_copy = server.upload(&anna, 7);
    let mine = server.upload(&anna, 8);
    let shared = server.upload(&bob, 7);
    server.move_to(&bob, &[shared], LibraryKind::Shared);

    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 2);
    assert!(library.has_shared_library().expect("libraries"));
    assert_eq!(shown(&library, &Scope::Library), set(&[mine, shared]), "the personal copy shows once, as shared");
    library.set_library_filter(LibraryFilter::Personal);
    wait_for(&events, |event| *event == Event::Changed);
    assert_eq!(shown(&library, &Scope::Library), set(&[annas_copy, mine]));
    library.set_library_filter(LibraryFilter::Shared);
    assert_eq!(shown(&library, &Scope::Library), set(&[shared]));

    let origin = library.origin(key_of(&library, &Scope::Library, shared)).expect("origin").expect("an origin");
    assert!(origin.shared);
    assert_eq!((origin.library_name.as_deref(), origin.contributor.as_deref()), (Some("Family"), Some("BOB")));
    library.set_library_filter(LibraryFilter::Personal);
    let origin = library.origin(key_of(&library, &Scope::Library, mine)).expect("origin").expect("an origin");
    assert!(!origin.shared);
}

#[test]
fn a_dissolved_stack_leaves_the_store() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let burst: Vec<Uuid> = (1..=2).map(|seed| server.upload_burst(&anna, seed, "burst-1")).collect();
    let (client, store, directory) = mirror(&server, &anna);
    let connection = rusqlite::Connection::open(directory.path().join("library.sqlite3")).expect("connection");
    let stacks = || -> Vec<(String, i64)> {
        let mut statement = connection
            .prepare("SELECT s.key_asset_id, (SELECT count(*) FROM assets a WHERE a.stack_id = s.id) FROM stacks s")
            .expect("query");
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).expect("stacks");
        rows.collect::<rusqlite::Result<_>>().expect("stacks")
    };
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");
    assert_eq!(stacks(), [(burst[0].to_string(), 2)]);

    trash_for_good(&server, &anna, burst[1]);
    server.runtime.block_on(sync::run(&client, &store, 2)).expect("sync");

    assert_eq!(ids(&store, &Scope::Library), set(&burst[..1]));
    assert_eq!(stacks(), []);
}

/// The average of the red channel.
fn red(image: &crate::Image) -> u64 {
    let (pixels, _) = image.pixels.as_chunks::<4>();
    let count = u64::try_from(pixels.len()).expect("a count");
    pixels.iter().map(|pixel| u64::from(pixel[0])).sum::<u64>() / count.max(1)
}

#[test]
fn shows_a_new_rendition_once_the_server_made_it() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let asset = server.upload_to(&anna, 10, "photo", "cloud-1");
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = key_of(&library, &Scope::Library, asset);
    let version = || library.timeline(&Scope::Library).expect("timeline")[0].version;
    wait_until(&events, || library.image(key, ImageSize::Regular).is_ok());
    let made = version();
    for size in [ImageSize::Regular, ImageSize::Full] {
        assert!(red(&library.image(key, size).expect("cached").image) < 64);
    }

    assert_eq!(server.upload_to(&anna, 250, "fullSizePhoto", "cloud-1"), asset);
    wait_until(&events, || version() != made);

    for size in [ImageSize::Regular, ImageSize::Full] {
        let edited = library.image(key, size).expect("the edit");
        assert!(red(&edited.image) > 192, "{size:?}");
        assert_eq!(edited.version, version());
    }
}
