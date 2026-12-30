//! Suggested duplicates: which assets the finder checked and the groups it suggests.
//!
//! A personal asset is in at most one open group; an asset of the shared library in at most one open `similar` group,
//! besides being the shared side of personal copies. A group shows the members that are visible, not in the trash and
//! in its library, or for a personal copy in the shared library.

use base64ct::{Base64, Encoding};
use elea_media::{MediaKind, PerceptualHash};
use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

use elea_protocol::{
    Camera, Coordinates, DuplicateAsset, DuplicateGroup, DuplicateKind, DuplicateMerge, Exposure, KeepReason,
    LibraryMember, ShownFile,
};
use rusqlite::{Connection, OptionalExtension, Row};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::edits::history::Author;
use super::sight::{in_library_of, join_seen_by};
use super::uuid;
use crate::duplicates::{
    Candidate, Moment, Quality, Said, Shot, agreed_caption, agreed_capture, caption_choices, capture_choices, colours,
    matches, rank,
};
use crate::error::Error;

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

    fn of(row: &Row<'_>, index: usize) -> rusqlite::Result<Self> {
        let name: String = row.get(index)?;
        match name.as_str() {
            "similar" => Ok(Self::Similar),
            "personal_copy" => Ok(Self::PersonalCopy),
            _ => Err(super::unknown(index, &name)),
        }
    }
}

/// An asset the finder has not looked at with its current hash and library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unchecked {
    pub asset: Uuid,
    pub library: Uuid,
    pub phash: PerceptualHash,
}

/// Whether member `a` of group `g` is shown: visible to user `?1` through `m`, outside the trash and in the group's
/// library, or for a personal copy in the shared library.
const SHOWN: &str = "a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL \
    AND (a.library_id = g.library_id OR g.kind = 'personal_copy')";

fn phash(row: &Row<'_>, index: usize) -> rusqlite::Result<PerceptualHash> {
    row.get(index).map(phash_of)
}

/// The hash that [`stored`] gave as `value`.
pub(super) fn phash_of(value: i64) -> PerceptualHash {
    PerceptualHash(u64::from_be_bytes(value.to_be_bytes()))
}

