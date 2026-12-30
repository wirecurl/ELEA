//! What the copy of an asset is made from.

use elea_media::{Cut, MediaKind};
use elea_protocol::{EditState, PhotoEdit};
use rusqlite::Connection;
use uuid::Uuid;

use crate::db;
use crate::db::assets::{DisplaySource, ShownOriginal, VideoSource};
use crate::db::copies::Known;
use crate::jobs::{CutVideo, Derive, DrawEdit, Job};
use crate::storage::Sha256;

#[derive(Debug)]
pub struct Subject {
    pub shown: ShownOriginal,
    pub known: Known,
    pub picture: Picture,
}

/// The photo or video as the library shows it. What a user cut off or hid must not come back in a copy.
#[derive(Debug)]
pub enum Picture {
    /// `has_preview` unless the preview there may still show another file.
    Photo {
        source: DisplaySource,
        has_preview: bool,
    },
    /// The rendering of an edit.
    Edited(Uuid),
    Video(VideoSource),
    /// The part of a trimmed video, and the light video made of it.
    Part {
        source: VideoSource,
        cut: Cut,
        rendering: Uuid,
    },
    /// What the job makes.
    Awaited(Job),
    /// The edit or the part could not be made.
    Missing,
}

/// `None` unless `user` sees the asset.
pub fn of(conn: &Connection, user: Uuid, asset: Uuid) -> Result<Option<Subject>, crate::error::Error> {
    if db::assets::is_visible(conn, user, asset)? { shown(conn, asset) } else { Ok(None) }
}

/// The same for somebody who was found to see the asset; `None` when there is none.
pub fn shown(conn: &Connection, asset: Uuid) -> Result<Option<Subject>, crate::error::Error> {
    let (Some(shown), Some(source), Some(known)) = (
        db::assets::shown_original(conn, asset)?,
        db::assets::display_source(conn, asset)?,
        db::copies::known(conn, asset)?,
    ) else {
        return Ok(None);
    };
    let picture = if source.kind == MediaKind::Video {
        video(conn, asset)?
    } else if let Some(order) = db::edits::order(conn, asset)? {
        let drawn = order.last.filter(|last| last.settings == order.settings && last.source == order.source.sha256);
        match drawn {
            Some(drawn) => Picture::Edited(drawn.id),
            None if db::edits::of_asset(conn, asset)?.is_some_and(|edit| edit.state == EditState::Failed) => {
                Picture::Missing
            }
            None => Picture::Awaited(Job::DrawEdit(DrawEdit { asset })),
        }
    } else {
        Picture::Photo { source, has_preview: has_preview(conn, asset)? }
    };
    Ok(Some(Subject { shown, known, picture }))
}

/// The file of a photo that is to be copied in one of its states, and the picture there is of that.
#[derive(Debug)]
pub struct PhotoState {
    pub shown: ShownOriginal,
    pub known: Known,
    pub source: DisplaySource,
    /// The RAW whose sensor data that state starts from, if it does.
    pub raw: Option<Sha256>,
    pub picture: StatePicture,
}

#[derive(Debug)]
pub enum StatePicture {
    /// The file itself; as [`Picture::Photo`].
    File { has_preview: bool },
    /// The rendering of the photo's edit, which is the same.
    Edited(Uuid),
    /// It has to be drawn.
    Undrawn,
}

/// `None` unless `user` sees the photo, and when `edit` does not fit the file it shows by now.
pub fn in_state(
    conn: &Connection,
    user: Uuid,
    asset: Uuid,
    edit: &PhotoEdit,
) -> Result<Option<PhotoState>, crate::error::Error> {
    if !db::assets::is_visible(conn, user, asset)?
        || !db::edits::size(conn, asset)?.is_some_and(|(width, height)| edit.is_valid(width, height))
    {
        return Ok(None);
    }
    let (Some(shown), Some(source), Some(known)) = (
        db::assets::shown_original(conn, asset)?,
        db::assets::display_source(conn, asset)?,
        db::copies::known(conn, asset)?,
    ) else {
        return Ok(None);
    };
    let picture = if *edit == PhotoEdit::none() {
        StatePicture::File { has_preview: has_preview(conn, asset)? }
    } else {
        db::edits::rendering(conn, asset)?
            .filter(|drawn| drawn.settings == *edit && drawn.source == source.sha256)
            .map_or(StatePicture::Undrawn, |drawn| StatePicture::Edited(drawn.id))
    };
    let raw = db::lights::behind(conn, asset, edit)?;
    Ok(Some(PhotoState { shown, known, source, raw, picture }))
}

/// Whether the preview is of the file the photo shows.
fn has_preview(conn: &Connection, asset: Uuid) -> Result<bool, crate::error::Error> {
    Ok(crate::jobs::status(conn, &Job::Derive(Derive { asset }))? == db::jobs::Status::Absent)
}

fn video(conn: &Connection, asset: Uuid) -> rusqlite::Result<Picture> {
    let Some(source) = db::assets::video_source(conn, asset)? else { return Ok(Picture::Missing) };
    let Some(trim) = db::trims::of_asset(conn, asset)? else { return Ok(Picture::Video(source)) };
    Ok(match db::trims::ready(conn, asset)? {
        Some(made) if made.source == source.sha256 => {
            Picture::Part { source, cut: db::trims::cut(made.trim), rendering: made.id }
        }
        _ if trim.state == EditState::Failed => Picture::Missing,
        _ => Picture::Awaited(Job::CutVideo(CutVideo { asset })),
    })
}
