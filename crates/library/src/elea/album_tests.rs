//! Albums shared with the user, against a real server.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use elea_protocol::{AlbumAssets, AlbumMemberRole, AlbumSelection, Command};
use serde_json::{Value, json};
use uuid::Uuid;
use wiremock::matchers::{self, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::server_tests::{DEVICE, holding_back, one_user, quit, set, settle, shown, signed_in, walk};
use super::testing::{MemorySecrets, PASSWORD, TestServer, User, eventually, open, paths, wait_for, wait_until};
use crate::changes::Change;
use crate::{
    AlbumLinkChange, AlbumLinks, AlbumOrder, AlbumRole, AlbumSummary, AssetRow, Error, ErrorKind, Event, ExportControl,
    ImageSize, Library, NewAlbumLink, Scope, VideoExtent, flags,
};

fn listed(library: &Library, album: Uuid) -> Option<AlbumSummary> {
    library.albums().expect("albums").into_iter().find(|summary| summary.id == album.to_string())
}

fn rows(library: &Library, album: Uuid) -> Vec<AssetRow> {
    library.timeline(&Scope::Album(album.to_string())).expect("album")
}

/// Opens the album and waits until the library shows `count` assets in it, each with a picture and the placeholder the
/// server tells of a moment later.
fn opened(library: &Library, events: &Receiver<Event>, album: Uuid, count: usize) -> Vec<AssetRow> {
    wait_until(events, || listed(library, album).is_some());
    library.open_album(&album.to_string());
    wait_until(events, || {
        let rows = rows(library, album);
        // The placeholder first: with it the version of the picture changes, which would be kept in both.
        let is_there = |key| {
            library.placeholder(key).is_ok_and(|image| image.is_some())
                && library.image(key, ImageSize::Regular).is_ok()
        };
        rows.len() == count && rows.iter().all(|row| is_there(row.key))
    });
    rows(library, album)
}

/// The files of pictures the library keeps of what the user sees through albums alone.
fn seen_files(directory: &tempfile::TempDir) -> Vec<PathBuf> {
    let files = walk(&paths(directory).cache).into_iter();
    files
        .filter(|file| file.components().any(|part| part.as_os_str().to_string_lossy().starts_with("album-")))
        .collect()
}

/// A server where `ben` shares an album of two photos with `anna`, the admin.
fn sharing() -> (TestServer, User, User, Uuid, [Uuid; 2]) {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let photos =
        [server.upload_taken(&ben, 1, "2024:05:01 12:00:00"), server.upload_taken(&ben, 2, "2024:05:02 12:00:00")];
    let album = server.album(&ben, "Lake", &photos);
    server.share_album(&ben, album, &anna, AlbumMemberRole::Viewer);
    (server, anna, ben, album, photos)
}

#[test]
fn shows_what_others_share_and_keeps_it_for_offline() {
    let (mut server, anna, ben, album, _) = sharing();
    let video = server.upload_video(&ben);
    server.put_into_album(&ben, album, &[video]);
    let own = server.upload(&anna, 9);
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 1);

    wait_until(&events, || listed(&library, album).is_some_and(|album| album.count == 3));
    let summary = listed(&library, album).expect("the album");
    assert_eq!(
        (summary.name.as_str(), summary.owner.as_deref(), summary.role),
        ("Lake", Some("BEN"), AlbumRole::Viewer)
    );
    assert!(!summary.is_read);

    let shared = opened(&library, &events, album, 3);
    assert!(listed(&library, album).expect("the album").is_read);
    assert!(shared.iter().all(|row| row.flags & flags::ALBUM_ONLY != 0));
    assert_eq!(shown(&library, &Scope::Library), set(&[own]));

    let key = shared[0].key;
    assert_eq!(library.version(key).expect("version"), shared[0].version);
    assert!(library.placeholder(key).expect("placeholder").is_some());
    let full = library.image(key, ImageSize::Full).expect("the preview");
    assert_eq!(full.version, shared[0].version);
    let added = library.album_entry(&album.to_string(), key).expect("entry").expect("the entry");
    assert_eq!(added.added_by.as_deref(), Some("BEN"));

    let clip = shared.iter().find(|row| row.flags & flags::VIDEO != 0).expect("the video").key;
    let url = library.video_url(clip, false, VideoExtent::default()).expect("url");
    let answer = server.runtime.block_on(async {
        let answer = reqwest::get(url).await.expect("the proxy answers");
        (answer.status().as_u16(), answer.bytes().await.expect("body"))
    });
    assert_eq!(answer.0, 200);
    assert_eq!(&answer.1[4..8], b"ftyp");
    assert_eq!(library.live_video_url(key).expect("url"), None);

    // Every way to the file of an asset or to what the server knows of it goes by its id, which these do not have.
    assert!(matches!(library.details(key), Err(Error::UnknownAsset)));
    assert!(matches!(library.untouched(key), Err(Error::UnknownAsset)));

    server.stop();
    assert!(library.text(key, "", false).expect("not asked for").is_empty(), "the server tells members of its library");
    assert_eq!(rows(&library, album), shared);
    library.image(key, ImageSize::Regular).expect("the thumbnail seen before");
    let cached = paths(&directory).cache.join("media");
    for kept in ["album-previews", "album-thumbnails"] {
        let stands_in = kept == "album-thumbnails";
        assert_eq!(library.kept_image(key, ImageSize::Full).expect(kept).stands_in, stands_in, "{kept}");
        std::fs::remove_dir_all(cached.join(kept)).expect(kept);
    }
    assert!(matches!(library.kept_image(key, ImageSize::Full), Err(Error::NotKept)));
    library.close_album(&album.to_string());
    library.open_album(&album.to_string());
    let Event::AlbumRead(id, problem) = wait_for(&events, |event| matches!(event, Event::AlbumRead(_, Some(_)))) else {
        unreachable!("it was waited for")
    };
    assert_eq!((id, problem.map(|(kind, _)| kind)), (album.to_string(), Some(ErrorKind::Offline)));
    assert_eq!(rows(&library, album), shared);
}

