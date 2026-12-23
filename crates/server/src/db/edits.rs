//! Edits of photos. The settings are kept with the asset, and next to them the picture the server drew of them, which
//! the asset then shows. What the asset itself says of its size and hashes stays that of its file: the finders of
//! duplicates and faces and the search go by the photo as it was taken, and removing an edit brings back exactly that.
//!
//! Each edit remembers what it replaced under its command, until the command is pruned.

use axum::http::StatusCode;
use elea_protocol::{
    AdjustmentMode, Adjustments, AssetEdit, AssetResource, CropArea, EditRendering, EditState, PhotoEdit,
    PhotosAdjustment, ResourceRole,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use uuid::Uuid;

use super::assets::{DisplaySource, SHOWN_FIRST, display_source, sha256};
use super::{next_seq, time, unsigned, uuid};
use crate::error::Error;
use crate::export::names;
use crate::storage::Sha256;

/// The media type of every rendering.
pub const MIME_TYPE: &str = "image/jpeg";

/// The width, height or thumbhash of what asset `a` shows: of its edit once that is drawn, else its own.
macro_rules! shown {
    ($column:literal) => {
        concat!("ifnull((SELECT e.", $column, " FROM edits e WHERE e.asset_id = a.id), a.", $column, ")")
    };
}
pub(super) use shown;

/// Whether asset `a` shows its edit, a still picture. The motion of a Live Photo would show what a crop took away.
macro_rules! shows_edit {
    () => {
        "EXISTS (SELECT 1 FROM edits e WHERE e.asset_id = a.id AND e.rendering_id IS NOT NULL)"
    };
}
pub(super) use shows_edit;

/// Sets the edit of a photo and returns whether that changed it.
pub fn set(conn: &Connection, command: Uuid, asset: Uuid, edit: PhotoEdit) -> Result<bool, Error> {
    check_photos(conn, &[asset])?;
    let size: Option<(Option<u32>, Option<u32>)> = conn
        .query_row(
            &format!(
                "SELECT r.width, r.height FROM assets a JOIN resources r ON r.asset_id = a.id \
                 WHERE a.id = ?1 AND r.metadata IS NOT NULL ORDER BY {SHOWN_FIRST} LIMIT 1"
            ),
            [asset.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let valid = matches!(size, Some((Some(width), Some(height))) if edit.is_valid(width, height));
    if !valid {
        return Err(Error::bad_request("invalid_edit", "the edit does not fit the photo"));
    }
    check_look(&edit.adjustments)?;
    let seq = remember(conn, command, &[asset])?;
    Ok(store(conn, asset, Some(edit), seq)?)
}

/// Changes light and colour of photos and returns those it changed.
pub fn adjust(conn: &Connection, command: Uuid, change: &PhotosAdjustment) -> Result<Vec<Uuid>, Error> {
    let PhotosAdjustment { asset_ids, adjustments, strength, mode } = change;
    check_photos(conn, asset_ids)?;
    check_look(adjustments)?;
    let adjustments = adjustments.clone().at_strength(*strength);
    let seq = remember(conn, command, asset_ids)?;
    let mut changed = Vec::new();
    for &asset in asset_ids {
        let mut edit = settings(conn, asset)?.unwrap_or_else(PhotoEdit::none);
        edit.adjustments = match mode {
            AdjustmentMode::Replace => adjustments.clone(),
            AdjustmentMode::Style => adjustments.clone().styled(&edit.adjustments),
        };
        if store(conn, asset, Some(edit), seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Refuses with `unknown_look` when the look cannot be drawn.
fn check_look(adjustments: &Adjustments) -> Result<(), Error> {
    match &adjustments.look {
        Some(look) if look.lut.is_some() || !elea_color::built_in_looks().contains_key(&look.name) => {
            Err(Error::bad_request("unknown_look", "the server does not have this look"))
        }
        _ => Ok(()),
    }
}

/// Turns photos as they are shown clockwise by quarters, on top of their edits, and returns those it changed.
pub fn turn(conn: &Connection, command: Uuid, assets: &[Uuid], quarters: u8) -> Result<Vec<Uuid>, Error> {
    check_photos(conn, assets)?;
    let seq = remember(conn, command, assets)?;
    let mut changed = Vec::new();
    for &asset in assets {
        let edit = settings(conn, asset)?.unwrap_or(PhotoEdit::none()).turned_by(quarters);
        if store(conn, asset, Some(edit), seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Shows the photos as their files are again and returns those it changed.
pub fn reset(conn: &Connection, command: Uuid, assets: &[Uuid]) -> rusqlite::Result<Vec<Uuid>> {
    let seq = remember(conn, command, assets)?;
    let mut changed = Vec::new();
    for &asset in assets {
        if store(conn, asset, None, seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Undoes the edit `user` made with `command` and returns the photos it changed. A photo edited again since keeps
/// that; undoing the later edit then leads back to before this one.
pub fn undo(conn: &Connection, user: Uuid, command: Uuid) -> Result<Vec<Uuid>, Error> {
    let mut statement = conn.prepare(
        "SELECT r.asset_id, r.settings, \
           (SELECT l.command_id FROM replaced_edits l \
            WHERE l.asset_id = r.asset_id AND l.seq > r.seq ORDER BY l.seq LIMIT 1) \
         FROM replaced_edits r JOIN commands c ON c.id = r.command_id WHERE r.command_id = ?1 AND c.user_id = ?2",
    )?;
    let replaced: Vec<(Uuid, Option<PhotoEdit>, Option<String>)> = statement
        .query_map((command.to_string(), user.to_string()), |row| {
            Ok((uuid(row, 0)?, optional_edit(row, 1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if replaced.is_empty() {
        return Err(Error::not_found("photo_edit_not_found"));
    }
    let assets: Vec<Uuid> = replaced.iter().map(|(asset, ..)| *asset).collect();
    super::assets::check_editable(conn, user, &assets)?;
    let seq = next_seq(conn)?;
    let mut changed = Vec::new();
    for (asset, settings, later) in replaced {
        if let Some(later) = later {
            conn.execute(
                "UPDATE replaced_edits SET settings = ?1 WHERE command_id = ?2 AND asset_id = ?3",
                (settings.as_ref().map(json).transpose()?, later, asset.to_string()),
            )?;
        } else if store(conn, asset, settings, seq)? {
            changed.push(asset);
        }
    }
    conn.execute("DELETE FROM replaced_edits WHERE command_id = ?1", [command.to_string()])?;
    Ok(changed)
}

/// Gives `copy` the edit of `asset`, to be drawn from its own files.
pub fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO edits (asset_id, settings, state) SELECT ?2, settings, 'pending' FROM edits WHERE asset_id = ?1",
        (asset.to_string(), copy.to_string()),
    )?;
    Ok(())
}

/// A photo that has no edit takes over that of the first of `others` that has one and the same shape: near duplicates
/// show the same part of a scene, but one of another shape was cut differently. Returns whether it did.
pub fn take_over(conn: &Connection, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<bool> {
    /// How far the ratios of the sides may be apart: as much as rounding does to a small copy.
    const SAME_SHAPE: f64 = 0.01;
    if settings(conn, kept)?.is_some() {
        return Ok(false);
    }
    let ratio = |asset: Uuid| -> rusqlite::Result<Option<f64>> {
        conn.query_row(
            "SELECT CAST(width AS REAL) / height FROM assets WHERE id = ?1 AND kind = 'image'",
            [asset.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map(Option::flatten)
    };
    let Some(own) = ratio(kept)? else { return Ok(false) };
    for &other in others {
        if let Some(edit) = settings(conn, other)?
            && ratio(other)?.is_some_and(|other| (other / own - 1.0).abs() <= SAME_SHAPE)
        {
            conn.execute("DELETE FROM replaced_edits WHERE asset_id = ?1", [kept.to_string()])?;
            return store(conn, kept, Some(edit), next_seq(conn)?);
        }
    }
    Ok(false)
}

/// Refuses with `not_a_photo` when some of the assets are videos.
pub(super) fn check_photos(conn: &Connection, assets: &[Uuid]) -> Result<(), Error> {
    let mut statement = conn.prepare("SELECT kind = 'image' FROM assets WHERE id = ?1")?;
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
        code: "not_a_photo",
        message: "only photos can be edited",
        asset_ids: others,
    })
}

/// Remembers what `command` replaces and returns the sequence number for its changes.
fn remember(conn: &Connection, command: Uuid, assets: &[Uuid]) -> rusqlite::Result<i64> {
    let seq = next_seq(conn)?;
    let mut statement = conn.prepare(
        "INSERT INTO replaced_edits (command_id, asset_id, seq, settings) \
         VALUES (?1, ?2, ?3, (SELECT settings FROM edits WHERE asset_id = ?2))",
    )?;
    for asset in assets {
        statement.execute((command.to_string(), asset.to_string(), seq))?;
    }
    Ok(seq)
}

/// Stores the edit and returns whether it is another one, or one to try again. The photo shows what it did until the
/// edit is drawn; without one it shows its file at once.
fn store(conn: &Connection, asset: Uuid, edit: Option<PhotoEdit>, seq: i64) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    let changed = if let Some(edit) = edit.filter(|edit| *edit != PhotoEdit::none()) {
        conn.execute(
            "INSERT INTO edits (asset_id, settings, state) VALUES (?1, ?2, 'pending') \
             ON CONFLICT (asset_id) DO UPDATE SET settings = excluded.settings, \
               state = iif(rendered_settings IS excluded.settings, 'ready', 'pending') \
             WHERE settings <> excluded.settings OR state = 'failed'",
            (&id, json(&edit)?),
        )? > 0
    } else {
        let was_drawn = rendering(conn, asset)?.is_some();
        let removed = conn.execute("DELETE FROM edits WHERE asset_id = ?1", [&id])? > 0;
        if was_drawn {
            faces_moved(conn, asset, seq)?;
        }
        removed
    };
    if changed {
        conn.execute("UPDATE assets SET seq = ?1 WHERE id = ?2", (seq, id))?;
    }
    Ok(changed)
}

/// Marks the faces of a photo as changed, whose places are those in the picture it shows.
fn faces_moved(conn: &Connection, asset: Uuid, seq: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE faces SET seq = ?1 WHERE asset_id = ?2", (seq, asset.to_string()))?;
    Ok(())
}

pub fn settings(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<PhotoEdit>> {
    conn.query_row("SELECT settings FROM edits WHERE asset_id = ?1", [asset.to_string()], |row| edit(row, 0)).optional()
}

/// A picture that was drawn of an edit.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendering {
    pub id: Uuid,
    pub settings: PhotoEdit,
    /// The file it was drawn from.
    pub source: Sha256,
    pub source_width: u32,
    pub source_height: u32,
    /// Of the full-size picture, as the next three.
    pub sha256: Sha256,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub thumbhash: Vec<u8>,
}

impl Rendering {
    /// Where the part `area` of the file is in the picture; one outside is an empty part at its edge.
    pub fn place(&self, area: CropArea) -> CropArea {
        let CropArea { left, top, width, height } = self.settings.place_of(area, self.source_width, self.source_height);
        let clip = |start: f64, length: f64| {
            let (from, to) = (start.clamp(0.0, 1.0), (start + length).clamp(0.0, 1.0));
            (from, to - from)
        };
        let ((left, width), (top, height)) = (clip(left, width), clip(top, height));
        CropArea { left, top, width, height }
    }

    /// The part of the file that a frame a user put at `place` in the picture is around, as far as it lies in the file;
    /// `None` when too little does. `before` is the part it was around: where the edit cut that and an edge is
    /// still at the rim of the picture, the edge stays where it was behind it.
    pub fn part_at(&self, place: CropArea, before: Option<CropArea>) -> Option<CropArea> {
        /// How far an edge that did not move may be off, as adding up fractions does.
        const ROUNDING: f64 = 1e-6;
        /// How much of each side has to be left. The middle of a frame within the picture is in the file, so a half is.
        const LEAST: f64 = 0.25;
        let (width, height) = (self.source_width, self.source_height);
        let before = before.map(|part| (self.settings.place_of(part, width, height), self.place(part)));
        let frame = before.filter(|(_, seen)| seen.width > 0.0 && seen.height > 0.0).map_or(place, |(whole, seen)| {
            let edges = |start: f64, length: f64, whole: (f64, f64), seen: (f64, f64)| {
                let edge = |now: f64, seen: f64, whole: f64| if (now - seen).abs() < ROUNDING { whole } else { now };
                let from = edge(start, seen.0, whole.0);
                (from, edge(start + length, seen.0 + seen.1, whole.0 + whole.1) - from)
            };
            let (left, width) = edges(place.left, place.width, (whole.left, whole.width), (seen.left, seen.width));
            let (top, height) = edges(place.top, place.height, (whole.top, whole.height), (seen.top, seen.height));
            CropArea { left, top, width, height }
        });
        let part = self.settings.part_at(frame, width, height);
        let clip = |start: f64, length: f64| {
            let (from, to) = (start.clamp(0.0, 1.0), (start + length).clamp(0.0, 1.0));
            (to - from >= length * LEAST).then_some((from, to - from))
        };
        let ((left, width), (top, height)) = (clip(part.left, part.width)?, clip(part.top, part.height)?);
        Some(CropArea { left, top, width, height })
    }
}

/// The picture a photo shows instead of its file.
pub fn rendering(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Rendering>> {
    conn.prepare(
        "SELECT rendering_id, rendered_settings, source_sha256, source_width, source_height, sha256, size, width, \
           height, thumbhash FROM edits WHERE asset_id = ?1 AND rendering_id IS NOT NULL",
    )?
    .query_row([asset.to_string()], |row| {
        Ok(Rendering {
            id: uuid(row, 0)?,
            settings: edit(row, 1)?,
            source: sha256(row, 2)?,
            source_width: row.get(3)?,
            source_height: row.get(4)?,
            sha256: sha256(row, 5)?,
            size: unsigned(6, row.get(6)?)?,
            width: row.get(7)?,
            height: row.get(8)?,
            thumbhash: row.get(9)?,
        })
    })
    .optional()
}

/// What there is to draw: the settings and the file the photo shows, and what was drawn last.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub settings: PhotoEdit,
    pub source: DisplaySource,
    pub last: Option<Rendering>,
}

/// `None` when the photo has no edit or is not there yet.
pub fn order(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Order>> {
    let (Some(settings), Some(source)) = (settings(conn, asset)?, display_source(conn, asset)?) else {
        return Ok(None);
    };
    Ok(Some(Order { settings, source, last: rendering(conn, asset)? }))
}

/// Shows `rendering`, drawn for `drawn_for`, unless there is something else to draw or to show by now; returns whether it
/// does.
pub fn record(
    conn: &Connection,
    asset: Uuid,
    drawn_for: &Order,
    rendering: &Rendering,
    now: i64,
) -> rusqlite::Result<bool> {
    let current = order(conn, asset)?.as_ref() == Some(drawn_for);
    if !current {
        return Ok(false);
    }
    let size = i64::try_from(rendering.size).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    conn.execute(
        "UPDATE edits SET state = 'ready', rendering_id = ?2, rendered_settings = settings, rendered_at = ?3, \
           source_sha256 = ?4, source_width = ?5, source_height = ?6, sha256 = ?7, size = ?8, width = ?9, \
           height = ?10, thumbhash = ?11 WHERE asset_id = ?1",
        (
            asset.to_string(),
            rendering.id.to_string(),
            now,
            rendering.source.to_string(),
            rendering.source_width,
            rendering.source_height,
            rendering.sha256.to_string(),
            size,
            rendering.width,
            rendering.height,
            &rendering.thumbhash,
        ),
    )?;
    let seq = next_seq(conn)?;
    conn.execute("UPDATE assets SET seq = ?1 WHERE id = ?2", (seq, asset.to_string()))?;
    faces_moved(conn, asset, seq)?;
    Ok(true)
}

/// Says that `settings` could not be drawn, unless they changed or were drawn meanwhile.
pub fn fail(conn: &Connection, asset: Uuid, settings: &PhotoEdit) -> rusqlite::Result<()> {
    let failed = conn.execute(
        "UPDATE edits SET state = 'failed' WHERE asset_id = ?1 AND settings = ?2 AND state = 'pending'",
        (asset.to_string(), json(settings)?),
    )?;
    if failed > 0 { super::assets::touch(conn, asset) } else { Ok(()) }
}

/// Whether the photo shows the very edit it has, not an earlier one or none.
pub fn is_drawn(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM edits WHERE asset_id = ?1 AND state = 'ready')",
        [asset.to_string()],
        |row| row.get(0),
    )
}

/// The edit as clients see it.
pub fn of_asset(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<AssetEdit>> {
    conn.prepare("SELECT settings, state, rendering_id, width, height, size FROM edits WHERE asset_id = ?1")?
        .query_row([asset.to_string()], |row| {
            let state: String = row.get(1)?;
            let state = match state.as_str() {
                "pending" => EditState::Pending,
                "ready" => EditState::Ready,
                "failed" => EditState::Failed,
                _ => return Err(super::unknown(1, &state)),
            };
            let rendering = match super::assets::optional_uuid(row, 2)? {
                Some(id) => {
                    Some(EditRendering { id, width: row.get(3)?, height: row.get(4)?, size: unsigned(5, row.get(5)?)? })
                }
                None => None,
            };
            Ok(AssetEdit { settings: edit(row, 0)?, state, rendering })
        })
        .optional()
}

/// The full-size picture as if it were a file of the asset, in the place of the one it is drawn from: apps from before
/// edits choose what to show by role, whether it is a RAW, and the newest id.
pub fn resource(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<AssetResource>> {
    conn.prepare(
        "SELECT e.rendering_id, e.sha256, e.size, e.width, e.height, e.rendered_at, p.original_filename, \
           a.display = 'raw' FROM edits e JOIN assets a ON a.id = e.asset_id \
         JOIN resources p ON p.id = a.primary_resource_id WHERE e.asset_id = ?1 AND e.rendering_id IS NOT NULL",
    )?
    .query_row([asset.to_string()], |row| {
        let raw = row.get(7)?;
        Ok(AssetResource {
            id: uuid(row, 0)?,
            role: if raw { ResourceRole::AlternatePhoto } else { ResourceRole::FullSizePhoto },
            sha256: row.get(1)?,
            size: unsigned(2, row.get(2)?)?,
            original_filename: Some(filename(row.get::<_, Option<String>>(6)?.as_deref())),
            mime_type: Some(MIME_TYPE.to_owned()),
            width: row.get(3)?,
            height: row.get(4)?,
            duration_ms: None,
            camera_raw: raw,
            created_at: time(row, 5)?,
        })
    })
    .optional()
}

/// The name an edited photo is saved under, which tells it from its original: `IMG_0001-edited.jpg`.
pub fn filename(original: Option<&str>) -> String {
    let stem = original.and_then(names::sanitize).map_or_else(|| "photo".to_owned(), |name| name.stem);
    names::Name { stem, extension: Some("jpg".to_owned()) }.tagged("edited").numbered(1)
}

fn json(edit: &PhotoEdit) -> rusqlite::Result<String> {
    serde_json::to_string(edit).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn edit(row: &Row<'_>, index: usize) -> rusqlite::Result<PhotoEdit> {
    parse(index, row.get_ref(index)?.as_str()?)
}

fn optional_edit(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<PhotoEdit>> {
    row.get::<_, Option<String>>(index)?.map(|text| parse(index, &text)).transpose()
}

fn parse(index: usize, text: &str) -> rusqlite::Result<PhotoEdit> {
    serde_json::from_str(text)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}
