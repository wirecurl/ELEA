//! The users an album is shared with, and the notices that tell them so. What a member added goes with them when they
//! leave or are taken out.

use elea_protocol::{AlbumMember, AlbumMemberRole, AlbumMemberUpdate, AlbumNotice, AlbumSharing, LibraryMember};
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::album_access::{ALBUMS, shown};
use super::assets::optional_time;
use super::{album_rules, albums, next_seq, time, unknown, uuid};
use crate::error::Error;

fn stored(role: AlbumMemberRole) -> &'static str {
    match role {
        AlbumMemberRole::Contributor => "contributor",
        AlbumMemberRole::Viewer => "viewer",
    }
}

fn role(row: &Row<'_>, index: usize) -> rusqlite::Result<AlbumMemberRole> {
    let text: String = row.get(index)?;
    match text.as_str() {
        "contributor" => Ok(AlbumMemberRole::Contributor),
        "viewer" => Ok(AlbumMemberRole::Viewer),
        _ => Err(unknown(index, &text)),
    }
}

/// Marks a shared album as changed at `seq` for its owner and its members.
pub(super) fn touch(conn: &Connection, album: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE users SET shared_albums_seq = ?1 WHERE id IN (SELECT user_id FROM album_members WHERE album_id = ?2 \
           UNION ALL SELECT s.user_id FROM albums s JOIN album_members p ON p.album_id = s.id WHERE s.id = ?2)",
        (seq, album.to_string()),
    )?;
    Ok(())
}

/// The latest change of a shared album `user` belongs to and of the assets in it, which may be in libraries they do not
/// see.
pub(super) fn latest(conn: &Connection, user: Uuid) -> rusqlite::Result<i64> {
    conn.query_row(
        &format!(
            "SELECT max((SELECT shared_albums_seq FROM users WHERE id = ?1), \
               ifnull((SELECT max(a.seq) FROM ({ALBUMS}) s JOIN album_assets e ON e.album_id = s.id \
                 JOIN assets a ON a.id = e.asset_id \
                 WHERE EXISTS (SELECT 1 FROM album_members p WHERE p.album_id = s.id)), 0))"
        ),
        [user.to_string()],
        |row| row.get(0),
    )
}

