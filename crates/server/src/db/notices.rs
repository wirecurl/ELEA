//! Notices that tell a contributor when other members put assets they contributed to the shared library in the trash.
//! Such assets join the contributor's notice that is not seen yet, or start one, so the user is told once however many
//! arrive. Restoring an asset takes it out of its notice, and a notice left empty goes; purging one keeps its entry
//! without the asset. What the user hid from themselves counts nowhere: a notice about nothing else is as if it were
//! not there. A change to a user's notices stores its sequence number on the user.

use std::collections::BTreeMap;

use elea_protocol::{LibraryMember, NoticePage, NoticeSettings, TrashNotice};
use rusqlite::{Connection, OptionalExtension, ToSql};
use uuid::Uuid;

use super::assets::{SUMMARY, complete, optional_time, summary};
use super::sight::{hidden_by, in_library_of, join_seen_by};
use super::{next_seq, time, uuid};
use crate::error::Error;

/// How many assets of a notice it shows.
const PREVIEWS: u16 = 4;
const DAY: i64 = 24 * 60 * 60;
/// The kind of notice about trashed assets, as stored in `notices_off`.
const TRASHED: &str = "trashed";

/// Tells the other contributors of `assets`, which `user` just put in the trash, in their notice not seen yet. Only
/// assets of the shared library count whose contributor is still a member and has not turned these notices off.
pub fn record_trashed(conn: &Connection, user: Uuid, assets: &[Uuid], seq: i64, now: i64) -> rusqlite::Result<()> {
    let Some(library) = super::libraries::shared(conn)? else {
        return Ok(());
    };
    let library = library.to_string();
    let mut contributor = conn.prepare(concat!(
        "SELECT a.contributor_id FROM assets a ",
        join_seen_by!("a", "a.contributor_id"),
        " WHERE a.id = ?1 AND a.library_id = ?2 AND a.contributor_id <> ?3 \
           AND NOT EXISTS (SELECT 1 FROM notices_off o WHERE o.user_id = a.contributor_id AND o.kind = ?4)",
    ))?;
    let mut by_contributor: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for &asset in assets {
        let found = contributor
            .query_row((asset.to_string(), &library, user.to_string(), TRASHED), |row| uuid(row, 0))
            .optional()?;
        if let Some(found) = found {
            by_contributor.entry(found).or_default().push(asset);
        }
    }
    let mut entry = conn.prepare(
        "INSERT INTO trash_notice_assets (notice_id, asset_id, trashed_by, trashed_at) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (contributor, assets) in by_contributor {
        let contributor = contributor.to_string();
        let unseen: Option<String> = conn
            .query_row(
                "SELECT id FROM trash_notices WHERE user_id = ?1 AND library_id = ?2 AND seen_at IS NULL",
                (&contributor, &library),
                |row| row.get(0),
            )
            .optional()?;
        let id = if let Some(id) = unseen {
            conn.execute("UPDATE trash_notices SET updated_at = ?1 WHERE id = ?2", (now, &id))?;
            id
        } else {
            let id = Uuid::now_v7().to_string();
            conn.execute(
                "INSERT INTO trash_notices (id, library_id, user_id, updated_at) VALUES (?1, ?2, ?3, ?4)",
                (&id, &library, &contributor, now),
            )?;
            id
        };
        for asset in assets {
            entry.execute((&id, asset.to_string(), user.to_string(), now))?;
        }
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (seq, &contributor))?;
    }
    Ok(())
}

/// Takes `assets`, just restored, out of the notices that name them; a notice left without assets goes.
pub fn restored(conn: &Connection, assets: &[Uuid], seq: i64) -> rusqlite::Result<()> {
    let mut find = conn.prepare(
        "SELECT n.id, n.user_id FROM trash_notices n JOIN trash_notice_assets t ON t.notice_id = n.id \
         WHERE t.asset_id = ?1",
    )?;
    for asset in assets {
        let Some((notice, user)) = find
            .query_row([asset.to_string()], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .optional()?
        else {
            continue;
        };
        conn.execute("DELETE FROM trash_notice_assets WHERE asset_id = ?1", [asset.to_string()])?;
        conn.execute(
            "DELETE FROM trash_notices WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM trash_notice_assets WHERE notice_id = ?1)",
            [&notice],
        )?;
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (seq, user))?;
    }
    Ok(())
}

