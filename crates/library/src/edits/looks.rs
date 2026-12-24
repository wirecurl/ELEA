//! Looks, presets and the correction, fitted to a photo here: by the same thumbnail and the same function as on the
//! server, so both find the same settings.

use std::borrow::Cow;
use std::sync::Arc;

use elea_color::{Picture, built_in_look_keys, with_style};
use elea_protocol::{
    Adjustments, CropArea, EditStyle, Look, PhotoEdit, PixelArea, PresetCreate, PresetNote, PresetNoteKind,
};
use image::imageops;
use serde_json::{Value, json};

use super::draft::Size;
use super::editor::whole;
use super::{Darkroom, Editor, draw};
use crate::media;
use crate::model::{Image, ImageSize};
use crate::{Backend, Error, ErrorKind, Event, Inner, Library, Result, elea, lock};

/// Something that can be laid on a photo.
#[derive(Debug, Clone, PartialEq)]
pub enum Offer {
    /// Light and colour are only corrected.
    Correction,
    /// A built-in look by its key.
    Look(String),
    Preset(Arc<Preset>),
}

/// A preset of the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
    pub adjustments: Adjustments,
    /// What it does not do as the file it was imported from says.
    pub notes: Vec<PresetNote>,
}

/// The presets of the user as the server last sent them.
#[derive(Debug, Default)]
pub(crate) struct Presets {
    known: Vec<Arc<Preset>>,
    /// How many have settings only a later version knows.
    later: usize,
}

/// Light and colour of a photo without a style, and the part of it that is shown. Styles are fitted to this.
#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    pub(super) own: Adjustments,
    pub(super) geometry: PhotoEdit,
    /// Of the file as displayed.
    pub(super) size: Size,
}

/// Why styles are not fitted to a photo, for now or at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FittingProblem {
    Offline,
    /// The server has no thumbnail of the photo yet.
    NotReady,
    Failed,
}

/// A photo as styles are fitted to it, and what the tiles that show them are drawn from.
#[derive(Debug)]
pub struct Sitting {
    ground: Ground,
    picture: std::result::Result<Picture, FittingProblem>,
    /// All of it without its edit, no larger than tiles need it.
    shown: Image,
    /// Of a tile.
    side: u32,
}

/// All of a style on a photo.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    /// Laid on exactly as it is where there is a problem. Then there is none of the correction, which is nothing but
    /// fitted, nor of an imported look without its table, which could not be shown.
    pub style: Option<EditStyle>,
    pub problem: Option<FittingProblem>,
}

impl Offer {
    /// Names it among all offers.
    #[must_use]
    pub fn id(&self) -> String {
        match self {
            Self::Correction => "auto".to_owned(),
            Self::Look(key) => format!("look:{key}"),
            Self::Preset(preset) => preset.id.clone(),
        }
    }

    fn adjustments(&self) -> Cow<'_, Adjustments> {
        match self {
            Self::Correction => Cow::Owned(Adjustments::default()),
            Self::Look(key) => {
                let look = Look { name: key.clone(), lut: None, strength: 100.0 };
                Cow::Owned(Adjustments { look: Some(look), ..Adjustments::default() })
            }
            Self::Preset(preset) => Cow::Borrowed(&preset.adjustments),
        }
    }

    /// What an edit keeps the name of.
    fn name(&self) -> Option<&str> {
        match self {
            Self::Preset(preset) => Some(&preset.name),
            Self::Correction | Self::Look(_) => None,
        }
    }

    /// Whether `style` is this one, as far as its settings tell.
    fn is_in(&self, style: &EditStyle) -> bool {
        let adjustments = self.adjustments();
        let table = |adjustments: &Adjustments| {
            let look = adjustments.look.as_ref().filter(|_| is_only_a_look(adjustments))?;
            look.lut.clone()
        };
        // The title of a table may have changed since.
        *adjustments == style.adjustments
            || table(&adjustments).is_some_and(|sha256| Some(sha256) == table(&style.adjustments))
    }
}

fn is_only_a_look(adjustments: &Adjustments) -> bool {
    adjustments.look.is_some() && Adjustments { look: None, ..adjustments.clone() }.is_neutral()
}

impl Presets {
    pub fn read(presets: &[Value]) -> Self {
        let known: Vec<_> = presets.iter().filter_map(preset).map(Arc::new).collect();
        Self { later: presets.len() - known.len(), known }
    }
}

