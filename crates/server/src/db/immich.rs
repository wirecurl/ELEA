use elea_protocol::{ImmichImport, ImmichImportState, ImmichSource, LibraryMember};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::{next_seq, time, unsigned, uuid};

/// A source as the import uses it.
#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    pub id: Uuid,
    pub user: Uuid,
    pub base_url: String,
    /// Sealed with the server's secret key, the source id as context.
    pub api_key: Vec<u8>,
    pub immich_user_id: String,
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source").field("id", &self.id).field("user", &self.user).finish_non_exhaustive()
    }
}

/// A source to create.
#[derive(Debug)]
pub struct NewSource<'a> {
    pub id: Uuid,
    pub user: Uuid,
    pub base_url: &'a str,
    pub api_key: &'a [u8],
    pub immich_user_id: &'a str,
    pub immich_user_name: &'a str,
}

pub fn insert(conn: &Connection, source: &NewSource<'_>, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO immich_sources (id, user_id, base_url, api_key, immich_user_id, immich_user_name, created_at, \
         updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        (
            source.id.to_string(),
            source.user.to_string(),
            source.base_url,
            source.api_key,
            source.immich_user_id,
            source.immich_user_name,
            now,
        ),
    )?;
    Ok(())
}

/// The id of every source, oldest first.
pub fn ids(conn: &Connection) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare("SELECT id FROM immich_sources ORDER BY id")?;
    statement.query_map([], |row| uuid(row, 0))?.collect()
}

/// The source of `user`, if they have one.
pub fn of_user(conn: &Connection, user: Uuid) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row("SELECT id FROM immich_sources WHERE user_id = ?1", [user.to_string()], |row| uuid(row, 0))
        .optional()
}

/// The user whose library the source with this id, as an asset key's scope, imports into.
pub fn owner(conn: &Connection, source: Uuid) -> rusqlite::Result<Option<Uuid>> {
    conn.query_row("SELECT user_id FROM immich_sources WHERE id = ?1", [source.to_string()], |row| uuid(row, 0))
        .optional()
}

