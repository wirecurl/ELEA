//! Masks: parts of a photo with light and colour of their own.

use std::{iter, slice};

use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

use crate::adjustments::{Adjustments, MAX_AMOUNT, MAX_EXPOSURE};

/// The most masks of a photo.
pub const MAX_MASKS: usize = 8;
/// The most parts of a mask beside its own shape, and the most shapes that all masks of a photo have together.
pub const MAX_PARTS: usize = 7;
pub const MAX_SHAPES: usize = 24;
/// The most strokes of a shape, and the most points all strokes of a photo have together.
pub const MAX_STROKES: usize = 100;
pub const MAX_STROKE_POINTS: usize = 3000;
/// The most subjects of a photo that its masks are of, however many masks are of each.
pub const MAX_SUBJECTS: usize = 2;
/// The least distance from where a gradient is whole to where it ends.
pub const MIN_GRADIENT: f64 = 0.001;
/// The least and the largest half axis of a circle.
pub const CIRCLE_RADII: [f64; 2] = [0.005, 2.0];
/// The least and the largest radius of a brush.
pub const BRUSH_RADII: [f64; 2] = [0.002, 0.25];
/// How far a point of a mask may lie from the upper left corner, either way.
pub const MASK_REACH: f64 = 3.0;

/// A part of a photo that gets light and colour beside those of the whole photo.
///
/// It lies in the photo as its file is displayed, before the perspective, turn and crop of the edit, so it stays on
/// what it was made for. All lengths are parts of the longer side of that picture, and points are `[x, y]` from its
/// upper left corner, `x` to the right and `y` down. They may lie outside.
///
/// How much of the mask a place has, from 0 to 1, is worked out in this order:
///
/// 1. The gradient, the circle or the subject, else 0.
/// 2. Each stroke in turn: with `p` what the brush gives, `c + p (1 - c)` where it adds and `c (1 - p)` where it erases.
/// 3. `1 - c` if it is inverted.
/// 4. Each further part in turn: with `q` what the first three steps make of that alone, `c + q (1 - c)` where it adds
///    and `c (1 - q)` where it subtracts. So one that subtracts and is inverted leaves the mask only within its shape.
/// 5. Times what the brightness range leaves of it, and times what the colour range does. So inverting a mask turns its
///    shape around and not its ranges.
///
/// A mask with a subject goes through the first four steps twice, with nothing of the subject anywhere, `n`, and with all of
/// it everywhere, `a`, and has `n + s (a - n)` of itself where there is `s` of the subject. For a subject that is in it once
/// that is what the steps give with `s`. One that is in it several times is the same in all of them, also where it fades:
/// with itself it is itself, and without itself nothing. All shapes of a mask are of the same subject.
///
/// What a mask does to a pixel is defined in the crate `elea-color`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Mask {
    /// A mask has one of a gradient, a circle and a subject at most, and one that has none has strokes.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub gradient: Option<MaskGradient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub circle: Option<MaskCircle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub subject: Option<MaskSubject>,
    /// At most 100, and at most 3000 points in all strokes of a photo.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 100)]
    pub strokes: Vec<BrushStroke>,
    /// Of its own shape, before the parts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inverted: bool,
    /// At most 7, and at most 24 shapes in all masks of a photo, each of which has one of its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 7)]
    pub parts: Vec<MaskPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub brightness: Option<BrightnessRange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub color: Option<TintRange>,
    #[serde(skip_serializing_if = "MaskAdjustments::is_neutral")]
    pub adjustments: MaskAdjustments,
}

/// A further shape of a mask, which adds to what is before it or takes away from it. Its own is as that of a [`Mask`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct MaskPart {
    /// Whether it takes away from the mask instead of adding to it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub subtracts: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inverted: bool,
    /// One of a gradient, a circle and a subject at most, and strokes where there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub gradient: Option<MaskGradient>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub circle: Option<MaskCircle>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub subject: Option<MaskSubject>,
    /// At most 100.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 100)]
    pub strokes: Vec<BrushStroke>,
}

/// What a [`Mask`] and each of its parts has: a gradient, a circle, a subject or none of them, with strokes on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskShape<'a> {
    pub gradient: Option<&'a MaskGradient>,
    pub circle: Option<&'a MaskCircle>,
    pub subject: Option<&'a MaskSubject>,
    pub strokes: &'a [BrushStroke],
    pub inverted: bool,
}

/// Whole up to a line and fading to nothing at another one, both at right angles to the way between two points: with `t`
/// how far along that way a place is, `1 - t² (3 - 2t)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskGradient {
    /// Up to here it is whole.
    pub from: [f64; 2],
    /// From here on there is nothing of it. At least 0.001 away from the other.
    pub to: [f64; 2],
}