/// `None` with settings only a later version knows: laid on without them it would be another preset.
fn preset(value: &Value) -> Option<Preset> {
    let id = value.get("id")?.as_str()?.to_owned();
    // The one reading of a preset that refuses what it does not know.
    let settings = json!({
        "name": value.get("name")?, "group": value.get("group"), "adjustments": value.get("adjustments")?,
    });
    let PresetCreate { name, group, adjustments } = serde_json::from_value(settings).ok()?;
    let note = |note: &Value| {
        serde_json::from_value(note.clone()).unwrap_or(PresetNote { kind: PresetNoteKind::Other, detail: None })
    };
    let notes = value.get("notes").and_then(Value::as_array).into_iter().flatten().map(note).collect();
    Some(Preset { id, name, group, adjustments, notes })
}

impl Library {
    /// The correction, the built-in looks in their order and the user's presets as the server last sent them.
    pub fn offers(&self) -> Result<Vec<Offer>> {
        let presets = self.presets()?;
        let looks = built_in_look_keys().iter().cloned().map(Offer::Look);
        Ok([Offer::Correction]
            .into_iter()
            .chain(looks)
            .chain(presets.known.iter().cloned().map(Offer::Preset))
            .collect())
    }

    /// How many presets are not among the offers, because only a later version knows all their settings.
    pub fn later_presets(&self) -> Result<usize> {
        Ok(self.presets()?.later)
    }

    /// Which of the offers a style is: none when it is one of a preset that was changed or deleted since.
    pub fn offer_of(&self, style: &EditStyle) -> Result<Option<String>> {
        let offers = self.offers()?;
        let mut alike = offers.iter().filter(|offer| offer.is_in(style)).peekable();
        let first = alike.peek().map(|offer| offer.id());
        Ok(alike.find(|offer| offer.name() == style.name.as_deref()).map(Offer::id).or(first))
    }

    /// Reads the presets again in the background; [`Event::PresetsChanged`] tells of new ones. An Elea server only.
    pub fn refresh_presets(&self) {
        let Some(session) = self.inner.live_session() else { return };
        let Backend::Elea(client) = session.backend else { return };
        let inner = Arc::clone(&self.inner);
        self.inner.runtime.spawn(async move {
            // Offline those of the last time stay.
            if let Ok(presets) = inner.noting(&client, client.presets().await) {
                let _ = session.stay.keep(|| inner.keep_presets(&presets));
            }
        });
    }

    /// Keeps light and colour of a photo as a preset, with its exposure and white balance only if `whole`: they are
    /// right for that one photo. Blocks; call it from a worker thread.
    pub fn create_preset(&self, settings: &Adjustments, name: &str, group: Option<&str>, whole: bool) -> Result<()> {
        let adjustments = if whole { settings.clone() } else { without_exposure(settings) };
        let preset = PresetCreate {
            name: name.trim().to_owned(),
            group: group.map(|group| group.trim().to_owned()),
            adjustments,
        };
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let presets = self.inner.runtime.block_on(async {
            client.create_preset(&preset).await?;
            // Made, whatever comes of this.
            Ok::<_, elea::Error>(client.presets().await.ok())
        });
        if let Some(presets) = self.inner.noting(client, presets)? {
            session.stay.keep(|| self.inner.keep_presets(&presets)).transpose()?;
        }
        Ok(())
    }

    /// The photo with `key` as styles are fitted to it, for tiles of `side` pixels. `room` is that of the photo. Blocks;
    /// call it from a worker thread.
    #[must_use]
    pub fn sitting(&self, key: i64, ground: &Ground, room: &Darkroom, side: u32) -> Sitting {
        let picture = self
            .photo_source(key)
            .and_then(|photo| self.file_picture(&photo, ImageSize::Regular))
            .map(|thumbnail| judged(&thumbnail, ground))
            .map_err(|error| problem_of(&error));
        let side = side.max(1);
        Sitting { ground: ground.clone(), picture, shown: room.for_squares(&ground.geometry, side), side }
    }

