//! The trash: assets stay in their library's trash for the configured days, then they are purged. Purging deletes
//! the asset's rows at once and queues its files for removal (see [`super::removals`]).

use axum::http::StatusCode;
use elea_protocol::{LibraryMember, TrashedAsset};
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::assets::{SUMMARY, SUMMARY_COLUMNS};
use super::removals::{self, Removal};
use super::sight::join_seen_by;
use super::{next_seq, time, uuid};
use crate::error::Error;

const DAY: i64 = 24 * 60 * 60;

/// Refuses with `assets_not_found` unless `user` sees every asset.
fn check_visible(conn: &Connection, user: Uuid, assets: &[Uuid]) -> Result<(), Error> {
    let mut missing = Vec::new();
    for &asset in assets {
        if super::assets::location(conn, user, asset)?.is_none() {
            missing.push(asset);
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(Error::Assets {
            status: StatusCode::NOT_FOUND,
            code: "assets_not_found",
            message: "some assets do not exist or are not visible",
            asset_ids: missing,
        })
    }
}

/// `user` moves the assets they see to the trash; those in it already keep who trashed them and when. Contributors of
/// the shared library's assets among them are told.
pub fn trash(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    check_visible(conn, user, assets)?;
    put_in(conn, user, assets, now)
}

/// Like [`trash`] for what `user` hides from themselves, which stays hidden.
pub fn trash_hidden(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    super::hidden::check(conn, user, assets)?;
    put_in(conn, user, assets, now)
}

fn put_in(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    let seq = next_seq(conn)?;
    let mut statement = conn
        .prepare("UPDATE assets SET trashed_at = ?1, trashed_by = ?2, seq = ?3 WHERE id = ?4 AND trashed_at IS NULL")?;
    let mut trashed = Vec::with_capacity(assets.len());
    for &asset in assets {
        if statement.execute((now, user.to_string(), seq, asset.to_string()))? > 0 {
            trashed.push(asset);
        }
    }
    super::notices::record_trashed(conn, user, &trashed, seq, now)?;
    super::faces::trash_changed(conn, &trashed, now)?;
    Ok(())
}

/// `user` takes the assets they see out of the trash; the duplicate finder looks at them again.
pub fn restore(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    check_visible(conn, user, assets)?;
    take_out(conn, assets, now)
}

/// Like [`restore`] for what `user` hides from themselves, which stays hidden.
pub fn restore_hidden(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    super::hidden::check(conn, user, assets)?;
    take_out(conn, assets, now)
}

fn take_out(conn: &Connection, assets: &[Uuid], now: i64) -> Result<(), Error> {
    let seq = next_seq(conn)?;
    let mut statement = conn.prepare(
        "UPDATE assets SET trashed_at = NULL, trashed_by = NULL, seq = ?1 WHERE id = ?2 AND trashed_at IS NOT NULL",
    )?;
    let mut restored = Vec::with_capacity(assets.len());
    for &asset in assets {
        if statement.execute((seq, asset.to_string()))? > 0 {
            restored.push(asset);
        }
    }
    super::notices::restored(conn, &restored, seq)?;
    super::faces::trash_changed(conn, &restored, now)?;
    super::duplicates::recheck(conn, assets)?;
    Ok(())
}

/// `user` deletes assets in the trash for good: all of them must be in it, and in the shared library only their
/// contributor may.
pub fn delete_permanently(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    check_visible(conn, user, assets)?;
    delete(conn, user, assets, now)
}

/// Like [`delete_permanently`] for what `user` hides from themselves.
pub fn delete_hidden(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    super::hidden::check(conn, user, assets)?;
    delete(conn, user, assets, now)
}

fn delete(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    let shared = super::libraries::shared(conn)?;
    let mut statement =
        conn.prepare("SELECT library_id, contributor_id, trashed_at IS NOT NULL FROM assets WHERE id = ?1")?;
    let (mut not_trashed, mut forbidden) = (Vec::new(), Vec::new());
    for &asset in assets {
        let (library, contributor, trashed) = statement
            .query_row([asset.to_string()], |row| Ok((uuid(row, 0)?, uuid(row, 1)?, row.get::<_, bool>(2)?)))?;
        if !trashed {
            not_trashed.push(asset);
        } else if Some(library) == shared && contributor != user {
            forbidden.push(asset);
        }
    }
    if !not_trashed.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::CONFLICT,
            code: "asset_not_trashed",
            message: "only assets in the trash are deleted for good",
            asset_ids: not_trashed,
        });
    }
    if !forbidden.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::FORBIDDEN,
            code: "delete_forbidden",
            message: "only the contributor deletes an asset of the shared library for good",
            asset_ids: forbidden,
        });
    }
    for &asset in assets {
        super::deleted_files::record(conn, user, asset, now)?;
        purge(conn, asset, now)?;
    }
    Ok(())
}

