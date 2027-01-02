//! What photos show instead of their files.

use elea_editing::{Edits, Picture, Settings, Subjects};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::Value;
use uuid::Uuid;

use super::collections::Trait;
use super::entries::ENTRY_KEYS;
use super::versions::states_of;
use super::{Store, fnv1a, insert_change, lock, rendition_version};
use crate::changes::{Change, EditChange, EditRequest, EditUndo, EditedPhoto, Json, Names, VersionNames, read_edit};
use crate::edits::Stylable;
use crate::error::{Error, Result};

/// Reads [`Edits`] of asset `a` from [`EDIT_COLUMNS`] at `first`.
pub(super) const EDIT_COLUMNS: &str = "a.edit, a.drawn_edit, a.file_width, a.file_height, draws_subjects()";

pub(super) fn read_edits(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<Edits> {
    let file = row.get::<_, Option<u32>>(first + 2)?.zip(row.get(first + 3)?);
    let subjects = subjects(row.get(first + 4)?);
    Ok(Edits { shown: read_edit(row, first)?, drawn: read_edit(row, first + 1)?, file, subjects })
}

fn subjects(all: bool) -> Subjects {
    if all { Subjects::All } else { Subjects::Unknown }
}

/// Lets SQL on this connection ask which masks of what the server finds the app draws.
pub(super) fn tell_of_subjects(connection: &Connection, subjects: Subjects) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    connection.create_scalar_function("draws_subjects", 0, flags, move |_| Ok(subjects == Subjects::All))
}

pub(super) fn subjects_of_app(connection: &Connection) -> rusqlite::Result<Subjects> {
    connection.prepare_cached("SELECT draws_subjects()")?.query_row([], |row| row.get(0).map(subjects))
}

/// Where the picture of an asset comes from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PhotoSource {
    pub id: String,
    pub edits: Edits,
    /// Of what the photo shows, by [`crate::AssetRow::version`].
    pub version: u32,
    /// Of the server's picture.
    pub drawn_version: u32,
    /// Of the server's picture of the file as it is.
    pub file_version: u32,
    pub thumbhash: Option<String>,
    pub file_thumbhash: Option<String>,
    /// The file it shows without the server's edit; `None` on Immich.
    pub file: Option<String>,
    /// The file of the server's picture where that is one of an edit.
    pub rendering: Option<String>,
    /// The file as it was taken, where the photo came with an edit made of it elsewhere, and its MIME type.
    pub untouched: Option<(String, String)>,
    /// Whether the server shows a part of the video, and with it a picture of its own.
    pub is_trimmed: bool,
    /// Whether the camera's RAW is there, too.
    pub has_raw: bool,
}

/// Whether an asset shows another picture than its file and how far that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditStatus {
    /// It is as its file is.
    None,
    /// The server has drawn it.
    Ready,
    /// The server has still to draw it. What it can, this library draws itself until then.
    Pending,
    /// The server could not draw it, so the photo shows as before. Saving the edit again tries again.
    Failed,
}

/// The edit of an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditSummary {
    pub status: EditStatus,
    /// Whether a later version made it with settings the editor here does not know.
    pub later: bool,
    /// Whether what it shows is drawn already, here or by the server.
    pub shown: bool,
}

/// What a photo shows and what it is to show.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MadeEdit {
    pub key: i64,
    pub before: Option<Settings>,
    pub after: Option<Settings>,
}

impl Store {
    /// `None` for an asset the store does not know.
    pub fn photo_source(&self, key: i64) -> Result<Option<PhotoSource>> {
        let connection = lock(&self.reader);
        let sql = format!(
            "SELECT a.id, a.thumbhash, a.made, a.file_thumbhash, a.rendering_id, a.file_id,
                a.untouched_id, a.untouched_type, a.server_trim IS NOT NULL, coalesce(a.traits & ?2, 0) != 0,
                {EDIT_COLUMNS}
             FROM assets a WHERE a.key = ?1"
        );
        Ok(connection
            .prepare_cached(&sql)?
            .query_row([key, Trait::RAW.into()], |row| {
                let (thumbhash, made): (Option<String>, u32) = (row.get(1)?, row.get(2)?);
                let file_thumbhash: Option<String> = row.get(3)?;
                let (rendering, file): (Option<String>, Option<String>) = (row.get(4)?, row.get(5)?);
                let seen = if rendering.is_some() { file_thumbhash.as_deref() } else { thumbhash.as_deref() };
                let file_version = if let Some(thumbhash) = seen {
                    rendition_version(Some(thumbhash))
                } else {
                    // Never seen without its edit; which file it is made from tells its pictures apart as well.
                    fnv1a(file.as_deref().unwrap_or_default().bytes())
                };
                Ok(PhotoSource {
                    id: row.get(0)?,
                    edits: read_edits(row, 10)?,
                    version: shown_version(thumbhash.as_deref(), made),
                    drawn_version: rendition_version(thumbhash.as_deref()),
                    file_version,
                    thumbhash,
                    file_thumbhash,
                    file,
                    rendering,
                    untouched: row.get::<_, Option<String>>(6)?.zip(row.get(7)?),
                    is_trimmed: row.get(8)?,
                    has_raw: row.get(9)?,
                })
            })
            .optional()?)
    }

    pub fn edit_summary(&self, key: i64) -> Result<Option<EditSummary>> {
        let connection = lock(&self.reader);
        let sql =
            format!("SELECT a.edit_state, a.edit IS a.server_edit, {EDIT_COLUMNS} FROM assets a WHERE a.key = ?1");
        Ok(connection
            .prepare_cached(&sql)?
            .query_row([key], |row| {
                let (state, is_sent): (Option<String>, bool) = (row.get(0)?, row.get(1)?);
                let edits = read_edits(row, 2)?;
                let status = match (&edits.shown, state.as_deref()) {
                    (None, _) => EditStatus::None,
                    (Some(_), Some("ready")) if is_sent => EditStatus::Ready,
                    (Some(_), Some("failed")) if is_sent => EditStatus::Failed,
                    (Some(_), _) => EditStatus::Pending,
                };
                let shown = status == EditStatus::Ready || edits.picture() != Picture::Drawn;
                let later = edits.shown.is_some_and(|shown| shown.is_of_a_later_version(edits.subjects));
                Ok(EditSummary { status, later, shown })
            })
            .optional()?)
    }

