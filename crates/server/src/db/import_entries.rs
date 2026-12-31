//! The files an import found in its archives and folders: what each is, what it belongs to and what became of it.

use elea_protocol::{ImportOptions, ImportOutcome, ImportPreview, ImportReason, ImportRemark, ImportReport};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use uuid::Uuid;

use super::assets::optional_uuid;
use super::imports::{parsed, size};
use super::sight::in_library_of;
use super::timeline::json;
use super::{unsigned, uuid};
use crate::imports::folders::Purpose;
use crate::imports::is_takeout;
use crate::imports::names::Part;
use crate::imports::sidecar::Facts;
use crate::imports::xmp::{Media, Xmp};
use crate::storage::Sha256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Photo,
    Video,
    /// What Google says about a photo or video.
    Sidecar,
    /// What Google says about the album its folder is.
    Album,
    /// What a program for photos says about one, in a file beside it.
    Xmp,
    Other,
}

impl EntryKind {
    fn name(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Video => "video",
            Self::Sidecar => "sidecar",
            Self::Album => "album",
            Self::Xmp => "xmp",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The first file of a new asset.
    Created,
    /// It joined an asset, such as the video of a Live Photo.
    Extended,
    /// Elea has these bytes already.
    Present,
    Skipped,
    Failed,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Extended => "extended",
            Self::Present => "present",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

/// A file as the scan found it.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEntry {
    pub position: i64,
    pub path: String,
    /// The path as the server's folder has it, when that is not `path`.
    pub raw_path: Option<Vec<u8>>,
    pub directory: String,
    pub name: String,
    pub kind: EntryKind,
    pub size: u64,
    pub modified_at: Option<i64>,
    pub sha256: Option<Sha256>,
    pub facts: Option<Facts>,
    /// The extension of the photo an `.xmp` file names.
    pub beside: Option<String>,
    /// Whether a photo or video says itself when it was taken.
    pub dated: Option<bool>,
    /// What keeps it out already.
    pub end: Option<(Outcome, ImportReason)>,
}

/// A value as the API writes it.
fn text(value: impl Serialize) -> rusqlite::Result<String> {
    let error = |error: serde_json::Error| rusqlite::Error::ToSqlConversionFailure(error.into());
    match serde_json::to_value(value).map_err(error)? {
        serde_json::Value::String(text) => Ok(text),
        other => Ok(other.to_string()),
    }
}

fn facts(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<Facts>> {
    let facts: Option<String> = row.get(index)?;
    facts
        .map(|facts| serde_json::from_str(&facts))
        .transpose()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, error.into()))
}

/// Forgets what was found in the file, before it is looked through again.
pub fn clear(conn: &Connection, file: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM import_entries WHERE file_id = ?1", [file.to_string()])?;
    Ok(())
}

pub fn count(conn: &Connection, import: Uuid) -> rusqlite::Result<u64> {
    conn.query_row("SELECT count(*) FROM import_entries WHERE import_id = ?1", [import.to_string()], |row| {
        unsigned(0, row.get(0)?)
    })
}

pub fn insert(conn: &Connection, import: Uuid, entries: &[(Uuid, NewEntry)]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "INSERT INTO import_entries (import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, \
           sha256, facts, beside, dated, outcome, reason) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
    )?;
    for (file, entry) in entries {
        statement.execute(params![
            import.to_string(),
            file.to_string(),
            entry.position,
            entry.path,
            entry.raw_path,
            entry.directory,
            entry.name,
            entry.kind.name(),
            size(entry.size)?,
            entry.modified_at,
            entry.sha256.map(|sha256| sha256.to_string()),
            entry.facts.as_ref().map(text).transpose()?,
            entry.beside,
            entry.dated,
            entry.end.map(|(outcome, _)| outcome.name()),
            entry.end.map(|(_, reason)| text(reason)).transpose()?,
        ])?;
    }
    Ok(())
}

/// Takes back what matching concluded about up to `limit` files after `after`, so that it starts over with those that
/// are there now; returns the last of them.
pub fn unmatch(conn: &Connection, import: Uuid, after: i64, limit: u32) -> rusqlite::Result<Option<i64>> {
    let mut statement = conn.prepare(
        "SELECT id FROM import_entries WHERE import_id = ?1 AND id > ?2 AND kind IN ('photo', 'video', 'xmp') \
           AND (facts IS NOT NULL OR known IS NOT NULL OR same_as IS NOT NULL OR part_of IS NOT NULL \
             OR (outcome = 'skipped' AND sha256 IS NOT NULL)) ORDER BY id LIMIT ?3",
    )?;
    let matched: Vec<i64> =
        statement.query_map((import.to_string(), after, limit), |row| row.get(0))?.collect::<Result<_, _>>()?;
    let mut clear = conn.prepare(
        "UPDATE import_entries SET facts = NULL, known = NULL, same_as = NULL, part_of = NULL, part_role = NULL, \
           outcome = iif(outcome = 'skipped' AND sha256 IS NOT NULL, NULL, outcome), \
           reason = iif(outcome = 'skipped' AND sha256 IS NOT NULL, NULL, reason) WHERE id = ?1",
    )?;
    for id in &matched {
        clear.execute([id])?;
    }
    Ok(matched.last().copied())
}