pub fn get(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<Source>> {
    conn.query_row(
        "SELECT id, user_id, base_url, api_key, immich_user_id FROM immich_sources WHERE id = ?1",
        [id.to_string()],
        |row| {
            Ok(Source {
                id: uuid(row, 0)?,
                user: uuid(row, 1)?,
                base_url: row.get(2)?,
                api_key: row.get(3)?,
                immich_user_id: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Changes the address, the sealed key and the account's name. Returns whether the source exists.
pub fn update(
    conn: &Connection,
    id: Uuid,
    base_url: &str,
    api_key: &[u8],
    immich_user_name: &str,
    now: i64,
) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE immich_sources SET base_url = ?2, api_key = ?3, immich_user_name = ?4, updated_at = ?5 WHERE id = ?1",
        (id.to_string(), base_url, api_key, immich_user_name, now),
    )?;
    Ok(changed > 0)
}

/// Deletes the source with what the import recorded and the Immich ids it gave assets. Assets and albums stay.
pub fn delete(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    let id = id.to_string();
    conn.execute("DELETE FROM immich_album_assets WHERE source_id = ?1", [&id])?;
    conn.execute("DELETE FROM immich_albums WHERE source_id = ?1", [&id])?;
    conn.execute("DELETE FROM immich_applied WHERE source_id = ?1", [&id])?;
    conn.execute("DELETE FROM immich_assets WHERE source_id = ?1", [&id])?;
    conn.execute("DELETE FROM asset_keys WHERE kind = 'immich' AND scope = ?1", [&id])?;
    Ok(conn.execute("DELETE FROM immich_sources WHERE id = ?1", [&id])? > 0)
}

const SUMMARY: &str = "SELECT s.id, s.base_url, s.user_id, u.name, s.immich_user_name, s.created_at, s.run_started_at, \
                       s.run_finished_at, s.imported, s.skipped, s.failed, s.last_error, s.run_total, \
                       s.run_stopped FROM immich_sources s JOIN users u ON u.id = s.user_id";

/// The source as admins see it; its import is `idle` until the caller fills in the state of its job.
pub fn summary(conn: &Connection, id: Uuid) -> rusqlite::Result<Option<ImmichSource>> {
    conn.query_row(&format!("{SUMMARY} WHERE s.id = ?1"), [id.to_string()], summary_row).optional()
}

/// Every source, oldest first, like [`summary`].
pub fn summaries(conn: &Connection) -> rusqlite::Result<Vec<ImmichSource>> {
    let mut statement = conn.prepare(&format!("{SUMMARY} ORDER BY s.id"))?;
    statement.query_map([], summary_row)?.collect()
}

fn summary_row(row: &Row<'_>) -> rusqlite::Result<ImmichSource> {
    let optional_time = |index| row.get::<_, Option<i64>>(index)?.map(|_| time(row, index)).transpose();
    Ok(ImmichSource {
        id: uuid(row, 0)?,
        base_url: row.get(1)?,
        user: LibraryMember { id: uuid(row, 2)?, name: row.get(3)? },
        immich_user_name: row.get(4)?,
        created_at: time(row, 5)?,
        import: ImmichImport {
            state: ImmichImportState::Idle,
            started_at: optional_time(6)?,
            finished_at: optional_time(7)?,
            total: row.get::<_, Option<i64>>(12)?.map(|total| unsigned(12, total)).transpose()?,
            imported: unsigned(8, row.get(8)?)?,
            skipped: unsigned(9, row.get(9)?)?,
            failed: unsigned(10, row.get(10)?)?,
            last_error: row.get(11)?,
            stopped: row.get(13)?,
        },
    })
}

/// What a run has done so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub imported: u64,
    pub skipped: u64,
    pub failed: u64,
}

/// Marks a run as started, with nothing done yet. Returns whether the source exists.
pub fn start_run(conn: &Connection, id: Uuid, now: i64) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE immich_sources SET run_started_at = ?2, run_finished_at = NULL, run_total = NULL, imported = 0, \
         skipped = 0, failed = 0, last_error = NULL, run_stopped = 0 WHERE id = ?1",
        (id.to_string(), now),
    )?;
    Ok(changed > 0)
}

/// Records how many assets the running run found in Immich.
pub fn record_total(conn: &Connection, id: Uuid, total: u64) -> rusqlite::Result<()> {
    conn.execute("UPDATE immich_sources SET run_total = ?2 WHERE id = ?1", (id.to_string(), signed(total)?))?;
    Ok(())
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Through,
    /// An admin stopped it.
    Stopped,
}

/// Records the progress of the running run, and its end when `end` is given, which also clears a request to stop.
pub fn record_run(
    conn: &Connection,
    id: Uuid,
    counts: Counts,
    last_error: Option<&str>,
    end: Option<(End, i64)>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE immich_sources SET imported = ?2, skipped = ?3, failed = ?4, last_error = ?5, \
         run_finished_at = ?6, run_stopped = ?7, \
         stop_requested = CASE WHEN ?6 IS NULL THEN stop_requested ELSE 0 END WHERE id = ?1",
        (
            id.to_string(),
            signed(counts.imported)?,
            signed(counts.skipped)?,
            signed(counts.failed)?,
            last_error,
            end.map(|(_, at)| at),
            matches!(end, Some((End::Stopped, _))),
        ),
    )?;
    Ok(())
}

/// Asks the running run of the source to stop, or clears that request. Returns whether the source exists.
pub fn set_stop_requested(conn: &Connection, id: Uuid, requested: bool) -> rusqlite::Result<bool> {
    let changed =
        conn.execute("UPDATE immich_sources SET stop_requested = ?2 WHERE id = ?1", (id.to_string(), requested))?;
    Ok(changed > 0)
}

