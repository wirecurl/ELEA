//! Editing photos: their turn, crop, light and colour. Elea only. An edit is settings that are queued like any other
//! change; until the server has drawn it, the photo is drawn here.

mod full;
mod light;
mod looks;
mod persons;
mod styling;
mod subject;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use elea_color::{Base, Coverage, Cube, Lut, MaskLayer, Needs, Space};
use elea_detail::{Amounts, Detail};
use elea_editing::draw::Recipe;
use elea_editing::refine::refine;
use elea_editing::{
    CopiedColour, Darkroom, Development, Editor, FittingProblem, Image, Lighting, Picture, Settings, Stage, Version,
    bounded, draw, retouch, versions,
};
use elea_immich::MediaSize;
use elea_protocol::{Adjustments, CropArea, Mask, Projection};

use crate::changes::{EditRequest, EditUndo, VersionNames};
use crate::elea::code;
use crate::media::{self, MediaKind};
use crate::model::{ImageSize, Rendition};
use crate::store::PhotoSource;
pub use crate::store::{EditStatus, EditSummary};
use crate::{Backend, Error, Library, MAX_COMMAND_ASSETS, Result, elea_id, lock};
pub use full::FullSize;
pub use light::LightBehind;
pub use persons::{FoundPerson, FoundPersons, PersonsAnswer, cut_out, person_at};
pub use styling::{Stylable, Styled, Styling};
pub use subject::{FoundSubject, Sought, SubjectAnswer, SubjectSearch};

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
    /// From the picture shown to these, in parts of them: which point of them each one shows.
    pub map: Projection,
}

/// A photo to be edited in all the colours the server draws its edit from.
#[derive(Debug)]
pub enum WideRoom {
    Ready(Box<Darkroom>),
    /// The server is making its picture: it can be asked for again in a moment.
    Making,
    /// The one there is has them all or is all there is, as on an older server.
    None,
}

/// The table of the light and colour a picture was drawn with last, and that of the last imported look by its hash.
#[derive(Debug, Default)]
pub(crate) struct Developed {
    lut: Option<(Adjustments, Space, Arc<Lut>)>,
    look: Option<(String, Arc<Cube>)>,
    /// Those that could not be fetched, and when that was.
    missing: HashMap<String, (FittingProblem, Instant)>,
}

/// Where a picture may come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The cache, or else the server.
    Anywhere,
    /// The cache alone; what is not there is an [`Error::NotKept`].
    Cache,
}

impl Library {
    /// Turns photos clockwise by quarters, as they are shown. Videos are left out; alone they are refused with
    /// [`Error::NotAPhoto`]. Refused with [`Error::LaterEdit`] when that would lose some of an edit.
    pub fn turn(&self, keys: &[i64], quarters: u8) -> Result<Edited> {
        self.edit(keys, |edit, _| (Settings::turned_by(edit, quarters), EditRequest::Turn { quarters }))
    }

    /// Shows photos as their files are, with their own light and colour.
    pub fn reset_edits(&self, keys: &[i64]) -> Result<Edited> {
        self.edit(keys, |_, _| (None, EditRequest::Reset))
    }

    /// Saves an edit and, with `names`, keeps the photo under them as [versions](Self::versions). Refused with
    /// [`Error::LaterEdit`] when that would lose what a later version did to the photo since it was opened.
    pub fn save_edit(&self, key: i64, editor: &Editor, names: Option<&VersionNames>) -> Result<Edited> {
        if self.inner.store.is_trashed(key)?.unwrap_or(true) {
            return Err(Error::Trashed);
        }
        if editor.overlooks(self.shown_state(key)?.as_ref(), self.inner.subjects) {
            return Err(Error::LaterEdit);
        }
        let next = |edit: Option<&Settings>| {
            let (edit, steps) = editor.result(edit);
            (
                edit,
                EditRequest::Edit {
                    steps,
                    knows_perspective: true,
                    knows_masks: true,
                    knows_spots: true,
                    knows_eyes: true,
                    knows_light: true,
                },
            )
        };
        let Some(names) = names else { return self.edit(&[key], |edit, _| next(edit)) };
        if !self.keeps_versions() {
            return Err(Error::Unsupported);
        }
        self.keep_decision(|| edited(self.inner.store.enqueue_kept(key, names, next)?.as_slice()))
    }