/// An ellipse.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskCircle {
    pub centre: [f64; 2],
    /// Half its width and half its height before it is turned, 0.005 to 2.
    pub radii: [f64; 2],
    /// How far it is turned clockwise, -180 to 180 degrees.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// On how much of the way from its edge to its centre it fades, 0 to 100 percent.
    pub feather: f64,
}

/// What a photo is of, its sky or a person in it, as the server found it.
///
/// `POST /api/assets/{id}/subject` tells the map of what it is of, a picture in 8-bit grey of the shape of the photo with
/// 255 where it is all subject. The crate `elea-color` defines how that is drawn to the edges of the photo. A mask is of one
/// subject at most, and all masks of a photo together of two.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaskSubject {
    /// The SHA-256 of the map, a PNG, in lower case. Only one that was found in this photo as this kind is accepted.
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub map: String,
    /// What the map shows. Left out for what the photo is of.
    #[serde(default, skip_serializing_if = "SubjectKind::is_subject", deserialize_with = "SubjectKind::if_known")]
    #[schema(nullable = false)]
    pub kind: SubjectKind,
}

/// A line drawn with a round brush. A stroke that crosses itself is no stronger there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrushStroke {
    /// 0.002 to 0.25.
    pub radius: f64,
    /// On how much of the way from its edge to its middle it fades, 0 to 100 percent.
    pub softness: f64,
    /// Whether it takes away from the mask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erases: bool,
    /// At least one.
    #[schema(min_items = 1)]
    pub points: Vec<[f64; 2]>,
}

/// Leaves a mask only where the photo is this bright, as its file has it, whatever the edit does to its light.
///
/// Brightness is the root of light: 0 for black, 100 for white and about 46 for middle grey. What is brighter or darker
/// fades within 20. It is not that of each pixel but of the brightest thing right around it, so that thin twigs are
/// part of the sky behind them; the crate `elea-color` defines it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrightnessRange {
    /// 0 to 100, and not above `high`. At 0 nothing is too dark.
    pub low: f64,
    /// At 100 nothing is too bright.
    pub high: f64,
    /// Leaves the mask everywhere but there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inverted: bool,
}

/// Leaves a mask only where the photo has this colour, as its file has it, whatever the edit does to its colours.
///
/// A colour is told by how red and how yellow it is in Oklab over its lightness there, in percent, so that it is the same
/// in the sun and in the shade. The crate `elea-color` defines how far from that others count, and how what is around a
/// pixel keeps its noise from doing so.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TintRange {
    /// -100 to 100, green below 0.
    pub red: f64,
    /// -100 to 100, blue below 0.
    pub yellow: f64,
    /// How different other colours may be, 0 to 100.
    pub tolerance: f64,
    /// Leaves the mask everywhere but where the photo has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inverted: bool,
}

/// What of a photo a map shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum SubjectKind {
    /// What the photo is of.
    #[default]
    Subject,
    Sky,
    /// One of the persons in it: where somebody is, not who. `POST /api/assets/{id}/persons` tells their maps.
    Person,
    /// Everyone in it together, where there are at least two. The same request tells their map.
    Everyone,
}

impl SubjectKind {
    #[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
    fn is_subject(&self) -> bool {
        *self == Self::Subject
    }

    /// One of a later version does not keep a client from reading the rest of an edit. [`strict`] refuses it.
    fn if_known<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let kind = serde_json::Value::deserialize(deserializer)?;
        Ok(Self::deserialize(kind).unwrap_or_default())
    }
}

/// What a mask adds to the light and colour of the photo. Neither gets past the end of a slider together. Everything is
/// neutral at 0 and left out then, and all amounts go from -100 to 100 unless they say otherwise.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct MaskAdjustments {
    /// In stops, -5 to 5.
    #[serde(skip_serializing_if = "is_zero")]
    pub exposure: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub contrast: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub highlights: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub shadows: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub whites: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub blacks: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub temperature: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub tint: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub saturation: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub texture: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub clarity: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub dehaze: f64,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes a reference")]
fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

/// Comparisons with NaN are false, so none gets past these.
fn is_part(value: f64) -> bool {
    (0.0..=MAX_AMOUNT).contains(&value)
}

fn is_place(point: [f64; 2]) -> bool {
    point.iter().all(|value| (-MASK_REACH..=MASK_REACH).contains(value))
}

fn is_within(value: f64, [least, most]: [f64; 2]) -> bool {
    (least..=most).contains(&value)
}

