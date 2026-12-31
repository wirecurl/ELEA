//! What an arrived photo or video gets besides its bytes: its albums, and what Google says about it where Elea does
//! not know better.
//!
//! The file itself wins over Google about when and where it was taken, as long as what it says is sound. A value the
//! user set is never touched, and what an import filled once is not filled again, so that something the user cleared
//! since stays cleared.

use elea_media::{Gps, local_time_at};
use elea_protocol::ImportReason;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};
use rusqlite::Connection;
use uuid::Uuid;

use super::matching;
use super::sidecar::Facts;
use crate::captions;
use crate::db;
use crate::db::corrections::{self, Moment};
use crate::db::import_entries::{Entry, Outcome};
use crate::db::imported::{self, Field};
use crate::error::Error;
use crate::ingest::Ingested;
use crate::jobs::{self, Job, Priority};

const DAY: i64 = 24 * 60 * 60;

/// For whom an import brings files, and whether into albums.
#[derive(Debug, Clone, Copy)]
pub struct Bringing {
    pub import: Uuid,
    pub user: Uuid,
    pub albums: bool,
    /// Whether what Google has in its archive goes into that of Elea.
    pub archived: bool,
    /// Whether the server does so by itself, which leaves what is there as it is.
    pub automatic: bool,
}

impl Bringing {
    /// Records that the file is in `asset`, puts that into the album of the file's folder and fills in what it lacks.
    pub fn arrived(self, conn: &Connection, entry: &Entry, asset: Uuid, outcome: Outcome) -> Result<(), Error> {
        if self.automatic && outcome == Outcome::Present {
            return Ok(db::import_entries::end(conn, entry.id, outcome, None, Some(asset))?);
        }
        let now = db::now();
        let mut remark = None;
        // The parts of a photo are described by the same words as the photo.
        if let (Some(facts), None) = (&entry.facts, entry.part_of) {
            remark = fill(conn, self.user, asset, facts, outcome == Outcome::Created, now)?.remark;
        }
        if self.albums {
            self.add_to_album(conn, &entry.directory, asset, now)?;
        }
        Ok(db::import_entries::end(conn, entry.id, outcome, remark, Some(asset))?)
    }

    /// Records that the `.xmp` file is with the photo or video it is for, and whether that was news for one from before.
    pub fn told(self, conn: &Connection, entry: &Entry, placed: Ingested, outcome: Outcome) -> Result<(), Error> {
        let remark = placed.told.caption_cut.then_some(ImportReason::CaptionCut);
        db::import_entries::end(conn, entry.id, outcome, remark, Some(placed.asset))?;
        if placed.told.news {
            db::import_entries::record_told(conn, self.import, entry.id, placed.asset)?;
        }
        Ok(())
    }

    /// Fills in what a photo or video from an earlier import lacks of what `description` says. One that this user no
    /// longer sees, or that is in the trash, stays as it is.
    pub fn described(self, conn: &Connection, asset: Uuid, description: i64) -> Result<(), Error> {
        let mut facts = db::import_entries::description(conn, description)?;
        if facts.trashed || facts.locked {
            // It would have stayed out. In Elea it is the user who decides.
            return Ok(());
        }
        facts.archived &= self.archived;
        let was_brought = db::import_entries::brought(conn, self.user, asset)?;
        let filled = fill(conn, self.user, asset, &facts, was_brought, db::now())?;
        if filled.news || filled.remark.is_some() {
            db::import_entries::record_described(conn, description, asset, filled.news, filled.remark)?;
        }
        Ok(())
    }

    /// Puts a photo or video from an earlier import into the album its folder became, unless it was there before.
    pub fn joins_album(self, conn: &Connection, directory: &str, asset: Uuid) -> Result<(), Error> {
        if matching::is_there(conn, self.user, asset)? {
            self.add_to_album(conn, directory, asset, db::now())?;
        }
        Ok(())
    }

    fn add_to_album(self, conn: &Connection, directory: &str, asset: Uuid, now: i64) -> Result<(), Error> {
        let Some(folder) = imported::album_of(conn, self.import, directory)? else {
            return Ok(());
        };
        let album = match folder.album {
            // The user deleted it while the import went on.
            Some(album) if db::albums::name(conn, album)?.is_none() => return Ok(()),
            Some(album) => album,
            None => {
                let before = imported::album(conn, self.user, directory, &folder.title)?;
                let album = before.unwrap_or_else(Uuid::now_v7);
                if before.is_none() {
                    db::albums::create(conn, self.user, album, &folder.title, now)?;
                    imported::record_album(conn, self.user, directory, &folder.title, album)?;
                }
                imported::set_album(conn, self.import, directory, album, before.is_none())?;
                album
            }
        };
        if imported::take_into_album(conn, album, asset)? {
            db::albums::add(conn, self.user, None, album, &[asset], now)?;
        }
        Ok(())
    }
}

/// What [`fill`] did.
#[derive(Debug, Clone, Copy, Default)]
struct Filled {
    /// Whether the asset has something it did not have.
    news: bool,
    /// What the user should know about it.
    remark: Option<ImportReason>,
}