    /// All of an offer on the photo; `None` when there is no such offer any more. Blocks; call it from a worker thread.
    pub fn fitting(&self, sitting: &Sitting, id: &str) -> Result<Option<Fitting>> {
        let Some(offer) = self.offers()?.into_iter().find(|offer| offer.id() == id) else { return Ok(None) };
        let (own, style) = (&sitting.ground.own, offer.adjustments().into_owned());
        let name = offer.name().map(str::to_owned);
        // The correction judges the photo as it is with its own look.
        let look = if style.is_neutral() { &own.look } else { &style.look };
        let table = match look.as_ref().and_then(|look| look.lut.as_ref()).map(|sha256| self.look(sha256)) {
            Some(Err(problem)) => return Ok(Some(Fitting { style: None, problem: Some(problem) })),
            Some(Ok(table)) => Some(table),
            None => None,
        };
        let found =
            sitting.picture.as_ref().map_err(|problem| *problem).and_then(|picture| {
                with_style(picture, own, &style, table.as_ref()).map_err(|_| FittingProblem::Failed)
            });
        Ok(Some(match found {
            Ok(fitted) => Fitting {
                style: Some(EditStyle {
                    adjustments: style,
                    name,
                    exact: false,
                    strength: 100.0,
                    own: own.clone(),
                    fitted,
                }),
                problem: None,
            },
            Err(problem) => Fitting {
                style: (offer != Offer::Correction).then(|| EditStyle::exactly(style, name, own.clone())),
                problem: Some(problem),
            },
        }))
    }

    /// The middle of what is shown of a photo as a square, with all of `style` or without any. `room` is that of the
    /// photo. Blocks; call it from a worker thread.
    pub fn tile(&self, room: &Darkroom, sitting: &Sitting, style: Option<&EditStyle>) -> Result<Image> {
        let Sitting { ground, shown, side, .. } = sitting;
        let adjustments = style.map_or(&ground.own, |style| &style.fitted);
        self.square(room, shown.clone(), &ground.geometry, adjustments, *side)
    }

    /// The middle of what `geometry` shows of `picture`, which is all of the photo in any size.
    pub(super) fn square(
        &self,
        room: &Darkroom,
        picture: Image,
        geometry: &PhotoEdit,
        adjustments: &Adjustments,
        side: u32,
    ) -> Result<Image> {
        let development = self.development(adjustments, false);
        let shown = media::raster(draw::cropped(room.developed(picture, &development), geometry)?)?;
        let edge = shown.width().min(shown.height());
        let (left, top) = ((shown.width() - edge) / 2, (shown.height() - edge) / 2);
        let square = imageops::crop_imm(&shown, left, top, edge, edge).to_image();
        Ok(draw::image(imageops::thumbnail(&square, side, side)))
    }

    fn presets(&self) -> Result<Arc<Presets>> {
        let mut held = lock(&self.inner.presets);
        if let Some(presets) = &*held {
            return Ok(Arc::clone(presets));
        }
        let presets = Arc::new(Presets::read(&self.inner.store.presets()?));
        *held = Some(Arc::clone(&presets));
        Ok(presets)
    }
}

impl Inner {
    /// Keeps the presets the server sent for when it is out of reach.
    pub(crate) fn keep_presets(&self, presets: &[Value]) -> Result<()> {
        if self.store.set_presets(presets)? {
            *lock(&self.presets) = None;
            self.events.send(Event::PresetsChanged);
        }
        Ok(())
    }
}

impl Editor {
    /// Whether light and colour are more than exposure and white balance, so that a preset of them may leave those out.
    #[must_use]
    pub fn has_more_than_exposure(&self) -> bool {
        !without_exposure(self.adjustments()).is_neutral()
    }
}

fn without_exposure(adjustments: &Adjustments) -> Adjustments {
    Adjustments { exposure: 0.0, temperature: 0.0, tint: 0.0, ..adjustments.clone() }
}

/// The colours of what the edit shows of a thumbnail.
fn judged(thumbnail: &Image, ground: &Ground) -> Picture {
    let Ground { geometry, size, .. } = ground;
    let part = geometry.part_at(CropArea::WHOLE, whole(size.width), whole(size.height));
    let PixelArea { left, top, width, height } = part.pixels_of(thumbnail.width, thumbnail.height);
    let place = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
    let row = place(thumbnail.width);
    let colors: Vec<u8> = thumbnail
        .pixels
        .as_chunks::<4>()
        .0
        .chunks(row.max(1))
        .skip(place(top))
        .take(place(height))
        .flat_map(|pixels| pixels.iter().skip(place(left)).take(place(width)))
        .flat_map(|[red, green, blue, _]| [*red, *green, *blue])
        .collect();
    Picture::new(&colors, place(width))
}

