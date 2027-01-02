//! What a photo went through, in words and as states to go back to: every edit that was ever saved, and the steps in the
//! editor.

use std::cmp::Ordering;
use std::sync::Arc;

use elea_color::Lut;
use elea_protocol::{Adjustments, CropArea, EditStyle, Mask, MaskPart, Perspective, PhotoEdit};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::colour::{Channel, Colour, Setting};
use crate::draft::{Draft, Size, as_seen};
use crate::editor::whole;
use crate::improvements::{Improved, Improvement, Laid, improvement_in};
use crate::masks::{
    Joining, MASK_SETTINGS, MaskKind, MaskName, joining_of, kind_of_part, kind_of_subject, mask_amount, mask_name,
};
use crate::settings::is_near;
use crate::spots::Retouching;
use crate::{Darkroom, Development, Image, Lighting, Settings, SizeMismatch, Subjects};

/// How far the numbers of one crop may be apart: every client adds them up in its own way.
const NEAR: f64 = 1e-6;
/// The ratios a crop is named by, and how far one in whole pixels may be off.
const RATIOS: [(u8, u8); 4] = [(1, 1), (4, 3), (3, 2), (16, 9)];
const NEAR_RATIO: f64 = 0.005;
/// So many phrases say what a change was about; more would only be long.
const PHRASES: usize = 2;
const AMOUNTS: [Setting; 19] = [
    Setting::Exposure,
    Setting::Contrast,
    Setting::Highlights,
    Setting::Shadows,
    Setting::Whites,
    Setting::Blacks,
    Setting::EvenLight,
    Setting::Temperature,
    Setting::Tint,
    Setting::Vibrance,
    Setting::Saturation,
    Setting::Texture,
    Setting::Clarity,
    Setting::Dehaze,
    Setting::Sharpness,
    Setting::Noise,
    Setting::ColorNoise,
    Setting::Vignette,
    Setting::Grain,
];

/// A state a photo was in.
#[derive(Debug, Clone)]
pub struct Stage {
    pub(crate) geometry: PhotoEdit,
    pub(crate) colour: Colour,
    pub(crate) masks: Vec<Mask>,
    pub(crate) retouching: Retouching,
    /// Whether this version knows all that shows; otherwise nobody can go back to it here.
    pub is_known: bool,
}

/// What a change did, in the few phrases that say most of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub phrases: Vec<Phrase>,
    /// How many more there would be.
    pub more: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phrase {
    Nothing,
    /// Something only a later version knows.
    Unknown,
    Reset,
    Undone,
    /// The edit came from a duplicate that was merged into the photo.
    TakenOver,
    /// Light and colour of another photo.
    Copied,
    CopiedStyle(StyleWords),
    /// Back to the version saved at that second since 1970.
    Back(i64),
    Mirrored,
    Turned,
    /// By degrees.
    Straightened(f64),
    StraightenedNot,
    /// As the photo shows it, never neutral.
    Perspective(Perspective),
    PerspectiveNot,
    Cropped,
    /// To a ratio, such as 4 to 3, upright 3 to 4.
    CroppedTo(u8, u8),
    CroppedNot,
    Style(StyleWords),
    /// A preset by its name, of which no more is known.
    Preset(String),
    StyleRemoved,
    /// The value a setting has now.
    Amount(Setting, f64),
    Curve,
    Ranges,
    Grading,
    MaskAdded(MaskName),
    MaskRemoved(MaskName),
    /// The value a setting of a mask has now.
    MaskAmount(MaskName, Setting, f64),
    /// In where it is.
    MaskChanged(MaskName),
    ShapeAdded(MaskName, Joining, MaskKind),
    ShapeRemoved(MaskName, MaskKind),
    /// How strong one is now of what masks of this kind are of.
    Improved(MaskKind, Improvement, u8),
    ImprovementRemoved(MaskKind, Improvement),
    /// So many.
    SpotsAdded(usize),
    SpotsRemoved(usize),
    SpotChanged,
    /// So many.
    EyesAdded(usize),
    EyesRemoved(usize),
    EyeChanged,
}

/// Which style it is and how strong.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleWords {
    /// Of a preset.
    pub preset: Option<String>,
    /// The key of a built-in look or the title of an imported one.
    pub look: Option<String>,
    pub is_imported: bool,
    /// Whether light and colour are only corrected.
    pub is_correction: bool,
    /// In percent.
    pub strength: f64,
    pub exact: bool,
}

/// A saved edit of a photo.
#[derive(Debug, Clone)]
pub struct Version {
    pub id: i64,
    pub words: Words,
    pub stage: Stage,
    /// `None` when nobody knows any more.
    pub author: Option<String>,
    /// In seconds since 1970.
    pub created_at: i64,
    /// Whether it was undone since.
    pub undone: bool,
    /// What it is kept as, if it is one of the versions of the photo.
    pub name: Option<String>,
    /// What it went through before it was saved, the last of them the version, unless that was a single step.
    pub steps: Vec<(Words, Stage)>,
}

impl Stage {
    /// One that this version made, without masks and retouching.
    #[must_use]
    pub fn new(geometry: PhotoEdit, colour: Colour) -> Self {
        Self { geometry, colour, masks: Vec::new(), retouching: Retouching::default(), is_known: true }
    }

    #[must_use]
    pub fn with_masks(self, masks: Vec<Mask>) -> Self {
        Self { masks, ..self }
    }

    #[must_use]
    pub fn with_retouching(self, retouching: Retouching) -> Self {
        Self { retouching, ..self }
    }

    #[must_use]
    pub fn geometry(&self) -> &PhotoEdit {
        &self.geometry
    }

    #[must_use]
    pub fn colour(&self) -> &Colour {
        &self.colour
    }

    #[must_use]
    pub fn masks(&self) -> &[Mask] {
        &self.masks
    }

    #[must_use]
    pub fn retouching(&self) -> &Retouching {
        &self.retouching
    }

    /// The middle of the photo as a square of `side` pixels, in the state it was in, close to it for one from the light.
    /// `room` is that of the photo, and `lut` makes tables as for [`Development::new`].
    pub fn tile(
        &self,
        room: &Darkroom,
        side: u32,
        lut: impl Fn(&Adjustments) -> Option<Arc<Lut>>,
    ) -> Result<Image, SizeMismatch> {
        let side = side.max(1);
        let shown = room.for_squares(&self.geometry, &self.retouching, side);
        // Without the light behind it, as for something as small nobody has to wait for that.
        let lighting = Lighting::of(self.colour.base);
        let development = Development::new(&self.colour.adjustments, lighting, &lut).masked(&self.masks, room, &lut);
        room.square(shown, &self.geometry, &development, side)
    }