/// Who the album is shared with, as `user`, who reaches it, sees it.
pub fn sharing(conn: &Connection, user: Uuid, album: Uuid) -> rusqlite::Result<AlbumSharing> {
    let mut statement = conn.prepare(&format!(
        "SELECT u.id, u.name, p.role, p.added_at, (SELECT count(*) FROM {} AND e.added_by = p.user_id) \
         FROM album_members p JOIN users u ON u.id = p.user_id WHERE p.album_id = ?2 ORDER BY u.name COLLATE NOCASE, u.id",
        shown("?2")
    ))?;
    let members = statement
        .query_map((user.to_string(), album.to_string()), |row| {
            Ok(AlbumMember {
                user: LibraryMember { id: uuid(row, 0)?, name: row.get(1)? },
                role: role(row, 2)?,
                added_at: time(row, 3)?,
                asset_count: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    conn.query_row(
        "SELECT o.id, o.name, s.allow_downloads FROM albums s JOIN users o ON o.id = s.user_id WHERE s.id = ?1",
        [album.to_string()],
        |row| {
            Ok(AlbumSharing {
                owner: LibraryMember { id: uuid(row, 0)?, name: row.get(1)? },
                members,
                allow_downloads: row.get(2)?,
            })
        },
    )
}

/// Lets members of the album download originals, or no longer.
pub fn set_downloads(conn: &Connection, album: Uuid, allowed: bool) -> rusqlite::Result<()> {
    let changed = conn.execute(
        "UPDATE albums SET allow_downloads = ?1 WHERE id = ?2 AND allow_downloads <> ?1",
        (allowed, album.to_string()),
    )?;
    if changed > 0 { touch(conn, album, next_seq(conn)?) } else { Ok(()) }
}

/// The owner of the album shares it with `user`, who is told, or changes the role `user` has in it. Refuses with
/// `user_not_found` when there is no such user or they are disabled.
pub fn set(conn: &Connection, album: Uuid, user: Uuid, member: AlbumMemberUpdate, now: i64) -> Result<(), Error> {
    if member.role == AlbumMemberRole::Contributor {
        album_rules::check_by_hand(conn, album)?;
    }
    let ids = (album.to_string(), user.to_string());
    let current: Option<String> = conn
        .query_row("SELECT role FROM album_members WHERE album_id = ?1 AND user_id = ?2", (&ids.0, &ids.1), |row| {
            row.get(0)
        })
        .optional()?;
    let role = stored(member.role);
    match current {
        Some(current) if current == role => return Ok(()),
        Some(_) => {
            conn.execute(
                "UPDATE album_members SET role = ?3 WHERE album_id = ?1 AND user_id = ?2",
                (&ids.0, &ids.1, role),
            )?;
        }
        None => {
            if albums::owner(conn, album)? == user {
                return Err(Error::invalid_request("the album is the user's own"));
            }
            let enabled: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND disabled_at IS NULL)",
                [&ids.1],
                |row| row.get(0),
            )?;
            if !enabled {
                return Err(Error::not_found("user_not_found"));
            }
            album_rules::check_handing_out(conn, album, member.accepts_future_photos)?;
            conn.execute(
                "INSERT INTO album_members (album_id, user_id, role, added_at, notice_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                (&ids.0, &ids.1, role, now, Uuid::now_v7().to_string()),
            )?;
        }
    }
    touch(conn, album, next_seq(conn)?)?;
    Ok(())
}

/// Ends the membership of `user`, taking out what they added; `false` when they are no member.
pub fn remove(conn: &Connection, album: Uuid, user: Uuid, now: i64) -> rusqlite::Result<bool> {
    // Before the member is gone, so they and the owner hear of it.
    touch(conn, album, next_seq(conn)?)?;
    let removed = conn.execute(
        "DELETE FROM album_members WHERE album_id = ?1 AND user_id = ?2",
        (album.to_string(), user.to_string()),
    )?;
    if removed > 0 {
        albums::remove_added_by(conn, album, user, now)?;
    }
    Ok(removed > 0)
}

/// The notices about albums shared with `user`, the latest first.
pub(super) fn notices(conn: &Connection, user: Uuid) -> rusqlite::Result<Vec<AlbumNotice>> {
    let mut statement = conn.prepare(
        "SELECT p.notice_id, s.id, s.name, o.id, o.name, p.role, p.added_at, p.notice_seen_at \
         FROM album_members p JOIN albums s ON s.id = p.album_id JOIN users o ON o.id = s.user_id \
         WHERE p.user_id = ?1 AND p.notice_id IS NOT NULL AND o.disabled_at IS NULL \
         ORDER BY p.added_at DESC, p.notice_id DESC",
    )?;
    statement
        .query_map([user.to_string()], |row| {
            Ok(AlbumNotice {
                id: uuid(row, 0)?,
                album_id: uuid(row, 1)?,
                name: row.get(2)?,
                owner: LibraryMember { id: uuid(row, 3)?, name: row.get(4)? },
                role: role(row, 5)?,
                created_at: time(row, 6)?,
                seen_at: optional_time(row, 7)?,
            })
        })?
        .collect()
}

/// Whether `notice` is one of `user`'s about a shared album.
pub(super) fn is_notice(conn: &Connection, user: Uuid, notice: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM album_members WHERE user_id = ?1 AND notice_id = ?2)",
        (user.to_string(), notice.to_string()),
        |row| row.get(0),
    )
}

pub(super) fn mark_seen(conn: &Connection, notice: Uuid, now: i64) -> rusqlite::Result<bool> {
    let seen = conn.execute(
        "UPDATE album_members SET notice_seen_at = ?1 WHERE notice_id = ?2 AND notice_seen_at IS NULL",
        (now, notice.to_string()),
    )?;
    Ok(seen > 0)
}

/// Forgets notices seen before `before`; the memberships stay.
pub(super) fn prune_notices(conn: &Connection, before: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT DISTINCT user_id FROM album_members WHERE notice_seen_at < ?1")?;
    let users: Vec<String> = statement.query_map([before], |row| row.get(0))?.collect::<Result<_, _>>()?;
    if users.is_empty() {
        return Ok(());
    }
    conn.execute(
        "UPDATE album_members SET notice_id = NULL, notice_seen_at = NULL WHERE notice_seen_at < ?1",
        [before],
    )?;
    let seq = next_seq(conn)?;
    for user in users {
        conn.execute("UPDATE users SET notices_seq = ?1 WHERE id = ?2", (seq, user))?;
    }
    Ok(())
}
