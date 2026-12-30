//! Free space on the volumes of the server's directories, and what stops when it runs short.
//!
//! Work stops in an order, so that the database never meets a full disk: first admins are told, then derived files
//! wait, then uploads and imports are refused. What is left below [`Volume::reserve`] belongs to the database: its
//! journal, the nightly snapshot, which is as large as the database itself, and what was already running.

use std::fmt;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elea_protocol::SpaceLevel;

use crate::config::Config;
use crate::error::Error;
use crate::originals::reach::Reach;
use crate::storage::Storage;

const GIB: u64 = 1 << 30;
/// What stays free, on the volume of the database beside the room for a snapshot of it.
const RESERVE: u64 = 2 * GIB;
/// Derived files, which can wait, stop this far above the reserve.
const DERIVED_MARGIN: u64 = 3 * GIB;
/// Space is low from a twentieth of the volume above the reserve, within these bounds: a phone's videos of a holiday,
/// and no nagging about the last 500 GiB of a large disk.
const LOW_SHARE: u64 = 20;
const LOW_MARGIN: (u64, u64) = (5 * GIB, 50 * GIB);
/// A snapshot leaves at least this much.
const AFTER_SNAPSHOT: u64 = GIB;
/// Files made for those who see an album alone take up to this much, or a tenth of a smaller volume.
const MOST_BARE: u64 = 10 * GIB;
const BARE_SHARE: u64 = 10;
/// Work that writes for long looks at the free space again each time it wrote this much.
pub const RECHECK: u64 = 64 << 20;

/// What a file system says about itself, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub total: u64,
    /// What the server may still write, without the blocks kept for root.
    pub free: u64,
}

/// A file system, by its device number, and its room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disk {
    pub device: u64,
    pub room: Room,
}

impl Disk {
    /// The file system of `dir`. Blocks.
    pub fn of(dir: &Path) -> io::Result<Self> {
        Ok(Self { device: std::fs::metadata(dir)?.dev(), room: statvfs(dir)? })
    }
}

/// A file system that holds one or several of the server's directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// It holds the database and its snapshots.
    pub database: bool,
    pub originals: bool,
    pub derived: bool,
    pub room: Room,
    /// Uploads would go below this many free bytes, so they are refused.
    pub reserve: u64,
}

impl Volume {
    /// Below this many free bytes the space is low.
    #[must_use]
    pub fn low_below(&self) -> u64 {
        let (least, most) = LOW_MARGIN;
        self.reserve.saturating_add((self.room.total / LOW_SHARE).clamp(least, most))
    }

    /// Whether the space is not low once `bytes` more are taken.
    fn stays_enough(&self, bytes: u64) -> bool {
        self.room.free >= self.low_below().saturating_add(bytes)
    }

    #[must_use]
    pub fn level(&self) -> SpaceLevel {
        let free = self.room.free;
        if (self.database || self.originals) && free < self.reserve {
            SpaceLevel::Full
        } else if free < self.reserve.saturating_add(DERIVED_MARGIN) {
            SpaceLevel::DerivedWaits
        } else if free < self.low_below() {
            SpaceLevel::Low
        } else {
            SpaceLevel::Enough
        }
    }
}

type Probe = dyn Fn(&Path) -> io::Result<Room> + Send + Sync;

/// Looks at the free space, cheap to clone. A volume that cannot be asked counts as having enough: a file system
/// without that answer must not stop the server.
#[derive(Clone)]
pub struct Space {
    data_dir: PathBuf,
    derived_dir: PathBuf,
    database: PathBuf,
    /// Knows the volume of the originals when they are in a directory of their own.
    originals: Option<Reach>,
    probe: Arc<Probe>,
}

impl fmt::Debug for Space {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Space")
            .field("data_dir", &self.data_dir)
            .field("derived_dir", &self.derived_dir)
            .finish_non_exhaustive()
    }
}

impl Space {
    #[must_use]
    pub fn new(data_dir: PathBuf, derived_dir: PathBuf, database: PathBuf) -> Self {
        Self::with_probe(data_dir, derived_dir, database, statvfs)
    }

    /// Like [`Space::new`], asking `probe` for the room at a path.
    pub(crate) fn with_probe(
        data_dir: PathBuf,
        derived_dir: PathBuf,
        database: PathBuf,
        probe: impl Fn(&Path) -> io::Result<Room> + Send + Sync + 'static,
    ) -> Self {
        Self { data_dir, derived_dir, database, originals: None, probe: Arc::new(probe) }
    }

    /// The free space where `config` puts the files of the server, whose originals are in `storage`.
    #[must_use]
    pub fn of(config: &Config, storage: &Storage) -> Self {
        Self::of_probed(config, storage, statvfs)
    }

