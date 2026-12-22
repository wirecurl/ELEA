//! Notices that tell a contributor when another member put assets they contributed to the shared library in the
//! trash. A notice names the assets of one command that are still in the trash; restoring one takes it out and counts
//! it as restored, purging one takes it out. A change to a user's notices stores its sequence number on the user.

use std::collections::BTreeMap;

use elea_protocol::{LibraryMember, NoticePage, TrashNotice};
use rusqlite::{Connection, OptionalExtension, ToSql};
use uuid::Uuid;

use super::assets::{SUMMARY, add_resources, optional_time, summary};
use super::{next_seq, time, uuid};
use crate::error::Error;

/// How many assets of a notice it shows.
const PREVIEWS: u16 = 4;
const DAY: i64 = 24 * 60 * 60;

/// Tells the other contributors of `assets`, which `user` just put in the trash, in one notice each. Only assets of the
/// shared library count whose contributor is still a member.
pub fn record_trashed(conn: &Connection, user: Uuid, assets: &[Uuid], seq: i64, now: i64) -> rusqlite::Result<()> {
    let Some(library) = super::libraries::shared(conn)? else {
        return Ok(());
    };
    let mut contributor = conn.prepare(
        "SELECT a.contributor_id FROM assets a \
         JOIN library_members m ON m.library_id = a.library_id AND m.user_id = a.contributor_id \
         WHERE a.id = ?1 AND a.library_id = ?2 AND a.contributor_id <> ?3",
    )?;
    let mut by_contributor: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for &asset in assets {
        let found = contributor
            .query_row((asset.to_string(), library.to_string(), user.to_string()), |row| uuid(row, 0))
            .optional()?;
        if let Some(found) = found {
            by_contributor.entry(found).or_default().push(asset);
        }
    }
    let mut entry = conn.prepare("INSERT INTO trash_notice_assets (notice_id, asset_id) VALUES (?1, ?2)")?;
    for (contributor, assets) in by_contributor {
        let id = Uuid::now_v7().to_string();
        let count =
            i64::try_from(assets.len()).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        conn.execute(
            "INSERT INTO trash_notices (id, library_id, user_id, trashed_by, asset_count, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (&id, library.to_string(), contributor.to_string(), user.to_string(), count, now),
        )?;
        for asset in assets {
            entry.execute((&id, asset.to_string()))?;
        }
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (seq, contributor.to_string()))?;
    }
    Ok(())
}

/// Takes `assets`, just restored, out of the notices that name them and counts them as restored there.
pub fn restored(conn: &Connection, assets: &[Uuid], seq: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "UPDATE trash_notices SET restored_count = restored_count + 1 \
         WHERE id IN (SELECT notice_id FROM trash_notice_assets WHERE asset_id = ?1)",
    )?;
    for asset in assets {
        if statement.execute([asset.to_string()])? > 0 {
            take_out(conn, *asset, seq)?;
        }
    }
    Ok(())
}

/// Takes `asset` out of the notices that name it, as when it is purged.
pub fn take_out(conn: &Connection, asset: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET notices_seq = ?1 WHERE id IN (SELECT n.user_id FROM trash_notices n \
           JOIN trash_notice_assets t ON t.notice_id = n.id WHERE t.asset_id = ?2)",
        (seq, asset.to_string()),
    )?;
    conn.execute("DELETE FROM trash_notice_assets WHERE asset_id = ?1", [asset.to_string()])?;
    Ok(())
}

/// Deletes the notices `user` has about `library`, which they leave.
pub fn forget_member(conn: &Connection, library: Uuid, user: Uuid) -> rusqlite::Result<()> {
    delete_where(conn, "library_id = ?1 AND user_id = ?2", &[&library.to_string(), &user.to_string()])
}

/// Deletes every notice about `library`, which is dissolved.
pub fn forget_library(conn: &Connection, library: Uuid) -> rusqlite::Result<()> {
    delete_where(conn, "library_id = ?1", &[&library.to_string()])
}

/// Deletes the notices matching `condition` and tells their users.
fn delete_where(conn: &Connection, condition: &str, params: &[&dyn ToSql]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(&format!("SELECT DISTINCT user_id FROM trash_notices WHERE {condition}"))?;
    let users: Vec<String> = statement.query_map(params, |row| row.get(0))?.collect::<Result<_, _>>()?;
    if users.is_empty() {
        return Ok(());
    }
    conn.execute(&format!("DELETE FROM trash_notices WHERE {condition}"), params)?;
    let seq = next_seq(conn)?;
    for user in users {
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (seq, user))?;
    }
    Ok(())
}

