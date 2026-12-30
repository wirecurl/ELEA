//! How the RAWs of photos are developed. The number is kept with the asset, so whatever is made of a photo starts from
//! one and the same picture, which an edit stays on for good. Photos from before that nobody edited are drawn anew.

use elea_media::RawProcess;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::{SHOWN_FIRST, sha256};
use super::uuid;
use crate::storage::Sha256;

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
        2 => Ok(RawProcess::Developed),
        other => Err(rusqlite::Error::IntegralValueOutOfRange(index, other)),
    }
}

pub(super) fn number(process: RawProcess) -> u8 {
    match process {
        RawProcess::Plain => 1,
        RawProcess::Developed => 2,
    }
}

/// Records that the RAW of a photo stays plain, as it shows a JPEG of its own or the decoder does not know its camera.
/// A later one that does would change the picture an edit was made on.
pub fn stays_plain(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM raw_redraws WHERE asset_id = ?1", [asset.to_string()])?;
    conn.execute("UPDATE assets SET raw_process = 1 WHERE id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Has the RAW of `kept` developed as that of `other`, whose edits it takes over. Returns whether that is another way.
pub(super) fn take_over(conn: &Connection, kept: Uuid, other: Uuid) -> rusqlite::Result<bool> {
    conn.execute("DELETE FROM raw_redraws WHERE asset_id = ?1", [kept.to_string()])?;
    let changed = conn.execute(
        "UPDATE assets SET raw_process = o.raw_process FROM (SELECT raw_process FROM assets WHERE id = ?2) AS o \
         WHERE id = ?1 AND assets.raw_process <> o.raw_process",
        (kept.to_string(), other.to_string()),
    )?;
    Ok(changed > 0)
}

/// Has `copy` drawn anew as `asset` is to be.
pub(super) fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO raw_redraws (asset_id, state) \
         SELECT ?2, 'unknown' FROM raw_redraws WHERE asset_id = ?1 AND redrawn_at IS NULL",
        (asset.to_string(), copy.to_string()),
    )?;
    Ok(())
}

/// A photo from before, with the files and exiftool's JSON objects of its RAWs.
#[derive(Debug, Clone)]
pub struct Pending {
    pub asset: Uuid,
    pub raws: Vec<(Sha256, String)>,
}

/// The next `limit` photos to look at, the newest first; those with a file that could not be read come last.
pub fn pending(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Pending>> {
    let mut raws = conn.prepare(
        "SELECT blob_sha256, metadata FROM resources \
         WHERE asset_id = ?1 AND kind = 'image' AND camera_raw = 1 AND metadata IS NOT NULL",
    )?;
    conn.prepare("SELECT asset_id FROM raw_redraws WHERE state = 'unknown' ORDER BY attempts, asset_id DESC LIMIT ?1")?
        .query_map([limit], |row| uuid(row, 0))?
        .map(|asset| {
            let asset = asset?;
            let raws = raws
                .query_map([asset.to_string()], |row| Ok((sha256(row, 0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?;
            Ok(Pending { asset, raws })
        })
        .collect()
}

/// Records whether a RAW of a pending photo is developed at all and returns whether the pictures of the photo are to be
/// drawn anew. They are not where it shows another file; its RAW is developed in the new way from `now` on, in milliseconds.
pub fn settle(conn: &Connection, asset: Uuid, needs_developing: bool, now: i64) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    if !needs_developing {
        conn.execute("DELETE FROM raw_redraws WHERE asset_id = ?1 AND state = 'unknown'", [id])?;
        return Ok(false);
    }
    // Somebody may have edited it meanwhile.
    if conn.execute("UPDATE raw_redraws SET state = 'due' WHERE asset_id = ?1 AND state = 'unknown'", [&id])? == 0 {
        return Ok(false);
    }
    let shows_raw = conn
        .query_row(
            &format!(
                "SELECT r.camera_raw FROM assets a JOIN resources r ON r.asset_id = a.id \
                 WHERE a.id = ?1 AND r.metadata IS NOT NULL ORDER BY {SHOWN_FIRST} LIMIT 1"
            ),
            [&id],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if !shows_raw {
        redrawn(conn, asset, now)?;
    }
    Ok(shows_raw)
}

/// Puts a photo with a file that could not be read behind the others.
pub fn postpone(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE raw_redraws SET attempts = attempts + 1 WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Whether the photo is to be drawn anew.
pub fn is_due(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM raw_redraws WHERE asset_id = ?1 AND state = 'due')",
        [asset.to_string()],
        |row| row.get(0),
    )
}

/// Records that the photo was drawn anew at `now`, in milliseconds. Returns `false` when it has to be drawn as before
/// again, since somebody edited it meanwhile.
pub fn redrawn(conn: &Connection, asset: Uuid, now: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE raw_redraws SET state = 'redrawn', redrawn_at = ?2 WHERE asset_id = ?1 AND state = 'due'",
        (asset.to_string(), now),
    )?;
    if changed == 0 {
        return Ok(false);
    }
    conn.execute("UPDATE assets SET raw_process = 2 WHERE id = ?1", [asset.to_string()])?;
    Ok(true)
}

/// Settles with the first edit of a photo, made by `command`, which picture of its RAW it stays on. An edit may have waited
/// on a device since before the photo was drawn anew, which the id of the command tells. Returns whether the pictures of
/// the photo have to be made as before again.
pub fn edited(conn: &Connection, asset: Uuid, command: Uuid) -> rusqlite::Result<bool> {
    let redrawn_at: Option<i64> = conn
        .query_row("DELETE FROM raw_redraws WHERE asset_id = ?1 RETURNING redrawn_at", [asset.to_string()], |row| {
            row.get(0)
        })
        .optional()?
        .flatten();
    let is_older = redrawn_at.zip(made_at(command)).is_some_and(|(redrawn_at, made_at)| made_at < redrawn_at);
    if is_older {
        conn.execute("UPDATE assets SET raw_process = 1 WHERE id = ?1", [asset.to_string()])?;
    }
    Ok(is_older)
}

/// When a client made the id, in milliseconds, if that tells.
fn made_at(id: Uuid) -> Option<i64> {
    let (seconds, nanos) = id.get_timestamp()?.to_unix();
    i64::try_from(seconds).ok()?.checked_mul(1000)?.checked_add(i64::from(nanos / 1_000_000))
}