pub fn forget_albums(conn: &Connection, import: Uuid) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM import_albums WHERE import_id = ?1", [import.to_string()])?;
    Ok(())
}

/// A folder of the import, with what earlier imports found in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub directory: String,
    /// The photos and videos in it, and Google's descriptions of some.
    pub media: Counted,
    pub sidecars: Counted,
    /// The title of the album it is, which may be empty.
    pub title: Option<String>,
    /// Whether this import has that title.
    pub is_titled: bool,
}

/// How many files of a kind this import has, and how many the earlier ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counted {
    pub here: u64,
    pub earlier: u64,
}

/// The folders of `import` and of the archives `earlier`.
pub fn folders(conn: &Connection, import: Uuid, earlier: &[Uuid]) -> rusqlite::Result<Vec<Folder>> {
    let mut statement = conn.prepare(
        "SELECT directory, sum(here AND kind IN ('photo', 'video')), sum(NOT here AND kind IN ('photo', 'video')), \
           sum(here AND kind = 'sidecar'), sum(NOT here AND kind = 'sidecar'), \
           max(iif(kind = 'album', coalesce(json_extract(facts, '$.title'), ''), NULL)), max(here AND kind = 'album') \
         FROM (SELECT directory, kind, facts, 1 AS here FROM import_entries WHERE import_id = ?1 \
           UNION ALL SELECT directory, kind, facts, 0 FROM import_entries \
             WHERE file_id IN (SELECT value FROM json_each(?2))) GROUP BY directory",
    )?;
    statement
        .query_map((import.to_string(), json(earlier)?), |row| {
            let counted = |index| {
                Ok::<_, rusqlite::Error>(Counted {
                    here: unsigned(index, row.get(index)?)?,
                    earlier: unsigned(index + 1, row.get(index + 1)?)?,
                })
            };
            Ok(Folder {
                directory: row.get(0)?,
                media: counted(1)?,
                sidecars: counted(3)?,
                title: row.get(5)?,
                is_titled: row.get(6)?,
            })
        })?
        .collect()
}

/// A photo, a video or a description of one in a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub id: i64,
    pub name: String,
    pub video: bool,
    /// What a description says the file was called, and when it was taken.
    pub title: Option<String>,
    pub taken_at: Option<i64>,
    /// Whether an earlier import brought it, and the asset it is in.
    pub is_earlier: bool,
    pub asset: Option<Uuid>,
}

/// The photos, videos and descriptions of a folder in `import`, then those that only the archives `earlier` had.
pub fn folder(
    conn: &Connection,
    import: Uuid,
    earlier: &[Uuid],
    directory: &str,
) -> rusqlite::Result<(Vec<Found>, Vec<Found>)> {
    let mut statement = conn.prepare(
        "SELECT id, name, kind, json_extract(facts, '$.title'), json_extract(facts, '$.takenAt'), 0 AS is_earlier, NULL \
         FROM import_entries WHERE import_id = ?1 AND directory = ?2 AND kind IN ('sidecar', 'photo', 'video') \
         UNION ALL SELECT e.id, e.name, e.kind, json_extract(e.facts, '$.title'), json_extract(e.facts, '$.takenAt'), 1, \
           e.asset_id FROM import_entries e \
         WHERE e.import_id IN (SELECT f.import_id FROM json_each(?3) j JOIN import_files f ON f.id = j.value) \
           AND e.directory = ?2 AND e.file_id IN (SELECT value FROM json_each(?3)) \
           AND e.kind IN ('sidecar', 'photo', 'video') \
           AND NOT EXISTS (SELECT 1 FROM import_entries n WHERE n.import_id = ?1 AND n.sha256 = e.sha256 \
             AND n.directory = ?2 AND n.name = e.name) \
         ORDER BY is_earlier, id",
    )?;
    let (mut media, mut sidecars) = (Vec::new(), Vec::new());
    let mut rows = statement.query((import.to_string(), directory, json(earlier)?))?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(2)?;
        let found = Found {
            id: row.get(0)?,
            name: row.get(1)?,
            video: kind == "video",
            title: row.get(3)?,
            taken_at: row.get(4)?,
            is_earlier: row.get(5)?,
            asset: optional_uuid(row, 6)?,
        };
        if kind == "sidecar" { sidecars.push(found) } else { media.push(found) }
    }
    Ok((media, sidecars))
}