/// The capture time from the columns local seconds, nanoseconds and offset, starting at `index`.
fn moment(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Moment>> {
    Ok(match (row.get(index)?, row.get(index + 1)?) {
        (Some(local), Some(nanos)) => Some(Moment { local, nanos, offset: row.get(index + 2)? }),
        _ => None,
    })
}

fn stored(phash: PerceptualHash) -> i64 {
    i64::from_be_bytes(phash.0.to_be_bytes())
}

/// Up to `limit` visible assets outside the trash with a perceptual hash that are unchecked, oldest first.
pub fn unchecked(conn: &Connection, limit: u32) -> rusqlite::Result<Vec<Unchecked>> {
    let mut statement = conn.prepare(
        "SELECT a.id, a.library_id, a.phash FROM assets a LEFT JOIN duplicate_checks c ON c.asset_id = a.id \
         WHERE a.phash IS NOT NULL AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
           AND (c.asset_id IS NULL OR c.phash <> a.phash OR c.library_id <> a.library_id) \
         ORDER BY a.id LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            Ok(Unchecked { asset: uuid(row, 0)?, library: uuid(row, 1)?, phash: phash(row, 2)? })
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

/// The assets of `library` in open groups that take no more.
pub fn in_full_groups(conn: &Connection, library: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(&format!(
        "SELECT d.asset_id FROM duplicate_groups g CROSS JOIN duplicate_members d ON d.group_id = g.id \
         WHERE g.library_id = ?1 AND g.status = 'open' AND g.kind = 'similar' AND ( \
           SELECT count(*) FROM duplicate_members o CROSS JOIN assets a ON a.id = o.asset_id \
           WHERE o.group_id = g.id AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL \
             AND a.library_id = g.library_id) >= {MAX_GROUP}",
    ))?;
    statement.query_map([library.to_string()], |row| uuid(row, 0))?.collect()
}

/// What the open group of similar assets that the asset is in shows, itself included, and whether it takes no more.
pub fn group_of(conn: &Connection, asset: Uuid) -> rusqlite::Result<(Vec<Uuid>, bool)> {
    let members = open_group(conn, asset, GroupKind::Similar)?.map(|(_, members)| members).unwrap_or_default();
    let is_full = members.len() >= MAX_GROUP;
    Ok((members, is_full))
}

/// The asset as the finder compares it, with its library, while it is visible, outside the trash and hashed. The time
/// is the one in its file: a corrected one says nothing about whether two files show the same moment.
pub fn candidate(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<(Uuid, Candidate)>> {
    conn.query_row(
        "SELECT a.library_id, a.kind, a.phash, a.width, a.height, a.duration_ms, p.captured_local, p.captured_nanos, \
           p.captured_offset, p.capture_source, a.burst_id, a.stack_id, a.thumbhash, p.blob_sha256, \
           coalesce(p.camera_serial, p.camera_make || ' ' || p.camera_model, p.camera_model), p.image_number, \
           p.image_unique_id, p.content_id \
         FROM assets a JOIN resources p ON p.id = a.primary_resource_id \
         WHERE a.id = ?1 AND a.trashed_at IS NULL AND a.phash IS NOT NULL",
        [asset.to_string()],
        |row| {
            let moment = moment(row, 6)?;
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

/// The asset among `nearby` that shows the same as `own`, a file that is not in the library, closest first.
pub fn closest(conn: &Connection, own: &Candidate, nearby: &[Uuid]) -> rusqlite::Result<Option<Uuid>> {
    let mut found: Option<(u32, Uuid)> = None;
    for &id in nearby {
        if let Some((_, other)) = candidate(conn, id)?
            && matches(own, &other)
        {
            let near = (own.phash.distance(other.phash), id);
            found = Some(found.map_or(near, |best| best.min(near)));
        }
    }
    Ok(found.map(|(_, id)| id))
}

/// What was read of assets, each with its library, to look at them more than once.
pub type Known = HashMap<Uuid, Option<(Uuid, Candidate)>>;

/// Those of the assets `nearby`, which come nearest first, that `own` of `library` is to be suggested with, as
/// [`similar`] groups them. It leaves the group it is in. A proposal for [`check`], as others can write until then.
pub fn partners(
    conn: &Connection,
    own: &Candidate,
    library: Uuid,
    nearby: impl Iterator<Item = Uuid>,
    known: &mut Known,
) -> rusqlite::Result<Vec<Uuid>> {
    let mut partners: Vec<Uuid> = Vec::new();
    // The members of groups it cannot join.
    let mut closed: HashSet<Uuid> = HashSet::new();
    for id in nearby {
        if partners.len() + 1 >= MAX_GROUP {
            break;
        }
        if closed.contains(&id) {
            continue;
        }
        if partners.is_empty() {
            if !fits(conn, own, library, id, &[], known)? {
                continue;
            }
            let members = group_without(conn, id, own.id)?.unwrap_or_else(|| vec![id]);
            let mut joins = members.len() < MAX_GROUP;
            for &member in &members {
                joins = joins && fits(conn, own, library, member, &[], known)?;
            }
            if joins {
                partners = members;
            } else {
                closed.extend(members);
            }
        } else if !partners.contains(&id)
            && fits(conn, own, library, id, &partners, known)?
            && group_without(conn, id, own.id)?.is_none()
            && !resolved_with_any(conn, id, &partners)?
        {
            partners.push(id);
        }
    }
    Ok(partners)
}

/// Whether the asset `id` may be suggested with `own` of `library` and matches all of `members`.
fn fits(
    conn: &Connection,
    own: &Candidate,
    library: Uuid,
    id: Uuid,
    members: &[Uuid],
    known: &mut Known,
) -> rusqlite::Result<bool> {
    if let Entry::Vacant(unknown) = known.entry(id) {
        unknown.insert(candidate(conn, id)?);
    }
    let read = |id: &Uuid| known.get(id).and_then(Option::as_ref);
    let Some((their_library, other)) = read(&id) else {
        return Ok(false);
    };
    Ok(members.iter().all(|member| read(member).is_some_and(|(_, member)| matches(other, member)))
        && may_go_together(conn, own, library, other, *their_library)?)
}

/// The members the open group of similar assets shows that `asset` is in, once `leaving` left it.
fn group_without(conn: &Connection, asset: Uuid, leaving: Uuid) -> rusqlite::Result<Option<Vec<Uuid>>> {
    let Some((group, mut members)) = open_group(conn, asset, GroupKind::Similar)? else {
        return Ok(None);
    };
    if let Some(place) = members.iter().position(|member| *member == leaving) {
        members.remove(place);
        // It counts those it does not show, too.
        let left: i64 = conn.query_row(
            "SELECT count(*) FROM duplicate_members WHERE group_id = ?1 AND asset_id <> ?2",
            (group.to_string(), leaving.to_string()),
            |row| row.get(0),
        )?;
        if left < 2 {
            return Ok(None);
        }
    }
    Ok(Some(members))
}

/// Whether `own` and `other` match, are in one library, and nobody decided about them or is asked to in another way.
fn may_go_together(
    conn: &Connection,
    own: &Candidate,
    library: Uuid,
    other: &Candidate,
    their_library: Uuid,
) -> rusqlite::Result<bool> {
    Ok(their_library == library
        && other.id != own.id
        && matches(own, other)
        && !in_personal_copy(conn, other.id)?
        && !resolved_together(conn, own.id, other.id)?)
}

/// Looks at an asset the finder read as `unchecked`, groups it with the `partners` it found and records the check.
/// Returns whether it did: an asset is left for the next run when its hash or library changed since, or when it no
/// longer goes with just those.
pub fn check(conn: &Connection, unchecked: &Unchecked, partners: &[Uuid], now: i64) -> rusqlite::Result<bool> {
    let Some((library, own)) = candidate(conn, unchecked.asset)? else {
        return Ok(false);
    };
    if library != unchecked.library || own.phash != unchecked.phash {
        return Ok(false);
    }
    leave_open_groups(conn, own.id)?;
    personal_copies(conn, own.id, now)?;
    if !in_personal_copy(conn, own.id)? && !similar(conn, &own, library, partners, now)? {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO duplicate_checks (asset_id, phash, library_id, checked_at) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (asset_id) DO UPDATE SET phash = excluded.phash, library_id = excluded.library_id, \
         checked_at = excluded.checked_at",
        (own.id.to_string(), stored(own.phash), library.to_string(), now),
    )?;
    Ok(true)
}

/// Groups `own` with those of the `partners` it matches, closest first: it joins the group of the first one when it
/// matches all of that group, or starts a group that takes in the others matching every member. Returns whether that
/// made a group of `own` and just the `partners`.
fn similar(conn: &Connection, own: &Candidate, library: Uuid, partners: &[Uuid], now: i64) -> rusqlite::Result<bool> {
    let mut others = Vec::new();
    for &id in partners {
        if let Some((their_library, other)) = candidate(conn, id)?
            && may_go_together(conn, own, library, &other, their_library)?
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
    let members = group.map(|(_, members)| members).unwrap_or_default();
    Ok(members.iter().filter(|member| **member != own.id).count() == partners.len()
        && partners.iter().all(|partner| members.contains(partner)))
}

/// The pairs of a personal asset, with its library, and an asset of the shared library that holds its primary file which
/// `?1` is one of. CROSS JOIN keeps SQLite to this order: file, its other uses, their assets. Left to choose, it goes
/// through a whole library for each asset.
const PERSONAL_COPIES: &str = concat!(
    "SELECT u.id, u.library_id, s.id FROM assets u CROSS JOIN resources p ON p.id = u.primary_resource_id \
     CROSS JOIN resources r ON r.blob_sha256 = p.blob_sha256 CROSS JOIN assets s ON s.id = r.asset_id \
     JOIN libraries pl ON pl.id = u.library_id AND pl.kind = 'personal' \
     JOIN libraries sl ON sl.id = s.library_id AND sl.kind = 'shared' ",
    in_library_of!("sl.id", "pl.owner_id"),
    " WHERE u.id = ?1 AND u.trashed_at IS NULL AND s.primary_resource_id IS NOT NULL AND s.trashed_at IS NULL \
     UNION \
     SELECT u.id, u.library_id, s.id FROM assets s CROSS JOIN resources r ON r.asset_id = s.id \
     CROSS JOIN resources p ON p.blob_sha256 = r.blob_sha256 \
     CROSS JOIN assets u ON u.id = p.asset_id AND u.primary_resource_id = p.id \
     JOIN libraries pl ON pl.id = u.library_id AND pl.kind = 'personal' \
     JOIN libraries sl ON sl.id = s.library_id AND sl.kind = 'shared' ",
    in_library_of!("sl.id", "pl.owner_id"),
    " WHERE s.id = ?1 AND s.primary_resource_id IS NOT NULL AND s.trashed_at IS NULL AND u.trashed_at IS NULL \
     ORDER BY 1, 3",
);

/// The personal copies the asset is part of, by personal asset, its library and the one of the shared library: as a
/// personal asset whose primary file the shared library holds, or as an asset of the shared library holding the
/// primary file of a member's personal asset.
fn personal_copies_of(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<(Uuid, Uuid, Uuid)>> {
    let mut statement = conn.prepare(PERSONAL_COPIES)?;
    statement.query_map([asset.to_string()], |row| Ok((uuid(row, 0)?, uuid(row, 1)?, uuid(row, 2)?)))?.collect()
}

/// Suggests removing the personal copies the asset is part of.
fn personal_copies(conn: &Connection, asset: Uuid, now: i64) -> rusqlite::Result<()> {
    for (personal, library, shared) in personal_copies_of(conn, asset)? {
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

/// The assets whose groups may be others once `asset` is checked: those it is in a group with, and with it its personal
/// copies and theirs. Empty when it is in none.
pub fn affected(conn: &Connection, asset: Uuid) -> rusqlite::Result<Vec<Uuid>> {
    let mut assets = Vec::new();
    for (personal, ..) in personal_copies_of(conn, asset)? {
        assets.push(personal);
        assets.extend(group_of(conn, personal)?.0);
    }
    if in_personal_copy(conn, asset)? {
        assets.push(asset);
    }
    assets.extend(group_of(conn, asset)?.0);
    Ok(assets)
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
    let added = conn.execute(
        "INSERT INTO duplicate_members (group_id, asset_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        (group.to_string(), asset.to_string()),
    )?;
    if added > 0 {
        touch(conn, group)?;
    }
    Ok(())
}

/// Marks the suggestions of the group's library as changed, so its members hear of it.
fn touch(conn: &Connection, group: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE libraries SET duplicates_seq = ?1 WHERE id = (SELECT library_id FROM duplicate_groups WHERE id = ?2)",
        (super::next_seq(conn)?, group.to_string()),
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
        touch(conn, group)?;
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

/// A shown member of a group with what the review and a merge need.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub asset: DuplicateAsset,
    pub shared: bool,
    pub moment: Option<Moment>,
    location_fixed: bool,
}

impl Member {
    fn quality(&self) -> Quality {
        let pixels = u64::from(self.asset.width.unwrap_or(0)) * u64::from(self.asset.height.unwrap_or(0));
        Quality {
            id: self.asset.id,
            pixels,
            raw: self.asset.raw,
            mime_type: self.asset.mime_type.clone(),
            metadata_tags: self.asset.metadata_tags,
            size: self.asset.size,
            created_at: self.asset.created_at.unix_timestamp(),
            shared: self.shared,
        }
    }

    pub fn said(&self) -> Said {
        Said {
            id: self.asset.id,
            caption: self.asset.caption.clone(),
            capture: self.moment.zip(self.asset.capture.map(|capture| capture.source)),
        }
    }
}

/// What the metadata of a primary file tells about the camera, the exposure, the place and a video's codec.
#[derive(Debug, Default)]
struct Read {
    tags: u32,
    camera: Option<Camera>,
    exposure: Option<Exposure>,
    gps: Option<Coordinates>,
    codec: Option<String>,
}

impl Read {
    fn of(metadata: Option<&str>) -> Self {
        let Some(raw) = metadata.and_then(|metadata| serde_json::from_str::<Map<String, Value>>(metadata).ok()) else {
            return Self::default();
        };
        // A map with more than 4 billion tags cannot come from exiftool; saturating keeps the order.
        let tags = u32::try_from(raw.len()).unwrap_or(u32::MAX);
        let Ok(parsed) = elea_media::parse(&raw) else {
            return Self { tags, ..Self::default() };
        };
        let camera = Camera { make: parsed.make, model: parsed.model, lens: parsed.lens };
        let elea_media::Exposure { iso, f_number, exposure_time, focal_length } = parsed.exposure;
        let exposure = Exposure { iso, f_number, exposure_time, focal_length };
        Self {
            tags,
            camera: (camera.make.is_some() || camera.model.is_some() || camera.lens.is_some()).then_some(camera),
            exposure: (iso.is_some() || f_number.is_some() || exposure_time.is_some() || focal_length.is_some())
                .then_some(exposure),
            gps: parsed.gps.map(|gps| Coordinates {
                latitude: gps.latitude,
                longitude: gps.longitude,
                altitude: gps.altitude,
            }),
            codec: parsed.video.and_then(|video| video.codec),
        }
    }
}

/// The members of a group that `user` is shown, best first, with why the first is kept.
pub fn members(conn: &Connection, user: Uuid, group: Uuid) -> rusqlite::Result<(Vec<Member>, KeepReason)> {
    let shown_first = super::assets::SHOWN_FIRST;
    let place = super::assets::place_columns!();
    let live_photo = super::assets::LIVE_PHOTO;
    let labels = super::labels::label_columns!();
    let mut statement = conn.prepare(&format!(
        "SELECT a.id, a.library_id, l.kind = 'shared', a.kind, p.width, p.height, p.duration_ms, a.captured_local, \
           a.captured_nanos, a.captured_offset, a.capture_source, a.caption, a.favourite, a.thumbhash, \
           a.created_at, p.mime_type, p.metadata, b.size, \
           EXISTS (SELECT 1 FROM resources r WHERE r.asset_id = a.id AND r.camera_raw = 1 AND r.metadata IS NOT NULL), \
           (SELECT count(*) FROM album_assets e JOIN albums al ON al.id = e.album_id \
             WHERE e.asset_id = a.id AND ?1 IN (al.user_id, e.added_by)), \
           u.id, u.name, p.original_filename, a.stack_id, \
           {live_photo}, \
           s.id, s.mime_type, s.width, s.height, {place}, a.latitude, a.longitude, a.altitude, \
           a.location_fixed, EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id), {labels} \
         FROM duplicate_members d JOIN duplicate_groups g ON g.id = d.group_id \
         JOIN assets a ON a.id = d.asset_id JOIN libraries l ON l.id = a.library_id \
         {seen} JOIN users u ON u.id = a.contributor_id \
         JOIN resources p ON p.id = a.primary_resource_id JOIN blobs b ON b.sha256 = p.blob_sha256 \
         JOIN resources s ON s.id = (SELECT r.id FROM resources r WHERE r.asset_id = a.id \
           ORDER BY r.metadata IS NULL, {shown_first} LIMIT 1) \
         WHERE d.group_id = ?2 AND {SHOWN}",
        seen = join_seen_by!("a", "?1"),
    ))?;
    let mut members = statement
        .query_map((user.to_string(), group.to_string()), |row| {
            let capture = super::assets::capture(row, 7)?;
            let moment = moment(row, 7)?;
            let read = Read::of(row.get::<_, Option<String>>(16)?.as_deref());
            let (rating, keywords) = super::labels::labels(row, 42)?;
            Ok(Member {
                asset: DuplicateAsset {
                    id: uuid(row, 0)?,
                    library_id: uuid(row, 1)?,
                    contributor: LibraryMember { id: uuid(row, 20)?, name: row.get(21)? },
                    created_at: super::time(row, 14)?,
                    kind: super::assets::asset_kind(row, 3)?,
                    filename: row.get(22)?,
                    width: row.get(4)?,
                    height: row.get(5)?,
                    duration_ms: super::assets::optional_unsigned(row, 6)?,
                    mime_type: row.get(15)?,
                    codec: read.codec,
                    raw: row.get(18)?,
                    size: super::unsigned(17, row.get(17)?)?,
                    metadata_tags: read.tags,
                    capture,
                    camera: read.camera,
                    exposure: read.exposure,
                    location: super::assets::location_of(row, 37, read.gps)?,
                    place: super::assets::place(row, 29)?,
                    edited: row.get(41)?,
                    caption: row.get(11)?,
                    favourite: row.get(12)?,
                    rating,
                    keywords,
                    album_count: row.get(19)?,
                    live_photo: row.get(24)?,
                    stack_id: super::assets::optional_uuid(row, 23)?,
                    shown: ShownFile {
                        resource_id: uuid(row, 25)?,
                        mime_type: row.get(26)?,
                        width: row.get(27)?,
                        height: row.get(28)?,
                    },
                    thumbhash: row.get::<_, Option<Vec<u8>>>(13)?.map(|bytes| Base64::encode_string(&bytes)),
                },
                shared: row.get(2)?,
                moment,
                location_fixed: row.get(40)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut qualities: Vec<Quality> = members.iter().map(Member::quality).collect();
    let reason = rank(&mut qualities);
    members.sort_by_key(|member| qualities.iter().position(|quality| quality.id == member.asset.id));
    Ok((members, reason))
}

/// Up to `limit` open groups `user` is shown after skipping `offset`, newest first, and whether more follow. A group
/// is shown with at least two members, for a personal copy with the personal asset and one of the shared library.
pub fn list(conn: &Connection, user: Uuid, offset: u32, limit: u16) -> rusqlite::Result<(Vec<DuplicateGroup>, bool)> {
    let mut statement = conn.prepare(&format!(
        "WITH shown AS (SELECT d.group_id, a.library_id = g.library_id AS own FROM duplicate_members d \
           JOIN duplicate_groups g ON g.id = d.group_id JOIN assets a ON a.id = d.asset_id \
           {seen} WHERE g.status = 'open' AND {SHOWN}) \
         SELECT g.id, g.kind FROM duplicate_groups g {own} \
         WHERE g.status = 'open' AND CASE g.kind \
           WHEN 'similar' THEN (SELECT count(*) FROM shown s WHERE s.group_id = g.id) >= 2 \
           ELSE EXISTS (SELECT 1 FROM shown s WHERE s.group_id = g.id AND s.own) \
             AND EXISTS (SELECT 1 FROM shown s WHERE s.group_id = g.id AND NOT s.own) END \
         ORDER BY g.created_at DESC, g.id DESC LIMIT ?2 OFFSET ?3",
        seen = join_seen_by!("a", "?1"),
        own = in_library_of!("g.library_id", "?1"),
    ))?;
    let mut found = statement
        .query_map((user.to_string(), i64::from(limit) + 1, offset), |row| Ok((uuid(row, 0)?, GroupKind::of(row, 1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = found.len() > usize::from(limit);
    found.truncate(usize::from(limit));
    let mut groups = Vec::with_capacity(found.len());
    for (id, kind) in found {
        let (members, keep_reason) = members(conn, user, id)?;
        let said: Vec<Said> = members.iter().map(Member::said).collect();
        groups.push(DuplicateGroup {
            id,
            kind: match kind {
                GroupKind::Similar => DuplicateKind::Similar,
                GroupKind::PersonalCopy => DuplicateKind::PersonalCopy,
            },
            caption_choices: caption_choices(&said),
            capture_choices: capture_choices(&said),
            assets: members.into_iter().map(|member| member.asset).collect(),
            keep_reason,
        });
    }
    Ok((groups, has_more))
}

/// Whether a group with these members is one to show: with at least two, for a personal copy with the personal asset
/// and one of the shared library.
fn is_shown(kind: GroupKind, members: &[Member]) -> bool {
    match kind {
        GroupKind::Similar => members.len() >= 2,
        GroupKind::PersonalCopy => members.iter().any(|m| m.shared) && members.iter().any(|m| !m.shared),
    }
}

/// `user` dismisses an open group they are shown, so its assets are not suggested together again; a dismissed one
/// stays.
pub fn dismiss(conn: &Connection, user: Uuid, id: Uuid, now: i64) -> Result<(), Error> {
    let found = conn
        .query_row(
            concat!(
                "SELECT g.status, g.kind FROM duplicate_groups g ",
                in_library_of!("g.library_id", "?1"),
                " WHERE g.id = ?2",
            ),
            (user.to_string(), id.to_string()),
            |row| Ok((row.get::<_, String>(0)?, GroupKind::of(row, 1)?)),
        )
        .optional()?;
    match found {
        Some((status, kind)) if status == "open" && is_shown(kind, &members(conn, user, id)?.0) => {
            resolve(conn, user, id, "dismissed", now)?;
            Ok(())
        }
        Some((status, _)) if status == "dismissed" => Ok(()),
        _ => Err(Error::not_found("duplicate_group_not_found")),
    }
}

/// What the kept asset of a merge took over that the server has to make a picture or a video of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// Its own pictures.
    pub pictures: Option<Uuid>,
    pub edit: Option<Uuid>,
    pub trim: Option<Uuid>,
}

/// The user merges an open group they are shown, as [`elea_protocol::Command::MergeDuplicates`] describes.
pub fn merge(conn: &Connection, by: &Author, merge: &DuplicateMerge) -> Result<TakenOver, Error> {
    let &Author { user, now, .. } = by;
    let not_found = || Error::not_found("duplicate_group_not_found");
    let kind = conn
        .query_row(
            concat!(
                "SELECT g.kind FROM duplicate_groups g ",
                in_library_of!("g.library_id", "?1"),
                " WHERE g.id = ?2 AND g.status = 'open'",
            ),
            (user.to_string(), merge.group_id.to_string()),
            |row| GroupKind::of(row, 0),
        )
        .optional()?
        .ok_or_else(not_found)?;
    let (members, _) = members(conn, user, merge.group_id)?;
    if !is_shown(kind, &members) {
        return Err(not_found());
    }
    let reviewed: BTreeSet<Uuid> = merge.asset_ids.iter().copied().collect();
    if reviewed != members.iter().map(|m| m.asset.id).collect() {
        return Err(Error::conflict("duplicates_changed", "the group shows other assets now; review it again"));
    }
    let member = |id: Uuid| members.iter().find(|m| m.asset.id == id);
    let keep = match merge.keep_asset_id {
        Some(id) => member(id).ok_or_else(|| Error::invalid_request("keepAssetId is not an asset of the group"))?,
        None => &members[0],
    };
    if kind == GroupKind::PersonalCopy && !keep.shared {
        return Err(Error::invalid_request("of a personal copy, an asset of the shared library is kept"));
    }
    let said: Vec<Said> = members.iter().map(Member::said).collect();
    let caption_from = match merge.caption_from {
        Some(id) => Some(
            member(id)
                .filter(|m| m.asset.caption.is_some())
                .ok_or_else(|| Error::invalid_request("captionFrom is not an asset of the group with a caption"))?,
        ),
        None if !caption_choices(&said).is_empty() => {
            return Err(Error::conflict("caption_conflict", "the captions differ; pick one as captionFrom"));
        }
        None => agreed_caption(&said).and_then(member),
    };
    let capture_from =
        match merge.capture_from {
            Some(id) => Some(member(id).filter(|m| m.asset.capture.is_some()).ok_or_else(|| {
                Error::invalid_request("captureFrom is not an asset of the group with a capture time")
            })?),
            None if !capture_choices(&said).is_empty() => {
                return Err(Error::conflict("capture_conflict", "the capture times differ; pick one as captureFrom"));
            }
            None => agreed_capture(&said).and_then(member),
        };

    let kept = keep.asset.id;
    let others: Vec<Uuid> = members.iter().map(|m| m.asset.id).filter(|&id| id != kept).collect();
    if let Some(from) = caption_from
        && from.asset.caption != keep.asset.caption
    {
        super::assets::set_caption(conn, kept, from.asset.caption.as_deref())?;
    }
    if let Some(from) = capture_from
        && from.asset.id != kept
    {
        take_capture(conn, kept, from.asset.id)?;
    }
    if members.iter().any(|m| m.asset.favourite) {
        super::assets::set_favourite(conn, &[kept], true)?;
    }
    if let Some(location) = location_to_take(keep, &members) {
        super::corrections::forget(conn, kept, super::corrections::Field::Location)?;
        conn.execute(
            "UPDATE assets SET latitude = ?1, longitude = ?2, altitude = ?3, location_fixed = 1, place_checked = 0, \
               seq = ?4 WHERE id = ?5",
            (location.latitude, location.longitude, location.altitude, super::next_seq(conn)?, kept.to_string()),
        )?;
    }
    super::albums::follow(conn, kept, &others)?;
    let taken = super::edits::take_over(conn, by, kept, &others)?;
    let trimmed = super::trims::take_over(conn, by, kept, &others)?;
    super::faces::take_over(conn, kept, &others, now)?;
    super::contents::take_over(conn, kept, &others)?;
    super::labels::take_over(conn, kept, &others)?;
    super::trash::trash(conn, user, &others, now)?;
    resolve(conn, user, merge.group_id, "merged", now)?;
    Ok(TakenOver {
        pictures: taken.redeveloped.then_some(kept),
        edit: taken.edited.then_some(kept),
        trim: trimmed.then_some(kept),
    })
}

/// The location the kept asset takes over: one that somebody corrected before the one its own file names, any when it
/// has none. A location that somebody corrected or removed on the kept asset stays.
fn location_to_take(keep: &Member, members: &[Member]) -> Option<Coordinates> {
    if keep.location_fixed {
        return None;
    }
    let corrected = members.iter().filter(|member| member.location_fixed).find_map(|member| member.asset.location);
    corrected.or_else(|| {
        if keep.asset.location.is_some() { None } else { members.iter().find_map(|member| member.asset.location) }
    })
}

/// Sets the capture time of `kept` to that of `from` and keeps it when the files are read again.
fn take_capture(conn: &Connection, kept: Uuid, from: Uuid) -> rusqlite::Result<()> {
    super::corrections::forget(conn, kept, super::corrections::Field::Capture)?;
    conn.execute(
        "UPDATE assets SET captured_local = s.captured_local, captured_nanos = s.captured_nanos, \
           captured_offset = s.captured_offset, capture_source = s.capture_source, capture_fixed = 1, seq = ?3 \
         FROM (SELECT captured_local, captured_nanos, captured_offset, capture_source FROM assets WHERE id = ?2) AS s \
         WHERE assets.id = ?1",
        (kept.to_string(), from.to_string(), super::next_seq(conn)?),
    )?;
    Ok(())
}

fn resolve(conn: &Connection, user: Uuid, group: Uuid, status: &str, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE duplicate_groups SET status = ?1, resolved_by = ?2, resolved_at = ?3 WHERE id = ?4",
        (status, user.to_string(), now, group.to_string()),
    )?;
    touch(conn, group)
}

#[cfg(test)]
mod tests {
    use super::PERSONAL_COPIES;
    use crate::testing::TestApp;

    #[tokio::test]
    async fn looks_up_personal_copies_by_their_file_and_never_goes_through_a_library() {
        let plan = TestApp::new().query_plan(PERSONAL_COPIES.to_owned()).await;

        let of = |table: &str| plan.iter().filter(|step| step.starts_with(table)).collect::<Vec<_>>();
        let by_id = |table: &str| format!("SEARCH {table} USING INDEX sqlite_autoindex_assets_1 (id=?)");
        assert_eq!(of("SEARCH u "), [&by_id("u"), &by_id("u")], "{plan:#?}");
        assert_eq!(of("SEARCH s "), [&by_id("s"), &by_id("s")], "{plan:#?}");
        let by_file = |table: &str| format!("SEARCH {table} USING INDEX resources_blob (blob_sha256=?)");
        assert!(plan.contains(&by_file("r")) && plan.contains(&by_file("p")), "{plan:#?}");
        assert!(plan.iter().all(|step| !step.starts_with("SCAN")), "{plan:#?}");
    }
}
