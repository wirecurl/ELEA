//! Suggested duplicates: which assets the finder checked and the groups it suggests.
//!
//! A personal asset is in at most one open group; an asset of the shared library in at most one open `similar` group,
//! besides being the shared side of personal copies. A group shows the members that are visible, not in the trash and
//! in its library, or for a personal copy in the shared library.

use elea_media::{MediaKind, PerceptualHash};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::uuid;
use crate::duplicates::{Candidate, Moment, Shot, colours, matches};

/// The most assets a group holds; one more that matches is left out rather than suggested with all of them.
const MAX_GROUP: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// The same photo in different files of one library.
    Similar,
    /// A personal asset and the assets of the shared library that hold its primary file.
    PersonalCopy,
}

impl GroupKind {
    fn name(self) -> &'static str {
        match self {
            Self::Similar => "similar",
            Self::PersonalCopy => "personal_copy",
        }
    }
}

/// An asset the finder has not looked at with its current hash and library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unchecked {
    pub asset: Uuid,
    pub library: Uuid,
    pub kind: MediaKind,
    pub phash: PerceptualHash,
}

fn phash(row: &Row<'_>, index: usize) -> rusqlite::Result<PerceptualHash> {
    Ok(PerceptualHash(u64::from_be_bytes(row.get::<_, i64>(index)?.to_be_bytes())))
}

fn stored(phash: PerceptualHash) -> i64 {
    i64::from_be_bytes(phash.0.to_be_bytes())
}

/// Up to `limit` visible assets outside the trash with a perceptual hash that are unchecked, oldest first.
pub fn unchecked(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Unchecked>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.library_id, a.kind, a.phash FROM assets a LEFT JOIN duplicate_checks c ON c.asset_id = a.id \
         WHERE a.phash IS NOT NULL AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
           AND (c.asset_id IS NULL OR c.phash <> a.phash OR c.library_id <> a.library_id) \
         ORDER BY a.id LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            Ok(Unchecked {
                asset: uuid(row, 0)?,
                library: uuid(row, 1)?,
                kind: super::assets::kind(row, 2)?,
                phash: phash(row, 3)?,
            })
        })?
        .collect()
}

/// The kind and perceptual hash of every visible asset of `library` outside the trash that has one.
pub fn hashes(conn: &Connection, library: Uuid) -> rusqlite::Result<Vec<(Uuid, MediaKind, PerceptualHash)>> {
    let mut statement = conn.prepare(
        "SELECT id, kind, phash FROM assets WHERE library_id = ?1 AND phash IS NOT NULL \
         AND primary_resource_id IS NOT NULL AND trashed_at IS NULL",
    )?;
    statement
        .query_map([library.to_string()], |row| Ok((uuid(row, 0)?, super::assets::kind(row, 1)?, phash(row, 2)?)))?
        .collect()
}

/// The asset as the finder compares it, with its library, while it is visible, outside the trash and hashed.
fn candidate(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<(Uuid, Candidate)>> {
    conn.query_row(
        "SELECT a.library_id, a.kind, a.phash, a.width, a.height, a.duration_ms, a.captured_local, a.captured_nanos, \
           a.captured_offset, a.capture_source, a.burst_id, a.stack_id, a.thumbhash, p.blob_sha256, \
           coalesce(p.camera_serial, p.camera_make || ' ' || p.camera_model, p.camera_model), p.image_number, \
           p.image_unique_id, p.content_id \
         FROM assets a JOIN resources p ON p.id = a.primary_resource_id \
         WHERE a.id = ?1 AND a.trashed_at IS NULL AND a.phash IS NOT NULL",
        [asset.to_string()],
        |row| {
            let source: Option<String> = row.get(9)?;
            let moment = match (row.get::<_, Option<i64>>(6)?, source.as_deref()) {
                (Some(local), Some("offset" | "gps" | "local")) => Some(Moment {
                    local,
                    nanos: u32::try_from(row.get::<_, i64>(7)?)
                        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(7, Type::Integer, error.into()))?,
                    offset: row.get(8)?,
                }),
                _ => None,
            };
            let candidate = Candidate {
                id: asset,
                kind: super::assets::kind(row, 1)?,
                phash: phash(row, 2)?,
                width: row.get(3)?,
                height: row.get(4)?,
                duration_ms: super::assets::optional_unsigned(row, 5)?,
                moment,
                burst_id: row.get(10)?,
                stack_id: super::assets::optional_uuid(row, 11)?,
                colours: row.get::<_, Option<Vec<u8>>>(12)?.as_deref().and_then(colours),
                primary_sha256: row.get(13)?,
                shot: Shot {
                    camera: row.get(14)?,
                    image_number: row.get(15)?,
                    image_unique_id: row.get(16)?,
                    content_id: row.get(17)?,
                },
            };
            Ok((uuid(row, 0)?, candidate))
        },
    )
    .optional()
}