/// The assets that hold the photos and videos the archives `parts` have in the folder.
pub fn brought_by(conn: &Connection, parts: &[Uuid], directory: &str) -> rusqlite::Result<Vec<Uuid>> {
    let mut statement = conn.prepare(
        "SELECT DISTINCT asset_id FROM import_entries WHERE file_id IN (SELECT value FROM json_each(?1)) \
           AND directory = ?2 AND kind IN ('photo', 'video') AND asset_id IS NOT NULL",
    )?;
    statement.query_map((json(parts)?, directory), |row| uuid(row, 0))?.collect()
}

/// What matching found out about a photo or video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub id: i64,
    /// The description it has.
    pub description: Option<i64>,
    /// What its folder says about it besides.
    pub purpose: Purpose,
    pub part_of: Option<(i64, Part)>,
}

pub fn record_matches(conn: &Connection, matches: &[Match]) -> rusqlite::Result<()> {
    let mut described = conn.prepare("SELECT facts FROM import_entries WHERE id = ?1")?;
    let mut statement =
        conn.prepare("UPDATE import_entries SET facts = ?2, part_of = ?3, part_role = ?4 WHERE id = ?1")?;
    for found in matches {
        let mut told = match found.description {
            Some(description) => described.query_row([description], |row| facts(row, 0))?,
            None => None,
        };
        if matches!(found.purpose, Purpose::Archive | Purpose::Trash | Purpose::Locked) {
            let told = told.get_or_insert_default();
            told.archived |= found.purpose == Purpose::Archive;
            told.trashed |= found.purpose == Purpose::Trash;
            told.locked |= found.purpose == Purpose::Locked;
        }
        let (part_of, role) = found.part_of.unzip();
        let role = role.map(|role| match role {
            Part::Edited => "edited",
            Part::Motion => "motion",
            Part::Xmp => "xmp",
        });
        statement.execute((found.id, told.as_ref().map(text).transpose()?, part_of, role))?;
    }
    Ok(())
}

/// Leaves out every photo and video of a folder that can be read.
pub fn skip_folder(conn: &Connection, import: Uuid, directory: &str, reason: ImportReason) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET outcome = 'skipped', reason = ?3 \
         WHERE import_id = ?1 AND directory = ?2 AND kind IN ('photo', 'video') AND outcome IS NULL",
        (import.to_string(), directory, text(reason)?),
    )?;
    Ok(())
}

/// The hashes after `after` that several photos or videos share, in order.
pub fn repeated(conn: &Connection, import: Uuid, after: &str, limit: u32) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT sha256 FROM import_entries WHERE import_id = ?1 AND sha256 > ?2 \
           AND kind IN ('photo', 'video') AND outcome IS NULL \
         GROUP BY sha256 HAVING count(*) > 1 ORDER BY sha256 LIMIT ?3",
    )?;
    statement.query_map((import.to_string(), after, limit), |row| row.get(0))?.collect()
}

/// Joins what is said about the files with these bytes in the one that is to stand for the others, and returns it.
pub fn unite(conn: &Connection, import: Uuid, sha256: &str) -> rusqlite::Result<Option<i64>> {
    let mut statement = conn.prepare(
        "SELECT id, facts FROM import_entries WHERE import_id = ?1 AND sha256 = ?2 \
           AND kind IN ('photo', 'video') AND outcome IS NULL \
         ORDER BY facts IS NULL, part_of IS NULL, id",
    )?;
    let mut copies = statement.query((import.to_string(), sha256))?;
    let Some(row) = copies.next()? else {
        return Ok(None);
    };
    let (leader, first): (i64, _) = (row.get(0)?, facts(row, 1)?);
    let mut joined = first.clone();
    while let (Some(joined), Some(row)) = (&mut joined, copies.next()?) {
        let Some(facts) = facts(row, 1)? else { break };
        joined.join(&facts);
    }
    if joined != first {
        conn.execute(
            "UPDATE import_entries SET facts = ?2 WHERE id = ?1",
            (leader, joined.as_ref().map(text).transpose()?),
        )?;
    }
    Ok(Some(leader))
}