    /// Like [`Space::of`], asking `probe` for the room at a path.
    pub(crate) fn of_probed(
        config: &Config,
        storage: &Storage,
        probe: impl Fn(&Path) -> io::Result<Room> + Send + Sync + 'static,
    ) -> Self {
        let space =
            Self::with_probe(config.data_dir.clone(), config.derived_dir.clone(), config.database_path(), probe);
        Self { originals: config.originals_dir.is_some().then(|| storage.reach().clone()), ..space }
    }

    /// The volumes of all directories, the one with the originals first. Leaves out what cannot be asked.
    pub async fn volumes(&self) -> Vec<Volume> {
        self.blocking(Self::all).await.unwrap_or_default()
    }

    /// Refuses `bytes` more of originals when they would go into the reserve, and any while the database has too little
    /// space.
    pub async fn check_upload(&self, bytes: u64) -> Result<(), Error> {
        let fits = self.blocking(move |space| space.fits(bytes)).await;
        if fits.unwrap_or(true) { Ok(()) } else { Err(Error::InsufficientStorage) }
    }

    /// Refuses `bytes` more from a guest when that would make the space low, long before the household has to stop.
    pub async fn check_guest_upload(&self, bytes: u64) -> Result<(), Error> {
        let fits = self
            .blocking(move |space| {
                let volume = space.originals();
                let beside = volume.is_none_or(|volume| volume.database);
                volume.is_none_or(|volume| volume.stays_enough(bytes))
                    && (beside || space.database().is_none_or(|volume| volume.stays_enough(0)))
            })
            .await;
        if fits.unwrap_or(true) { Ok(()) } else { Err(Error::InsufficientStorage) }
    }

    /// The same for `bytes` of derived files that a guest has made to download them.
    pub async fn check_guest_copy(&self, bytes: u64) -> Result<(), Error> {
        let fits = self.blocking(move |space| space.derived().is_none_or(|volume| volume.stays_enough(bytes))).await;
        if fits.unwrap_or(true) { Ok(()) } else { Err(Error::InsufficientStorage) }
    }

    /// How many bytes the files made for those who see an album alone may take.
    pub async fn most_bare(&self) -> u64 {
        let total = self.blocking(|space| space.derived().map(|volume| volume.room.total)).await.flatten();
        total.map_or(MOST_BARE, |total| (total / BARE_SHARE).min(MOST_BARE))
    }

    /// Whether `bytes` of derived files fit without making it tight for the originals.
    pub async fn fits_derived(&self, bytes: u64) -> bool {
        self.blocking(move |space| {
            space.derived().is_none_or(|volume| {
                volume.room.free >= volume.reserve.saturating_add(DERIVED_MARGIN).saturating_add(bytes)
            })
        })
        .await
        .unwrap_or(true)
    }

    /// Whether a snapshot of the database fits. Blocks.
    #[must_use]
    pub fn fits_snapshot(&self) -> bool {
        self.database().is_none_or(|volume| volume.room.free >= self.snapshot_needs())
    }

    /// How many bytes must be free for a snapshot of the database. Blocks.
    #[must_use]
    pub fn snapshot_needs(&self) -> u64 {
        self.database_size().saturating_add(AFTER_SNAPSHOT)
    }

    /// Whether going back to a snapshot of `bytes` fits: a copy of it, a snapshot of the present, and the journal while
    /// one takes the place of the other. Blocks.
    #[must_use]
    pub fn fits_restore(&self, bytes: u64) -> bool {
        let needed = self.database_size().saturating_add(bytes).saturating_mul(2).saturating_add(AFTER_SNAPSHOT);
        self.database().is_none_or(|volume| volume.room.free >= needed)
    }

    /// Whether `bytes` more fit in `dir` without going into the reserve, should it share the volume of the database or
    /// the originals; how full any other disk gets is up to its user. Blocks.
    #[must_use]
    pub fn fits_beside(&self, dir: &Path, bytes: u64) -> bool {
        let device = device(dir);
        let own = [
            self.database().filter(|_| is_same(device, self::device(&self.data_dir))),
            self.originals().filter(|_| is_same(device, self.originals_disk().map(|disk| disk.device))),
        ];
        own.into_iter().flatten().all(|volume| volume.room.free >= volume.reserve.saturating_add(bytes))
    }

    /// How far the space for work of each kind has run out: for originals, and for derived files. Every original also
    /// takes space in the database.
    pub async fn levels(&self) -> (SpaceLevel, SpaceLevel) {
        let level = |volume: Option<Volume>| volume.map_or(SpaceLevel::Enough, |volume| volume.level());
        self.blocking(move |space| (level(space.originals()).max(level(space.database())), level(space.derived())))
            .await
            .unwrap_or((SpaceLevel::Enough, SpaceLevel::Enough))
    }

