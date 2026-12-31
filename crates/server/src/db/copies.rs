//! What a copy to pass on may tell of an asset.

use elea_media::Credit;
use elea_protocol::{Coordinates, UncopiedAsset};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::location_of;
use super::sight::join_seen_by;

#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// The wall-clock time where it was taken, and the UTC offset when known.
    pub taken: Option<(DateTime, Option<Offset>)>,
    pub position: Option<Coordinates>,
    pub credit: Credit,
}

/// As the library has it by now, corrected or not; `None` for an asset whose file did not arrive.
pub fn known(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Known>> {
    conn.query_row(
        "SELECT a.captured_local, a.captured_nanos, a.captured_offset, a.latitude, a.longitude, a.altitude, \
           a.location_fixed, p.metadata \
         FROM assets a JOIN resources p ON p.id = a.primary_resource_id WHERE a.id = ?1",
        [asset.to_string()],
        |row| {
            let time = row.get::<_, Option<i64>>(0)?.zip(row.get::<_, Option<i32>>(1)?);
            let offset = row.get::<_, Option<i32>>(2)?.and_then(|seconds| Offset::from_seconds(seconds).ok());
            let time = time.and_then(|(seconds, nanos)| Timestamp::new(seconds, nanos).ok());
            let metadata: Option<String> = row.get(7)?;
            let raw = metadata.and_then(|metadata| serde_json::from_str(&metadata).ok()).unwrap_or_default();
            let in_file = elea_media::parse(&raw).ok().and_then(|parsed| parsed.gps).map(|gps| Coordinates {
                latitude: gps.latitude,
                longitude: gps.longitude,
                altitude: gps.altitude,
            });
            Ok(Known {
                taken: time.map(|time| (Offset::UTC.to_datetime(time), offset)),
                position: location_of(row, 3, in_file)?,
                credit: Credit::of(&raw),
            })
        },
    )
    .optional()
}

/// How an asset is told that has no copy; `None` unless `user` sees it.
pub fn uncopied(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<Option<UncopiedAsset>> {
    conn.query_row(
        concat!(
            "SELECT p.original_filename, a.trashed_at IS NOT NULL FROM assets a ",
            join_seen_by!("a", "?2"),
            " JOIN resources p ON p.id = a.primary_resource_id WHERE a.id = ?1",
        ),
        (asset.to_string(), user.to_string()),
        |row| Ok(UncopiedAsset { id: asset, name: row.get(0)?, trashed: row.get(1)? }),
    )
    .optional()
}
