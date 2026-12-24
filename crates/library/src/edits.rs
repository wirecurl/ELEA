//! Editing photos: their turn, crop, light and colour. Elea only. An edit is settings that are queued like any other
//! change; until the server has drawn it, the photo is drawn here.

mod colour;
mod draft;
mod draw;
mod editor;
mod picture;
mod settings;

use std::sync::Arc;

use elea_color::{Cube, Lut};
use elea_immich::MediaSize;
use elea_protocol::Adjustments;

pub use colour::{Channel, ColorPart, Section, Setting};
pub use draft::{Grip, Ratio, Rect};
pub use editor::{CopiedColour, Editor, EditorState};
pub(crate) use picture::{Edits, Picture, file_size};
pub(crate) use settings::Settings;

use crate::changes::{EditRequest, EditUndo};
use crate::media::{self, MediaKind};
use crate::model::{Image, ImageSize, Rendition};
use crate::store::PhotoSource;
pub use crate::store::{EditStatus, EditSummary};
use crate::{Backend, Error, Library, MAX_COMMAND_ASSETS, Result, elea_id, lock};

/// What a change of edits did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edited {
    /// The photos that show differently now.
    pub count: usize,
    /// Takes it back when it is handed to [`Library::undo_edits`]. To be kept as it is; empty when there is nothing to
    /// undo.
    pub undo: String,
}

/// Which picture of a photo there is from before it was edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Originals {
    /// Whether [`Library::original`] is another picture than the one shown.
    pub unedited: bool,
    /// The MIME type of [`Library::untouched`], which is the original of a photo that came with an edit made elsewhere.
    pub untouched: Option<String>,
    /// Where the top left, the top right and the bottom left corner of the picture shown lie in these, in parts of them.
    pub corners: [(f64, f64); 3],
}

/// The table of the light and colour a picture was drawn with last.
#[derive(Debug, Default)]
pub(crate) struct Developed(Option<(Adjustments, Arc<Lut>)>);

impl Library {
    /// Turns photos clockwise by quarters, as they are shown. Videos are left out; alone they are refused with
    /// [`Error::NotAPhoto`].
    pub fn turn(&self, keys: &[i64], quarters: u8) -> Result<Edited> {
        self.edit(keys, |edit| (Settings::turned_by(edit, quarters), EditRequest::Turn { quarters }))
    }

    /// Shows photos as their files are, with their own light and colour.
    pub fn reset_edits(&self, keys: &[i64]) -> Result<Edited> {
        self.edit(keys, |_| (None, EditRequest::Reset))
    }

    pub fn save_edit(&self, key: i64, editor: &Editor) -> Result<Edited> {
        if self.inner.store.is_trashed(key)?.unwrap_or(true) {
            return Err(Error::Trashed);
        }
        self.edit(&[key], |edit| {
            let (edit, steps) = editor.result(edit);
            (edit, EditRequest::Edit { steps })
        })
    }

    pub fn undo_edits(&self, undo: &str) -> Result<()> {
        // Made by this library a moment ago, so one it cannot read is none.
        let undo: Vec<EditUndo> = serde_json::from_str(undo).map_err(|_| Error::Unsupported)?;
        self.keep_decision(|| self.inner.store.undo_edits(undo))
    }

    /// Whether an asset is edited and how far the server is with it.
    pub fn edit_summary(&self, key: i64) -> Result<EditSummary> {
        self.inner.store.edit_summary(key)?.ok_or(Error::UnknownAsset)
    }

    /// Opens a photo to be edited, and has the picture for it ready. Refused with [`Error::NotAPhoto`] for a video and
    /// with [`Error::LaterEdit`] for an edit only a later version can draw. Blocks; call it from a worker thread.
    pub fn editor(&self, key: i64) -> Result<Editor> {
        let summary = self.edit_summary(key)?;
        if self.inner.store.is_video(key)? {
            return Err(Error::NotAPhoto);
        }
        if summary.later {
            return Err(Error::LaterEdit);
        }
        let picture = self.original(key)?;
        let photo = self.photo_source(key)?;
        let size = photo.edits.file.unwrap_or((picture.width, picture.height));
        Ok(Editor::new(size, photo.edits.shown, summary.status == EditStatus::Failed))
    }

