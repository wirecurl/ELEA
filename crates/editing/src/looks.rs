//! Looks, presets and the correction, fitted to a photo here: by the same thumbnail and the same function as on the
//! server, so both find the same settings.

use std::borrow::Cow;
use std::sync::Arc;

use elea_color::{Base, Cube, Picture, built_in_look_keys, with_style};
use elea_protocol::{
    Adjustments, EditStyle, Exposing, Look, PhotoEdit, PixelArea, PresetCreate, PresetNote, PresetNoteKind,
};
use serde_json::{Value, json};

use crate::colour::{Colour, exactly};
use crate::draft::Size;
use crate::editor::whole;
use crate::{Darkroom, Development, Editor, Image, Settings, SizeMismatch};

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
pub struct Presets {
    known: Vec<Arc<Preset>>,
    /// How many have settings only a later version knows.
    later: usize,
}

/// Light and colour of a photo without a style, and the part of it that is shown. Styles are fitted to this.
#[derive(Debug, Clone, PartialEq)]
pub struct Ground {
    pub(crate) own: Adjustments,
    /// What those start from, with a style as well.
    pub(crate) base: Base,
    pub(crate) geometry: PhotoEdit,
    /// Of the file as displayed.
    pub(crate) size: Size,
    /// How an exposure that comes with a style changes light.
    pub(crate) exposing: Exposing,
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
    #[must_use]
    pub fn read(presets: &[Value]) -> Self {
        let known: Vec<_> = presets.iter().filter_map(preset).map(Arc::new).collect();
        Self { later: presets.len() - known.len(), known }
    }

    /// How many have settings only a later version knows.
    #[must_use]
    pub fn later(&self) -> usize {
        self.later
    }

    /// The correction, the built-in looks in their order and the presets.
    #[must_use]
    pub fn offers(&self) -> Vec<Offer> {
        let looks = built_in_look_keys().iter().cloned().map(Offer::Look);
        [Offer::Correction].into_iter().chain(looks).chain(self.known.iter().cloned().map(Offer::Preset)).collect()
    }