/// Lets `leader` stand for up to `limit` of the others with its bytes after `after`, and returns those.
pub fn follow(
    conn: &Connection,
    import: Uuid,
    sha256: &str,
    leader: i64,
    after: i64,
    limit: usize,
) -> rusqlite::Result<Vec<i64>> {
    let mut statement = conn.prepare(
        "SELECT id FROM import_entries WHERE import_id = ?1 AND sha256 = ?2 AND id > ?3 AND id <> ?4 \
           AND kind IN ('photo', 'video') AND outcome IS NULL ORDER BY id LIMIT ?5",
    )?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let others: Vec<i64> = statement
        .query_map((import.to_string(), sha256, after, leader, limit), |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut follow = conn.prepare("UPDATE import_entries SET same_as = ?2 WHERE id = ?1")?;
    for copy in &others {
        follow.execute((copy, leader))?;
    }
    Ok(others)
}

/// The folders with `.xmp` files that could be read.
pub fn xmp_folders(conn: &Connection, import: Uuid) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT DISTINCT directory FROM import_entries \
         WHERE import_id = ?1 AND kind = 'xmp' AND sha256 IS NOT NULL ORDER BY directory",
    )?;
    statement.query_map([import.to_string()], |row| row.get(0))?.collect()
}

/// The photos and videos of a folder, readable or not, and its `.xmp` files that could be read.
pub fn xmp_folder(conn: &Connection, import: Uuid, directory: &str) -> rusqlite::Result<(Vec<Media>, Vec<Xmp>)> {
    let mut statement = conn.prepare(
        "SELECT id, name, kind, sha256, beside FROM import_entries WHERE import_id = ?1 AND directory = ?2 \
           AND (kind IN ('photo', 'video') OR kind = 'xmp' AND sha256 IS NOT NULL) ORDER BY id",
    )?;
    let (mut media, mut xmp) = (Vec::new(), Vec::new());
    let mut rows = statement.query((import.to_string(), directory))?;
    while let Some(row) = rows.next()? {
        let (id, name) = (row.get(0)?, row.get(1)?);
        let kind = match row.get_ref(2)?.as_str()? {
            "xmp" => {
                xmp.push(Xmp { id, name, beside: row.get(4)? });
                continue;
            }
            "video" => EntryKind::Video,
            _ => EntryKind::Photo,
        };
        media.push(Media { id, name, kind, sha256: row.get(3)? });
    }
    Ok((media, xmp))
}

/// Records which photo each of the `.xmp` files goes with, or leaves out those that go with none.
pub fn record_xmp(conn: &Connection, related: &[(i64, Result<i64, ImportReason>)]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("UPDATE import_entries SET part_of = ?2, part_role = 'xmp' WHERE id = ?1")?;
    for (xmp, photo) in related {
        match photo {
            Ok(photo) => {
                statement.execute((xmp, photo))?;
            }
            Err(reason) => end(conn, *xmp, Outcome::Skipped, Some(*reason), None)?,
        }
    }
    Ok(())
}

/// Leaves out what Google has in its trash or locked folder.
pub fn skip_hidden(conn: &Connection, import: Uuid) -> rusqlite::Result<()> {
    for (fact, reason) in [("trashed", ImportReason::GoogleTrash), ("locked", ImportReason::GoogleLocked)] {
        conn.execute(
            &format!(
                "UPDATE import_entries SET outcome = 'skipped', reason = ?2 WHERE import_id = ?1 \
                 AND kind IN ('photo', 'video') AND outcome IS NULL AND same_as IS NULL \
                 AND json_extract(facts, '$.{fact}') = 1"
            ),
            (import.to_string(), text(reason)?),
        )?;
    }
    conn.execute(
        "UPDATE import_entries SET outcome = 'skipped', reason = l.reason FROM import_entries l \
         WHERE import_entries.import_id = ?1 AND import_entries.outcome IS NULL AND l.id = import_entries.same_as \
           AND l.outcome = 'skipped'",
        [import.to_string()],
    )?;
    Ok(())
}

/// What Elea knows about bytes an import brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    Present(Uuid),
    /// In the trash since an import was taken back, and not by the user's own choice.
    TakenBack(Uuid),
    /// The user deleted them for good.
    Deleted,
    Trashed,
}