/// Fills what `asset` lacks from `facts`.
fn fill(conn: &Connection, user: Uuid, asset: Uuid, facts: &Facts, is_new: bool, now: i64) -> Result<Filled, Error> {
    if !matching::is_there(conn, user, asset)? {
        return Ok(Filled::default());
    }
    let filled = imported::filled(conn, asset)?;
    let has = imported::values(conn, asset)?;
    let open = |field: Field| !filled.contains(&field);
    let (mut remark, mut news) = (None, false);
    let mut fill = |field: Field| {
        news = true;
        imported::fill(conn, asset, field)
    };
    if facts.favourite && !has.favourite && open(Field::Favourite) {
        db::assets::set_favourite(conn, &[asset], true)?;
        fill(Field::Favourite)?;
    }
    if facts.archived && is_new && open(Field::Archived) {
        db::assets::set_archived(conn, &[asset], true)?;
        fill(Field::Archived)?;
    }
    if let Some(caption) = facts.caption.as_deref()
        && has.caption.is_none()
        && !has.fixed.caption
        && open(Field::Caption)
    {
        let (caption, is_cut) = captions::fitting(caption);
        if !caption.is_empty() {
            db::assets::set_caption(conn, asset, Some(&caption))?;
            fill(Field::Caption)?;
            remark = is_cut.then_some(ImportReason::CaptionCut);
        }
    }
    if let Some(position) = facts.position
        && has.position.is_none()
        && !has.fixed.position
        && open(Field::Location)
    {
        corrections::fill_location(conn, asset, position.latitude, position.longitude, position.altitude)?;
        fill(Field::Location)?;
        jobs::enqueue(conn, &Job::FindPlaces, Priority::Backlog)?;
    }
    if let Some(taken_at) = facts.taken_at.and_then(|seconds| Timestamp::from_second(seconds).ok())
        && !has.fixed.captured
        && open(Field::Capture)
    {
        let position =
            has.position.map(|at| (at.latitude, at.longitude)).or(facts.position.map(|at| (at.latitude, at.longitude)));
        let moment = moment_of(taken_at, position);
        match has.captured {
            Some(captured) if is_sound(captured, moment.local, now) => {
                if is_new && captured.abs_diff(moment.local) > DAY.unsigned_abs() {
                    remark = remark.or(Some(ImportReason::DateDiffers));
                }
            }
            _ => {
                if corrections::fill_capture(conn, asset, moment, now)? {
                    fill(Field::Capture)?;
                }
            }
        }
    }
    Ok(Filled { news, remark })
}

/// What the clocks showed at `taken_at`: where the photo was taken when that is known, else where the server is.
fn moment_of(taken_at: Timestamp, position: Option<(f64, f64)>) -> Moment {
    let there = position
        .and_then(|(latitude, longitude)| local_time_at(taken_at, &Gps { latitude, longitude, altitude: None }))
        .map(|time| (time.local, time.offset));
    let (local, offset) = there.unwrap_or_else(|| {
        let offset = TimeZone::system().to_offset(taken_at);
        (offset.to_datetime(taken_at), Some(offset))
    });
    Moment { local: seconds(local), nanos: 0, offset: offset.map(Offset::seconds) }
}

fn seconds(local: DateTime) -> i64 {
    Offset::UTC.to_timestamp(local).map_or(0, Timestamp::as_second)
}

/// Whether a file's own capture time can be believed, given Google's. A clock that was never set starts at midnight
/// of a first of January, and a photo is not taken tomorrow.
fn is_sound(captured: i64, google: i64, now: i64) -> bool {
    let Ok(local) = Timestamp::from_second(captured).map(|captured| Offset::UTC.to_datetime(captured)) else {
        return false;
    };
    let reset =
        local.month() == 1 && local.day() == 1 && (local.hour() == 0 || matches!(local.year(), 1904 | 1970 | 1980));
    corrections::plausible(captured, now) && !(reset && captured.abs_diff(google) > DAY.unsigned_abs())
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::{is_sound, moment_of};

    fn at(text: &str) -> i64 {
        text.parse::<Timestamp>().expect("a time").as_second()
    }

    #[test]
    fn a_camera_whose_clock_was_never_set_is_not_believed() {
        let (google, now) = (at("2019-07-01T12:00:00Z"), at("2026-01-01T12:00:00Z"));
        assert!(is_sound(at("2019-07-01T14:00:00Z"), google, now));
        assert!(is_sound(at("2009-03-01T00:00:00Z"), google, now), "another day, but a real one");
        for wrong in ["1970-01-01T00:00:00Z", "1980-01-01T03:12:00Z", "2008-01-01T00:01:00Z", "2031-01-05T08:00:00Z"] {
            assert!(!is_sound(at(wrong), google, now), "{wrong}");
        }
        assert!(is_sound(at("2019-01-01T00:10:00Z"), at("2018-12-31T23:10:00Z"), now), "New Year's Eve");
    }

    #[test]
    fn a_moment_is_told_in_the_time_of_its_place() {
        let moment =
            moment_of(Timestamp::from_second(at("2019-07-01T22:30:00Z")).expect("a time"), Some((52.52, 13.4)));
        assert_eq!((moment.local, moment.offset), (at("2019-07-02T00:30:00Z"), Some(7200)));

        // Without a place it is the server's.
        let taken_at = Timestamp::from_second(at("2019-07-01T22:30:00Z")).expect("a time");
        let offset = jiff::tz::TimeZone::system().to_offset(taken_at).seconds();
        let moment = moment_of(taken_at, None);
        assert_eq!((moment.local, moment.offset), (taken_at.as_second() + i64::from(offset), Some(offset)));
    }
}
