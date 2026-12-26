//! How far looking at what a search goes by is, in the libraries somebody sees.

use elea_protocol::ReadSoFar;
use rusqlite::{Connection, named_params};

use super::timeline::Libraries;
use super::unsigned;

/// The photos and videos `model` has embedded, and those it can.
pub fn pictures(conn: &Connection, libraries: Libraries, model: &str) -> rusqlite::Result<ReadSoFar> {
    so_far(conn, libraries, "embeddings", model, "true")
}

/// The photos whose text `model` has read, and those it can.
pub fn texts(conn: &Connection, libraries: Libraries, model: &str) -> rusqlite::Result<ReadSoFar> {
    so_far(conn, libraries, "photo_texts", model, "a.kind = 'image'")
}

/// The photos `rule` has sorted by what they show, and those it can.
pub fn contents(conn: &Connection, libraries: Libraries, rule: &str) -> rusqlite::Result<ReadSoFar> {
    so_far(conn, libraries, "photo_contents", rule, "a.kind = 'image'")
}

/// The photos `reader` has looked for QR codes in, and those it can.
pub fn codes(conn: &Connection, libraries: Libraries, reader: &str) -> rusqlite::Result<ReadSoFar> {
    so_far(conn, libraries, "photo_codes", reader, "a.kind = 'image'")
}

/// What has no thumbnail and gets none any more is never read, so it does not count.
fn so_far(
    conn: &Connection,
    libraries: Libraries,
    table: &str,
    model: &str,
    condition: &str,
) -> rusqlite::Result<ReadSoFar> {
    let libraries = serde_json::to_string(&libraries.ids())
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    conn.query_row(
        &format!(
            "SELECT count(r.asset_id), count(*) FROM assets a \
             LEFT JOIN {table} r ON r.asset_id = a.id AND r.model = :model \
             WHERE a.library_id IN (SELECT value FROM json_each(:libraries)) AND {condition} \
               AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
               AND (r.asset_id IS NOT NULL OR a.thumbhash IS NOT NULL OR EXISTS ( \
                 SELECT 1 FROM jobs j WHERE j.kind = 'derive' AND j.payload = json_object('asset', a.id) \
                   AND j.state != 'failed'))"
        ),
        named_params! { ":model": model, ":libraries": libraries },
        |row| Ok(ReadSoFar { read: unsigned(0, row.get(0)?)?, total: unsigned(1, row.get(1)?)? }),
    )
}
