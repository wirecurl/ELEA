//! Hiding photos and the area that shows them, against a real server.

use elea_protocol::AlbumMemberRole;

use super::server_tests::{set, shown, signed_in, walk};
use super::testing::{PASSWORD, TestServer, paths, queue, wait_for, wait_until};
use crate::backend::Backend;
use crate::{
    Error, ErrorKind, Event, ExportControl, HiddenAction, HidingFacts, ImageSize, Library, LibraryFilter, Scope,
    VideoExtent, flags,
};

fn hidden(library: &Library) -> Vec<i64> {
    library.timeline(&Scope::Hidden).expect("the area").iter().map(|row| row.key).collect()
}

fn open(library: &Library) -> Vec<i64> {
    library.open_hidden(PASSWORD).expect("open");
    hidden(library)
}

fn keys(library: &Library) -> Vec<i64> {
    library.timeline(&Scope::Library).expect("timeline").iter().map(|row| row.key).collect()
}

fn kind<T: std::fmt::Debug>(result: Result<T, Error>) -> ErrorKind {
    result.expect_err("refused").kind()
}

#[test]
fn hides_a_photo_leaves_no_picture_of_it_and_takes_that_back() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (kept, gone) = (server.upload(&anna, 1), server.upload(&anna, 2));
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 2);
    let key_of = |id: uuid::Uuid| {
        let is_it = |key: &i64| library.asset_id(*key).expect("id") == id.to_string();
        keys(&library).into_iter().find(is_it).expect("shown")
    };
    for id in [kept, gone] {
        server.wait_for_picture(&anna, id);
        library.image(key_of(id), ImageSize::Regular).expect("a picture");
    }
    let files_of = |id: uuid::Uuid| {
        let files = walk(&paths(&directory).cache).into_iter();
        files.filter(|file| file.to_string_lossy().contains(&id.to_string())).count()
    };
    assert_eq!((files_of(kept), files_of(gone)), (1, 1));

    let undo = library.hide(&[key_of(gone)]).expect("hide");
    assert_eq!(shown(&library, &Scope::Library), set(&[kept]));
    wait_until(&events, || queue(&library).pending == 0 && files_of(gone) == 0);
    assert_eq!(files_of(kept), 1);
    assert_eq!(shown(&library, &Scope::Library), set(&[kept]));

    library.undo_hiding(&undo).expect("undo");
    wait_until(&events, || shown(&library, &Scope::Library) == set(&[kept, gone]));
    wait_until(&events, || queue(&library).pending == 0);
}

#[test]
fn says_what_hiding_comes_to() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    server.share(&anna, &[&ben]);
    let [first, second] = [1, 2].map(|seed| server.upload_burst(&anna, seed, "burst"));
    let album = server.album(&anna, "Lake", &[first]);
    server.share_album(&anna, album, &ben, AlbumMemberRole::Viewer);
    let (library, _events, _directory, _secrets) = signed_in(&server, &anna, 1);

    let facts = library.hiding_facts(&keys(&library)).expect("facts");

    assert_eq!(facts, HidingFacts { along: 1, in_shared_library: 0, leaving_albums: 1 });
    assert_ne!(first, second);
}