    /// Shows the photos with `keys` by what `next` makes of the edit each has and of whether it has a RAW, and queues that,
    /// in parts of at most `most`. Videos and those gone or in the trash are left out; refused when nothing but videos is
    /// left, and for all when one would lose settings that only a later version can read.
    pub fn enqueue_edits(
        &self,
        keys: &[i64],
        most: usize,
        next: impl Fn(Option<&Settings>, bool) -> (Option<Settings>, EditRequest),
    ) -> Result<Vec<EditUndo>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let mut undo = Vec::new();
        let (mut has_photos, mut has_videos) = (false, false);
        for part in keys.chunks(most) {
            let mut photos = Vec::new();
            let mut request = None;
            for &key in part {
                let Some(Editable { is_video, has_raw, photo: before }) = editable(&transaction, key)? else {
                    continue;
                };
                if is_video {
                    has_videos = true;
                    continue;
                }
                let (after, asked) = next(before.edit.as_ref(), has_raw);
                refuse_loss(&asked, before.edit.as_ref())?;
                photos.push((before, after));
                request = Some(asked);
            }
            let Some(request) = request else { continue };
            has_photos = true;
            undo.extend(insert_edits(&transaction, request, photos, None)?);
        }
        if has_videos && !has_photos {
            return Err(Error::NotAPhoto);
        }
        transaction.commit()?;
        undo.reverse();
        Ok(undo)
    }

    /// As [`Self::enqueue_edits`] for a single photo, which is kept under `names` then. `None` when it is gone, in the
    /// trash or no photo.
    pub fn enqueue_kept(
        &self,
        key: i64,
        names: &VersionNames,
        next: impl FnOnce(Option<&Settings>) -> (Option<Settings>, EditRequest),
    ) -> Result<Option<EditUndo>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let Some(Editable { is_video: false, photo: before, .. }) = editable(&transaction, key)? else {
            return Ok(None);
        };
        let (after, request) = next(before.edit.as_ref());
        refuse_loss(&request, before.edit.as_ref())?;
        let undo = insert_edits(&transaction, request, vec![(before, after)], Some(names))?;
        transaction.commit()?;
        Ok(undo)
    }

    /// Shows photos by the edits made for them and queues `request` for them, in parts of at most `most`. Those gone or
    /// in the trash are left out. When some show another edit by now than theirs was made of, those are returned and
    /// nothing is changed.
    pub fn enqueue_made(
        &self,
        photos: &[MadeEdit],
        most: usize,
        request: &EditRequest,
    ) -> Result<std::result::Result<Vec<EditUndo>, Vec<i64>>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let mut undo = Vec::new();
        let mut changed = Vec::new();
        for part in photos.chunks(most) {
            let mut there = Vec::new();
            for MadeEdit { key, before, after } in part {
                match editable(&transaction, *key)? {
                    Some(Editable { is_video: false, photo, .. }) if photo.edit == *before => {
                        there.push((photo, after.clone()));
                    }
                    Some(Editable { is_video: false, .. }) => changed.push(*key),
                    _ => {}
                }
            }
            if !there.is_empty() && changed.is_empty() {
                undo.extend(insert_edits(&transaction, request.clone(), there, None)?);
            }
        }
        if !changed.is_empty() {
            return Ok(Err(changed));
        }
        transaction.commit()?;
        undo.reverse();
        Ok(Ok(undo))
    }

    /// Refuses a queued change as [`Self::enqueue_edits`] would, by what the server has told of its photos since. What the
    /// user saved is refused also over what this version does not know of an edit that came since.
    pub fn refuse_outdated(&self, change: &Change) -> Result<()> {
        let Change::Edit(EditChange { request, photos, over, .. }) = change else { return Ok(()) };
        let connection = lock(&self.reader);
        let subjects = subjects_of_app(&connection)?;
        let mut edit = connection.prepare_cached("SELECT server_edit FROM assets WHERE id = ?1")?;
        for photo in photos {
            let now = edit.query_row([&photo.id], |row| read_edit(row, 0)).optional()?.flatten();
            refuse_loss(request, now.as_ref())?;
            let is_saved = matches!(request, EditRequest::Edit { .. } | EditRequest::Save { .. });
            if let Some(unknown) = now.filter(|_| is_saved).and_then(|now| now.unknown(subjects))
                && !over.contains(&unknown)
                // It is in this edit as well, which may have arrived without an answer.
                && photo.edit.as_ref().and_then(|edit| edit.unknown(subjects)) != Some(unknown)
            {
                return Err(Error::LaterEdit);
            }
        }
        Ok(())
    }

    /// Which of some assets the editor here can give another look. Those gone or in the trash are not counted.
    pub fn stylable(&self, keys: &[i64]) -> Result<Stylable> {
        let connection = lock(&self.reader);
        let subjects = subjects_of_app(&connection)?;
        let mut found = Stylable::default();
        for &key in keys {
            match editable(&connection, key)? {
                Some(Editable { is_video: true, .. }) => found.videos += 1,
                Some(Editable { photo, .. })
                    if photo.edit.as_ref().is_some_and(|edit| edit.is_of_a_later_version(subjects)) =>
                {
                    found.later += 1;
                }
                Some(_) => found.photos.push(key),
                None if key >= ENTRY_KEYS => found.others += 1,
                None => {}
            }
        }
        Ok(found)
    }

    /// Takes back what changes of edits did, except to photos edited again since.
    pub fn undo_edits(&self, undo: Vec<EditUndo>) -> Result<()> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        for EditUndo { command, before, after, names } in undo {
            let mut photos = Vec::new();
            for (before, after) in before.into_iter().zip(after) {
                if is_shown(&transaction, &after)? {
                    photos.push(before);
                }
            }
            let change = EditChange { request: EditRequest::Undo { command }, photos, names, over: Vec::new() };
            insert_change(&transaction, &Change::Edit(change), None)?;
        }
        transaction.commit()?;
        Ok(())
    }
}

/// An asset that is there and not in the trash.
pub(super) struct Editable {
    pub is_video: bool,
    pub has_raw: bool,
    pub photo: EditedPhoto,
}

/// `None` when it is gone or in the trash.
pub(super) fn editable(connection: &Connection, key: i64) -> rusqlite::Result<Option<Editable>> {
    connection
        .prepare_cached(
            "SELECT id, edit, own_edit_at, is_video, coalesce(traits & ?2, 0) != 0
             FROM assets WHERE key = ?1 AND is_trashed = 0",
        )?
        .query_row([key, Trait::RAW.into()], |row| {
            Ok(Editable { is_video: row.get(3)?, has_raw: row.get(4)?, photo: edited_photo(row)? })
        })
        .optional()
}

/// Reads the id, the edit and when the user last made one, the first three columns.
fn edited_photo(row: &rusqlite::Row<'_>) -> rusqlite::Result<EditedPhoto> {
    Ok(EditedPhoto { id: row.get(0)?, edit: read_edit(row, 1)?, own_edit_at: row.get(2)? })
}

/// Refuses what would overwrite an edit that only a later version can read, unless it is to go back to the file or takes
/// back what was done.
fn refuse_loss(request: &EditRequest, before: Option<&Settings>) -> Result<()> {
    let is_kept = before.is_none_or(|before| match request {
        EditRequest::Reset | EditRequest::Undo { .. } => true,
        EditRequest::Turn { .. } => before.has_readable_geometry(),
        _ => before.is_readable(),
    });
    if is_kept { Ok(()) } else { Err(Error::LaterEdit) }
}

