//! The places assets were taken at. A job looks each asset up in the geocoding dataset while `place_checked` is 0,
//! which a new primary resource, a corrected location or another dataset sets again.

use elea_protocol::Coordinates;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::{next_seq, uuid};
use crate::geocoding::Place;

/// An asset whose place is to be looked up, with the columns its position follows from.
#[derive(Debug, Clone, PartialEq)]
pub struct Unchecked {
    pub asset: Uuid,
    primary: Option<String>,
    /// The columns `latitude`, `longitude` and `location_fixed`.
    stored: (Option<f64>, Option<f64>, bool),
    /// Where the asset was taken, as the API shows it.
    pub location: Option<Coordinates>,
}

/// After another dataset than the one the places were looked up in, marks every asset to be looked up again.
pub fn use_dataset(conn: &Connection, version: &str) -> rusqlite::Result<()> {
    let current: Option<String> = conn.query_row("SELECT version FROM place_dataset", [], |row| row.get(0))?;
    if current.as_deref() != Some(version) {
        conn.execute("UPDATE assets SET place_checked = 0 WHERE place_checked = 1", [])?;
        conn.execute("UPDATE place_dataset SET version = ?1", [version])?;
    }
    Ok(())
}

/// Up to `limit` assets whose place is to be looked up, the newest first.
pub fn unchecked(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Unchecked>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.primary_resource_id, a.latitude, a.longitude, a.altitude, a.location_fixed, \
           p.metadata FROM assets a \
         LEFT JOIN resources p ON p.id = a.primary_resource_id \
         WHERE a.place_checked = 0 ORDER BY a.id DESC LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            let (_, in_file) = super::assets::camera_and_location(row.get(6)?);
            Ok(Unchecked {
                asset: uuid(row, 0)?,
                primary: row.get(1)?,
                stored: (row.get(2)?, row.get(3)?, row.get(5)?),
                location: super::assets::location_of(row, 2, in_file)?,
            })
        })?
        .collect()
}

/// Records the place of an asset as looked up, unless its position may have changed since it was read; then it
/// stays to be looked up. A changed place, or a place whose names changed, changes the assets at `seq` for sync.
pub fn record(conn: &Connection, checked: &Unchecked, place: Option<&Place>, seq: &mut Seq) -> rusqlite::Result<()> {
    let id = match place {
        Some(place) => {
            store(conn, place, seq)?;
            Some(place.id)
        }
        None => None,
    };
    let (latitude, longitude, fixed) = checked.stored;
    let current: Option<Option<u32>> = conn
        .query_row(
            "SELECT place_id FROM assets WHERE id = ?1 AND place_checked = 0 \
             AND primary_resource_id IS ?2 AND latitude IS ?3 AND longitude IS ?4 \
             AND location_fixed = ?5",
            (checked.asset.to_string(), &checked.primary, latitude, longitude, fixed),
            |row| row.get(0),
        )
        .optional()?;
    match current {
        None => {}
        Some(current) if current == id => {
            conn.execute("UPDATE assets SET place_checked = 1 WHERE id = ?1", [checked.asset.to_string()])?;
        }
        Some(_) => {
            conn.execute(
                "UPDATE assets SET place_id = ?1, place_checked = 1, seq = ?2 WHERE id = ?3",
                (id, seq.get(conn)?, checked.asset.to_string()),
            )?;
        }
    }
    Ok(())
}

/// Keeps the dataset's names of a place; when they changed, its assets change for sync.
fn store(conn: &Connection, place: &Place, seq: &mut Seq) -> rusqlite::Result<()> {
    let values = (place.city, place.region, place.country, place.latitude, place.longitude);
    let stored: Option<(String, Option<String>, String, f64, f64)> = conn
        .query_row("SELECT city, region, country, latitude, longitude FROM places WHERE id = ?1", [place.id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?))
        })
        .optional()?;
    match stored {
        None => {
            conn.execute(
                "INSERT INTO places (id, city, region, country, latitude, longitude) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (place.id, values.0, values.1, values.2, values.3, values.4),
            )?;
        }
        Some((city, region, country, latitude, longitude))
            if (city.as_str(), region.as_deref(), country.as_str(), latitude, longitude) == values => {}
        Some(_) => {
            conn.execute(
                "UPDATE places SET city = ?2, region = ?3, country = ?4, latitude = ?5, longitude = ?6 WHERE id = ?1",
                (place.id, values.0, values.1, values.2, values.3, values.4),
            )?;
            conn.execute("UPDATE assets SET seq = ?1 WHERE place_id = ?2", (seq.get(conn)?, place.id))?;
        }
    }
    Ok(())
}

/// Removes the places no asset refers to any more.
pub fn forget_unused(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM places WHERE id NOT IN (SELECT place_id FROM assets WHERE place_id IS NOT NULL)", [])?;
    Ok(())
}

/// One sequence number for every row a transaction changes, taken when the first one does.
#[derive(Debug, Default)]
pub struct Seq(Option<i64>);

impl Seq {
    fn get(&mut self, conn: &Connection) -> rusqlite::Result<i64> {
        if let Some(seq) = self.0 {
            return Ok(seq);
        }
        let seq = next_seq(conn)?;
        self.0 = Some(seq);
        Ok(seq)
    }
}