/// Up to `limit` assets in the trash of `user`'s libraries after skipping `offset`, most recently trashed first, and
/// whether more follow. With a notice, only those it names.
pub fn list(
    conn: &Connection,
    user: Uuid,
    notice: Option<Uuid>,
    offset: u32,
    limit: u16,
    now: i64,
) -> rusqlite::Result<(Vec<TrashedAsset>, bool)> {
    let mut statement = conn.prepare(&format!(
        "SELECT {SUMMARY}, u.id, u.name, a.trashed_at + ?4 FROM assets a {seen} \
         JOIN users u ON u.id = a.trashed_by \
         WHERE a.trashed_at IS NOT NULL AND a.primary_resource_id IS NOT NULL \
           AND (?5 IS NULL OR a.id IN (SELECT asset_id FROM trash_notice_assets WHERE notice_id = ?5)) \
         ORDER BY a.trashed_at DESC, a.id DESC LIMIT ?2 OFFSET ?3",
        seen = join_seen_by!("a", "?1"),
    ))?;
    let params =
        (user.to_string(), i64::from(limit) + 1, offset, trash_days(conn)? * DAY, notice.map(|id| id.to_string()));
    let mut trashed = statement
        .query_map(params, |row| {
            let expires_at: i64 = row.get(SUMMARY_COLUMNS + 2)?;
            Ok(TrashedAsset {
                asset: super::assets::summary(row)?,
                trashed_by: LibraryMember { id: uuid(row, SUMMARY_COLUMNS)?, name: row.get(SUMMARY_COLUMNS + 1)? },
                expires_at: time(row, SUMMARY_COLUMNS + 2)?,
                days_left: days_left(expires_at, now),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = trashed.len() > usize::from(limit);
    trashed.truncate(usize::from(limit));
    for item in &mut trashed {
        super::assets::complete(conn, user, &mut item.asset)?;
    }
    Ok((trashed, has_more))
}

/// Whole days until `expires_at`, rounded up; 0 when it is due.
pub(super) fn days_left(expires_at: i64, now: i64) -> u16 {
    u16::try_from(((expires_at - now).max(0) + DAY - 1) / DAY).unwrap_or(u16::MAX)
}

pub(super) fn trash_days(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT trash_days FROM settings WHERE id = 1", [], |row| row.get(0))
}

/// Purges up to `limit` assets whose time in the trash ran out and returns how many.
pub fn purge_expired(conn: &Connection, now: i64, limit: u32) -> rusqlite::Result<usize> {
    let days = trash_days(conn)?;
    let mut statement = conn.prepare(
        "SELECT id, trashed_by FROM assets WHERE trashed_at IS NOT NULL AND trashed_at <= ?1 \
         ORDER BY trashed_at LIMIT ?2",
    )?;
    let expired: Vec<(Uuid, Uuid)> = statement
        .query_map((now - days * DAY, limit), |row| Ok((uuid(row, 0)?, uuid(row, 1)?)))?
        .collect::<Result<_, _>>()?;
    for &(asset, trashed_by) in &expired {
        super::deleted_files::record(conn, trashed_by, asset, now)?;
        purge(conn, asset, now)?;
    }
    Ok(expired.len())
}

/// Deletes an asset with its resources, keys, album entries, embedding, text and faces, leaves its entry in a notice without it,
/// records its departure for sync, restacks its burst, and queues its derived files and every original no other
/// resource refers to for removal.
pub fn purge(conn: &Connection, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    let id = asset.to_string();
    let Some((library, burst)) = conn
        .query_row("SELECT library_id, burst_id FROM assets WHERE id = ?1", [&id], |row| {
            Ok((uuid(row, 0)?, row.get::<_, Option<String>>(1)?))
        })
        .optional()?
    else {
        return Ok(());
    };
    let mut statement = conn.prepare("SELECT DISTINCT blob_sha256 FROM resources WHERE asset_id = ?1")?;
    let blobs = statement.query_map([&id], |row| super::assets::sha256(row, 0))?.collect::<Result<Vec<_>, _>>()?;
    // Without its primary resource the asset no longer counts for its burst, so the stack lets go of it first.
    conn.execute("UPDATE assets SET primary_resource_id = NULL, stack_id = NULL WHERE id = ?1", [&id])?;
    if let Some(burst) = burst {
        super::stacks::restack_burst(conn, library, &burst, now)?;
    }
    conn.execute("DELETE FROM album_assets WHERE asset_id = ?1", [&id])?;
    conn.execute("DELETE FROM asset_keys WHERE asset_id = ?1", [&id])?;
    conn.execute("DELETE FROM immich_applied WHERE asset_id = ?1", [&id])?;
    super::duplicates::forget(conn, asset)?;
    super::embeddings::forget(conn, asset)?;
    super::texts::forget(conn, asset)?;
    super::faces::forget(conn, asset, now)?;
    let seq = next_seq(conn)?;
    super::notices::purged(conn, asset, seq)?;
    conn.execute("DELETE FROM resources WHERE asset_id = ?1", [&id])?;
    conn.execute("DELETE FROM assets WHERE id = ?1", [&id])?;
    conn.execute(
        "INSERT INTO asset_departures (asset_id, library_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)",
        (&id, library.to_string(), seq, now),
    )?;
    removals::queue(conn, Removal::Derived(asset), now)?;
    for sha256 in blobs {
        let deleted = conn.execute(
            "DELETE FROM blobs WHERE sha256 = ?1 AND NOT EXISTS (SELECT 1 FROM resources WHERE blob_sha256 = ?1)",
            [sha256.to_string()],
        )?;
        if deleted > 0 {
            removals::queue(conn, Removal::Original(sha256), now)?;
        }
    }
    Ok(())
}