/// Queues an edit of photos, each with what it shows then. Returns how to undo it, unless nothing shows differently;
/// then only the editor has something to send, as saving again has the server draw the photo once more. A single photo
/// can be kept under names, which counts as a change.
fn insert_edits(
    transaction: &Transaction<'_>,
    request: EditRequest,
    photos: Vec<(EditedPhoto, Option<Settings>)>,
    keep: Option<&VersionNames>,
) -> Result<Option<EditUndo>> {
    let command = Uuid::now_v7();
    let now = jiff::Timestamp::now().as_second();
    let is_changed = photos.iter().any(|(before, edit)| before.edit != *edit);
    let (before, after): (Vec<_>, Vec<_>) = photos
        .into_iter()
        .map(|(before, edit)| {
            // What shows its file again counts as not edited, and one that shows the same not as edited again.
            let own_edit_at = if before.edit == edit { before.own_edit_at } else { edit.is_some().then_some(now) };
            let after = EditedPhoto { id: before.id.clone(), edit, own_edit_at };
            (before, after)
        })
        .unzip();
    let mut undone = None;
    let mut names = None;
    if let (Some(keep), [before], [after]) = (keep, &before[..], &after[..]) {
        let states = states_of(transaction, &after.id)?;
        let namings = states.saving(keep, before.edit.as_ref(), after.edit.as_ref())?;
        if !namings.is_empty() {
            undone = Some(Names { id: after.id.clone(), namings: states.undoing(&namings) });
            names = Some(Names { id: after.id.clone(), namings });
        }
    }
    let is_changed = is_changed || names.is_some();
    if is_changed || matches!(request, EditRequest::Edit { .. }) {
        let over = match (&request, &before[..]) {
            (EditRequest::Edit { .. }, [photo]) => unknown_of(transaction, photo)?,
            _ => Vec::new(),
        };
        let change = EditChange { request, photos: after.clone(), names, over };
        insert_change(transaction, &Change::Edit(change), Some(command))?;
    }
    Ok(is_changed.then_some(EditUndo { command, before, after, names: undone }))
}