/// The photos and videos after `after` that stand for themselves, with their hashes.
pub fn leaders(conn: &Connection, import: Uuid, after: i64, limit: u32) -> rusqlite::Result<Vec<(i64, String)>> {
    let mut statement = conn.prepare(
        "SELECT id, sha256 FROM import_entries WHERE import_id = ?1 AND outcome IS NULL AND id > ?2 \
           AND kind IN ('photo', 'video') AND same_as IS NULL AND sha256 IS NOT NULL ORDER BY id LIMIT ?3",
    )?;
    statement.query_map((import.to_string(), after, limit), |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

/// Marks which of the next photos and videos after `after` `user` has in Elea or deleted there; returns the last one
/// looked at.
pub fn recognise(conn: &Connection, import: Uuid, user: Uuid, after: i64, limit: u32) -> rusqlite::Result<Option<i64>> {
    let mut mark = conn.prepare("UPDATE import_entries SET known = ?2 WHERE id = ?1")?;
    let leaders = leaders(conn, import, after, limit)?;
    for (id, sha256) in &leaders {
        let known = match known(conn, user, sha256)? {
            Some(Known::Present(_)) => "present",
            Some(Known::Deleted) => "deleted",
            Some(Known::Trashed) => "trashed",
            Some(Known::TakenBack(_)) | None => continue,
        };
        mark.execute((id, known))?;
    }
    Ok(leaders.last().map(|(id, _)| *id))
}

pub fn known(conn: &Connection, user: Uuid, sha256: &str) -> rusqlite::Result<Option<Known>> {
    let found = conn
        .prepare(concat!(
            "SELECT a.id, a.trashed_at IS NOT NULL FROM resources r JOIN assets a ON a.id = r.asset_id ",
            in_library_of!("a.library_id", "?1"),
            " WHERE r.blob_sha256 = ?2 ORDER BY a.trashed_at IS NOT NULL LIMIT 1",
        ))?
        .query_row((user.to_string(), sha256), |row| Ok((uuid(row, 0)?, row.get(1)?)))
        .optional()?;
    match found {
        Some((asset, true)) => {
            Ok(Some(if is_taken_back(conn, user, asset)? { Known::TakenBack(asset) } else { Known::Trashed }))
        }
        Some((asset, false)) => Ok(Some(Known::Present(asset))),
        None => Ok(conn
            .prepare("SELECT EXISTS (SELECT 1 FROM deleted_files WHERE user_id = ?1 AND sha256 = ?2)")?
            .query_row((user.to_string(), sha256), |row| row.get::<_, bool>(0))?
            .then_some(Known::Deleted)),
    }
}

/// Records the albums of the import: the directory of each and its title.
pub fn record_albums(conn: &Connection, import: Uuid, albums: &[(String, String)]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("INSERT INTO import_albums (import_id, directory, title) VALUES (?1, ?2, ?3)")?;
    for (directory, title) in albums {
        statement.execute((import.to_string(), directory, title))?;
    }
    Ok(())
}

/// What the preview counts in the entries; the rest of it stays empty.
pub fn preview(conn: &Connection, import: Uuid, takeout: bool) -> rusqlite::Result<ImportPreview> {
    let id = import.to_string();
    let counted = conn.query_row(
        "SELECT \
           coalesce(sum(own AND kind = 'photo'), 0), coalesce(sum(own AND kind = 'video'), 0), \
           coalesce(sum(own AND known = 'present'), 0), coalesce(sum(own AND known IN ('deleted', 'trashed')), 0), \
           coalesce(sum(own AND known IS NULL AND dated = 0 AND json_extract(facts, '$.takenAt') IS NULL), 0), \
           coalesce(sum(own AND known IS NULL AND json_extract(facts, '$.others') IS 1), 0), \
           coalesce(sum(own AND known IS NULL AND json_extract(facts, '$.archived') IS 1), 0), \
           coalesce(sum(own AND facts IS NULL), 0), \
           coalesce(sum(iif(outcome IS NULL AND known IS NULL, size, 0)), 0) \
         FROM (SELECT *, outcome IS NULL AND part_of IS NULL AS own FROM import_entries \
               WHERE import_id = ?1 AND kind IN ('photo', 'video') AND same_as IS NULL)",
        [&id],
        |row| {
            let number = |index| unsigned(index, row.get(index)?);
            Ok(ImportPreview {
                takeout,
                photos: number(0)?,
                videos: number(1)?,
                already_there: number(2)?,
                deleted_before: number(3)?,
                without_date: number(4)?,
                from_others: number(5)?,
                archived: number(6)?,
                without_data: if takeout { number(7)? } else { 0 },
                new_bytes: number(8)?,
                ..ImportPreview::default()
            })
        },
    )?;
    let ended = |condition: &str| {
        conn.query_row(
            &format!("SELECT count(*) FROM import_entries WHERE import_id = ?1 AND {condition}"),
            [&id],
            |row| unsigned(0, row.get(0)?),
        )
    };
    let hidden = |reason: ImportReason| {
        Ok::<_, rusqlite::Error>(format!("same_as IS NULL AND part_of IS NULL AND reason = '{}'", text(reason)?))
    };
    Ok(ImportPreview {
        trashed: ended(&hidden(ImportReason::GoogleTrash)?)?,
        locked: ended(&hidden(ImportReason::GoogleLocked)?)?,
        unreadable: ended("outcome = 'failed'")?,
        other_files: ended(&format!(
            "(kind IN ('other', 'xmp') OR reason = '{}') AND outcome = 'skipped'",
            text(ImportReason::OtherService)?
        ))?,
        sidecars: conn.query_row(
            "SELECT count(*) FROM import_entries e JOIN import_entries p ON p.id = e.part_of \
               JOIN import_entries l ON l.id = coalesce(p.same_as, p.id) \
             WHERE e.import_id = ?1 AND e.kind = 'xmp' AND l.outcome IS NULL AND coalesce(l.known, 'present') = 'present'",
            [&id],
            |row| unsigned(0, row.get(0)?),
        )?,
        albums: conn.query_row("SELECT count(*) FROM import_albums WHERE import_id = ?1", [&id], |row| {
            unsigned(0, row.get(0)?)
        })?,
        ..counted
    })
}

/// A file that is being brought in.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub directory: String,
    pub name: String,
    pub video: bool,
    pub modified_at: Option<i64>,
    pub facts: Option<Facts>,
    pub part_of: Option<(Part, i64)>,
}

impl Entry {
    /// What the file was called before it was exported, as far as that is known.
    pub fn original_name(&self) -> &str {
        let title = self.facts.as_ref().and_then(|facts| facts.title.as_deref());
        title.filter(|title| self.part_of.is_none() && title.contains('.')).unwrap_or(&self.name)
    }

    /// When the file was made, for want of a capture time in it. In a Takeout that is the day of the export unless
    /// Google says more.
    pub fn created_at(&self) -> Option<i64> {
        match &self.facts {
            Some(facts) => facts.taken_at,
            None => self.modified_at.filter(|_| !is_takeout(&self.directory)),
        }
    }
}

pub fn entry(conn: &Connection, id: i64) -> rusqlite::Result<Entry> {
    conn.query_row(
        "SELECT directory, name, kind = 'video', modified_at, facts, part_of, part_role FROM import_entries \
         WHERE id = ?1",
        [id],
        |row| {
            let role = match row.get::<_, Option<String>>(6)?.as_deref() {
                Some("edited") => Some(Part::Edited),
                Some("motion") => Some(Part::Motion),
                Some("xmp") => Some(Part::Xmp),
                Some(other) => return Err(super::unknown(6, other)),
                None => None,
            };
            Ok(Entry {
                id,
                directory: row.get(0)?,
                name: row.get(1)?,
                video: row.get(2)?,
                modified_at: row.get(3)?,
                facts: facts(row, 4)?,
                part_of: role.zip(row.get(5)?),
            })
        },
    )
}

/// Which files that come in have no outcome yet.
const PENDING: &str = "e.kind IN ('photo', 'video', 'xmp') AND e.outcome IS NULL";
/// Which of them can be read now: not the copies of others, nor what waits for the photo it belongs to.
const READY: &str = "e.kind IN ('photo', 'video', 'xmp') AND e.outcome IS NULL AND e.same_as IS NULL \
    AND (e.part_of IS NULL OR EXISTS (SELECT 1 FROM import_entries o WHERE o.id = e.part_of AND o.outcome IS NOT NULL))";

pub fn pending(conn: &Connection, import: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        &format!("SELECT count(*) FROM import_entries e WHERE e.import_id = ?1 AND {PENDING}"),
        [import.to_string()],
        |row| unsigned(0, row.get(0)?),
    )
}