    async fn blocking<T: Send + 'static>(&self, f: impl FnOnce(&Self) -> T + Send + 'static) -> Option<T> {
        let space = self.clone();
        tokio::task::spawn_blocking(move || f(&space)).await.ok()
    }

    fn database_size(&self) -> u64 {
        std::fs::metadata(&self.database).map_or(0, |metadata| metadata.len())
    }

    fn room(&self, dir: &Path) -> Option<Room> {
        (self.probe)(dir)
            .inspect_err(|error| tracing::warn!(dir = %dir.display(), %error, "cannot tell how much space is free"))
            .ok()
    }

    /// Whether `bytes` more of originals leave the reserves alone.
    fn fits(&self, bytes: u64) -> bool {
        let fits = |volume: Option<Volume>, bytes: u64| {
            volume.is_none_or(|volume| volume.room.free >= volume.reserve.saturating_add(bytes))
        };
        fits(self.originals(), bytes) && fits(self.database(), 0)
    }

    /// The volume with the database.
    fn database(&self) -> Option<Volume> {
        let device = device(&self.data_dir);
        Some(Volume {
            database: true,
            originals: self.originals.is_none() || is_same(device, self.originals_disk().map(|disk| disk.device)),
            derived: is_same(device, self::device(&self.derived_dir)),
            room: self.room(&self.data_dir)?,
            reserve: RESERVE.saturating_add(self.database_size()),
        })
    }

    fn originals_disk(&self) -> Option<Disk> {
        self.originals.as_ref().and_then(Reach::disk)
    }

    /// The volume with the originals; none while they are out of reach.
    fn originals(&self) -> Option<Volume> {
        if self.originals.is_none() {
            return self.database();
        }
        let disk = self.originals_disk()?;
        if is_same(Some(disk.device), device(&self.data_dir)) {
            return self.database();
        }
        let derived = is_same(Some(disk.device), device(&self.derived_dir));
        Some(Volume { database: false, originals: true, derived, room: disk.room, reserve: RESERVE })
    }

    fn derived(&self) -> Option<Volume> {
        let device = device(&self.derived_dir);
        if is_same(device, self::device(&self.data_dir)) {
            return self.database();
        }
        if is_same(device, self.originals_disk().map(|disk| disk.device)) {
            return self.originals();
        }
        let room = self.room(&self.derived_dir)?;
        Some(Volume { database: false, originals: false, derived: true, room, reserve: RESERVE })
    }

    fn all(&self) -> Vec<Volume> {
        let mut volumes: Vec<Volume> = self.originals().into_iter().collect();
        volumes.extend(self.database().filter(|volume| !volume.originals));
        volumes.extend(self.derived().filter(|volume| !volume.originals && !volume.database));
        volumes
    }
}

fn device(dir: &Path) -> Option<u64> {
    std::fs::metadata(dir).map(|metadata| metadata.dev()).ok()
}

fn is_same(a: Option<u64>, b: Option<u64>) -> bool {
    a.is_some() && a == b
}

fn statvfs(dir: &Path) -> io::Result<Room> {
    let stat = rustix::fs::statvfs(dir)?;
    Ok(Room { total: stat.f_blocks.saturating_mul(stat.f_frsize), free: stat.f_bavail.saturating_mul(stat.f_frsize) })
}