/// Looks at an asset the finder read as `unchecked`, comparing it with the assets of its library whose hash was close
/// (`nearby`), and records the check. An asset whose hash or library changed since is left for the next run.
pub fn check(conn: &Connection, unchecked: &Unchecked, nearby: &[Uuid], now: i64) -> rusqlite::Result<()> {
    let Some((library, own)) = candidate(conn, unchecked.asset)? else {
        return Ok(());
    };
    if library != unchecked.library || own.phash != unchecked.phash {
        return Ok(());
    }
    leave_open_groups(conn, own.id)?;
    personal_copies(conn, own.id, now)?;
    if !in_personal_copy(conn, own.id)? {
        similar(conn, &own, library, nearby, now)?;
    }
    conn.execute(
        "INSERT INTO duplicate_checks (asset_id, phash, library_id, checked_at) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (asset_id) DO UPDATE SET phash = excluded.phash, library_id = excluded.library_id, \
           checked_at = excluded.checked_at",
        (own.id.to_string(), stored(own.phash), library.to_string(), now),
    )?;
    Ok(())
}

/// Groups `own` with the assets of `nearby` it matches, closest first: it joins the group of the first one when it
/// matches all of that group, or starts a group that takes in the others matching every member.
fn similar(conn: &Connection, own: &Candidate, library: Uuid, nearby: &[Uuid], now: i64) -> rusqlite::Result<()> {
    let mut others = Vec::new();
    for &id in nearby {
        if let Some((their_library, other)) = candidate(conn, id)?
            && their_library == library
            && other.id != own.id
            && matches(own, &other)
            && !in_personal_copy(conn, id)?
            && !resolved_together(conn, own.id, id)?
        {
            others.push(other);
        }
    }
    others.sort_by_key(|other| (own.phash.distance(other.phash), other.id));
    let matched = |id: &Uuid| others.iter().find(|other| other.id == *id);
    let mut group: Option<(Uuid, Vec<Uuid>)> = None;
    for other in &others {
        match (&mut group, open_group(conn, other.id, GroupKind::Similar)?) {
            (None, None) => {
                let id = create_group(conn, library, GroupKind::Similar, &[own.id, other.id], now)?;
                group = Some((id, vec![own.id, other.id]));
            }
            (None, Some((id, mut members))) => {
                if members.len() < MAX_GROUP && members.iter().all(|member| matched(member).is_some()) {
                    add_member(conn, id, own.id)?;
                    members.push(own.id);
                    group = Some((id, members));
                }
            }
            (Some((id, members)), None) => {
                let fits = members.len() < MAX_GROUP
                    && members
                        .iter()
                        .filter(|member| **member != own.id)
                        .all(|member| matched(member).is_some_and(|member| matches(other, member)));
                if fits && !resolved_with_any(conn, other.id, members)? {
                    add_member(conn, *id, other.id)?;
                    members.push(other.id);
                }
            }
            (Some(_), Some(_)) => {}
        }
    }
    Ok(())
}

