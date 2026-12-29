//! Trims of videos: the part of its file that a video shows. As with the edits of photos, what the asset itself says of
//! its length and hashes stays that of its file, and every change is an entry of the video's history.
//!
//! The server makes a video of the part alone. Until that is there, whoever may see the whole video plays the part of
//! that; anybody else waits, as what was cut away may have been cut away on purpose.

use std::path::PathBuf;
use std::time::Duration;

use axum::http::StatusCode;
use elea_media::{CopyFormat, Cut, Recorded, VideoFacts};
use elea_protocol::{AssetTrim, Capture, EditAuthor, EditState, TrimAction, TrimHistory, TrimHistoryEntry, VideoTrim};
use jiff::tz::Offset;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::{VideoSource, capture, optional_unsigned, optional_uuid, sha256, video_source};
use super::edits::history::Author;
use super::sight::join_seen_by;
use super::{next_seq, time, unsigned, uuid};
use crate::derived::Derived;
use crate::error::Error;
use crate::export::names::{self, Name};
use crate::storage::Sha256;

/// The duration of what asset `a` shows, that of its part from the moment it is trimmed.
macro_rules! shown_duration {
    () => {
        "ifnull((SELECT t.end_ms - t.start_ms FROM trims t WHERE t.asset_id = a.id), a.duration_ms)"
    };
}
pub(super) use shown_duration;

/// About how many bytes the part of trim `t` takes of asset `a`, whose file has blob `b`.
const SHARE: &str = "b.size * (t.end_ms - t.start_ms) / max(ifnull(a.duration_ms, 0), t.end_ms)";

/// Shows only a part of a video, of whatever is shown now, and returns whether that changed it.
pub fn set(conn: &Connection, by: &Author, asset: Uuid, trim: VideoTrim) -> Result<bool, Error> {
    check_videos(conn, &[asset])?;
    let duration = duration(conn, asset)?.unwrap_or(0);
    if !trim.is_valid(duration) {
        let message = "a trim lies within the video and leaves at least a second of it";
        return Err(Error::bad_request("invalid_trim", message));
    }
    let trim = Some(trim).filter(|trim| !trim.is_whole(duration));
    let action = if trim.is_some() { TrimAction::Trimmed } else { TrimAction::Reset };
    Ok(change(conn, by, asset, action, trim, next_seq(conn)?)?)
}

