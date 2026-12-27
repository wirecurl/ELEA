//! What guests send through links with [`LinkAccess::adds`], until the owner of the album decided about it. None of it
//! is in `assets`, and no function here but those for the owner tells of it.
//!
//! [`LinkAccess::adds`]: elea_protocol::LinkAccess::adds

use std::collections::HashSet;

use base64ct::{Base64, Encoding};
use elea_media::MediaKind;
use elea_protocol::{
    AssetKind, GuestAlbum, GuestBatch, GuestDuplicate, GuestFile, GuestFileFilter, GuestFilePage, GuestFileState,
    GuestNotice,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use time::PrimitiveDateTime;
use uuid::Uuid;

use super::album_links::Live;
use super::assets::{kind, optional_time, optional_unsigned, optional_uuid};
use super::resources::kind_name;
use super::{next_seq, time, unknown, unsigned, uuid};
use crate::error::Error;
use crate::storage::Sha256;

const DAY: i64 = 24 * 60 * 60;
/// How long files the owner did not decide about stay, from the last one of their batch.
pub const KEPT_DAYS: u16 = 60;
const KEPT: i64 = KEPT_DAYS as i64 * DAY;
/// How long before that the owner is told. Nothing goes earlier than this after they were.
const WARNING: i64 = 7 * DAY;
/// How long a refused file can be taken back.
const REFUSED_KEPT: i64 = 7 * DAY;
/// How long a file may take to go on arriving, and how long a guest may ask again about one that arrived.
pub const ARRIVAL: i64 = DAY;
/// Files that come this soon after the owner looked at the notice about the ones before raise no other.
const BURST: i64 = 60 * 60;
/// A file is looked into this often before the server gives it up.
const LOOKS: u32 = 3;

/// Files `f` that wait for a decision or are refused.
const HERE: &str = "f.state IN ('arrived', 'ready', 'unreadable')";

/// Whether the link of batch `b` lets guests add right now, `?2` being the time.
const OPEN: &str = "EXISTS (SELECT 1 FROM album_links l JOIN albums al ON al.id = l.album_id \
       JOIN users u ON u.id = al.user_id JOIN settings s ON s.id = 1 \
     WHERE l.id = b.link_id AND l.access <> 'view' AND (l.expires_at IS NULL OR l.expires_at > ?2) \
       AND u.disabled_at IS NULL AND s.guests_may_add)";

/// Begins a batch. `id` is random, for the guest alone.
pub fn create_batch(conn: &Connection, id: Uuid, link: &Live, guest_name: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO guest_batches (id, user_id, link_id, album_id, link_label, guest_name, created_at, counted_from) \
         SELECT ?1, ?2, id, album_id, label, ?4, ?5, ?5 FROM album_links WHERE id = ?3",
        (id.to_string(), link.owner.to_string(), link.id.to_string(), guest_name, now),
    )?;
    Ok(())
}

/// How many batches came through the link.
pub fn batch_count(conn: &Connection, link: Uuid) -> rusqlite::Result<u32> {
    conn.query_row("SELECT count(*) FROM guest_batches WHERE link_id = ?1", [link.to_string()], |row| row.get(0))
}

pub fn is_of_link(conn: &Connection, link: Uuid, batch: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM guest_batches WHERE id = ?1 AND link_id = ?2)",
        (batch.to_string(), link.to_string()),
        |row| row.get(0),
    )
}

/// How much the server holds from guests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub files: u64,
    /// As announced, so uploads that run at the same time cannot slip past a limit together.
    pub bytes: u64,
}

/// What came through `link`, or through all of them.
pub fn held(conn: &Connection, link: Option<Uuid>) -> rusqlite::Result<Held> {
    conn.query_row(
        "SELECT count(*), coalesce(sum(f.length), 0) FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE f.state NOT IN ('taken', 'deleted') AND (?1 IS NULL OR b.link_id = ?1)",
        [link.map(|link| link.to_string())],
        |row| Ok(Held { files: unsigned(0, row.get(0)?)?, bytes: unsigned(1, row.get(1)?)? }),
    )
}

