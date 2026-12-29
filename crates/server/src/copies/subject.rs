//! What the copy of an asset is made from.

use elea_media::{Cut, MediaKind};
use elea_protocol::EditState;
use rusqlite::Connection;
use uuid::Uuid;

use crate::db;
use crate::db::assets::{DisplaySource, ShownOriginal, VideoSource};
use crate::db::copies::Known;
use crate::jobs::{CutVideo, Derive, DrawEdit, Job};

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
        let derive = crate::jobs::status(conn, &Job::Derive(Derive { asset }))?;
        Picture::Photo { source, has_preview: derive == db::jobs::Status::Absent }
    };
    Ok(Some(Subject { shown, known, picture }))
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