/// Whether `cause`, or what caused it, is a full disk or quota.
pub fn ran_out(cause: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(cause);
    while let Some(error) = next {
        if let Some(error) = error.downcast_ref::<io::Error>() {
            if matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) {
                return true;
            }
            // An `io::Error` made from another error does not name that one as its source.
            if error.get_ref().is_some_and(|inner| ran_out(inner)) {
                return true;
            }
        }
        if let Some(error) = error.downcast_ref::<rusqlite::Error>()
            && error.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull)
        {
            return true;
        }
        next = error.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;

    use elea_protocol::SpaceLevel;

    use super::{GIB, Room, Space, Volume, ran_out};
    use crate::error::Error;
    use crate::store;

    fn volume(total: u64, free: u64) -> Volume {
        Volume { database: true, originals: true, derived: true, room: Room { total, free }, reserve: 3 * GIB }
    }

    #[test]
    fn what_can_wait_stops_first() {
        let level = |free| volume(1000 * GIB, free).level();

        assert_eq!(level(53 * GIB), SpaceLevel::Enough);
        assert_eq!(level(53 * GIB - 1), SpaceLevel::Low);
        assert_eq!(level(6 * GIB), SpaceLevel::Low);
        assert_eq!(level(6 * GIB - 1), SpaceLevel::DerivedWaits);
        assert_eq!(level(3 * GIB), SpaceLevel::DerivedWaits);
        assert_eq!(level(3 * GIB - 1), SpaceLevel::Full);
        assert_eq!(level(0), SpaceLevel::Full);
    }

    #[test]
    fn low_is_a_share_of_the_volume_within_bounds() {
        assert_eq!(volume(16 * GIB, 0).low_below(), 8 * GIB);
        assert_eq!(volume(400 * GIB, 0).low_below(), 23 * GIB);
        assert_eq!(volume(20_000 * GIB, 0).low_below(), 53 * GIB);
    }

    #[test]
    fn a_volume_of_derived_files_alone_never_refuses_uploads() {
        let derived = Volume { database: false, originals: false, ..volume(1000 * GIB, 0) };
        assert_eq!(derived.level(), SpaceLevel::DerivedWaits);
    }

    /// Both directories on one file system with `free` bytes left and a database of 1000 bytes.
    fn space(dir: &tempfile::TempDir, free: u64) -> Space {
        let (data, derived) = (dir.path().join("data"), dir.path().join("derived"));
        for dir in [&data, &derived] {
            std::fs::create_dir_all(dir).expect("directory");
        }
        let database = data.join("elea.sqlite");
        std::fs::write(&database, [0; 1000]).expect("database");
        Space::with_probe(data, derived, database, move |_| Ok(Room { total: 100 * GIB, free }))
    }

    #[tokio::test]
    async fn an_upload_may_use_everything_but_the_reserve() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let space = space(&dir, 3 * GIB);

        assert!(space.check_upload(GIB - 1000).await.is_ok(), "the reserve grows with the database");
        assert!(matches!(space.check_upload(GIB - 999).await, Err(Error::InsufficientStorage)));
        assert!(matches!(space.check_upload(u64::MAX).await, Err(Error::InsufficientStorage)));
        assert!(!space.fits_derived(0).await, "while derived files wait already");
        assert!(space.fits_snapshot());
        assert_eq!(space.volumes().await.len(), 1);
    }

    #[tokio::test]
    async fn files_for_guests_stop_when_space_gets_low_and_take_a_share_of_the_volume() {
        let dir = tempfile::tempdir().expect("temporary directory");
        // It is low below 2 GiB, 1000 bytes and another 5 GiB.
        let space = space(&dir, 8 * GIB);

        assert!(space.check_guest_copy(GIB - 1000).await.is_ok());
        assert!(matches!(space.check_guest_copy(GIB - 999).await, Err(Error::InsufficientStorage)));
        assert_eq!(space.most_bare().await, 10 * GIB);
        let of = |total| {
            let path = || dir.path().to_owned();
            Space::with_probe(path(), path(), path(), move |_| Ok(Room { total, free: total }))
        };
        assert_eq!(of(20 * GIB).most_bare().await, 2 * GIB);
        assert_eq!(of(4000 * GIB).most_bare().await, 10 * GIB);
    }

    #[tokio::test]
    async fn a_volume_that_cannot_be_asked_stops_nothing() {
        let missing = || PathBuf::from("/nonexistent");
        let space = Space::with_probe(missing(), missing(), missing(), |_| Err(io::Error::other("no answer")));

        assert!(space.check_upload(u64::MAX).await.is_ok());
        assert!(space.fits_derived(u64::MAX).await);
        assert!(space.check_guest_copy(u64::MAX).await.is_ok());
        assert_eq!(space.most_bare().await, 10 * GIB);
        assert!(space.fits_snapshot());
        assert_eq!(space.volumes().await, []);
        assert_eq!(space.levels().await, (SpaceLevel::Enough, SpaceLevel::Enough));
    }

    #[tokio::test]
    async fn asks_the_file_system() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = || dir.path().to_owned();
        let volumes = Space::new(path(), path(), path().join("elea.sqlite")).volumes().await;

        let [volume] = volumes[..] else { panic!("both directories are on one volume: {volumes:?}") };
        assert!(volume.database && volume.originals && volume.derived);
        assert!(volume.room.total > 0 && volume.room.free <= volume.room.total);
    }

    #[test]
    fn tells_a_full_disk_from_other_failures() {
        let full = || io::Error::from(io::ErrorKind::StorageFull);
        let sqlite = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(13), None);

        assert!(ran_out(&full()));
        assert!(ran_out(&io::Error::from(io::ErrorKind::QuotaExceeded)));
        assert!(ran_out(&io::Error::other(full())));
        assert!(ran_out(&store::Error::from(sqlite)));
        assert!(ran_out(&store::Error::Io(full())));
        assert!(!ran_out(&io::Error::from(io::ErrorKind::NotFound)));
        assert!(matches!(Error::internal(full()), Error::InsufficientStorage));
        assert!(matches!(Error::internal("something else"), Error::Internal(_)));
    }
}
