//! Edits of photos: what their numbers mean, so that every client draws the same picture as the server.

use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::adjustments::{Adjustments, Look, strict};
use crate::eyes::{self, RedEye};
use crate::masks::{self, Mask};
use crate::perspective::{self, Perspective, Projection};
use crate::process::settle;
use crate::retouch::{self, RetouchSpot};
use crate::sensor::RAW_PROCESS;

/// The furthest a photo is straightened either way, in degrees.
pub const MAX_STRAIGHTEN: f64 = 45.0;
/// The fewest pixels a crop keeps per side, or all of a side that is shorter.
pub const MIN_CROP: f64 = 64.0;
/// How far a crop may reach over the edge, in parts of a side: clients may know the size of a photo only from its
/// preview, whose rounded sides have a slightly different ratio.
const TOLERANCE: f64 = 0.002;

/// How a photo is shown instead of the file it is made from. The file never changes.
///
/// The picture starts as the file is displayed: after its EXIF orientation, `W` x `H` pixels, with the spots of `retouch`
/// in place of what they cover and then the `eyes` no longer red. These steps follow, in this order:
///
/// 1. `perspective` shows it as if the camera had not been tilted.
/// 2. `mirrored` flips it left to right.
/// 3. `quarterTurns` turns it clockwise by that many quarters. It is now `w` x `h` pixels: `H` x `W` after an odd
///    number of quarters, `W` x `H` otherwise.
/// 4. `straighten` turns it clockwise by that many degrees around its centre, inside a frame that stays `w` x `h`: with
///    `t` the angle, the point `(x, y)` of the result shows the point `(w/2 + X cos t + Y sin t, h/2 - X sin t + Y cos t)`
///    of the picture before, where `X = x - w/2`, `Y = y - h/2`, `x` goes right and `y` down.
/// 5. `crop` cuts out a part, in fractions of `w` and `h`.
///
/// The result is `max(1, round(crop.width w))` x `max(1, round(crop.height h))` pixels and starts at the pixel
/// `round(crop.left w)`, `round(crop.top h)`, moved left or up as far as it would end outside the frame; halves round
/// up. Without `perspective` and `straighten` the pixels are copied as they are. With them, each is sampled at its centre
/// with a bicubic filter, which covers more of the photo where that gets smaller, and where rounding reaches over the
/// edge of the photo, its outermost pixels are repeated.
///
/// `adjustments` and those of the `masks` change light and colour, as the crate `elea-color` defines: a vignette and
/// grain on the result, everything else as if it came before the first step, on what the spots and eyes left.
///
/// `edit-cases.json` beside this crate's manifest holds edits with what single pixels of them show, to test a client's
/// drawing against, and `perspective-cases.json` those with a perspective.
///
/// Later versions add further settings. A client that finds one it does not know cannot draw the photo itself and
/// shows the server's rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoEdit {
    pub mirrored: bool,
    /// 0 to 3, clockwise.
    #[schema(maximum = 3)]
    pub quarter_turns: u8,
    /// -45 to 45 degrees, clockwise.
    pub straighten: f64,
    /// Lies within the photo as turned and straightened, corners included, and keeps at least 64 pixels per side.
    pub crop: CropArea,
    /// Left out when there is none. A request that leaves it out for a photo that has one is refused, as it comes from
    /// a client that does not know of it: one that takes it away says so with an empty one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub perspective: Option<Perspective>,
    /// Light and colour, left out when they are as in the file.
    #[serde(default, skip_serializing_if = "Adjustments::is_empty")]
    #[schema(required = false)]
    pub adjustments: Adjustments,
    /// Parts of the photo with further light and colour, at most eight, whose order does not matter. As with the
    /// perspective, a request that leaves them out for a photo that has some is refused, and one that takes them away has
    /// an empty list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_items = 8)]
    pub masks: Option<Vec<Mask>>,
    /// Spots that show another part of the photo, at most a hundred, the later ones over the earlier. Leaving them out and
    /// taking them away differ as they do for masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_items = 100)]
    pub retouch: Option<Vec<RetouchSpot>>,
    /// Red pupils that are darkened, at most a hundred. Leaving them out and taking them away differ as they do for masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, max_items = 100)]
    pub eyes: Option<Vec<RedEye>>,
    /// 1 when light and colour start from the sensor data of the RAW behind the photo: `GET /api/assets/{id}/sensor-light`
    /// tells whether they can. White balance and a darker exposure then change each place of the picture as the light
    /// there does, and the temperature reaches further; everything else acts as without. The server keeps it only for an
    /// edit that asks for one of these. Where the data is missing or of no use, be it that this shows only when the edit
    /// is drawn, it takes it away for good and sets the temperatures that do the same to the picture. Leaving it out and
    /// taking it away, with 0, differ as they do for masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false, maximum = 1)]
    pub raw: Option<u8>,
}

/// A part of a picture in fractions of its width and height, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CropArea {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Whole pixels of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelArea {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// The edit of an asset and the picture made of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssetEdit {
    pub settings: PhotoEdit,
    /// Missing when nobody laid one on the photo, or it was exchanged for other light and colour since.
    pub style: Option<EditStyle>,
    pub state: EditState,
    /// The picture the asset shows now. While `state` is not `ready` it is of the settings before, and missing when
    /// there were none: then the asset shows its file as it is.
    pub rendering: Option<EditRendering>,
}

/// A look or preset that was laid on a photo, or the correction of its light and colour without one.
///
/// The photo has the adjustments `strength` percent of the way from `own` to `fitted`, where the server defines what
/// that is (`towards-cases.json` beside this crate's manifest holds examples). So the strength can still be changed, and
/// another style takes the place of this one instead of adding to it. What a user changes by hand under a style changes
/// in both `own` and `fitted`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditStyle {
    /// The look or preset itself, left out for the correction alone.
    #[serde(default, skip_serializing_if = "Adjustments::is_empty")]
    #[schema(required = false)]
    pub adjustments: Adjustments,
    /// The name of the preset, if it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether it was laid on the photo exactly as it is instead of fitted to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schema(required = false)]
    pub exact: bool,
    /// 0 to 100 percent.
    pub strength: f64,
    /// Light and colour of the photo without the style.
    #[serde(default, skip_serializing_if = "Adjustments::is_empty")]
    #[schema(required = false)]
    pub own: Adjustments,
    /// Light and colour with all of the style.
    #[serde(default, skip_serializing_if = "Adjustments::is_empty")]
    #[schema(required = false)]
    pub fitted: Adjustments,
}

impl EditStyle {
    /// All of a look or preset laid on `own` exactly as it is.
    #[must_use]
    pub fn exactly(adjustments: Adjustments, name: Option<String>, own: Adjustments) -> Self {
        let fitted = adjustments.clone().styled(&own);
        Self { adjustments, name, exact: true, strength: 100.0, own, fitted }
    }

    /// The style in the light and colour of a photo. An edit from before styles were kept beside it, or of another app,
    /// may hold a look alone, which was laid on it exactly.
    #[must_use]
    pub fn in_adjustments(adjustments: &Adjustments, kept: Option<&Self>) -> Option<Self> {
        let look = match (kept, &adjustments.look) {
            (Some(kept), _) => return Some(kept.clone()),
            (None, Some(look)) => look,
            (None, None) => return None,
        };
        let whole = Adjustments { look: Some(Look { strength: 100.0, ..look.clone() }), ..Adjustments::default() };
        let own = Adjustments { look: None, ..adjustments.clone() };
        Some(Self { strength: look.strength, ..Self::exactly(whole, None, own) })
    }

