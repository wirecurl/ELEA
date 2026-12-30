//! Every way a library and a directory of originals can fit or not, with the database of a real server.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use elea_protocol::ResourceRole;
use rusqlite::Connection;

use super::{LibraryId, MARKER, PENDING, Refused, admit, check};
use crate::config::DATABASE_FILE;
use crate::jobs::{Job, run_now};
use crate::restore::{RestoreError, restore};
use crate::snapshots;
use crate::storage::{Sha256, Storage};
use crate::store::Store;
use crate::testing::{TestApp, UNNOTICED, fixtures};

/// A library with one photo beside its database, and an empty share.
struct House {
    app: TestApp,
    root: tempfile::TempDir,
    photo: PathBuf,
}

impl House {
    async fn new() -> Self {
        let app = TestApp::new();
        let root = tempfile::tempdir().expect("temporary directory");
        std::fs::create_dir(root.path().join("nas")).expect("the share");
        let photo = app.photo(root.path(), 1).await;
        Self { app, root, photo }
    }

    fn data(&self) -> &Path {
        &self.app.state().config().data_dir
    }

    fn nas(&self) -> PathBuf {
        self.root.path().join("nas")
    }

    fn admit(&self) -> Result<Option<LibraryId>, Refused> {
        admit(self.data(), Some(&self.nas()))
    }

    /// Copies what the server keeps, as the documentation says.
    fn copy(&self) {
        for dir in ["originals", "uploads", "imports", "guests"] {
            copy_dir(&self.data().join(dir), &self.nas().join(dir));
        }
    }

    /// Copies the library to the share and opens it there.
    fn move_out(&self) -> LibraryId {
        self.copy();
        self.admit().expect("the originals are there").expect("a number")
    }

    fn id(&self) -> Option<LibraryId> {
        id_in(self.data())
    }
}

impl TestApp {
    /// Adds a photo of somebody and tells where it lies below the directory of the originals.
    async fn photo(&self, dir: &Path, seed: u32) -> PathBuf {
        let user = self.sign_up(&format!("user{seed}"), false).await;
        let file = fixtures::picture(dir, &format!("{seed}.jpg"), seed);
        self.ingest(&user.id, &file, ResourceRole::Photo, "IMG_0001.JPG").await;
        let sha256 = Sha256::of(&std::fs::read(file).expect("photo"));
        Storage::at(Path::new("")).original_path(sha256)
    }
}

fn id_in(data_dir: &Path) -> Option<LibraryId> {
    LibraryId::of(&Connection::open(data_dir.join(DATABASE_FILE)).expect("the database")).expect("its number")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("directory");
    for entry in std::fs::read_dir(from).expect("read") {
        let entry = entry.expect("entry");
        let to = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).expect("copy");
        }
    }
}

fn is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).expect("read").next().is_none()
}

#[test]
fn numbers_print_and_parse() {
    let id: LibraryId = "0000beef".parse().expect("a number");
    assert_eq!(id.to_string(), "0000beef");
    for other in ["", "00000000", "beef", "0000beef ", "+000beef", "0000beeg", "0000beef0"] {
        assert!(other.parse::<LibraryId>().is_err(), "{other}");
    }
}

#[test]
fn a_new_library_and_an_empty_directory_get_a_number_that_lasts() {
    let root = tempfile::tempdir().expect("temporary directory");
    let (data, nas) = (root.path().join("data"), root.path().join("nas"));
    for dir in [&data, &nas, &nas.join("@eaDir")] {
        std::fs::create_dir(dir).expect("directory");
    }

    let id = admit(&data, Some(&nas)).expect("a new library").expect("a number");
    drop(Store::open(&data.join(DATABASE_FILE)).expect("open the store"));

    assert_eq!(LibraryId::in_dir(&nas).expect("the marker"), Some(id));
    assert_eq!(id_in(&data), Some(id));
    assert_eq!(admit(&data, Some(&nas)).expect("the same library"), Some(id));
}

#[tokio::test]
async fn a_library_without_a_directory_of_its_own_gets_no_number() {
    let house = House::new().await;

    assert_eq!(admit(house.data(), None).expect("as before"), None);

    assert_eq!(house.id(), None);
    assert!(!house.data().join(MARKER).exists());
}

