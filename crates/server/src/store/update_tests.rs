//! What an update leaves behind: the snapshot from before it, and the database when it does not get through.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;

use rusqlite::Connection;

use super::migrate::{MIGRATIONS, Migration, version};
use super::{Error, Store, latest_version, migrate_to, schema_version_of};
use crate::snapshots::{self, KEEP, Kind, Snapshot};
use crate::space::{Room, Space};

const EARLIER: usize = 40;
const BROKEN: Migration =
    Migration { name: "9999_broken", up: "DELETE FROM users; INSERT INTO nowhere VALUES (1);", down: "" };

/// The data directory of a server that knows the schema up to version [`EARLIER`] and has one account.
struct Data(tempfile::TempDir);

impl Data {
    fn new() -> Self {
        let data = Self(tempfile::tempdir().expect("a directory"));
        let mut conn = Connection::open(data.database()).expect("open");
        super::enter_wal(&conn).expect("WAL");
        migrate_to(&mut conn, EARLIER).expect("the schema of then");
        conn.execute_batch(
            "INSERT INTO users (id, username, name, password_hash, is_admin, created_at, seq) \
             VALUES ('u', 'anna', 'Anna', 'hash', 1, 0, 1)",
        )
        .expect("an account");
        data
    }

    fn database(&self) -> PathBuf {
        self.0.path().join("elea.sqlite")
    }

    fn dir(&self) -> PathBuf {
        self.0.path().join("snapshots")
    }

    fn snapshots(&self) -> Vec<Snapshot> {
        snapshots::list(&self.dir()).expect("list")
    }

    fn space(&self, free: u64) -> Space {
        let dir = self.0.path().to_owned();
        Space::with_probe(dir.clone(), dir, self.database(), move |_| Ok(Room { total: free, free }))
    }

    /// Starts a server whose last migration fails.
    fn fail_to_update(&self) {
        let migrations = broken();
        let failed = Store::open_with(&self.database(), &migrations, &self.space(u64::MAX));
        assert!(matches!(failed, Err(Error::Migration { name: "9999_broken", .. })), "{failed:?}");
        self.assert_not_updated();
    }

    fn assert_not_updated(&self) {
        assert_eq!(schema_version_of(&self.database()).expect("version"), EARLIER);
        assert_eq!(accounts(&self.database()), 1);
    }

    /// A snapshot of every night since `nights` nights ago.
    fn fill(&self, nights: i64) {
        fs::create_dir_all(self.dir()).expect("directory");
        for night in 1..=nights {
            let time = jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * night);
            let name = time.strftime("elea-%Y%m%dT%H%M%SZ.sqlite").to_string();
            fs::write(self.dir().join(name), "a night").expect("snapshot");
        }
    }
}

fn broken() -> Vec<Migration> {
    let known = MIGRATIONS.iter().map(|&Migration { name, up, down }| Migration { name, up, down });
    known.chain([BROKEN]).collect()
}

fn accounts(database: &Path) -> i64 {
    let conn = Connection::open(database).expect("open");
    conn.query_row("SELECT count(*) FROM users", [], |row| row.get(0)).expect("count")
}

fn kinds(snapshots: &[Snapshot]) -> Vec<Kind> {
    snapshots.iter().map(|snapshot| snapshot.kind).collect()
}

#[test]
fn an_update_leaves_a_snapshot_of_the_database_as_it_was() {
    let data = Data::new();

    let store = Store::open(&data.database()).expect("updated");

    let made = data.snapshots();
    assert_eq!(kinds(&made), [Kind::BeforeUpdate]);
    let copy = data.dir().join(&made[0].name);
    assert_eq!((schema_version_of(&copy).expect("version"), accounts(&copy)), (EARLIER, 1));
    assert_eq!((schema_version_of(store.path()).expect("version"), accounts(store.path())), (latest_version(), 1));
    drop(store);
    Store::open(&data.database()).expect("started again");
    assert_eq!(data.snapshots(), made, "none while there is nothing to migrate");
}

#[test]
fn a_new_database_gets_none() {
    let dir = tempfile::tempdir().expect("a directory");

    Store::open(&dir.path().join("elea.sqlite")).expect("open");

    assert!(!dir.path().join("snapshots").exists());
}

#[test]
fn what_is_only_in_the_journal_is_in_the_snapshot() {
    let data = Data::new();
    let writer = Connection::open(data.database()).expect("open");
    writer.execute_batch("PRAGMA wal_autocheckpoint = 0; UPDATE users SET name = 'Anne'").expect("change");

    Store::open(&data.database()).expect("updated");

    let copy = Connection::open(data.dir().join(&data.snapshots()[0].name)).expect("open");
    let name: String = copy.query_row("SELECT name FROM users", [], |row| row.get(0)).expect("name");
    assert_eq!(name, "Anne");
}