/// A file about to arrive.
#[derive(Debug, Clone, Copy)]
pub struct NewFile<'a> {
    pub id: Uuid,
    pub batch: Uuid,
    pub filename: &'a str,
    pub modified_at: Option<i64>,
    pub length: u64,
}

pub fn add_file(conn: &Connection, new: &NewFile<'_>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO guest_files (id, batch_id, state, filename, modified_at, length, created_at, changed_at) \
         VALUES (?1, ?2, 'arriving', ?3, ?4, ?5, ?6, ?6)",
        params![new.id.to_string(), new.batch.to_string(), new.filename, new.modified_at, column(new.length)?, now],
    )?;
    Ok(())
}

/// A file as the guest who sends it may know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrival {
    pub received: u64,
    pub length: u64,
    pub is_complete: bool,
}

/// A file of the batch. One that arrived is known for a day, whatever became of it meanwhile.
pub fn arrival(conn: &Connection, batch: Uuid, file: Uuid, now: i64) -> rusqlite::Result<Option<Arrival>> {
    conn.query_row(
        "SELECT received, length, completed_at IS NOT NULL FROM guest_files \
         WHERE id = ?1 AND batch_id = ?2 AND (completed_at IS NULL OR completed_at > ?3)",
        (file.to_string(), batch.to_string(), now - ARRIVAL),
        |row| {
            Ok(Arrival {
                received: unsigned(0, row.get(0)?)?,
                length: unsigned(1, row.get(1)?)?,
                is_complete: row.get(2)?,
            })
        },
    )
    .optional()
}

pub fn record_received(conn: &Connection, file: Uuid, received: u64, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE guest_files SET received = ?2, changed_at = ?3 WHERE id = ?1 AND state = 'arriving'",
        (file.to_string(), column(received)?, now),
    )?;
    Ok(())
}

/// Whether the link a file arrives through lets guests add right now.
pub fn is_open(conn: &Connection, file: Uuid, now: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!(
            "SELECT EXISTS (SELECT 1 FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
             WHERE f.id = ?1 AND {OPEN})"
        ),
        (file.to_string(), now),
        |row| row.get(0),
    )
}

/// Takes note that all bytes are there. The time for a decision about the batch starts anew.
pub fn complete(conn: &Connection, file: Uuid, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE guest_files SET state = 'arrived', changed_at = ?2, completed_at = ?2 \
         WHERE id = ?1 AND state = 'arriving' AND received = length",
        (file.to_string(), now),
    )?;
    conn.execute(
        "UPDATE guest_batches SET counted_from = ?2, warned_at = NULL \
         WHERE id = (SELECT batch_id FROM guest_files WHERE id = ?1)",
        (file.to_string(), now),
    )?;
    Ok(())
}

/// Forgets a file that did not arrive whole.
pub fn forget_arriving(conn: &Connection, file: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM guest_files WHERE id = ?1 AND state = 'arriving'", [file.to_string()])?;
    Ok(())
}

/// A file nobody looked into yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unchecked {
    pub file: Uuid,
    /// Whose library it may go to.
    pub user: Uuid,
    /// The server failed over it too often.
    pub given_up: bool,
}

/// The next file to look into, which this counts, so one that stops the server is given up in the end.
pub fn next_unchecked(conn: &Connection) -> rusqlite::Result<Option<Unchecked>> {
    let next = conn
        .query_row(
            "SELECT f.id, b.user_id, f.looks >= ?1 FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
             WHERE f.state = 'arrived' ORDER BY f.refused_at IS NOT NULL, f.id LIMIT 1",
            [LOOKS],
            |row| Ok(Unchecked { file: uuid(row, 0)?, user: uuid(row, 1)?, given_up: row.get(2)? }),
        )
        .optional()?;
    if let Some(Unchecked { file, .. }) = next {
        conn.execute("UPDATE guest_files SET looks = looks + 1 WHERE id = ?1", [file.to_string()])?;
    }
    Ok(next)
}

