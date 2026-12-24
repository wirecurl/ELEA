//! Corrections against a real server, with other devices at work through the API.

use std::sync::mpsc::Receiver;

use elea_immich::Location;
use elea_protocol::{AssetSelection, Command, LibraryKind};
use uuid::Uuid;

use crate::elea::testing::{MemorySecrets, PASSWORD, TestServer, User, open, paths, wait_until};
use crate::{CaptureTimes, Correction, ErrorKind, Event, Library, Moment, Scope};

const HOUR: i64 = 3600;
/// 2024-05-01, 12:00 on the clock.
const NOON: i64 = 1_714_564_800;

struct Device {
    library: Library,
    events: Receiver<Event>,
    _directory: tempfile::TempDir,
}

impl Device {
    /// A device of `user` that shows `count` assets.
    fn new(server: &TestServer, user: &User, count: usize) -> Self {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        library.sign_in_elea(&server.url, &user.username, PASSWORD, "test-host").expect("sign in");
        let device = Self { library, events, _directory: directory };
        device.until(|library| timeline(library).len() == count);
        device
    }

    fn until(&self, shown: impl Fn(&Library) -> bool) {
        wait_until(&self.events, || shown(&self.library));
    }

    fn key(&self, asset: Uuid) -> i64 {
        let keys = timeline(&self.library).into_iter().map(|(key, _)| key);
        let mut keys = keys.filter(|&key| self.library.asset_id(key).expect("id") == asset.to_string());
        keys.next().expect("the asset shows")
    }

    fn keys<const N: usize>(&self, assets: [Uuid; N]) -> [i64; N] {
        assets.map(|asset| self.key(asset))
    }

    /// When the asset was taken as the timeline has it.
    fn taken(&self, key: i64) -> i64 {
        timeline(&self.library).into_iter().find(|&(other, _)| other == key).expect("the asset shows").1
    }

    fn correct(&self, keys: &[i64], correction: Correction) -> Vec<String> {
        let corrected = self.library.correct(keys, correction).expect("corrected");
        assert_eq!((corrected.count, corrected.failed.is_none()), (keys.len(), true));
        corrected.commands
    }

    fn refusal(&self, keys: &[i64], correction: Correction) -> ErrorKind {
        self.library.correct(keys, correction).expect_err("refused").kind()
    }

    fn times(&self, keys: &[i64]) -> CaptureTimes {
        self.library.capture_times(keys).expect("times")
    }
}

fn timeline(library: &Library) -> Vec<(i64, i64)> {
    let rows = library.timeline(&Scope::Library).expect("timeline");
    rows.into_iter().map(|row| (row.key, row.local_time)).collect()
}

fn at(local: i64, offset: Option<i32>) -> Moment {
    Moment { local, nanos: 0, offset }
}

#[test]
fn a_corrected_time_shows_at_once_and_goes_back() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_taken(&anna, 1, "2024:05:01 12:00:00");
    let device = Device::new(&server, &anna, 1);
    let key = device.key(photo);
    assert_eq!(
        device.times(&[key]),
        CaptureTimes {
            dated: vec![key],
            first: Some(at(NOON, None)),
            last: Some(at(NOON, None)),
            offset: None,
            original: None
        }
    );

    let set = device.correct(&[key], Correction::Time(Moment { local: NOON - HOUR, nanos: 5, offset: Some(7200) }));
    assert_eq!(device.taken(key), NOON - HOUR);
    let times = device.times(&[key]);
    assert_eq!(times.first, Some(Moment { local: NOON - HOUR, nanos: 5, offset: Some(7200) }));
    assert_eq!((times.offset, times.original), (Some(7200), Some(Some(at(NOON, None)))));
    let details = device.library.details(key).expect("details");
    assert_eq!((details.original_time, details.original_location), (Some(Some(at(NOON, None))), None));

    let shifted = device.correct(&[key], Correction::Shift(-24 * HOUR));
    assert_eq!(device.taken(key), NOON - 25 * HOUR);
    device.correct(&[key], Correction::Offset(-3600));
    assert_eq!(device.taken(key), NOON - 25 * HOUR, "the clock stays");
    assert_eq!(device.times(&[key]).offset, Some(-3600));

    device.correct(&[key], Correction::OriginalTime);
    assert_eq!((device.taken(key), device.times(&[key]).original), (NOON, None));

    // One that was corrected again since keeps the later correction.
    let latest = device.correct(&[key], Correction::Time(at(NOON + HOUR, None)));
    device.library.undo_corrections(&shifted).expect("undo");
    assert_eq!(device.taken(key), NOON + HOUR);
    device.library.undo_corrections(&latest).expect("undo");
    assert_eq!(device.taken(key), NOON);
    assert_eq!(device.library.undo_corrections(&latest).expect_err("undone").kind(), ErrorKind::UndoGone);
    assert_eq!(device.library.undo_corrections(&["?".to_owned()]).expect_err("no id").kind(), ErrorKind::UndoGone);
    drop(set);
}