/// Shows the whole of the videos again and returns those it changed.
pub fn reset(conn: &Connection, by: &Author, assets: &[Uuid]) -> Result<Vec<Uuid>, Error> {
    let seq = next_seq(conn)?;
    let mut changed = Vec::new();
    for &asset in assets {
        if change(conn, by, asset, TrimAction::Reset, None, seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Undoes what the user did with `command` and returns the videos it changed, those in the trash included. One trimmed
/// again since keeps that; undoing the later trim then leads back to before this one.
pub fn undo(conn: &Connection, by: &Author, command: Uuid) -> Result<Vec<Uuid>, Error> {
    let assets: Vec<Uuid> = conn
        .prepare(concat!(
            "UPDATE trim_history SET undone = 1 \
             WHERE command_id = ?1 AND user_id = ?2 AND NOT undone AND action <> 'undone' \
               AND EXISTS (SELECT 1 FROM assets a ",
            join_seen_by!("a", "?2"),
            " WHERE a.id = trim_history.asset_id) RETURNING asset_id",
        ))?
        .query_map((command.to_string(), by.user.to_string()), |row| uuid(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    if assets.is_empty() && !changed_nothing(conn, by.user, command)? {
        return Err(Error::not_found("video_trim_not_found"));
    }
    let mut left = conn.prepare(
        "SELECT start_ms, end_ms FROM trim_history \
         WHERE asset_id = ?1 AND NOT undone AND action <> 'undone' ORDER BY id DESC LIMIT 1",
    )?;
    let seq = next_seq(conn)?;
    let mut changed = Vec::new();
    for asset in assets {
        let trim = left.query_row([asset.to_string()], |row| optional_trim(row, 0)).optional()?.flatten();
        if change(conn, by, asset, TrimAction::Undone, trim, seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Whether `user` trimmed videos with `command` without changing any they still see: all of them were like that already,
/// or are gone. Whether one is deleted or only out of sight is not told.
fn changed_nothing(conn: &Connection, user: Uuid, command: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        concat!(
            "SELECT EXISTS (SELECT 1 FROM commands WHERE id = ?1 AND user_id = ?2 \
                 AND kind IN ('setVideoTrim', 'resetVideoTrim')) \
               AND NOT EXISTS (SELECT 1 FROM trim_history h JOIN assets a ON a.id = h.asset_id ",
            join_seen_by!("a", "?2"),
            " WHERE h.command_id = ?1)",
        ),
        (command.to_string(), user.to_string()),
        |row| row.get(0),
    )
}

/// Shows `trim` of a video from now on and says so in its history, unless it does already. Returns whether the server
/// has to make or remove something for it: also when it failed to before.
fn change(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    action: TrimAction,
    trim: Option<VideoTrim>,
    seq: i64,
) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    if trim != current(conn, asset)? {
        conn.execute(
            "INSERT INTO trim_history (asset_id, command_id, user_id, created_at, action, start_ms, end_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (
                &id,
                by.command.to_string(),
                by.user.to_string(),
                by.now,
                name(action),
                trim.map(|trim| signed(trim.start_ms)).transpose()?,
                trim.map(|trim| signed(trim.end_ms)).transpose()?,
            ),
        )?;
    }
    let changed = match trim {
        Some(VideoTrim { start_ms, end_ms }) => conn.execute(
            "INSERT INTO trims (asset_id, start_ms, end_ms, state) VALUES (?1, ?2, ?3, 'pending') \
             ON CONFLICT (asset_id) DO UPDATE SET start_ms = excluded.start_ms, end_ms = excluded.end_ms, \
               state = iif((rendered_start_ms, rendered_end_ms) IS (excluded.start_ms, excluded.end_ms), \
                 'ready', 'pending') \
             WHERE (start_ms, end_ms) IS NOT (excluded.start_ms, excluded.end_ms) OR state = 'failed'",
            (&id, signed(start_ms)?, signed(end_ms)?),
        )?,
        None => conn.execute("DELETE FROM trims WHERE asset_id = ?1", [&id])?,
    };
    if changed > 0 {
        conn.execute("UPDATE assets SET seq = ?1 WHERE id = ?2", (seq, id))?;
    }
    Ok(changed > 0)
}

/// Gives `copy` the trim of `asset`, to be made from its own file, and its history. That goes without the commands: an
/// undo is of the video it was made for.
pub fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO trims (asset_id, start_ms, end_ms, state) \
         SELECT ?2, start_ms, end_ms, 'pending' FROM trims WHERE asset_id = ?1",
        (asset.to_string(), copy.to_string()),
    )?;
    copy_history(conn, asset, copy)
}

fn copy_history(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO trim_history (asset_id, user_id, created_at, action, start_ms, end_ms, undone) \
         SELECT ?2, user_id, created_at, action, start_ms, end_ms, undone FROM trim_history WHERE asset_id = ?1 \
         ORDER BY id",
        (asset.to_string(), copy.to_string()),
    )?;
    Ok(())
}

/// A video that is not trimmed takes over the trim of the first of `others` that has one and is as long: in one of
/// another length the times would mean something else. One that never was takes over the history, too. Returns whether
/// it did.
pub fn take_over(conn: &Connection, by: &Author, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<bool> {
    /// Copies of one video differ by as much, a frame of sound or two.
    const SAME_LENGTH_MS: u64 = 100;
    if current(conn, kept)?.is_some() {
        return Ok(false);
    }
    let Some(own) = duration(conn, kept)? else { return Ok(false) };
    for &other in others {
        if let Some(trim) = current(conn, other)?
            && duration(conn, other)?.is_some_and(|length| length.abs_diff(own) <= SAME_LENGTH_MS)
            && let trim = (VideoTrim { end_ms: trim.end_ms.min(own), ..trim })
            && trim.is_valid(own)
        {
            let is_new = conn.query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM trim_history WHERE asset_id = ?1)",
                [kept.to_string()],
                |row| row.get(0),
            )?;
            if is_new {
                copy_history(conn, other, kept)?;
            }
            return change(conn, by, kept, TrimAction::TakenOver, Some(trim), next_seq(conn)?);
        }
    }
    Ok(false)
}

/// Refuses with `not_a_video` when some of the assets are photos. One that moves is a photo, too.
fn check_videos(conn: &Connection, assets: &[Uuid]) -> Result<(), Error> {
    let mut statement = conn.prepare("SELECT kind = 'video' FROM assets WHERE id = ?1")?;
    let mut others = Vec::new();
    for asset in assets {
        if !statement.query_row([asset.to_string()], |row| row.get::<_, bool>(0))? {
            others.push(*asset);
        }
    }
    if others.is_empty() {
        return Ok(());
    }
    Err(Error::Assets {
        status: StatusCode::CONFLICT,
        code: "not_a_video",
        message: "some assets are photos",
        asset_ids: others,
    })
}

/// The length of the whole video in milliseconds.
fn duration(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<u64>> {
    conn.query_row("SELECT duration_ms FROM assets WHERE id = ?1", [asset.to_string()], |row| optional_unsigned(row, 0))
}

pub fn current(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<VideoTrim>> {
    conn.query_row("SELECT start_ms, end_ms FROM trims WHERE asset_id = ?1", [asset.to_string()], |row| trim(row, 0))
        .optional()
}

/// A video that was made of a part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendering {
    pub id: Uuid,
    pub trim: VideoTrim,
    /// The file it was made from.
    pub source: Sha256,
    pub thumbhash: Vec<u8>,
    /// How a download copies the part of that file. Without it a download is the video made of the part.
    pub copy: Option<PartCopy>,
}

/// How a part is copied from a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartCopy {
    /// How much later than chosen it begins.
    pub delay_ms: u64,
    pub format: CopyFormat,
}

/// The video last made of a part, which may be another part than the video shows by now.
pub fn rendering(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Rendering>> {
    conn.query_row(
        "SELECT rendering_id, rendered_start_ms, rendered_end_ms, source_sha256, thumbhash, copy_delay_ms, copy_type \
         FROM trims WHERE asset_id = ?1 AND rendering_id IS NOT NULL",
        [asset.to_string()],
        |row| {
            let copy = match (optional_unsigned(row, 5)?, row.get::<_, Option<String>>(6)?) {
                (Some(delay_ms), Some(mime_type)) => {
                    let format = [CopyFormat::Mp4, CopyFormat::QuickTime]
                        .into_iter()
                        .find(|format| format.mime_type() == mime_type)
                        .ok_or_else(|| super::unknown(6, &mime_type))?;
                    Some(PartCopy { delay_ms, format })
                }
                _ => None,
            };
            Ok(Rendering {
                id: uuid(row, 0)?,
                trim: trim(row, 1)?,
                source: sha256(row, 3)?,
                thumbhash: row.get(4)?,
                copy,
            })
        },
    )
    .optional()
}

/// The video made of the very part the asset shows; `None` when it is not made yet.
pub fn ready(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Rendering>> {
    let current = current(conn, asset)?;
    Ok(rendering(conn, asset)?.filter(|rendering| Some(rendering.trim) == current))
}

/// What there is to make: the part and the file it is of, and what was made last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub trim: VideoTrim,
    pub source: VideoSource,
    pub last: Option<Rendering>,
}

/// `None` when the video is not trimmed or not there yet.
pub fn order(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Order>> {
    let (Some(trim), Some(source)) = (current(conn, asset)?, video_source(conn, asset)?) else { return Ok(None) };
    Ok(Some(Order { trim, source, last: rendering(conn, asset)? }))
}

/// Shows `rendering`, made for `made_for`, unless there is something else to make or to show by now; returns whether it
/// does.
pub fn record(conn: &Connection, asset: Uuid, made_for: &Order, rendering: &Rendering) -> rusqlite::Result<bool> {
    if order(conn, asset)?.as_ref() != Some(made_for) {
        return Ok(false);
    }
    conn.execute(
        "UPDATE trims SET state = 'ready', rendering_id = ?2, rendered_start_ms = start_ms, rendered_end_ms = end_ms, \
           source_sha256 = ?3, thumbhash = ?4, copy_delay_ms = ?5, copy_type = ?6 WHERE asset_id = ?1",
        (
            asset.to_string(),
            rendering.id.to_string(),
            rendering.source.to_string(),
            &rendering.thumbhash,
            rendering.copy.map(|copy| signed(copy.delay_ms)).transpose()?,
            rendering.copy.map(|copy| copy.format.mime_type()),
        ),
    )?;
    super::assets::touch(conn, asset)?;
    Ok(true)
}

/// What a download of a trimmed video holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub rendering: Rendering,
    /// About how many bytes it takes: the share of the part in its file.
    pub size: u64,
    recorded: Option<Capture>,
    filename: Option<String>,
}

impl Download {
    pub fn format(&self) -> CopyFormat {
        self.rendering.copy.map_or(CopyFormat::Mp4, |copy| copy.format)
    }

    /// When the video was recorded, as the asset says by now.
    pub fn recorded(&self) -> Option<Recorded> {
        let Capture { local, offset_seconds, .. } = self.recorded.as_ref()?;
        let local = jiff::Timestamp::from_second(local.assume_utc().unix_timestamp()).ok()?;
        Some(Recorded {
            local: Offset::UTC.to_datetime(local),
            offset: offset_seconds.and_then(|seconds| Offset::from_seconds(seconds).ok()),
        })
    }

    /// All that the file tells: the time by the clock there. The offset from UTC would say in which part of the world.
    pub fn facts(&self) -> VideoFacts {
        let recorded = self.recorded().map(|recorded| Recorded { offset: None, ..recorded });
        VideoFacts { recorded, position: None }
    }

    /// Where it is, once it is made. A corrected time of the recording makes it another file.
    pub fn path(&self, derived: &Derived, asset: Uuid) -> PathBuf {
        let recorded = self
            .recorded()
            .map_or_else(|| "unknown".to_owned(), |Recorded { local, .. }| local.strftime("%Y%m%dT%H%M%S").to_string());
        derived.trimmed_copy_path(asset, self.rendering.id, &recorded, self.format().extension())
    }

    /// The name it is saved under, which tells it from its original: `IMG_0001-trimmed.mp4`.
    pub fn filename(&self) -> String {
        let stem =
            self.filename.as_deref().and_then(names::sanitize).map_or_else(|| "video".to_owned(), |name| name.stem);
        self.named(stem).numbered(1)
    }

    pub fn named(&self, stem: String) -> Name {
        Name { stem, extension: Some(self.format().extension().to_owned()) }.tagged("trimmed")
    }
}

/// `None` while the video of the part the asset shows is not made.
pub fn download(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Download>> {
    let Some(rendering) = ready(conn, asset)? else { return Ok(None) };
    conn.query_row(
        &format!(
            "SELECT {SHARE}, p.original_filename, a.captured_local, a.captured_nanos, a.captured_offset, a.capture_source \
             FROM trims t JOIN assets a ON a.id = t.asset_id JOIN resources p ON p.id = a.primary_resource_id \
               JOIN blobs b ON b.sha256 = ?2 \
             WHERE t.asset_id = ?1"
        ),
        (asset.to_string(), rendering.source.to_string()),
        |row| {
            Ok(Download {
                rendering: rendering.clone(),
                size: unsigned(0, row.get(0)?)?,
                filename: row.get(1)?,
                recorded: capture(row, 2)?,
            })
        },
    )
    .optional()
}

/// Says that the part could not be copied after all, unless another video was made meanwhile. A download is the video
/// made of the part from now on.
pub fn give_up_copy(conn: &Connection, asset: Uuid, rendering: Uuid) -> rusqlite::Result<()> {
    let changed = conn.execute(
        "UPDATE trims SET copy_delay_ms = NULL, copy_type = NULL WHERE asset_id = ?1 AND rendering_id = ?2",
        (asset.to_string(), rendering.to_string()),
    )?;
    if changed > 0 { super::assets::touch(conn, asset) } else { Ok(()) }
}

/// Says that no video could be made of `trim`, unless it changed or was made meanwhile.
pub fn fail(conn: &Connection, asset: Uuid, trim: VideoTrim) -> rusqlite::Result<()> {
    let failed = conn.execute(
        "UPDATE trims SET state = 'failed' \
         WHERE asset_id = ?1 AND (start_ms, end_ms) = (?2, ?3) AND state = 'pending'",
        (asset.to_string(), signed(trim.start_ms)?, signed(trim.end_ms)?),
    )?;
    if failed > 0 { super::assets::touch(conn, asset) } else { Ok(()) }
}

/// The trim as clients see it.
pub fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<AssetTrim>> {
    conn.query_row(
        "SELECT start_ms, end_ms, state, rendering_id, copy_delay_ms FROM trims WHERE asset_id = ?1",
        [asset.to_string()],
        |row| {
            let state: String = row.get(2)?;
            let state = match state.as_str() {
                "pending" => EditState::Pending,
                "ready" => EditState::Ready,
                "failed" => EditState::Failed,
                _ => return Err(super::unknown(2, &state)),
            };
            let VideoTrim { start_ms, end_ms } = trim(row, 0)?;
            let is_ready = state == EditState::Ready;
            Ok(AssetTrim {
                start_ms,
                end_ms,
                state,
                rendering_id: optional_uuid(row, 3)?.filter(|_| is_ready),
                download_delay_ms: optional_unsigned(row, 4)?.filter(|_| is_ready),
            })
        },
    )
    .optional()
}

pub fn history(conn: &Connection, asset: Uuid) -> rusqlite::Result<TrimHistory> {
    let mut statement = conn.prepare(
        "SELECT h.id, h.action, u.id, u.name, h.created_at, h.start_ms, h.end_ms, h.undone \
         FROM trim_history h LEFT JOIN users u ON u.id = h.user_id WHERE h.asset_id = ?1 ORDER BY h.id",
    )?;
    let entries = statement.query_map([asset.to_string()], |row| {
        let action: String = row.get(1)?;
        let author = match optional_uuid(row, 2)? {
            Some(id) => Some(EditAuthor { id, name: row.get(3)? }),
            None => None,
        };
        Ok(TrimHistoryEntry {
            id: row.get(0)?,
            action: [TrimAction::Trimmed, TrimAction::Reset, TrimAction::Undone, TrimAction::TakenOver]
                .into_iter()
                .find(|known| name(*known) == action)
                .ok_or_else(|| super::unknown(1, &action))?,
            author,
            created_at: time(row, 4)?,
            trim: optional_trim(row, 5)?,
            undone: row.get(7)?,
        })
    })?;
    Ok(TrimHistory { entries: entries.collect::<rusqlite::Result<_>>()? })
}

/// About how many bytes the downloads of the trimmed videos in `library` take.
pub fn total_size(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        &format!(
            "SELECT coalesce(sum({SHARE}), 0) FROM trims t JOIN assets a ON a.id = t.asset_id \
             JOIN blobs b ON b.sha256 = t.source_sha256 \
             WHERE a.library_id = ?1 AND a.trashed_at IS NULL AND a.primary_resource_id IS NOT NULL AND t.state = 'ready'"
        ),
        [library.to_string()],
        |row| unsigned(0, row.get(0)?),
    )
}

/// How many entries the histories of the videos in `library` hold.
pub fn states_in(conn: &Connection, library: Uuid) -> rusqlite::Result<u64> {
    conn.query_row(
        "SELECT count(*) FROM trim_history h JOIN assets a ON a.id = h.asset_id WHERE a.library_id = ?1",
        [library.to_string()],
        |row| unsigned(0, row.get(0)?),
    )
}

/// The part as the media tools take it.
pub fn cut(trim: VideoTrim) -> Cut {
    Cut { start: Duration::from_millis(trim.start_ms), end: Duration::from_millis(trim.end_ms) }
}

fn name(action: TrimAction) -> &'static str {
    match action {
        TrimAction::Trimmed => "trimmed",
        TrimAction::Reset => "reset",
        TrimAction::Undone => "undone",
        TrimAction::TakenOver => "takenOver",
    }
}

fn trim(row: &Row<'_>, index: usize) -> rusqlite::Result<VideoTrim> {
    Ok(VideoTrim { start_ms: unsigned(index, row.get(index)?)?, end_ms: unsigned(index + 1, row.get(index + 1)?)? })
}

fn optional_trim(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<VideoTrim>> {
    if row.get_ref(index)?.data_type() == Type::Null { Ok(None) } else { trim(row, index).map(Some) }
}

fn signed(millis: u64) -> rusqlite::Result<i64> {
    i64::try_from(millis).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}