    /// Whether the light and colour of a photo can be shown; an imported look has to be fetched. Blocks; call it from a
    /// worker thread.
    pub fn can_develop(&self, key: i64) -> Result<bool> {
        let photo = self.photo_source(key)?;
        Ok(photo.edits.shown.is_none_or(|edit| self.lut(&edit.adjustments()).is_some()))
    }

    /// The photo without its edit. Blocks; call it from a worker thread.
    pub fn original(&self, key: i64) -> Result<Image> {
        self.file_picture(&self.photo_source(key)?, ImageSize::Full)
    }

    pub fn originals(&self, key: i64) -> Result<Originals> {
        let photo = self.photo_source(key)?;
        let unedited = match photo.edits.picture() {
            Picture::File => false,
            Picture::Drawn => photo.is_rendered,
            Picture::Turned(_) | Picture::Made(_) => true,
        };
        let corners = photo.edits.corners();
        Ok(Originals { unedited, untouched: photo.untouched.map(|(_, mime_type)| mime_type), corners })
    }

    /// The file of the photo as it was taken and its MIME type, where it came with an edit made of it elsewhere. Blocks;
    /// call it from a worker thread.
    pub fn untouched(&self, key: i64) -> Result<(Vec<u8>, String)> {
        let photo = self.photo_source(key)?;
        let (file, mime_type) = photo.untouched.ok_or(Error::UnknownAsset)?;
        // Named by the file, which never changes.
        if let Some(bytes) = self.inner.media.read(MediaKind::Original, &file, None)? {
            return Ok((bytes, mime_type));
        }
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let bytes = self.inner.runtime.block_on(client.file(elea_id(&photo.id)?, elea_id(&file)?));
        let bytes = self.inner.noting(client, bytes)?;
        Ok((self.keep_media(&session, MediaKind::Original, &file, None, bytes)?, mime_type))
    }

    /// The photo with its light and colour, but neither turned nor cropped. Blocks; call it from a worker thread.
    pub fn uncropped(&self, key: i64) -> Result<Image> {
        let photo = self.photo_source(key)?;
        let mut picture = self.file_picture(&photo, ImageSize::Full)?;
        self.develop(&mut picture, photo.edits.shown.as_ref());
        Ok(picture)
    }

    /// The photo as it is shown.
    pub(crate) fn picture_of(&self, key: i64, size: ImageSize) -> Result<Rendition> {
        let photo = self.photo_source(key)?;
        let drawn = || self.rendition(&photo.id, size, photo.drawn_version, false);
        let image = match photo.edits.picture() {
            Picture::Drawn => drawn()?,
            Picture::Turned(quarters) => draw::turned(drawn()?, quarters)?,
            Picture::File => self.file_picture(&photo, size)?,
            Picture::Made(settings) => {
                // Of the large picture, since a small part of the small one has few pixels.
                let mut file = self.file_picture(&photo, ImageSize::Full)?;
                // It depends on what is where in the whole photo. All else is quicker on what is left of it.
                let is_even = settings.adjustments().even_light != 0.0;
                if is_even {
                    self.develop(&mut file, Some(&settings));
                }
                let mut picture = draw::cropped(file, &Settings::geometry_of(Some(&settings)))?;
                // As large as the server makes a thumbnail.
                let bound = if size == ImageSize::Regular { Some(512) } else { bound(size) };
                picture = media::bounded(picture, bound)?;
                if !is_even {
                    self.develop(&mut picture, Some(&settings));
                }
                picture
            }
        };
        Ok(Rendition { image, version: photo.version })
    }

    /// A tiny blurred picture of the photo as it is shown.
    pub(crate) fn placeholder_of(&self, key: i64) -> Result<Option<Image>> {
        let Some(photo) = self.inner.store.photo_source(key)? else { return Ok(None) };
        let of = |thumbhash: Option<&String>| thumbhash.and_then(|thumbhash| media::placeholder(thumbhash));
        let of_file =
            || of(if photo.edits.drawn.is_none() { photo.thumbhash.as_ref() } else { photo.file_thumbhash.as_ref() });
        Ok(match photo.edits.picture() {
            Picture::Drawn => of(photo.thumbhash.as_ref()),
            Picture::Turned(quarters) => {
                of(photo.thumbhash.as_ref()).map(|picture| draw::turned(picture, quarters)).transpose()?
            }
            Picture::File => of_file(),
            Picture::Made(settings) => {
                let edit = Settings::geometry_of(Some(&settings));
                of_file().map(|picture| draw::cropped(picture, &edit)).transpose()?
            }
        })
    }