#[test]
fn the_area_opens_with_the_password_alone_and_forgets_all_when_it_closes() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let (photo, video) = (server.upload(&anna, 1), server.upload_video(&anna));
    server.wait_for_picture(&anna, photo);
    let (library, events, directory, _secrets) = signed_in(&server, &anna, 2);
    library.hide(&keys(&library)).expect("hide");
    wait_until(&events, || queue(&library).pending == 0);

    assert_eq!(kind(library.keep_hidden_open()), ErrorKind::HiddenClosed);
    assert_eq!(kind(library.open_hidden("guess")), ErrorKind::WrongPassword);
    assert!(!library.is_hidden_open());

    let shown = open(&library);
    wait_for(&events, |event| *event == Event::HiddenChanged);
    assert!(library.is_hidden_open());
    let rows = library.timeline(&Scope::Hidden).expect("rows");
    assert_eq!(rows.len(), 2);
    let clip = rows.iter().find(|row| row.flags & flags::VIDEO != 0).expect("the video").key;
    let still = rows.iter().find(|row| row.flags & flags::VIDEO == 0).expect("the photo");
    assert_eq!(library.version(still.key).expect("version"), still.version);
    let image = library.image(still.key, ImageSize::Regular).expect("its picture");
    assert_eq!(image.version, still.version);
    assert!(library.placeholder(still.key).expect("placeholder").is_some());
    assert!(matches!(library.kept_image(still.key, ImageSize::Regular), Err(Error::NotKept)));
    let url = library.video_url(clip, false, VideoExtent::default()).expect("url");
    let play = |url: &str| {
        let answer = async { reqwest::get(url).await.expect("the proxy answers").status().as_u16() };
        server.runtime.block_on(answer)
    };
    assert_eq!(play(&url), 200);
    let exports = tempfile::tempdir().expect("temp dir");
    assert!(library.export_original(still.key, exports.path(), &ExportControl::default()).expect("export").exists());
    library.keep_hidden_open().expect("still there");

    // Nothing else knows them, and nothing of them is on the disk.
    assert!(matches!(library.details(still.key), Err(Error::UnknownAsset)));
    let files = walk(&paths(&directory).cache);
    assert!(files.iter().all(|file| !file.to_string_lossy().contains(&photo.to_string())), "{files:?}");
    assert_ne!(photo, video);

    library.close_hidden();
    assert!(!library.is_hidden_open());
    assert_eq!(hidden(&library), Vec::<i64>::new());
    assert!(matches!(library.image(still.key, ImageSize::Regular), Err(Error::UnknownAsset)));
    let again = open(&library);
    assert_eq!(again.len(), 2);
    assert!(again.iter().all(|key| !shown.contains(key)), "no key stands for two photos");
}

#[test]
fn notices_when_the_server_has_closed_the_area() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    library.hide(&keys(&library)).expect("hide");
    wait_until(&events, || queue(&library).pending == 0);
    assert_eq!(open(&library).len(), 1);

    let Backend::Elea(client) = library.backend().expect("signed in") else { panic!("an Elea server") };
    server.runtime.block_on(client.close_hidden()).expect("close");
    assert_eq!(kind(library.keep_hidden_open()), ErrorKind::HiddenClosed);

    assert!(!library.is_hidden_open());
    assert_eq!(hidden(&library), Vec::<i64>::new());
}

#[test]
fn changes_what_is_in_the_area() {
    let server = TestServer::start();
    let (anna, ben) = (server.admin().clone(), server.add_user("ben"));
    server.share(&anna, &[&ben]);
    let photo = server.upload(&anna, 1);
    let (library, events, _directory, _secrets) = signed_in(&server, &anna, 1);
    library.set_library_filter(LibraryFilter::All);
    library.hide(&keys(&library)).expect("hide");
    wait_until(&events, || queue(&library).pending == 0);
    let in_area = open(&library);
    let in_trash = || library.timeline(&Scope::Hidden).expect("rows")[0].flags & flags::TRASHED != 0;
    assert!(!in_trash());

    library.change_hidden(&in_area, HiddenAction::Trash).expect("trash");
    assert!(in_trash());
    assert_eq!(hidden(&library), in_area, "the key stays");
    assert_eq!(library.timeline(&Scope::Trash).expect("trash"), Vec::new());
    library.change_hidden(&in_area, HiddenAction::Restore).expect("restore");
    assert!(!in_trash());

    library.change_hidden(&in_area, HiddenAction::Unhide).expect("unhide");
    assert_eq!(hidden(&library), Vec::<i64>::new());
    wait_until(&events, || shown(&library, &Scope::Library) == set(&[photo]));

    library.hide(&keys(&library)).expect("hide");
    wait_until(&events, || queue(&library).pending == 0);
    library.load_hidden().expect("load");
    library.change_hidden(&hidden(&library), HiddenAction::Trash).expect("trash");
    library.change_hidden(&hidden(&library), HiddenAction::Delete).expect("delete");
    assert_eq!(hidden(&library), Vec::<i64>::new());
    assert_eq!(server.asset(&anna, photo), None);
}