/// Keeps `asset`'s entry in its notice without the asset, which is purged, unless the user hid it.
pub fn purged(conn: &Connection, asset: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        concat!(
            "DELETE FROM trash_notice_assets AS t WHERE asset_id = ?1 \
               AND EXISTS (SELECT 1 FROM trash_notices n WHERE n.id = t.notice_id AND ",
            hidden_by!("t.asset_id", "n.user_id"),
            ")",
        ),
        [asset.to_string()],
    )?;
    conn.execute(
        "UPDATE users SET notices_seq = ?1 WHERE id IN (SELECT n.user_id FROM trash_notices n \
           JOIN trash_notice_assets t ON t.notice_id = n.id WHERE t.asset_id = ?2)",
        (seq, asset.to_string()),
    )?;
    conn.execute("UPDATE trash_notice_assets SET asset_id = NULL WHERE asset_id = ?1", [asset.to_string()])?;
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

/// Whether the user of notice `n` is told of its entry `t`: not of an asset they hid.
const TOLD: &str = concat!("(t.asset_id IS NULL OR NOT ", hidden_by!("t.asset_id", "n.user_id"), ")");

/// Notices about something they tell their users, who are members of the library.
const OWN: &str = concat!(
    "trash_notices n ",
    in_library_of!("n.library_id", "n.user_id"),
    " AND EXISTS (SELECT 1 FROM trash_notice_assets t WHERE t.notice_id = n.id AND (t.asset_id IS NULL OR NOT ",
    hidden_by!("t.asset_id", "n.user_id"),
    "))"
);