    /// The file as it is.
    #[must_use]
    pub fn original() -> Self {
        Self::of(None, Subjects::default())
    }

    /// The settings that show the photo so, with what else only a later version knows in `now`; none for the file.
    #[must_use]
    pub fn settings(&self, now: Option<&Settings>) -> Option<Settings> {
        let masked = Settings::with_masks(now, &self.masks);
        let retouched = Settings::with_retouching(masked.as_ref(), &self.retouching);
        self.colour.settings(retouched.as_ref(), &self.geometry)
    }

    fn of(settings: Option<&Settings>, subjects: Subjects) -> Self {
        Self {
            geometry: Settings::geometry_of(settings),
            colour: Colour::of(settings),
            masks: settings.map(Settings::masks).unwrap_or_default(),
            retouching: settings.map(Settings::retouching).unwrap_or_default(),
            is_known: !settings.is_some_and(|settings| settings.is_of_a_later_version(subjects)),
        }
    }

    /// As the server sent it, both missing for the file.
    fn sent(edit: Option<&Value>, style: Option<&Value>, subjects: Subjects) -> Self {
        let Some(edit) = edit.filter(|edit| !edit.is_null()) else { return Self::original() };
        let stage = Self::of(Settings::with_style(edit.clone(), style.cloned()).as_ref(), subjects);
        Self { is_known: stage.is_known && edit.is_object(), ..stage }
    }

    /// Whether the photo shows the same in both, by the same style.
    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        self.is_known == other.is_known
            && is_near(&self.geometry, &other.geometry, NEAR)
            && self.colour.adjustments == other.colour.adjustments
            && self.colour.base == other.colour.base
            && self.masks == other.masks
            && self.retouching == other.retouching
            && (self.is_plain() || self.colour.style == other.colour.style)
    }

    fn is_plain(&self) -> bool {
        self.is_known
            && self.colour.settings(None, &self.geometry).is_none()
            && self.masks.is_empty()
            && self.retouching.is_empty()
    }
}

impl Words {
    fn one(phrase: Phrase) -> Self {
        Self { phrases: vec![phrase], more: 0 }
    }

    fn of(mut phrases: Vec<Phrase>) -> Self {
        if phrases.is_empty() {
            return Self::one(Phrase::Nothing);
        }
        let more = phrases.len().saturating_sub(PHRASES);
        phrases.truncate(PHRASES);
        Self { phrases, more }
    }

    /// What was changed in a photo of `size`. `name` is the preset the edit applied, which says all there is of one that
    /// keeps no style. A change of several things at once that leads to one of the `earlier` versions was a way back to
    /// it.
    pub(crate) fn of_change(
        before: &Stage,
        after: &Stage,
        size: Size,
        name: Option<&str>,
        earlier: &[Version],
    ) -> Self {
        if !after.is_known {
            return Self::one(Phrase::Unknown);
        }
        if after.is_plain() && !before.is_plain() {
            return Self::one(Phrase::Reset);
        }
        let geometry = geometry_phrases(&before.geometry, &after.geometry, size);
        if let Some(name) = name.filter(|_| after.colour.style.is_none()) {
            return Self::of([Phrase::Preset(name.to_owned())].into_iter().chain(geometry).collect());
        }
        let style = style_phrase(&before.colour, &after.colour);
        let phrases: Vec<_> = style
            .into_iter()
            .chain(geometry)
            .chain(colour_phrases(&before.colour, &after.colour))
            .chain(mask_phrases(before, after))
            .chain(retouching_phrases(&before.retouching, &after.retouching))
            .collect();
        let back = (phrases.len() > 1).then(|| earlier.iter().rfind(|version| version.stage.is_same(after))).flatten();
        back.map_or_else(|| Self::of(phrases), |version| Self::one(Phrase::Back(version.created_at)))
    }
}

/// What changed in how the photo lies and what of it is left.
fn geometry_phrases(before: &PhotoEdit, after: &PhotoEdit, size: Size) -> Vec<Phrase> {
    let mut phrases = Vec::new();
    // A crop goes along with the photo when it is turned or mirrored, which is no change of its own.
    let mut lying = Draft::of(before, size);
    let uncropped = Draft { area: CropArea::WHOLE, ..lying };
    if is_near(&uncropped.edit(size), before, NEAR) {
        lying = uncropped;
    }
    if before.mirrored != after.mirrored {
        lying = lying.mirrored();
        phrases.push(Phrase::Mirrored);
    }
    if lying.quarter_turns != after.quarter_turns {
        lying = lying.turned((after.quarter_turns + 4 - lying.quarter_turns) % 4);
        phrases.push(Phrase::Turned);
    }
    if (lying.straighten - after.straighten).abs() > NEAR {
        lying.straighten = after.straighten;
        phrases.push(if after.straighten.abs() < NEAR {
            Phrase::StraightenedNot
        } else {
            Phrase::Straightened(after.straighten)
        });
    }
    let tilt = as_seen(after.perspective.unwrap_or_default(), after.mirrored, after.quarter_turns);
    if lying.tilt() != tilt {
        lying.perspective = after.perspective.unwrap_or_default();
        phrases.push(if tilt.is_neutral() { Phrase::PerspectiveNot } else { Phrase::Perspective(tilt) });
    }
    // Straightening and a perspective narrow a crop by themselves, and going back does not widen one made by hand.
    if !is_near(&lying.edit(size), after, NEAR) {
        let is_whole = is_near(&PhotoEdit { crop: after.crop, ..PhotoEdit::none() }, &PhotoEdit::none(), NEAR);
        phrases.push(match ratio(after, size) {
            _ if is_whole => Phrase::CroppedNot,
            Some((width, height)) => Phrase::CroppedTo(width, height),
            None => Phrase::Cropped,
        });
    }
    phrases
}

/// The ratio a crop has.
fn ratio(edit: &PhotoEdit, size: Size) -> Option<(u8, u8)> {
    let (width, height) = edit.turned(whole(size.width), whole(size.height));
    let crop = edit.crop_of(width, height);
    let long = f64::from(crop.width.max(crop.height)) / f64::from(crop.width.min(crop.height));
    let is_near = |(wide, high): &(u8, u8)| (long / (f64::from(*wide) / f64::from(*high)) - 1.0).abs() < NEAR_RATIO;
    let (wide, high) = RATIOS.into_iter().find(is_near)?;
    Some(if crop.width < crop.height { (high, wide) } else { (wide, high) })
}