#[test]
fn an_update_that_fails_at_every_restart_leaves_one_snapshot_and_those_of_the_nights() {
    let data = Data::new();
    data.fill(20);

    for _ in 0..4 {
        data.fail_to_update();
        // As a process that was killed leaves it.
        fs::write(data.dir().join(".elea-killed.tmp"), "half a copy").expect("a leftover");
        fs::write(data.dir().join(".elea-killed.tmp-journal"), "its journal").expect("a leftover");
    }
    Store::open(&data.database()).expect("updated by a server that works");

    let kept = data.snapshots();
    assert_eq!(kinds(&kept[..2]), [Kind::BeforeUpdate, Kind::Regular]);
    assert_eq!(kinds(&kept).iter().filter(|kind| **kind == Kind::Regular).count(), KEEP - 1);
    let copy = data.dir().join(&kept[0].name);
    assert_eq!((schema_version_of(&copy).expect("version"), accounts(&copy)), (EARLIER, 1));
    assert_eq!(fs::read_dir(data.dir()).expect("read").count(), KEEP, "no half copy is left");
}

#[test]
fn the_snapshot_of_an_earlier_update_stays() {
    let data = Data::new();
    Store::open_with(&data.database(), &MIGRATIONS[..=EARLIER], &data.space(u64::MAX)).expect("an update");
    let first = data.snapshots();

    Store::open(&data.database()).expect("the next update");

    let made = data.snapshots();
    assert_eq!((made.len(), &made[1]), (2, &first[0]));
    let versions = made.iter().map(|made| schema_version_of(&data.dir().join(&made.name)).expect("version"));
    assert_eq!(versions.collect::<Vec<_>>(), [EARLIER + 1, EARLIER]);
}

/// Somebody went back to the older server for a while, whose nights are newer than the first attempt.
#[test]
fn a_snapshot_from_before_other_snapshots_stays() {
    let data = Data::new();
    data.fail_to_update();
    let first = data.snapshots().remove(0);
    let day =
        |days: i64| (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(24 * days)).strftime("%Y%m%dT%H%M%SZ");
    let earlier = format!("elea-{}-before-update.sqlite", day(2));
    fs::rename(data.dir().join(first.name), data.dir().join(&earlier)).expect("two days ago");
    data.fill(1);

    Store::open(&data.database()).expect("updated");

    let made = data.snapshots();
    assert_eq!(kinds(&made), [Kind::BeforeUpdate, Kind::Regular, Kind::BeforeUpdate]);
    assert_eq!(made[2].name, earlier);
}

#[test]
fn a_clock_that_was_set_back_costs_no_snapshot_of_this_update() {
    let data = Data::new();
    fs::create_dir(data.dir()).expect("directory");
    for day in 10..30 {
        fs::write(data.dir().join(format!("elea-209901{day}T030000Z.sqlite")), "a night").expect("snapshot");
    }

    data.fail_to_update();
    Store::open(&data.database()).expect("updated");

    let kinds = kinds(&data.snapshots());
    assert_eq!(kinds.len(), KEEP + 1);
    assert_eq!(kinds.iter().filter(|kind| **kind == Kind::BeforeUpdate).count(), 1);
}

#[test]
fn nothing_is_migrated_without_room_for_the_snapshot() {
    let data = Data::new();
    let refused = Store::open_with(&data.database(), MIGRATIONS, &data.space(1 << 30)).expect_err("too little space");

    assert!(matches!(&refused, Error::NotUpdated { source, .. } if matches!(**source, Error::NoRoomForSnapshot(_))));
    let told = refused.to_string();
    assert!(told.contains("too little space is left"), "{told}");
    assert!(told.contains(&data.dir().display().to_string()), "{told}");
    data.assert_not_updated();
    assert_eq!(data.snapshots(), []);
    Store::open(&data.database()).expect("updated once there is room");
}

#[test]
fn nothing_is_migrated_when_the_snapshot_cannot_be_written() {
    let data = Data::new();
    fs::write(data.dir(), "a file in the way").expect("file");
    assert!(matches!(Store::open(&data.database()), Err(Error::NotUpdated { .. })));
    data.assert_not_updated();

    fs::remove_file(data.dir()).expect("out of the way");
    fs::create_dir(data.dir()).expect("directory");
    fs::set_permissions(data.dir(), Permissions::from_mode(0o500)).expect("read only");
    // Root may write there all the same.
    if fs::write(data.dir().join("probe"), "").is_err() {
        let refused = Store::open(&data.database()).expect_err("no permission").to_string();
        assert!(refused.contains("Permission denied"), "{refused}");
        data.assert_not_updated();
    }
    fs::set_permissions(data.dir(), Permissions::from_mode(0o700)).expect("writable");
}

#[test]
fn processes_that_update_at_once_make_one_snapshot() {
    for _ in 0..5 {
        let data = Data::new();
        let start = Barrier::new(4);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    start.wait();
                    Store::open(&data.database()).expect("open");
                });
            }
        });
        let made = data.snapshots();
        assert_eq!(kinds(&made), [Kind::BeforeUpdate]);
        assert_eq!(schema_version_of(&data.dir().join(&made[0].name)).expect("version"), EARLIER);
        assert_eq!(version(&Connection::open(data.database()).expect("open")).expect("version"), latest_version());
    }
}