#[test]
fn an_album_that_ends_while_it_is_open_goes_with_its_pictures() {
    type End = fn(&TestServer, &User, &User, Uuid);
    let ends: [End; 2] = [
        |server, anna, ben, album| server.unshare_album(ben, album, anna),
        |server, _, ben, album| {
            assert_eq!(server.command(ben, Command::DeleteAlbum(AlbumSelection { album_id: album })), 200);
        },
    ];
    for end in ends {
        let (server, anna, ben, album, _) = sharing();
        let (library, events, directory, _secrets) = signed_in(&server, &anna, 0);
        let shared = opened(&library, &events, album, 2);
        assert_eq!(seen_files(&directory).len(), 2);

        end(&server, &anna, &ben, album);
        wait_until(&events, || listed(&library, album).is_none() && seen_files(&directory).is_empty());

        assert_eq!(rows(&library, album), []);
        assert!(matches!(library.image(shared[0].key, ImageSize::Regular), Err(Error::UnknownAsset)));
        assert!(matches!(library.kept_image(shared[0].key, ImageSize::Full), Err(Error::UnknownAsset)));
        assert!(matches!(library.video_url(shared[0].key, false, VideoExtent::default()), Err(Error::UnknownAsset)));
        assert_eq!(library.version(shared[0].key).expect("version"), 0);
    }
}

#[test]
fn an_open_album_follows_what_others_do_to_it() {
    let (server, anna, ben, album, photos) = sharing();
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 0);
    let before = opened(&library, &events, album, 2);

    let third = server.upload_taken(&ben, 3, "2024:05:03 12:00:00");
    server.put_into_album(&ben, album, &[third]);
    wait_until(&events, || rows(&library, album).len() == 3);
    let gone = elea_protocol::AlbumAssets { album_id: album, asset_ids: vec![photos[0]] };
    assert_eq!(server.command(&ben, Command::RemoveFromAlbum(gone)), 200);
    let gone = photos[0].to_string();
    let is_deleted = || seen_files(&directory).iter().all(|file| !file.to_string_lossy().contains(&gone));
    wait_until(&events, || rows(&library, album).len() == 2 && is_deleted());

    assert_eq!(rows(&library, album)[0].key, before[1].key);

    library.set_album_order(&album.to_string(), AlbumOrder::Added).expect("order");
    wait_until(&events, || rows(&library, album)[1].key == before[1].key);
}

