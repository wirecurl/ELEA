//! The settings of an edit as the server sent them, with whatever a later version of it added.

use elea_color::Base;
use elea_protocol::{
    Adjustments, CropArea, EditStyle, MAX_SUBJECTS, Mask, Perspective, PhotoEdit, RAW_PROCESS, RedEye, RetouchSpot,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::colour::Colour;
use crate::spots::Retouching;

/// How far two numbers of one edit may be apart: far below a pixel, far above what adding them up another way does.
const SAME: f64 = 1e-9;

/// The field that holds the style in the light and colour, which the server keeps beside the settings.
const STYLE: &str = "style";
const PERSPECTIVE: &str = "perspective";
const MASKS: &str = "masks";
const RETOUCH: &str = "retouch";
const EYES: &str = "eyes";
const RAW: &str = "raw";

/// What an app does with masks of what the server finds in a photo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Subjects {
    /// It leaves edits with them to the server, as those of a later version.
    #[default]
    Unknown,
    /// It draws the subject, the sky and persons, two of them in one photo as well.
    All,
}

impl Subjects {
    fn draws(self, masks: &[Mask]) -> bool {
        let count = Mask::subjects_of(masks).len();
        match self {
            Self::Unknown => count == 0,
            Self::All => count <= MAX_SUBJECTS,
        }
    }
}

/// Never holds settings that show the file as it is: those are no edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Settings(Map<String, Value>);

impl Settings {
    /// `None` for what is no edit, or none that shows anything else than the file. One in a form this version cannot read
    /// is an edit, lest the next one takes its place.
    #[must_use]
    pub fn of(value: Value) -> Option<Self> {
        let Value::Object(fields) = value else { return None };
        let settings = Self(fields);
        let shows_file =
            is_same(&Self::geometry_of(Some(&settings)), &PhotoEdit::none()) && settings.others().is_empty();
        (!shows_file).then_some(settings)
    }

    /// As [`Self::of`], with the style the server has beside the settings.
    #[must_use]
    pub fn with_style(value: Value, style: Option<Value>) -> Option<Self> {
        let mut settings = Self::of(value)?;
        if let Some(style @ Value::Object(_)) = style {
            settings.0.insert(STYLE.to_owned(), style);
        }
        Some(settings)
    }

    /// This edit, or none, with the turn and crop of `edit` in place of its own.
    #[must_use]
    pub fn with_geometry(this: Option<&Self>, edit: &PhotoEdit) -> Option<Self> {
        Self::of(Value::Object(Self::placed(this, edit)))
    }

    /// This edit, or none, with `masks` in the place of its own, which stay as they came where they are the same.
    #[must_use]
    pub fn with_masks(this: Option<&Self>, masks: &[Mask]) -> Option<Self> {
        Self::with_list(this, MASKS, &this.map(Self::masks).unwrap_or_default(), masks)
    }

    /// The same with spots and eyes.
    #[must_use]
    pub fn with_retouching(this: Option<&Self>, Retouching { spots, eyes }: &Retouching) -> Option<Self> {
        let own = this.map(Self::retouching).unwrap_or_default();
        let healed = Self::with_list(this, RETOUCH, &own.spots, spots);
        Self::with_list(healed.as_ref(), EYES, &own.eyes, eyes)
    }

    fn with_list<T: PartialEq + Serialize>(this: Option<&Self>, name: &str, own: &[T], new: &[T]) -> Option<Self> {
        if own == new {
            return this.cloned();
        }
        let mut fields = Self::placed(this, &Self::geometry_of(this));
        fields.remove(name);
        if !new.is_empty() {
            fields.insert(name.to_owned(), json!(new));
        }
        Self::of(Value::Object(fields))
    }

    /// The same with what it starts from, whose temperatures these are.
    pub(crate) fn with_base(this: Option<&Self>, base: Base) -> Option<Self> {
        if this.map(Self::base).unwrap_or_default() == base {
            return this.cloned();
        }
        let mut fields = Self::placed(this, &Self::geometry_of(this));
        fields.remove(RAW);
        if base == Base::Light {
            fields.insert(RAW.to_owned(), json!(RAW_PROCESS));
        }
        Self::of(Value::Object(fields))
    }

    /// The settings and the style of an edit, or of none, as the server takes them. It refuses one without a word of the
    /// perspective that the photo has, unless [`Self::with_perspective`] says that there is to be none.
    #[must_use]
    pub fn to_send(this: Option<&Self>) -> (Value, Option<Value>) {
        let mut fields = Self::placed(this, &Self::geometry_of(this));
        let style = fields.remove(STYLE);
        (Value::Object(fields), style)
    }

    /// Settings from [`Self::to_send`] that say so when they have no perspective: from who would have known of one.
    #[must_use]
    pub fn with_perspective(mut sent: Value) -> Value {
        if let Value::Object(fields) = &mut sent {
            fields.entry(PERSPECTIVE).or_insert_with(|| json!({}));
        }
        sent
    }

    /// The same for masks.
    #[must_use]
    pub fn telling_masks(sent: Value) -> Value {
        Self::telling(sent, MASKS, json!([]))
    }