pub fn any_unchecked(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM guest_files WHERE state = 'arrived')", [], |row| row.get(0))
}

/// Has a file looked into again, as when its thumbnail got lost.
pub fn look_again(conn: &Connection, file: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE guest_files SET state = 'arrived', looks = 0 WHERE id = ?1 AND state = 'ready'",
        [file.to_string()],
    )?;
    Ok(())
}

/// What was found in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub kind: MediaKind,
    pub sha256: Sha256,
    /// exiftool's JSON object.
    pub metadata: String,
    pub mime_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<i64>,
    pub captured_local: Option<i64>,
    pub thumbhash: Vec<u8>,
    pub similar: Option<Uuid>,
}

/// Records what was found, or that the file cannot be read, and tells the owner the first time, unless they decided
/// about the file already; `false` when it is gone.
pub fn record_look(conn: &Connection, file: Uuid, look: Option<&Look>, now: i64) -> rusqlite::Result<bool> {
    // Only a look before this one can have left the hash.
    let known = conn
        .query_row("SELECT sha256 IS NOT NULL FROM guest_files WHERE id = ?1", [file.to_string()], |row| row.get(0))
        .optional()?
        .unwrap_or(false);
    let changed = match look {
        Some(look) => conn.execute(
            // The asset that looks the same may be gone meanwhile.
            "UPDATE guest_files SET state = 'ready', kind = ?2, sha256 = ?3, metadata = ?4, mime_type = ?5, \
               width = ?6, height = ?7, duration_ms = ?8, captured_local = ?9, thumbhash = ?10, \
               similar_asset_id = (SELECT id FROM assets WHERE id = ?11) \
             WHERE id = ?1 AND state = 'arrived'",
            params![
                file.to_string(),
                kind_name(look.kind),
                look.sha256.to_string(),
                look.metadata,
                look.mime_type,
                look.width,
                look.height,
                look.duration_ms,
                look.captured_local,
                look.thumbhash,
                look.similar.map(|asset| asset.to_string()),
            ],
        )?,
        None => conn.execute(
            "UPDATE guest_files SET state = 'unreadable' WHERE id = ?1 AND state = 'arrived'",
            [file.to_string()],
        )?,
    };
    if changed == 0 {
        return Ok(false);
    }
    let (user, decided): (Uuid, bool) = conn.query_row(
        // Since it arrived, only `reconsider` changes it.
        "SELECT b.user_id, f.refused_at IS NOT NULL OR f.changed_at > f.completed_at \
         FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id WHERE f.id = ?1",
        [file.to_string()],
        |row| Ok((uuid(row, 0)?, row.get(1)?)),
    )?;
    if !decided && !known {
        tell_arrived(conn, file, now)?;
        settle_notices(conn, user)?;
    }
    touch(conn, user)?;
    Ok(true)
}

/// Adds a file to the notice about its link, or starts one when the owner looked at the last a while ago.
fn tell_arrived(conn: &Connection, file: Uuid, now: i64) -> rusqlite::Result<()> {
    let joined = conn.execute(
        "UPDATE guest_notices AS n SET count = n.count + 1, updated_at = ?2, \
           others = n.others OR n.guest_name <> b.guest_name, guest_name = b.guest_name \
         FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE f.id = ?1 AND n.id = (SELECT id FROM guest_notices WHERE kind = 'arrived' AND user_id = b.user_id \
             AND link_id IS b.link_id AND album_id IS b.album_id AND (seen_at IS NULL OR seen_at > ?3) \
           ORDER BY updated_at DESC LIMIT 1)",
        (file.to_string(), now, now - BURST),
    )?;
    if joined == 0 {
        conn.execute(
            "INSERT INTO guest_notices (id, user_id, kind, link_id, album_id, count, guest_name, others, created_at, \
               updated_at) \
             SELECT ?2, b.user_id, 'arrived', b.link_id, b.album_id, 1, b.guest_name, 0, ?3, ?3 \
             FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id WHERE f.id = ?1",
            (file.to_string(), Uuid::now_v7().to_string(), now),
        )?;
    }
    touch_notices(
        conn,
        "id = (SELECT b.user_id FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
                             WHERE f.id = ?1)",
        &file.to_string(),
    )
}