/// The style when it is another than before.
fn style_phrase(before: &Colour, after: &Colour) -> Option<Phrase> {
    let of = |colour: &Colour| {
        colour.found_style().map(|style| (style.adjustments, style.name, style.strength, style.exact))
    };
    let (old, new) = (of(before), of(after));
    if old == new {
        return None;
    }
    let Some(style) = after.found_style() else { return Some(Phrase::StyleRemoved) };
    // Without a style beside it nobody chose to have its look exactly.
    let exact = after.style.as_ref().is_some_and(|style| style.exact);
    Some(Phrase::Style(StyleWords { exact, ..StyleWords::of(&style) }))
}

impl StyleWords {
    fn of(style: &EditStyle) -> Self {
        let look = style.adjustments.look.as_ref();
        Self {
            preset: style.name.clone(),
            look: look.map(|look| look.name.clone()),
            is_imported: look.is_some_and(|look| look.lut.is_some()),
            is_correction: style.adjustments.is_neutral(),
            strength: style.strength,
            exact: style.exact,
        }
    }
}

/// Whether a setting with this value asks for other light, which looks different from another base.
fn is_of_light(setting: Setting, value: f64) -> bool {
    match setting {
        Setting::Temperature | Setting::Tint => value != 0.0,
        Setting::Exposure => value < 0.0,
        _ => false,
    }
}

/// What of light and colour the user changed by hand.
fn colour_phrases(before: &Colour, after: &Colour) -> Vec<Phrase> {
    let (old, new) = (before.own(), after.own());
    let is_from_elsewhere =
        |setting: &Setting| before.base != after.base && is_of_light(*setting, setting.of(&after.adjustments));
    let curves = |own: &Adjustments| {
        [Channel::All, Channel::Red, Channel::Green, Channel::Blue].map(|channel| channel.points(own))
    };
    let exposure = |own: &Adjustments| (own.exposure != 0.0).then_some((own.exposure, own.process));
    let differs = |setting: &Setting| match setting {
        // Or in the way it changes light.
        Setting::Exposure => exposure(&old) != exposure(&new),
        // Its shape is told with it.
        Setting::Sharpness => old.sharpness != new.sharpness,
        Setting::Vignette => old.vignette != new.vignette,
        Setting::Grain => old.grain != new.grain,
        _ => (setting.of(&old) - setting.of(&new)).abs() > 0.0,
    };
    let amounts = AMOUNTS.into_iter().filter(|setting| differs(setting) || is_from_elsewhere(setting));
    let sections = [
        (curves(&old) != curves(&new), Phrase::Curve),
        (old.ranges != new.ranges, Phrase::Ranges),
        (old.grading != new.grading, Phrase::Grading),
    ];
    amounts
        .map(|setting| Phrase::Amount(setting, setting.of(&after.adjustments)))
        .chain(sections.into_iter().filter_map(|(is_other, phrase)| is_other.then_some(phrase)))
        .collect()
}

/// The improvements of a photo, and the masks it has besides.
struct Improvements<'a> {
    laid: [Option<Laid>; 2],
    others: Vec<&'a Mask>,
}

impl<'a> Improvements<'a> {
    fn of(stage: &'a Stage) -> Self {
        let laid = [Improved::Sky, Improved::Subject]
            .map(|improved| improvement_in(&stage.masks, improved, stage.colour.base));
        let is_own = |index| laid.iter().flatten().any(|laid| laid.masks.contains(&index));
        let others =
            stage.masks.iter().enumerate().filter_map(|(index, mask)| (!is_own(index)).then_some(mask)).collect();
        Self { laid, others }
    }

    /// Whether the one in this `place` is as it was, though its masks may have other numbers for another light.
    fn keep(&self, before: &Self, place: usize) -> bool {
        let told = |one: &Option<Laid>| one.as_ref().map(|one| (one.improvement, one.strength, one.subject.clone()));
        told(&self.laid[place]) == told(&before.laid[place])
    }

    /// What changed about them, nothing when other masks changed as well.
    fn phrases_since(&self, before: &Self) -> Vec<Phrase> {
        if before.others != self.others {
            return Vec::new();
        }
        let of = |laid: &Laid| kind_of_subject(laid.subject.kind, false);
        let changed = |place: usize| match (&before.laid[place], &self.laid[place]) {
            _ if self.keep(before, place) => None,
            (_, Some(now)) => Some(Phrase::Improved(of(now), now.improvement, now.strength)),
            (was, None) => was.as_ref().map(|was| Phrase::ImprovementRemoved(of(was), was.improvement)),
        };
        (0..self.laid.len()).filter_map(changed).collect()
    }
}

/// What changed about the masks.
fn mask_phrases(before: &Stage, after: &Stage) -> Vec<Phrase> {
    let (were, are) = (Improvements::of(before), Improvements::of(after));
    let improved = are.phrases_since(&were);
    if !improved.is_empty() {
        return improved;
    }
    let is_kept = |index: usize| {
        let has_it = |laid: &Option<Laid>| laid.as_ref().is_some_and(|laid| laid.masks.contains(&index));
        (0..are.laid.len()).any(|place| has_it(&are.laid[place]) && are.keep(&were, place))
    };
    let is_from_elsewhere = before.colour.base != after.colour.base;
    let (before, after) = (&before.masks, &after.masks);
    if after.len() > before.len() {
        return (before.len()..after.len())
            .filter_map(|index| mask_name(after, index))
            .map(Phrase::MaskAdded)
            .collect();
    }
    if after.len() < before.len() {
        let mut left = after.iter().peekable();
        let removed = (0..before.len()).filter(|index| left.next_if(|mask| **mask == before[*index]).is_none());
        return removed
            .take(before.len() - after.len())
            .filter_map(|index| mask_name(before, index))
            .map(Phrase::MaskRemoved)
            .collect();
    }
    let is_relit =
        |mask: &Mask, setting: Setting| is_from_elsewhere && is_of_light(setting, mask_amount(mask, setting));
    let changed = after
        .iter()
        .zip(before)
        .enumerate()
        .filter(|(index, _)| !is_kept(*index))
        .filter(|(_, (mask, was))| mask != was || MASK_SETTINGS.into_iter().any(|setting| is_relit(mask, setting)));
    changed
        .filter_map(|(index, (mask, was))| Some((mask_name(after, index)?, mask, was)))
        .flat_map(|(name, mask, was)| {
            let amounts: Vec<_> = MASK_SETTINGS
                .into_iter()
                .map(|setting| (setting, mask_amount(mask, setting), mask_amount(was, setting)))
                .filter(|(setting, now, before)| (now - before).abs() > 0.0 || is_relit(mask, *setting))
                .map(|(setting, now, _)| Phrase::MaskAmount(name, setting, now))
                .collect();
            if amounts.is_empty() { shape_phrases(name, &was.parts, &mask.parts) } else { amounts }
        })
        .collect()
}