#[test]
fn the_owner_takes_out_what_others_added() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let photos =
        [server.upload_taken(&ben, 1, "2024:05:01 12:00:00"), server.upload_taken(&ben, 2, "2024:05:02 12:00:00")];
    let own = server.upload_taken(&anna, 3, "2024:05:03 12:00:00");
    let album = server.album(&anna, "Lake", &[own]);
    server.share_album(&anna, album, &ben, AlbumMemberRole::Contributor);
    server.put_into_album(&ben, album, &photos);
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 1);
    let shown = opened(&library, &events, album, 3);

    library.remove_from_album(&album.to_string(), &[shown[0].key]).expect("queued");
    assert_eq!(rows(&library, album), shown[1..]);
    wait_until(&events, || library.queue().expect("queue").pending == 0);
    let gone = photos[0].to_string();
    wait_until(&events, || seen_files(&directory).iter().all(|file| !file.to_string_lossy().contains(&gone)));
    assert_eq!(rows(&library, album), shown[1..]);

    let (theirs, others, _directory, _secrets) = signed_in(&server, &ben, 2);
    opened(&theirs, &others, album, 2);
}

#[test]
fn an_undo_brings_back_what_others_added_as_theirs() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let (own, theirs) =
        (server.upload_taken(&anna, 1, "2024:05:01 12:00:00"), server.upload_taken(&ben, 2, "2024:05:02 12:00:00"));
    let album = server.album(&anna, "Lake", &[own]);
    server.share_album(&anna, album, &ben, AlbumMemberRole::Contributor);
    server.put_into_album(&ben, album, &[theirs]);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let shown = opened(&library, &events, album, 2);
    let id = album.to_string();
    let settled = || library.queue().expect("queue").pending == 0;

    let gone = library.remove_from_album(&id, &[shown[0].key, shown[1].key]).expect("queued");
    assert_eq!((gone.count, rows(&library, album)), (2, vec![]));
    wait_until(&events, settled);
    library.undo_in_album(&gone.undo).expect("queued");
    wait_until(&events, || settled() && rows(&library, album).len() == 2);

    let back = rows(&library, album);
    assert_eq!(back[0], shown[0]);
    let entry = library.album_entry(&id, back[1].key).expect("entry").expect("in the album");
    assert_eq!((entry.is_album_only, entry.added_by.as_deref()), (true, Some("BEN")));

    // It can be taken back once.
    library.undo_in_album(&gone.undo).expect("queued");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::UndoGone, _)), "{failed:?}");
    assert_eq!(rows(&library, album).len(), 2);
}

#[test]
fn an_album_that_is_gone_refuses_what_is_added() {
    let (server, anna, ben, album, _photos) = sharing();
    server.share_album(&ben, album, &anna, AlbumMemberRole::Contributor);
    let own = server.upload(&anna, 5);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    opened(&library, &events, album, 2);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    assert_eq!(library.asset_id(key).expect("id"), own.to_string());

    server.unshare_album(&ben, album, &anna);
    library.add_to_album(&album.to_string(), &[key]).expect("queued");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::AlbumGone, _)), "{failed:?}");
    wait_until(&events, || listed(&library, album).is_none());
    assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 1);
}

#[test]
fn the_owner_chooses_the_cover_or_leaves_it_to_the_server() {
    let mut server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    let own = server.upload_taken(&anna, 1, "2024:05:01 12:00:00");
    let theirs = server.upload_taken(&ben, 2, "2024:05:02 12:00:00");
    let album = server.album(&anna, "Lake", &[own]);
    server.share_album(&anna, album, &ben, AlbumMemberRole::Contributor);
    server.put_into_album(&ben, album, &[theirs]);
    let (library, events, directory, secrets) = signed_in(&server, &anna, 1);
    let [first, second] = opened(&library, &events, album, 2)[..] else { panic!("two photos") };
    let id = album.to_string();
    let cover = |library: &Library| listed(library, album).map(|album| (album.cover, album.is_cover_chosen));
    wait_until(&events, || cover(&library) == Some((Some(second.key), false)));

    library.set_album_cover(&id, Some(first.key)).expect("queued");
    assert_eq!(cover(&library), Some((Some(first.key), true)));
    wait_until(&events, || library.queue().expect("queue").pending == 0);
    quit(library, &events);

    // As the server tells it, also after a new start.
    let (library, events) = open(&paths(&directory), &secrets);
    library.refresh();
    wait_for(&events, |event| matches!(event, Event::RefreshFinished));
    assert_eq!(cover(&library), Some((Some(first.key), true)));
    library.set_album_cover(&id, None).expect("queued");
    wait_until(&events, || library.queue().expect("queue").pending == 0);
    library.refresh();
    wait_until(&events, || cover(&library) == Some((Some(second.key), false)));

    // Taken out elsewhere before the choice gets there.
    server.stop();
    library.set_album_cover(&id, Some(second.key)).expect("queued");
    quit(library, &events);
    server.restart();
    let entries = AlbumAssets { album_id: album, asset_ids: vec![theirs] };
    assert_eq!(server.command(&ben, Command::RemoveFromAlbum(entries)), 200);
    let (_library, events) = open(&paths(&directory), &secrets);
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::NotInAlbum, _)), "{failed:?}");
}