/// A single file that can be read now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadyFile {
    pub entry: i64,
    /// What was uploaded, or the folder on the server it is in.
    pub file: Uuid,
    /// Its path in that folder.
    pub path: Vec<u8>,
}

/// Up to `limit` single files that can be read now.
pub fn ready_files(conn: &Connection, import: Uuid, limit: u32) -> rusqlite::Result<Vec<ReadyFile>> {
    let mut statement = conn.prepare(&format!(
        "SELECT e.id, e.file_id, coalesce(e.raw_path, CAST(e.path AS BLOB)) \
         FROM import_entries e JOIN import_files f ON f.id = e.file_id AND f.kind IN ('file', 'folder') \
         WHERE e.import_id = ?1 AND {READY} ORDER BY e.id LIMIT ?2"
    ))?;
    statement
        .query_map((import.to_string(), limit), |row| {
            Ok(ReadyFile { entry: row.get(0)?, file: uuid(row, 1)?, path: row.get(2)? })
        })?
        .collect()
}

/// What can be read now in the archive `file`, as position and entry.
pub fn ready_in(conn: &Connection, file: Uuid) -> rusqlite::Result<Vec<(i64, i64)>> {
    let mut statement =
        conn.prepare(&format!("SELECT e.position, e.id FROM import_entries e WHERE e.file_id = ?1 AND {READY}"))?;
    statement.query_map([file.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
}

/// Records what became of a file.
pub fn end(
    conn: &Connection,
    id: i64,
    outcome: Outcome,
    reason: Option<ImportReason>,
    asset: Option<Uuid>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET outcome = ?2, reason = ?3, asset_id = ?4 WHERE id = ?1",
        (id, outcome.name(), reason.map(text).transpose()?, asset.map(|asset| asset.to_string())),
    )?;
    Ok(())
}

/// What Google's description says.
pub fn description(conn: &Connection, id: i64) -> rusqlite::Result<Facts> {
    conn.query_row("SELECT facts FROM import_entries WHERE id = ?1", [id], |row| facts(row, 0))
        .map(Option::unwrap_or_default)
}

/// Records what a description did to an asset from before: whether that has something new, and what to know about it.
pub fn record_described(
    conn: &Connection,
    id: i64,
    asset: Uuid,
    news: bool,
    remark: Option<ImportReason>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET told = told OR ?3, asset_id = ?2, reason = coalesce(?4, reason) WHERE id = ?1",
        (id, asset.to_string(), news, remark.map(text).transpose()?),
    )?;
    Ok(())
}

