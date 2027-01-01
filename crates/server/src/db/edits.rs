//! Edits of photos. The settings are kept with the asset, and next to them the picture the server drew of them, which
//! the asset then shows. What the asset itself says of its size and hashes stays that of its file: the finders of
//! duplicates and faces and the search go by the photo as it was taken, and removing an edit brings back exactly that.
//!
//! Every change is an entry of the photo's history, which the undo works on, too.

use std::collections::HashMap;

use axum::http::StatusCode;
use elea_color::{Base, asks_for_light, leave_light};
use elea_protocol::{
    AdjustmentMode, Adjustments, AssetEdit, AssetResource, CropArea, EDITING, EditAction, EditRendering, EditState,
    EditStep, EditStyle, Exposing, Look, Mask, MaskSubject, PhotoEdit, PhotosAdjustment, RAW_PROCESS, ResourceRole,
    VersionNames, VersionRefusal, newest_process, settle,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use super::assets::{DisplaySource, SHOWN_FIRST, display_source, optional_uuid, sha256};
use super::{lights, next_seq, time, unsigned, uuid};
use crate::error::Error;
use crate::export::names;
use crate::storage::Sha256;

pub mod history;
mod steps;
pub mod versions;

use history::{Author, Change};

/// The media type of every rendering.
pub const MIME_TYPE: &str = "image/jpeg";

/// The width, height or thumbhash of what asset `a` shows: of its edit or its trim once that is made, else its own.
macro_rules! shown {
    ("thumbhash") => {
        "coalesce((SELECT e.thumbhash FROM edits e WHERE e.asset_id = a.id), \
           (SELECT t.thumbhash FROM trims t WHERE t.asset_id = a.id), a.thumbhash)"
    };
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

/// The settings a photo is shown by, and the style that is in them.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub settings: PhotoEdit,
    pub style: Option<EditStyle>,
}

impl Shown {
    fn as_its_file() -> Self {
        Self { settings: PhotoEdit::none(), style: None }
    }

    /// As it is kept, with one word on how all of its exposures change light, after a change that `before` tells the state
    /// before of.
    fn settled(self, before: Option<Exposing>) -> Self {
        let Self { mut settings, mut style } = self;
        settle(&mut settings.adjustments, style.as_mut(), settings.masks.as_deref().unwrap_or_default(), before);
        if !asks_for_light(&settings.adjustments, style.as_ref(), settings.masks()) {
            settings.raw = None;
        }
        Self { settings: settings.tidied(), style }
    }

    /// The same from the camera's picture instead of the sensor data.
    fn on_picture(mut self) -> Self {
        leave_light(&mut self.settings, self.style.as_mut());
        self
    }

    /// What there can be of it on `asset`, whose sensor data may be missing or of no use.
    fn possible(self, conn: &Connection, asset: Uuid) -> rusqlite::Result<Self> {
        let is_possible = Base::of(&self.settings) == Base::Picture || lights::may_be_had(conn, asset)?;
        Ok(if is_possible { self } else { self.on_picture() })
    }

    /// Light and colour without the style. The look of an edit that keeps none beside it is one, too.
    pub fn own(&self) -> Adjustments {
        match &self.style {
            Some(style) => style.own.clone(),
            None => Adjustments { look: None, ..self.settings.adjustments.clone() },
        }
    }
}

/// What came of an edit that was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    /// Whether it changed the photo.
    pub changed: bool,
    /// Why it was not kept as a version, if it was meant to be.
    pub refused: Option<VersionRefusal>,
}