    /// The style once a user changed by hand what it had made `before` to `after`: what they changed is the same at every
    /// strength from then on, and under every other style.
    #[must_use]
    pub fn with_own_change(self, before: &Adjustments, after: &Adjustments) -> Self {
        let (own, fitted) = (self.own.with_changes(before, after), self.fitted.with_changes(before, after));
        Self { own, fitted, ..self }
    }

    /// Light and colour of the photo with the style.
    #[must_use]
    pub fn result(&self) -> Adjustments {
        self.own.towards(&self.fitted, self.strength)
    }

    /// Whether all numbers are in their ranges and `result` is what comes out, as far as another client's arithmetic
    /// tells. That looks exist is not checked.
    #[must_use]
    pub fn is_valid(&self, result: &Adjustments) -> bool {
        (0.0..=100.0).contains(&self.strength)
            && self.all().into_iter().all(Adjustments::is_valid)
            && self.result().is_nearly(result)
    }

    /// The style of a response if this version knows all there is about it.
    pub fn all_known<'de, D: Deserializer<'de>>(style: D) -> Option<Self> {
        strict_style(style).ok().flatten()
    }

    /// All settings it holds.
    #[must_use]
    pub fn all(&self) -> [&Adjustments; 3] {
        [&self.adjustments, &self.own, &self.fitted]
    }
}

/// A state of a photo that is kept under a name, to be shown again. It is one of the photo's history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PhotoVersion {
    /// No other version of the photo has it.
    pub name: String,
    pub edit: PhotoEdit,
    /// The style that is in its light and colour.
    pub style: Option<EditStyle>,
}

/// Whether an asset shows its edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum EditState {
    /// The server is still drawing it.
    Pending,
    Ready,
    /// The server could not draw it. It tries a few more times.
    Failed,
}

/// An edited photo in full size, a JPEG with the colour profile of the file it is made from and no other metadata.
///
/// It is fetched like the original of a resource under its id, which is new whenever the picture is. In a sync it is
/// also among the asset's `resources`, in the place of the file it is made from, so that clients that know nothing of
/// edits show and save it; the asset's size and thumbhash are those of the edited photo, too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditRendering {
    pub id: Uuid,
    /// Names the turn and crop of the picture and stays when only light and colour change; missing when it shows the
    /// file from edge to edge as it is.
    pub geometry_id: Option<Uuid>,
    pub width: u32,
    pub height: u32,
    /// In bytes.
    pub size: u64,
}

/// A state the photo had in an editor before it was saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditStep {
    pub edit: PhotoEdit,
    /// The style that is in the edit's light and colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<EditStyle>,
    /// The preset the step applied, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Every edit a photo ever had, the oldest first. The first was made of the photo as its file is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditHistory {
    pub entries: Vec<EditHistoryEntry>,
}

/// One change of a photo's edit. What it changed is the difference to the entry before.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditHistoryEntry {
    pub id: i64,
    pub action: EditAction,
    /// The preset that was applied, if one was.
    pub name: Option<String>,
    /// Missing when nobody knows any more.
    pub author: Option<EditAuthor>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// What the photo showed from then on; missing when that was its file.
    pub edit: Option<PhotoEdit>,
    /// The style that is in its light and colour.
    pub style: Option<EditStyle>,
    /// What it went through in the editor before, the last of them `edit`. A few in between are left out when there
    /// were many. Empty when there was only the one.
    pub steps: Vec<EditStep>,
    /// Whether it was undone since. The undo has an entry of its own unless a later edit stayed.
    pub undone: bool,
    /// The name the photo is kept under as it was then, if it is a version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub version: Option<String>,
}

/// What made an entry of a photo's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum EditAction {
    /// It was saved in an editor.
    Edited,
    /// It was turned without one.
    Turned,
    /// It got the light and colour of another photo.
    Copied,
    /// It got a preset or a look, maybe among others.
    Styled,
    /// It was set back to its file.
    Reset,
    /// The edit before was undone.
    Undone,
    /// The edit came from a duplicate that was merged into the photo.
    TakenOver,
}

/// Who changed a photo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditAuthor {
    pub id: Uuid,
    pub name: String,
}

/// Refuses fields it does not know, which responses may have.
#[derive(Serialize, Deserialize)]
#[serde(remote = "PhotoEdit", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StrictEdit {
    mirrored: bool,
    quarter_turns: u8,
    straighten: f64,
    #[serde(with = "StrictCrop")]
    crop: CropArea,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "perspective::strict")]
    perspective: Option<Perspective>,
    #[serde(default, skip_serializing_if = "Adjustments::is_empty", deserialize_with = "strict::adjustments")]
    adjustments: Adjustments,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "masks::strict")]
    masks: Option<Vec<Mask>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "retouch::strict")]
    retouch: Option<Vec<RetouchSpot>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "eyes::strict")]
    eyes: Option<Vec<RedEye>>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "process")]
    raw: Option<u8>,
}

/// A number, which may be left out but not be null.
fn process<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u8>, D::Error> {
    u8::deserialize(deserializer).map(Some)
}

/// Steps that refuse fields they do not know, too.
pub(crate) fn strict_steps<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<EditStep>, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct StrictStep {
        #[serde(with = "StrictEdit")]
        edit: PhotoEdit,
        #[serde(default, deserialize_with = "strict_style")]
        style: Option<EditStyle>,
        name: Option<String>,
    }
    let steps = Vec::<StrictStep>::deserialize(deserializer)?;
    Ok(steps.into_iter().map(|StrictStep { edit, style, name }| EditStep { edit, style, name }).collect())
}

/// A style that refuses fields it does not know, too.
pub(crate) fn strict_style<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<EditStyle>, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct StrictStyle {
        #[serde(default, deserialize_with = "strict::adjustments")]
        adjustments: Adjustments,
        name: Option<String>,
        #[serde(default)]
        exact: bool,
        strength: f64,
        #[serde(default, deserialize_with = "strict::adjustments")]
        own: Adjustments,
        #[serde(default, deserialize_with = "strict::adjustments")]
        fitted: Adjustments,
    }
    let style = Option::<StrictStyle>::deserialize(deserializer)?;
    Ok(style.map(|StrictStyle { adjustments, name, exact, strength, own, fitted }| EditStyle {
        adjustments,
        name,
        exact,
        strength,
        own,
        fitted,
    }))
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CropArea", rename_all = "camelCase", deny_unknown_fields)]
struct StrictCrop {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

impl CropArea {
    pub const WHOLE: Self = Self { left: 0.0, top: 0.0, width: 1.0, height: 1.0 };

    /// The whole pixels of a picture of `width` x `height` that the part covers, at least one. What of it lies outside is
    /// left out. Looks are fitted to these, so everybody has to take the same.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the numbers are kept within the sides of the picture"
    )]
    pub fn pixels_of(self, width: u32, height: u32) -> PixelArea {
        let along = |start: f64, length: f64, side: u32| {
            let last = f64::from(side.max(1) - 1);
            let from = (start * f64::from(side)).round().clamp(0.0, last);
            let to = ((start + length) * f64::from(side)).round().clamp(from + 1.0, last + 1.0);
            (from as u32, (to - from) as u32)
        };
        let ((left, width), (top, height)) =
            (along(self.left, self.width, width), along(self.top, self.height, height));
        PixelArea { left, top, width, height }
    }
}

impl PhotoEdit {
    /// Shows the file as it is.
    #[must_use]
    pub fn none() -> Self {
        Self {
            mirrored: false,
            quarter_turns: 0,
            straighten: 0.0,
            crop: CropArea::WHOLE,
            perspective: None,
            adjustments: Adjustments::default(),
            masks: None,
            retouch: None,
            eyes: None,
            raw: None,
        }
    }