/// Suggests removing the personal copies the asset is part of: as a personal asset whose primary file the shared
/// library holds, or as an asset of the shared library holding the primary file of a member's personal asset.
fn personal_copies(conn: &Connection, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "SELECT u.id, u.library_id, s.id FROM assets u \
         JOIN resources p ON p.id = u.primary_resource_id \
         JOIN libraries pl ON pl.id = u.library_id AND pl.kind = 'personal' \
         JOIN libraries sl ON sl.kind = 'shared' \
         JOIN library_members m ON m.library_id = sl.id AND m.user_id = pl.owner_id \
         JOIN resources r ON r.blob_sha256 = p.blob_sha256 \
         JOIN assets s ON s.id = r.asset_id AND s.library_id = sl.id \
         WHERE u.id = ?1 AND u.trashed_at IS NULL AND s.primary_resource_id IS NOT NULL AND s.trashed_at IS NULL \
         UNION \
         SELECT u.id, u.library_id, s.id FROM assets s \
         JOIN libraries sl ON sl.id = s.library_id AND sl.kind = 'shared' \
         JOIN resources r ON r.asset_id = s.id \
         JOIN resources p ON p.blob_sha256 = r.blob_sha256 \
         JOIN assets u ON u.id = p.asset_id AND u.primary_resource_id = p.id \
         JOIN libraries pl ON pl.id = u.library_id AND pl.kind = 'personal' \
         JOIN library_members m ON m.library_id = sl.id AND m.user_id = pl.owner_id \
         WHERE s.id = ?1 AND s.primary_resource_id IS NOT NULL AND s.trashed_at IS NULL AND u.trashed_at IS NULL \
         ORDER BY 1, 3",
    )?;
    let pairs: Vec<(Uuid, Uuid, Uuid)> = statement
        .query_map([asset.to_string()], |row| Ok((uuid(row, 0)?, uuid(row, 1)?, uuid(row, 2)?)))?
        .collect::<Result<_, _>>()?;
    for (personal, library, shared) in pairs {
        if resolved_together(conn, personal, shared)? {
            continue;
        }
        match open_group(conn, personal, GroupKind::PersonalCopy)? {
            Some((_, members)) if members.contains(&shared) => {}
            Some((id, _)) => add_member(conn, id, shared)?,
            None => {
                leave_open_groups(conn, personal)?;
                create_group(conn, library, GroupKind::PersonalCopy, &[personal, shared], now)?;
            }
        }
    }
    Ok(())
}

/// Whether the asset is the personal side of an open personal copy.
fn in_personal_copy(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
         JOIN assets a ON a.id = d.asset_id \
         WHERE d.asset_id = ?1 AND g.status = 'open' AND g.kind = 'personal_copy' AND a.library_id = g.library_id)",
        [asset.to_string()],
        |row| row.get(0),
    )
}

fn resolved_with_any(conn: &Connection, asset: Uuid, members: &[Uuid]) -> rusqlite::Result<bool> {
    for &member in members {
        if member != asset && resolved_together(conn, asset, member)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a dismissed or merged group holds both assets, so they are not suggested together again.
fn resolved_together(conn: &Connection, a: Uuid, b: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM duplicate_members x JOIN duplicate_members y ON y.group_id = x.group_id \
         JOIN duplicate_groups g ON g.id = x.group_id \
         WHERE x.asset_id = ?1 AND y.asset_id = ?2 AND g.status <> 'open')",
        (a.to_string(), b.to_string()),
        |row| row.get(0),
    )
}

