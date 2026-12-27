//! What users hide from themselves. [`super::sight`] leaves the marks out of everything a user sees; here they are set
//! and taken away, and here alone is what stands behind them told.
//!
//! A mark is one person's: nothing about the asset changes, and nobody else learns of it. What shows the same picture
//! is hidden together: the assets of a stack, and those with the same file, such as a personal copy of a shared photo.
//! What joins them later, as another shot of a burst or the same file from somebody else, follows by itself.

use std::collections::BTreeSet;

use axum::http::StatusCode;
use elea_protocol::{HiddenAsset, InTrash, LibraryMember, TimelineScope};
use rusqlite::{Connection, named_params};
use uuid::Uuid;

use super::sight::{Libraries, hidden_by, in_library_of};
use super::timeline::{MONTH_ORDER, UNSTACKED, timeline_asset};
use super::{next_seq, time, uuid};
use crate::error::Error;

const DAY: i64 = 24 * 60 * 60;
/// How long a command that hid something can be undone without proving who one is, in seconds: as long as whoever hid
/// it is likely still there.
const UNDOABLE: i64 = 5 * 60;

/// What the marks of one command have in common.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    command: String,
    hidden_at: i64,
}

/// `user` hides the assets, which they see, with all that goes with them.
pub fn hide(conn: &Connection, user: Uuid, command: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    super::assets::check_editable(conn, user, assets)?;
    mark(conn, user, &together(conn, user, assets)?, &Mark { command: command.to_string(), hidden_at: now })?;
    Ok(())
}

/// Shows `user` again what `command` of theirs hid, as long as that is [`UNDOABLE`].
pub fn undo(conn: &Connection, user: Uuid, command: Uuid, now: i64) -> Result<(), Error> {
    let mut statement = conn.prepare(
        "SELECT asset_id FROM hidden_assets WHERE user_id = ?1 AND command_id = ?2 AND hidden_at > ?3 ORDER BY asset_id",
    )?;
    let assets: Vec<Uuid> = statement
        .query_map((user.to_string(), command.to_string(), now - UNDOABLE), |row| uuid(row, 0))?
        .collect::<Result<_, _>>()?;
    if assets.is_empty() {
        return Err(Error::not_found("hiding_not_found"));
    }
    Ok(unmark(conn, user, &assets, now)?)
}