    /// The masks, none of them when there are none.
    #[must_use]
    pub fn masks(&self) -> &[Mask] {
        self.masks.as_deref().unwrap_or_default()
    }

    /// The spots, none of them when there are none.
    #[must_use]
    pub fn retouch(&self) -> &[RetouchSpot] {
        self.retouch.as_deref().unwrap_or_default()
    }

    /// The eyes that are red no more, none of them when there are none.
    #[must_use]
    pub fn eyes(&self) -> &[RedEye] {
        self.eyes.as_deref().unwrap_or_default()
    }

    /// Whether both turn and crop alike, whatever they do to light and colour.
    #[must_use]
    pub fn has_geometry_of(&self, other: &Self) -> bool {
        (self.mirrored, self.quarter_turns, self.straighten, self.crop, self.tilt())
            == (other.mirrored, other.quarter_turns, other.straighten, other.crop, other.tilt())
    }

    /// The perspective if it changes anything.
    #[must_use]
    pub fn tilt(&self) -> Option<Perspective> {
        self.perspective.filter(|perspective| !perspective.is_neutral())
    }

    /// The edit as it is kept: a perspective that changes nothing, empty lists and a 0 for the sensor data are none, and
    /// no exposure needs no word on how it changes light.
    #[must_use]
    pub fn tidied(mut self) -> Self {
        settle(&mut self.adjustments, None, self.masks.as_deref().unwrap_or_default(), None);
        Self {
            perspective: self.tilt(),
            masks: self.masks.filter(|masks| !masks.is_empty()),
            retouch: self.retouch.filter(|spots| !spots.is_empty()),
            eyes: self.eyes.filter(|eyes| !eyes.is_empty()),
            raw: self.raw.filter(|process| *process != 0),
            ..self
        }
    }

    /// The edit of a response if this version knows all there is about it.
    pub fn all_known<'de, D: Deserializer<'de>>(edit: D) -> Option<Self> {
        StrictEdit::deserialize(edit).ok()
    }

    /// Whether both show a photo alike and with the same style in it, however they are written: an app may leave out what
    /// changes nothing, list masks in another order or, from before styles were kept, tell only of a look.
    #[must_use]
    pub fn is_same_state(&self, style: Option<&EditStyle>, other: &Self, other_style: Option<&EditStyle>) -> bool {
        let normal = |edit: &Self, style: Option<&EditStyle>| {
            let mut edit = edit.clone().tidied();
            edit.adjustments = edit.adjustments.tidied();
            let mut style = EditStyle::in_adjustments(&edit.adjustments, style).map(|style| EditStyle {
                adjustments: style.adjustments.tidied(),
                own: style.own.tidied(),
                fitted: style.fitted.tidied(),
                ..style
            });
            settle(&mut edit.adjustments, style.as_mut(), edit.masks.as_deref().unwrap_or_default(), None);
            (Self { masks: None, ..edit }, style)
        };
        let mut masks: Vec<&Mask> = other.masks().iter().collect();
        self.masks().len() == masks.len()
            && self.masks().iter().all(|mask| {
                let place = masks.iter().position(|other| *other == mask);
                place.map(|place| masks.swap_remove(place)).is_some()
            })
            && normal(self, style) == normal(other, other_style)
    }

    /// Whether the numbers are in their ranges and the crop fits a photo of `width` x `height` pixels as displayed.
    #[must_use]
    pub fn is_valid(&self, width: u32, height: u32) -> bool {
        let CropArea { left, top, width: crop_width, height: crop_height } = self.crop;
        let within = |start: f64, length: f64| start >= 0.0 && length > 0.0 && start + length <= 1.0 + f64::EPSILON;
        // Comparisons with NaN are false, so none gets past these.
        if !self.adjustments.is_valid()
            || !Mask::are_valid(self.masks())
            || !RetouchSpot::are_valid(self.retouch(), width, height)
            || !RedEye::are_valid(self.eyes(), width, height)
            || !self.perspective.is_none_or(Perspective::is_valid)
            || self.raw.is_some_and(|process| process > RAW_PROCESS)
            || self.quarter_turns > 3
            || !(-MAX_STRAIGHTEN..=MAX_STRAIGHTEN).contains(&self.straighten)
            || !within(left, crop_width)
            || !within(top, crop_height)
        {
            return false;
        }
        let (turned_width, turned_height) = self.turned(width, height);
        let (turned_width, turned_height) = (f64::from(turned_width), f64::from(turned_height));
        let large = |part: f64, side: f64| part * side >= MIN_CROP.min(side) - 0.5;
        let corners =
            [(left, top), (left + crop_width, top), (left, top + crop_height), (left + crop_width, top + crop_height)];
        let inside = |fraction: f64| (-TOLERANCE..=1.0 + TOLERANCE).contains(&fraction);
        let (width, height) = (f64::from(width), f64::from(height));
        let source = self.source(width, height);
        large(crop_width, turned_width)
            && large(crop_height, turned_height)
            && corners.iter().all(|(x, y)| {
                let (x, y) = source.point(x * turned_width, y * turned_height);
                inside(x / width) && inside(y / height)
            })
    }

    /// The size of a picture of `width` x `height` pixels after the quarter turns.
    #[must_use]
    pub fn turned(&self, width: u32, height: u32) -> (u32, u32) {
        if self.quarter_turns % 2 == 1 { (height, width) } else { (width, height) }
    }

    /// The pixels the crop takes from a turned picture of `width` x `height` pixels.
    #[must_use]
    pub fn crop_of(&self, width: u32, height: u32) -> PixelArea {
        let (left, width) = pixels(self.crop.left, self.crop.width, width);
        let (top, height) = pixels(self.crop.top, self.crop.height, height);
        PixelArea { left, top, width, height }
    }

    /// The same edit with the result turned clockwise by further quarters.
    #[must_use]
    pub fn turned_by(mut self, quarters: u8) -> Self {
        for _ in 0..quarters % 4 {
            self.quarter_turns = (self.quarter_turns + 1) % 4;
            let CropArea { left, top, width, height } = self.crop;
            self.crop = CropArea { left: (1.0 - (top + height)).max(0.0), top: left, width: height, height: width };
        }
        self
    }

    /// Where the part `area` of a photo of `width` x `height` pixels is in the edited one, in fractions of it. Its centre
    /// is where the photo shows that. A part that was straightened keeps its size and stays upright, and a perspective
    /// changes its sides as it does the photo around its centre. It may lie outside, partly or whole.
    #[must_use]
    pub fn place_of(&self, area: CropArea, width: u32, height: u32) -> CropArea {
        let area = self.tilted(area, width, height, Way::There);
        let CropArea { mut left, mut top, width: mut area_width, height: mut area_height } = area;
        if self.mirrored {
            left = 1.0 - left - area_width;
        }
        for _ in 0..self.quarter_turns % 4 {
            (left, top) = (1.0 - top - area_height, left);
            (area_width, area_height) = (area_height, area_width);
        }
        let (turned_width, turned_height) = self.turned(width, height);
        let (turned_width, turned_height) = (f64::from(turned_width.max(1)), f64::from(turned_height.max(1)));
        let (sin, cos) = self.straighten.to_radians().sin_cos();
        let x = (left + area_width / 2.0 - 0.5) * turned_width;
        let y = (top + area_height / 2.0 - 0.5) * turned_height;
        let centre_x = 0.5 + (x * cos - y * sin) / turned_width;
        let centre_y = 0.5 + (x * sin + y * cos) / turned_height;
        CropArea {
            left: (centre_x - area_width / 2.0 - self.crop.left) / self.crop.width,
            top: (centre_y - area_height / 2.0 - self.crop.top) / self.crop.height,
            width: area_width / self.crop.width,
            height: area_height / self.crop.height,
        }
    }