impl Mask {
    /// Whether its numbers are in their ranges, it covers a part at all and is of one subject at most.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.parts.len() <= MAX_PARTS
            && Self::subjects_of(slice::from_ref(self)).len() <= 1
            && self.shapes().all(MaskShape::is_valid)
            && self.brightness.is_none_or(BrightnessRange::is_valid)
            && self.color.is_none_or(TintRange::is_valid)
            && self.adjustments.is_valid()
    }

    /// Its own shape and then those of its parts.
    pub fn shapes(&self) -> impl Iterator<Item = MaskShape<'_>> {
        iter::once(self.shape()).chain(self.parts.iter().map(MaskPart::shape))
    }

    /// Without its parts.
    #[must_use]
    pub fn shape(&self) -> MaskShape<'_> {
        let Self { gradient, circle, subject, strokes, inverted, .. } = self;
        let (gradient, circle, subject) = (gradient.as_ref(), circle.as_ref(), subject.as_ref());
        MaskShape { gradient, circle, subject, strokes, inverted: *inverted }
    }

    /// Those of an edit if this version knows all there is about them.
    pub fn all_known<'de, D: Deserializer<'de>>(masks: D) -> Option<Vec<Self>> {
        strict(masks).ok().flatten().filter(|masks| Self::are_valid(masks))
    }

    /// The subject it is of.
    #[must_use]
    pub fn subject(&self) -> Option<&MaskSubject> {
        self.shapes().find_map(|shape| shape.subject)
    }

    /// The subjects that the masks of a photo are of, each once.
    #[must_use]
    pub fn subjects_of(masks: &[Self]) -> Vec<&MaskSubject> {
        let mut subjects = Vec::new();
        for subject in masks.iter().flat_map(Self::shapes).filter_map(|shape| shape.subject) {
            if !subjects.contains(&subject) {
                subjects.push(subject);
            }
        }
        subjects
    }

    /// Whether these may be the masks of a photo.
    #[must_use]
    pub fn are_valid(masks: &[Self]) -> bool {
        let shapes = || masks.iter().flat_map(Self::shapes);
        let points: usize = shapes().flat_map(|shape| shape.strokes).map(|stroke| stroke.points.len()).sum();
        masks.len() <= MAX_MASKS
            && Self::subjects_of(masks).len() <= MAX_SUBJECTS
            && shapes().count() <= MAX_SHAPES
            && points <= MAX_STROKE_POINTS
            && masks.iter().all(Self::is_valid)
    }
}

impl MaskPart {
    #[must_use]
    pub fn shape(&self) -> MaskShape<'_> {
        let Self { gradient, circle, subject, strokes, inverted, .. } = self;
        let (gradient, circle, subject) = (gradient.as_ref(), circle.as_ref(), subject.as_ref());
        MaskShape { gradient, circle, subject, strokes, inverted: *inverted }
    }
}

impl MaskShape<'_> {
    fn is_valid(self) -> bool {
        let shaped = match (self.gradient, self.circle, self.subject) {
            (Some(gradient), None, None) => gradient.is_valid(),
            (None, Some(circle), None) => circle.is_valid(),
            (None, None, Some(subject)) => subject.is_valid(),
            (None, None, None) => !self.strokes.is_empty(),
            _ => false,
        };
        shaped && self.strokes.len() <= MAX_STROKES && self.strokes.iter().all(BrushStroke::is_valid)
    }
}

impl MaskGradient {
    fn is_valid(self) -> bool {
        let [[x, y], [to_x, to_y]] = [self.from, self.to];
        is_place(self.from) && is_place(self.to) && (to_x - x).hypot(to_y - y) >= MIN_GRADIENT
    }
}

impl MaskCircle {
    fn is_valid(self) -> bool {
        is_place(self.centre)
            && self.radii.into_iter().all(|radius| is_within(radius, CIRCLE_RADII))
            && is_within(self.angle, [-180.0, 180.0])
            && is_part(self.feather)
    }
}

impl MaskSubject {
    fn is_valid(&self) -> bool {
        self.map.len() == 64 && self.map.bytes().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
    }
}

impl BrushStroke {
    fn is_valid(&self) -> bool {
        is_within(self.radius, BRUSH_RADII)
            && is_part(self.softness)
            && !self.points.is_empty()
            && self.points.iter().copied().all(is_place)
    }
}

impl BrightnessRange {
    fn is_valid(self) -> bool {
        is_part(self.low) && is_part(self.high) && self.low <= self.high
    }
}

impl TintRange {
    fn is_valid(self) -> bool {
        [self.red, self.yellow].iter().all(|part| (-MAX_AMOUNT..=MAX_AMOUNT).contains(part)) && is_part(self.tolerance)
    }
}

impl MaskAdjustments {
    #[must_use]
    pub fn is_neutral(&self) -> bool {
        *self == Self::default()
    }

    fn is_valid(&self) -> bool {
        self.on(&Adjustments::default()) == Adjustments::default().with(self)
    }

    /// The light and colour of a photo that has `photo` where all of this mask is.
    #[must_use]
    pub fn on(&self, photo: &Adjustments) -> Adjustments {
        let mut result = photo.with(self);
        result.exposure = result.exposure.clamp(-MAX_EXPOSURE, MAX_EXPOSURE);
        for amount in result.masked_mut() {
            *amount = amount.clamp(-MAX_AMOUNT, MAX_AMOUNT);
        }
        result
    }
}