/// Sets the edit of a photo, which went through `steps`, and keeps it under a name if there are any. Refuses with
/// `picture_changed` to take away a perspective, masks or the like that the edit does not mention: it comes from an app
/// from before there were any, or one that made it before it heard of these. Taking away the whole edit is no
/// accident.
pub fn set(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    edit: Shown,
    steps: &[EditStep],
    keep: Option<&VersionNames>,
) -> Result<Saved, Error> {
    check_photos(conn, &[asset])?;
    check_edits(conn, by.user, asset, steps.iter().map(|step| &step.edit).chain([&edit.settings]))?;
    for (style, edit) in steps.iter().map(|step| (&step.style, &step.edit)).chain([(&edit.style, &edit.settings)]) {
        let Some(style) = style else { continue };
        if !style.is_valid(&edit.adjustments) {
            return Err(Error::bad_request("invalid_edit", "the style does not lead to the light and colour"));
        }
        for adjustments in style.all() {
            check_look(conn, by.user, adjustments)?;
        }
    }
    let before = current(conn, asset)?;
    if edit.settings != PhotoEdit::none()
        && let Some(Shown { settings: before, .. }) = &before
    {
        for (is_lost, message) in [
            (
                before.perspective.is_some() && edit.settings.perspective.is_none(),
                "the photo has a perspective, which the edit does not mention",
            ),
            (
                before.masks.is_some() && edit.settings.masks.is_none(),
                "the photo has masks, which the edit does not mention",
            ),
            (
                before.retouch.is_some() && edit.settings.retouch.is_none(),
                "the photo is retouched, which the edit does not mention",
            ),
            (
                before.eyes.is_some() && edit.settings.eyes.is_none(),
                "the photo has eyes that are red no more, which the edit does not mention",
            ),
            (
                before.raw.is_some()
                    && edit.settings.raw.is_none()
                    && asks_for_light(&edit.settings.adjustments, edit.style.as_ref(), edit.settings.masks()),
                "the edit of the photo starts from sensor data, which this one does not mention",
            ),
        ] {
            if is_lost {
                return Err(Error::conflict("picture_changed", message));
            }
        }
    }
    let edit = edit.settled(None).possible(conn, asset)?;
    let kept = |EditStep { edit, style, name }| {
        let Shown { settings: edit, style } = Shown { settings: edit, style }.settled(None).possible(conn, asset)?;
        Ok(EditStep { edit, style, name })
    };
    let steps: Vec<_> = steps.iter().cloned().map(kept).collect::<rusqlite::Result<_>>()?;
    let action = if edit.settings == PhotoEdit::none() { EditAction::Reset } else { EditAction::Edited };
    let style = match edit.style {
        Some(style) => Some(style),
        // An app that does not know of styles turns and crops without losing them.
        None => before
            .as_ref()
            .filter(|before| before.settings.adjustments == edit.settings.adjustments)
            .and_then(|before| before.style.clone()),
    };
    let edit = Shown { style, ..edit };
    let changed = change(conn, by, asset, Change { action, name: None, steps: &steps }, Some(edit), next_seq(conn)?)?;
    let refused = match keep {
        Some(names) => versions::keep_saved(conn, by, asset, names, before.as_ref())?,
        None => None,
    };
    Ok(Saved { changed, refused })
}

/// Refuses with `invalid_edit` when an edit does not fit the photo, with `unknown_subject` when its masks are of a
/// subject that was not found in this photo, and as [`check_look`] does.
pub fn check_edits<'a>(
    conn: &Connection,
    user: Uuid,
    asset: Uuid,
    edits: impl IntoIterator<Item = &'a PhotoEdit>,
) -> Result<(), Error> {
    let size = size(conn, asset)?;
    for edit in edits {
        if !size.is_some_and(|(width, height)| edit.is_valid(width, height)) {
            return Err(Error::bad_request("invalid_edit", "the edit does not fit the photo"));
        }
        for MaskSubject { map, kind } in Mask::subjects_of(edit.masks()) {
            if !super::subjects::has(conn, asset, *kind, map)? {
                return Err(Error::bad_request(
                    "unknown_subject",
                    "the server does not have this subject of the photo",
                ));
            }
        }
        check_look(conn, user, &edit.adjustments)?;
    }
    Ok(())
}

/// The size of the photo as its file is displayed.
pub fn size(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<(u32, u32)>> {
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
    Ok(size.and_then(|(width, height)| width.zip(height)))
}

/// Light and colour that were found for a photo with those it had without a style.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    pub own: Adjustments,
    pub fitted: Adjustments,
}