    /// The part of a photo of `width` x `height` pixels that is at `place` in the edited one: the way back from
    /// [`Self::place_of`]. It may lie outside the photo, partly or whole.
    #[must_use]
    pub fn part_at(&self, place: CropArea, width: u32, height: u32) -> CropArea {
        let (turned_width, turned_height) = self.turned(width, height);
        let (turned_width, turned_height) = (f64::from(turned_width.max(1)), f64::from(turned_height.max(1)));
        let (mut part_width, mut part_height) = (place.width * self.crop.width, place.height * self.crop.height);
        let centre_x = self.crop.left + place.left * self.crop.width + part_width / 2.0;
        let centre_y = self.crop.top + place.top * self.crop.height + part_height / 2.0;
        let (x, y) = self.source_of(centre_x * turned_width, centre_y * turned_height, (turned_width, turned_height));
        let mut left = x / turned_width - part_width / 2.0;
        let mut top = y / turned_height - part_height / 2.0;
        for _ in 0..self.quarter_turns % 4 {
            (left, top) = (top, 1.0 - left - part_width);
            (part_width, part_height) = (part_height, part_width);
        }
        if self.mirrored {
            left = 1.0 - left - part_width;
        }
        self.tilted(CropArea { left, top, width: part_width, height: part_height }, width, height, Way::Back)
    }

    /// A part of a photo of `width` x `height` pixels once the perspective moved it, or before that.
    fn tilted(&self, area: CropArea, width: u32, height: u32, way: Way) -> CropArea {
        let Some(tilt) = self.tilt() else { return area };
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let (x, y) = ((area.left + area.width / 2.0) * width, (area.top + area.height / 2.0) * height);
        let there = tilt.projection(width, height);
        let grown = |(x, y)| {
            let [[across, _], [_, down]] = there.slopes(x, y);
            (across, down)
        };
        let ((x, y), across, down) = match way {
            Way::There => {
                let (across, down) = grown((x, y));
                (there.point(x, y), across, down)
            }
            Way::Back => {
                let before = tilt.way_back(width, height).point(x, y);
                let (across, down) = grown(before);
                (before, across.recip(), down.recip())
            }
        };
        let (part_width, part_height) = (area.width * across, area.height * down);
        CropArea {
            left: x / width - part_width / 2.0,
            top: y / height - part_height / 2.0,
            width: part_width,
            height: part_height,
        }
    }