#[test]
fn an_album_made_offline_reaches_the_server_with_what_was_done_to_it() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    let settled = || library.queue().expect("queue").pending == 0;

    server.stop();
    let id = library.create_album("Trip").expect("queued");
    library.add_to_album(&id, &[key]).expect("queued");
    library.rename_album(&id, "Lake").expect("queued");
    let album: Uuid = id.parse().expect("id");
    let shown = |library: &Library| listed(library, album).map(|album| (album.name, album.count));
    assert_eq!(shown(&library), Some(("Lake".to_owned(), 1)));

    server.restart();
    library.refresh();
    wait_until(&events, settled);
    let (other, others, _directory, _secrets) = signed_in(&server, &anna, 1);
    wait_until(&others, || shown(&other) == Some(("Lake".to_owned(), 1)));

    library.delete_album(&id).expect("queued");
    assert_eq!(shown(&library), None);
    wait_until(&events, settled);
    wait_until(&others, || shown(&other).is_none());
    assert_eq!(other.timeline(&Scope::Library).expect("timeline").len(), 1);
}

#[test]
fn a_smart_album_goes_for_everyone_who_sees_it() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    server.upload(&anna, 1);
    let album = server.smart_album(&anna, "Photos", &json!({ "version": 1, "scope": "all", "kind": "image" }));
    server.share_album(&anna, album, &ben, AlbumMemberRole::Viewer);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    let (theirs, others, directory, _their_secrets) = signed_in(&server, &ben, 0);
    opened(&theirs, &others, album, 1);

    library.rename_album(&album.to_string(), "Pictures").expect("queued");
    assert_eq!(listed(&library, album).expect("the album").name, "Pictures");
    wait_until(&others, || listed(&theirs, album).is_some_and(|album| album.name == "Pictures"));
    library.delete_album(&album.to_string()).expect("queued");
    wait_until(&events, || library.queue().expect("queue").pending == 0);
    wait_until(&others, || listed(&theirs, album).is_none() && seen_files(&directory).is_empty());
    assert_eq!(listed(&library, album), None);
}

#[test]
fn saves_what_the_album_lets_go() {
    let (server, anna, ben, album, photos) = sharing();
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 0);
    let key = opened(&library, &events, album, 2)[0].key;
    let target = tempfile::tempdir().expect("temp dir");
    let savable = |library: &Library| rows(library, album).iter().all(|row| row.flags & flags::SAVABLE != 0);

    server.allow_downloads(&ben, album, false);
    let refused = library.export_original(key, target.path(), &ExportControl::default()).expect_err("no downloads");
    assert_eq!(refused.kind(), ErrorKind::DownloadsForbidden);
    assert_eq!(walk(target.path()), Vec::<PathBuf>::new());
    wait_until(&events, || !savable(&library));

    server.allow_downloads(&ben, album, true);
    wait_until(&events, || savable(&library));
    let first = library.export_original(key, target.path(), &ExportControl::default()).expect("saved");
    let second = library.export_original(key, target.path(), &ExportControl::default()).expect("saved again");
    assert_eq!(first, target.path().join(format!("{}.jpg", photos[0])));
    assert_ne!(first, second);
    assert_eq!(std::fs::read(first).expect("the first"), std::fs::read(second).expect("the second"));
}