fn touch_notices(conn: &Connection, whose: &str, param: &str) -> rusqlite::Result<()> {
    conn.execute(&format!("UPDATE users SET notices_seq = ?2 WHERE {whose}"), (param, next_seq(conn)?))?;
    Ok(())
}

/// Tells the clients of `user` that something about the files of guests changed.
fn touch(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    conn.execute("UPDATE users SET guest_files_seq = ?1 WHERE id = ?2", (next_seq(conn)?, user.to_string()))?;
    Ok(())
}

/// Up to `limit` files for `user` after skipping `offset`, by batch, the latest batch first.
pub fn list(
    conn: &Connection,
    user: Uuid,
    filter: GuestFileFilter,
    offset: u32,
    limit: u16,
) -> rusqlite::Result<GuestFilePage> {
    // One snapshot, so the counts agree with the files.
    let tx = conn.unchecked_transaction()?;
    let user_id = user.to_string();
    let count = |refused: &str| -> rusqlite::Result<u32> {
        tx.query_row(
            &format!(
                "SELECT count(*) FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
                 WHERE b.user_id = ?1 AND {HERE} AND f.refused_at {refused}"
            ),
            [&user_id],
            |row| row.get(0),
        )
    };
    let refused = match filter {
        GuestFileFilter::Waiting => "IS NULL",
        GuestFileFilter::Refused => "IS NOT NULL",
    };
    let mut statement = tx.prepare(&format!(
        "SELECT f.id, f.batch_id, f.state, f.filename, f.received, f.completed_at, f.refused_at, \
           CASE WHEN f.refused_at IS NOT NULL THEN f.refused_at + {REFUSED_KEPT} \
             ELSE max(b.counted_from + {KEPT}, coalesce(b.warned_at + {WARNING}, 0)) END, \
           f.kind, f.width, f.height, f.duration_ms, f.captured_local, f.thumbhash, f.sha256, f.similar_asset_id \
         FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE b.user_id = ?1 AND {HERE} AND f.refused_at {refused} \
         ORDER BY b.created_at DESC, b.id, f.id LIMIT ?2 OFFSET ?3"
    ))?;
    let mut rows = statement
        .query_map((&user_id, i64::from(limit) + 1, offset), |row| {
            Ok((guest_file(row)?, sha256(row, 14)?, optional_uuid(row, 15)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = rows.len() > usize::from(limit);
    rows.truncate(usize::from(limit));
    let mut files = Vec::with_capacity(rows.len());
    for (mut file, sha256, similar) in rows {
        file.duplicate = duplicate(&tx, user, sha256, similar)?;
        files.push(file);
    }
    let mut seen = HashSet::new();
    let batches = files
        .iter()
        .filter(|file| seen.insert(file.batch_id))
        .map(|file| batch(&tx, file.batch_id))
        .collect::<rusqlite::Result<_>>()?;
    Ok(GuestFilePage {
        enabled: super::settings::guests_may_add(&tx)?,
        waiting: count("IS NULL")?,
        refused: count("IS NOT NULL")?,
        files,
        batches,
        has_more,
    })
}

fn sha256(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Sha256>> {
    row.get::<_, Option<String>>(index)?.map(|_| super::assets::sha256(row, index)).transpose()
}

fn guest_file(row: &Row<'_>) -> rusqlite::Result<GuestFile> {
    let state: String = row.get(2)?;
    Ok(GuestFile {
        id: uuid(row, 0)?,
        batch_id: uuid(row, 1)?,
        state: match state.as_str() {
            "arrived" => GuestFileState::Checking,
            "ready" => GuestFileState::Ready,
            "unreadable" => GuestFileState::Unreadable,
            _ => return Err(unknown(2, &state)),
        },
        filename: row.get(3)?,
        bytes: unsigned(4, row.get(4)?)?,
        sent_at: time(row, 5)?,
        refused_at: optional_time(row, 6)?,
        deleted_at: time(row, 7)?,
        kind: row
            .get::<_, Option<String>>(8)?
            .map(|_| kind(row, 8))
            .transpose()?
            .map(|kind| if kind == MediaKind::Image { AssetKind::Image } else { AssetKind::Video }),
        width: row.get(9)?,
        height: row.get(10)?,
        duration_ms: optional_unsigned(row, 11)?,
        taken_at: optional_time(row, 12)?.map(|time| PrimitiveDateTime::new(time.date(), time.time())),
        thumbhash: row.get::<_, Option<Vec<u8>>>(13)?.map(|bytes| Base64::encode_string(&bytes)),
        duplicate: None,
    })
}

/// What `user` has already that is the same file, else one that looks the same and is not in the trash.
fn duplicate(
    conn: &Connection,
    user: Uuid,
    sha256: Option<Sha256>,
    similar: Option<Uuid>,
) -> rusqlite::Result<Option<GuestDuplicate>> {
    if let Some(sha256) = sha256
        && let Some(asset) = super::resources::asset_with_blob(conn, user, sha256)?
        && super::assets::is_visible(conn, user, asset)?
    {
        return Ok(Some(GuestDuplicate { asset_id: asset, exact: true, trashed: is_trashed(conn, asset)? }));
    }
    match similar {
        Some(asset) if super::assets::is_visible(conn, user, asset)? && !is_trashed(conn, asset)? => {
            Ok(Some(GuestDuplicate { asset_id: asset, exact: false, trashed: false }))
        }
        _ => Ok(None),
    }
}

pub fn is_trashed(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM assets WHERE id = ?1 AND trashed_at IS NOT NULL)",
        [asset.to_string()],
        |row| row.get(0),
    )
}

fn batch(conn: &Connection, id: Uuid) -> rusqlite::Result<GuestBatch> {
    conn.query_row(
        "SELECT b.id, b.guest_name, b.created_at, al.id, al.name, iif(l.id IS NULL, b.link_label, l.label) \
         FROM guest_batches b LEFT JOIN albums al ON al.id = b.album_id LEFT JOIN album_links l ON l.id = b.link_id \
         WHERE b.id = ?1",
        [id.to_string()],
        |row| {
            let album = optional_uuid(row, 3)?;
            Ok(GuestBatch {
                id: uuid(row, 0)?,
                guest_name: row.get(1)?,
                created_at: time(row, 2)?,
                album: album.map(|id| Ok::<_, rusqlite::Error>(GuestAlbum { id, name: row.get(4)? })).transpose()?,
                link_label: row.get(5)?,
            })
        },
    )
}

/// The kind and media type of a file that `user` may look at.
pub fn shown(conn: &Connection, user: Uuid, file: Uuid) -> rusqlite::Result<Option<(MediaKind, String)>> {
    conn.query_row(
        "SELECT f.kind, f.mime_type FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE f.id = ?1 AND b.user_id = ?2 AND f.state = 'ready'",
        (file.to_string(), user.to_string()),
        |row| Ok((kind(row, 0)?, row.get(1)?)),
    )
    .optional()
}

fn not_found() -> Error {
    Error::not_found("guest_file_not_found")
}

/// Refuses unless every file was sent to `user` and is still here; `refused` says which kind it has to be.
fn check(conn: &Connection, user: Uuid, files: &[Uuid], refused: bool) -> Result<(), Error> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.refused_at IS NOT NULL FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE f.id = ?1 AND b.user_id = ?2 AND {HERE}"
    ))?;
    for file in files {
        let is_refused: Option<bool> =
            statement.query_row((file.to_string(), user.to_string()), |row| row.get(0)).optional()?;
        if is_refused != Some(refused) {
            return Err(not_found());
        }
    }
    Ok(())
}

