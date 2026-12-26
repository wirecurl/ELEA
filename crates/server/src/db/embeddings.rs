//! The search embeddings of assets, made from their thumbnails, stored as little-endian f16.

use std::collections::HashMap;

use elea_media::MediaKind;
use half::f16;
use rusqlite::types::Type;
use rusqlite::{Connection, Row, named_params};
use uuid::Uuid;

use super::uuid;

/// What a search filters an asset by, as the search index keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facets {
    pub library: Uuid,
    pub kind: MediaKind,
    pub favourite: bool,
    pub archived: bool,
    /// Neither in the trash nor waiting for its primary resource.
    pub listed: bool,
    pub place: Option<u32>,
    /// When the timeline places it: its local capture time, else when it arrived.
    pub placed: i64,
}

/// What became of an asset since the index last looked.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// It is gone, or has no embedding of the model.
    Gone(Uuid),
    Embedded {
        asset: Uuid,
        facets: Facets,
        vector: Vec<f32>,
    },
}

const COLUMNS: &str = "a.id, a.library_id, a.kind, a.favourite, a.archived, \
    a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL, a.place_id, coalesce(a.captured_local, a.created_at), \
    e.vector";

/// Calls `each` for every asset that departed, changed or got an embedding of `model` after sequence number `seq`.
/// An asset may come more than once; the last call is the current state.
pub fn changes_since(conn: &Connection, model: &str, seq: i64, mut each: impl FnMut(Change)) -> rusqlite::Result<()> {
    let mut departures = conn.prepare("SELECT asset_id FROM asset_departures WHERE seq > ?1")?;
    for asset in departures.query_map([seq], |row| uuid(row, 0))? {
        each(Change::Gone(asset?));
    }
    for sql in [
        format!(
            "SELECT {COLUMNS} FROM assets a LEFT JOIN embeddings e ON e.asset_id = a.id AND e.model = :model \
             WHERE a.seq > :seq"
        ),
        format!(
            "SELECT {COLUMNS} FROM embeddings e JOIN assets a ON a.id = e.asset_id \
             WHERE e.seq > :seq AND e.model = :model"
        ),
    ] {
        let mut statement = conn.prepare(&sql)?;
        let mut rows = statement.query(named_params! { ":model": model, ":seq": seq })?;
        while let Some(row) = rows.next()? {
            each(change(row)?);
        }
    }
    Ok(())
}

fn change(row: &Row<'_>) -> rusqlite::Result<Change> {
    let asset = uuid(row, 0)?;
    let Some(bytes) = row.get::<_, Option<Vec<u8>>>(8)? else {
        return Ok(Change::Gone(asset));
    };
    let facets = Facets {
        library: uuid(row, 1)?,
        kind: super::assets::kind(row, 2)?,
        favourite: row.get(3)?,
        archived: row.get(4)?,
        listed: row.get(5)?,
        place: row.get(6)?,
        placed: row.get(7)?,
    };
    Ok(Change::Embedded { asset, facets, vector: decode(8, &bytes)? })
}

/// The embedding in a column, `None` for one the model could not make.
pub(super) fn vector(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Vec<f32>>> {
    row.get::<_, Option<Vec<u8>>>(index)?.map(|bytes| decode(index, &bytes)).transpose()
}

/// Up to `limit` assets with a thumbnail and no embedding of `model`, the newest first.
pub fn unembedded(conn: &Connection, model: &str, limit: u32) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(
        "SELECT a.id FROM assets a WHERE a.thumbhash IS NOT NULL AND a.primary_resource_id IS NOT NULL \
         AND NOT EXISTS (SELECT 1 FROM embeddings e WHERE e.asset_id = a.id AND e.model = ?1) \
         ORDER BY a.id DESC LIMIT ?2",
    )?;
    statement.query_map((model, limit), |row| uuid(row, 0))?.collect()
}

/// Stores the embedding of `asset`, or that `model` could not read its thumbnail, unless the asset is gone.
pub fn record(
    conn: &Connection,
    model: &str,
    asset: Uuid,
    vector: Option<&[f32]>,
    seq: i64,
    now: i64,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO embeddings (asset_id, model, vector, seq, created_at) \
         SELECT id, ?2, ?3, ?4, ?5 FROM assets WHERE id = ?1",
        (asset.to_string(), model, vector.map(encode), seq, now),
    )?;
    Ok(())
}

/// Forgets the embedding of `asset`, as when it is purged or shows another picture.
pub fn forget(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM embeddings WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// How many assets have been looked at by `model`, and how many there are to look at.
pub fn progress(conn: &Connection, model: &str) -> rusqlite::Result<(u64, u64)> {
    conn.query_row(
        "SELECT count(e.asset_id), count(*) FROM assets a \
         LEFT JOIN embeddings e ON e.asset_id = a.id AND e.model = ?1 WHERE a.primary_resource_id IS NOT NULL",
        [model],
        |row| Ok((super::unsigned(0, row.get(0)?)?, super::unsigned(1, row.get(1)?)?)),
    )
}

/// The embeddings of `model` among `assets`.
pub fn vectors(conn: &Connection, model: &str, assets: &[Uuid]) -> rusqlite::Result<HashMap<Uuid, Vec<f32>>> {
    let ids = serde_json::to_string(assets).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let mut statement = conn.prepare(
        "SELECT e.asset_id, e.vector FROM embeddings e JOIN json_each(?2) j ON j.value = e.asset_id \
         WHERE e.model = ?1 AND e.vector IS NOT NULL",
    )?;
    statement.query_map((model, ids), |row| Ok((uuid(row, 0)?, decode(1, &row.get::<_, Vec<u8>>(1)?)?)))?.collect()
}

fn encode(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|&value| f16::from_f32(value).to_le_bytes()).collect()
}

fn decode(index: usize, bytes: &[u8]) -> rusqlite::Result<Vec<f32>> {
    let (pairs, []) = bytes.as_chunks::<2>() else {
        return Err(rusqlite::Error::FromSqlConversionFailure(index, Type::Blob, "an odd number of bytes".into()));
    };
    Ok(pairs.iter().map(|&pair| f16::from_le_bytes(pair).to_f32()).collect())
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn vectors_round_trip_through_f16() {
        let vector = [0.0, 1.0, -0.5, 0.123_456, 1e-8];
        let decoded = decode(0, &encode(&vector)).expect("decoded");
        assert_eq!(encode(&vector).len(), 10);
        for (original, decoded) in vector.iter().zip(&decoded) {
            assert!((original - decoded).abs() < 1e-3, "{original} became {decoded}");
        }
        assert!(decode(0, &[1, 2, 3]).is_err());
    }
}