/// Notices whose user is a member of their library.
const OWN: &str = "trash_notices n JOIN library_members m ON m.library_id = n.library_id AND m.user_id = n.user_id";

/// Up to `limit` of `user`'s notices after skipping `offset`, newest first, with how many ask for attention.
pub fn list(conn: &Connection, user: Uuid, offset: u32, limit: u16) -> rusqlite::Result<NoticePage> {
    // One snapshot, so the count agrees with the notices.
    let tx = conn.unchecked_transaction()?;
    let user_id = user.to_string();
    let unseen: u32 = tx.query_row(
        &format!(
            "SELECT count(*) FROM {OWN} WHERE n.user_id = ?1 AND n.seen_at IS NULL AND n.restored_count < n.asset_count"
        ),
        [&user_id],
        |row| row.get(0),
    )?;
    let mut statement = tx.prepare(&format!(
        "SELECT n.id, b.id, b.name, n.created_at, n.seen_at, n.asset_count, n.restored_count FROM {OWN} \
         JOIN users b ON b.id = n.trashed_by WHERE n.user_id = ?1 \
         ORDER BY n.created_at DESC, n.id DESC LIMIT ?2 OFFSET ?3"
    ))?;
    let mut notices = statement
        .query_map((&user_id, i64::from(limit) + 1, offset), |row| {
            Ok(TrashNotice {
                id: uuid(row, 0)?,
                trashed_by: LibraryMember { id: uuid(row, 1)?, name: row.get(2)? },
                created_at: time(row, 3)?,
                seen_at: optional_time(row, 4)?,
                count: row.get(5)?,
                restored: row.get(6)?,
                asset_ids: Vec::new(),
                previews: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = notices.len() > usize::from(limit);
    notices.truncate(usize::from(limit));
    // Assets the user no longer sees stay out, as everywhere.
    let visible = "trash_notice_assets t JOIN assets a ON a.id = t.asset_id AND a.primary_resource_id IS NOT NULL \
                   JOIN library_members v ON v.library_id = a.library_id AND v.user_id = ?2 WHERE t.notice_id = ?1";
    let mut ids = tx.prepare(&format!("SELECT a.id FROM {visible} ORDER BY a.id"))?;
    let mut previews = tx.prepare(&format!("SELECT {SUMMARY} FROM {visible} ORDER BY a.id LIMIT {PREVIEWS}"))?;
    for notice in &mut notices {
        let key = (notice.id.to_string(), &user_id);
        notice.asset_ids = ids.query_map(key.clone(), |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
        notice.previews = previews.query_map(key, summary)?.collect::<Result<_, _>>()?;
        for asset in &mut notice.previews {
            add_resources(&tx, asset)?;
        }
    }
    Ok(NoticePage { notices, unseen, has_more })
}

/// Whether `notice` is one of `user`'s.
pub fn is_own(conn: &Connection, user: Uuid, notice: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {OWN} WHERE n.user_id = ?1 AND n.id = ?2)"),
        (user.to_string(), notice.to_string()),
        |row| row.get(0),
    )
}

/// Marks `notices` as seen by `user`; `notice_not_found` when one is not theirs, and then nothing changes.
pub fn mark_seen(conn: &Connection, user: Uuid, notices: &[Uuid], now: i64) -> Result<(), Error> {
    for &notice in notices {
        if !is_own(conn, user, notice)? {
            return Err(Error::not_found("notice_not_found"));
        }
    }
    let mut statement = conn.prepare("UPDATE trash_notices SET seen_at = ?1 WHERE id = ?2 AND seen_at IS NULL")?;
    let mut changed = 0;
    for notice in notices {
        changed += statement.execute((now, notice.to_string()))?;
    }
    if changed > 0 {
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (next_seq(conn)?, user.to_string()))?;
    }
    Ok(())
}

/// Forgets notices seen longer than the trash period ago, and those made that long ago that were never seen but whose
/// assets were all restored. A notice not seen while some of its assets were not restored stays.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let days = super::settings::get(conn)?.trash_days;
    let before = now - i64::from(days) * DAY;
    delete_where(
        conn,
        "seen_at < ?1 OR (seen_at IS NULL AND restored_count = asset_count AND created_at < ?1)",
        &[&before],
    )
}