/// Refuses files; until they are deleted that can be undone.
pub fn refuse(conn: &Connection, user: Uuid, files: &[Uuid], now: i64) -> Result<(), Error> {
    check(conn, user, files, false)?;
    let mut statement = conn.prepare("UPDATE guest_files SET refused_at = ?1 WHERE id = ?2")?;
    for file in files {
        statement.execute((now, file.to_string()))?;
    }
    settle_notices(conn, user)?;
    touch(conn, user)?;
    Ok(())
}

/// Lets refused files wait for a decision again, for as long as when they came. The owner knows them, so that
/// [`record_look`] must not tell of one it had not come to.
pub fn reconsider(conn: &Connection, user: Uuid, files: &[Uuid], now: i64) -> Result<(), Error> {
    check(conn, user, files, true)?;
    for file in files {
        conn.execute(
            // Later than it arrived, even within the same second.
            "UPDATE guest_files SET refused_at = NULL, changed_at = max(?2, completed_at + 1) WHERE id = ?1",
            (file.to_string(), now),
        )?;
        conn.execute(
            "UPDATE guest_batches SET counted_from = ?2, warned_at = NULL \
             WHERE id = (SELECT batch_id FROM guest_files WHERE id = ?1)",
            (file.to_string(), now),
        )?;
    }
    settle_notices(conn, user)?;
    touch(conn, user)?;
    Ok(())
}