/// What this version does not know of the edit the server has of a photo and of those that are on their way to it. Each
/// of them can be the last one by the time another change is sent.
fn unknown_of(transaction: &Transaction<'_>, photo: &EditedPhoto) -> Result<Vec<Value>> {
    let subjects = subjects_of_app(transaction)?;
    let mut edits: Vec<Option<Settings>> = transaction
        .prepare_cached("SELECT server_edit FROM assets WHERE id = ?1")?
        .query_map([&photo.id], |row| read_edit(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut queued = transaction.prepare_cached("SELECT change FROM changes WHERE change ->> '$.kind' = 'edit'")?;
    for change in queued.query_map([], |row| row.get(0))? {
        if let Change::Edit(EditChange { photos, .. }) = change? {
            edits.extend(photos.into_iter().filter(|queued| queued.id == photo.id).map(|queued| queued.edit));
        }
    }
    let mut unknown: Vec<Value> = edits.into_iter().flatten().filter_map(|edit| edit.unknown(subjects)).collect();
    unknown.dedup();
    Ok(unknown)
}

/// Whether a photo is there and still shows an edit.
fn is_shown(connection: &Connection, EditedPhoto { id, edit, .. }: &EditedPhoto) -> rusqlite::Result<bool> {
    let shown = connection
        .prepare_cached("SELECT edit FROM assets WHERE id = ?1")?
        .query_row([id], |row| read_edit(row, 0))
        .optional()?;
    Ok(shown.is_some_and(|shown| Settings::quarters_between(edit.as_ref(), shown.as_ref()) == Some(0)))
}

/// Shows an asset by an edit from now on, or by its file as it is.
pub(crate) fn show_edit(
    transaction: &Transaction<'_>,
    EditedPhoto { id, edit, own_edit_at }: &EditedPhoto,
) -> rusqlite::Result<()> {
    let sql = format!("SELECT a.server_ratio, {EDIT_COLUMNS} FROM assets a WHERE a.id = ?1");
    let found = transaction
        .prepare_cached(&sql)?
        .query_row([id], |row| Ok((row.get::<_, f64>(0)?, read_edits(row, 1)?)))
        .optional()?;
    let Some((ratio, edits)) = found else { return Ok(()) };
    let edits = Edits { shown: edit.clone(), ..edits };
    transaction
        .prepare_cached("UPDATE assets SET edit = ?2, ratio = ?3, made = ?4, own_edit_at = ?5 WHERE id = ?1")?
        .execute(params![id, edits.shown.as_ref().map(Json), edits.ratio(ratio), made(&edits), own_edit_at])
        .map(drop)
}

/// Shows assets by the edits the server has; the queued changes must be applied again after it.
pub(super) fn show_as_on_the_server(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    let edited: Vec<EditedPhoto> = transaction
        .prepare_cached(
            "SELECT id, server_edit, server_own_edit_at FROM assets
             WHERE edit IS NOT server_edit OR own_edit_at IS NOT server_own_edit_at",
        )?
        .query_map([], edited_photo)?
        .collect::<rusqlite::Result<_>>()?;
    edited.iter().try_for_each(|photo| show_edit(transaction, photo))
}

/// Tells the pictures made here of one of the server apart; 0 for the server's own.
pub(super) fn made(edits: &Edits) -> u32 {
    if edits.picture() == Picture::Drawn {
        return 0;
    }
    let json = serde_json::to_string(&[&edits.drawn, &edits.shown]).unwrap_or_default();
    fnv1a(json.bytes()).max(1)
}

/// The version of what an asset shows, of [`made`] and the placeholder of the server's picture.
pub(super) fn shown_version(thumbhash: Option<&str>, made: u32) -> u32 {
    if made == 0 {
        return rendition_version(thumbhash);
    }
    fnv1a(thumbhash.unwrap_or_default().bytes().chain(made.to_le_bytes()))
}

#[cfg(test)]
mod tests {
    use elea_editing::EditorStep;
    use elea_protocol::{CropArea, FacePlace, PhotoEdit};
    use serde_json::{Value, json};

    use super::*;
    use crate::model::{AssetRow, LibraryFilter, Scope, flags};
    use crate::store::mirror::tests::Household;

    const LEFT_HALF: CropArea = CropArea { left: 0.0, top: 0.0, width: 0.5, height: 1.0 };

    fn cropped() -> PhotoEdit {
        PhotoEdit { crop: LEFT_HALF, ..PhotoEdit::none() }
    }

    /// The left half of the photo with light a later version may have written.
    fn settings() -> Value {
        json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 },
            "adjustments": { "exposure": 1.0, "haze": 3 },
        })
    }

    struct Album {
        home: Household,
        asset: Value,
        key: i64,
    }

    impl Album {
        /// A photo of 400 by 300 pixels.
        fn new() -> Self {
            Self::of(Subjects::Unknown)
        }

        fn of(subjects: Subjects) -> Self {
            let home = Household::of(subjects);
            let mut asset = home.asset(Uuid::now_v7(), false, home.anna);
            (asset["width"], asset["height"], asset["thumbhash"]) = (json!(400), json!(300), json!("file"));
            home.sync(&json!({ "assets": [asset] }));
            let key = home.key(Uuid::parse_str(asset["id"].as_str().expect("an id")).expect("an id"));
            Self { home, asset, key }
        }

        /// The server says what it has of the edit; `picture` names a rendering and says its size.
        fn sync(&self, state: &str, settings: &Value, picture: Option<(Uuid, u32, u32)>) {
            let epoch = self.home.store.begin_refresh();
            let mut asset = self.asset.clone();
            let rendering = picture.map(|(id, width, height)| {
                (asset["width"], asset["height"], asset["thumbhash"]) = (json!(width), json!(height), json!(id));
                json!({ "id": id, "geometryId": id, "width": width, "height": height, "size": 1 })
            });
            asset["edit"] = json!({ "settings": settings, "state": state, "rendering": rendering });
            self.home.sync_since(epoch, &json!({ "assets": [asset] }));
        }

        fn sync_without_edit(&self) {
            self.home.sync(&json!({ "assets": [self.asset] }));
        }

        fn turn(&self, quarters: u8) -> Vec<EditUndo> {
            let next = |edit: Option<&Settings>, _: bool| {
                (Settings::turned_by(edit, quarters), EditRequest::Turn { quarters })
            };
            self.home.store.enqueue_edits(&[self.key], 1000, next).expect("turn")
        }

        fn crop(&self) -> Vec<EditUndo> {
            let next = |edit: Option<&Settings>, _: bool| {
                let edit = Settings::with_geometry(edit, &cropped());
                (
                    edit.clone(),
                    EditRequest::Edit {
                        steps: vec![EditorStep { edit, preset: None }],
                        knows_perspective: true,
                        knows_masks: true,
                        knows_spots: true,
                        knows_eyes: true,
                        knows_light: true,
                    },
                )
            };
            self.home.store.enqueue_edits(&[self.key], 1000, next).expect("crop")
        }

        fn row(&self) -> AssetRow {
            self.home.store.timeline(&Scope::Library, LibraryFilter::All, 0).expect("timeline")[0]
        }

        fn ratio(&self) -> f32 {
            self.row().ratio
        }

        fn picture(&self) -> Picture {
            self.home.store.photo_source(self.key).expect("source").expect("the photo").edits.picture()
        }

        fn status(&self) -> EditStatus {
            self.home.store.edit_summary(self.key).expect("summary").expect("the photo").status
        }
    }

    #[test]
    fn a_turn_shows_at_once_and_stays_until_the_server_has_drawn_it() {
        let album = Album::new();
        let before = album.row();
        assert_eq!((album.status(), before.flags & flags::EDITED), (EditStatus::None, 0));

        let undo = album.turn(1);
        assert_eq!((undo.len(), album.picture()), (1, Picture::Turned(1)));
        assert_eq!((album.ratio(), album.status()), (0.75, EditStatus::Pending));
        assert_ne!(album.row().version, before.version);
        assert_ne!(album.row().flags & flags::EDITED, 0);

        // The server took it and has still to draw it.
        album.home.send();
        let turned = json!(Settings::turned_by(None, 1));
        let shown = album.row();
        album.sync("pending", &turned, None);
        assert_eq!(album.home.store.pending_changes().expect("pending"), 0);
        assert_eq!((album.picture(), album.row()), (Picture::Turned(1), shown), "nothing jumps meanwhile");

        album.sync("ready", &turned, Some((Uuid::now_v7(), 300, 400)));
        assert_eq!((album.picture(), album.ratio(), album.status()), (Picture::Drawn, 0.75, EditStatus::Ready));
        assert_ne!(album.row().version, shown.version, "the server's picture is another one");
    }

    #[test]
    fn a_page_that_has_the_turn_already_does_not_turn_twice() {
        let album = Album::new();
        let epoch = album.home.store.begin_refresh();
        album.turn(1);
        album.turn(1);
        album.home.send();
        album.home.send();
        // Read before the queue knew that the server had them, so both are applied again on top.
        let mut asset = album.asset.clone();
        asset["edit"] = json!({ "settings": Settings::turned_by(None, 2), "state": "pending", "rendering": null });
        album.home.sync_since(epoch, &json!({ "assets": [asset] }));
        assert_eq!(album.picture(), Picture::Turned(2));
        album.home.sync(&json!({}));
        assert_eq!(album.picture(), Picture::Turned(2));
    }

    #[test]
    fn a_crop_is_made_here_and_the_picture_of_before_shows_when_the_server_fails() {
        let album = Album::new();
        album.crop();
        assert!(matches!(album.picture(), Picture::Made(_)));
        assert!((album.ratio() - 200.0 / 300.0).abs() < 1e-6);
        album.home.send();
        let crop = json!(Settings::with_geometry(None, &cropped()));
        album.sync("failed", &crop, None);
        assert_eq!((album.picture(), album.status()), (Picture::Drawn, EditStatus::Failed));
        assert!((album.ratio() - 400.0 / 300.0).abs() < 1e-6);
        let summary = album.home.store.edit_summary(album.key).expect("summary").expect("the photo");
        assert!(!summary.shown && !summary.later);
    }

    #[test]
    fn an_edit_made_elsewhere_shows_and_its_light_is_kept_by_what_is_done_here() {
        let album = Album::new();
        let rendering = Uuid::now_v7();
        album.sync("ready", &settings(), Some((rendering, 200, 300)));
        assert_eq!((album.picture(), album.status()), (Picture::Drawn, EditStatus::Ready));

        album.turn(1);
        let (_, change) = album.home.store.next_change().expect("next").expect("queued");
        let Change::Edit(EditChange { photos, .. }) = change else { panic!("an edit") };
        let edit = photos[0].edit.clone().expect("an edit");
        assert_eq!(json!(edit)["adjustments"], settings()["adjustments"]);
        assert_eq!((album.picture(), album.ratio()), (Picture::Turned(1), 1.5));

        // Only a crop that shows more needs the file, whose size the crop before told.
        album.home.refuse();
        let next =
            |edit: Option<&Settings>, _: bool| (Settings::with_geometry(edit, &PhotoEdit::none()), EditRequest::Reset);
        album.home.store.enqueue_edits(&[album.key], 1000, next).expect("uncrop");
        assert!(matches!(album.picture(), Picture::Made(edit) if edit.adjustments().exposure > 0.0));
        assert!((album.ratio() - 400.0 / 300.0).abs() < 1e-6);
        let source = album.home.store.photo_source(album.key).expect("source").expect("the photo");
        assert_eq!(source.file_version, rendition_version(Some("file")), "seen before it was edited");
    }

    #[test]
    fn a_new_size_of_the_same_file_counts_with_and_without_an_edit() {
        let mut album = Album::new();
        Household::set_file(&mut album.asset, "00");
        let told = |album: &mut Album, width: u32, height: u32| {
            for place in ["", "/resources/0"] {
                let size = album.asset.pointer_mut(place).expect("the asset has a file");
                (size["width"], size["height"]) = (json!(width), json!(height));
            }
        };
        let file =
            |album: &Album| album.home.store.photo_source(album.key).expect("source").expect("the photo").edits.file;
        told(&mut album, 400, 300);
        album.sync_without_edit();
        assert_eq!((file(&album), album.ratio()), (Some((400, 300)), 400.0 / 300.0));
        told(&mut album, 390, 260);
        album.sync_without_edit();
        assert_eq!((file(&album), album.ratio()), (Some((390, 260)), 1.5));

        told(&mut album, 400, 300);
        album.sync_without_edit();
        let (settings, picture) = (json!(Settings::with_geometry(None, &cropped())), Some((Uuid::now_v7(), 195, 260)));
        album.sync("ready", &settings, picture);
        assert_eq!(file(&album), Some((400, 300)));
        told(&mut album, 390, 260);
        album.sync("pending", &settings, picture);
        assert_eq!(file(&album), Some((400, 300)), "the picture may be that of an earlier edit");
        album.sync("ready", &settings, picture);
        assert_eq!((file(&album), album.ratio()), (Some((390, 260)), 0.75));
    }

    #[test]
    fn a_drawing_first_seen_while_the_next_is_made_shows_as_it_is() {
        let album = Album::new();
        let mut asset = album.home.asset(Uuid::now_v7(), false, album.home.anna);
        let id = Uuid::now_v7();
        asset["edit"] = json!({
            "settings": settings(), "state": "pending",
            "rendering": { "id": id, "geometryId": null, "width": 300, "height": 100, "size": 1 },
        });
        (asset["width"], asset["height"]) = (json!(300), json!(100));
        album.home.sync(&json!({ "assets": [asset] }));
        let key = album.home.key(Uuid::parse_str(asset["id"].as_str().expect("an id")).expect("an id"));
        let source = album.home.store.photo_source(key).expect("source").expect("the photo");
        assert_eq!((source.edits.picture(), source.edits.file), (Picture::Drawn, None));
        let summary = album.home.store.edit_summary(key).expect("summary").expect("the photo");
        assert_eq!((summary.status, summary.shown), (EditStatus::Pending, false));
    }

    #[test]
    fn an_undo_takes_back_the_last_edit_and_leaves_a_later_one() {
        let album = Album::new();
        let turned = album.turn(1);
        let cropped = album.crop();
        album.home.store.undo_edits(turned).expect("undo");
        assert!(matches!(album.picture(), Picture::Made(_)), "cropped since");
        album.home.store.undo_edits(cropped).expect("undo");
        assert_eq!(album.picture(), Picture::Turned(1));
        let (_, first) = album.home.store.next_change().expect("next").expect("queued");
        assert!(matches!(first, Change::Edit(EditChange { request: EditRequest::Turn { quarters: 1 }, .. })));
        assert_eq!(album.home.store.pending_changes().expect("pending"), 4);
    }

    #[test]
    fn a_refused_edit_goes_with_its_undo_and_leaves_what_the_server_has() {
        let album = Album::new();
        let before = album.row();
        let undo = album.turn(1);
        album.home.store.undo_edits(undo).expect("undo");
        assert_eq!(album.row(), before);
        album.home.refuse();
        assert_eq!((album.row(), album.home.store.pending_changes().expect("pending")), (before, 0));
    }

    #[test]
    fn a_photo_left_out_shows_as_on_the_server_and_the_others_keep_their_edit_and_its_undo() {
        let album = Album::new();
        let (gone, gone_key) = album.home.add(false, album.home.anna);
        let turned =
            |edit: Option<&Settings>, _: bool| (Settings::turned_by(edit, 1), EditRequest::Turn { quarters: 1 });
        let undo = album.home.store.enqueue_edits(&[album.key, gone_key], 1000, turned).expect("turn");
        let picture = |key| album.home.store.photo_source(key).expect("source").expect("the photo").edits.picture();
        let (id, _) = album.home.store.next_change().expect("next").expect("queued");
        let command = album.home.store.command_id(id).expect("command");
        assert!(!album.home.store.leave_out(id, &[]).expect("none"));
        assert!(!album.home.store.leave_out(id, &[Uuid::now_v7()]).expect("another"));
        assert!(!album.home.store.leave_out(id, &[gone, album.home.id(album.key)]).expect("all"));
        assert_eq!((picture(album.key), picture(gone_key)), (Picture::Turned(1), Picture::Turned(1)));

        assert!(album.home.store.leave_out(id, &[gone]).expect("one"));
        assert_eq!((picture(album.key), picture(gone_key)), (Picture::Turned(1), Picture::Drawn));
        let (same, change) = album.home.store.next_change().expect("next").expect("queued");
        let Change::Edit(EditChange { photos, .. }) = change else { panic!("an edit") };
        assert_eq!((same, photos.len()), (id, 1));
        assert_eq!(album.home.store.command_id(id).expect("command"), command, "its undo names it");
        assert!(!album.home.store.leave_out(id, &[gone]).expect("again"));

        album.home.store.undo_edits(undo).expect("undo");
        assert_eq!((picture(album.key), picture(gone_key)), (Picture::Drawn, Picture::Drawn));
        let undone = album.home.send();
        assert_eq!(undone, id);
        let (last, _) = album.home.store.next_change().expect("next").expect("queued");
        assert!(!album.home.store.leave_out(last, &[album.home.id(album.key)]).expect("an undo names no photos"));
        assert!(!album.home.store.leave_out(4711, &[gone]).expect("no change"));
    }

    #[test]
    fn taking_an_edit_away_shows_the_file_at_once() {
        let album = Album::new();
        album.sync("ready", &settings(), Some((Uuid::now_v7(), 200, 300)));
        album.home.store.enqueue_edits(&[album.key], 1000, |_, _| (None, EditRequest::Reset)).expect("reset");
        assert_eq!((album.picture(), album.status()), (Picture::File, EditStatus::None));
        assert!((album.ratio() - 400.0 / 300.0).abs() < 1e-6);
        album.home.send();
        album.sync_without_edit();
        assert_eq!(album.picture(), Picture::Drawn);
        assert_eq!(album.row().version, rendition_version(Some("file")));
    }

    #[test]
    fn videos_and_the_trash_are_left_out_and_a_video_alone_is_refused() {
        let album = Album::new();
        let mut video = album.home.asset(Uuid::now_v7(), false, album.home.anna);
        video["kind"] = json!("video");
        album.home.sync(&json!({ "assets": [video] }));
        let video = album.home.key(Uuid::parse_str(video["id"].as_str().expect("an id")).expect("an id"));
        let turned =
            |edit: Option<&Settings>, _: bool| (Settings::turned_by(edit, 1), EditRequest::Turn { quarters: 1 });
        assert!(matches!(album.home.store.enqueue_edits(&[video], 1000, turned), Err(Error::NotAPhoto)));
        let undo = album.home.store.enqueue_edits(&[video, album.key], 1000, turned).expect("turn");
        assert_eq!((undo[0].before.len(), album.picture()), (1, Picture::Turned(1)));
        album.home.refuse();

        let id = album.home.id(album.key).to_string();
        album.home.store.enqueue(&[Change::Trash { ids: vec![id] }]).expect("trash");
        assert_eq!(album.home.store.enqueue_edits(&[album.key, 4711], 1000, turned).expect("none"), []);
        assert_eq!(album.home.store.pending_changes().expect("pending"), 1);
    }

    #[test]
    fn a_large_selection_is_undone_as_one_change() {
        let album = Album::new();
        let others = [(); 4].map(|()| album.home.add(false, album.home.anna).1);
        let store = &album.home.store;
        album.crop();
        album.home.send();
        let shows = |key| store.photo_source(key).expect("source").expect("the photo").edits.shown;
        let (before, copied) = (shows(album.key), [json!({ "contrast": 20.0 }), Value::Null]);
        let pasted = |edit: Option<&Settings>, _: bool| {
            (Settings::made(edit, &Settings::geometry_of(edit), copied.clone()), EditRequest::Paste { copied: None })
        };
        let keys: Vec<_> = [album.key].into_iter().chain(others).collect();
        let undo = store.enqueue_edits(&keys, 2, pasted).expect("paste");
        assert_eq!(store.pending_changes().expect("pending"), 3);
        for key in &keys {
            assert_eq!(shows(*key).map(|edit| edit.colour()), Some(copied.clone()));
        }
        assert_eq!(Settings::geometry_of(shows(album.key).as_ref()).crop, LEFT_HALF);
        assert_eq!(store.enqueue_edits(&keys, 2, pasted).expect("paste"), [], "they have it already");
        assert_eq!(store.pending_changes().expect("pending"), 3, "so nothing waits for the server");
        store.undo_edits(undo).expect("undo");
        assert_eq!(shows(album.key), before);
        assert!(others.iter().all(|key| shows(*key).is_none()));
    }

    #[test]
    fn edits_made_for_photos_are_queued_in_parts_or_not_at_all_when_one_was_edited_since() {
        let album = Album::new();
        let others = [(); 3].map(|()| album.home.add(false, album.home.anna).1);
        let keys = [album.key, others[0], others[1], others[2]];
        let after = Settings::turned_by(None, 1);
        let made = |key| MadeEdit { key, before: None, after: after.clone() };
        let photos: Vec<_> = keys.into_iter().chain([4711]).map(made).collect();
        let store = &album.home.store;
        store.enqueue(&[Change::Trash { ids: vec![album.home.id(others[2]).to_string()] }]).expect("trash");
        album.home.send();
        let shows = |key| store.photo_source(key).expect("source").expect("the photo").edits.shown;

        album.turn(2);
        let changed = store.enqueue_made(&photos, 1, &EditRequest::Reset).expect("queue");
        assert_eq!(changed, Err(vec![album.key]));
        assert_eq!((shows(others[0]), store.pending_changes().expect("pending")), (None, 1), "none of them");
        album.home.refuse();

        let undo = store.enqueue_made(&photos, 2, &EditRequest::Reset).expect("queue").expect("nothing changed");
        assert_eq!(undo.iter().map(|undo| undo.before.len()).collect::<Vec<_>>(), [1, 2], "without what is not there");
        assert_eq!((shows(album.key), shows(others[1])), (after.clone(), after));
        assert_eq!((shows(others[2]), store.pending_changes().expect("pending")), (None, 2));
        store.undo_edits(undo).expect("undo");
        assert!(keys.iter().all(|key| shows(*key).is_none()));
    }

    #[test]
    fn a_style_is_for_photos_whose_edit_this_version_knows() {
        let album = Album::new();
        let mut video = album.home.asset(Uuid::now_v7(), false, album.home.anna);
        video["kind"] = json!("video");
        album.home.sync(&json!({ "assets": [video] }));
        let video = album.home.key(Uuid::parse_str(video["id"].as_str().expect("an id")).expect("an id"));
        let (id, trashed) = album.home.add(false, album.home.anna);
        album.home.store.enqueue(&[Change::Trash { ids: vec![id.to_string()] }]).expect("trash");
        let keys = [trashed, video, album.key, 4711, ENTRY_KEYS + 1];
        let stylable = || album.home.store.stylable(&keys).expect("which");
        // Light and colour it does not know stay under the style.
        album.sync("ready", &settings(), Some((Uuid::now_v7(), 200, 300)));
        assert_eq!(stylable(), Stylable { photos: vec![album.key], videos: 1, later: 0, others: 1 });
        let mut later = settings();
        later["lens"] = json!(3);
        album.sync("ready", &later, Some((Uuid::now_v7(), 200, 300)));
        assert_eq!(stylable(), Stylable { photos: vec![], videos: 1, later: 1, others: 1 });
    }

    /// The left half of the photo, whose contrast a later version writes in a form that nobody reads here.
    fn unreadable() -> Value {
        let mut settings = settings();
        settings["adjustments"] = json!({ "contrast": { "low": 5, "high": 0.300_000_000_000_000_04 } });
        settings
    }

    /// The crop is what nobody reads.
    fn uncut() -> Value {
        let mut settings = settings();
        settings["crop"] = json!({ "points": [[0, 0], [1, 1]] });
        settings
    }

    impl Album {
        fn shown(&self) -> Value {
            json!(self.home.store.photo_source(self.key).expect("source").expect("the photo").edits.shown)
        }

        fn ask(&self, next: impl Fn(Option<&Settings>) -> Option<Settings>, request: &EditRequest) -> Result<usize> {
            let next = |edit: Option<&Settings>, _: bool| (next(edit), request.clone());
            self.home.store.enqueue_edits(&[self.key], 1000, next).map(|undo| undo.len())
        }
    }

    fn style() -> EditRequest {
        EditRequest::Style { adjustments: Box::default(), name: None, strength: 100.0, exact: true }
    }

    fn save() -> EditRequest {
        EditRequest::Edit {
            steps: Vec::new(),
            knows_perspective: true,
            knows_masks: true,
            knows_spots: true,
            knows_eyes: true,
            knows_light: true,
        }
    }

    #[test]
    fn an_edit_nobody_reads_here_shows_as_the_server_draws_it_and_outlasts_a_restart() {
        for edit in [unreadable(), uncut()] {
            let album = Album::new();
            let id = Uuid::now_v7();
            album.sync("pending", &edit, None);
            assert_eq!((album.status(), album.picture()), (EditStatus::Pending, Picture::Drawn));
            album.sync("ready", &edit, Some((id, 200, 300)));
            let Album { home, asset, key } = album;
            let album = Album { home: home.reopened(Subjects::All), asset, key };
            assert_eq!((album.status(), album.picture()), (EditStatus::Ready, Picture::Drawn));
            assert_eq!(album.shown().to_string(), edit.to_string());
            let summary = album.home.store.edit_summary(album.key).expect("summary").expect("the photo");
            assert!(summary.later && summary.shown);
            assert!((album.ratio() - 200.0 / 300.0).abs() < 1e-6);
        }
    }

    #[test]
    fn an_edit_nobody_reads_here_is_turned_only_where_that_loses_nothing() {
        let album = Album::new();
        album.sync("ready", &unreadable(), Some((Uuid::now_v7(), 200, 300)));
        album.turn(1);
        assert_eq!(
            (album.picture(), &album.shown()["adjustments"]),
            (Picture::Turned(1), &unreadable()["adjustments"])
        );

        album.home.refuse();
        album.sync("ready", &uncut(), Some((Uuid::now_v7(), 200, 300)));
        let other = album.home.add(false, album.home.anna).1;
        let turned =
            |edit: Option<&Settings>, _: bool| (Settings::turned_by(edit, 1), EditRequest::Turn { quarters: 1 });
        let store = &album.home.store;
        assert!(matches!(store.enqueue_edits(&[other, album.key], 1, turned), Err(Error::LaterEdit)));
        assert_eq!((album.shown(), store.pending_changes().expect("pending")), (uncut(), 0), "nor is the other one");
    }

    #[test]
    fn what_would_overwrite_an_edit_nobody_reads_here_is_refused() {
        let plain = |_: Option<&Settings>| Settings::turned_by(None, 2);
        for edit in [unreadable(), uncut()] {
            let album = Album::new();
            album.sync("ready", &edit, Some((Uuid::now_v7(), 200, 300)));
            for request in [save(), EditRequest::Paste { copied: None }, style()] {
                assert!(matches!(album.ask(plain, &request), Err(Error::LaterEdit)), "{request:?}");
            }
            let names = VersionNames { name: "Mine".to_owned(), earlier: None };
            let kept = album.home.store.enqueue_kept(album.key, &names, |edit| (plain(edit), save()));
            assert!(matches!(kept, Err(Error::LaterEdit)));
            let stylable = album.home.store.stylable(&[album.key]).expect("which");
            assert_eq!(stylable, Stylable { later: 1, ..Stylable::default() });
            assert_eq!((album.shown(), album.home.store.pending_changes().expect("pending")), (edit, 0));
        }
    }

    #[test]
    fn an_edit_nobody_reads_here_goes_when_asked_to_and_comes_back_whole() {
        for edit in [unreadable(), uncut()] {
            let album = Album::new();
            album.sync("ready", &edit, Some((Uuid::now_v7(), 200, 300)));
            let reset = |_: Option<&Settings>, _: bool| (None, EditRequest::Reset);
            let undo = album.home.store.enqueue_edits(&[album.key], 1000, reset).expect("reset");
            assert_eq!((album.shown(), album.picture()), (Value::Null, Picture::File));
            album.home.store.undo_edits(undo).expect("undo");
            assert_eq!((album.shown().to_string(), album.picture()), (edit.to_string(), Picture::Drawn));
        }
    }

    #[test]
    fn what_was_queued_before_such_an_edit_came_does_not_overwrite_it() {
        let album = Album::new();
        let refused = |change: &Change| matches!(album.home.store.refuse_outdated(change), Err(Error::LaterEdit));
        let queue = |request: &EditRequest| {
            album.ask(|edit| Settings::turned_by(edit, 1), request).expect("queued");
            let (_, change) = album.home.store.next_change().expect("next").expect("queued");
            album.home.refuse();
            change
        };
        let requests = [save(), EditRequest::Paste { copied: None }, style(), EditRequest::Turn { quarters: 1 }];
        let changes = requests.each_ref().map(queue);
        assert_eq!(changes.each_ref().map(refused), [false; 4]);
        album.sync("ready", &unreadable(), None);
        assert_eq!(changes.each_ref().map(refused), [true, true, true, false]);
        album.sync("ready", &uncut(), None);
        assert_eq!(changes.each_ref().map(refused), [true; 4]);
        assert!(!refused(&Change::Trash { ids: vec![album.home.id(album.key).to_string()] }));
    }

    /// An edit this version reads, with `more` that it does not know.
    fn later(more: &Value) -> Value {
        let mut edit = json!(cropped());
        edit.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
        edit
    }

    /// Queues what the user saved as the edit of the photo, as a version that is shown again and the editor do.
    fn saved(album: &Album, edit: &Value) -> i64 {
        album.ask(|_| Settings::of(edit.clone()), &save()).expect("saved");
        let last = "SELECT max(id) FROM changes";
        lock(&album.home.store.reader).query_row(last, [], |row| row.get(0)).expect("the change")
    }

    fn is_refused(album: &Album, change: i64) -> bool {
        let find = "SELECT change FROM changes WHERE id = ?1";
        let change = lock(&album.home.store.reader).query_row(find, [change], |row| row.get(0)).expect("the change");
        match album.home.store.refuse_outdated(&change) {
            Ok(()) => false,
            Err(Error::LaterEdit) => true,
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn what_was_saved_before_a_later_version_edited_the_photo_does_not_overwrite_that() {
        for more in [
            json!({ "lens": 3 }),
            json!({ "adjustments": { "haze": 3 } }),
            json!({ "adjustments": { "contrast": 5.0, "grain": { "amount": 5.0, "colour": 1 } } }),
            json!({ "masks": [{ "fog": 1 }] }),
            json!({ "raw": 9 }),
        ] {
            let album = Album::new();
            album.sync("ready", &later(&json!({})), None);
            let own = saved(&album, &json!(PhotoEdit::none().turned_by(1)));
            assert!(!is_refused(&album, own));
            album.sync("ready", &later(&json!({ "adjustments": { "contrast": 9.0 } })), None);
            assert!(!is_refused(&album, own), "the last one wins where all of both is known");
            album.sync("ready", &later(&more), None);
            assert!(is_refused(&album, own), "{more}");
            // The server leaves the rest of the edit alone in these.
            for request in [EditRequest::Paste { copied: None }, style(), EditRequest::Turn { quarters: 1 }] {
                let photos =
                    vec![EditedPhoto { id: album.home.id(album.key).to_string(), edit: None, own_edit_at: None }];
                let change = EditChange { request, photos, names: None, over: Vec::new() };
                assert!(album.home.store.refuse_outdated(&Change::Edit(change)).is_ok(), "{more}");
            }
            album.sync_without_edit();
            assert!(!is_refused(&album, own), "it was taken back");
        }
    }

    #[test]
    fn what_is_shown_in_place_of_such_an_edit_on_purpose_goes_through() {
        let album = Album::new();
        let lens = later(&json!({ "lens": 3, "adjustments": { "haze": 3, "contrast": 5.0 } }));
        album.sync("ready", &lens, None);
        let plain = json!(PhotoEdit::none().turned_by(1));
        let shown = saved(&album, &plain);
        assert!(!is_refused(&album, shown));
        let brighter = later(&json!({ "lens": 3, "adjustments": { "haze": 3, "contrast": 8.0 } }));
        album.sync("ready", &brighter, None);
        assert!(!is_refused(&album, shown), "nothing came that the user did not want to be gone");
        album.sync("ready", &later(&json!({ "lens": 4 })), None);
        assert!(is_refused(&album, shown));
    }

    #[test]
    fn saves_in_a_row_are_not_in_the_way_of_each_other() {
        let album = Album::new();
        let hazy = |haze: i64, contrast: f64| later(&json!({ "adjustments": { "haze": haze, "contrast": contrast } }));
        album.sync("ready", &later(&json!({})), None);
        // The light of another photo, more contrast with it and then an older version.
        let edits = [hazy(3, 1.0), hazy(3, 2.0), json!(PhotoEdit::none().turned_by(1))];
        let changes = edits.each_ref().map(|edit| saved(&album, edit));
        for (at, change) in changes.into_iter().enumerate() {
            assert!(!is_refused(&album, change), "{at} before the sync");
            album.sync("pending", &edits[at], None);
            assert!(!is_refused(&album, change), "sent once more, as nobody heard the answer");
        }
        for change in &changes[..2] {
            lock(&album.home.store.writer).execute("DELETE FROM changes WHERE id = ?1", [change]).expect("heard");
        }
        album.sync("ready", &edits[1], None);
        assert!(!is_refused(&album, changes[2]), "after a refresh as well");
        album.sync("ready", &hazy(4, 2.0), None);
        assert!(is_refused(&album, changes[2]), "that is of somebody else");
    }

    #[test]
    fn a_mask_with_a_subject_is_drawn_by_the_server_and_gets_lost_nowhere() {
        let album = Album::new();
        let subject = json!([{ "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": -1.0 } }]);
        let mut edit = json!(PhotoEdit::none());
        edit["masks"] = subject.clone();
        let store = &album.home.store;
        let summary = || store.edit_summary(album.key).expect("summary").expect("the photo");
        album.sync("pending", &edit, None);
        assert_eq!(album.picture(), Picture::Drawn);
        assert!(summary().later, "the editor does not open");
        assert_eq!(store.stylable(&[album.key]).expect("which").later, 1);

        album.sync("ready", &edit, Some((Uuid::now_v7(), 400, 300)));
        album.turn(1);
        assert_eq!((album.picture(), summary().later), (Picture::Turned(1), true));
        let shown = store.photo_source(album.key).expect("source").expect("the photo").edits.shown;
        assert_eq!(json!(shown)["masks"], subject);
    }

    #[test]
    fn a_mask_with_a_subject_is_drawn_by_an_app_that_can() {
        let album = Album::of(Subjects::All);
        let mut edit = json!(cropped());
        edit["masks"] = json!([
            { "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": -1.0 } },
            { "subject": { "map": "5b".repeat(32), "kind": "sky" }, "adjustments": { "exposure": 1.0 } },
        ]);
        let store = &album.home.store;
        album.sync("pending", &edit, None);
        assert!(matches!(album.picture(), Picture::Made(_)), "both when the server tells of it and when it is read");
        assert!((album.ratio() - 200.0 / 300.0).abs() < 1e-6);
        let summary = store.edit_summary(album.key).expect("summary").expect("the photo");
        assert_eq!((summary.shown, summary.later), (true, false));
        assert_eq!(store.stylable(&[album.key]).expect("which").photos, [album.key]);
    }

    /// What is stored of a photo goes by what the app could draw when the server told of it.
    #[test]
    fn a_photo_told_of_before_the_app_drew_its_masks_is_right_once_the_server_has_drawn_it() {
        let album = Album::new();
        let mut edit = json!(cropped());
        edit["masks"] = json!([{ "subject": { "map": "5b".repeat(32), "kind": "person" }, "inverted": true }]);
        album.sync("pending", &edit, None);
        assert_eq!(album.picture(), Picture::Drawn);

        let Album { home, asset, key } = album;
        let album = Album { home: home.reopened(Subjects::All), asset, key };
        assert!(matches!(album.picture(), Picture::Made(_)), "it can be drawn by now");
        let summary = album.home.store.edit_summary(key).expect("summary").expect("the photo");
        assert_eq!((summary.status, summary.later), (EditStatus::Pending, false));
        let half = 200.0 / 300.0;
        let drawn = Uuid::now_v7();
        album.sync("ready", &edit, Some((drawn, 200, 300)));
        assert_eq!((album.picture(), album.status()), (Picture::Drawn, EditStatus::Ready));
        assert!((album.ratio() - half).abs() < 1e-6, "{}", album.ratio());
        assert_eq!(album.row().version, rendition_version(Some(&drawn.to_string())), "the picture of the server");

        // Or told of again meanwhile.
        album.sync("pending", &edit, None);
        assert!((album.ratio() - half).abs() < 1e-6 && matches!(album.picture(), Picture::Made(_)));
    }

    #[test]
    fn faces_go_along_and_take_no_frames_until_the_server_has_drawn_the_picture() {
        let album = Album::new();
        let (id, photo) = (Uuid::now_v7(), album.home.id(album.key));
        album.home.sync(&json!({ "faces": [{
            "id": id, "assetId": photo, "personId": null, "left": 0.1, "top": 0.2, "width": 0.2, "height": 0.1,
        }] }));
        let faces = || album.home.store.faces_in(album.key).expect("faces");
        assert!(faces().takes_frames);
        let version = album.home.store.face_picture(&id.to_string()).expect("picture").expect("the face").version;

        album.turn(1);
        let shown = faces();
        let FacePlace { left, top, width, height } = shown.faces[0].place;
        let near = [left - 0.7, top - 0.1, width - 0.1, height - 0.2].iter().all(|off| off.abs() < 1e-9);
        assert!(near && !shown.takes_frames, "{shown:?}");
        let place = FacePlace { left: 0.4, top: 0.4, width: 0.1, height: 0.1 };
        let refused = album.home.store.check_frame(&photo.to_string(), "new", place, None);
        assert!(matches!(refused, Err(Error::PictureChanged)));
        let turned = album.home.store.face_picture(&id.to_string()).expect("picture").expect("the face").version;
        assert_eq!(turned, version, "the server's picture of the face stays");
    }

    #[test]
    fn a_deletion_the_server_refuses_brings_the_edit_back() {
        let album = Album::new();
        album.sync("ready", &settings(), Some((Uuid::now_v7(), 200, 300)));
        album.turn(1);
        album.home.send();
        let before = album.row();
        let id = album.home.id(album.key).to_string();
        album.home.store.enqueue(&[Change::Delete { ids: vec![id] }]).expect("delete");
        album.home.refuse();
        assert_eq!(album.row(), before);
        assert_eq!(album.picture(), Picture::Turned(1));
    }
}