#[test]
fn what_may_not_be_taken_out_comes_back() {
    let (server, anna, _ben, album, _photos) = sharing();
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 0);
    let shown = opened(&library, &events, album, 2);

    library.remove_from_album(&album.to_string(), &[shown[0].key]).expect("queued");
    let failed = wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert!(matches!(failed, Event::ChangeFailed(ErrorKind::AlbumEntryForbidden, _)), "{failed:?}");
    assert_eq!(rows(&library, album), shown);
}

#[test]
fn signing_out_leaves_nothing_of_what_others_share() {
    let (server, anna, _, album, _) = sharing();
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 0);
    opened(&library, &events, album, 2);

    library.sign_out().expect("sign out");

    assert_eq!(library.albums().expect("albums"), []);
    assert_eq!(seen_files(&directory), Vec::<PathBuf>::new());
}

#[test]
fn what_an_app_that_ended_too_early_left_goes_with_the_next_start() {
    let (server, anna, _, album, _) = sharing();
    let (library, events, directory, secrets) = signed_in(&server, &anna, 0);
    opened(&library, &events, album, 2);
    let kept = seen_files(&directory);
    let left = kept[0].with_file_name(format!("{}.00000001", Uuid::now_v7()));
    std::fs::write(&left, "of an album that is gone").expect("write");
    quit(library, &events);

    let (_library, _events) = open(&paths(&directory), &secrets);

    eventually(|| seen_files(&directory) == kept);
}

/// How many shared albums count as unseen. The server also warns an admin of a full disk, which depends on the machine.
fn unseen_albums(library: &Library) -> usize {
    let notices = library.notices().expect("notices");
    usize::try_from(notices.unseen).expect("a count") - notices.alerts.iter().filter(|alert| !alert.seen).count()
}

#[test]
fn tells_that_somebody_shared_an_album() {
    let (server, anna, _, album, _) = sharing();
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 0);
    wait_until(&events, || unseen_albums(&library) == 1);
    let notice = library.notices().expect("notices").albums.remove(0);
    let about = (notice.album.as_str(), notice.name.as_str(), notice.owner.as_str(), notice.role, notice.seen);
    assert_eq!(about, (album.to_string().as_str(), "Lake", "BEN", AlbumRole::Viewer, false));

    library.mark_notice_seen(&notice.id).expect("mark");

    assert_eq!(unseen_albums(&library), 0);
    assert!(server.notices(&anna).albums[0].seen_at.is_some());
}

/// The answers of a server where `owner` shares the album `album` of one photo.
fn answers(album: Uuid, photo: Uuid) -> (Value, Value) {
    let owner = json!({ "id": Uuid::now_v7(), "name": "Ben" });
    let list = json!([{
        "id": album, "name": "Lake", "createdAt": "2026-12-01T10:00:00Z", "assetCount": 1, "coverAssetId": photo,
        "coverThumbhash": null, "coverInLibrary": false, "coverChosen": false, "owner": owner, "role": "viewer",
        "memberCount": 1, "smart": false, "criteriaGone": false, "newestLocal": null,
    }]);
    let picture = json!({
        "id": photo, "kind": "image", "capturedLocal": null, "width": 4, "height": 3, "durationMs": null,
        "livePhoto": false, "thumbhash": null,
    });
    let asset = json!({ "source": "album", "picture": picture, "canDownload": false });
    (list, json!({ "items": [{ "asset": asset, "addedBy": owner, "canRemove": false }], "hasMore": false }))
}

/// The list of [`answers`] as of the sequence number `seq`, with `count` photos in the album.
fn numbered(album: Uuid, photo: Uuid, seq: i64, count: u32) -> ResponseTemplate {
    let (mut list, _) = answers(album, photo);
    list[0]["role"] = json!("contributor");
    list[0]["asOf"] = json!(seq);
    list[0]["assetCount"] = json!(count);
    ResponseTemplate::new(200).set_body_json(list)
}

async fn answer(server: &MockServer, address: &str, body: Value) {
    Mock::given(path(address)).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(server).await;
}