/// `user` hides the assets no more, nor what goes with them.
pub fn unhide(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> Result<(), Error> {
    check(conn, user, assets)?;
    let assets: Vec<Uuid> = together(conn, user, assets)?.into_iter().collect();
    Ok(unmark(conn, user, &assets, now)?)
}

/// Whether `user` hides the asset, which is in a library of theirs.
pub fn is_hidden(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM assets a ",
            in_library_of!("a.library_id", "?2"),
            " WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND ",
            hidden_by!("a.id", "?2"),
            ")",
        ),
        (asset.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Refuses with `assets_not_found` unless `user` hides every asset.
pub fn check(conn: &Connection, user: Uuid, assets: &[Uuid]) -> Result<(), Error> {
    let mut missing = Vec::new();
    for &asset in assets {
        if !is_hidden(conn, user, asset)? {
            missing.push(asset);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(Error::Assets {
        status: StatusCode::NOT_FOUND,
        code: "assets_not_found",
        message: "some assets are not among the hidden ones",
        asset_ids: missing,
    })
}

/// The assets beside `?1` that show the same: those of its stack and those with its file, in whatever library. The file
/// is that of [`super::timeline`]: the primary one of either among those of the other.
const BESIDE: &str = "SELECT o.id FROM assets a JOIN assets o ON o.stack_id = a.stack_id WHERE a.id = ?1 \
     UNION SELECT r.asset_id FROM assets a JOIN resources p ON p.id = a.primary_resource_id \
       JOIN resources r ON r.blob_sha256 = p.blob_sha256 WHERE a.id = ?1 \
     UNION SELECT o.id FROM resources r JOIN resources p ON p.blob_sha256 = r.blob_sha256 \
       JOIN assets o ON o.id = p.asset_id AND o.primary_resource_id = p.id WHERE r.asset_id = ?1";

/// The assets with all that goes with them in the libraries of `user`.
fn together(conn: &Connection, user: Uuid, assets: &[Uuid]) -> rusqlite::Result<BTreeSet<Uuid>> {
    let user = user.to_string();
    let mut statement = conn.prepare(&format!(
        "SELECT x.id FROM assets x {} WHERE x.id IN ({BESIDE})",
        in_library_of!("x.library_id", "?2")
    ))?;
    let mut found: BTreeSet<Uuid> = assets.iter().copied().collect();
    let mut open = assets.to_vec();
    while let Some(asset) = open.pop() {
        for beside in statement.query_map((asset.to_string(), &user), |row| uuid(row, 0))? {
            let beside = beside?;
            if found.insert(beside) {
                open.push(beside);
            }
        }
    }
    Ok(found)
}

fn mark(conn: &Connection, user: Uuid, assets: &BTreeSet<Uuid>, mark: &Mark) -> rusqlite::Result<()> {
    let (id, seq) = (user.to_string(), next_seq(conn)?);
    let mut hide = conn.prepare(
        "INSERT INTO hidden_assets (user_id, asset_id, command_id, hidden_at, seq) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT DO NOTHING",
    )?;
    let mut forget = conn.prepare("DELETE FROM unhidden_assets WHERE user_id = ?1 AND asset_id = ?2")?;
    let mut hidden = Vec::new();
    for asset in assets {
        if hide.execute((&id, asset.to_string(), &mark.command, mark.hidden_at, seq))? > 0 {
            forget.execute((&id, asset.to_string()))?;
            hidden.push(*asset);
        }
    }
    albums_changed(conn, user, &hidden, seq)
}

fn unmark(conn: &Connection, user: Uuid, assets: &[Uuid], now: i64) -> rusqlite::Result<()> {
    let (id, seq) = (user.to_string(), next_seq(conn)?);
    let mut show = conn.prepare("DELETE FROM hidden_assets WHERE user_id = ?1 AND asset_id = ?2")?;
    let mut tell =
        conn.prepare("INSERT INTO unhidden_assets (user_id, asset_id, seq, created_at) VALUES (?1, ?2, ?3, ?4)")?;
    let mut shown = Vec::new();
    for asset in assets {
        if show.execute((&id, asset.to_string()))? > 0 {
            tell.execute((&id, asset.to_string(), seq, now))?;
            shown.push(*asset);
        }
    }
    albums_changed(conn, user, &shown, seq)
}

/// Tells those who share an album with `user` when it lost or got back what `user` added.
fn albums_changed(conn: &Connection, user: Uuid, assets: &[Uuid], seq: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT album_id FROM album_assets WHERE asset_id = ?1 AND added_by = ?2")?;
    let mut albums = BTreeSet::new();
    for asset in assets {
        for album in statement.query_map((asset.to_string(), user.to_string()), |row| uuid(row, 0))? {
            albums.insert(album?);
        }
    }
    for album in albums {
        super::album_members::touch(conn, album, seq)?;
    }
    Ok(())
}

/// Hides the asset, which is new, in another library or in another stack, from those who hid what goes with it, and
/// with it what it brings together.
pub(super) fn settle(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    if !conn.query_row("SELECT EXISTS (SELECT 1 FROM hidden_assets)", [], |row| row.get(0))? {
        return Ok(());
    }
    let mut statement = conn.prepare(&format!(
        "SELECT h.user_id, h.command_id, max(h.hidden_at) FROM hidden_assets h JOIN assets x ON x.id = ?1 {} \
         WHERE h.asset_id = ?1 OR h.asset_id IN ({BESIDE}) GROUP BY h.user_id",
        in_library_of!("x.library_id", "h.user_id"),
    ))?;
    let hiding = statement
        .query_map([asset.to_string()], |row| {
            Ok((uuid(row, 0)?, Mark { command: row.get(1)?, hidden_at: row.get(2)? }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (user, given) in hiding {
        mark(conn, user, &together(conn, user, &[asset])?, &given)?;
    }
    Ok(())
}

/// Hides from `user`, who sees more than before, what goes with all they hid.
pub fn settle_user(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    let mut statement =
        conn.prepare("SELECT asset_id, command_id, hidden_at FROM hidden_assets WHERE user_id = ?1 ORDER BY asset_id")?;
    let marks = statement
        .query_map([user.to_string()], |row| {
            Ok((uuid(row, 0)?, Mark { command: row.get(1)?, hidden_at: row.get(2)? }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut settled = BTreeSet::new();
    for (asset, given) in marks {
        if !settled.contains(&asset) {
            let assets = together(conn, user, &[asset])?;
            mark(conn, user, &assets, &given)?;
            settled.extend(assets);
        }
    }
    Ok(())
}

/// Up to `limit` of what `user` hid after skipping `offset`, the newest photos first, and whether more follow. Of a
/// photo that is in the shared library too, the personal copy is left out, as in the timeline.
pub fn list(
    conn: &Connection,
    user: Uuid,
    offset: u32,
    limit: u16,
    now: i64,
) -> rusqlite::Result<(Vec<HiddenAsset>, bool)> {
    const REST: usize = super::timeline::COLUMNS;
    let libraries = Libraries::of(conn, user, TimelineScope::All)?;
    let mut statement = conn.prepare(&format!(
        "SELECT {columns}, u.id, u.name, a.trashed_at + :kept FROM hidden_assets i JOIN assets a ON a.id = i.asset_id \
           LEFT JOIN users u ON u.id = a.trashed_by \
         WHERE i.user_id = :viewer AND a.library_id IN (:personal, :shared) AND a.primary_resource_id IS NOT NULL \
           AND NOT (a.library_id = :personal AND EXISTS ( \
             SELECT 1 FROM resources p CROSS JOIN resources r ON r.blob_sha256 = p.blob_sha256 \
             CROSS JOIN assets s ON s.id = r.asset_id \
             WHERE p.id = a.primary_resource_id AND s.library_id = :shared AND s.primary_resource_id IS NOT NULL \
               AND (s.trashed_at IS NULL) = (a.trashed_at IS NULL))) \
         ORDER BY {MONTH_ORDER} LIMIT :limit OFFSET :offset",
        columns = super::timeline::columns_of(UNSTACKED),
    ))?;
    let mut hidden = statement
        .query_map(
            named_params! {
                ":viewer": libraries.viewer(),
                ":personal": libraries.personal(),
                ":shared": libraries.shared(),
                ":kept": super::trash::trash_days(conn)? * DAY,
                ":limit": i64::from(limit) + 1,
                ":offset": offset,
            },
            |row| {
                let trash = match row.get::<_, Option<i64>>(REST + 2)? {
                    Some(expires_at) => Some(InTrash {
                        trashed_by: LibraryMember { id: uuid(row, REST)?, name: row.get(REST + 1)? },
                        expires_at: time(row, REST + 2)?,
                        days_left: super::trash::days_left(expires_at, now),
                    }),
                    None => None,
                };
                Ok(HiddenAsset { asset: timeline_asset(row)?, trash })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = hidden.len() > usize::from(limit);
    hidden.truncate(usize::from(limit));
    Ok((hidden, has_more))
}