/// The open group of `kind` in which the asset is shown, with the members it shows.
fn open_group(conn: &Connection, asset: Uuid, kind: GroupKind) -> rusqlite::Result<Option<(Uuid, Vec<Uuid>)>> {
    let group = conn
        .query_row(
            "SELECT g.id FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
             JOIN assets a ON a.id = d.asset_id \
             WHERE d.asset_id = ?1 AND g.status = 'open' AND g.kind = ?2 \
               AND (a.library_id = g.library_id OR g.kind = 'personal_copy')",
            (asset.to_string(), kind.name()),
            |row| uuid(row, 0),
        )
        .optional()?;
    let Some(group) = group else {
        return Ok(None);
    };
    let mut statement = conn.prepare(
        "SELECT a.id FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
         JOIN assets a ON a.id = d.asset_id \
         WHERE d.group_id = ?1 AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
           AND (a.library_id = g.library_id OR g.kind = 'personal_copy') \
         ORDER BY a.id",
    )?;
    let members = statement.query_map([group.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    Ok(Some((group, members)))
}

fn create_group(
    conn: &Connection,
    library: Uuid,
    kind: GroupKind,
    members: &[Uuid],
    now: i64,
) -> rusqlite::Result<Uuid> {
    let id = Uuid::now_v7();
    conn.execute(
        "INSERT INTO duplicate_groups (id, library_id, kind, status, created_at) VALUES (?1, ?2, ?3, 'open', ?4)",
        (id.to_string(), library.to_string(), kind.name(), now),
    )?;
    for &member in members {
        add_member(conn, id, member)?;
    }
    Ok(id)
}

fn add_member(conn: &Connection, group: Uuid, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO duplicate_members (group_id, asset_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        (group.to_string(), asset.to_string()),
    )?;
    Ok(())
}

/// Takes the asset out of every open group; a group left with fewer than two members goes.
fn leave_open_groups(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    leave(conn, asset, "AND g.status = 'open'")
}

/// Takes the asset out of the groups the condition on `g` selects and deletes those left with fewer than two members.
fn leave(conn: &Connection, asset: Uuid, condition: &str) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(&format!(
        "SELECT g.id FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
         WHERE d.asset_id = ?1 {condition}"
    ))?;
    let groups: Vec<Uuid> = statement.query_map([asset.to_string()], |row| uuid(row, 0))?.collect::<Result<_, _>>()?;
    for group in groups {
        conn.execute(
            "DELETE FROM duplicate_members WHERE group_id = ?1 AND asset_id = ?2",
            (group.to_string(), asset.to_string()),
        )?;
        let left: i64 =
            conn.query_row("SELECT count(*) FROM duplicate_members WHERE group_id = ?1", [group.to_string()], |row| {
                row.get(0)
            })?;
        if left < 2 {
            conn.execute("DELETE FROM duplicate_members WHERE group_id = ?1", [group.to_string()])?;
            conn.execute("DELETE FROM duplicate_groups WHERE id = ?1", [group.to_string()])?;
        }
    }
    Ok(())
}

/// Removes what the finder knows about an asset that is purged.
pub fn forget(conn: &Connection, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM duplicate_checks WHERE asset_id = ?1", [asset.to_string()])?;
    leave(conn, asset, "")
}

/// Removes the groups of a library that is deleted; its assets moved and are checked again.
pub fn forget_library(conn: &Connection, library: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM duplicate_members WHERE group_id IN (SELECT id FROM duplicate_groups WHERE library_id = ?1)",
        [library.to_string()],
    )?;
    conn.execute("DELETE FROM duplicate_groups WHERE library_id = ?1", [library.to_string()])?;
    Ok(())
}

/// Has the finder look at the assets again, as when they come back from the trash.
pub fn recheck(conn: &Connection, assets: &[Uuid]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("DELETE FROM duplicate_checks WHERE asset_id = ?1")?;
    for asset in assets {
        statement.execute([asset.to_string()])?;
    }
    Ok(())
}

/// Has the finder look at the personal assets of `user` again, which may now be copies of shared ones.
pub fn recheck_personal(conn: &Connection, user: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM duplicate_checks WHERE asset_id IN (SELECT a.id FROM assets a \
         JOIN libraries l ON l.id = a.library_id WHERE l.kind = 'personal' AND l.owner_id = ?1)",
        [user.to_string()],
    )?;
    Ok(())
}