    /// The same for spots.
    #[must_use]
    pub fn telling_spots(sent: Value) -> Value {
        Self::telling(sent, RETOUCH, json!([]))
    }

    /// The same for eyes.
    #[must_use]
    pub fn telling_eyes(sent: Value) -> Value {
        Self::telling(sent, EYES, json!([]))
    }

    /// The same for the light, for a server that knows of it.
    #[must_use]
    pub fn telling_light(sent: Value) -> Value {
        Self::telling(sent, RAW, json!(0))
    }

    fn telling(mut sent: Value, name: &str, none: Value) -> Value {
        if let Value::Object(fields) = &mut sent {
            fields.entry(name).or_insert(none);
        }
        sent
    }

    fn placed(this: Option<&Self>, edit: &PhotoEdit) -> Map<String, Value> {
        let CropArea { left, top, width, height } = edit.crop;
        let mut fields = this.map(|settings| settings.0.clone()).unwrap_or_default();
        // One that stays keeps what a later version wrote in it.
        if edit.tilt() != Self::geometry_of(this).tilt() {
            fields.remove(PERSPECTIVE);
            fields.extend(edit.tilt().map(|tilt| (PERSPECTIVE.to_owned(), json!(tilt))));
        }
        fields.insert("mirrored".to_owned(), json!(edit.mirrored));
        fields.insert("quarterTurns".to_owned(), json!(edit.quarter_turns));
        fields.insert("straighten".to_owned(), json!(edit.straighten));
        fields.insert("crop".to_owned(), json!({ "left": left, "top": top, "width": width, "height": height }));
        fields
    }

    /// This edit, or none, with its result turned clockwise by quarters.
    #[must_use]
    pub fn turned_by(this: Option<&Self>, quarters: u8) -> Option<Self> {
        Self::with_geometry(this, &Self::geometry_of(this).turned_by(quarters))
    }

    /// The turn and crop of an edit, or of none.
    pub fn geometry_of(this: Option<&Self>) -> PhotoEdit {
        this.and_then(Self::known).unwrap_or_else(PhotoEdit::none)
    }

    #[must_use]
    pub fn adjustments(&self) -> Adjustments {
        self.known().map(|edit| edit.adjustments).unwrap_or_default()
    }

    #[must_use]
    pub fn masks(&self) -> Vec<Mask> {
        self.known().and_then(|edit| edit.masks).unwrap_or_default()
    }

    /// What light and colour start from.
    #[must_use]
    pub fn base(&self) -> Base {
        self.known().map(|edit| Base::of(&edit)).unwrap_or_default()
    }

    #[must_use]
    pub fn retouching(&self) -> Retouching {
        let edit = self.known();
        edit.map(|PhotoEdit { retouch, eyes, .. }| Retouching {
            spots: retouch.unwrap_or_default(),
            eyes: eyes.unwrap_or_default(),
        })
        .unwrap_or_default()
    }

    #[must_use]
    pub fn style(&self) -> Option<EditStyle> {
        serde_json::from_value(self.0.get(STYLE)?.clone()).ok()
    }

    /// Light and colour and the style in them as they came; null where there is none.
    #[must_use]
    pub fn colour(&self) -> [Value; 2] {
        ["adjustments", STYLE].map(|name| self.0.get(name).cloned().unwrap_or_default())
    }

    /// This edit, or none, with the turn and crop of `edit` and light and colour as [`Self::colour`] gives them.
    #[must_use]
    pub fn made(this: Option<&Self>, edit: &PhotoEdit, [adjustments, style]: [Value; 2]) -> Option<Self> {
        let mut fields = Self::placed(this, edit);
        fields.remove(STYLE);
        fields.remove("adjustments");
        if adjustments.as_object().is_some_and(|adjustments| !adjustments.is_empty()) {
            fields.insert("adjustments".to_owned(), adjustments);
        }
        Self::with_style(Value::Object(fields), Some(style))
    }

    /// This edit, or none, with `style` in the place of the one it has. `None` when the photo shows as its file then.
    #[must_use]
    pub fn styled(this: Option<&Self>, style: EditStyle) -> Option<Self> {
        Self::coloured(this, Colour::of(this).with_style(Some(style)))
    }

    /// This edit, or none, with `colour` in the place of its own, which follows the exposure of its masks.
    pub(crate) fn coloured(this: Option<&Self>, colour: Colour) -> Option<Self> {
        let masks = this.map(Self::masks).unwrap_or_default();
        // Without exposed masks it keeps its own way, whatever the newest is.
        let before = Colour::of(this).exposing(&masks, None);
        colour.settled(&masks, before).settings(this, &Self::geometry_of(this))
    }

    /// Whether it does something an app that draws these `subjects` does not know, beyond more settings of light and
    /// colour, or is in a form it cannot read.
    #[must_use]
    pub fn is_of_a_later_version(&self, subjects: Subjects) -> bool {
        let has_crop_only = self.0.get("crop").and_then(Value::as_object).is_some_and(|crop| crop.len() == 4);
        let is_known = |(name, value): &(&str, &Value)| *name == "adjustments" || is_known_part(name, value, subjects);
        let has_read_style = !self.0.contains_key(STYLE) || self.style().is_some();
        !self.is_readable() || !has_read_style || !has_crop_only || !self.others().iter().all(is_known)
    }