/// Whether an admin asked the source's run to stop; false for a source that no longer exists.
pub fn stop_requested(conn: &Connection, id: Uuid) -> rusqlite::Result<bool> {
    Ok(conn
        .query_row("SELECT stop_requested FROM immich_sources WHERE id = ?1", [id.to_string()], |row| row.get(0))
        .optional()?
        .unwrap_or(false))
}

fn signed(value: u64) -> rusqlite::Result<i64> {
    i64::try_from(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

/// The files the import took from an Immich asset.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Imported {
    /// The Immich checksum of the original.
    pub checksum: Option<String>,
    /// The Immich id of the Live Photo video.
    pub live_video_id: Option<String>,
}

pub fn imported(conn: &Connection, source: Uuid, immich_id: &str) -> rusqlite::Result<Imported> {
    Ok(conn
        .query_row(
            "SELECT checksum, live_video_id FROM immich_assets WHERE source_id = ?1 AND immich_id = ?2",
            (source.to_string(), immich_id),
            |row| Ok(Imported { checksum: row.get(0)?, live_video_id: row.get(1)? }),
        )
        .optional()?
        .unwrap_or_default())
}

/// The fields of an asset the import copies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields {
    pub favourite: bool,
    pub archived: bool,
    pub caption: Option<String>,
    /// 1 to 5 stars, or 0 where they were taken away. `None` where nobody ever chose any.
    pub rating: Option<u8>,
}

/// Records what the import took from an Immich asset, what Immich has for its fields, and why the last attempt
/// failed. Returns `false`, and records nothing, when the source is gone.
pub fn record_asset(
    conn: &Connection,
    source: Uuid,
    immich_id: &str,
    imported: &Imported,
    fields: &Fields,
    error: Option<&str>,
) -> rusqlite::Result<bool> {
    let added = conn.execute(
        "INSERT INTO immich_assets (source_id, immich_id, checksum, live_video_id, favourite, archived, caption, \
           rating, error) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 WHERE EXISTS (SELECT 1 FROM immich_sources WHERE id = ?1) \
         ON CONFLICT DO UPDATE SET checksum = excluded.checksum, live_video_id = excluded.live_video_id, \
         favourite = excluded.favourite, archived = excluded.archived, caption = excluded.caption, \
         rating = excluded.rating, error = excluded.error",
        (
            source.to_string(),
            immich_id,
            &imported.checksum,
            &imported.live_video_id,
            fields.favourite,
            fields.archived,
            &fields.caption,
            fields.rating,
            error,
        ),
    )?;
    Ok(added > 0)
}

/// What Immich has for the fields of the source's assets behind `asset`, in the order of their Immich ids. One asset
/// can stand for several, such as the RAW and the JPEG of a pair.
pub fn wanted(conn: &Connection, source: Uuid, asset: Uuid) -> rusqlite::Result<Vec<Fields>> {
    let mut statement = conn.prepare(
        "SELECT i.favourite, i.archived, i.caption, i.rating FROM immich_assets i \
         JOIN asset_keys k ON k.kind = 'immich' AND k.scope = i.source_id AND k.key = i.immich_id \
         WHERE i.source_id = ?1 AND k.asset_id = ?2 ORDER BY i.immich_id",
    )?;
    statement.query_map((source.to_string(), asset.to_string()), read_fields)?.collect()
}

/// The fields as the source's import last set them on `asset`.
pub fn applied(conn: &Connection, source: Uuid, asset: Uuid) -> rusqlite::Result<Option<Fields>> {
    conn.query_row(
        "SELECT favourite, archived, caption, rating FROM immich_applied WHERE source_id = ?1 AND asset_id = ?2",
        (source.to_string(), asset.to_string()),
        read_fields,
    )
    .optional()
}

pub fn set_applied(conn: &Connection, source: Uuid, asset: Uuid, fields: &Fields) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO immich_applied (source_id, asset_id, favourite, archived, caption, rating) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT DO UPDATE SET favourite = excluded.favourite, archived = excluded.archived, \
         caption = excluded.caption, rating = excluded.rating",
        (source.to_string(), asset.to_string(), fields.favourite, fields.archived, &fields.caption, fields.rating),
    )?;
    Ok(())
}