    /// Which of the offers a style is: none when it is one of a preset that was changed or deleted since.
    #[must_use]
    pub fn offer_of(&self, style: &EditStyle) -> Option<String> {
        let offers = self.offers();
        let mut alike = offers.iter().filter(|offer| offer.is_in(style)).peekable();
        let first = alike.peek().map(|offer| offer.id());
        alike.find(|offer| offer.name() == style.name.as_deref()).map(Offer::id).or(first)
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

impl Ground {
    /// What styles are laid on of a photo in `colour` that shows `geometry` of its file, which is of `size` as displayed.
    /// `exposing` tells how a further exposure than that of its own changes its light.
    #[must_use]
    pub fn new(colour: &Colour, exposing: Exposing, geometry: PhotoEdit, (width, height): (u32, u32)) -> Self {
        let size = Size { width: f64::from(width), height: f64::from(height) };
        Self { own: colour.own(), base: colour.base, geometry, size, exposing }
    }

    /// Of a photo of `size` pixels as displayed that shows `edit`. `newest` is what
    /// [`newest_process`](elea_protocol::newest_process) gives.
    #[must_use]
    pub fn of(edit: Option<&Settings>, size: (u32, u32), newest: Option<u8>) -> Self {
        let colour = Colour::of(edit).with_style(None);
        let exposing = colour.exposing(&edit.map(Settings::masks).unwrap_or_default(), newest);
        Self::new(&colour, exposing, Settings::geometry_of(edit), size)
    }

    /// Light and colour of the photo without a style.
    #[must_use]
    pub fn own(&self) -> &Adjustments {
        &self.own
    }

    /// The SHA-256 of the imported look whose table is needed to fit `style`. The correction judges the photo as it is
    /// with its own look.
    #[must_use]
    pub fn table_for<'a>(&'a self, style: &'a Adjustments) -> Option<&'a str> {
        let look = if style.is_neutral() { &self.own.look } else { &style.look };
        look.as_ref()?.lut.as_deref()
    }

    /// `style` on this photo, as strong as it is: unchanged when it is exact, else fitted to what the edit shows of the
    /// `thumbnail`. `None` without what that takes, the thumbnail and the table of [`Self::table_for`].
    #[must_use]
    pub fn laid(&self, style: EditStyle, thumbnail: Option<&Image>, table: Option<&Arc<Cube>>) -> Option<EditStyle> {
        let EditStyle { adjustments, name, exact, strength, .. } = style;
        let own = self.own.clone();
        if exact {
            return Some(EditStyle { strength, ..exactly(self.base, adjustments, name, own) });
        }
        let fitted = with_style(&judged(thumbnail?, self), &own, &adjustments, table, self.exposing).ok()?;
        Some(EditStyle { adjustments, name, exact, strength, own, fitted })
    }
}

impl Sitting {
    /// A photo with its thumbnail or why there is none, for tiles of `side` pixels. `room` is that of the photo.
    #[must_use]
    pub fn new(ground: &Ground, thumbnail: Result<&Image, FittingProblem>, room: &Darkroom, side: u32) -> Self {
        let side = side.max(1);
        let picture = thumbnail.map(|thumbnail| judged(thumbnail, ground));
        Self {
            ground: ground.clone(),
            picture,
            shown: room.for_squares(&ground.geometry, room.retouching(), side),
            side,
        }
    }

    /// All of an offer on the photo. `table` gives that of an imported look by its SHA-256.
    pub fn fitting(&self, offer: &Offer, table: impl FnOnce(&str) -> Result<Arc<Cube>, FittingProblem>) -> Fitting {
        let (own, style) = (&self.ground.own, offer.adjustments().into_owned());
        let name = offer.name().map(str::to_owned);
        let table = match self.ground.table_for(&style).map(table) {
            Some(Err(problem)) => return Fitting { style: None, problem: Some(problem) },
            Some(Ok(table)) => Some(table),
            None => None,
        };
        let found = self.picture.as_ref().map_err(|problem| *problem).and_then(|picture| {
            with_style(picture, own, &style, table.as_ref(), self.ground.exposing).map_err(|_| FittingProblem::Failed)
        });
        match found {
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
                style: (*offer != Offer::Correction).then(|| exactly(self.ground.base, style, name, own.clone())),
                problem: Some(problem),
            },
        }
    }

    /// As [`Self::fitting`], for a photo that only stands for others, each of which is fitted on its own: where this one
    /// cannot be, it shows the style as it is, but that is not to be laid on the others so.
    pub fn example(&self, offer: &Offer, table: impl FnOnce(&str) -> Result<Arc<Cube>, FittingProblem>) -> Fitting {
        let Fitting { style, problem } = self.fitting(offer, table);
        let unfitted = || EditStyle::exactly(Adjustments::default(), None, self.ground.own.clone());
        let style = style.or_else(|| (*offer == Offer::Correction).then(unfitted));
        Fitting { style: style.map(|style| EditStyle { exact: false, ..style }), problem }
    }

    /// The middle of what is shown of the photo as a square, with all of `style` or without any. `room` is that of the
    /// photo.
    pub fn tile(
        &self,
        room: &Darkroom,
        style: Option<&EditStyle>,
        development: impl FnOnce(&Adjustments) -> Development,
    ) -> Result<Image, SizeMismatch> {
        // Without the light behind it, as for something as small nobody has to wait for that.
        let shown = self.ground.base.acting(style.map_or(&self.ground.own, |style| &style.fitted));
        let development = development(&shown);
        room.square(self.shown.clone(), &self.ground.geometry, &development, self.side)
    }
}

impl Editor {
    /// Whether light and colour are more than exposure and white balance, so that a preset of them may leave those out.
    #[must_use]
    pub fn has_more_than_exposure(&self) -> bool {
        !without_exposure(self.adjustments()).is_neutral()
    }
}

/// Without what is right for one photo only.
#[must_use]
pub fn without_exposure(adjustments: &Adjustments) -> Adjustments {
    Adjustments { exposure: 0.0, process: None, temperature: 0.0, tint: 0.0, ..adjustments.clone() }
}

/// The colours of what the edit shows of a thumbnail.
fn judged(thumbnail: &Image, ground: &Ground) -> Picture {
    let Ground { base, geometry, size, .. } = ground;
    let part = geometry.seen(whole(size.width), whole(size.height));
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
    let picture = Picture::new(&colors, place(width));
    if *base == Base::Light { picture.with_light() } else { picture }
}

#[cfg(test)]
mod tests {
    use elea_color::Space;
    use elea_protocol::CropArea;