/// Records that the `.xmp` file gave the asset stars, keywords or a caption, unless the import brought that itself.
pub fn record_told(conn: &Connection, import: Uuid, id: i64, asset: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET told = 1 WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM import_entries \
           WHERE import_id = ?2 AND asset_id = ?3 AND outcome = 'created')",
        (id, import.to_string(), asset.to_string()),
    )?;
    Ok(())
}

/// The asset in `library` with the bytes of the file, and whether it is in the trash, which one that is not goes before.
pub fn asset_in(conn: &Connection, id: i64, library: Uuid) -> rusqlite::Result<Option<(Uuid, bool)>> {
    conn.query_row(
        "SELECT a.id, a.trashed_at IS NOT NULL FROM import_entries e JOIN resources r ON r.blob_sha256 = e.sha256 \
           JOIN assets a ON a.id = r.asset_id WHERE e.id = ?1 AND a.library_id = ?2 \
         ORDER BY a.trashed_at IS NOT NULL, a.id LIMIT 1",
        (id, library.to_string()),
        |row| Ok((uuid(row, 0)?, row.get(1)?)),
    )
    .optional()
}

/// What became of a file others wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ended {
    pub asset: Option<Uuid>,
    pub created: bool,
    pub skipped: bool,
    pub reason: Option<ImportReason>,
}

pub fn ended(conn: &Connection, id: i64) -> rusqlite::Result<Ended> {
    conn.query_row(
        "SELECT asset_id, outcome IS 'created', outcome IS 'skipped', reason FROM import_entries WHERE id = ?1",
        [id],
        |row| {
            Ok(Ended {
                asset: optional_uuid(row, 0)?,
                created: row.get(1)?,
                skipped: row.get(2)?,
                reason: row.get::<_, Option<String>>(3)?.map(|_| parsed(row, 3)).transpose()?,
            })
        },
    )
}

/// A copy of a file that has its outcome, with the asset it is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettledCopy {
    pub id: i64,
    pub asset: Option<Uuid>,
}

pub fn settled_copies(conn: &Connection, import: Uuid, limit: u32) -> rusqlite::Result<Vec<SettledCopy>> {
    let mut statement = conn.prepare(&format!(
        "SELECT e.id, l.asset_id FROM import_entries e JOIN import_entries l ON l.id = e.same_as \
         WHERE e.import_id = ?1 AND {PENDING} AND l.outcome IS NOT NULL ORDER BY e.id LIMIT ?2"
    ))?;
    statement
        .query_map((import.to_string(), limit), |row| {
            Ok(SettledCopy { id: row.get(0)?, asset: optional_uuid(row, 1)? })
        })?
        .collect()
}

/// Gives a copy the outcome and reason of the file that stands for it and is in no asset.
pub fn copy_outcome(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET outcome = l.outcome, reason = l.reason FROM import_entries l \
         WHERE import_entries.id = ?1 AND l.id = import_entries.same_as",
        [id],
    )?;
    Ok(())
}

/// Lets every photo and video that still waits for another file come in on its own.
pub fn part_all(conn: &Connection, import: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE import_entries SET part_of = NULL, part_role = NULL \
         WHERE import_id = ?1 AND outcome IS NULL AND kind <> 'xmp'",
        [import.to_string()],
    )?;
    Ok(())
}

