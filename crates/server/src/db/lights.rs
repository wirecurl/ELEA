//! How the pictures of photos come from the sensor data of their RAWs.

use elea_media::{Origin, RawProcess, Refusal};
use elea_protocol::{PhotoEdit, RAW_PROCESS};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::{display_source, sha256};
use super::{unknown, uuid};
use crate::storage::Sha256;

/// How a picture comes from sensor data, or why it does not.
pub type Known = Result<Origin, Refusal>;

/// A picture and the RAW it was made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub raw: Sha256,
    pub picture: Sha256,
    /// How `picture` is developed if it is a RAW, too.
    pub process: RawProcess,
}

/// The RAW behind the picture of a photo, if it has one.
pub fn raw(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Sha256>> {
    conn.query_row(
        "SELECT blob_sha256 FROM resources WHERE asset_id = ?1 AND camera_raw = 1 AND metadata IS NOT NULL \
         AND role IN ('photo', 'alternate_photo') ORDER BY role = 'photo' DESC, id LIMIT 1",
        [asset.to_string()],
        |row| sha256(row, 0),
    )
    .optional()
}

/// The RAW whose sensor data `edit` starts from, if it does.
pub fn behind(conn: &Connection, asset: Uuid, edit: &PhotoEdit) -> rusqlite::Result<Option<Sha256>> {
    if edit.raw.is_some() { raw(conn, asset) } else { Ok(None) }
}

/// Whether an edit of the photo can start from sensor data, as far as is known.
pub fn may_be_had(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    let (Some(raw), Some(picture)) = (raw(conn, asset)?, display_source(conn, asset)?) else { return Ok(false) };
    let pair = Pair { raw, picture: picture.sha256, process: picture.raw };
    Ok(!matches!(origin(conn, pair, RAW_PROCESS)?, Some(Err(_))))
}

/// The photos that show the picture and have the RAW.
pub fn photos(conn: &Connection, Pair { raw, picture, process }: Pair) -> rusqlite::Result<Vec<Uuid>> {
    let assets: Vec<Uuid> = conn
        .prepare("SELECT DISTINCT asset_id FROM resources WHERE blob_sha256 = ?1")?
        .query_map([raw.to_string()], |row| uuid(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut found = Vec::new();
    for asset in assets {
        if self::raw(conn, asset)? == Some(raw)
            && display_source(conn, asset)?.is_some_and(|source| source.sha256 == picture && source.raw == process)
        {
            found.push(asset);
        }
    }
    Ok(found)
}

/// What is known of how the picture comes from the data of the RAW, for edits whose `raw` is `start`.
pub fn origin(conn: &Connection, Pair { raw, picture, process }: Pair, start: u8) -> rusqlite::Result<Option<Known>> {
    conn.query_row(
        "SELECT origin, refusal FROM light_origins WHERE raw_sha256 = ?1 AND picture_sha256 = ?2 \
         AND raw_process = ?3 AND process = ?4",
        (raw.to_string(), picture.to_string(), super::raws::number(process), start),
        |row| {
            let Some(origin) = row.get::<_, Option<String>>(0)? else {
                let refusal: String = row.get(1)?;
                let refusal =
                    REFUSALS.into_iter().find(|(_, name)| *name == refusal).ok_or_else(|| unknown(1, &refusal));
                return refusal.map(|(refusal, _)| Err(refusal));
            };
            let origin = serde_json::from_str(&origin);
            origin.map(Ok).map_err(|error| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, error.into()))
        },
    )
    .optional()
}

/// Keeps what was found, unless something was before, and returns what stands.
pub fn keep(conn: &Connection, pair: Pair, start: u8, found: Known) -> rusqlite::Result<Known> {
    let Pair { raw, picture, process } = pair;
    let origin = found.as_ref().ok().map(serde_json::to_string).transpose();
    let origin = origin.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    let refusal = found.as_ref().err().and_then(|refusal| REFUSALS.into_iter().find(|(known, _)| known == refusal));
    // The files may be gone by now.
    conn.execute(
        "INSERT INTO light_origins (raw_sha256, picture_sha256, raw_process, process, origin, refusal) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6 \
         WHERE EXISTS (SELECT 1 FROM blobs WHERE sha256 = ?1) AND EXISTS (SELECT 1 FROM blobs WHERE sha256 = ?2) \
         ON CONFLICT DO NOTHING",
        (
            raw.to_string(),
            picture.to_string(),
            super::raws::number(process),
            start,
            origin,
            refusal.map(|(_, name)| name),
        ),
    )?;
    Ok(self::origin(conn, pair, start)?.unwrap_or(found))
}

const REFUSALS: [(Refusal, &str); 4] = [
    (Refusal::Unsupported, "unsupported"),
    (Refusal::Damaged, "damaged"),
    (Refusal::TooLarge, "too_large"),
    (Refusal::Unlike, "unlike"),
];