/// Deletes refused files for good. The caller removes their bytes once this is committed.
pub fn delete(conn: &Connection, user: Uuid, files: &[Uuid]) -> Result<(), Error> {
    check(conn, user, files, true)?;
    for file in files {
        forget(conn, *file, "deleted")?;
    }
    touch(conn, user)?;
    Ok(())
}

/// Leaves of a file only what its guest may ask about.
fn forget(conn: &Connection, file: Uuid, state: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE guest_files SET state = ?2, metadata = NULL, thumbhash = NULL, sha256 = NULL, similar_asset_id = NULL \
         WHERE id = ?1",
        (file.to_string(), state),
    )?;
    Ok(())
}

/// A file to take in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taking {
    pub file: Uuid,
    pub guest_name: String,
    pub filename: String,
    pub modified_at: Option<i64>,
    pub sha256: Sha256,
    pub size: u64,
    pub metadata: String,
}

/// The files `user` takes in, in this order; all of them have to be looked into.
pub fn to_take(conn: &Connection, user: Uuid, files: &[Uuid]) -> Result<Vec<Taking>, Error> {
    check(conn, user, files, false)?;
    let mut statement = conn.prepare(
        "SELECT b.guest_name, f.filename, f.modified_at, f.sha256, f.received, f.metadata \
         FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id WHERE f.id = ?1 AND f.state = 'ready'",
    )?;
    files
        .iter()
        .map(|&file| {
            statement
                .query_row([file.to_string()], |row| {
                    Ok(Taking {
                        file,
                        guest_name: row.get(0)?,
                        filename: row.get(1)?,
                        modified_at: row.get(2)?,
                        sha256: super::assets::sha256(row, 3)?,
                        size: unsigned(4, row.get(4)?)?,
                        metadata: row.get(5)?,
                    })
                })
                .optional()?
                .ok_or_else(|| {
                    Error::conflict("guest_files_not_ready", "only files the server could look into can be taken in")
                })
        })
        .collect()
}

/// Takes note that `file` is an asset of `user`'s now, unless they decided otherwise since [`to_take`]. Returns the
/// album it was sent to while that is there.
pub fn taken(conn: &Connection, user: Uuid, file: Uuid) -> Result<Option<Uuid>, Error> {
    to_take(conn, user, &[file])?;
    let album = conn.query_row(
        "SELECT b.album_id FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id WHERE f.id = ?1",
        [file.to_string()],
        |row| optional_uuid(row, 0),
    )?;
    forget(conn, file, "taken")?;
    settle_notices(conn, user)?;
    touch(conn, user)?;
    Ok(album)
}