/// Leaves out what the user chose not to bring.
pub fn leave_out(conn: &Connection, import: Uuid, options: ImportOptions) -> rusqlite::Result<()> {
    for (brings, fact, reason) in [
        (options.archived, "archived", ImportReason::ArchivedLeftOut),
        (options.others, "others", ImportReason::OthersLeftOut),
    ] {
        if !brings {
            conn.execute(
                &format!(
                    "UPDATE import_entries AS e SET outcome = 'skipped', reason = ?2 WHERE e.import_id = ?1 \
                     AND {PENDING} AND e.same_as IS NULL AND json_extract(e.facts, '$.{fact}') = 1"
                ),
                (import.to_string(), text(reason)?),
            )?;
        }
    }
    Ok(())
}

/// Whether an import of `user` made the asset.
pub fn brought(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM import_entries e JOIN imports i ON i.id = e.import_id \
           WHERE e.asset_id = ?1 AND e.outcome = 'created' AND i.user_id = ?2)",
        (asset.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Up to `limit` assets the import made, after the entry `after`, with the entry of each.
pub fn created(conn: &Connection, import: Uuid, after: i64, limit: u32) -> rusqlite::Result<Vec<(i64, Uuid)>> {
    let mut statement = conn.prepare(
        "SELECT id, asset_id FROM import_entries WHERE import_id = ?1 AND outcome = 'created' AND id > ?2 \
         ORDER BY id LIMIT ?3",
    )?;
    statement.query_map((import.to_string(), after, limit), |row| Ok((row.get(0)?, uuid(row, 1)?)))?.collect()
}

/// Records that the assets went to the trash with the import.
pub fn take_back(conn: &Connection, import: Uuid, assets: &[Uuid]) -> rusqlite::Result<()> {
    let mut statement = conn.prepare(
        "UPDATE import_entries SET outcome = 'undone', reason = NULL WHERE asset_id = ?1 AND import_id = ?2",
    )?;
    for asset in assets {
        statement.execute((asset.to_string(), import.to_string()))?;
    }
    Ok(())
}

/// Whether the asset is in the trash because `user` took an import back, and not put there again since.
pub fn is_taken_back(conn: &Connection, user: Uuid, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM import_entries e JOIN imports i ON i.id = e.import_id \
           JOIN assets a ON a.id = e.asset_id \
           WHERE e.asset_id = ?1 AND e.outcome = 'undone' AND i.user_id = ?2 AND a.trashed_at <= i.changed_at)",
        (asset.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Which files the server failed at, so that they may come in at another try.
const FAILED: &str = "outcome = 'failed' AND reason = 'internal'";

pub fn has_failed(conn: &Connection, import: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM import_entries WHERE import_id = ?1 AND {FAILED})"),
        [import.to_string()],
        |row| row.get(0),
    )
}

/// Lets the files the server failed at be tried again.
pub fn retry(conn: &Connection, import: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        &format!("UPDATE import_entries SET outcome = NULL, reason = NULL WHERE import_id = ?1 AND {FAILED}"),
        [import.to_string()],
    )?;
    Ok(())
}

/// Up to `limit` files after the entry `after` that did not come in, or did with something to know about them.
pub fn report(conn: &Connection, import: Uuid, after: i64, limit: u16) -> rusqlite::Result<ImportReport> {
    let mut statement = conn.prepare(
        "SELECT e.id, f.name, e.path, e.outcome, e.reason FROM import_entries e JOIN import_files f ON f.id = e.file_id \
         WHERE e.import_id = ?1 AND e.id > ?2 AND e.reason IS NOT NULL ORDER BY e.id LIMIT ?3",
    )?;
    let mut remarks = statement
        .query_map((import.to_string(), after, i64::from(limit) + 1), |row| {
            let outcome = match row.get_ref(3)?.as_str_or_null()? {
                Some("skipped") => ImportOutcome::Skipped,
                Some("failed") => ImportOutcome::Failed,
                _ => ImportOutcome::Imported,
            };
            Ok((row.get(0)?, ImportRemark { file: row.get(1)?, path: row.get(2)?, outcome, reason: parsed(row, 4)? }))
        })?
        .collect::<rusqlite::Result<Vec<(i64, _)>>>()?;
    let has_more = remarks.len() > usize::from(limit);
    remarks.truncate(usize::from(limit));
    Ok(ImportReport {
        next: remarks.last().filter(|_| has_more).map(|(id, _)| *id),
        remarks: remarks.into_iter().map(|(_, remark)| remark).collect(),
    })
}