    /// Whether an app that draws these `subjects` knows all it does, and so can draw it.
    #[must_use]
    pub fn is_all_known(&self, subjects: Subjects) -> bool {
        self.strict().is_some_and(|(edit, _)| {
            subjects.draws(edit.masks()) && edit.raw.is_none_or(|process| process <= RAW_PROCESS)
        })
    }

    /// What of it an app that draws these `subjects` does not know, whatever it changed in the rest; `None` when that is
    /// nothing.
    #[must_use]
    pub fn unknown(&self, subjects: Subjects) -> Option<Value> {
        if self.is_all_known(subjects) {
            return None;
        }
        let Some(edit) = self.read() else { return Some(json!(self)) };
        let (known, style, none) = (json!(edit), json!(self.style()), json!({}));
        let unknown = self.0.iter().filter_map(|(name, value)| {
            let unknown = match name.as_str() {
                MASKS | RETOUCH | EYES | RAW => (!is_known_part(name, value, subjects)).then(|| value.clone()),
                STYLE => beside(value, &style),
                // One without any may say so or not.
                "adjustments" | PERSPECTIVE => beside(value, known.get(name).unwrap_or(&none)),
                _ => beside(value, known.get(name).unwrap_or_default()),
            };
            Some((name.clone(), unknown?))
        });
        Some(Value::Object(unknown.collect()))
    }

    /// Whether a photo is in the same state with both, as the server tells them apart. With what this version does not
    /// know, only the very same settings are.
    #[must_use]
    pub fn is_same_state(this: Option<&Self>, other: Option<&Self>) -> bool {
        let strict = |edit: Option<&Self>| edit.map_or_else(|| Some((PhotoEdit::none(), None)), Self::strict);
        this == other
            || strict(this).zip(strict(other)).is_some_and(|((edit, style), (other, other_style))| {
                edit.is_same_state(style.as_ref(), &other, other_style.as_ref())
            })
    }

    fn strict(&self) -> Option<(PhotoEdit, Option<EditStyle>)> {
        let mut fields = self.0.clone();
        let style = match fields.remove(STYLE) {
            Some(style) => Some(EditStyle::all_known(style)?),
            None => None,
        };
        Some((PhotoEdit::all_known(Value::Object(fields))?, style))
    }

    /// By how many quarters the result of `from` is to be turned for that of `to`; `None` when the two differ in more.
    pub fn quarters_between(from: Option<&Self>, to: Option<&Self>) -> Option<u8> {
        if from.map(Self::others).unwrap_or_default() != to.map(Self::others).unwrap_or_default() {
            return None;
        }
        Self::turns_between(from, to)
    }

    /// As [`Self::quarters_between`], whatever the two do to light and colour.
    pub(crate) fn turns_between(from: Option<&Self>, to: Option<&Self>) -> Option<u8> {
        let (from, to) = (Self::geometry_of(from), Self::geometry_of(to));
        (0..4).find(|quarters| is_same(&from.clone().turned_by(*quarters), &to))
    }

    /// Whether this version can read all of it that it has a word for. What changes another one would lose some of it.
    #[must_use]
    pub fn is_readable(&self) -> bool {
        self.read().is_some()
    }

    /// The same for how the photo lies and what of it is left alone, which is all that turning it changes.
    #[must_use]
    pub fn has_readable_geometry(&self) -> bool {
        self.known().is_some()
    }

    fn read(&self) -> Option<PhotoEdit> {
        serde_json::from_value(Value::Object(self.0.clone())).ok()
    }

    /// What can be read of it: where that is not all, how the photo lies and what of it is left.
    fn known(&self) -> Option<PhotoEdit> {
        self.read().or_else(|| {
            let geometry = ["mirrored", "quarterTurns", "straighten", "crop", PERSPECTIVE];
            let fields = geometry.iter().filter_map(|name| Some(((*name).to_owned(), self.0.get(*name)?.clone())));
            serde_json::from_value(Value::Object(fields.collect())).ok()
        })
    }

    /// What says nothing of how the photo lies and what of it is left. The style only tells how the light and colour came
    /// about.
    fn others(&self) -> Vec<(&str, &Value)> {
        let has_geometry = self.has_readable_geometry();
        let is_other = |name: &str, value: &Value| match name {
            STYLE => false,
            _ if !has_geometry => true,
            "mirrored" | "quarterTurns" | "straighten" | "crop" => false,
            PERSPECTIVE => value
                .as_object()
                .is_some_and(|fields| fields.keys().any(|name| !matches!(name.as_str(), "vertical" | "horizontal"))),
            _ => true,
        };
        self.0
            .iter()
            .filter(|(name, value)| is_other(name, value))
            .map(|(name, value)| (name.as_str(), value))
            .collect()
    }
}