/// What changed about the shapes of a mask that does the same to light and colour as before.
fn shape_phrases(name: MaskName, before: &[MaskPart], after: &[MaskPart]) -> Vec<Phrase> {
    if let Some(added @ [_, ..]) = after.get(before.len()..) {
        return added.iter().map(|part| Phrase::ShapeAdded(name, joining_of(part), kind_of_part(part))).collect();
    }
    let gone = before.len() - after.len();
    if gone == 0 {
        return vec![Phrase::MaskChanged(name)];
    }
    let first = after.iter().zip(before).take_while(|(part, was)| part == was).count();
    before[first..][..gone].iter().map(|part| Phrase::ShapeRemoved(name, kind_of_part(part))).collect()
}

/// What changed about the spots and about the eyes.
fn retouching_phrases(before: &Retouching, after: &Retouching) -> impl Iterator<Item = Phrase> {
    let spots = (before.spots != after.spots).then(|| match after.spots.len().cmp(&before.spots.len()) {
        Ordering::Greater => Phrase::SpotsAdded(after.spots.len() - before.spots.len()),
        Ordering::Less => Phrase::SpotsRemoved(before.spots.len() - after.spots.len()),
        Ordering::Equal => Phrase::SpotChanged,
    });
    let eyes = (before.eyes != after.eyes).then(|| match after.eyes.len().cmp(&before.eyes.len()) {
        Ordering::Greater => Phrase::EyesAdded(after.eyes.len() - before.eyes.len()),
        Ordering::Less => Phrase::EyesRemoved(before.eyes.len() - after.eyes.len()),
        Ordering::Equal => Phrase::EyeChanged,
    });
    spots.into_iter().chain(eyes)
}

/// What each of the `stages` of a photo of `size` pixels as displayed changed in the one before; the first of them
/// changed nothing.
#[must_use]
pub fn words_of(stages: &[Stage], size: (u32, u32)) -> Vec<Words> {
    let words = |index: usize| {
        let before = &stages[index.saturating_sub(1)];
        Words::of_change(before, &stages[index], measured(size), None, &[])
    };
    (0..stages.len()).map(words).collect()
}

fn measured((width, height): (u32, u32)) -> Size {
    Size { width: f64::from(width.max(1)), height: f64::from(height.max(1)) }
}

/// As [`versions`] from the entries as JSON; none when it is not.
#[must_use]
pub fn history_of(entries: &str, size: (u32, u32), subjects: Subjects) -> Vec<Version> {
    versions(&serde_json::from_str::<Vec<Value>>(entries).unwrap_or_default(), size, subjects)
}

/// The saved edits of a photo of `size` pixels as displayed, from the entries of its history as the server
/// sends them and in their order, for an app that does this with `subjects`. What cannot be read of one is left out.
pub fn versions(entries: &[Value], size: (u32, u32), subjects: Subjects) -> Vec<Version> {
    let size = measured(size);
    let mut versions: Vec<Version> = Vec::new();
    for entry in entries {
        let text = |name: &str| entry.get(name).and_then(Value::as_str);
        let before = versions.last().map_or_else(Stage::original, |version| version.stage.clone());
        let after = Stage::sent(entry.get("edit"), entry.get("style"), subjects);
        let action = text("action").unwrap_or_default();
        let words = match action {
            "copied" => {
                let style = after.colour.style.as_ref();
                Words::one(style.map_or(Phrase::Copied, |style| Phrase::CopiedStyle(StyleWords::of(style))))
            }
            "reset" => Words::one(Phrase::Reset),
            "undone" => Words::one(Phrase::Undone),
            "takenOver" => Words::one(Phrase::TakenOver),
            _ => {
                let earlier = if action == "edited" { versions.as_slice() } else { &[] };
                Words::of_change(&before, &after, size, text("name"), earlier)
            }
        };
        versions.push(Version {
            id: entry.get("id").and_then(Value::as_i64).unwrap_or_default(),
            words,
            stage: after,
            author: entry.pointer("/author/name").and_then(Value::as_str).map(str::to_owned),
            created_at: text("createdAt")
                .and_then(|time| OffsetDateTime::parse(time, &Rfc3339).ok())
                .map_or(0, OffsetDateTime::unix_timestamp),
            undone: entry.get("undone").and_then(Value::as_bool).unwrap_or_default(),
            name: text("version").map(str::to_owned),
            steps: steps(entry.get("steps"), before, size, subjects),
        });
    }
    versions
}