#[test]
fn several_have_in_common_what_all_of_them_have() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let undated = server.upload(&anna, 1);
    let photos = [(2, 12), (3, 10), (4, 11)]
        .map(|(seed, hour)| server.upload_taken(&anna, seed, &format!("2024:05:01 {hour}:00:00")));
    let device = Device::new(&server, &anna, 4);
    let [late, early, middle] = device.keys(photos);
    let undated = device.key(undated);

    let times = device.times(&[undated, late, early, middle]);
    assert_eq!(times.dated, [early, middle, late]);
    assert_eq!((times.first, times.last), (Some(at(NOON - 2 * HOUR, None)), Some(at(NOON, None))));
    assert_eq!((times.offset, times.original), (None, None));

    device.correct(&[late, early, middle], Correction::Offset(3600));
    assert_eq!(device.times(&[late, early, middle]).offset, Some(3600));
    device.correct(&[middle], Correction::Offset(0));
    assert_eq!(device.times(&[late, early, middle]).offset, None, "one differs");
    device.correct(&[late, early], Correction::Offset(0));
    assert_eq!(device.times(&[late, early]).offset, Some(0));
    assert_eq!(device.times(&[late, early, middle]).offset, None, "the one between may have none for all we know");

    let times = device.times(&[undated]);
    assert_eq!((times.dated, times.first, times.original), (Vec::new(), None, None));
    device.correct(&[undated], Correction::Time(at(NOON, None)));
    assert_eq!(device.times(&[undated]).original, Some(None), "the file has none");
    assert_eq!(device.library.capture_times(&[]).expect_err("nothing").kind(), ErrorKind::Other);
}

#[test]
fn a_correction_the_server_refuses_changes_nothing() {
    let mut server = TestServer::start();
    let anna = server.admin().clone();
    let dated = server.upload_taken(&anna, 1, "2024:05:01 12:00:00");
    let undated = server.upload(&anna, 2);
    let trashed = server.upload_taken(&anna, 3, "2024:05:01 10:00:00");
    let device = Device::new(&server, &anna, 3);
    let [dated, undated, gone] = device.keys([dated, undated, trashed]);

    assert_eq!(device.refusal(&[dated, undated], Correction::Shift(HOUR)), ErrorKind::NoCaptureTime);
    assert_eq!(device.refusal(&[dated, undated], Correction::Offset(0)), ErrorKind::NoCaptureTime);
    let years = 400 * 365 * 24 * HOUR;
    assert_eq!(device.refusal(&[dated], Correction::Shift(-years)), ErrorKind::ImplausibleTime);
    assert_eq!(device.refusal(&[dated], Correction::Time(at(NOON + years, None))), ErrorKind::ImplausibleTime);
    assert_eq!(device.refusal(&[dated], Correction::Time(at(i64::MAX, None))), ErrorKind::ImplausibleTime);
    assert_eq!(device.refusal(&[], Correction::OriginalTime), ErrorKind::Other);
    assert_eq!(device.taken(dated), NOON);

    // Another device puts one in the trash.
    server.command(&anna, Command::Trash(AssetSelection { asset_ids: vec![trashed] }));
    assert_eq!(device.refusal(&[gone], Correction::Shift(HOUR)), ErrorKind::AssetTrashed);
    assert_eq!(device.refusal(&[undated, gone], Correction::Shift(HOUR)), ErrorKind::NoCaptureTime);
    // In parts, what went before stays and can be undone.
    let parts = [dated, gone, undated];
    let corrected = device.library.correct_in_parts(&parts, Correction::Shift(HOUR), 1).expect("one of them");
    assert_eq!((corrected.count, corrected.left_out, corrected.commands.len()), (1, 1, 1));
    assert_eq!(corrected.failed.expect("the other").kind(), ErrorKind::NoCaptureTime);
    assert_eq!(device.taken(dated), NOON + HOUR);
    device.library.undo_corrections(&corrected.commands).expect("undo");
    assert_eq!(device.taken(dated), NOON);

    server.stop();
    assert_eq!(device.refusal(&[dated], Correction::Shift(HOUR)), ErrorKind::Offline);
    assert_eq!(device.library.capture_times(&[dated]).expect_err("offline").kind(), ErrorKind::Offline);
    assert_eq!(device.library.find_places("Bas").expect_err("offline").kind(), ErrorKind::Offline);
    assert_eq!(device.taken(dated), NOON);
    assert_eq!(device.library.queue().expect("queue").pending, 0, "nothing is kept for later");
}