impl Adjustments {
    /// The sliders with ends at 100 that a mask has, too.
    fn masked_mut(&mut self) -> [&mut f64; 11] {
        [
            &mut self.contrast,
            &mut self.highlights,
            &mut self.shadows,
            &mut self.whites,
            &mut self.blacks,
            &mut self.temperature,
            &mut self.tint,
            &mut self.saturation,
            &mut self.texture,
            &mut self.clarity,
            &mut self.dehaze,
        ]
    }

    /// These with what a mask adds, wherever that leads.
    fn with(&self, mask: &MaskAdjustments) -> Self {
        let MaskAdjustments {
            exposure,
            contrast,
            highlights,
            shadows,
            whites,
            blacks,
            temperature,
            tint,
            saturation,
            texture,
            clarity,
            dehaze,
        } = *mask;
        let amounts =
            [contrast, highlights, shadows, whites, blacks, temperature, tint, saturation, texture, clarity, dehaze];
        let mut result = self.clone();
        result.exposure += exposure;
        result.masked_mut().into_iter().zip(amounts).for_each(|(amount, more)| *amount += more);
        result
    }
}

/// Masks that refuse fields they do not know, which responses may have.
pub(crate) fn strict<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<Mask>>, D::Error> {
    let masks = Vec::<StrictMask>::deserialize(deserializer)?;
    Ok(Some(masks.into_iter().map(|StrictMask(mask)| mask).collect()))
}

struct StrictMask(Mask);

impl<'de> Deserialize<'de> for StrictMask {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Default, Deserialize)]
        #[serde(rename_all = "camelCase", default, deny_unknown_fields)]
        struct Fields {
            #[serde(deserialize_with = "present::<_, StrictGradient, _>")]
            gradient: Option<MaskGradient>,
            #[serde(deserialize_with = "present::<_, StrictCircle, _>")]
            circle: Option<MaskCircle>,
            #[serde(deserialize_with = "present::<_, StrictSubject, _>")]
            subject: Option<MaskSubject>,
            strokes: Vec<StrictStroke>,
            inverted: bool,
            parts: Vec<StrictPart>,
            #[serde(deserialize_with = "present::<_, StrictRange, _>")]
            brightness: Option<BrightnessRange>,
            #[serde(deserialize_with = "present::<_, StrictTint, _>")]
            color: Option<TintRange>,
            #[serde(with = "StrictAdjustments")]
            adjustments: MaskAdjustments,
        }
        let Fields { gradient, circle, subject, strokes, inverted, parts, brightness, color, adjustments } =
            Fields::deserialize(deserializer)?;
        let strokes = strokes.into_iter().map(BrushStroke::from).collect();
        let parts = parts.into_iter().map(MaskPart::from).collect();
        Ok(Self(Mask { gradient, circle, subject, strokes, inverted, parts, brightness, color, adjustments }))
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct StrictPart {
    subtracts: bool,
    inverted: bool,
    #[serde(deserialize_with = "present::<_, StrictGradient, _>")]
    gradient: Option<MaskGradient>,
    #[serde(deserialize_with = "present::<_, StrictCircle, _>")]
    circle: Option<MaskCircle>,
    #[serde(deserialize_with = "present::<_, StrictSubject, _>")]
    subject: Option<MaskSubject>,
    strokes: Vec<StrictStroke>,
}

impl From<StrictPart> for MaskPart {
    fn from(StrictPart { subtracts, inverted, gradient, circle, subject, strokes }: StrictPart) -> Self {
        let strokes = strokes.into_iter().map(BrushStroke::from).collect();
        Self { subtracts, inverted, gradient, circle, subject, strokes }
    }
}

/// A field that is there, which may not be null.
fn present<'de, D: Deserializer<'de>, S: Deserialize<'de> + Into<T>, T>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    S::deserialize(deserializer).map(|value| Some(value.into()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictGradient {
    from: [f64; 2],
    to: [f64; 2],
}