fn steps(steps: Option<&Value>, mut before: Stage, size: Size, subjects: Subjects) -> Vec<(Words, Stage)> {
    let steps = steps.and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if steps.len() < 2 {
        return Vec::new();
    }
    let mut told = Vec::new();
    for step in steps {
        let after = Stage::sent(step.get("edit"), step.get("style"), subjects);
        let words = Words::of_change(&before, &after, size, step.get("name").and_then(Value::as_str), &[]);
        told.push((words, after.clone()));
        before = after;
    }
    told
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Exposing, MaskSubject, PROCESS, SubjectKind};
    use serde_json::json;

    use elea_color::{Base, Space};

    use super::*;
    use crate::improvements::with_improvement;
    use crate::masks::{moved_to, new_circle, new_gradient, with_further, with_mask_amount};
    use crate::settings::tests::{dust, eye, settings};
    use crate::{Ratio, Tilt};

    const SIZE: Size = Size { width: 3000.0, height: 2000.0 };

    fn start() -> Draft {
        Draft::of(&PhotoEdit::none(), SIZE)
    }

    fn sent(adjustments: &Value) -> Value {
        json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "adjustments": adjustments,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        })
    }

    fn adjusted(adjustments: &Value) -> Stage {
        Stage::sent(Some(&sent(adjustments)), None, Subjects::Unknown)
    }

    fn lying(draft: Draft) -> Stage {
        Stage { geometry: draft.edit(SIZE), ..Stage::original() }
    }

    fn words(before: &Stage, after: &Stage) -> Vec<Phrase> {
        let Words { phrases, more } = Words::of_change(before, after, SIZE, None, &[]);
        assert_eq!(more, 0);
        phrases
    }

    fn style(change: impl FnOnce(&mut StyleWords)) -> StyleWords {
        let mut style = StyleWords {
            preset: None,
            look: None,
            is_imported: false,
            is_correction: false,
            strength: 100.0,
            exact: false,
        };
        change(&mut style);
        style
    }

    #[test]
    fn states_with_other_spots_and_eyes_are_not_the_same() {
        for further in [json!({ "retouch": [dust()] }), json!({ "eyes": [eye(0.4)] })] {
            let retouching = settings(&further).retouching();
            let (plain, retouched) = (Stage::original(), Stage::original().with_retouching(retouching));
            assert!(!plain.is_same(&retouched) && retouched.is_same(&retouched));
            assert_eq!(words(&retouched, &plain), [Phrase::Reset]);
        }
    }

    #[test]
    fn eyes_that_came_and_went_are_counted() {
        let dark = |places: &[f64]| {
            let eyes = places.iter().map(|at| eye(*at)).collect::<Vec<_>>();
            Stage::original().with_retouching(settings(&json!({ "eyes": eyes })).retouching())
        };
        assert_eq!(words(&Stage::original(), &dark(&[0.2, 0.3])), [Phrase::EyesAdded(2)]);
        assert_eq!(words(&dark(&[0.2, 0.3]), &dark(&[0.3])), [Phrase::EyesRemoved(1)]);
        assert_eq!(words(&dark(&[0.2]), &dark(&[0.3])), [Phrase::EyeChanged]);
        let mut both = dark(&[0.2]);
        both.retouching.spots = settings(&json!({ "retouch": [dust()] })).retouching().spots;
        assert_eq!(words(&Stage::original(), &both), [Phrase::SpotsAdded(1), Phrase::EyesAdded(1)]);
    }

    #[test]
    fn amounts_are_named_with_their_new_value_and_the_rest_is_counted() {
        let original = Stage::original();
        assert_eq!(words(&original, &adjusted(&json!({ "exposure": 0.4 }))), [Phrase::Amount(Setting::Exposure, 0.4)]);
        let both = adjusted(&json!({ "contrast": -20, "tint": 3 }));
        assert_eq!(words(&both, &adjusted(&json!({ "tint": 3 }))), [Phrase::Amount(Setting::Contrast, 0.0)]);
        let many = adjusted(&json!({
            "exposure": 1, "contrast": 5, "tint": 5, "grading": { "balance": 5 }, "ranges": { "red": { "hue": 5 } },
        }));
        let told = Words::of_change(&original, &many, SIZE, None, &[]);
        let phrases = vec![Phrase::Amount(Setting::Exposure, 1.0), Phrase::Amount(Setting::Contrast, 5.0)];
        assert_eq!(told, Words { phrases, more: 3 });
        let detail = [("texture", Setting::Texture), ("clarity", Setting::Clarity), ("dehaze", Setting::Dehaze)];
        for (name, setting) in detail {
            assert_eq!(words(&original, &adjusted(&json!({ name: -7 }))), [Phrase::Amount(setting, -7.0)]);
        }
        let (dark, wide) = (json!({ "amount": -30 }), json!({ "amount": -30, "midpoint": 80 }));
        let [dark, wide] = [dark, wide].map(|vignette| adjusted(&json!({ "vignette": vignette })));
        for (before, after) in [(&original, &dark), (&dark, &wide)] {
            assert_eq!(words(before, after), [Phrase::Amount(Setting::Vignette, -30.0)]);
        }
        let rough = adjusted(&json!({ "grain": { "amount": 30, "roughness": 80 } }));
        assert_eq!(words(&original, &rough), [Phrase::Amount(Setting::Grain, 30.0)]);
        assert_eq!(words(&rough, &adjusted(&json!({ "grain": { "amount": 30 } }))), words(&original, &rough));
        let clean = adjusted(&json!({ "sharpness": { "amount": 40 }, "noise": 20 }));
        let wide = adjusted(&json!({ "sharpness": { "amount": 40, "radius": 2 }, "noise": 20 }));
        let sharpness = Phrase::Amount(Setting::Sharpness, 40.0);
        assert_eq!(words(&original, &clean), [sharpness.clone(), Phrase::Amount(Setting::Noise, 20.0)]);
        assert_eq!(words(&clean, &wide), [sharpness]);
        let colour = adjusted(&json!({ "colorNoise": 25 }));
        assert_eq!(words(&original, &colour), [Phrase::Amount(Setting::ColorNoise, 25.0)]);
        let bent = adjusted(&json!({ "curves": { "red": [{ "x": 0, "y": 9 }, { "x": 255, "y": 255 }] } }));
        assert_eq!(words(&original, &bent), [Phrase::Curve]);
        assert_eq!(words(&adjusted(&json!({ "exposure": 1 })), &original), [Phrase::Reset]);
        assert_eq!(words(&original, &original), [Phrase::Nothing]);
    }

    #[test]
    fn masks_are_named_by_their_kind_and_number_and_what_changed_about_one() {
        let line = new_gradient(&PhotoEdit::none(), (3000, 2000));
        let round = new_circle(&PhotoEdit::none(), (3000, 2000));
        let masked = |masks: &[&Mask]| {
            let masks = masks.iter().map(|mask| (*mask).clone()).collect();
            Stage::new(PhotoEdit::none(), Colour::default()).with_masks(masks)
        };
        let gradient = |number| MaskName { kind: MaskKind::Gradient, number };
        let circle = MaskName { kind: MaskKind::Circle, number: 1 };
        let original = Stage::original();
        assert_eq!(words(&original, &masked(&[&line])), [Phrase::MaskAdded(gradient(1))]);
        assert_eq!(
            words(&masked(&[&line, &round]), &masked(&[&line, &round, &line])),
            [Phrase::MaskAdded(gradient(2))]
        );
        assert_eq!(
            words(&masked(&[&line, &round, &line]), &masked(&[&round, &line])),
            [Phrase::MaskRemoved(gradient(1))]
        );
        assert_eq!(words(&masked(&[&line, &round]), &masked(&[&line])), [Phrase::MaskRemoved(circle)]);

        let strong = with_mask_amount(with_mask_amount(round.clone(), Setting::Exposure, 1.0), Setting::Clarity, -20.0);
        assert_eq!(
            words(&masked(&[&line, &round]), &masked(&[&line, &strong])),
            [Phrase::MaskAmount(circle, Setting::Exposure, 1.0), Phrase::MaskAmount(circle, Setting::Clarity, -20.0)]
        );
        let moved = with_mask_amount(moved_to(strong.clone(), [0.1, 0.1]), Setting::Clarity, 0.0);
        assert_eq!(words(&masked(&[&strong]), &masked(&[&moved])), [Phrase::MaskAmount(circle, Setting::Clarity, 0.0)]);
        let inverted = Mask { inverted: true, ..line.clone() };
        assert_eq!(words(&masked(&[&line]), &masked(&[&inverted])), [Phrase::MaskChanged(gradient(1))]);
        let combined =
            with_further(with_further(line.clone(), round.clone(), Joining::Subtract), line.clone(), Joining::Add);
        let name = gradient(1);
        let added = [
            Phrase::ShapeAdded(name, Joining::Subtract, MaskKind::Circle),
            Phrase::ShapeAdded(name, Joining::Add, MaskKind::Gradient),
        ];
        assert_eq!(words(&masked(&[&line]), &masked(&[&combined])), added);
        let without = Mask { parts: combined.parts[1..].to_vec(), ..combined.clone() };
        assert_eq!(words(&masked(&[&combined]), &masked(&[&without])), [Phrase::ShapeRemoved(name, MaskKind::Circle)]);
        let shorter = Mask { parts: combined.parts[..1].to_vec(), ..combined.clone() };
        assert_eq!(
            words(&masked(&[&combined]), &masked(&[&shorter])),
            [Phrase::ShapeRemoved(name, MaskKind::Gradient)]
        );
        let other = Mask { parts: vec![combined.parts[1].clone(), combined.parts[0].clone()], ..combined.clone() };
        assert_eq!(words(&masked(&[&combined]), &masked(&[&other])), [Phrase::MaskChanged(name)]);
        assert_eq!(words(&masked(&[&line]), &original), [Phrase::Reset]);
        let tinted = Stage { colour: adjusted(&json!({ "tint": 3 })).colour, ..masked(&[]) };
        assert_eq!(words(&Stage { masks: vec![line], ..tinted.clone() }, &tinted), [Phrase::MaskRemoved(gradient(1))]);
    }

    #[test]
    fn an_improvement_is_told_instead_of_all_its_masks_do() {
        let line = with_mask_amount(new_gradient(&PhotoEdit::none(), (3000, 2000)), Setting::Contrast, 20.0);
        let of = |kind| MaskSubject { map: "5b".repeat(32), kind };
        let laid = |base, improvements: &[(Improvement, u8, SubjectKind)]| {
            let masks = improvements.iter().fold(vec![line.clone()], |masks, (improvement, strength, kind)| {
                with_improvement(&masks, Some((*improvement, *strength)), &of(*kind), base).expect("there is room")
            });
            Stage::new(PhotoEdit::none(), Colour::default().starting_from(base)).with_masks(masks)
        };
        let evening = (Improvement::Evening, 60, SubjectKind::Sky);
        let brighter = (Improvement::Brighter, 45, SubjectKind::Everyone);
        let [none, sky, both] = [&[][..], &[evening], &[evening, brighter]].map(|all| laid(Base::Picture, all));
        let told = || Phrase::Improved(MaskKind::Sky, Improvement::Evening, 60);
        assert_eq!(words(&none, &sky), [told()]);
        assert_eq!(words(&sky, &none), [Phrase::ImprovementRemoved(MaskKind::Sky, Improvement::Evening)]);
        assert_eq!(words(&none, &both), [told(), Phrase::Improved(MaskKind::Everyone, Improvement::Brighter, 45)]);
        let person = laid(Base::Picture, &[evening, (Improvement::Brighter, 45, SubjectKind::Person)]);
        assert_eq!(words(&both, &person), [Phrase::Improved(MaskKind::Person, Improvement::Brighter, 45)]);

        // What is done by hand is told as what it is.
        let gradient = MaskName { kind: MaskKind::Gradient, number: 1 };
        let mut moved = sky.clone();
        moved.masks[0] = with_mask_amount(moved.masks[0].clone(), Setting::Contrast, 30.0);
        assert_eq!(words(&sky, &moved), [Phrase::MaskAmount(gradient, Setting::Contrast, 30.0)]);
        let half = Stage { masks: sky.masks[..2].to_vec(), ..sky.clone() };
        let around = MaskName { kind: MaskKind::AroundSky, number: 1 };
        assert_eq!(words(&sky, &half), [Phrase::MaskRemoved(around)]);

        // Its temperatures have other numbers there, but it is the same.
        let lit = laid(Base::Light, &[evening]);
        assert_ne!(lit.masks, sky.masks);
        assert_eq!(words(&sky, &lit), [Phrase::Nothing]);
    }

    #[test]
    fn what_looks_different_from_another_base_is_told() {
        let masks = |temperature| {
            let round = new_circle(&PhotoEdit::none(), (3000, 2000));
            vec![with_mask_amount(round.clone(), Setting::Temperature, temperature), round]
        };
        let warm = adjusted(&json!({ "temperature": 20, "exposure": 1, "contrast": 4 })).with_masks(masks(5.0));
        let lit = Stage { colour: warm.colour.clone().starting_from(Base::Light), ..warm.clone() };
        assert!(!warm.is_same(&lit) && lit.colour.base == Base::Light);
        let circle = MaskName { kind: MaskKind::Circle, number: 1 };
        let told = [Phrase::Amount(Setting::Temperature, 20.0), Phrase::MaskAmount(circle, Setting::Temperature, 5.0)];
        assert_eq!(words(&warm, &lit), told);
        assert_eq!(words(&lit, &warm), told);
        let darker = |stage: &Stage| {
            let colour = stage.colour.clone().with_amount(Setting::Exposure, -1.0, Exposing::First(None));
            Stage { colour, masks: Vec::new(), ..stage.clone() }
        };
        let both =
            [Setting::Exposure, Setting::Temperature].map(|setting| setting.of(&darker(&lit).colour.adjustments));
        assert_eq!(
            words(&darker(&warm), &darker(&lit)),
            [Phrase::Amount(Setting::Exposure, both[0]), Phrase::Amount(Setting::Temperature, both[1])]
        );
    }

    #[test]
    fn an_edit_from_the_light_can_be_gone_back_to_as_it_is() {
        let mut edit = sent(&json!({ "temperature": 90 }));
        edit["raw"] = json!(1);
        let mut later = edit.clone();
        later["raw"] = json!(2);
        let entry = |edit: &Value| json!({ "id": 1, "action": "edited", "createdAt": "soon", "edit": edit });
        let versions = versions(&[entry(&edit), entry(&later)], (3000, 2000), Subjects::Unknown);
        assert_eq!(versions.iter().map(|version| version.stage.is_known).collect::<Vec<_>>(), [true, false]);
        assert_eq!(versions[0].words, Words::one(Phrase::Amount(Setting::Temperature, 90.0)));
        assert_eq!(json!(versions[0].stage.settings(None))["raw"], 1);
        let mut editor = super::super::Editor::of((3000, 2000));
        editor.go_back_to(&versions[0].stage);
        assert_eq!((editor.base(), editor.amount(Setting::Temperature)), (Base::Light, 90.0));
        editor.go_back_to(&versions[1].stage);
        assert_eq!(editor.stage(), 1, "a later version made it");

        // Its tile is as warm as the temperature is on the picture.
        let room = Darkroom::new(Image { width: 40, height: 40, pixels: vec![120; 40 * 40 * 4] });
        let lut = |adjustments: &Adjustments| crate::draw::lut(adjustments, None, Space::Srgb, 17).map(Arc::new);
        let tile = |stage: &Stage| stage.tile(&room, 10, lut).expect("a tile").pixels[..3].to_vec();
        let (lit, colour) = (&versions[0].stage, &versions[0].stage.colour);
        let picture = Stage { colour: colour.clone().starting_from(Base::Picture), ..lit.clone() };
        assert!(tile(lit)[2] < tile(&picture)[2]);
    }

    #[test]
    fn a_tile_shows_the_masks_of_its_time() {
        let picture = Image { width: 80, height: 80, pixels: vec![120; 80 * 80 * 4] };
        let room = Darkroom::new(picture);
        let lut = |adjustments: &Adjustments| crate::draw::lut(adjustments, None, Space::Srgb, 17).map(Arc::new);
        let round = with_mask_amount(new_circle(&PhotoEdit::none(), (80, 80)), Setting::Exposure, 2.0);
        let stage = Stage::original().with_masks(vec![round]);
        let [plain, masked] = [&Stage::original(), &stage].map(|stage| stage.tile(&room, 20, lut).expect("a tile"));
        let at = |tile: &Image, index: usize| tile.pixels.as_chunks::<4>().0[index][0];
        assert!(at(&masked, 210) > at(&plain, 210) + 40 && at(&masked, 0) == at(&plain, 0));
    }

    #[test]
    fn a_style_is_named_with_its_strength_and_so_is_what_was_changed_under_it() {
        let own = json!({ "contrast": 5.0 });
        let laid = |adjustments: Value, name: Option<&str>, strength: f64, exact: bool| {
            let style = serde_json::from_value(json!({
                "adjustments": adjustments, "name": name, "strength": strength, "exact": exact, "own": own,
                "fitted": { "contrast": 5.0, "exposure": 0.8 },
            }))
            .expect("a style");
            Stage { colour: adjusted(&own).colour.with_style(Some(style)), ..Stage::original() }
        };
        let (plain, look) = (adjusted(&own), json!({ "look": { "name": "dusk", "strength": 100.0 } }));
        let dusk = laid(look.clone(), None, 100.0, false);
        let is_dusk = |style: &mut StyleWords| style.look = Some("dusk".to_owned());
        assert_eq!(
            words(&plain, &laid(json!({}), None, 30.0, false)),
            [Phrase::Style(style(|style| (style.is_correction, style.strength) = (true, 30.0)))]
        );
        assert_eq!(words(&plain, &dusk), [Phrase::Style(style(is_dusk))]);
        assert_eq!(words(&dusk, &plain), [Phrase::StyleRemoved]);
        let exact = style(|style| {
            is_dusk(style);
            style.exact = true;
        });
        assert_eq!(words(&dusk, &laid(look, None, 100.0, true)), [Phrase::Style(exact)]);
        let warm = style(|style| (style.preset, style.strength) = (Some("Warm".to_owned()), 40.0));
        assert_eq!(words(&dusk, &laid(json!({ "tint": 5.0 }), Some("Warm"), 40.0, false)), [Phrase::Style(warm)]);
        let brighter = |process| {
            let colour = dusk.colour.clone().with_amount(Setting::Exposure, 1.0, Exposing::First(process));
            Stage { colour, ..dusk.clone() }
        };
        for (before, after) in [(&dusk, &brighter(None)), (&brighter(None), &brighter(Some(PROCESS)))] {
            assert_eq!(words(before, after), [Phrase::Amount(Setting::Exposure, 1.0)]);
        }

        // Without a style beside it, as from before there were any.
        let bought = adjusted(&json!({ "look": { "name": "Bought", "lut": "a".repeat(64), "strength": 60.0 } }));
        let bought_words = style(|style| {
            (style.look, style.is_imported, style.strength) = (Some("Bought".to_owned()), true, 60.0);
        });
        assert_eq!(words(&Stage::original(), &bought), [Phrase::Style(bought_words)]);
    }

    #[test]
    fn turning_mirroring_and_straightening_are_told_from_the_crop_that_goes_along() {
        let original = Stage::original();
        let cropped = start().with_ratio(SIZE, Ratio::FourToThree).expect("a crop");
        assert_eq!(words(&original, &lying(cropped)), [Phrase::CroppedTo(4, 3)]);
        assert_eq!(words(&lying(cropped), &lying(cropped.turned(1))), [Phrase::Turned]);
        assert_eq!(words(&lying(cropped), &lying(cropped.mirrored())), [Phrase::Mirrored]);
        assert_eq!(words(&lying(cropped), &lying(cropped.turned(3).mirrored())), [Phrase::Mirrored, Phrase::Turned]);
        assert_eq!(words(&original, &lying(cropped.turned(1))), [Phrase::Turned, Phrase::CroppedTo(3, 4)]);

        let tilted = start().straightened(SIZE, 2.5);
        assert_eq!(words(&original, &lying(tilted)), [Phrase::Straightened(2.5)]);
        let square = tilted.with_ratio(SIZE, Ratio::Square).expect("a crop");
        assert_eq!(words(&original, &lying(square)), [Phrase::Straightened(2.5), Phrase::CroppedTo(1, 1)]);
        let coloured = adjusted(&json!({ "tint": 1 }));
        let both = Stage { geometry: tilted.edit(SIZE), ..coloured.clone() };
        assert_eq!(words(&both, &coloured), [Phrase::StraightenedNot]);
        assert_eq!(words(&lying(tilted), &lying(tilted.straightened(SIZE, 1.0))), [Phrase::Straightened(1.0)]);

        let crop = CropArea { left: 0.1, top: 0.1, width: 0.5, height: 0.2 };
        let narrow = Stage { geometry: PhotoEdit { crop, ..PhotoEdit::none() }, ..Stage::original() };
        assert_eq!(words(&original, &narrow), [Phrase::Cropped]);
        let named = Words::of_change(&original, &narrow, SIZE, Some("Portrait"), &[]);
        assert_eq!(named.phrases, [Phrase::Preset("Portrait".to_owned()), Phrase::Cropped]);
    }

    #[test]
    fn a_perspective_is_told_as_the_photo_shows_it_and_not_the_crop_it_takes() {
        let tilted = start().tilted(SIZE, Tilt::Vertical, 40.0);
        let told = |vertical, horizontal| Phrase::Perspective(Perspective { vertical, horizontal });
        assert_eq!(words(&Stage::original(), &lying(tilted)), [told(40.0, 0.0)]);
        assert_eq!(words(&lying(tilted), &lying(tilted.turned(1).mirrored())), [Phrase::Mirrored, Phrase::Turned]);
        let both = tilted.turned(1).tilted(SIZE, Tilt::Vertical, 10.0);
        assert_eq!(words(&lying(tilted), &lying(both)), [Phrase::Turned, told(10.0, -40.0)]);
        let coloured = adjusted(&json!({ "tint": 1 }));
        let both = Stage { geometry: tilted.edit(SIZE), ..coloured.clone() };
        assert_eq!(words(&both, &coloured), [Phrase::PerspectiveNot]);
    }

    #[test]
    fn saved_versions_follow_from_one_another() {
        let first = sent(&json!({ "exposure": 1, "contrast": 10 }));
        let tinted = sent(&json!({ "tint": 5 }));
        let entry = |id: i64, action: &str, edit: &Value| {
            json!({
                "id": id, "action": action, "name": null, "author": { "id": "u", "name": "Anna" }, "steps": [],
                "createdAt": format!("2026-12-0{id}T10:00:00Z"), "edit": edit, "style": null, "undone": false,
            })
        };
        let mut entries = vec![
            entry(1, "edited", &first),
            entry(2, "edited", &sent(&json!({ "contrast": 10 }))),
            entry(3, "undone", &first),
            entry(4, "reset", &Value::Null),
            entry(5, "edited", &first),
            entry(6, "styled", &tinted),
            entry(7, "copied", &first),
            entry(8, "takenOver", &tinted),
        ];
        entries[0]["steps"] = json!([{ "edit": sent(&json!({ "exposure": 1 })) }, { "edit": first }]);
        entries[1]["steps"] = json!([{ "edit": sent(&json!({ "contrast": 10 })) }]);
        entries[5]["name"] = json!("Cold");
        entries[7]["author"] = Value::Null;
        entries[4]["version"] = json!("Bright");
        let versions = versions(&entries, (3000, 2000), Subjects::Unknown);
        let told: Vec<_> = versions.iter().flat_map(|version| version.words.phrases.clone()).collect();
        assert_eq!(
            told,
            [
                Phrase::Amount(Setting::Exposure, 1.0),
                Phrase::Amount(Setting::Contrast, 10.0),
                Phrase::Amount(Setting::Exposure, 0.0),
                Phrase::Undone,
                Phrase::Reset,
                // The later one of two alike, of the 3rd of December.
                Phrase::Back(versions[2].created_at),
                Phrase::Preset("Cold".to_owned()),
                Phrase::Copied,
                Phrase::TakenOver,
            ]
        );
        assert_eq!(versions[1].created_at - versions[0].created_at, 86_400);
        assert_eq!(versions[0].steps.len(), 2);
        assert!(versions[1].steps.is_empty(), "a single step says nothing its version does not");
        assert!(versions[3].stage.is_same(&Stage::original()));
        assert_eq!((versions[0].author.as_deref(), &versions[7].author), (Some("Anna"), &None));
        assert_eq!((&versions[3].name, versions[4].name.as_deref()), (&None, Some("Bright")));
    }

    #[test]
    fn a_subject_is_told_of_to_an_app_that_draws_it() {
        let mut edit = sent(&json!({}));
        edit["masks"] = json!([
            { "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": 1.0 } },
            { "subject": { "map": "0a".repeat(32) }, "inverted": true, "adjustments": { "exposure": -1.0 } },
        ]);
        let entry = json!({ "id": 1, "action": "edited", "createdAt": "soon", "edit": edit });
        let first = |subjects| versions(std::slice::from_ref(&entry), (3000, 2000), subjects).remove(0);
        let told = first(Subjects::All);
        let names = [MaskKind::Subject, MaskKind::Background].map(|kind| MaskName { kind, number: 1 });
        assert_eq!((told.stage.is_known, told.words.phrases), (true, names.map(Phrase::MaskAdded).to_vec()));
        let left = first(Subjects::Unknown);
        assert_eq!((left.stage.is_known, left.words), (false, Words::one(Phrase::Unknown)));

        edit["masks"][1]["subject"] = json!({ "map": "5b".repeat(32), "kind": "sky" });
        let entry = json!({ "id": 1, "action": "edited", "createdAt": "soon", "edit": edit });
        let first = |subjects| versions(std::slice::from_ref(&entry), (3000, 2000), subjects).remove(0);
        let names = [MaskKind::Subject, MaskKind::AroundSky].map(|kind| MaskName { kind, number: 1 });
        assert_eq!(first(Subjects::All).words.phrases, names.map(Phrase::MaskAdded));
    }

    #[test]
    fn what_only_a_later_version_knows_is_told_and_nobody_goes_back_to_it() {
        let mut leaning = sent(&json!({}));
        leaning["lens"] = json!(3);
        let mut hazy = sent(&json!({ "haze": 5 }));
        hazy["quarterTurns"] = json!(1);
        let entry = |edit: &Value| json!({ "id": 1, "action": "magic", "createdAt": "soon", "edit": edit });
        let versions =
            versions(&[entry(&leaning), entry(&json!("odd")), entry(&hazy)], (3000, 2000), Subjects::Unknown);
        assert_eq!(versions.iter().map(|version| version.stage.is_known).collect::<Vec<_>>(), [false, false, true]);
        assert_eq!(versions[0].words, Words::one(Phrase::Unknown));
        assert_eq!(versions[1].words, Words::one(Phrase::Unknown));
        assert_eq!((&versions[2].words.phrases[..], versions[2].created_at), (&[Phrase::Turned][..], 0));

        let mut editor = super::super::Editor::of((3000, 2000));
        editor.go_back_to(&versions[0].stage);
        assert!(!editor.state().can_undo);
        editor.go_back_to(&versions[2].stage);
        editor.turn(1);
        let (edit, _) = editor.result(None);
        assert_eq!(edit.expect("an edit").colour()[0], json!({ "haze": 5 }), "it stays to the last digit");
    }
}