/// Removes `user`'s notices about links through which nothing waits any more, or not in danger of being deleted.
fn settle_notices(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    let removed = conn.execute(
        &format!(
            "DELETE FROM guest_notices AS n WHERE n.user_id = ?1 AND NOT EXISTS ( \
               SELECT 1 FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
               WHERE b.user_id = n.user_id AND b.link_id IS n.link_id AND b.album_id IS n.album_id \
                 AND {HERE} AND f.refused_at IS NULL AND (n.kind = 'arrived' OR b.warned_at IS NOT NULL))"
        ),
        [user.to_string()],
    )?;
    if removed > 0 { touch_notices(conn, "id = ?1", &user.to_string()) } else { Ok(()) }
}

/// The notices of `user` about files of guests, the latest first.
pub(super) fn notices(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<GuestNotice>> {
    let mut statement = conn.prepare(
        "SELECT n.id, n.count, n.guest_name, n.others, al.name, n.expires_at, n.updated_at, n.seen_at \
         FROM guest_notices n LEFT JOIN albums al ON al.id = n.album_id \
         WHERE n.user_id = ?1 ORDER BY n.updated_at DESC, n.id DESC",
    )?;
    statement
        .query_map([user.to_string()], |row| {
            Ok(GuestNotice {
                id: uuid(row, 0)?,
                count: row.get(1)?,
                guest_name: row.get(2)?,
                others: row.get(3)?,
                album: row.get(4)?,
                expires_at: optional_time(row, 5)?,
                updated_at: time(row, 6)?,
                seen_at: optional_time(row, 7)?,
            })
        })?
        .collect()
}

pub(super) fn is_notice(conn: &Connection, user: Uuid, notice: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM guest_notices WHERE id = ?1 AND user_id = ?2)",
        (notice.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

pub(super) fn mark_seen(conn: &Connection, notice: Uuid, now: i64) -> rusqlite::Result<bool> {
    let seen = conn.execute(
        "UPDATE guest_notices SET seen_at = ?1 WHERE id = ?2 AND seen_at IS NULL",
        (now, notice.to_string()),
    )?;
    Ok(seen > 0)
}

/// Forgets notices seen before `before`.
pub(super) fn prune_notices(conn: &Connection, before: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT DISTINCT user_id FROM guest_notices WHERE seen_at < ?1")?;
    let users: Vec<String> = statement.query_map([before], |row| row.get(0))?.collect::<Result<_, _>>()?;
    conn.execute("DELETE FROM guest_notices WHERE seen_at < ?1", [before])?;
    for user in users {
        touch_notices(conn, "id = ?1", &user)?;
    }
    Ok(())
}

/// Files that stopped arriving, or whose link takes none any more.
pub fn stuck(conn: &Connection, now: i64) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(&format!(
        "SELECT f.id FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
         WHERE f.state = 'arriving' AND (f.changed_at <= ?1 OR NOT {OPEN})"
    ))?;
    statement.query_map((now - ARRIVAL, now), |row| uuid(row, 0))?.collect()
}

/// Files that should have their bytes on the disk.
pub fn kept(conn: &Connection) -> rusqlite::Result<HashSet<Uuid>> {
    let mut statement = conn.prepare("SELECT id FROM guest_files WHERE state NOT IN ('taken', 'deleted')")?;
    statement.query_map([], |row| uuid(row, 0))?.collect()
}

/// Forgets files whose bytes are lost, as after a restore from a backup without them.
pub fn lost(conn: &Connection, files: &[Uuid]) -> rusqlite::Result<()> {
    let mut users = HashSet::new();
    for file in files {
        let user = conn
            .query_row(
                "DELETE FROM guest_files WHERE id = ?1 AND state NOT IN ('taken', 'deleted') \
                 RETURNING (SELECT user_id FROM guest_batches WHERE id = batch_id)",
                [file.to_string()],
                |row| uuid(row, 0),
            )
            .optional()?;
        users.extend(user);
    }
    for user in users {
        settle_notices(conn, user)?;
        touch(conn, user)?;
    }
    Ok(())
}

/// Lets go what has had its time: tells owners about files that will soon be deleted, and deletes those they were
/// told about and the refused ones. Returns the files whose bytes the caller removes once this is committed.
pub fn expire(conn: &Connection, now: i64) -> rusqlite::Result<Vec<Uuid>> {
    let mut users: HashSet<Uuid> = warn(conn, now)?;
    let expired: Vec<(Uuid, Uuid)> = conn
        .prepare(&format!(
            "SELECT f.id, b.user_id FROM guest_files f JOIN guest_batches b ON b.id = f.batch_id \
             WHERE {HERE} AND CASE WHEN f.refused_at IS NOT NULL THEN f.refused_at <= ?1 \
               ELSE b.counted_from <= ?2 AND b.warned_at <= ?3 END"
        ))?
        .query_map((now - REFUSED_KEPT, now - KEPT, now - WARNING), |row| Ok((uuid(row, 0)?, uuid(row, 1)?)))?
        .collect::<Result<_, _>>()?;
    for (file, user) in &expired {
        forget(conn, *file, "deleted")?;
        users.insert(*user);
    }
    for user in users {
        settle_notices(conn, user)?;
        touch(conn, user)?;
    }
    conn.execute(
        "DELETE FROM guest_files WHERE state IN ('taken', 'deleted') AND completed_at <= ?1",
        [now - ARRIVAL],
    )?;
    conn.execute(
        "DELETE FROM guest_batches AS b WHERE created_at <= ?1 \
         AND NOT EXISTS (SELECT 1 FROM guest_files f WHERE f.batch_id = b.id)",
        [now - ARRIVAL],
    )?;
    Ok(expired.into_iter().map(|(file, _)| file).collect())
}

/// Tells owners once about undecided files whose time runs out, one notice per link. Returns who was told.
fn warn(conn: &Connection, now: i64) -> rusqlite::Result<HashSet<Uuid>> {
    let due = "b.warned_at IS NULL AND b.counted_from <= ?1 AND EXISTS (SELECT 1 FROM guest_files f \
                 WHERE f.batch_id = b.id AND f.state IN ('arrived', 'ready', 'unreadable') AND f.refused_at IS NULL)";
    let since = now - (KEPT - WARNING);
    let links: Vec<(Uuid, Option<String>, Option<String>)> = conn
        .prepare(&format!("SELECT DISTINCT b.user_id, b.link_id, b.album_id FROM guest_batches b WHERE {due}"))?
        .query_map([since], |row| Ok((uuid(row, 0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut told = HashSet::new();
    for (user, link, album) in links {
        conn.execute(
            &format!(
                "INSERT INTO guest_notices (id, user_id, kind, link_id, album_id, count, guest_name, others, \
                   expires_at, created_at, updated_at) \
                 SELECT ?2, b.user_id, 'expiring', b.link_id, b.album_id, count(*), max(b.guest_name), \
                   count(DISTINCT b.guest_name) > 1, max(min(b.counted_from) + {KEPT}, ?3 + {WARNING}), ?3, ?3 \
                 FROM guest_batches b JOIN guest_files g ON g.batch_id = b.id \
                   AND g.state IN ('arrived', 'ready', 'unreadable') AND g.refused_at IS NULL \
                 WHERE {due} AND b.user_id = ?4 AND b.link_id IS ?5 AND b.album_id IS ?6"
            ),
            params![since, Uuid::now_v7().to_string(), now, user.to_string(), link, album],
        )?;
        told.insert(user);
    }
    conn.execute(&format!("UPDATE guest_batches AS b SET warned_at = ?2 WHERE {due}"), (since, now))?;
    for user in &told {
        touch_notices(conn, "id = ?1", &user.to_string())?;
    }
    Ok(told)
}

fn column(bytes: u64) -> rusqlite::Result<i64> {
    i64::try_from(bytes).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
