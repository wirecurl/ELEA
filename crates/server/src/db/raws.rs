//! How the RAWs of photos are developed. The number is kept with the asset, so whatever is made of a photo starts from
//! one and the same picture, which an edit stays on for good.

use elea_media::RawProcess;
use rusqlite::{Connection, Row};
use uuid::Uuid;

/// The column that [`process`] reads, of the resource `r` of the asset `a`. What is no RAW has nothing to develop.
macro_rules! raw_process {
    () => {
        "iif(r.camera_raw = 1, a.raw_process, 1)"
    };
}
pub(super) use raw_process;

pub(super) fn process(row: &Row<'_>, index: usize) -> rusqlite::Result<RawProcess> {
    match row.get(index)? {
        1 => Ok(RawProcess::Plain),
        2 => Ok(RawProcess::Camera),
        other => Err(rusqlite::Error::IntegralValueOutOfRange(index, other)),
    }
}

/// Records that the RAW of a photo stays plain, as it has no small JPEG or the decoder does not know its camera. A later
/// one that does would change the picture an edit was made on.
pub fn stays_plain(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE assets SET raw_process = 1 WHERE id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Has the RAW of `kept` developed as that of `other`, whose edits it takes over. Returns whether that is another way.
pub(super) fn take_over(conn: &Connection, kept: Uuid, other: Uuid) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE assets SET raw_process = o.raw_process FROM (SELECT raw_process FROM assets WHERE id = ?2) AS o \
         WHERE id = ?1 AND assets.raw_process <> o.raw_process",
        (kept.to_string(), other.to_string()),
    )?;
    Ok(changed > 0)
}