    /// The part of a photo of `width` x `height` pixels that the edited one shows, or with a perspective or once it is
    /// straightened the upright one around that.
    #[must_use]
    pub fn seen(&self, width: u32, height: u32) -> CropArea {
        if self.tilt().is_none() {
            return self.part_at(CropArea::WHOLE, width, height);
        }
        let (turned_width, turned_height) = self.turned(width, height);
        let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
        let source = self.source(width, height);
        let CropArea { left, top, width: crop_width, height: crop_height } = self.crop;
        let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(across, down)| {
            let (x, y) = (left + across * crop_width, top + down * crop_height);
            let (x, y) = source.point(x * f64::from(turned_width), y * f64::from(turned_height));
            (x / width, y / height)
        });
        let least = |side: fn(&(f64, f64)) -> f64| corners.iter().map(side).fold(1.0, f64::min).max(0.0);
        let most = |side: fn(&(f64, f64)) -> f64| corners.iter().map(side).fold(0.0, f64::max).min(1.0);
        let (left, top) = (least(|corner| corner.0), least(|corner| corner.1));
        CropArea { left, top, width: most(|corner| corner.0) - left, height: most(|corner| corner.1) - top }
    }

    /// From the frame that the crop is cut out of to the photo of `width` x `height` pixels as displayed: what each
    /// point shows.
    #[must_use]
    pub fn source(&self, width: f64, height: f64) -> Projection {
        let (turned_width, turned_height) = if self.quarter_turns % 2 == 1 { (height, width) } else { (width, height) };
        let (sin, cos) = self.straighten.to_radians().sin_cos();
        let mut source = Projection::shift(-turned_width / 2.0, -turned_height / 2.0)
            .then(&Projection::affine([cos, sin, 0.0], [-sin, cos, 0.0]));
        for _ in 0..self.quarter_turns % 4 {
            source = source.then(&Projection::affine([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]));
        }
        if self.mirrored {
            source = source.then(&Projection::affine([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        }
        source = source.then(&Projection::shift(width / 2.0, height / 2.0));
        self.tilt().map_or(source, |tilt| source.then(&tilt.way_back(width, height)))
    }

    /// From the photo of `width` x `height` pixels as displayed to the frame that the crop is cut out of: where each
    /// point shows. The way back from [`Self::source`].
    #[must_use]
    pub fn projection(&self, width: f64, height: f64) -> Projection {
        let (turned_width, turned_height) = if self.quarter_turns % 2 == 1 { (height, width) } else { (width, height) };
        let (sin, cos) = self.straighten.to_radians().sin_cos();
        let mut there = Projection::shift(-width / 2.0, -height / 2.0);
        if self.mirrored {
            there = there.then(&Projection::affine([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        }
        for _ in 0..self.quarter_turns % 4 {
            there = there.then(&Projection::affine([0.0, -1.0, 0.0], [1.0, 0.0, 0.0]));
        }
        let there = there
            .then(&Projection::affine([cos, -sin, 0.0], [sin, cos, 0.0]))
            .then(&Projection::shift(turned_width / 2.0, turned_height / 2.0));
        self.tilt().map_or(there, |tilt| tilt.projection(width, height).then(&there))
    }

    /// The point of the turned picture of `width` x `height` pixels that the point `x`, `y` shows once it is
    /// straightened.
    #[must_use]
    pub fn source_of(&self, x: f64, y: f64, (width, height): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = self.straighten.to_radians().sin_cos();
        let (x, y) = (x - width / 2.0, y - height / 2.0);
        (width / 2.0 + x * cos + y * sin, height / 2.0 - x * sin + y * cos)
    }
}

#[derive(Debug, Clone, Copy)]
enum Way {
    There,
    Back,
}

/// The first pixel and the number of pixels that a part of a side of `side` pixels takes.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the side, which is a u32")]
fn pixels(start: f64, length: f64, side: u32) -> (u32, u32) {
    let whole = |value: f64| (value * f64::from(side) + 0.5).floor().clamp(0.0, f64::from(side)) as u32;
    let length = whole(length).max(1);
    (whole(start).min(side.saturating_sub(length)), length)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::adjustments::PROCESS;

    fn cropped(left: f64, top: f64, width: f64, height: f64) -> PhotoEdit {
        PhotoEdit { crop: CropArea { left, top, width, height }, ..PhotoEdit::none() }
    }

    #[test]
    fn a_part_that_reaches_outside_covers_what_is_there() {
        let part =
            |left: f64, top: f64, width: f64, height: f64| CropArea { left, top, width, height }.pixels_of(40, 20);
        let area = |left, top, width, height| PixelArea { left, top, width, height };
        assert_eq!(CropArea::WHOLE.pixels_of(40, 20), area(0, 0, 40, 20));
        assert_eq!(part(-0.5, 0.24, 1.0, 0.52), area(0, 5, 20, 10));
        assert_eq!(part(2.0, -3.0, 1.0, 1.0), area(39, 0, 1, 1), "never none");
        assert_eq!(CropArea::WHOLE.pixels_of(0, 0), area(0, 0, 1, 1));
    }

    fn assert_near(actual: CropArea, expected: CropArea) {
        let sides = |area: CropArea| [area.left, area.top, area.width, area.height];
        let near = sides(actual).iter().zip(sides(expected)).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(near, "{actual:?} is not {expected:?}");
    }

    #[test]
    fn a_style_is_valid_only_with_the_light_and_colour_it_leads_to() {
        let exposure = |exposure: f64| Adjustments { exposure, ..Adjustments::default() };
        let style = EditStyle {
            adjustments: Adjustments::default(),
            name: None,
            exact: false,
            strength: 50.0,
            own: exposure(1.0),
            fitted: exposure(2.0),
        };
        assert_eq!(style.result(), exposure(1.5));
        assert!(style.is_valid(&exposure(1.5 + 1e-12)), "other clients round differently");
        assert!(!style.is_valid(&exposure(1.6)));
        let other = Adjustments { process: Some(PROCESS), ..exposure(1.5) };
        assert!(!style.is_valid(&other), "it would show another picture");
        let none = EditStyle { own: exposure(-2.0), ..style.clone() };
        assert!(none.is_valid(&Adjustments { exposure: 0.0, ..other }), "there is nothing it could change");
        assert!(!EditStyle { strength: 101.0, ..style.clone() }.is_valid(&exposure(2.0)));
        assert!(!EditStyle { strength: f64::NAN, ..style.clone() }.is_valid(&exposure(1.0)));
        assert!(!EditStyle { fitted: exposure(9.0), ..style.clone() }.is_valid(&exposure(5.0)));
        assert!(!EditStyle { adjustments: exposure(9.0), ..style }.is_valid(&exposure(1.5)));
    }

    #[test]
    fn what_a_user_changes_under_a_style_stays_at_every_strength() {
        let own = Adjustments { contrast: 10.0, ..Adjustments::default() };
        let preset = Adjustments { contrast: 30.0, tint: 20.0, ..Adjustments::default() };
        let style = EditStyle { strength: 50.0, ..EditStyle::exactly(preset, Some("Mine".to_owned()), own) };
        let before = style.result();
        assert_eq!((before.contrast, before.tint), (20.0, 10.0));
        let after = Adjustments { contrast: 5.0, exposure: 1.0, ..before.clone() };
        let changed = style.with_own_change(&before, &after);
        assert_eq!(changed.result(), after);
        let all = EditStyle { strength: 100.0, ..changed.clone() }.result();
        assert_eq!((all.contrast, all.exposure, all.tint), (5.0, 1.0, 20.0));
        assert_eq!(changed.own, Adjustments { contrast: 5.0, exposure: 1.0, ..Adjustments::default() });
    }

    #[test]
    fn a_look_without_a_style_beside_it_was_laid_on_exactly() {
        let look = |strength| Some(Look { name: "dusk".to_owned(), lut: None, strength });
        let adjustments = Adjustments { exposure: 1.0, look: look(40.0), ..Adjustments::default() };
        let style = EditStyle::in_adjustments(&adjustments, None).expect("a look");
        assert!(style.exact && style.is_valid(&adjustments));
        assert_eq!((style.strength, &style.adjustments.look), (40.0, &look(100.0)));
        assert_eq!(style.own, Adjustments { exposure: 1.0, ..Adjustments::default() });
        assert_eq!(EditStyle::in_adjustments(&style.own, None), None);
        let kept = EditStyle { exact: false, ..style };
        assert_eq!(EditStyle::in_adjustments(&adjustments, Some(&kept)), Some(kept));
    }

    #[test]
    fn a_style_refuses_fields_it_does_not_know_only_in_requests() {
        #[derive(Debug, Deserialize)]
        struct Request {
            #[serde(default, deserialize_with = "strict_style")]
            style: Option<EditStyle>,
        }
        let known = json!({ "strength": 50.0, "own": { "exposure": 1.0 } });
        let style: EditStyle = serde_json::from_value(known.clone()).expect("a style");
        assert_eq!(serde_json::to_value(&style).expect("JSON"), known, "what is neutral is left out");
        let read = |style: &serde_json::Value| serde_json::from_value::<Request>(json!({ "style": style }));
        assert_eq!(read(&known).expect("known fields only").style, Some(style));
        assert_eq!(serde_json::from_value::<Request>(json!({})).expect("no style").style, None);
        for unknown in [json!({ "strength": 50.0, "a": 1 }), json!({ "strength": 50.0, "fitted": { "later": 5 } })] {
            assert!(serde_json::from_value::<EditStyle>(unknown.clone()).is_ok(), "{unknown}");
            assert!(read(&unknown).is_err(), "{unknown}");
        }
    }

    #[test]
    fn only_finite_numbers_in_their_ranges_are_valid() {
        assert!(PhotoEdit::none().is_valid(4000, 3000));
        assert!(cropped(0.1, 0.2, 0.9, 0.8).is_valid(4000, 3000), "0.1 + 0.9 may be a hair above 1");
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for edit in [
                cropped(number, 0.0, 0.5, 0.5),
                cropped(0.0, number, 0.5, 0.5),
                cropped(0.0, 0.0, number, 0.5),
                cropped(0.0, 0.0, 0.5, number),
                PhotoEdit { straighten: number, ..PhotoEdit::none() },
            ] {
                assert!(!edit.is_valid(4000, 3000), "{edit:?}");
            }
        }
        for edit in [
            cropped(-0.01, 0.0, 0.5, 0.5),
            cropped(0.6, 0.0, 0.5, 0.5),
            cropped(0.0, 0.6, 0.5, 0.5),
            cropped(0.0, 0.0, 0.0, 0.5),
            cropped(0.5, 0.5, -0.5, 0.5),
            PhotoEdit { quarter_turns: 4, ..PhotoEdit::none() },
            PhotoEdit { straighten: 45.1, ..cropped(0.45, 0.45, 0.1, 0.1) },
        ] {
            assert!(!edit.is_valid(4000, 3000), "{edit:?}");
        }
    }

    #[test]
    fn a_crop_keeps_64_pixels_of_a_side_or_all_of_a_shorter_one() {
        assert!(cropped(0.0, 0.0, 0.064, 0.5).is_valid(1000, 1000));
        assert!(!cropped(0.0, 0.0, 0.06, 0.5).is_valid(1000, 1000));
        assert!(!cropped(0.0, 0.0, 0.5, 0.06).is_valid(1000, 1000));
        assert!(cropped(0.0, 0.0, 0.064, 1.0).is_valid(1000, 40));
        assert!(!cropped(0.0, 0.0, 0.064, 0.5).is_valid(1000, 40));
        let turned = PhotoEdit { quarter_turns: 1, ..cropped(0.0, 0.0, 1.0, 0.064) };
        assert!(turned.is_valid(1000, 40), "the sides are those of the turned photo");
        assert!(!turned.is_valid(500, 40));
    }

    #[test]
    fn a_straightened_crop_stays_clear_of_the_corners_that_turned_away() {
        let straightened = |straighten, crop: PhotoEdit| PhotoEdit { straighten, ..crop };
        assert!(!straightened(5.0, PhotoEdit::none()).is_valid(4000, 3000));
        assert!(!straightened(-5.0, PhotoEdit::none()).is_valid(4000, 3000));
        // The largest crop of the same ratio: 1 / (cos 5 + 4/3 sin 5).
        let largest = 0.89;
        let start = (1.0 - largest) / 2.0;
        assert!(straightened(5.0, cropped(start, start, largest, largest)).is_valid(4000, 3000));
        assert!(!straightened(5.0, cropped(0.0, start, largest, largest)).is_valid(4000, 3000));
        // What fits a wide photo does not fit it turned.
        let wide = PhotoEdit { straighten: 30.0, ..cropped(0.35, 0.29, 0.3, 0.42) };
        assert!(wide.is_valid(4000, 1000));
        assert!(!PhotoEdit { quarter_turns: 1, ..wide }.is_valid(4000, 1000));
    }

    #[test]
    fn crops_round_to_whole_pixels_inside_the_picture() {
        let area = |left, top, width, height| PixelArea { left, top, width, height };
        assert_eq!(PhotoEdit::none().crop_of(5, 3), area(0, 0, 5, 3));
        assert_eq!(cropped(0.5, 0.5, 0.5, 0.5).crop_of(5, 3), area(2, 1, 3, 2), "halves round up and stay inside");
        assert_eq!(cropped(0.1, 0.1, 0.001, 0.001).crop_of(5, 3), area(1, 0, 1, 1));
        assert_eq!(cropped(0.99, 0.99, 0.01, 0.01).crop_of(5, 3), area(4, 2, 1, 1));
        assert_eq!(cropped(0.3, 0.3, 0.7, 0.7).crop_of(1, 1), area(0, 0, 1, 1));
    }

    #[test]
    fn four_quarters_lead_back_to_the_same_edit() {
        let mut edit = PhotoEdit { mirrored: true, straighten: 3.0, ..cropped(0.125, 0.25, 0.5, 0.25) };
        let start = edit.clone();
        edit = edit.turned_by(1);
        assert_eq!(edit.quarter_turns, 1);
        assert_eq!(edit.crop, CropArea { left: 0.5, top: 0.125, width: 0.25, height: 0.5 });
        assert_eq!(edit.turned_by(3), start);
        assert_eq!(start.clone().turned_by(4), start);
        assert_eq!(PhotoEdit::none().turned_by(1).turned_by(3), PhotoEdit::none());
    }

    #[test]
    fn a_part_of_the_photo_is_found_in_the_edited_one() {
        let part = CropArea { left: 0.1, top: 0.2, width: 0.2, height: 0.4 };
        assert_near(PhotoEdit::none().place_of(part, 400, 300), part);
        let mirrored = PhotoEdit { mirrored: true, ..PhotoEdit::none() };
        assert_near(mirrored.place_of(part, 400, 300), CropArea { left: 0.7, ..part });
        let turned = PhotoEdit::none().turned_by(1);
        assert_near(turned.place_of(part, 400, 300), CropArea { left: 0.4, top: 0.1, width: 0.4, height: 0.2 });
        let both = PhotoEdit { mirrored: true, ..turned };
        assert_near(both.place_of(part, 400, 300), CropArea { left: 0.4, top: 0.7, width: 0.4, height: 0.2 });
        assert_near(
            cropped(0.0, 0.2, 0.5, 0.8).place_of(part, 400, 300),
            CropArea { left: 0.2, top: 0.0, width: 0.4, height: 0.5 },
        );
        let outside = cropped(0.5, 0.5, 0.5, 0.5).place_of(CropArea { height: 0.1, ..part }, 400, 300);
        assert!(outside.left + outside.width < 0.0 && outside.top + outside.height < 0.0, "{outside:?}");
    }

    #[test]
    fn straightening_moves_a_part_around_the_centre() {
        let edit = PhotoEdit { straighten: 45.0, ..PhotoEdit::none() };
        let above = CropArea { left: 0.45, top: 0.2, width: 0.1, height: 0.1 };
        let placed = edit.place_of(above, 1000, 1000);
        // 250 pixels above the centre goes to the upper right, 45 degrees clockwise.
        let shift = 0.25 * std::f64::consts::FRAC_1_SQRT_2;
        assert_near(placed, CropArea { left: 0.45 + shift, top: 0.45 - shift, width: 0.1, height: 0.1 });
        let (x, y) = edit.source_of(500.0 + 1000.0 * shift, 500.0 - 1000.0 * shift, (1000.0, 1000.0));
        assert!((x - 500.0).abs() < 1e-9 && (y - 250.0).abs() < 1e-9, "the two are the inverse of each other");
    }

    #[test]
    fn a_part_of_the_edited_photo_is_found_in_the_photo_and_the_other_way_round() {
        let parts = [
            CropArea { left: 0.1, top: 0.2, width: 0.2, height: 0.4 },
            CropArea { left: 0.9, top: 0.0, width: 0.1, height: 0.05 },
            CropArea { left: -0.3, top: 0.8, width: 0.5, height: 0.6 },
            CropArea::WHOLE,
        ];
        for mirrored in [false, true] {
            for quarter_turns in 0..4 {
                for (straighten, crop) in [
                    (0.0, CropArea::WHOLE),
                    (0.0, CropArea { left: 0.5, top: 0.1, width: 0.25, height: 0.7 }),
                    (-3.0, CropArea { left: 0.1, top: 0.1, width: 0.8, height: 0.8 }),
                    (45.0, CropArea { left: 0.4, top: 0.4, width: 0.2, height: 0.1 }),
                ] {
                    for perspective in [None, Some(tilted(40.0, 0.0)), Some(tilted(-100.0, 70.0))] {
                        let edit =
                            PhotoEdit { mirrored, quarter_turns, straighten, crop, perspective, ..PhotoEdit::none() };
                        for part in parts {
                            for (width, height) in [(400, 300), (300, 400), (4000, 500)] {
                                let place = edit.place_of(part, width, height);
                                assert_near(edit.part_at(place, width, height), part);
                                assert_near(edit.place_of(edit.part_at(part, width, height), width, height), part);
                            }
                        }
                    }
                }
            }
        }
    }

    fn tilted(vertical: f64, horizontal: f64) -> Perspective {
        Perspective { vertical, horizontal }
    }

    #[derive(Debug, Deserialize)]
    struct Cases {
        pictures: Vec<PictureCase>,
        frames: Vec<FrameCase>,
    }

    #[derive(Debug, Deserialize)]
    struct PictureCase {
        width: u32,
        height: u32,
        edit: PhotoEdit,
        points: Vec<PointCase>,
    }

    #[derive(Debug, Deserialize)]
    struct PointCase {
        pixel: (u32, u32),
        shows: (f64, f64),
    }

    #[derive(Debug, Deserialize)]
    struct FrameCase {
        width: u32,
        height: u32,
        edit: PhotoEdit,
        part: CropArea,
        place: CropArea,
    }

    fn perspective_cases() -> Cases {
        serde_json::from_str(include_str!("../perspective-cases.json")).expect("the cases are readable")
    }

    #[test]
    fn a_perspective_shows_what_a_turned_camera_would() {
        for case in perspective_cases().pictures {
            let PictureCase { width, height, edit, points } = &case;
            // Of a photo this small a crop has to keep more.
            assert!(edit.is_valid(20 * width, 20 * height), "{case:?}");
            let (turned_width, turned_height) = edit.turned(*width, *height);
            let crop = edit.crop_of(turned_width, turned_height);
            let (width, height) = (f64::from(*width), f64::from(*height));
            for PointCase { pixel, shows } in points {
                let (x, y) = (f64::from(crop.left + pixel.0) + 0.5, f64::from(crop.top + pixel.1) + 0.5);
                let source = edit.source(width, height).point(x, y);
                let there = edit.projection(width, height).point(source.0, source.1);
                assert!((there.0 - x).hypot(there.1 - y) < 1e-9, "{edit:?} at {pixel:?}: {there:?}");
                let (x, y) = source;
                let (x, y) = (x.clamp(0.5, width - 0.5), y.clamp(0.5, height - 0.5));
                assert!((x - shows.0).abs() < 1e-3 && (y - shows.1).abs() < 1e-3, "{x}, {y}: {pixel:?} of {case:?}");
            }
        }
    }

    #[test]
    fn a_perspective_takes_along_what_is_framed() {
        for case in perspective_cases().frames {
            let placed = case.edit.place_of(case.part, case.width, case.height);
            let sides = |area: CropArea| [area.left, area.top, area.width, area.height];
            let near = sides(placed).iter().zip(sides(case.place)).all(|(a, b)| (a - b).abs() < 2e-6);
            assert!(near, "{placed:?} is not that of {case:?}");
        }
    }

    #[test]
    fn a_crop_stays_clear_of_what_a_perspective_moved_away() {
        let edit = |perspective, crop: PhotoEdit| PhotoEdit { perspective, ..crop };
        for (vertical, horizontal) in [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0), (100.0, 100.0)] {
            assert!(!edit(Some(tilted(vertical, horizontal)), PhotoEdit::none()).is_valid(4000, 3000));
        }
        assert!(edit(Some(tilted(0.0, 0.0)), PhotoEdit::none()).is_valid(4000, 3000));
        // The upper half grew over the sides, the lower one shrank away from them.
        let steep = Some(tilted(80.0, 0.0));
        assert!(edit(steep, cropped(0.0, 0.0, 1.0, 0.5)).is_valid(4000, 3000));
        assert!(!edit(steep, cropped(0.0, 0.5, 1.0, 0.5)).is_valid(4000, 3000));
        for number in [100.1, -100.1, f64::NAN, f64::INFINITY] {
            let middle = cropped(0.4, 0.4, 0.2, 0.2);
            assert!(!edit(Some(tilted(number, 0.0)), middle.clone()).is_valid(4000, 3000), "{number}");
            assert!(!edit(Some(tilted(0.0, number)), middle).is_valid(4000, 3000), "{number}");
        }
    }

    #[test]
    fn a_photo_with_a_perspective_is_turned_without_knowing_of_it() {
        let edit = PhotoEdit {
            mirrored: true,
            straighten: 4.0,
            perspective: Some(tilted(60.0, -20.0)),
            ..cropped(0.2, 0.3, 0.4, 0.5)
        };
        let part = CropArea { left: 0.4, top: 0.5, width: 0.1, height: 0.2 };
        let CropArea { left, top, width, height } = edit.place_of(part, 400, 300);
        let turned = edit.turned_by(1);
        assert_eq!(turned.perspective, Some(tilted(60.0, -20.0)));
        let expected = CropArea { left: 1.0 - top - height, top: left, width: height, height: width };
        assert_near(turned.place_of(part, 400, 300), expected);
    }

    #[test]
    fn what_a_photo_shows_with_a_perspective_is_within_the_photo_and_holds_all_corners() {
        let straight = PhotoEdit { straighten: 2.0, ..cropped(0.1, 0.1, 0.8, 0.8) };
        assert_eq!(straight.seen(400, 300), straight.part_at(CropArea::WHOLE, 400, 300));
        let edit = PhotoEdit { perspective: Some(tilted(50.0, 0.0)), ..cropped(0.1, 0.0, 0.8, 0.8) };
        let seen = edit.seen(400, 300);
        let corner = edit.source(400.0, 300.0).point(40.0, 240.0);
        assert!((seen.left - corner.0 / 400.0).abs() < 1e-9 && seen.left > 0.0, "{seen:?} {corner:?}");
        assert!((seen.top + seen.height - corner.1 / 300.0).abs() < 1e-9, "{seen:?} {corner:?}");
        let over = PhotoEdit { crop: CropArea::WHOLE, ..edit }.seen(400, 300);
        assert_near(over, CropArea { left: 0.0, top: over.top, width: 1.0, height: 1.0 - over.top });
    }

    #[test]
    fn a_perspective_is_left_out_unless_there_is_one() {
        let whole = json!({ "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 });
        let plain = json!({ "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "crop": whole });
        assert_eq!(serde_json::to_value(PhotoEdit::none()).expect("JSON"), plain);
        let with = |perspective: serde_json::Value| {
            let mut edit = plain.clone();
            edit["perspective"] = perspective;
            edit
        };
        for (perspective, written) in [
            (Some(tilted(12.5, 0.0)), json!({ "vertical": 12.5 })),
            (Some(tilted(0.0, -3.0)), json!({ "horizontal": -3.0 })),
            (Some(tilted(0.0, 0.0)), json!({})),
        ] {
            let edit = PhotoEdit { perspective, ..PhotoEdit::none() };
            assert_eq!(serde_json::to_value(&edit).expect("JSON"), with(written.clone()));
            assert_eq!(StrictEdit::deserialize(with(written)).expect("known fields only"), edit);
        }
        let later = with(json!({ "vertical": 1.0, "aspect": 5 }));
        assert!(serde_json::from_value::<PhotoEdit>(later.clone()).is_ok());
        assert!(StrictEdit::deserialize(later).is_err());
        let empty = PhotoEdit { perspective: Some(tilted(0.0, 0.0)), ..PhotoEdit::none() };
        assert!(empty.has_geometry_of(&PhotoEdit::none()) && empty.tilt().is_none());
        assert!(!PhotoEdit { perspective: Some(tilted(1.0, 0.0)), ..PhotoEdit::none() }.has_geometry_of(&empty));
    }

    #[test]
    fn masks_are_told_apart_from_no_word_of_them_until_they_are_kept() {
        let mut empty = serde_json::to_value(PhotoEdit::none()).expect("JSON");
        assert_eq!(empty.get("masks"), None);
        empty["masks"] = json!([]);
        let edit = StrictEdit::deserialize(empty.clone()).expect("known fields only");
        assert_eq!((edit.masks(), edit.masks.is_some()), ([].as_slice(), true));
        assert_eq!(serde_json::to_value(&edit).expect("JSON"), empty);
        assert_eq!(edit.tidied(), PhotoEdit::none());

        let mut masked = empty;
        masked["masks"] = json!([{ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20.0 } }]);
        let edit = StrictEdit::deserialize(masked.clone()).expect("known fields only");
        assert!(edit.is_valid(4000, 3000) && edit.has_geometry_of(&PhotoEdit::none()));
        assert_eq!(serde_json::to_value(edit.clone().tidied()).expect("JSON"), masked);
        assert_eq!(edit.clone().turned_by(1).masks, edit.masks, "they lie in the file");
        let beyond = PhotoEdit { masks: Some(vec![Mask::default()]), ..edit };
        assert!(!beyond.is_valid(4000, 3000));
    }

    #[test]
    fn spots_are_told_apart_from_no_word_of_them_until_they_are_kept() {
        let mut empty = serde_json::to_value(PhotoEdit::none()).expect("JSON");
        assert_eq!(empty.get("retouch"), None);
        empty["retouch"] = json!([]);
        let edit = StrictEdit::deserialize(empty.clone()).expect("known fields only");
        assert_eq!((edit.retouch(), edit.retouch.is_some()), ([].as_slice(), true));
        assert_eq!(serde_json::to_value(&edit).expect("JSON"), empty);
        assert_eq!(edit.tidied(), PhotoEdit::none());

        let mut healed = empty;
        healed["retouch"] = json!([{ "radius": 0.01, "pieces": [{ "points": [[0.5, 0.7]], "from": [0.1, 0.0] }] }]);
        let edit = StrictEdit::deserialize(healed.clone()).expect("known fields only");
        assert!(edit.is_valid(4000, 3000) && edit.has_geometry_of(&PhotoEdit::none()));
        assert!(!edit.is_valid(3000, 1500), "the spot is outside of this photo");
        assert_eq!(serde_json::to_value(edit.clone().tidied()).expect("JSON"), healed);
        assert_eq!(edit.clone().turned_by(1).retouch, edit.retouch, "they lie in the file");
        assert!(edit.turned_by(1).is_valid(4000, 3000), "whatever way it is turned");
    }

    #[test]
    fn eyes_are_told_apart_from_no_word_of_them_until_they_are_kept() {
        let mut empty = serde_json::to_value(PhotoEdit::none()).expect("JSON");
        assert_eq!(empty.get("eyes"), None);
        empty["eyes"] = json!([]);
        let edit = StrictEdit::deserialize(empty.clone()).expect("known fields only");
        assert_eq!((edit.eyes(), edit.eyes.is_some()), ([].as_slice(), true));
        assert_eq!(serde_json::to_value(&edit).expect("JSON"), empty);
        assert_eq!(edit.tidied(), PhotoEdit::none());

        let mut dark = empty;
        dark["eyes"] = json!([{ "at": [0.5, 0.7], "radius": 0.01, "least": 2.0 }]);
        let edit = StrictEdit::deserialize(dark.clone()).expect("known fields only");
        assert!(edit.is_valid(4000, 3000) && edit.has_geometry_of(&PhotoEdit::none()));
        assert!(!edit.is_valid(3000, 1500), "the eye is outside of this photo");
        assert_eq!(serde_json::to_value(edit.clone().tidied()).expect("JSON"), dark);
        assert_eq!(edit.clone().turned_by(1).eyes, edit.eyes, "they lie in the file");
        assert!(edit.turned_by(1).is_valid(4000, 3000), "whatever way it is turned");
    }

    #[test]
    fn no_start_from_sensor_data_is_told_apart_from_no_word_of_it_until_it_is_kept() {
        let mut plain = serde_json::to_value(PhotoEdit::none()).expect("JSON");
        assert_eq!(plain.get("raw"), None);
        for (process, valid, kept) in [(0, true, None), (1, true, Some(1)), (2, false, Some(2))] {
            plain["raw"] = json!(process);
            let edit = StrictEdit::deserialize(plain.clone()).expect("an edit");
            assert_eq!((edit.raw, edit.is_valid(4000, 3000)), (Some(process), valid));
            assert_eq!(edit.clone().turned_by(1).raw, edit.raw);
            assert_eq!(edit.tidied().raw, kept);
        }
        for wrong in [json!(null), json!("1"), json!(1.5), json!(-1), json!(256)] {
            plain["raw"] = wrong;
            assert!(StrictEdit::deserialize(plain.clone()).is_err(), "{plain}");
        }
    }

    #[test]
    fn two_states_are_the_same_however_they_are_written() {
        let edit = |fields: Value| {
            let mut edit = serde_json::to_value(PhotoEdit::none().turned_by(1)).expect("JSON");
            edit.as_object_mut().expect("an object").extend(fields.as_object().expect("an object").clone());
            serde_json::from_value::<PhotoEdit>(edit).expect("an edit")
        };
        let same = |a: &PhotoEdit, b: &PhotoEdit| a.is_same_state(None, b, None) && b.is_same_state(None, a, None);
        let circle = json!({ "circle": { "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 20.0 } });
        let brush = json!({ "strokes": [{ "radius": 0.1, "softness": 50.0, "points": [[0.2, 0.2]] }] });
        let bare = edit(json!({}));

        let spelled = json!({
            "perspective": {}, "masks": [], "retouch": [], "eyes": [], "raw": 0,
            "adjustments": { "contrast": 0.0, "sharpness": { "radius": 1.0 }, "ranges": { "red": {} },
                "curves": { "master": [{ "x": 0, "y": 0 }, { "x": 255, "y": 255 }] } },
        });
        assert!(same(&bare, &edit(spelled)));
        assert!(same(&edit(json!({ "masks": [circle, brush] })), &edit(json!({ "masks": [brush, circle] }))));
        for other in [
            json!({ "quarterTurns": 2 }),
            json!({ "adjustments": { "contrast": 1.0 } }),
            json!({ "adjustments": { "curves": { "red": [{ "x": 0, "y": 1 }, { "x": 255, "y": 255 }] } } }),
            json!({ "adjustments": { "curves": { "master": [{ "x": 30, "y": 30 }, { "x": 255, "y": 255 }] } } }),
            json!({ "adjustments": { "curves": { "blue": [{ "x": 0, "y": 0 }, { "x": 200, "y": 200 }] } } }),
            json!({ "masks": [circle] }),
            json!({ "eyes": [{ "at": [0.5, 0.5], "radius": 0.01, "least": 2.0 }] }),
            json!({ "raw": 1 }),
            json!({ "perspective": { "vertical": 1.0 } }),
        ] {
            assert!(!same(&bare, &edit(other.clone())), "{other}");
        }
        assert!(!same(&edit(json!({ "masks": [circle, circle] })), &edit(json!({ "masks": [circle, brush] }))));
        assert!(!same(&edit(json!({ "masks": [circle] })), &edit(json!({ "masks": [circle, circle] }))));
    }

    /// An app from before 12 leaves the word where it takes the last exposure away.
    #[test]
    fn a_word_on_how_exposure_changes_light_counts_only_with_one() {
        let edit = |adjustments: Value, masks: Value| {
            let none = serde_json::to_value(PhotoEdit::none()).expect("JSON");
            let mut edit = none.as_object().expect("fields").clone();
            edit.extend([("adjustments".to_owned(), adjustments), ("masks".to_owned(), masks)]);
            PhotoEdit::all_known(Value::Object(edit)).expect("an edit")
        };
        let idle = edit(json!({ "process": 2 }), json!([]));
        assert!(idle.is_same_state(None, &PhotoEdit::none(), None));
        assert_eq!(idle.tidied(), PhotoEdit::none());
        let circle = json!({ "centre": [0.5, 0.5], "radii": [0.1, 0.1], "feather": 0 });
        let exposed = json!([{ "circle": circle, "adjustments": { "exposure": 1 } }]);
        let [new, old] = [json!({ "process": 2 }), json!({})].map(|word| edit(word, exposed.clone()));
        assert!(!new.is_same_state(None, &old, None));
        assert_eq!(new.clone().tidied(), new);
        let written = serde_json::to_value(&new).expect("JSON");
        assert_eq!(written["adjustments"], json!({ "process": 2 }), "though it changes nothing else");
    }

    #[test]
    fn a_style_tells_two_states_apart_unless_it_is_the_look_they_have() {
        let look = |strength| Look { name: "silver".to_owned(), strength, lut: None };
        let edit = PhotoEdit {
            adjustments: Adjustments { contrast: 10.0, look: Some(look(60.0)), ..Adjustments::default() },
            ..PhotoEdit::none()
        };
        let kept = EditStyle::in_adjustments(&edit.adjustments, None).expect("a style");
        let named = EditStyle { name: Some("Mine".to_owned()), ..kept.clone() };

        assert!(edit.is_same_state(Some(&kept), &edit, None) && edit.is_same_state(None, &edit, Some(&kept)));
        assert!(!edit.is_same_state(Some(&named), &edit, None));
        assert!(!edit.is_same_state(Some(&named), &edit, Some(&kept)));
        assert!(edit.is_same_state(Some(&named), &edit, Some(&named)));
    }

    #[test]
    fn a_response_may_hold_settings_of_a_later_version_and_a_command_may_not() {
        let later = json!({
            "mirrored": false, "quarterTurns": 1, "straighten": 0.0, "blur": 0.5,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        });
        assert_eq!(serde_json::from_value::<PhotoEdit>(later.clone()).ok(), Some(PhotoEdit::none().turned_by(1)));
        assert!(StrictEdit::deserialize(later).is_err());
        let bent = json!({
            "mirrored": false, "quarterTurns": 1, "straighten": 0.0,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0, "angle": 1 },
        });
        assert!(StrictEdit::deserialize(bent).is_err());
    }
}