/// Whether an app that draws these `subjects` knows all of a part of an edit that is beside light and colour.
fn is_known_part(name: &str, value: &Value, subjects: Subjects) -> bool {
    match name {
        MASKS => Mask::all_known(value).is_some_and(|masks| subjects.draws(&masks)),
        RETOUCH => RetouchSpot::all_known(value).is_some(),
        EYES => RedEye::all_known(value).is_some(),
        RAW => value.as_u64().is_some_and(|process| process <= RAW_PROCESS.into()),
        _ => false,
    }
}

/// What `raw` has that is not in `known`, as which this version reads it.
fn beside(raw: &Value, known: &Value) -> Option<Value> {
    if known.is_null() {
        return Some(raw.clone());
    }
    let (fields, known) = raw.as_object().zip(known.as_object())?;
    let rest: Map<_, _> = fields
        .iter()
        .filter_map(|(name, value)| Some((name.clone(), beside(value, known.get(name).unwrap_or_default())?)))
        .collect();
    (!rest.is_empty()).then_some(Value::Object(rest))
}

/// Whether two edits turn and crop alike, but for rounding.
pub(crate) fn is_same(one: &PhotoEdit, other: &PhotoEdit) -> bool {
    is_near(one, other, SAME)
}

/// Whether two edits turn and crop alike, but for numbers less than `distance` apart.
pub(crate) fn is_near(one: &PhotoEdit, other: &PhotoEdit, distance: f64) -> bool {
    let numbers = |edit: &PhotoEdit| {
        let CropArea { left, top, width, height } = edit.crop;
        let Perspective { vertical, horizontal } = edit.perspective.unwrap_or_default();
        [edit.straighten, vertical, horizontal, left, top, width, height]
    };
    (one.mirrored, one.quarter_turns) == (other.mirrored, other.quarter_turns)
        && numbers(one).iter().zip(numbers(other)).all(|(one, other)| (one - other).abs() < distance)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A spot as the server has it.
    pub fn dust() -> Value {
        json!({ "radius": 0.02, "pieces": [{ "points": [[0.5, 0.3]], "from": [0.1, 0.0] }] })
    }

    /// An eye as the server has it.
    pub fn eye(across: f64) -> Value {
        json!({ "at": [across, 0.3], "radius": 0.02, "least": 1.8 })
    }

    /// Settings with a crop, light a later version may have written and, if any, further fields.
    pub fn settings(further: &Value) -> Settings {
        let mut value = json!({
            "mirrored": true, "quarterTurns": 1, "straighten": 2.5,
            "crop": { "left": 0.1, "top": 0.2, "width": 0.5, "height": 0.6 },
            "adjustments": { "exposure": 0.300_000_000_000_000_04, "haze": { "amount": 12 } },
        });
        for (name, field) in further.as_object().into_iter().flatten() {
            value[name] = field.clone();
        }
        Settings::of(value).expect("an edit")
    }

    #[test]
    fn a_state_is_the_same_however_it_is_written_and_with_unknown_settings_only_the_very_same() {
        let whole = json!({ "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 });
        let with = |further: &Value| {
            let mut value = json!({
                "mirrored": false, "quarterTurns": 1, "straighten": 0.0, "crop": whole,
                "adjustments": { "contrast": 5.0 },
            });
            for (name, field) in further.as_object().into_iter().flatten() {
                value[name] = field.clone();
            }
            Settings::of(value)
        };
        let is_same = |one: &Option<Settings>, other: &Option<Settings>| {
            let there = Settings::is_same_state(one.as_ref(), other.as_ref());
            assert_eq!(there, Settings::is_same_state(other.as_ref(), one.as_ref()));
            there
        };
        let plain = with(&json!({}));
        let padded =
            with(&json!({ "masks": [], "retouch": [], "eyes": [], "adjustments": { "contrast": 5.0, "tint": 0.0 } }));
        assert!(plain != padded && is_same(&plain, &padded));
        assert!(!is_same(&plain, &with(&json!({ "quarterTurns": 2 }))));
        assert!(!is_same(&plain, &None) && is_same(&None, &None));
        assert!(
            [&plain, &with(&json!({ "raw": 1 }))]
                .into_iter()
                .flatten()
                .all(|edit| edit.is_all_known(Subjects::Unknown))
        );

        let styled = plain.clone().and_then(|settings| {
            Settings::with_style(json!(settings), Some(json!({ "strength": 50.0, "name": "Mine" })))
        });
        assert!(styled.is_some() && !is_same(&plain, &styled));
        for unknown in
            [json!({ "lens": 3 }), json!({ "raw": 2 }), json!({ "adjustments": { "contrast": 5.0, "haze": 3 } })]
        {
            let later = with(&unknown);
            assert!(!later.as_ref().is_some_and(|edit| edit.is_all_known(Subjects::Unknown)), "{unknown}");
            assert!(!is_same(&plain, &later) && is_same(&later, &later.clone()), "{unknown}");
        }
        let later_style = json!({ "strength": 50.0, "grain": 2 });
        let later = plain.as_ref().and_then(|settings| Settings::with_style(json!(settings), Some(later_style)));
        assert!(!later.is_some_and(|later| later.is_all_known(Subjects::Unknown)));
    }

    #[test]
    fn what_shows_the_file_as_it_is_is_no_edit() {
        let plain = json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0,
            "crop": { "left": 0, "top": 0, "width": 1, "height": 1 },
        });
        assert_eq!(Settings::of(plain.clone()), None);
        let mut light = plain.clone();
        light["adjustments"] = json!({ "contrast": 5.0 });
        assert!(Settings::of(light).is_some());
        let mut later = plain;
        later["lens"] = json!(3);
        assert!(Settings::of(later).is_some());
        assert_eq!(Settings::of(json!("ready")), None);
        assert_eq!(Settings::of(json!({})), None);
    }

    #[test]
    fn what_cannot_be_read_is_an_edit_of_a_later_version() {
        let soft = json!({ "red": [{ "x": 0.0, "y": 0.0, "soft": 1 }, { "x": 255.0, "y": 200.0 }] });
        for further in [
            json!({ "adjustments": { "contrast": 5.0, "curves": soft } }),
            json!({ "adjustments": { "contrast": { "low": 5.0 } } }),
            json!({ "adjustments": { "look": { "table": "x" } } }),
            json!({ "adjustments": 7 }),
        ] {
            let later = settings(&further);
            assert!(later.is_of_a_later_version(Subjects::All) && !later.is_all_known(Subjects::All), "{further}");
            let geometry = Settings::geometry_of(Some(&later));
            assert_eq!((geometry.quarter_turns, geometry.straighten), (1, 2.5), "{further}");
            let turned = Settings::turned_by(Some(&later), 1).expect("an edit");
            assert_eq!(json!(turned)["adjustments"], further["adjustments"]);
        }
        for value in [json!({ "quarterTurns": 1 }), json!({ "crop": "whole", "lens": 3 })] {
            let later = Settings::of(value.clone()).expect("an edit");
            assert!(later.is_of_a_later_version(Subjects::All), "{value}");
            assert_eq!(json!(later), value);
        }
        let styled = |style: Value| Settings::with_style(json!(settings(&json!({}))), Some(style)).expect("an edit");
        assert!(styled(json!({ "strength": "half" })).is_of_a_later_version(Subjects::All));
        assert!(!styled(json!({ "strength": 50.0, "grain": 2 })).is_of_a_later_version(Subjects::All));
    }

    #[test]
    fn turning_and_cropping_keep_what_a_later_version_wrote_to_the_last_digit() {
        let before = settings(&json!({ "lens": 3 }));
        let text = serde_json::to_string(&before).expect("json");
        let read: Settings = serde_json::from_str(&text).expect("settings");
        assert_eq!(serde_json::to_string(&read).expect("json"), text);

        let cropped = PhotoEdit { crop: CropArea { left: 0.0, ..CropArea::WHOLE }, ..PhotoEdit::none() };
        for after in [Settings::turned_by(Some(&read), 1), Settings::with_geometry(Some(&read), &cropped)] {
            let after = after.expect("an edit");
            assert_eq!(after.0["adjustments"], before.0["adjustments"]);
            assert_eq!(after.0["lens"], json!(3));
            assert_ne!(after, before);
        }
        assert_eq!(read.adjustments().exposure, 0.300_000_000_000_000_04);
    }

    #[test]
    fn the_style_goes_along_and_makes_no_picture_of_its_own() {
        let style = json!({ "strength": 40.0, "name": "Mine", "own": { "tint": 3.0 }, "grain": 5 });
        let plain = settings(&json!({}));
        let styled = Settings::with_style(json!(plain), Some(style.clone())).expect("an edit");
        assert_eq!(Settings::quarters_between(Some(&plain), Some(&styled)), Some(0));
        assert!(!styled.is_of_a_later_version(Subjects::Unknown) && plain != styled);
        let turned = Settings::turned_by(Some(&styled), 1).expect("an edit");
        assert_eq!(turned.style().map(|style| (style.strength, style.own.tint)), Some((40.0, 3.0)));
        let (sent, beside) = Settings::to_send(Some(&turned));
        assert_eq!((sent.get("style"), beside), (None, Some(style.clone())), "with what a later version added");
        assert_eq!(Settings::made(None, &Settings::geometry_of(Some(&styled)), styled.colour()), Some(styled));

        let none = json!(PhotoEdit::none());
        assert_eq!(Settings::with_style(none.clone(), Some(style)), None, "nothing is left it could be in");
        assert_eq!(Settings::to_send(None), (none, None));
        assert_eq!(Settings::with_style(json!(plain), Some(Value::Null)), Some(plain));
    }

    #[test]
    fn a_perspective_can_always_be_told_and_keeps_what_a_later_version_wrote() {
        let sent =
            |edit: Option<&Settings>| Settings::with_perspective(Settings::to_send(edit).0)["perspective"].clone();
        assert_eq!(Settings::to_send(None).0.get("perspective"), None, "an earlier version did not know");
        assert_eq!((sent(None), sent(Some(&settings(&json!({}))))), (json!({}), json!({})));
        let tilted = settings(&json!({ "perspective": { "vertical": 40.0 } }));
        assert_eq!(sent(Some(&tilted)), json!({ "vertical": 40.0 }));
        assert_eq!(sent(Settings::turned_by(Some(&tilted), 1).as_ref()), json!({ "vertical": 40.0 }));
        let rolled = json!({ "vertical": 40.0, "roll": 1 });
        let later = settings(&json!({ "perspective": rolled }));
        assert_eq!(sent(Settings::turned_by(Some(&later), 1).as_ref()), rolled);

        let other = Perspective { vertical: 0.0, horizontal: -7.0 };
        let geometry = PhotoEdit { perspective: Some(other), ..Settings::geometry_of(Some(&tilted)) };
        let changed = Settings::with_geometry(Some(&tilted), &geometry);
        assert_eq!(sent(changed.as_ref()), json!({ "horizontal": -7.0 }));
        assert_eq!(Settings::quarters_between(Some(&tilted), changed.as_ref()), None);
        let gone = Settings::with_geometry(None, &PhotoEdit { perspective: Some(other), ..PhotoEdit::none() });
        assert_eq!(Settings::with_geometry(gone.as_ref(), &PhotoEdit::none()), None);
        let named = json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0, "perspective": {},
            "crop": { "left": 0, "top": 0, "width": 1, "height": 1 },
        });
        assert_eq!(Settings::of(named), None);
    }

    #[test]
    fn that_there_are_no_spots_can_be_told() {
        let sent = |edit: Option<&Settings>| Settings::telling_spots(Settings::to_send(edit).0)["retouch"].clone();
        assert_eq!((sent(None), sent(Some(&settings(&json!({}))))), (json!([]), json!([])));
        assert_eq!(sent(Some(&settings(&json!({ "retouch": [dust()] })))), json!([dust()]));
    }

    #[test]
    fn that_there_are_no_eyes_can_be_told() {
        let sent = |edit: Option<&Settings>| Settings::telling_eyes(Settings::to_send(edit).0)["eyes"].clone();
        assert_eq!((sent(None), sent(Some(&settings(&json!({}))))), (json!([]), json!([])));
        assert_eq!(sent(Some(&settings(&json!({ "eyes": [eye(0.4)] })))), json!([eye(0.4)]));
    }

    #[test]
    fn spots_and_eyes_take_the_place_of_those_there_were_and_all_else_stays() {
        let (mut later, mut later_eye) = (dust(), eye(0.4));
        later["glow"] = json!(1);
        later_eye["glow"] = json!(1);
        let round = json!({ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20 } });
        let retouched = settings(&json!({ "retouch": [later], "eyes": [later_eye], "masks": [round], "lens": 3 }));
        let retouching = retouched.retouching();
        assert_eq!((json!(retouching.spots), json!(retouching.eyes)), (json!([dust()]), json!([eye(0.4)])));
        let kept = Settings::with_retouching(Some(&retouched), &retouching).expect("an edit");
        assert_eq!(kept, retouched, "to the last field of a later version");
        assert_eq!(Settings::turned_by(Some(&retouched), 1).expect("an edit").0["retouch"], json!([later]));
        let healed = Retouching { eyes: Vec::new(), ..retouching.clone() };
        let healed = Settings::with_retouching(Some(&retouched), &healed).expect("an edit");
        assert_eq!((&healed.0["retouch"], healed.0.get("eyes")), (&json!([later]), None));
        let without = Settings::with_retouching(Some(&retouched), &Retouching::default()).expect("an edit");
        assert!(without.retouching().is_empty());
        assert_eq!((without.masks().len(), &without.0["lens"]), (1, &json!(3)));
        assert_eq!(Settings::quarters_between(Some(&retouched), Some(&without)), None);
        let alone = Settings::with_retouching(None, &retouching);
        assert_eq!(alone.as_ref().map(Settings::retouching), Some(retouching));
        assert_eq!(Settings::with_retouching(alone.as_ref(), &Retouching::default()), None, "then the file shows");
    }

    #[test]
    fn that_there_are_no_masks_can_be_told() {
        let sent = |edit: Option<&Settings>| Settings::telling_masks(Settings::to_send(edit).0)["masks"].clone();
        assert_eq!((sent(None), sent(Some(&settings(&json!({}))))), (json!([]), json!([])));
        let round = json!([{ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20 } }]);
        assert_eq!(sent(Some(&settings(&json!({ "masks": round })))), round);
    }

    #[test]
    fn masks_take_the_place_of_those_there_were_and_all_else_stays() {
        let round = json!({ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20 }, "glow": 1 });
        let masked = settings(&json!({ "masks": [round], "lens": 3 }));
        let masks = masked.masks();
        assert_eq!(masks.len(), 1);
        let kept = Settings::with_masks(Some(&masked), &masks).expect("an edit");
        assert_eq!(kept, masked, "to the last field of a later version");
        assert_eq!(Settings::turned_by(Some(&masked), 1).expect("an edit").0["masks"], json!([round]));
        assert_eq!(Settings::quarters_between(Some(&masked), Settings::with_masks(Some(&masked), &[]).as_ref()), None);

        let twice = Settings::with_masks(Some(&masked), &[masks[0].clone(), masks[0].clone()]).expect("an edit");
        assert_eq!((twice.masks().len(), twice.colour(), &twice.0["lens"]), (2, masked.colour(), &json!(3)));
        let alone = Settings::with_masks(None, &masks);
        assert_eq!(alone.as_ref().map(Settings::masks), Some(masks));
        assert_eq!(Settings::with_masks(alone.as_ref(), &[]), None, "then the file shows");
        assert_eq!(Settings::with_masks(None, &[]), None);
    }

    #[test]
    fn turns_are_told_from_other_edits() {
        let edit = settings(&json!({}));
        for quarters in 0..4 {
            let turned = Settings::turned_by(Some(&edit), quarters);
            assert_eq!(Settings::quarters_between(Some(&edit), turned.as_ref()), Some(quarters));
            let plain = Settings::turned_by(None, quarters);
            assert_eq!(plain.is_none(), quarters == 0, "turned back, there is no edit");
            assert_eq!(Settings::quarters_between(None, plain.as_ref()), Some(quarters));
        }
        assert_eq!(Settings::quarters_between(Some(&edit), None), None);
        let brighter = settings(&json!({ "adjustments": { "exposure": 1 } }));
        assert_eq!(Settings::quarters_between(Some(&edit), Some(&brighter)), None);
    }

    #[test]
    fn what_a_later_version_wrote_is_told_from_what_this_one_changes() {
        let edited = |edit: &Value| settings(&merged(json!({ "adjustments": {} }), edit));
        let unknown = |edit: Value| edited(&edit).unknown(Subjects::All);
        assert_eq!(unknown(json!({ "adjustments": { "contrast": 5.0, "sharpness": { "amount": 3.0 } } })), None);
        for (known, later) in [
            (json!({ "adjustments": { "contrast": 5.0 } }), json!({ "adjustments": { "haze": 3 } })),
            (
                json!({ "adjustments": { "sharpness": { "amount": 3.0 } } }),
                json!({ "adjustments": { "sharpness": { "mode": 1 } } }),
            ),
            (json!({ "perspective": { "vertical": 9.0 } }), json!({ "perspective": { "bend": 2.0 } })),
            (json!({ "retouch": [dust()] }), json!({ "masks": [{ "fog": 1 }] })),
            (json!({ "eyes": [eye(0.4)] }), json!({ "raw": 9, "lens": null })),
            (json!({}), json!({ "adjustments": { "look": { "name": "dusk", "strength": 5.0, "tone": 1 } } })),
        ] {
            let both = merged(known.clone(), &later);
            let found = unknown(both.clone()).unwrap_or_else(|| panic!("{both}"));
            let without = merged(json!({}), &later);
            assert_eq!(Some(&found), unknown(without).as_ref(), "{known} is no part of it");
            assert_eq!(unknown(known), None);
        }
        let lens = json!({ "lens": 3 });
        for none in [json!({}), json!({ "adjustments": {} }), json!({ "perspective": {} })] {
            let plain = merged(json!(PhotoEdit::none().turned_by(1)), &none);
            let edit =
                |more: &Value| Settings::of(merged(plain.clone(), more)).expect("an edit").unknown(Subjects::All);
            assert_eq!((edit(&json!({})), edit(&lens)), (None, Some(lens.clone())), "{none}");
        }
        let odd = json!({ "adjustments": { "contrast": { "low": 5 } } });
        assert_eq!(unknown(odd.clone()), Some(json!(edited(&odd))), "all of what nobody reads");
    }

    fn merged(mut one: Value, other: &Value) -> Value {
        if let (Value::Object(fields), Value::Object(more)) = (&mut one, other) {
            for (name, value) in more {
                let old = fields.remove(name).unwrap_or_default();
                fields.insert(name.clone(), merged(old, value));
            }
            return one;
        }
        other.clone()
    }

    #[test]
    fn only_what_changes_more_than_light_and_colour_is_of_a_later_version() {
        assert!(!settings(&json!({})).is_of_a_later_version(Subjects::Unknown));
        assert!(settings(&json!({ "lens": 3 })).is_of_a_later_version(Subjects::Unknown));
        assert!(!settings(&json!({ "perspective": { "vertical": 40.0 } })).is_of_a_later_version(Subjects::Unknown));
        assert!(
            settings(&json!({ "perspective": { "vertical": 40.0, "roll": 1 } }))
                .is_of_a_later_version(Subjects::Unknown)
        );
        let bent = json!({ "crop": { "left": 0.1, "top": 0.2, "width": 0.5, "height": 0.6, "angle": 1 } });
        assert!(settings(&bent).is_of_a_later_version(Subjects::Unknown));

        let round = json!({ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20 } });
        let masked = settings(&json!({ "masks": [round] }));
        assert!(!masked.is_of_a_later_version(Subjects::Unknown));
        let mut glowing = round.clone();
        glowing["circle"]["glow"] = json!(3);
        let mut flat = round;
        flat["circle"]["radii"] = json!([0.1, 0.0]);
        for later in [json!([glowing]), json!([flat]), json!([{ "sky": true }])] {
            assert!(settings(&json!({ "masks": later })).is_of_a_later_version(Subjects::Unknown), "{later}");
        }

        assert!(!settings(&json!({ "retouch": [dust()] })).is_of_a_later_version(Subjects::Unknown));
        let mut large = dust();
        large["radius"] = json!(0.2);
        let mut blurred = dust();
        blurred["blur"] = json!(3);
        for later in [json!([large]), json!([blurred])] {
            assert!(settings(&json!({ "retouch": later })).is_of_a_later_version(Subjects::Unknown), "{later}");
        }

        assert!(!settings(&json!({ "eyes": [eye(0.4)] })).is_of_a_later_version(Subjects::Unknown));
        let mut green = eye(0.4);
        green["green"] = json!(true);
        for later in [json!([green]), json!([eye(4.0)])] {
            assert!(settings(&json!({ "eyes": later })).is_of_a_later_version(Subjects::Unknown), "{later}");
        }

        let from_data = settings(&json!({ "raw": 1 }));
        assert!(
            !from_data.is_of_a_later_version(Subjects::Unknown)
                && !settings(&json!({ "raw": 0 })).is_of_a_later_version(Subjects::Unknown)
        );
        assert!(settings(&json!({ "raw": 2 })).is_of_a_later_version(Subjects::Unknown));
    }

    #[test]
    fn a_subject_is_for_apps_that_draw_it_and_stays_whatever_else_changes() {
        let map = "0123456789abcdef".repeat(4);
        let round = json!({ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20 } });
        let alone = json!([{ "subject": { "map": map }, "inverted": true, "adjustments": { "exposure": -1.0 } }]);
        let mut joined = round;
        joined["parts"] = json!([{ "subtracts": true, "subject": { "map": map } }]);
        for masks in [alone, json!([joined])] {
            let later = settings(&json!({ "adjustments": { "contrast": 5.0 }, "masks": masks }));
            assert!(
                later.is_of_a_later_version(Subjects::Unknown) && !later.is_all_known(Subjects::Unknown),
                "{masks}"
            );
            assert!(!later.is_of_a_later_version(Subjects::All) && later.is_all_known(Subjects::All), "{masks}");
            let mut told = later.0.clone();
            told.insert(RETOUCH.to_owned(), json!([]));
            assert!(Settings::is_same_state(Some(&later), Some(&Settings(told))), "who draws it does not matter");
            let style = EditStyle::exactly(
                Adjustments { exposure: 1.0, ..Adjustments::default() },
                None,
                Adjustments::default(),
            );
            let brighter = Colour::of(Some(&settings(&json!({ "adjustments": { "exposure": 1.0 } }))));
            for after in [
                Settings::turned_by(Some(&later), 1),
                Settings::styled(Some(&later), style),
                Settings::coloured(Some(&later), brighter),
            ] {
                let after = after.expect("an edit");
                assert!(after != later && after.is_of_a_later_version(Subjects::Unknown), "{after:?}");
                assert_eq!(Settings::telling_masks(Settings::to_send(Some(&after)).0)["masks"], masks);
            }
        }
    }

    #[test]
    fn every_kind_and_a_second_subject_are_for_apps_that_draw_them_and_stay() {
        let of = |map: &str, kind: &str| json!({ "subject": { "map": map.repeat(32), "kind": kind } });
        let subject = json!({ "subject": { "map": "0a".repeat(32) } });
        let third = json!([subject, of("5b", "sky"), of("77", "sky")]);
        for (masks, is_drawn) in [
            (json!([of("5b", "sky")]), true),
            (json!([subject, of("5b", "sky")]), true),
            (json!([subject, { "subject": { "map": "5b".repeat(32) } }]), true),
            (json!([of("5b", "person")]), true),
            (json!([subject, of("5b", "person")]), true),
            (json!([of("77", "person"), of("5b", "person")]), true),
            (json!([of("5b", "everyone")]), true),
            (json!([of("5b", "moon")]), false),
            (third, false),
        ] {
            let later = settings(&json!({ "adjustments": { "contrast": 5.0 }, "masks": masks }));
            assert!(
                later.is_of_a_later_version(Subjects::Unknown) && !later.is_all_known(Subjects::Unknown),
                "{masks}"
            );
            assert_eq!(later.is_of_a_later_version(Subjects::All), !is_drawn, "{masks}");
            assert_eq!(later.is_all_known(Subjects::All), is_drawn, "{masks}");
            let after = Settings::turned_by(Some(&later), 1).expect("an edit");
            assert_eq!(Settings::to_send(Some(&after)).0["masks"], masks);
        }
    }

    #[test]
    fn what_an_edit_starts_from_can_be_changed_and_told() {
        let plain = settings(&json!({ "lens": 3 }));
        let lit = Settings::with_base(Some(&plain), Base::Light).expect("an edit");
        assert_eq!((lit.base(), &lit.0["raw"], &lit.0["lens"]), (Base::Light, &json!(1), &json!(3)));
        assert_eq!(Settings::with_base(Some(&lit), Base::Picture), Some(plain.clone()));
        let later = settings(&json!({ "raw": 2 }));
        assert_eq!(Settings::with_base(Some(&later), Base::Light), Some(later), "to the last digit");
        assert_eq!(Settings::with_base(None, Base::Picture), None);
        let told = |edit| Settings::telling_light(Settings::to_send(Some(edit)).0)["raw"].clone();
        assert_eq!((told(&plain), told(&lit)), (json!(0), json!(1)));
    }
}