/// Up to `limit` of `user`'s notices after skipping `offset`, the latest first, with how many are not seen.
pub fn list(conn: &Connection, user: Uuid, offset: u32, limit: u16) -> rusqlite::Result<NoticePage> {
    // One snapshot, so the count agrees with the notices.
    let tx = conn.unchecked_transaction()?;
    let user_id = user.to_string();
    let unseen: u32 = tx.query_row(
        &format!("SELECT count(*) FROM {OWN} WHERE n.user_id = ?1 AND n.seen_at IS NULL"),
        [&user_id],
        |row| row.get(0),
    )?;
    let mut statement = tx.prepare(&format!(
        "SELECT n.id, n.updated_at, n.seen_at, \
           (SELECT count(*) FROM trash_notice_assets t WHERE t.notice_id = n.id AND {TOLD}), \
           (SELECT count(*) FROM trash_notice_assets t WHERE t.notice_id = n.id AND t.asset_id IS NULL) \
         FROM {OWN} WHERE n.user_id = ?1 ORDER BY n.updated_at DESC, n.id DESC LIMIT ?2 OFFSET ?3"
    ))?;
    let mut notices = statement
        .query_map((&user_id, i64::from(limit) + 1, offset), |row| {
            Ok(TrashNotice {
                id: uuid(row, 0)?,
                trashed_by: Vec::new(),
                updated_at: time(row, 1)?,
                seen_at: optional_time(row, 2)?,
                count: row.get(3)?,
                deleted: row.get(4)?,
                asset_ids: Vec::new(),
                previews: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = notices.len() > usize::from(limit);
    notices.truncate(usize::from(limit));
    let mut trashers = tx.prepare(&format!(
        "SELECT u.id, u.name FROM trash_notices n JOIN trash_notice_assets t ON t.notice_id = n.id \
         JOIN users u ON u.id = t.trashed_by WHERE n.id = ?1 AND {TOLD} \
         GROUP BY u.id ORDER BY max(t.trashed_at) DESC, u.name",
    ))?;
    // Assets the user no longer sees stay out, as everywhere.
    let visible = concat!(
        "trash_notice_assets t JOIN assets a ON a.id = t.asset_id AND a.primary_resource_id IS NOT NULL ",
        join_seen_by!("a", "?2"),
        " WHERE t.notice_id = ?1",
    );
    let mut ids = tx.prepare(&format!("SELECT a.id FROM {visible} ORDER BY a.id"))?;
    let mut previews =
        tx.prepare(&format!("SELECT {SUMMARY} FROM {visible} ORDER BY t.trashed_at DESC, a.id LIMIT {PREVIEWS}"))?;
    for notice in &mut notices {
        let id = notice.id.to_string();
        notice.trashed_by = trashers
            .query_map([&id], |row| Ok(LibraryMember { id: uuid(row, 0)?, name: row.get(1)? }))?
            .collect::<Result<_, _>>()?;
        notice.asset_ids = ids.query_map((&id, &user_id), |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
        notice.previews = previews.query_map((&id, &user_id), summary)?.collect::<Result<_, _>>()?;
        for asset in &mut notice.previews {
            complete(&tx, user, asset)?;
        }
    }
    let alerts = super::alerts::list(&tx, user)?;
    let albums = super::album_members::notices(&tx, user)?;
    let guests = super::guests::notices(&tx, user)?;
    Ok(NoticePage { notices, unseen, alerts, albums, guests, has_more })
}

/// Whether `notice` is one of `user`'s.
pub fn is_own(conn: &Connection, user: Uuid, notice: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {OWN} WHERE n.user_id = ?1 AND n.id = ?2)"),
        (user.to_string(), notice.to_string()),
        |row| row.get(0),
    )
}

/// Marks `ids`, notices of any kind and alerts, as seen by `user`; `notice_not_found` when one is not theirs, and then nothing
/// changes.
pub fn mark_seen(conn: &Connection, user: Uuid, ids: &[Uuid], now: i64) -> Result<(), Error> {
    let mut statement = conn.prepare("UPDATE trash_notices SET seen_at = ?1 WHERE id = ?2 AND seen_at IS NULL")?;
    let mut changed = false;
    for &id in ids {
        if is_own(conn, user, id)? {
            changed |= statement.execute((now, id.to_string()))? > 0;
        } else if super::alerts::is_own(conn, user, id)? {
            changed |= super::alerts::mark_seen(conn, user, id, now)?;
        } else if super::album_members::is_notice(conn, user, id)? {
            changed |= super::album_members::mark_seen(conn, id, now)?;
        } else if super::guests::is_notice(conn, user, id)? {
            changed |= super::guests::mark_seen(conn, id, now)?;
        } else {
            return Err(Error::not_found("notice_not_found"));
        }
    }
    if changed {
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (next_seq(conn)?, user.to_string()))?;
    }
    Ok(())
}

/// Which kinds of notice `user` gets.
pub fn settings(conn: &Connection, user: Uuid) -> rusqlite::Result<NoticeSettings> {
    let off: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM notices_off WHERE user_id = ?1 AND kind = ?2)",
        (user.to_string(), TRASHED),
        |row| row.get(0),
    )?;
    Ok(NoticeSettings { trashed: !off })
}

/// Sets which kinds of notice `user` gets; a kind turned off has its notices marked as seen.
pub fn set_settings(conn: &Connection, user: Uuid, settings: NoticeSettings, now: i64) -> rusqlite::Result<()> {
    let user_id = user.to_string();
    let changed = if settings.trashed {
        conn.execute("DELETE FROM notices_off WHERE user_id = ?1 AND kind = ?2", (&user_id, TRASHED))? > 0
    } else {
        let off =
            conn.execute("INSERT OR IGNORE INTO notices_off (user_id, kind) VALUES (?1, ?2)", (&user_id, TRASHED))?;
        if off > 0 {
            conn.execute(
                "UPDATE trash_notices SET seen_at = ?1 WHERE user_id = ?2 AND seen_at IS NULL",
                (now, &user_id),
            )?;
        }
        off > 0
    };
    if changed {
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (next_seq(conn)?, &user_id))?;
    }
    Ok(())
}

/// Forgets notices seen longer than the trash period ago. A notice not seen stays.
pub fn prune(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let days = super::settings::get(conn)?.trash_days;
    let before = now - i64::from(days) * DAY;
    super::album_members::prune_notices(conn, before)?;
    super::guests::prune_notices(conn, before)?;
    delete_where(conn, "seen_at < ?1", &[&before])
}