/// Changes light and colour of photos and returns those it changed. `fitted` holds what was found for each of them if
/// the style is to be fitted; refuses with `photos_changed` when they have other light and colour by now.
pub fn adjust(
    conn: &Connection,
    by: &Author,
    wanted: &PhotosAdjustment,
    fitted: &HashMap<Uuid, Fitted>,
) -> Result<Vec<Uuid>, Error> {
    let PhotosAdjustment { asset_ids, adjustments, strength, mode, exact, style: copied, name, .. } = wanted;
    check_photos(conn, asset_ids)?;
    for adjustments in [adjustments].into_iter().chain(copied.iter().flat_map(EditStyle::all)) {
        check_look(conn, by.user, adjustments)?;
    }
    let action = match mode {
        AdjustmentMode::Replace => EditAction::Copied,
        AdjustmentMode::Style => EditAction::Styled,
    };
    change_each(conn, by, asset_ids, Change { action, name: name.as_deref(), steps: &[] }, |asset, shown| {
        let own = shown.own();
        let before = Some(Exposing::of(&shown.settings.adjustments, shown.settings.masks(), newest_process(EDITING)));
        let fitted = match mode {
            AdjustmentMode::Replace => {
                let base = Base::of(&shown.settings)
                    .after_copy(base_of(wanted), shown.settings.masks(), || lights::may_be_had(conn, asset))?;
                let (mut adjustments, mut style) = (adjustments.clone().at_strength(*strength), copied.clone());
                base_of(wanted).carry(base, &mut adjustments, style.as_mut(), &mut []);
                let raw = (base == Base::Light).then_some(RAW_PROCESS);
                return Ok(Some(
                    Shown { settings: PhotoEdit { adjustments, raw, ..shown.settings }, style }.settled(before),
                ));
            }
            AdjustmentMode::Style if *exact => Base::of(&shown.settings).laid(adjustments).styled(&own),
            AdjustmentMode::Style => match fitted.get(&asset) {
                Some(found) if found.own == own => found.fitted.clone(),
                _ => {
                    return Err(Error::Assets {
                        status: StatusCode::CONFLICT,
                        code: "photos_changed",
                        message: "a photo was edited meanwhile",
                        asset_ids: vec![asset],
                    });
                }
            },
        };
        let style = EditStyle {
            adjustments: adjustments.clone(),
            name: name.clone(),
            exact: *exact,
            strength: *strength,
            own,
            fitted,
        };
        let settings = PhotoEdit { adjustments: style.result(), ..shown.settings };
        Ok(Some(Shown { settings, style: Some(style) }.settled(before)))
    })
}

/// What the settings of one photo that go to others start from.
fn base_of(wanted: &PhotosAdjustment) -> Base {
    if wanted.raw.is_some_and(|process| process != 0) { Base::Light } else { Base::Picture }
}

/// Has a photo and all states in its history start from the camera's picture for good, as its sensor data turned out to
/// be of no use. A later version of the server may find some in it, which must not change them. Returns whether the
/// photo has another edit now, which is to be drawn.
pub fn leave_data(conn: &Connection, asset: Uuid) -> rusqlite::Result<bool> {
    if history::on_picture(conn, asset)? {
        // Its versions are among them.
        super::assets::touch(conn, asset)?;
    }
    match current(conn, asset)? {
        Some(shown) if Base::of(&shown.settings) == Base::Light => {
            store(conn, asset, Some(&shown.on_picture()), next_seq(conn)?)
        }
        _ => Ok(false),
    }
}

/// Refuses with `unknown_look` when there is no such look, or none that `user` may see.
pub fn check_look(conn: &Connection, user: Uuid, adjustments: &Adjustments) -> Result<(), Error> {
    let known = match &adjustments.look {
        None => true,
        Some(Look { lut: Some(lut), .. }) => super::luts::is_visible(conn, user, lut)?,
        Some(look) => elea_color::built_in_looks().contains_key(&look.name),
    };
    if known { Ok(()) } else { Err(Error::bad_request("unknown_look", "the server does not have this look")) }
}

/// Turns photos as they are shown clockwise by quarters, on top of their edits, and returns those it changed.
pub fn turn(conn: &Connection, by: &Author, assets: &[Uuid], quarters: u8) -> Result<Vec<Uuid>, Error> {
    check_photos(conn, assets)?;
    change_each(conn, by, assets, EditAction::Turned.into(), |_, shown| {
        Ok(Some(Shown { settings: shown.settings.turned_by(quarters), ..shown }))
    })
}

/// Shows the photos as their files are again and returns those it changed.
pub fn reset(conn: &Connection, by: &Author, assets: &[Uuid]) -> Result<Vec<Uuid>, Error> {
    change_each(conn, by, assets, EditAction::Reset.into(), |_, _| Ok(None))
}