pub(super) fn problem_of(error: &Error) -> FittingProblem {
    match error {
        Error::Elea(error) if error.code() == Some(elea::code::NOT_READY) => FittingProblem::NotReady,
        // Until the user signs in again. The app tells them of that elsewhere.
        Error::SignedOut => FittingProblem::Offline,
        _ if matches!(error.kind(), ErrorKind::Offline | ErrorKind::Tls | ErrorKind::SignedOut) => {
            FittingProblem::Offline
        }
        _ => FittingProblem::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elea::testing::{MemorySecrets, open, paths};

    const SWAP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn saved(id: &str, name: &str, adjustments: &Value) -> Value {
        json!({ "id": id, "name": name, "group": null, "adjustments": adjustments, "notes": [], "createdAt": "later" })
    }

    fn style(name: Option<&str>, adjustments: Adjustments) -> EditStyle {
        EditStyle::exactly(adjustments, name.map(str::to_owned), Adjustments::default())
    }

    fn table(name: &str) -> Adjustments {
        let look = Look { name: name.to_owned(), lut: Some(SWAP.to_owned()), strength: 100.0 };
        Adjustments { look: Some(look), ..Adjustments::default() }
    }

    #[test]
    fn a_preset_only_a_later_version_knows_is_counted_and_not_offered() {
        let presets = [
            saved("1", "Warm", &json!({ "temperature": 10.0 })),
            saved("2", "Grainy", &json!({ "grain": 10.0 })),
            json!({ "id": "3", "name": "Bare" }),
            json!({
                "id": "4", "name": "Film", "group": "Old", "adjustments": {}, "added": true,
                "notes": [{ "kind": "grain", "detail": null }, { "kind": "smell", "detail": "faint" }],
            }),
        ];
        let read = Presets::read(&presets);
        assert_eq!(read.later, 2);
        let names: Vec<_> = read.known.iter().map(|preset| (preset.name.as_str(), preset.group.as_deref())).collect();
        assert_eq!(names, [("Warm", None), ("Film", Some("Old"))]);
        assert_eq!(read.known[0].adjustments, Adjustments { temperature: 10.0, ..Adjustments::default() });
        assert_eq!(read.known[1].notes.last().map(|note| note.kind), Some(PresetNoteKind::Other));
    }

    #[test]
    fn presets_come_after_the_correction_and_the_looks_and_outlive_a_restart() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (paths, secrets) = (paths(&directory), MemorySecrets::default());
        let (library, events) = open(&paths, &secrets);
        assert_eq!(library.offers().expect("offers").len(), 1 + built_in_look_keys().len());
        let presets = [saved("b", "B", &json!({ "contrast": 5.0 })), saved("a", "A", &json!({ "grain": 1.0 }))];
        library.inner.keep_presets(&presets).expect("keep");
        assert!(matches!(events.try_recv(), Ok(Event::PresetsChanged)));
        library.inner.keep_presets(&presets).expect("keep");
        assert!(events.try_recv().is_err(), "nothing changed");
        drop(library);

        let (library, _events) = open(&paths, &secrets);
        let ids: Vec<_> = library.offers().expect("offers").iter().map(Offer::id).collect();
        assert_eq!((ids[0].as_str(), ids.last().map(String::as_str)), ("auto", Some("b")));
        assert_eq!(ids[1], format!("look:{}", built_in_look_keys()[0]));
        assert_eq!(library.later_presets().expect("presets"), 1);
        library.inner.store.clear().expect("clear");
        library.inner.forget_colours();
        assert_eq!(library.offers().expect("offers").len(), 1 + built_in_look_keys().len());
    }

    #[test]
    fn a_style_is_found_among_the_offers() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
        let contrast = Adjustments { contrast: 10.0, ..Adjustments::default() };
        let both = json!({ "contrast": 10.0 });
        let imported = serde_json::to_value(table("Renamed")).expect("json");
        let presets = [saved("1", "One", &both), saved("2", "Two", &both), saved("3", "Swap", &imported)];
        library.inner.keep_presets(&presets).expect("keep");
        let id = |style: &EditStyle| library.offer_of(style).expect("offers");
        assert_eq!(id(&style(Some("Two"), contrast.clone())).as_deref(), Some("2"));
        assert_eq!(id(&style(Some("Gone"), contrast.clone())).as_deref(), Some("1"));
        assert_eq!(id(&style(Some("Swap"), table("Swap"))).as_deref(), Some("3"));
        assert_eq!(id(&style(Some("One"), Adjustments { contrast: 11.0, ..contrast })), None);
        let key = &built_in_look_keys()[0];
        let look = Offer::Look(key.clone());
        assert_eq!(id(&style(None, look.adjustments().into_owned())), Some(look.id()));
        assert_eq!(id(&style(None, Adjustments::default())).as_deref(), Some("auto"));
    }

    #[test]
    fn a_table_with_more_beside_it_is_another_style_than_the_table() {
        let more = Adjustments { contrast: 3.0, ..table("Swap") };
        let preset = |adjustments| {
            let (id, name) = ("1".to_owned(), "Swap".to_owned());
            Offer::Preset(Arc::new(Preset { id, name, group: None, adjustments, notes: Vec::new() }))
        };
        assert!(!preset(table("Swap")).is_in(&style(None, more.clone())));
        assert!(!preset(more).is_in(&style(None, table("Swap"))));
    }

    #[test]
    fn without_the_photo_a_look_is_laid_on_as_it_is_and_there_is_no_correction() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
        let imported = serde_json::to_value(table("Swap")).expect("json");
        library.inner.keep_presets(&[saved("1", "Swap", &imported)]).expect("keep");
        let own = Adjustments { exposure: 0.5, ..Adjustments::default() };
        let ground = Editor::new((400, 300), None, false).ground();
        let shown = Image { width: 1, height: 1, pixels: vec![0, 0, 0, 255] };
        let ground = Ground { own: own.clone(), ..ground };
        let sitting = Sitting { ground, picture: Err(FittingProblem::NotReady), shown, side: 1 };
        let fitting = |id: &str| library.fitting(&sitting, id).expect("offers");
        let look = Offer::Look(built_in_look_keys()[0].clone());
        assert_eq!(
            fitting(&look.id()),
            Some(Fitting {
                style: Some(EditStyle::exactly(look.adjustments().into_owned(), None, own)),
                problem: Some(FittingProblem::NotReady),
            })
        );
        assert_eq!(fitting("auto"), Some(Fitting { style: None, problem: Some(FittingProblem::NotReady) }));
        // Its table is nowhere to be had.
        assert_eq!(fitting("1"), Some(Fitting { style: None, problem: Some(FittingProblem::Offline) }));
        assert_eq!(fitting("2"), None);
    }

    #[test]
    fn a_photo_is_judged_by_what_the_edit_shows() {
        let red = [200, 40, 40, 255];
        let pixels = (0..4).flat_map(|y| (0..8).map(move |x| if x < 4 && y < 2 { red } else { [0, 0, 0, 255] }));
        let thumbnail = Image { width: 8, height: 4, pixels: pixels.flatten().collect() };
        let mut ground = Editor::new((800, 400), None, false).ground();
        ground.geometry.crop = CropArea { left: 0.0, top: 0.0, width: 0.5, height: 0.5 };
        let only_red = Picture::new(&[200, 40, 40].repeat(8), 4);
        assert_eq!(format!("{:?}", judged(&thumbnail, &ground)), format!("{only_red:?}"));
        // Turned to the right, the same corner is at the top right.
        ground.geometry.quarter_turns = 1;
        ground.geometry.crop = CropArea { left: 0.5, ..ground.geometry.crop };
        assert_eq!(format!("{:?}", judged(&thumbnail, &ground)), format!("{only_red:?}"));
    }

    #[test]
    fn a_tile_is_the_middle_of_what_is_shown_with_the_style() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
        let pixels = (0..300).flat_map(|_| {
            (0..400).flat_map(|x| if (100..300).contains(&x) { [90, 90, 90, 255] } else { [0, 0, 0, 255] })
        });
        let room = Darkroom::new(Image { width: 400, height: 300, pixels: pixels.collect() });
        let editor = Editor::new((4000, 3000), None, false);
        // There is no such photo here, which is enough for tiles.
        let sitting = library.sitting(1, &editor.ground(), &room, 60);
        assert_eq!((sitting.shown.width, sitting.shown.height), (80, 60));
        let tile = library.tile(&room, &sitting, None).expect("a tile");
        assert_eq!((tile.width, tile.height), (60, 60));
        assert_eq!((&tile.pixels[..4], &tile.pixels[120..124]), (&[0, 0, 0, 255][..], &[90, 90, 90, 255][..]));
        let brighter = style(None, Adjustments { exposure: 1.0, ..Adjustments::default() });
        let tile = library.tile(&room, &sitting, Some(&brighter)).expect("a tile");
        assert!(tile.pixels[120] > 110, "{}", tile.pixels[120]);
    }

    #[test]
    fn a_tile_of_a_small_part_is_as_sharp_as_the_photo() {
        let picture = Image { width: 400, height: 300, pixels: vec![255; 400 * 300 * 4] };
        let room = Darkroom::new(picture);
        let mut geometry = PhotoEdit { quarter_turns: 1, ..PhotoEdit::none() };
        // 75 by 100 pixels of the turned picture.
        geometry.crop = CropArea { left: 0.5, top: 0.5, width: 0.25, height: 0.25 };
        assert_eq!(room.for_squares(&geometry, 60).width, 320);
        assert_eq!(room.for_squares(&geometry, 90).width, 400);
    }
}