#[test]
fn photos_that_are_gone_or_in_the_trash_do_not_keep_a_correction_from_the_others() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photos = [1, 2, 3, 4].map(|seed| server.upload_taken(&anna, seed, "2024:05:01 12:00:00"));
    let device = Device::new(&server, &anna, 4);
    let keys = device.keys(photos);
    let of = |ids: &[Uuid]| AssetSelection { asset_ids: ids.to_vec() };
    server.command(&anna, Command::Trash(of(&photos[..2])));
    server.command(&anna, Command::DeletePermanently(of(&photos[..1])));

    // The one that is gone is not in the library any more after the first.
    for (most, left_out) in [(4, 2), (2, 1), (1, 1)] {
        let corrected = device.library.correct_in_parts(&keys, Correction::Shift(HOUR), most).expect("the others");
        let done = (corrected.count, corrected.left_out, corrected.failed.is_none());
        assert_eq!(done, (2, left_out, true), "by {most}");
        assert_eq!(keys[2..].iter().map(|&key| device.taken(key)).collect::<Vec<_>>(), [NOON + HOUR; 2]);
        device.library.undo_corrections(&corrected.commands).expect("undo");
        assert_eq!(keys[2..].iter().map(|&key| device.taken(key)).collect::<Vec<_>>(), [NOON; 2]);
    }
}

#[test]
fn an_undo_goes_on_after_a_part_of_which_nothing_is_left() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photos = [1, 2].map(|seed| server.upload_taken(&anna, seed, "2024:05:01 12:00:00"));
    let device = Device::new(&server, &anna, 2);
    let keys = device.keys(photos);
    let commands = device.library.correct_in_parts(&keys, Correction::Shift(HOUR), 1).expect("both").commands;
    let gone = AssetSelection { asset_ids: photos[..1].to_vec() };
    server.command(&anna, Command::Trash(gone.clone()));
    server.command(&anna, Command::DeletePermanently(gone));

    device.library.undo_corrections(&commands).expect("the other");
    assert_eq!(device.taken(keys[1]), NOON);
    assert_eq!(device.library.undo_corrections(&commands).expect_err("nothing").kind(), ErrorKind::UndoGone);
}

#[test]
fn a_correction_of_nothing_but_what_is_gone_says_so() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photo = server.upload_taken(&anna, 1, "2024:05:01 12:00:00");
    let device = Device::new(&server, &anna, 1);
    let key = device.key(photo);
    let gone = AssetSelection { asset_ids: vec![photo] };
    server.command(&anna, Command::Trash(gone.clone()));
    server.command(&anna, Command::DeletePermanently(gone));
    assert_eq!(device.refusal(&[key], Correction::Shift(HOUR)), ErrorKind::AssetsGone);
}

#[test]
fn a_corrected_location_brings_its_place() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let photos = [server.upload_at(&anna, 1, 48.137, 11.575), server.upload(&anna, 2)];
    let device = Device::new(&server, &anna, 2);
    let [munich, nowhere] = device.keys(photos);
    let place = |library: &Library, key| library.place(key).expect("place").map(|names| names.city).unwrap_or_default();
    device.until(|library| place(library, munich) == "Munich");

    let found = device.library.find_places(" basel ").expect("found");
    assert_eq!((found[0].city.as_str(), found[0].country_code.as_str()), ("Basel", "CH"));
    let set = device.correct(&[munich, nowhere], Correction::Location(found[0].location));
    device.until(|library| place(library, munich) == "Basel" && place(library, nowhere) == "Basel");
    let details = |key| device.library.details(key).expect("details");
    let original = details(munich).original_location.flatten().expect("where the file says");
    assert!((original.latitude - 48.137).abs() < 1e-4 && (original.longitude - 11.575).abs() < 1e-4);
    assert_eq!(details(nowhere).original_location, Some(None), "the file has none");

    device.library.undo_corrections(&set).expect("undo");
    device.until(|library| place(library, munich) == "Munich" && place(library, nowhere).is_empty());
    device.correct(&[munich], Correction::NoLocation);
    device.until(|library| place(library, munich).is_empty());
    assert_eq!(details(munich).asset.location, None);
    device.correct(&[munich], Correction::OriginalLocation);
    device.until(|library| place(library, munich) == "Munich");
    assert_eq!(details(munich).original_location, None);

    assert_eq!(device.library.find_places("zzzzz").expect("found"), []);
    let nowhere_on_earth = Location { latitude: 91.0, longitude: 0.0 };
    assert_eq!(device.refusal(&[munich], Correction::Location(nowhere_on_earth)), ErrorKind::Other);
}

#[test]
fn a_member_corrects_what_another_added() {
    let server = TestServer::start();
    let anna = server.admin().clone();
    let ben = server.add_user("ben");
    server.share(&anna, &[&ben]);
    let photo = server.upload_taken(&anna, 1, "2024:05:01 12:00:00");
    server.move_to(&anna, &[photo], LibraryKind::Shared);
    let (hers, his) = (Device::new(&server, &anna, 1), Device::new(&server, &ben, 1));
    let key = his.key(photo);
    let correction = his.correct(&[key], Correction::Shift(HOUR));
    hers.until(|library| timeline(library).iter().all(|&(_, taken)| taken == NOON + HOUR));
    // What another member did is theirs to undo.
    let refused = hers.library.undo_corrections(&correction).expect_err("not hers");
    assert_eq!(refused.kind(), ErrorKind::UndoGone);
}