    fn photo_source(&self, key: i64) -> Result<PhotoSource> {
        self.inner.store.photo_source(key)?.ok_or(Error::UnknownAsset)
    }

    fn file_picture(&self, photo: &PhotoSource, size: ImageSize) -> Result<Image> {
        // Without an edit the two are one, also in the cache.
        self.rendition(&photo.id, size, photo.file_version, photo.edits.drawn.is_some())
    }

    /// A picture the server made, from the cache or the server.
    fn rendition(&self, id: &str, size: ImageSize, version: u32, unedited: bool) -> Result<Image> {
        let (kind, server_size) = match size {
            ImageSize::Small | ImageSize::Regular => (MediaKind::Thumbnail, MediaSize::Thumbnail),
            ImageSize::Large | ImageSize::Full => (MediaKind::Preview, MediaSize::Preview),
        };
        let bytes = if let Some(bytes) = self.inner.media.read(kind, id, Some(version))? {
            bytes
        } else {
            let session = self.live_session()?;
            let bytes = match &session.backend {
                Backend::Immich(client) => self.inner.runtime.block_on(client.media(id, server_size))?,
                Backend::Elea(client) => {
                    let preview = server_size == MediaSize::Preview;
                    let bytes = self.inner.runtime.block_on(client.rendition(elea_id(id)?, preview, unedited));
                    self.inner.noting(client, bytes)?
                }
            };
            self.keep_media(&session, kind, id, Some(version), bytes)?
        };
        media::decode(&bytes, bound(size))
    }

    /// Gives a picture the light and colour of an edit, or leaves it as it is when a look for that cannot be had.
    fn develop(&self, picture: &mut Image, edit: Option<&Settings>) {
        let adjustments = edit.map(Settings::adjustments).unwrap_or_default();
        if adjustments != Adjustments::default()
            && let Some(lut) = self.lut(&adjustments)
        {
            draw::develop(picture, &adjustments, &lut);
        }
    }

    /// `None` when a look is unknown here or cannot be fetched.
    fn lut(&self, adjustments: &Adjustments) -> Option<Arc<Lut>> {
        if let Some((known, lut)) = &lock(&self.inner.developed).0
            && known == adjustments
        {
            return Some(Arc::clone(lut));
        }
        let table = match adjustments.look.as_ref().and_then(|look| look.lut.as_ref()) {
            Some(sha256) => Some(Arc::new(self.look(sha256)?)),
            None => None,
        };
        let lut = Arc::new(draw::lut(adjustments, table)?);
        lock(&self.inner.developed).0 = Some((adjustments.clone(), Arc::clone(&lut)));
        Some(lut)
    }

    /// The table of an imported look.
    fn look(&self, sha256: &str) -> Option<Cube> {
        let Backend::Elea(client) = self.backend().ok()? else { return None };
        let fetched = self.inner.runtime.block_on(client.look(sha256));
        Cube::from_bytes(&self.inner.noting(&client, fetched).ok()?)
    }

    fn edit(
        &self,
        keys: &[i64],
        next: impl Fn(Option<&Settings>) -> (Option<Settings>, EditRequest),
    ) -> Result<Edited> {
        self.keep_decision(|| {
            let undo = self.inner.store.enqueue_edits(keys, MAX_COMMAND_ASSETS, next)?;
            if undo.is_empty() {
                return Ok(Edited::default());
            }
            let count = undo.iter().map(|undo| undo.before.len()).sum();
            let undo =
                serde_json::to_string(&undo).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
            Ok(Edited { count, undo })
        })
    }
}

/// The most pixels a side has where the server's picture may have more.
fn bound(size: ImageSize) -> Option<u32> {
    match size {
        ImageSize::Small => Some(64),
        ImageSize::Large => Some(768),
        ImageSize::Regular | ImageSize::Full => None,
    }
}