    /// Keeps the light and colour of a photo in memory for others, until the user signs out. Whether there is any; what
    /// was copied before stays otherwise.
    #[must_use]
    pub fn copy_colour(&self, editor: &Editor) -> bool {
        self.keep_colour(editor.copy_colour())
    }

    /// As [`Self::copy_colour`], of a photo as it is shown.
    pub fn copy_colour_of(&self, key: i64) -> Result<bool> {
        Ok(self.keep_colour(CopiedColour::of(self.photo_source(key)?.edits.shown.as_ref())))
    }

    fn keep_colour(&self, copied: Option<CopiedColour>) -> bool {
        let is_any = copied.is_some();
        if is_any {
            *lock(&self.inner.copied) = copied;
        }
        is_any
    }

    #[must_use]
    pub fn has_copied_colour(&self) -> bool {
        lock(&self.inner.copied).is_some()
    }

    /// Gives a photo the light and colour that were copied. Whether there are any.
    pub fn paste_colour(&self, editor: &mut Editor) -> bool {
        let copied = lock(&self.inner.copied).clone();
        copied.inspect(|copied| editor.paste_colour(copied)).is_some()
    }

    /// Gives photos the light and colour that were copied, exactly, in the place of their own. Turn and crop stay. Videos
    /// are left out; alone they are refused with [`Error::NotAPhoto`]. Changes nothing when nothing was copied. Refused
    /// with [`Error::LaterEdit`] when that would lose some of an edit.
    pub fn paste_colour_into(&self, keys: &[i64]) -> Result<Edited> {
        let Some(copied) = lock(&self.inner.copied).clone() else { return Ok(Edited::default()) };
        let (alone, has_light) = (copied.alone(), self.starts_from_light());
        self.edit(keys, |edit, has_raw| {
            (copied.laid_on(edit, has_raw && has_light), EditRequest::Paste { copied: alone.clone() })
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
    /// with [`Error::LaterEdit`] for an edit only a later version can draw, and with [`Error::SubjectNotKept`] where a mask
    /// is of a subject or the sky and the map of that is neither here nor to be had now. Blocks; call it from a worker thread.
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
        let masks = photo.edits.shown.as_ref().map(Settings::masks).unwrap_or_default();
        self.subjects_in(Source::Anywhere, &photo, &masks).map_err(subject::missing)?;
        let size = photo.edits.file.unwrap_or((picture.width, picture.height));
        let editor = Editor::new(size, photo.edits.shown, summary.status == EditStatus::Failed);
        Ok(editor.drawn_by(self.editing()))
    }

    /// What the server draws of an edit; nothing while nobody is signed in.
    fn editing(&self) -> u32 {
        self.session().map_or(0, |session| session.file.editing)
    }

    /// The picture to edit a photo on. Blocks; call it from a worker thread.
    pub fn darkroom(&self, key: i64) -> Result<Darkroom> {
        let photo = self.photo_source(key)?;
        let (picture, space) = match self.kept_wide_picture(&photo, ImageSize::Full) {
            Some(picture) => (picture, Space::DisplayP3),
            None => (self.file_picture(Source::Anywhere, &photo, ImageSize::Full)?, Space::Srgb),
        };
        let scale = scale(&picture, &photo);
        let room = Darkroom::scaled(picture, scale, space);
        let Some(edit) = &photo.edits.shown else { return Ok(room) };
        for subject in self.subjects_in(Source::Anywhere, &photo, &edit.masks()).map_err(subject::missing)? {
            subject.teach(&room);
        }
        Ok(room.redone(&edit.retouching(), Amounts::from(&edit.adjustments())))
    }

    /// The same photo in all the colours the server draws its edit from, without retouching, noise reduction and sharpening.
    /// To be asked for when the one of [`Self::darkroom`] is in sRGB. Blocks; call it from a worker thread.
    #[must_use]
    pub fn wide_room(&self, key: i64) -> WideRoom {
        self.fetch_wide_room(key).unwrap_or(WideRoom::None)
    }

    fn fetch_wide_room(&self, key: i64) -> Result<WideRoom> {
        let photo = self.photo_source(key)?;
        let Some(file) = &photo.file else { return Ok(WideRoom::None) };
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Ok(WideRoom::None) };
        let fetched = self.inner.runtime.block_on(client.wide_preview(elea_id(&photo.id)?, elea_id(file)?));
        let bytes = match fetched {
            Err(error) if error.code() == Some(code::NOT_READY) => return Ok(WideRoom::Making),
            fetched => self.inner.noting(client, fetched)?,
        };
        let Some(bytes) = bytes else { return Ok(WideRoom::None) };
        let picture = media::decode(&bytes, None)?;
        self.inner.keep_media(&session, MediaKind::WidePreview, &photo.id, Some(photo.file_version), &bytes)?;
        let scale = scale(&picture, &photo);
        Ok(WideRoom::Ready(Box::new(Darkroom::scaled(picture, scale, Space::DisplayP3))))
    }

    /// The preview of a photo without its edit in Display P3, if it was fetched once.
    fn kept_wide_picture(&self, photo: &PhotoSource, size: ImageSize) -> Option<Image> {
        let bytes = self.inner.media.read(MediaKind::WidePreview, &photo.id, Some(photo.file_version)).ok()??;
        media::decode(&bytes, bound(size)).ok()
    }

    /// The first of some photos that can be edited without the server, as far as pictures go.
    pub fn kept_photo(&self, keys: &[i64]) -> Result<Option<i64>> {
        for &key in keys {
            let Some(photo) = self.inner.store.photo_source(key)? else { continue };
            if self.inner.media.has(MediaKind::Preview, &photo.id, Some(photo.file_version))? {
                return Ok(Some(key));
            }
        }
        Ok(None)
    }

    /// What light and colour and the masks, which start from `base`, make of the photo of `room`, coarsely unless `fine`,
    /// which takes several times as long. An imported look has to be fetched. Blocks; call it from a worker thread.
    #[must_use]
    pub fn development(
        &self,
        room: &Darkroom,
        base: Base,
        adjustments: &Adjustments,
        masks: &[Mask],
        fine: bool,
    ) -> Development {
        if !masks.is_empty() {
            let make =
                |adjustments: &Adjustments, steps| self.new_lut(adjustments, room.space(), steps, Source::Anywhere);
            return room.development(base, adjustments, masks, fine, make);
        }
        let table = |adjustments: &Adjustments| {
            if fine {
                return self.lut(adjustments, room.space(), Source::Anywhere);
            }
            // What only changes the light behind the photo leaves the last fine one as it is.
            self.known_lut(adjustments, room.space()).or_else(|| self.coarse_lut(adjustments, room.space()))
        };
        Development::new(adjustments, room.lighting(base, if fine { Lut::SIZE } else { COARSE }), table)
    }

    fn coarse_lut(&self, adjustments: &Adjustments, space: Space) -> Option<Arc<Lut>> {
        self.new_lut(adjustments, space, COARSE, Source::Anywhere).map(Arc::new)
    }

    /// Every edit a photo of `size` pixels as displayed ever had, the oldest first. The first was made of the photo as
    /// its file is. Blocks; call it from a worker thread.
    pub fn edit_history(&self, key: i64, size: (u32, u32)) -> Result<Vec<Version>> {
        let id = elea_id(&self.photo_source(key)?.id)?;
        let Backend::Elea(client) = self.backend()? else { return Err(Error::Unsupported) };
        let entries = self.inner.noting(&client, self.inner.runtime.block_on(client.edits(id)))?;
        Ok(versions(&entries, size, self.inner.subjects))
    }

    /// The middle of the photo as a square of `side` pixels, in the state it was in. `room` is that of the photo. Blocks;
    /// call it from a worker thread.
    pub fn stage_tile(&self, key: i64, room: &Darkroom, stage: &Stage, side: u32) -> Result<Image> {
        self.learn_subject(key, room, stage.masks())?;
        Ok(stage.tile(room, side, |adjustments| self.coarse_lut(adjustments, room.space()))?)
    }

    /// The photo without its edit. Blocks; call it from a worker thread.
    pub fn original(&self, key: i64) -> Result<Image> {
        self.file_picture(Source::Anywhere, &self.photo_source(key)?, ImageSize::Full)
    }

    pub fn originals(&self, key: i64) -> Result<Originals> {
        let photo = self.photo_source(key)?;
        let unedited = match photo.edits.picture() {
            Picture::File => false,
            Picture::Drawn => photo.rendering.is_some(),
            Picture::Turned(_) | Picture::Made(_) => true,
        };
        let map = photo.edits.in_file();
        Ok(Originals { unedited, untouched: photo.untouched.map(|(_, mime_type)| mime_type), map })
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
        self.inner.keep_media(&session, MediaKind::Original, &file, None, &bytes)?;
        Ok((bytes, mime_type))
    }

    /// The photo as it is shown.
    pub(crate) fn picture_of(&self, key: i64, size: ImageSize) -> Result<Rendition> {
        self.picture_from(Source::Anywhere, key, size)
    }

    /// The photo as it is shown, as far as the cache alone can give it, or what stands in for that.
    pub(crate) fn kept_picture_of(&self, key: i64, size: ImageSize) -> Result<Rendition> {
        match self.picture_from(Source::Cache, key, size) {
            Err(Error::NotKept) => {}
            picture => return picture,
        }
        let other = match size {
            ImageSize::Small | ImageSize::Regular => ImageSize::Full,
            ImageSize::Large | ImageSize::Full => ImageSize::Regular,
        };
        if self.hidden_asset(key).is_some() {
            return Err(Error::NotKept);
        }
        if let Some(file) = self.guest_file(key) {
            return self.kept_guest_picture(&file, size);
        }
        if let Some(seen) = self.inner.store.seen_asset(key)? {
            let Rendition { image, version, .. } = self.seen_picture(Source::Cache, &seen, other)?;
            return Ok(Rendition { image: bounded(image, longest_side(size))?, version, stands_in: true });
        }
        let photo = self.photo_source(key)?;
        // Light and colour as they are now are worth more than sharpness, and an older picture is better than a blur.
        let pictures = [Some(photo.edits.picture()), photo.edits.of_file(), Some(photo.edits.before())];
        for picture in pictures.iter().flatten() {
            for of in [size, other] {
                match self.drawn_from(Source::Cache, &photo, picture, of, size) {
                    Err(Error::NotKept) => {}
                    image => return Ok(Rendition { image: image?, version: photo.version, stands_in: true }),
                }
            }
        }
        Err(Error::NotKept)
    }

    fn picture_from(&self, source: Source, key: i64, size: ImageSize) -> Result<Rendition> {
        if let Some(hidden) = self.hidden_asset(key) {
            return match source {
                Source::Anywhere => self.hidden_picture(&hidden, size),
                Source::Cache => Err(Error::NotKept),
            };
        }
        if let Some(file) = self.guest_file(key) {
            return match source {
                Source::Anywhere => self.guest_picture(&file, size),
                Source::Cache => Err(Error::NotKept),
            };
        }
        if let Some(seen) = self.inner.store.seen_asset(key)? {
            return self.seen_picture(source, &seen, size);
        }
        let photo = self.photo_source(key)?;
        let picture = photo.edits.picture();
        let image = self.drawn_from(source, &photo, &picture, source_size(&picture, size), size)?;
        Ok(Rendition { image, version: photo.version, stands_in: false })
    }

    /// A picture of the photo in `size`, drawn from what the server made in the size `of`.
    pub(crate) fn drawn_from(
        &self,
        source: Source,
        photo: &PhotoSource,
        picture: &Picture,
        of: ImageSize,
        size: ImageSize,
    ) -> Result<Image> {
        // The server may have an edit by now that is not known here. Its picture must not pass for the file's.
        let unedited = photo.rendering.is_none() && !photo.is_trimmed;
        let drawn = || self.rendition(source, &photo.id, of, photo.drawn_version, unedited);
        let image = match picture {
            Picture::Drawn => drawn()?,
            Picture::Turned(quarters) => draw::turned(drawn()?, *quarters)?,
            Picture::File => self.file_picture(source, photo, of)?,
            Picture::Made(settings) => {
                let adjustments = settings.adjustments();
                let mut masks = settings.masks();
                masks.retain(|mask| !mask.adjustments.is_neutral());
                let subjects = self.subjects_in(source, photo, &masks)?;
                let colours = !masks.is_empty() || !adjustments.is_neutral();
                let wide = match of {
                    ImageSize::Large | ImageSize::Full if colours => self.kept_wide_picture(photo, of),
                    _ => None,
                };
                let (mut file, space) = match wide {
                    Some(picture) => (picture, Space::DisplayP3),
                    None => (self.file_picture(source, photo, of)?, Space::Srgb),
                };
                let light = match of {
                    ImageSize::Large | ImageSize::Full if colours && settings.base() == Base::Light => {
                        self.kept_light_of(photo)
                    }
                    _ => None,
                };
                if let Some(light) = light.filter(|_| self.has_look(&adjustments, source)) {
                    let scale = scale(&file, photo);
                    let room = Darkroom::scaled(file, scale, space).lit(Some(light));
                    for subject in &subjects {
                        subject.teach(&room);
                    }
                    let room = room.redone(&settings.retouching(), Amounts::from(&adjustments));
                    let whole = room.drawn_whole(&self.finest(source, &room, settings));
                    let cropped = draw::cropped(whole, &Settings::geometry_of(Some(settings)))?;
                    let mut picture = bounded(cropped, longest_side(size))?;
                    draw::finish(&mut picture, &adjustments);
                    return Ok(picture);
                }
                retouch(&mut file, &settings.retouching());
                if let Some(detail) = Detail::new(&Amounts::from(&adjustments), scale(&file, photo)) {
                    refine(&mut file, &detail);
                }
                // It depends on what is where in the whole photo. All else is quicker on what is left of it.
                let is_local = !Needs::of(&adjustments, &masks).nothing();
                if is_local {
                    self.develop(source, &mut file, settings, space, &subjects)?;
                }
                let cropped = draw::cropped(file, &Settings::geometry_of(Some(settings)))?;
                let mut picture = bounded(cropped, longest_side(size))?;
                if !is_local {
                    self.develop(source, &mut picture, settings, space, &[])?;
                }
                draw::finish(&mut picture, &adjustments);
                return Ok(picture);
            }
        };
        if of == size { Ok(image) } else { Ok(bounded(image, longest_side(size))?) }
    }

    /// A tiny blurred picture of the photo as it is shown.
    pub(crate) fn placeholder_of(&self, key: i64) -> Result<Option<Image>> {
        if let Some(hidden) = self.hidden_asset(key) {
            return Ok(hidden.asset.thumbhash.as_deref().and_then(media::placeholder));
        }
        if let Some(file) = self.guest_file(key) {
            return Ok(file.thumbhash.as_deref().and_then(media::placeholder));
        }
        if let Some(seen) = self.inner.store.seen_asset(key)? {
            return Ok(Self::seen_placeholder(&seen));
        }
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

    pub(crate) fn photo_source(&self, key: i64) -> Result<PhotoSource> {
        self.inner.store.photo_source(key)?.ok_or(Error::UnknownAsset)
    }

    fn file_picture(&self, source: Source, photo: &PhotoSource, size: ImageSize) -> Result<Image> {
        self.rendition(source, &photo.id, size, photo.file_version, !photo.is_trimmed)
    }

    /// A picture the server made.
    fn rendition(&self, source: Source, id: &str, size: ImageSize, version: u32, unedited: bool) -> Result<Image> {
        let (kind, server_size) = match size {
            ImageSize::Small | ImageSize::Regular => (MediaKind::Thumbnail, MediaSize::Thumbnail),
            ImageSize::Large | ImageSize::Full => (MediaKind::Preview, MediaSize::Preview),
        };
        let bytes = if let Some(bytes) = self.inner.media.read(kind, id, Some(version))? {
            bytes
        } else if source == Source::Cache {
            return Err(Error::NotKept);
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
            self.inner.keep_media(&session, kind, id, Some(version), &bytes)?;
            bytes
        };
        media::decode(&bytes, bound(size))
    }

    /// All that an edit makes of the photo of `room`, whose look is to be had.
    fn finest(&self, source: Source, room: &Darkroom, edit: &Settings) -> Development {
        let make = |adjustments: &Adjustments, steps| self.new_lut(adjustments, room.space(), steps, source);
        room.development(edit.base(), &edit.adjustments(), &edit.masks(), true, make)
    }

    fn has_look(&self, adjustments: &Adjustments, source: Source) -> bool {
        let table = adjustments.look.as_ref().and_then(|look| look.lut.as_ref());
        table.is_none_or(|sha256| self.look(sha256, source).is_ok())
    }

    /// Gives a picture in `space` the light and colour of an edit but no vignette and no grain, or leaves it as it is when
    /// a look for that cannot be had, and shows it in sRGB. With masks it has to be the whole photo.
    fn develop(
        &self,
        source: Source,
        picture: &mut Image,
        edit: &Settings,
        space: Space,
        subjects: &[FoundSubject],
    ) -> Result<()> {
        self.colour(source, picture, edit, space, subjects)?;
        draw::show(picture, space);
        Ok(())
    }

    fn colour(
        &self,
        source: Source,
        picture: &mut Image,
        edit: &Settings,
        space: Space,
        subjects: &[FoundSubject],
    ) -> Result<()> {
        let (adjustments, mut masks) = (edit.adjustments(), edit.masks());
        masks.retain(|mask| !mask.adjustments.is_neutral());
        if adjustments.is_neutral() && masks.is_empty() {
            return Ok(());
        }
        let full = (picture.width, picture.height);
        // Without the light behind the photo, as close to that as its picture comes.
        let lighting = Lighting::of(edit.base());
        let maps: Vec<_> =
            subjects.iter().map(|found| (&found.subject.map, Arc::new(found.in_picture(picture)))).collect();
        let coverages = masks.iter().map(|mask| {
            let subject = mask.subject().and_then(|subject| maps.iter().find(|(map, _)| **map == subject.map));
            Coverage::new(mask, full, subject.map(|(_, map)| map))
        });
        let coverages = coverages.collect::<std::result::Result<Vec<_>, _>>().map_err(|_| Error::SubjectNotKept)?;
        let layer = |(mask, coverage): (&Mask, Coverage)| {
            let left = lighting.left(&mask.adjustments.on(&adjustments));
            let lut = self.new_lut(&left, space, Lut::SIZE, source)?;
            Some(MaskLayer::new(mask, &adjustments, Arc::new(lut), Arc::new(coverage)))
        };
        if let Some(lut) = self.lut(&lighting.left(&adjustments), space, source)
            && let Some(layers) = masks.iter().zip(coverages).map(layer).collect::<Option<Vec<_>>>()
        {
            let maps = draw::OwnMaps::of(picture, Needs::of(&adjustments, &masks), space);
            let (adjustments, lut, masks) = (&adjustments, &lut, &layers);
            let recipe = Recipe { adjustments, space, lut, masks, maps: maps.maps(), light: None };
            draw::develop(picture, recipe);
            return Ok(());
        }
        // Without its look it would pass for a picture of the edit.
        let table = adjustments.look.as_ref().and_then(|look| look.lut.as_ref());
        match table.map(|sha256| self.look(sha256, source)) {
            Some(Err(FittingProblem::Offline)) => Err(Error::NotKept),
            _ => Ok(()),
        }
    }

    /// `None` when a look is unknown here or cannot be fetched.
    fn lut(&self, adjustments: &Adjustments, space: Space, source: Source) -> Option<Arc<Lut>> {
        if let Some(lut) = self.known_lut(adjustments, space) {
            return Some(lut);
        }
        let lut = Arc::new(self.new_lut(adjustments, space, Lut::SIZE, source)?);
        lock(&self.inner.developed).lut = Some((adjustments.clone(), space, Arc::clone(&lut)));
        Some(lut)
    }

    /// The table of the last picture, if it is the one for these.
    fn known_lut(&self, adjustments: &Adjustments, space: Space) -> Option<Arc<Lut>> {
        let developed = lock(&self.inner.developed);
        let (known, known_space, lut) = developed.lut.as_ref()?;
        ((known, *known_space) == (adjustments, space)).then(|| Arc::clone(lut))
    }

    fn new_lut(&self, adjustments: &Adjustments, space: Space, size: usize, source: Source) -> Option<Lut> {
        let look = match adjustments.look.as_ref().and_then(|look| look.lut.as_ref()) {
            Some(sha256) => Some(self.look(sha256, source).ok()?),
            None => None,
        };
        draw::lut(adjustments, look, space, size)
    }

    /// Fetches the table of an imported look, unless it is here.
    pub(crate) fn have_table(&self, sha256: &str) -> Result<()> {
        self.look(sha256, Source::Anywhere).map(drop).map_err(|problem| match problem {
            FittingProblem::Offline => Error::NotKept,
            _ => Error::Decode("the table of a look is missing".to_owned()),
        })
    }

    /// The table of an imported look, from memory or `source`.
    fn look(&self, sha256: &str, source: Source) -> std::result::Result<Arc<Cube>, FittingProblem> {
        let developed = lock(&self.inner.developed);
        if let Some((known, look)) = &developed.look
            && known == sha256
        {
            return Ok(Arc::clone(look));
        }
        if let Some((problem, since)) = developed.missing.get(sha256)
            && since.elapsed() < MISSING_FOR
        {
            return Err(*problem);
        }
        drop(developed);
        let found = self.fetch_look(sha256, source).map_err(|error| looks::problem_of(&error));
        let mut developed = lock(&self.inner.developed);
        match found {
            Ok(look) => {
                developed.missing.remove(sha256);
                developed.look = Some((sha256.to_owned(), Arc::clone(&look)));
                Ok(look)
            }
            Err(problem) => {
                if source == Source::Anywhere {
                    developed.missing.insert(sha256.to_owned(), (problem, Instant::now()));
                }
                Err(problem)
            }
        }
    }

    fn fetch_look(&self, sha256: &str, source: Source) -> Result<Arc<Cube>> {
        let read = |bytes: &[u8]| Cube::from_bytes(bytes).map(Arc::new);
        if let Some(look) = self.inner.media.read(MediaKind::Look, sha256, None)?.as_deref().and_then(read) {
            return Ok(look);
        }
        if source == Source::Cache {
            return Err(Error::NotKept);
        }
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let bytes = self.inner.noting(client, self.inner.runtime.block_on(client.look(sha256)))?;
        let look = read(&bytes).ok_or_else(|| Error::Decode("not the table of a look".to_owned()))?;
        self.inner.keep_media(&session, MediaKind::Look, sha256, None, &bytes)?;
        Ok(look)
    }

    fn edit(
        &self,
        keys: &[i64],
        next: impl Fn(Option<&Settings>, bool) -> (Option<Settings>, EditRequest),
    ) -> Result<Edited> {
        self.keep_decision(|| edited(&self.inner.store.enqueue_edits(keys, MAX_COMMAND_ASSETS, next)?))
    }
}

/// The size to draw a picture in `size` from: the large one where a small part of the small one has few pixels.
pub(crate) fn source_size(picture: &Picture, size: ImageSize) -> ImageSize {
    let shows_part = match picture {
        Picture::Made(settings) => {
            let geometry = Settings::geometry_of(Some(settings));
            geometry.crop != CropArea::WHOLE || geometry.straighten != 0.0
        }
        _ => false,
    };
    if shows_part { ImageSize::Full } else { size }
}

/// How many times as large as the file of its photo a picture of all of it is.
fn scale(picture: &Image, photo: &PhotoSource) -> f64 {
    photo.edits.file.map_or(1.0, |(width, _)| f64::from(picture.width) / f64::from(width))
}

pub(crate) fn edited(undo: &[EditUndo]) -> Result<Edited> {
    if undo.is_empty() {
        return Ok(Edited::default());
    }
    let changed =
        |EditUndo { before, after, .. }: &EditUndo| before.iter().zip(after).filter(|(b, a)| b.edit != a.edit).count();
    let count = undo.iter().map(changed).sum();
    let undo = serde_json::to_string(undo).map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    Ok(Edited { count, undo })
}

impl crate::Inner {
    /// Leaves nothing of an account that was signed out.
    pub(crate) fn forget_colours(&self) {
        *lock(&self.developed) = Developed::default();
        *lock(&self.copied) = None;
        *lock(&self.presets) = None;
    }
}

/// How long a look that could not be fetched counts as missing, so that moving a slider does not wait for the server
/// each time.
const MISSING_FOR: Duration = Duration::from_secs(30);

/// The size of a table while a slider moves.
const COARSE: usize = 33;

/// The most pixels a side has where the server's picture may have more.
pub(crate) fn bound(size: ImageSize) -> Option<u32> {
    match size {
        ImageSize::Small => Some(64),
        ImageSize::Large => Some(768),
        ImageSize::Regular | ImageSize::Full => None,
    }
}

/// The longest side of a picture made here in `size`, in pixels.
fn longest_side(size: ImageSize) -> Option<u32> {
    // As large as the server makes a thumbnail.
    if size == ImageSize::Regular { Some(512) } else { bound(size) }
}