/// Undoes what the user did with `command` and returns the photos it changed, those in the trash included. A photo
/// edited again since keeps that; undoing the later edit then leads back to before this one.
pub fn undo(conn: &Connection, by: &Author, command: Uuid) -> Result<Vec<Uuid>, Error> {
    let undone = history::undo(conn, by.user, command)?;
    if undone.is_empty() && !history::changed_nothing(conn, by.user, command)? {
        return Err(Error::not_found("photo_edit_not_found"));
    }
    versions::undo(conn, by.user, command)?;
    let seq = next_seq(conn)?;
    let mut changed = Vec::new();
    for (asset, edit) in undone {
        if change(conn, by, asset, EditAction::Undone.into(), edit, seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Makes of each photo's edit what `make` says and returns the photos that changed.
fn change_each(
    conn: &Connection,
    by: &Author,
    assets: &[Uuid],
    what: Change<'_>,
    make: impl Fn(Uuid, Shown) -> Result<Option<Shown>, Error>,
) -> Result<Vec<Uuid>, Error> {
    let seq = next_seq(conn)?;
    let mut changed = Vec::new();
    for &asset in assets {
        let edit = make(asset, current(conn, asset)?.unwrap_or_else(Shown::as_its_file))?;
        if change(conn, by, asset, what, edit, seq)? {
            changed.push(asset);
        }
    }
    Ok(changed)
}

/// Shows a photo by `edit` from now on and says so in its history, unless it does already.
fn change(
    conn: &Connection,
    by: &Author,
    asset: Uuid,
    what: Change<'_>,
    edit: Option<Shown>,
    seq: i64,
) -> rusqlite::Result<bool> {
    let edit = edit.filter(|edit| edit.settings != PhotoEdit::none());
    if edit != current(conn, asset)? {
        history::append(conn, by, asset, what, edit.as_ref())?;
    }
    store(conn, asset, edit.as_ref(), seq)
}

/// Gives `copy` the edit of `asset`, to be drawn from its own files, and its history.
pub fn copy(conn: &Connection, asset: Uuid, copy: Uuid) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO edits (asset_id, settings, style, state) \
         SELECT ?2, settings, style, 'pending' FROM edits WHERE asset_id = ?1",
        (asset.to_string(), copy.to_string()),
    )?;
    super::subjects::copy(conn, asset, copy)?;
    history::copy(conn, asset, copy)
}

/// What came of taking over an edit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// Whether the photo has another edit.
    pub edited: bool,
    /// Whether its RAW is developed in another way, so that its own pictures have to be made anew, too.
    pub redeveloped: bool,
}

/// A photo that has no edit takes over that of the first of `others` that has one and the same shape: near duplicates
/// show the same part of a scene, but one of another shape was cut differently. One that was never edited takes over the
/// history, too, and with it how a RAW is developed.
pub fn take_over(conn: &Connection, by: &Author, kept: Uuid, others: &[Uuid]) -> rusqlite::Result<TakenOver> {
    /// How far the ratios of the sides may be apart: as much as rounding does to a small copy.
    const SAME_SHAPE: f64 = 0.01;
    if settings(conn, kept)?.is_some() {
        return Ok(TakenOver::default());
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
    let Some(own) = ratio(kept)? else { return Ok(TakenOver::default()) };
    for &other in others {
        if let Some(edit) = current(conn, other)?
            && ratio(other)?.is_some_and(|other| (other / own - 1.0).abs() <= SAME_SHAPE)
        {
            super::subjects::copy(conn, other, kept)?;
            let mut redeveloped = false;
            if history::is_empty(conn, kept)? {
                history::copy(conn, other, kept)?;
                redeveloped = super::raws::take_over(conn, kept, other)?;
                if !lights::may_be_had(conn, kept)? {
                    history::on_picture(conn, kept)?;
                }
            }
            let edit = edit.possible(conn, kept)?;
            let edited = change(conn, by, kept, EditAction::TakenOver.into(), Some(edit), next_seq(conn)?)?;
            return Ok(TakenOver { edited, redeveloped });
        }
    }
    Ok(TakenOver::default())
}

/// Refuses with `not_a_photo` when some of the assets are videos.
pub fn check_photos(conn: &Connection, assets: &[Uuid]) -> Result<(), Error> {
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
        message: "some assets are videos",
        asset_ids: others,
    })
}