#[tokio::test]
async fn a_share_that_is_not_mounted_is_never_written_to() {
    let house = House::new().await;
    house.move_out();
    std::fs::rename(house.nas(), house.root.path().join("away")).expect("unmount");

    assert!(matches!(house.admit(), Err(Refused::NotThere { .. })));
    assert!(matches!(check(house.data(), Some(&house.nas())), Err(Refused::NotThere { .. })));

    std::fs::create_dir(house.nas()).expect("the mount point");
    assert!(matches!(house.admit(), Err(Refused::NotThere { .. })));
    assert!(matches!(check(house.data(), Some(&house.nas())), Err(Refused::NotThere { .. })));
    assert!(is_empty(&house.nas()));
}

#[tokio::test]
async fn the_originals_of_others_are_refused() {
    let (house, other) = (House::new().await, House::new().await);
    let others = other.move_out();
    // Both have the same photo, so nothing would be missing there.
    assert!(matches!(admit(house.data(), Some(&other.nas())), Err(Refused::Another { .. })));
    assert!(matches!(check(house.data(), Some(&other.nas())), Err(Refused::Another { .. })));
    house.move_out();

    assert!(matches!(admit(house.data(), Some(&other.nas())), Err(Refused::Another { .. })));
    assert!(matches!(check(house.data(), Some(&other.nas())), Err(Refused::Another { .. })));

    assert_eq!(LibraryId::in_dir(&other.nas()).expect("the marker"), Some(others));
}

#[tokio::test]
async fn a_library_that_moves_has_to_be_there_in_full() {
    let house = House::new().await;
    std::fs::write(house.data().join("uploads/half"), "half of a file").expect("an upload");
    std::fs::create_dir(house.data().join("originals/@eaDir")).expect("a directory of the NAS");
    std::fs::write(house.data().join("originals/@eaDir/index"), "x").expect("a file of the NAS");

    let Err(Refused::NotCopied { files, .. }) = house.admit() else { panic!("nothing was copied") };
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files.contains(&house.photo));
    assert!(is_empty(&house.nas()));

    house.copy();
    let copy = std::fs::File::options().write(true).open(house.nas().join(&house.photo)).expect("the copy");
    let size = copy.metadata().expect("its size").len();
    copy.set_len(size - 1).expect("cut");
    let Err(Refused::NotCopied { files, .. }) = house.admit() else { panic!("the copy is not complete") };
    assert_eq!(files, std::slice::from_ref(&house.photo));
    assert_eq!(house.id(), None);

    std::fs::copy(house.data().join(&house.photo), house.nas().join(&house.photo)).expect("copy again");
    let id = house.admit().expect("all is there").expect("a number");
    assert_eq!(house.id(), Some(id));
    assert!(house.data().join(&house.photo).is_file(), "the server deletes nothing");
}

#[tokio::test]
async fn an_original_that_was_missing_before_does_not_hold_up_the_move() {
    let house = House::new().await;
    let lost = house.app.photo(house.root.path(), 2).await;
    std::fs::remove_file(house.data().join(lost)).expect("lose it");

    house.move_out();
}

#[tokio::test]
async fn a_crash_while_both_get_the_number_does_no_harm() {
    let house = House::new().await;
    let id = house.move_out();
    let (marker, pending) = (house.nas().join(MARKER), house.nas().join(PENDING));

    std::fs::rename(&marker, &pending).expect("a crash after the database got it");
    assert_eq!(house.admit().expect("goes on"), Some(id));
    assert!(marker.is_file() && !pending.exists());

    std::fs::rename(&marker, &pending).expect("a crash before that");
    LibraryId::set(None, &Connection::open(house.data().join(DATABASE_FILE)).expect("the database")).expect("forget");
    let anew = house.admit().expect("begins anew");
    assert_eq!((house.id(), LibraryId::in_dir(&house.nas()).expect("the marker")), (anew, anew));

    std::fs::remove_file(&marker).expect("another share");
    std::fs::write(&pending, "0000beef").expect("where somebody else began");
    assert!(matches!(house.admit(), Err(Refused::NotThere { .. })));
}

#[tokio::test]
async fn the_setting_must_not_get_lost() {
    let house = House::new().await;
    house.move_out();

    assert!(matches!(admit(house.data(), None), Err(Refused::NotSet { .. })));
    assert!(matches!(check(house.data(), None), Err(Refused::NotSet { .. })));

    copy_dir(&house.nas(), house.data());
    assert_eq!(admit(house.data(), None).expect("moved back"), None);
    check(house.data(), None).expect("moved back");
}