impl From<StrictGradient> for MaskGradient {
    fn from(StrictGradient { from, to }: StrictGradient) -> Self {
        Self { from, to }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictCircle {
    centre: [f64; 2],
    radii: [f64; 2],
    #[serde(default)]
    angle: f64,
    feather: f64,
}

impl From<StrictCircle> for MaskCircle {
    fn from(StrictCircle { centre, radii, angle, feather }: StrictCircle) -> Self {
        Self { centre, radii, angle, feather }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictSubject {
    map: String,
    #[serde(default)]
    kind: SubjectKind,
}

impl From<StrictSubject> for MaskSubject {
    fn from(StrictSubject { map, kind }: StrictSubject) -> Self {
        Self { map, kind }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictStroke {
    radius: f64,
    softness: f64,
    #[serde(default)]
    erases: bool,
    points: Vec<[f64; 2]>,
}

impl From<StrictStroke> for BrushStroke {
    fn from(StrictStroke { radius, softness, erases, points }: StrictStroke) -> Self {
        Self { radius, softness, erases, points }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictRange {
    low: f64,
    high: f64,
    #[serde(default)]
    inverted: bool,
}

impl From<StrictRange> for BrightnessRange {
    fn from(StrictRange { low, high, inverted }: StrictRange) -> Self {
        Self { low, high, inverted }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StrictTint {
    red: f64,
    yellow: f64,
    tolerance: f64,
    #[serde(default)]
    inverted: bool,
}

impl From<StrictTint> for TintRange {
    fn from(StrictTint { red, yellow, tolerance, inverted }: StrictTint) -> Self {
        Self { red, yellow, tolerance, inverted }
    }
}

#[derive(Deserialize)]
#[serde(remote = "MaskAdjustments", rename_all = "camelCase", deny_unknown_fields)]
struct StrictAdjustments {
    #[serde(default)]
    exposure: f64,
    #[serde(default)]
    contrast: f64,
    #[serde(default)]
    highlights: f64,
    #[serde(default)]
    shadows: f64,
    #[serde(default)]
    whites: f64,
    #[serde(default)]
    blacks: f64,
    #[serde(default)]
    temperature: f64,
    #[serde(default)]
    tint: f64,
    #[serde(default)]
    saturation: f64,
    #[serde(default)]
    texture: f64,
    #[serde(default)]
    clarity: f64,
    #[serde(default)]
    dehaze: f64,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[derive(Debug, Deserialize)]
    struct Request {
        #[serde(default, deserialize_with = "strict")]
        masks: Option<Vec<Mask>>,
    }

    fn read(mask: &Value) -> Result<Mask, serde_json::Error> {
        let request = serde_json::from_value::<Request>(json!({ "masks": [mask] }))?;
        Ok(request.masks.and_then(|mut masks| masks.pop()).expect("one mask"))
    }

    /// `mask` with `value` in the place that `path` leads to.
    fn with(mask: &Value, path: &str, value: Value) -> Value {
        let mut mask = mask.clone();
        *mask.pointer_mut(path).unwrap_or_else(|| panic!("nothing at {path}")) = value;
        mask
    }

    fn full() -> Value {
        json!({
            "gradient": { "from": [0.5, 0.1], "to": [0.5, 0.4] },
            "strokes": [{ "radius": 0.05, "softness": 50.0, "erases": true, "points": [[0.1, 0.2], [0.3, 0.2]] }],
            "inverted": true,
            "brightness": { "low": 40.0, "high": 100.0 },
            "color": { "red": 12.5, "yellow": -30.0, "tolerance": 30.0 },
            "adjustments": { "exposure": -1.0, "contrast": 1.0, "highlights": 2.0, "shadows": 3.0, "whites": 4.0,
                "blacks": 5.0, "temperature": 6.0, "tint": 7.0, "saturation": 8.0, "texture": 9.0, "clarity": 10.0,
                "dehaze": 11.0 },
        })
    }

    fn circle() -> Value {
        json!({ "circle": { "centre": [0.5, 0.3], "radii": [0.2, 0.1], "angle": 30.0, "feather": 50.0 } })
    }

    fn combined() -> Value {
        json!({
            "gradient": { "from": [0.5, 0.1], "to": [0.5, 0.4] },
            "parts": [
                { "subtracts": true, "inverted": true, "circle": circle()["circle"] },
                { "gradient": { "from": [0.1, 0.1], "to": [0.2, 0.4] },
                    "strokes": [{ "radius": 0.05, "softness": 50.0, "points": [[0.1, 0.2]] }] },
            ],
            "brightness": { "low": 40.0, "high": 100.0, "inverted": true },
            "color": { "red": 12.5, "yellow": -30.0, "tolerance": 30.0, "inverted": true },
        })
    }

    /// The subject all around it, painted on, without a further one.
    fn subject() -> Value {
        let map = "0123456789abcdef".repeat(4);
        json!({
            "subject": { "map": map },
            "strokes": [{ "radius": 0.05, "softness": 50.0, "points": [[0.1, 0.2]] }],
            "inverted": true,
            "parts": [{ "subtracts": true, "subject": { "map": map } }],
        })
    }

    fn sky() -> Value {
        let map = "fedcba9876543210".repeat(4);
        json!({
            "circle": circle()["circle"],
            "parts": [
                { "subject": { "map": map, "kind": "sky" } },
                { "subtracts": true, "inverted": true, "subject": { "map": map, "kind": "sky" } },
            ],
        })
    }

    #[test]
    fn a_mask_is_written_as_it_was_read_and_leaves_out_what_it_has_not() {
        for mask in [full(), circle(), combined(), subject(), sky()] {
            let known = read(&mask).expect("known fields only");
            assert!(known.is_valid());
            assert_eq!(serde_json::to_value(&known).expect("JSON"), mask);
            assert_eq!(serde_json::from_value::<Mask>(mask).expect("a mask"), known);
        }
        assert_eq!(serde_json::from_value::<Request>(json!({})).expect("no masks").masks, None);
        assert!(serde_json::from_value::<Request>(json!({ "masks": null })).is_err());
    }

    #[test]
    fn fields_of_a_later_version_are_refused_only_in_requests() {
        let full = full();
        for path in ["", "/gradient", "/strokes/0", "/brightness", "/color", "/adjustments"] {
            let mut later = full.clone();
            later.pointer_mut(path).expect("a place")["later"] = json!(1);
            assert!(serde_json::from_value::<Mask>(later.clone()).is_ok(), "{path}");
            assert!(read(&later).is_err(), "{path}");
        }
        for (mask, path) in [
            (circle(), "/circle"),
            (combined(), "/parts/0"),
            (combined(), "/parts/0/circle"),
            (combined(), "/parts/1/gradient"),
            (combined(), "/parts/1/strokes/0"),
            (subject(), "/subject"),
            (subject(), "/parts/0/subject"),
            (sky(), "/parts/1/subject"),
        ] {
            let mut later = mask;
            later.pointer_mut(path).expect("a place")["later"] = json!(1);
            assert!(serde_json::from_value::<Mask>(later.clone()).is_ok(), "{path}");
            assert!(read(&later).is_err(), "{path}");
        }
        for path in ["/parts", "/parts/0", "/parts/0/circle", "/parts/1/strokes", "/parts/0/subtracts"] {
            assert!(read(&with(&combined(), path, Value::Null)).is_err(), "{path}");
        }
        for path in ["/subject", "/subject/map", "/parts/0/subject"] {
            assert!(read(&with(&subject(), path, Value::Null)).is_err(), "{path}");
        }
        assert!(read(&json!({ "subject": {} })).is_err());
        for path in
            ["/gradient", "/brightness", "/color", "/color/red", "/adjustments", "/strokes", "/strokes/0/points/0/1"]
        {
            assert!(read(&with(&full, path, Value::Null)).is_err(), "{path}");
        }
        assert!(read(&with(&full, "/gradient/from", json!([0.1, 0.2, 0.3]))).is_err());
    }

    #[test]
    fn numbers_out_of_their_ranges_are_not_valid() {
        let (full, circle, combined) = (full(), circle(), combined());
        for (mask, path, value) in [
            (&full, "/gradient/from/0", json!(3.1)),
            (&full, "/gradient/to/1", json!(-3.1)),
            (&full, "/gradient/to", json!([0.5, 0.1005])),
            (&circle, "/circle/centre/1", json!(-3.1)),
            (&circle, "/circle/radii/0", json!(0.004)),
            (&circle, "/circle/radii/1", json!(2.1)),
            (&circle, "/circle/angle", json!(180.5)),
            (&circle, "/circle/feather", json!(-1)),
            (&circle, "/circle/feather", json!(100.5)),
            (&full, "/strokes/0/radius", json!(0.001)),
            (&full, "/strokes/0/radius", json!(0.26)),
            (&full, "/strokes/0/softness", json!(101)),
            (&full, "/strokes/0/points", json!([])),
            (&full, "/strokes/0/points/1/0", json!(4)),
            (&full, "/brightness/low", json!(-1)),
            (&full, "/brightness/high", json!(101)),
            (&full, "/brightness/high", json!(39)),
            (&full, "/color/red", json!(100.5)),
            (&full, "/color/yellow", json!(-100.5)),
            (&full, "/color/tolerance", json!(-1)),
            (&full, "/color/tolerance", json!(100.5)),
            (&combined, "/parts/0/circle/angle", json!(180.5)),
            (&combined, "/parts/1/gradient/to/1", json!(-3.1)),
            (&combined, "/parts/1/strokes/0/radius", json!(0.26)),
            (&combined, "/parts/1", json!({ "subtracts": true })),
            (&full, "/adjustments/exposure", json!(5.5)),
            (&full, "/adjustments/contrast", json!(-100.5)),
            (&full, "/adjustments/dehaze", json!(100.5)),
        ] {
            assert!(!read(&with(mask, path, value.clone())).expect("a mask").is_valid(), "{path}: {value}");
        }
    }

    #[test]
    fn no_number_that_is_none_is_valid() {
        let circle = read(&circle()).expect("a mask").circle.expect("a circle");
        let gradient = MaskGradient { from: [0.0, 0.0], to: [1.0, 0.0] };
        let stroke = BrushStroke { radius: 0.1, softness: 0.0, erases: false, points: vec![[0.0, 0.0]] };
        let range = BrightnessRange { low: 0.0, high: 100.0, inverted: false };
        let color = TintRange { red: 0.0, yellow: 0.0, tolerance: 30.0, inverted: false };
        for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(!MaskGradient { from: [number, 0.0], ..gradient }.is_valid());
            assert!(!MaskGradient { to: [0.0, number], ..gradient }.is_valid());
            assert!(!MaskCircle { centre: [number, 0.0], ..circle }.is_valid());
            assert!(!MaskCircle { radii: [0.1, number], ..circle }.is_valid());
            assert!(!MaskCircle { angle: number, ..circle }.is_valid());
            assert!(!MaskCircle { feather: number, ..circle }.is_valid());
            assert!(!BrushStroke { radius: number, ..stroke.clone() }.is_valid());
            assert!(!BrushStroke { softness: number, ..stroke.clone() }.is_valid());
            assert!(!BrushStroke { points: vec![[0.0, 0.0], [0.0, number]], ..stroke.clone() }.is_valid());
            assert!(!BrightnessRange { low: number, ..range }.is_valid());
            assert!(!BrightnessRange { high: number, ..range }.is_valid());
            assert!(!TintRange { red: number, ..color }.is_valid());
            assert!(!TintRange { yellow: number, ..color }.is_valid());
            assert!(!TintRange { tolerance: number, ..color }.is_valid());
            assert!(!MaskAdjustments { exposure: number, ..MaskAdjustments::default() }.is_valid());
            assert!(!MaskAdjustments { clarity: number, ..MaskAdjustments::default() }.is_valid());
        }
    }

    #[test]
    fn a_mask_covers_a_part_of_one_shape() {
        assert!(!Mask::default().is_valid(), "nothing");
        assert!(!Mask { inverted: true, ..Mask::default() }.is_valid(), "the whole photo");
        let mut both = full();
        both["circle"] = circle()["circle"].clone();
        assert!(!read(&both).expect("a mask").is_valid());
        let painted = Mask { strokes: read(&full()).expect("a mask").strokes, ..Mask::default() };
        assert!(painted.is_valid());
        let many = |count| Mask { strokes: vec![painted.strokes[0].clone(); count], ..Mask::default() };
        assert!(many(MAX_STROKES).is_valid() && !many(MAX_STROKES + 1).is_valid());
        let part = |mask: Mask| MaskPart { circle: mask.circle, strokes: mask.strokes, ..MaskPart::default() };
        let of = |parts: Vec<MaskPart>| Mask { parts, ..painted.clone() };
        assert!(of(vec![part(many(MAX_STROKES))]).is_valid() && !of(vec![part(many(MAX_STROKES + 1))]).is_valid());
        let round = part(read(&circle()).expect("a mask"));
        assert!(of(vec![round.clone(); MAX_PARTS]).is_valid() && !of(vec![round.clone(); MAX_PARTS + 1]).is_valid());
        assert!(!Mask { parts: vec![round.clone()], ..Mask::default() }.is_valid(), "nothing to begin with");
        let gradient = Some(MaskGradient { from: [0.0, 0.0], to: [1.0, 0.0] });
        assert!(!of(vec![MaskPart { gradient, ..round }]).is_valid(), "two shapes in one part");
    }

    #[test]
    fn a_subject_is_what_the_photo_is_of_unless_it_says_so() {
        let plain = subject();
        let of = |kind: Value| {
            let mut mask = plain.clone();
            mask["subject"]["kind"] = kind;
            mask
        };
        let kind = |mask: &Value| read(mask).map(|mask| mask.subject.expect("a subject").kind).ok();
        assert_eq!(kind(&plain), Some(SubjectKind::Subject));
        assert_eq!(kind(&of(json!("sky"))), Some(SubjectKind::Sky));
        assert_eq!(kind(&of(json!("person"))), Some(SubjectKind::Person));
        let named = read(&of(json!("subject"))).expect("a mask");
        assert_eq!(serde_json::to_value(named).expect("JSON"), plain, "it is never written");
        for later in [json!("face"), json!("Sky"), json!(""), json!(1), json!(["sky"]), Value::Null] {
            assert_eq!(kind(&of(later.clone())), None, "{later}");
            let told = serde_json::from_value::<Mask>(of(later.clone()));
            assert!(told.is_ok_and(|mask| mask.subject.is_some()), "{later} leaves the rest readable");
        }
    }

    #[test]
    fn a_mask_is_of_one_subject_and_a_photo_has_two() {
        let of = |map: &str, kind: SubjectKind| MaskSubject { map: map.to_owned(), kind };
        let (one, other) = (of(&"0a".repeat(32), SubjectKind::Subject), of(&"f9".repeat(32), SubjectKind::Sky));
        let third = of(&"77".repeat(32), SubjectKind::Sky);
        for map in ["", "0a", &"0A".repeat(32), &"0g".repeat(32), &"0a".repeat(33), &"é".repeat(32)] {
            let subject = Some(of(map, SubjectKind::Sky));
            assert!(!Mask { subject, ..Mask::default() }.is_valid(), "{map}");
        }
        let mask = |subject: &MaskSubject| Mask { subject: Some(subject.clone()), ..Mask::default() };
        let part = |subject: &MaskSubject| MaskPart { subject: Some(subject.clone()), ..MaskPart::default() };
        let round = read(&circle()).expect("a mask");
        assert!(mask(&one).is_valid() && !Mask { circle: round.circle, ..mask(&one) }.is_valid());
        let both = |first: &MaskSubject, second: &MaskSubject| {
            [Mask { parts: vec![part(first)], ..round.clone() }, mask(second)]
        };
        assert!(Mask::are_valid(&both(&one, &one)) && Mask::are_valid(&both(&one, &other)));
        assert!(Mask::are_valid(&[both(&one, &other), both(&other, &one)].concat()));
        assert!(!Mask::are_valid(&[both(&one, &other).as_slice(), &[mask(&third)]].concat()), "three maps");
        let [somebody, another] = ["3c", "4d"].map(|map| of(&map.repeat(32), SubjectKind::Person));
        assert!(Mask::are_valid(&both(&somebody, &another)) && Mask::are_valid(&both(&somebody, &other)));
        assert!(!Mask::are_valid(&[both(&somebody, &another).as_slice(), &[mask(&other)]].concat()), "three maps");
        assert!(!Mask { parts: vec![part(&another)], ..mask(&somebody) }.is_valid(), "two in one mask");
        for second in [&other, &third, &of(&one.map, SubjectKind::Sky)] {
            assert!(!Mask { parts: vec![part(second)], ..mask(&one) }.is_valid());
            assert!(!Mask { parts: vec![part(&one), part(second)], ..round.clone() }.is_valid());
        }
        assert_eq!(Mask::subjects_of(&both(&other, &one)), [&other, &one]);
        assert_eq!(Mask::subjects_of(&both(&one, &one)), [&one]);
        assert_eq!(both(&other, &one)[0].subject(), Some(&other));
        assert_eq!((Mask::subjects_of(slice::from_ref(&round)), round.subject()), (Vec::new(), None));
    }

    #[test]
    fn a_photo_has_a_few_masks_and_their_strokes_some_points_together() {
        let circle = read(&circle()).expect("a mask");
        assert!(Mask::are_valid(&[]) && Mask::are_valid(&vec![circle.clone(); MAX_MASKS]));
        assert!(!Mask::are_valid(&vec![circle.clone(); MAX_MASKS + 1]));
        assert!(!Mask::are_valid(&[circle.clone(), Mask::default()]));
        let painted = |points| {
            let stroke = BrushStroke { radius: 0.1, softness: 0.0, erases: false, points: vec![[0.5, 0.5]; points] };
            Mask { strokes: vec![stroke], ..Mask::default() }
        };
        assert!(Mask::are_valid(&[painted(MAX_STROKE_POINTS - 1), painted(1)]));
        assert!(!Mask::are_valid(&[painted(MAX_STROKE_POINTS - 1), painted(2)]));
        let with = |mask: &Mask, part: MaskPart, count| Mask { parts: vec![part; count], ..mask.clone() };
        let more = |points| MaskPart { strokes: painted(points).strokes, ..MaskPart::default() };
        assert!(Mask::are_valid(&[with(&painted(1), more(MAX_STROKE_POINTS - 1), 1)]));
        assert!(!Mask::are_valid(&[with(&painted(1), more(MAX_STROKE_POINTS), 1)]));
        let eight = with(&circle, MaskPart { circle: circle.circle, ..MaskPart::default() }, MAX_PARTS);
        let most = vec![eight; MAX_SHAPES / (MAX_PARTS + 1)];
        assert!(Mask::are_valid(&most));
        assert!(!Mask::are_valid(&[most, vec![circle.clone()]].concat()));
    }

    #[test]
    fn a_mask_adds_to_the_photo_up_to_the_ends_of_the_sliders() {
        let photo = Adjustments { exposure: 1.0, contrast: 80.0, vibrance: 5.0, ..Adjustments::default() };
        let mask = MaskAdjustments { exposure: 0.5, contrast: 40.0, dehaze: -20.0, ..MaskAdjustments::default() };
        let expected = Adjustments { exposure: 1.5, contrast: 100.0, dehaze: -20.0, ..photo.clone() };
        assert_eq!(mask.on(&photo), expected);
        let dark = MaskAdjustments { exposure: -5.0, ..MaskAdjustments::default() };
        assert_eq!(dark.on(&Adjustments { exposure: -3.0, ..photo.clone() }).exposure, -5.0);
        assert_eq!(MaskAdjustments::default().on(&photo), photo);
        let all = read(&full()).expect("a mask").adjustments.on(&Adjustments::default());
        let sliders = json!({ "exposure": -1.0, "contrast": 1.0, "highlights": 2.0, "shadows": 3.0, "whites": 4.0,
            "blacks": 5.0, "temperature": 6.0, "tint": 7.0, "saturation": 8.0, "texture": 9.0, "clarity": 10.0,
            "dehaze": 11.0 });
        assert_eq!(serde_json::to_value(all).expect("JSON"), sliders);
    }
}