    use super::*;
    use crate::Lighting;
    use crate::draw;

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
            saved("2", "Glowing", &json!({ "halation": 10.0 })),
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
    fn presets_come_after_the_correction_and_the_looks() {
        let presets = [saved("b", "B", &json!({ "contrast": 5.0 })), saved("a", "A", &json!({ "halation": 1.0 }))];
        let ids: Vec<_> = Presets::read(&presets).offers().iter().map(Offer::id).collect();
        assert_eq!(ids.len(), 2 + built_in_look_keys().len());
        assert_eq!((ids[0].as_str(), ids.last().map(String::as_str)), ("auto", Some("b")));
        assert_eq!(ids[1], format!("look:{}", built_in_look_keys()[0]));
    }

    #[test]
    fn a_style_is_found_among_the_offers() {
        let contrast = Adjustments { contrast: 10.0, ..Adjustments::default() };
        let both = json!({ "contrast": 10.0 });
        let imported = serde_json::to_value(table("Renamed")).expect("json");
        let presets = [saved("1", "One", &both), saved("2", "Two", &both), saved("3", "Swap", &imported)];
        let presets = Presets::read(&presets);
        let id = |style: &EditStyle| presets.offer_of(style);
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
        let own = Adjustments { exposure: 0.5, ..Adjustments::default() };
        let ground = Editor::new((400, 300), None, false).ground();
        let shown = Image { width: 1, height: 1, pixels: vec![0, 0, 0, 255] };
        let ground = Ground { own: own.clone(), ..ground };
        let sitting = Sitting { ground, picture: Err(FittingProblem::NotReady), shown, side: 1 };
        let fitting = |offer: &Offer| sitting.fitting(offer, |_| Err(FittingProblem::Offline));
        let look = Offer::Look(built_in_look_keys()[0].clone());
        assert_eq!(
            fitting(&look),
            Fitting {
                style: Some(EditStyle::exactly(look.adjustments().into_owned(), None, own)),
                problem: Some(FittingProblem::NotReady),
            }
        );
        assert_eq!(fitting(&Offer::Correction), Fitting { style: None, problem: Some(FittingProblem::NotReady) });
        // Others may be fitted all the same, so for them every style can be chosen here, and none becomes exact.
        let example = |offer: &Offer| sitting.example(offer, |_| Err(FittingProblem::Offline));
        for offer in [&look, &Offer::Correction] {
            let Fitting { style: Some(style), problem: Some(FittingProblem::NotReady) } = example(offer) else {
                panic!("{offer:?} can be chosen")
            };
            assert_eq!((style.adjustments, style.exact), (offer.adjustments().into_owned(), false));
        }
        let mut editor = Editor::new((400, 300), None, false);
        editor.lay(example(&Offer::Correction).style.expect("the correction"), 30.0);
        let kept = editor.style().expect("is kept though it changes nothing here");
        assert_eq!((kept.strength, kept.adjustments.is_neutral()), (30.0, true));
        // Its table is nowhere to be had.
        let imported = serde_json::to_value(table("Swap")).expect("json");
        let offers = Presets::read(&[saved("1", "Swap", &imported)]).offers();
        let without = Fitting { style: None, problem: Some(FittingProblem::Offline) };
        assert_eq!(offers.last().map(fitting), Some(without.clone()));
        assert_eq!(offers.last().map(example), Some(without));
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
    fn a_style_is_fitted_without_an_editor_as_with_one_and_keeps_turn_crop_and_own_light() {
        let pixels = (0..48_u8).flat_map(|y| (0..64_u8).flat_map(move |x| [x * 2 + 20, y * 3 + 10, x + y, 255]));
        let thumbnail = Image { width: 64, height: 48, pixels: pixels.collect() };
        let before = Settings::of(json!({
            "mirrored": true, "quarterTurns": 1, "straighten": 2.5,
            "crop": { "left": 0.1, "top": 0.2, "width": 0.5, "height": 0.6 },
            "adjustments": { "exposure": 0.4, "haze": 3 },
        }));
        let size = (4000, 3000);
        let (ground, editor) = (Ground::of(before.as_ref(), size, None), Editor::new(size, before.clone(), false));
        assert_eq!(ground.own(), &editor.ground().own);
        let room = Darkroom::new(thumbnail.clone());
        let sitting = Sitting::new(&editor.ground(), Ok(&thumbnail), &room, 8);
        for offer in [Offer::Correction, Offer::Look(built_in_look_keys()[0].clone())] {
            let there = sitting.fitting(&offer, |_| Err(FittingProblem::Failed)).style.expect("a style");
            let half = EditStyle { strength: 50.0, ..there.clone() };
            // As it comes from another photo.
            let chosen = EditStyle { own: Adjustments::default(), fitted: Adjustments::default(), ..half.clone() };
            assert_eq!(ground.laid(chosen.clone(), Some(&thumbnail), None), Some(half.clone()), "{offer:?}");
            assert_eq!(ground.laid(chosen.clone(), None, None), None);
            let exact = ground.laid(EditStyle { exact: true, ..chosen }, None, None).expect("takes no thumbnail");
            let as_it_is = EditStyle::exactly(half.adjustments.clone(), half.name.clone(), ground.own().clone());
            assert_eq!(exact, EditStyle { strength: 50.0, ..as_it_is });
            let after = Settings::styled(before.as_ref(), half);
            let after = after.expect("an edit");
            let (now, then) = (json!(after), json!(before));
            for kept in ["mirrored", "quarterTurns", "straighten", "crop"] {
                assert_eq!(now[kept], then[kept], "{kept}");
            }
            assert_eq!(now["adjustments"]["haze"], 3, "of a later version");
            assert_eq!(after.adjustments(), there.own.towards(&there.fitted, 50.0));
            // Another style takes its place and is laid on the same light.
            assert_eq!(Ground::of(Some(&after), size, None).own(), ground.own());
        }
        let imported = EditStyle { exact: false, ..style(None, table("Swap")) };
        assert_eq!(ground.laid(imported, Some(&thumbnail), None), None);
        assert_eq!(ground.table_for(&table("Swap")), Some(SWAP));
        assert_eq!(ground.table_for(&Adjustments::default()), None);
        let with_look = Ground { own: table("Swap"), ..ground };
        assert_eq!(with_look.table_for(&Adjustments::default()), Some(SWAP));
    }

    #[test]
    fn a_style_on_the_light_does_what_it_does_on_the_picture() {
        let pixels = (0..48_u8).flat_map(|y| (0..64_u8).flat_map(move |x| [x * 2 + 90, y * 3 + 60, x + y, 255]));
        let thumbnail = Image { width: 64, height: 48, pixels: pixels.collect() };
        let ground = |base| {
            let colour = Colour::default().starting_from(base);
            Ground::new(&colour, Exposing::First(None), PhotoEdit::none(), (4000, 3000))
        };
        let warm = Adjustments { temperature: 90.0, ..Adjustments::default() };
        for exact in [true, false] {
            let laid = [Base::Picture, Base::Light].map(|base| {
                let style = EditStyle { exact, ..style(None, warm.clone()) };
                let fitted = ground(base).laid(style, Some(&thumbnail), None).expect("a style").fitted;
                (fitted.temperature, base.acting(&fitted).temperature)
            });
            let [(picture, _), (light, acting)] = laid;
            // What is fitted is in whole steps.
            assert!(light < picture - 5.0 && (acting - picture).abs() < 2.0, "{exact}: {laid:?}");
        }
        let room = Darkroom::new(thumbnail.clone());
        let acting = |base| {
            let sitting = Sitting::new(&ground(base), Err(FittingProblem::NotReady), &room, 8);
            let Fitting { style, .. } =
                sitting.fitting(&Offer::Preset(Arc::new(warm_preset(&warm))), |_| unreachable!());
            let mut shown = None;
            let develop = |settings: &Adjustments| {
                shown = Some(settings.temperature);
                Development::new(settings, Lighting::default(), |all| {
                    draw::lut(all, None, Space::Srgb, 17).map(Arc::new)
                })
            };
            sitting.tile(&room, style.as_ref(), develop).expect("a tile");
            shown.expect("it was drawn")
        };
        assert!([Base::Light, Base::Picture].into_iter().all(|base| (acting(base) - 90.0).abs() < 1e-9));
    }

    fn warm_preset(adjustments: &Adjustments) -> Preset {
        let (id, name) = ("1".to_owned(), "Warm".to_owned());
        Preset { id, name, group: None, adjustments: adjustments.clone(), notes: Vec::new() }
    }

    #[test]
    fn a_tile_is_the_middle_of_what_is_shown_with_the_style() {
        let develop = |adjustments: &Adjustments| {
            Development::new(adjustments, Lighting::default(), |all| {
                draw::lut(all, None, Space::Srgb, 33).map(Arc::new)
            })
        };
        let pixels = (0..300).flat_map(|_| {
            (0..400).flat_map(|x| if (100..300).contains(&x) { [90, 90, 90, 255] } else { [0, 0, 0, 255] })
        });
        let room = Darkroom::new(Image { width: 400, height: 300, pixels: pixels.collect() });
        let editor = Editor::new((4000, 3000), None, false);
        // Without a thumbnail, which tiles do not need.
        let sitting = Sitting::new(&editor.ground(), Err(FittingProblem::NotReady), &room, 60);
        assert_eq!((sitting.shown.width, sitting.shown.height), (80, 60));
        let tile = sitting.tile(&room, None, develop).expect("a tile");
        assert_eq!((tile.width, tile.height), (60, 60));
        assert_eq!((&tile.pixels[..4], &tile.pixels[120..124]), (&[0, 0, 0, 255][..], &[90, 90, 90, 255][..]));
        let brighter = style(None, Adjustments { exposure: 1.0, ..Adjustments::default() });
        let tile = sitting.tile(&room, Some(&brighter), develop).expect("a tile");
        assert!(tile.pixels[120] > 110, "{}", tile.pixels[120]);
    }

    #[test]
    fn a_tile_of_a_small_part_is_as_sharp_as_the_photo() {
        let picture = Image { width: 400, height: 300, pixels: vec![255; 400 * 300 * 4] };
        let room = Darkroom::new(picture);
        let mut geometry = PhotoEdit { quarter_turns: 1, ..PhotoEdit::none() };
        // 75 by 100 pixels of the turned picture.
        geometry.crop = CropArea { left: 0.5, top: 0.5, width: 0.25, height: 0.25 };
        assert_eq!(room.for_squares(&geometry, room.retouching(), 60).width, 320);
        assert_eq!(room.for_squares(&geometry, room.retouching(), 90).width, 400);
    }
}