/// The asset's fields as they are in Elea. Stars that only its file gives it do not count, as nobody chose them.
pub fn fields(conn: &Connection, asset: Uuid) -> rusqlite::Result<Fields> {
    conn.query_row(
        "SELECT favourite, archived, caption, \
           (SELECT rating FROM asset_ratings WHERE asset_id = id AND chosen = 1) FROM assets WHERE id = ?1",
        [asset.to_string()],
        read_fields,
    )
}

fn read_fields(row: &Row<'_>) -> rusqlite::Result<Fields> {
    Ok(Fields { favourite: row.get(0)?, archived: row.get(1)?, caption: row.get(2)?, rating: row.get(3)? })
}

/// Changes the asset's `current` fields, as a change clients mirror.
pub fn set_fields(conn: &Connection, asset: Uuid, current: &Fields, fields: &Fields) -> rusqlite::Result<()> {
    if fields.rating != current.rating {
        super::labels::rate(conn, &[asset], fields.rating)?;
    }
    if fields.caption != current.caption {
        super::assets::decide_caption(conn, asset)?;
    }
    conn.execute(
        "UPDATE assets SET favourite = ?2, archived = ?3, caption = ?4, seq = ?5 WHERE id = ?1",
        (asset.to_string(), fields.favourite, fields.archived, &fields.caption, next_seq(conn)?),
    )?;
    Ok(())
}

/// An Immich album as the import of a source copied it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedAlbum {
    /// The Elea album; empty once the user deleted it.
    pub album: Option<Uuid>,
    /// The name the import last gave it.
    pub name: String,
}

pub fn album(conn: &Connection, source: Uuid, immich_id: &str) -> rusqlite::Result<Option<CopiedAlbum>> {
    conn.query_row(
        "SELECT album_id, name FROM immich_albums WHERE source_id = ?1 AND immich_id = ?2",
        (source.to_string(), immich_id),
        |row| {
            Ok(CopiedAlbum {
                album: row.get::<_, Option<String>>(0)?.map(|_| uuid(row, 0)).transpose()?,
                name: row.get(1)?,
            })
        },
    )
    .optional()
}

/// Records the Elea album an Immich album was copied to, with the name the import gave it.
pub fn record_album(conn: &Connection, source: Uuid, immich_id: &str, album: Uuid, name: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO immich_albums (source_id, immich_id, album_id, name) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT DO UPDATE SET album_id = excluded.album_id, name = excluded.name",
        (source.to_string(), immich_id, album.to_string(), name),
    )?;
    Ok(())
}

/// Whether the import put the asset with this Immich id into the album's copy before.
pub fn album_took(conn: &Connection, source: Uuid, album_immich_id: &str, immich_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM immich_album_assets \
           WHERE source_id = ?1 AND album_immich_id = ?2 AND immich_id = ?3)",
        (source.to_string(), album_immich_id, immich_id),
        |row| row.get(0),
    )
}

/// Whether the import put `asset` into the album's copy before, by any of the Immich ids behind it.
pub fn album_took_asset(conn: &Connection, source: Uuid, album_immich_id: &str, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM immich_album_assets e \
           JOIN asset_keys k ON k.kind = 'immich' AND k.scope = e.source_id AND k.key = e.immich_id \
           WHERE e.source_id = ?1 AND e.album_immich_id = ?2 AND k.asset_id = ?3)",
        (source.to_string(), album_immich_id, asset.to_string()),
        |row| row.get(0),
    )
}

pub fn record_album_asset(
    conn: &Connection,
    source: Uuid,
    album_immich_id: &str,
    immich_id: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO immich_album_assets (source_id, album_immich_id, immich_id) VALUES (?1, ?2, ?3) \
         ON CONFLICT DO NOTHING",
        (source.to_string(), album_immich_id, immich_id),
    )?;
    Ok(())
}