#[tokio::test]
async fn a_server_from_before_the_setting_does_not_start_without_the_originals() {
    let house = House::new().await;
    house.move_out();
    Storage::open(house.data()).expect("as long as they are there as well");

    std::fs::remove_dir_all(house.data().join("originals")).expect("what the documentation says");
    house.admit().expect("the originals are on the share");

    assert!(Storage::open(house.data()).is_err(), "it opens its storage first");
    assert!(house.data().join("originals").is_file());
    house.admit().expect("the notice does no harm");
}

#[tokio::test]
async fn what_such_a_server_stored_meanwhile_has_to_be_copied_as_well() {
    let house = House::new().await;
    house.move_out();
    let meanwhile = house.app.photo(house.root.path(), 2).await;

    let Err(Refused::NotCopied { files, .. }) = house.admit() else { panic!("the second photo is not there") };
    assert_eq!(files, [meanwhile]);

    house.copy();
    house.admit().expect("both are there");
}

#[tokio::test]
async fn a_lost_disk_is_brought_back_from_the_share_alone() {
    let (app, nas) = TestApp::with_nas(UNNOTICED);
    let root = tempfile::tempdir().expect("temporary directory");
    let photo = app.photo(root.path(), 1).await;
    snapshots::make(app.state()).await.expect("snapshot");
    run_now(app.state(), Job::CopySnapshots).await.expect("copy it");
    let id = id_in(&app.state().config().data_dir);
    let data = root.path().join("data");
    std::fs::create_dir(&data).expect("a new disk");

    let Err(Refused::NoDatabase { snapshot: Some(snapshot), .. }) = admit(&data, Some(nas.dir())) else {
        panic!("a server that starts too early must not begin anew")
    };
    assert!(is_empty(&data));
    let restored = restore(&snapshot, &data, Some(nas.dir()), &mut |_| ControlFlow::Continue(())).expect("restore");

    assert_eq!(restored.originals, 1);
    assert!(id.is_some());
    assert_eq!(admit(&data, Some(nas.dir())).expect("the server starts"), id);
    assert!(nas.dir().join(photo).is_file());
}

#[tokio::test]
async fn an_empty_library_beside_originals_is_none() {
    let house = House::new().await;
    house.copy();
    let data = house.root.path().join("data");
    std::fs::create_dir(&data).expect("a new disk");

    assert!(matches!(admit(&data, Some(&house.nas())), Err(Refused::NoDatabase { snapshot: None, .. })));
    // A server that started without the setting left a database without accounts.
    drop(Store::open(&data.join(DATABASE_FILE)).expect("open the store"));
    assert!(matches!(admit(&data, Some(&house.nas())), Err(Refused::NoDatabase { snapshot: None, .. })));

    assert_eq!(LibraryId::in_dir(&house.nas()).expect("no marker"), None);
}

#[tokio::test]
async fn a_snapshot_is_not_restored_beside_the_originals_of_others() {
    let house = House::new().await;
    house.move_out();
    let snapshot = snapshots::make(house.app.state()).await.expect("snapshot");
    let snapshot = snapshots::dir(house.data()).join(snapshot.name);
    let other = House::new().await;
    other.move_out();
    let data = house.root.path().join("data");
    std::fs::create_dir(&data).expect("a new disk");

    let refused = restore(&snapshot, &data, Some(&other.nas()), &mut |_| ControlFlow::Continue(()));

    assert!(matches!(refused, Err(RestoreError::Refused(Refused::Another { .. }))), "{refused:?}");
    assert!(!data.join(DATABASE_FILE).exists());
}

#[tokio::test]
async fn a_backup_from_before_the_move_belongs_to_the_share_once_it_is_restored() {
    let house = House::new().await;
    let snapshot = snapshots::make(house.app.state()).await.expect("snapshot");
    let snapshot = snapshots::dir(house.data()).join(snapshot.name);
    let id = house.move_out();
    let data = house.root.path().join("data");
    std::fs::create_dir(&data).expect("a new disk");

    restore(&snapshot, &data, Some(&house.nas()), &mut |_| ControlFlow::Continue(())).expect("restore");

    assert_eq!(admit(&data, Some(&house.nas())).expect("the server starts"), Some(id));
}

#[tokio::test]
async fn commands_read_a_moved_library_before_the_server_starts_with_it() {
    let house = House::new().await;
    house.copy();

    check(house.data(), Some(&house.nas())).expect("nothing speaks against it");

    assert_eq!(house.id(), None);
    assert_eq!(LibraryId::in_dir(&house.nas()).expect("no marker"), None);
}