/// Stores the edit and returns whether it is another one, or one to try again. The photo shows what it did until the
/// edit is drawn; without one it shows its file at once.
fn store(conn: &Connection, asset: Uuid, edit: Option<&Shown>, seq: i64) -> rusqlite::Result<bool> {
    let id = asset.to_string();
    let changed = if let Some(edit) = edit {
        conn.execute(
            "INSERT INTO edits (asset_id, settings, style, state) VALUES (?1, ?2, ?3, 'pending') \
             ON CONFLICT (asset_id) DO UPDATE SET settings = excluded.settings, style = excluded.style, \
               state = iif(rendered_settings IS excluded.settings, 'ready', 'pending') \
             WHERE settings <> excluded.settings OR style IS NOT excluded.style OR state = 'failed'",
            (&id, json(&edit.settings)?, edit.style.as_ref().map(json).transpose()?),
        )? > 0
    } else {
        let was_turned = rendering(conn, asset)?.is_some_and(|shown| shown.geometry.is_some());
        let removed = conn.execute("DELETE FROM edits WHERE asset_id = ?1", [&id])? > 0;
        if was_turned {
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
    Ok(current(conn, asset)?.map(|shown| shown.settings))
}

pub fn current(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Shown>> {
    conn.query_row("SELECT settings, style FROM edits WHERE asset_id = ?1", [asset.to_string()], |row| {
        Ok(Shown { settings: parsed(row, 0)?, style: optional(row, 1)? })
    })
    .optional()
}

/// A picture that was drawn of an edit.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendering {
    pub id: Uuid,
    /// See [`Order::geometry`].
    pub geometry: Option<Uuid>,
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
           height, thumbhash, geometry_id FROM edits WHERE asset_id = ?1 AND rendering_id IS NOT NULL",
    )?
    .query_row([asset.to_string()], |row| {
        Ok(Rendering {
            id: uuid(row, 0)?,
            settings: parsed(row, 1)?,
            source: sha256(row, 2)?,
            source_width: row.get(3)?,
            source_height: row.get(4)?,
            sha256: sha256(row, 5)?,
            size: unsigned(6, row.get(6)?)?,
            width: row.get(7)?,
            height: row.get(8)?,
            thumbhash: row.get(9)?,
            geometry: optional_uuid(row, 10)?,
        })
    })
    .optional()
}

/// What there is to draw: the settings and the file the photo shows, and what was drawn last.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub settings: PhotoEdit,
    pub source: DisplaySource,
    /// The RAW whose sensor data it starts from, if it does.
    pub raw: Option<Sha256>,
    pub last: Option<Rendering>,
}

impl Order {
    /// What names the turn and crop of the picture `id` to be drawn: nothing when it has none, and what it was before
    /// when that shows the same parts of the same file.
    pub fn geometry(&self, id: Uuid) -> Option<Uuid> {
        if self.settings.has_geometry_of(&PhotoEdit::none()) {
            return None;
        }
        let same =
            |last: &&Rendering| last.source == self.source.sha256 && last.settings.has_geometry_of(&self.settings);
        self.last.as_ref().filter(same).map_or(Some(id), |last| last.geometry)
    }
}

/// `None` when the photo has no edit or is not there yet.
pub fn order(conn: &Connection, asset: Uuid) -> rusqlite::Result<Option<Order>> {
    let (Some(settings), Some(source)) = (settings(conn, asset)?, display_source(conn, asset)?) else {
        return Ok(None);
    };
    let raw = lights::behind(conn, asset, &settings)?;
    Ok(Some(Order { settings, source, raw, last: rendering(conn, asset)? }))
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
           height = ?10, thumbhash = ?11, geometry_id = ?12 WHERE asset_id = ?1",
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
            rendering.geometry.map(|id| id.to_string()),
        ),
    )?;
    let seq = next_seq(conn)?;
    conn.execute("UPDATE assets SET seq = ?1 WHERE id = ?2", (seq, asset.to_string()))?;
    if drawn_for.last.as_ref().and_then(|last| last.geometry) != rendering.geometry {
        faces_moved(conn, asset, seq)?;
    }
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
    conn.prepare(
        "SELECT settings, state, rendering_id, width, height, size, geometry_id, style FROM edits WHERE asset_id = ?1",
    )?
    .query_row([asset.to_string()], |row| {
        let state: String = row.get(1)?;
        let state = match state.as_str() {
            "pending" => EditState::Pending,
            "ready" => EditState::Ready,
            "failed" => EditState::Failed,
            _ => return Err(super::unknown(1, &state)),
        };
        let rendering = match optional_uuid(row, 2)? {
            Some(id) => Some(EditRendering {
                id,
                geometry_id: optional_uuid(row, 6)?,
                width: row.get(3)?,
                height: row.get(4)?,
                size: unsigned(5, row.get(5)?)?,
            }),
            None => None,
        };
        Ok(AssetEdit { settings: parsed(row, 0)?, style: optional(row, 7)?, state, rendering })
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

fn json(value: &impl Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn parsed<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    parse(index, row.get_ref(index)?.as_str()?)
}

fn optional<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<T>> {
    row.get::<_, Option<String>>(index)?.map(|text| parse(index, &text)).transpose()
}

fn parse<T: DeserializeOwned>(index: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(text)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error.into()))
}