#[test]
fn a_picture_that_arrives_after_sharing_ended_is_not_kept() {
    let (album, photo) = (Uuid::now_v7(), Uuid::now_v7());
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let png = ResponseTemplate::new(200).set_body_raw("png", "image/png");
    let thumbnail = format!("/api/albums/{album}/assets/{photo}/thumbnail");
    let (server, asked, go) = runtime.block_on(holding_back(thumbnail, png));
    let (list, items) = answers(album, photo);
    runtime.block_on(async {
        answer(&server, "/api/albums", list).await;
        answer(&server, &format!("/api/albums/{album}/assets"), items).await;
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || listed(&library, album).is_some());
    library.open_album(&album.to_string());
    wait_until(&events, || rows(&library, album).len() == 1);
    let key = rows(&library, album)[0].key;

    std::thread::scope(|scope| {
        let fetching = scope.spawn(|| library.image(key, ImageSize::Regular));
        asked.recv_timeout(Duration::from_secs(10)).expect("on its way");
        // The server that is asked answers nothing else meanwhile.
        library.inner.store.forget_album(&album.to_string()).expect("forget");
        library.inner.store.note_loss();
        library.inner.drop_gone_pictures().expect("drop");
        drop(go);
        let fetched = fetching.join().expect("no panic");
        assert!(matches!(fetched, Err(Error::UnknownAsset)), "{fetched:?}");
    });

    assert_eq!(seen_files(&directory), Vec::<PathBuf>::new());
}

#[test]
fn an_album_the_user_changes_while_it_is_read_is_read_once_more() {
    let (album, photo) = (Uuid::now_v7(), Uuid::now_v7());
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let (list, items) = answers(album, photo);
    let told = Arc::new(Mutex::new(items.clone()));
    // Once there is one, the next answer waits for its sender to be dropped.
    let gate: Arc<Mutex<Option<Receiver<()>>>> = Arc::default();
    let (ask, asked) = channel();
    let respond = {
        let (told, gate) = (Arc::clone(&told), Arc::clone(&gate));
        move |_: &wiremock::Request| {
            let answer = told.lock().expect("told").clone();
            if let Some(gone) = gate.lock().expect("gate").take() {
                let _ = ask.send(());
                let _ = gone.recv();
            }
            ResponseTemplate::new(200).set_body_json(answer)
        }
    };
    runtime.block_on(async {
        answer(&server, "/api/albums", list).await;
        Mock::given(path(format!("/api/albums/{album}/assets"))).respond_with(respond).mount(&server).await;
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_until(&events, || listed(&library, album).is_some());
    let id = album.to_string();
    library.open_album(&id);
    wait_until(&events, || rows(&library, album).len() == 1);
    library.close_album(&id);
    settle(&events);
    let before = rows(&library, album);

    // The server answers while the photo is out of the album, and the answer arrives once it is back.
    let (go, gone) = channel();
    *told.lock().expect("told") = json!({ "items": [], "hasMore": false });
    *gate.lock().expect("gate") = Some(gone);
    library.read_album(&id);
    asked.recv_timeout(Duration::from_secs(10)).expect("on its way");
    let store = &library.inner.store;
    let undo = store.enqueue_in_album(&id, &[before[0].key], false, 1).expect("queued").remove(0);
    store.enqueue(&[Change::UndoInAlbum(undo)]).expect("queued");
    while let Some((change, _)) = store.next_change().expect("next") {
        store.complete(change, None).expect("complete");
    }
    *told.lock().expect("told") = items;
    drop(go);
    wait_for(&events, |event| matches!(event, Event::AlbumRead(_, None)));

    assert_eq!(rows(&library, album), before);
}

#[test]
fn a_list_of_albums_that_does_not_come_is_no_reason_not_to_sync() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let broken = ResponseTemplate::new(500);
    let (server, _asked, go) = runtime.block_on(holding_back("/api/albums".to_owned(), broken));
    drop(go);
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert_eq!(library.timeline(&Scope::Library).expect("timeline").len(), 1);
}

#[test]
fn what_the_list_knew_before_the_server_answered_counts_once() {
    let (album, photo) = (Uuid::now_v7(), Uuid::now_v7());
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    // The server does the first command, but its answer does not arrive.
    let [list, done] =
        [numbered(album, photo, 5, 2), ResponseTemplate::new(503)].map(|answer| Arc::new(Mutex::new(answer)));
    runtime.block_on(async {
        for (address, answer) in [("/api/albums", &list), ("/api/commands", &done)] {
            let answer = Arc::clone(answer);
            let respond = move |_: &wiremock::Request| answer.lock().expect("answer").clone();
            Mock::given(path(address)).respond_with(respond).mount(&server).await;
        }
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let count = || listed(&library, album).map(|summary| summary.count);
    assert_eq!(count(), Some(2));

    *list.lock().expect("list") = numbered(album, photo, 7, 3);
    let key = library.timeline(&Scope::Library).expect("timeline")[0].key;
    library.add_to_album(&album.to_string(), &[key]).expect("queued");
    library.refresh();
    settle(&events);
    assert_eq!(library.inner.store.pending_changes().expect("pending"), 1);

    // Another list would set it right.
    *list.lock().expect("list") = ResponseTemplate::new(500);
    let answer = json!({ "id": Uuid::now_v7(), "appliedAt": "2026-12-01T10:00:00Z", "seq": 6 });
    *done.lock().expect("done") = ResponseTemplate::new(200).set_body_json(answer);
    library.refresh();
    wait_until(&events, || library.inner.store.pending_changes().expect("pending") == 0);

    assert_eq!(count(), Some(3));
}

#[test]
fn asks_for_the_list_once_more_when_the_sync_has_outrun_it() {
    let (album, photo) = (Uuid::now_v7(), Uuid::now_v7());
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let server = runtime.block_on(one_user());
    let gone = json!({ "kind": "asset", "id": Uuid::now_v7() });
    let page = json!({
        "users": [], "libraries": [], "stacks": [], "assets": [], "albums": [], "albumAssets": [],
        "tombstones": [gone], "cursor": "7", "hasMore": false, "seq": 7, "trashDays": 30,
    });
    runtime.block_on(async {
        for (list, times) in [(numbered(album, photo, 5, 3), 1), (numbered(album, photo, 7, 2), u64::MAX)] {
            Mock::given(path("/api/albums")).respond_with(list).up_to_n_times(times).mount(&server).await;
        }
        let page = ResponseTemplate::new(200).set_body_json(page);
        Mock::given(path("/api/sync")).respond_with(page).with_priority(1).mount(&server).await;
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");

    wait_for(&events, |event| *event == Event::RefreshFinished);

    assert_eq!(listed(&library, album).map(|summary| summary.count), Some(2));
}

/// Links of a server from before there was a choice give the originals, and it refuses to hear of anything else.
#[test]
fn an_older_server_gives_the_originals_by_every_link() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let album = Uuid::now_v7();
    let address = format!("/api/albums/{album}/links");
    let link = json!({
        "id": Uuid::now_v7(), "label": null, "createdAt": "2026-12-20T10:00:00Z", "expiresAt": null,
        "hasPassword": false, "allowDownloads": true,
    });
    let server = runtime.block_on(async {
        let server = one_user().await;
        let created = json!({ "link": link, "token": "token", "url": null });
        for (method, answer) in [("POST", created), ("GET", json!([link]))] {
            Mock::given(matchers::method(method))
                .and(path(&address))
                .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                .mount(&server)
                .await;
        }
        Mock::given(matchers::method("PATCH"))
            .and(matchers::path_regex(format!("^{address}/")))
            .respond_with(ResponseTemplate::new(200).set_body_json(&link))
            .mount(&server)
            .await;
        server
    });
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in_elea(&server.uri(), "anna", PASSWORD, DEVICE).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    assert!(!library.account().expect("account").chooses_link_files());

    let wished = NewAlbumLink { allows_downloads: true, ..NewAlbumLink::default() };
    library.create_album_link(&album.to_string(), wished).expect("create");
    let asked = runtime.block_on(server.received_requests()).expect("recorded");
    let request = asked.iter().find(|request| request.url.path() == address).expect("asked for a link");
    let body: Value = request.body_json().expect("json");
    assert_eq!((&body["allowDownloads"], body.get("originals")), (&json!(true), None));

    let AlbumLinks { links, guests_may_add, .. } = library.album_links(&album.to_string()).expect("links");
    assert!(links[0].allows_downloads && links[0].gives_originals);
    assert_eq!(guests_may_add, None, "the links show though the server does not say");

    let silent = AlbumLinkChange { allows_downloads: Some(false), ..AlbumLinkChange::default() };
    library.change_album_link(&album.to_string(), &links[0].id, silent).expect("change");
    let asked = runtime.block_on(server.received_requests()).expect("recorded");
    let request = asked.iter().find(|request| request.method.as_str() == "PATCH").expect("asked to change it");
    assert_eq!(request.body_json::<Value>().expect("json"), json!({ "allowDownloads": false }));
}
