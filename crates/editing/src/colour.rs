//! Light and colour of a photo while they are changed.

use std::sync::Arc;

use elea_color::{Base, asks_for_light};
use elea_detail::RADII;
use elea_protocol::{
    Adjustments, CURVE_END, ColorRange, ColorRanges, CurvePoint, Curves, EditStyle, Exposing, Grading, MAX_AMOUNT,
    MAX_CURVE_POINTS, MAX_EXPOSURE, Mask, PhotoEdit, Tone, settle,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{Settings, Subjects};

/// The least distance between two points of a curve, so that a new one can be taken apart from its neighbours.
const GAP: f64 = 4.0;
/// Into how many parts the line of a curve is cut.
const CURVE_PARTS: u8 = 64;

/// A number of light and colour. Ranges are counted in the order of their hues from red, tones as dark, middle, light
/// and all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    EvenLight,
    Temperature,
    Tint,
    Vibrance,
    Saturation,
    Texture,
    Clarity,
    Dehaze,
    Sharpness,
    /// How wide the edges are that get sharper, in pixels of the file.
    SharpnessRadius,
    /// How much contrast an area needs to get sharper.
    SharpnessProtection,
    /// How much noise goes, from the light and from the colour.
    Noise,
    ColorNoise,
    /// How dark or bright it makes the corners.
    Vignette,
    /// How far from the middle of the photo it begins.
    VignetteMidpoint,
    /// How soft its edge is.
    VignetteFeather,
    /// From a rectangle over the shape of the photo to a circle.
    VignetteRoundness,
    /// How strong it is.
    Grain,
    /// How large it is as a part of the photo.
    GrainSize,
    /// From even to clumped.
    GrainRoughness,
    Range(usize, ColorPart),
    Tone(usize, ColorPart),
    Balance,
    Blending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPart {
    Hue,
    Saturation,
    Luminance,
}

/// Which channels a tone curve bends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    All,
    Red,
    Green,
    Blue,
}

/// Settings that are taken back together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Curves,
    Ranges,
    Grading,
}

impl Setting {
    /// Its least and its greatest value.
    #[must_use]
    pub fn limits(self) -> (f64, f64) {
        match self {
            Self::Exposure => (-MAX_EXPOSURE, MAX_EXPOSURE),
            Self::Tone(_, ColorPart::Hue) => (0.0, 360.0),
            Self::SharpnessRadius => (RADII[0], RADII[1]),
            Self::EvenLight
            | Self::Sharpness
            | Self::SharpnessProtection
            | Self::Noise
            | Self::ColorNoise
            | Self::VignetteMidpoint
            | Self::VignetteFeather
            | Self::Grain
            | Self::GrainSize
            | Self::GrainRoughness
            | Self::Tone(_, ColorPart::Saturation)
            | Self::Blending => (0.0, MAX_AMOUNT),
            _ => (-MAX_AMOUNT, MAX_AMOUNT),
        }
    }

    /// The value closest to this one that it can have, as fine as any control shows it; neutral for no number.
    pub(crate) fn within_limits(self, value: f64) -> f64 {
        let (low, high) = self.limits();
        // Without the sign a zero may have.
        if value.is_nan() { self.neutral() } else { (value.clamp(low, high) * 100.0).round() / 100.0 + 0.0 }
    }

    /// The value that changes nothing.
    #[must_use]
    pub fn neutral(self) -> f64 {
        self.of(&Adjustments::default())
    }

    #[must_use]
    pub fn of(self, adjustments: &Adjustments) -> f64 {
        // The place to read from is the one to write to.
        self.place(&mut adjustments.clone()).map_or(0.0, |value| *value)
    }

    /// `None` for a range or a tone there is not.
    fn place(self, adjustments: &mut Adjustments) -> Option<&mut f64> {
        Some(match self {
            Self::Exposure => &mut adjustments.exposure,
            Self::Contrast => &mut adjustments.contrast,
            Self::Highlights => &mut adjustments.highlights,
            Self::Shadows => &mut adjustments.shadows,
            Self::Whites => &mut adjustments.whites,
            Self::Blacks => &mut adjustments.blacks,
            Self::EvenLight => &mut adjustments.even_light,
            Self::Temperature => &mut adjustments.temperature,
            Self::Tint => &mut adjustments.tint,
            Self::Vibrance => &mut adjustments.vibrance,
            Self::Saturation => &mut adjustments.saturation,
            Self::Texture => &mut adjustments.texture,
            Self::Clarity => &mut adjustments.clarity,
            Self::Dehaze => &mut adjustments.dehaze,
            Self::Sharpness => &mut adjustments.sharpness.amount,
            Self::SharpnessRadius => &mut adjustments.sharpness.radius,
            Self::SharpnessProtection => &mut adjustments.sharpness.protection,
            Self::Noise => &mut adjustments.noise,
            Self::ColorNoise => &mut adjustments.color_noise,
            Self::Vignette => &mut adjustments.vignette.amount,
            Self::VignetteMidpoint => &mut adjustments.vignette.midpoint,
            Self::VignetteFeather => &mut adjustments.vignette.feather,
            Self::VignetteRoundness => &mut adjustments.vignette.roundness,
            Self::Grain => &mut adjustments.grain.amount,
            Self::GrainSize => &mut adjustments.grain.size,
            Self::GrainRoughness => &mut adjustments.grain.roughness,
            Self::Range(index, part) => {
                let ColorRange { hue, saturation, luminance } = adjustments.ranges.all_mut().into_iter().nth(index)?;
                part.of(hue, saturation, luminance)
            }
            Self::Tone(index, part) => {
                let Tone { hue, saturation, luminance } = adjustments.grading.all_mut().into_iter().nth(index)?;
                part.of(hue, saturation, luminance)
            }
            Self::Balance => &mut adjustments.grading.balance,
            Self::Blending => &mut adjustments.grading.blending,
        })
    }
}

impl ColorPart {
    fn of<'a>(self, hue: &'a mut f64, saturation: &'a mut f64, luminance: &'a mut f64) -> &'a mut f64 {
        match self {
            Self::Hue => hue,
            Self::Saturation => saturation,
            Self::Luminance => luminance,
        }
    }
}

impl Channel {
    /// The points of the curve, at least the two ends of a straight line.
    pub(crate) fn points(self, adjustments: &Adjustments) -> Vec<CurvePoint> {
        let curves = &adjustments.curves;
        let points = match self {
            Self::All => &curves.master,
            Self::Red => &curves.red,
            Self::Green => &curves.green,
            Self::Blue => &curves.blue,
        };
        if points.len() < 2 { CurvePoint::STRAIGHT.to_vec() } else { points.clone() }
    }

    fn set(self, adjustments: &mut Adjustments, points: Vec<CurvePoint>) {
        let curves = &mut adjustments.curves;
        let curve = match self {
            Self::All => &mut curves.master,
            Self::Red => &mut curves.red,
            Self::Green => &mut curves.green,
            Self::Blue => &mut curves.blue,
        };
        // More points on the line do nothing either, but somebody put them there to drag them next.
        *curve = if points == CurvePoint::STRAIGHT { Vec::new() } else { points };
    }
}

/// The points with the one at `index` moved, between its neighbours.
fn moved(mut points: Vec<CurvePoint>, index: usize, x: f64, y: f64) -> Vec<CurvePoint> {
    let low = index.checked_sub(1).and_then(|before| points.get(before)).map_or(0.0, |before| before.x + GAP);
    let high = points.get(index + 1).map_or(CURVE_END, |after| after.x - GAP);
    if let Some(point) = points.get_mut(index)
        && !x.is_nan()
        && !y.is_nan()
    {
        *point = CurvePoint::new(x.min(high).max(low).round(), y.clamp(0.0, CURVE_END).round());
    }
    points
}

/// The points with one more at `x`, on the curve unless `y` says where, and its index; `None` when there is no room.
fn with_point(mut points: Vec<CurvePoint>, x: f64, y: Option<f64>) -> Option<(Vec<CurvePoint>, usize)> {
    let index = points.iter().position(|point| point.x > x).filter(|index| *index > 0)?;
    if points.len() >= MAX_CURVE_POINTS || x - points[index - 1].x < GAP || points[index].x - x < GAP {
        return None;
    }
    let y = y.filter(|y| !y.is_nan()).unwrap_or_else(|| height(&points, x / CURVE_END) * CURVE_END);
    points.insert(index, CurvePoint::new(x.round(), y.clamp(0.0, CURVE_END).round()));
    Some((points, index))
}

/// The middle of the widest gap between two points.
fn widest_gap(points: &[CurvePoint]) -> f64 {
    let gaps = points.windows(2).map(|pair| (pair[1].x - pair[0].x, f64::midpoint(pair[0].x, pair[1].x)));
    gaps.reduce(|best, gap| if gap.0 > best.0 { gap } else { best }).map_or(0.0, |(_, middle)| middle)
}

/// How high a curve is at `x`, both from 0 to 1.
fn height(points: &[CurvePoint], x: f64) -> f64 {
    elea_color::Spline::through(points).map_or(x, |spline| spline.at(x))
}

/// Light and colour of a photo and the style in them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Colour {
    pub adjustments: Adjustments,
    pub style: Option<EditStyle>,
    /// What they start from, on whose scale the temperatures are.
    pub base: Base,
    /// The settings they came from, for what a later version wrote among them.
    origin: Option<Arc<Origin>>,
}

#[derive(Debug, PartialEq)]
struct Origin {
    adjustments: (Value, Adjustments),
    style: (Value, Option<EditStyle>),
}

impl Origin {
    /// Light and colour without the style that was in them, as they came and as this version reads them.
    fn own(&self) -> (&Value, Adjustments) {
        match &self.style {
            (raw, Some(style)) => (raw.get("own").unwrap_or(&Value::Null), style.own.clone()),
            (_, None) => (&self.adjustments.0, self.adjustments.1.clone()),
        }
    }
}

impl Colour {
    pub(crate) fn of(settings: Option<&Settings>) -> Self {
        settings.map(|settings| Self::of_json(settings.colour()).starting_from(settings.base())).unwrap_or_default()
    }

    /// The same numbers for another base, where they mean something else.
    #[must_use]
    pub fn starting_from(self, base: Base) -> Self {
        Self { base, ..self }
    }

    /// Of light and colour and the style in them as [`Settings::colour`] gives them, from the picture.
    #[must_use]
    pub fn of_json([adjustments, style]: [Value; 2]) -> Self {
        if adjustments.is_null() && style.is_null() {
            return Self::default();
        }
        let known = (Adjustments::deserialize(&adjustments).unwrap_or_default(), EditStyle::deserialize(&style).ok());
        let origin = Origin { adjustments: (adjustments, known.0.clone()), style: (style, known.1.clone()) };
        Self { adjustments: known.0, style: known.1, base: Base::Picture, origin: Some(Arc::new(origin)) }
    }

    /// The edit with the turn and crop of `geometry`, and with what else only a later version knows in `now`.
    pub(crate) fn settings(&self, now: Option<&Settings>, geometry: &PhotoEdit) -> Option<Settings> {
        Settings::made(Settings::with_base(now, self.base).as_ref(), geometry, self.json())
    }

    /// Light and colour and the style in them as they are sent, with all that a later version wrote among them.
    #[must_use]
    pub fn json(&self) -> [Value; 2] {
        let Some(origin) = &self.origin else {
            return [written(&self.adjustments), self.style.as_ref().map(written).unwrap_or_default()];
        };
        let (raw, before) = &origin.adjustments;
        match (&origin.style, &self.style) {
            ((_, None), None) => [patched(raw, &written(before), &written(&self.adjustments)), Value::Null],
            ((raw_style, Some(old)), Some(style)) if is_same_style(old, style) => [
                patched(raw, &written(before), &written(&self.adjustments)),
                patched(raw_style, &written(old), &written(style)),
            ],
            // What somebody else set beside the style before stays under and in the new one.
            _ => {
                let (raw, before) = origin.own();
                let before = written(&before);
                let laid = |after: &Adjustments| patched(raw, &before, &written(after));
                let style = self.style.as_ref().map(|style| {
                    let Value::Object(mut fields) = written(style) else { return Value::Null };
                    for (name, settings) in [("own", laid(&style.own)), ("fitted", laid(&style.fitted))] {
                        if settings.as_object().is_some_and(|settings| !settings.is_empty()) {
                            fields.insert(name.to_owned(), settings);
                        }
                    }
                    Value::Object(fields)
                });
                [laid(&self.adjustments), style.unwrap_or_default()]
            }
        }
    }

    /// Whether this version knows all they do. What it does not it cannot show, but [`Self::json`] keeps it.
    #[must_use]
    pub fn is_all_known(&self) -> bool {
        self.origin.is_none()
            || Settings::made(None, &PhotoEdit::none(), self.json())
                .is_none_or(|settings| settings.is_all_known(Subjects::All))
    }

    /// The style in light and colour, also one that nobody kept beside them.
    #[must_use]
    pub fn found_style(&self) -> Option<EditStyle> {
        EditStyle::in_adjustments(&self.adjustments, self.style.as_ref())
    }

    /// Light and colour without the style in them.
    #[must_use]
    pub fn own(&self) -> Adjustments {
        self.found_style().map_or_else(|| self.adjustments.clone(), |style| style.own)
    }

    /// With `style` in the place of the one there was, or none.
    #[must_use]
    pub fn with_style(self, style: Option<EditStyle>) -> Self {
        let adjustments = style.as_ref().map_or_else(|| self.own(), EditStyle::result);
        Self { adjustments, style, ..self }
    }

    /// With so many percent of `style` in the place of the one there was. It has to be made for what these are
    /// [without that](Self::own).
    #[must_use]
    pub fn laid(self, style: EditStyle, strength: f64) -> Self {
        self.with_style(Some(EditStyle { strength: strength.round().clamp(0.0, MAX_AMOUNT), ..style }))
    }

    /// With the style exactly as it is instead of fitted, as strong as it was.
    #[must_use]
    pub fn laid_exactly(self) -> Self {
        let Some(EditStyle { adjustments, name, strength, own, .. }) = self.found_style() else { return self };
        let style = exactly(self.base, adjustments, name, own);
        self.laid(style, strength)
    }

    /// With so many percent of the style there is, if that [can be changed](Self::is_mixable).
    #[must_use]
    pub fn with_strength(self, strength: f64) -> Self {
        match self.found_style().filter(|_| self.is_mixable() && !strength.is_nan()) {
            Some(style) => self.laid(style, strength),
            None => self,
        }
    }

    /// Whether the strength of the style can be changed: not when a later version wrote something into one end of the
    /// way it goes, of which this one cannot take a part.
    #[must_use]
    pub fn is_mixable(&self) -> bool {
        let Some(origin) = &self.origin else { return true };
        let ((raw, Some(old)), Some(style)) = (&origin.style, &self.style) else { return true };
        let unknown =
            |name: &str, known: &Adjustments| patched(raw.get(name).unwrap_or(&json!({})), &written(known), &json!({}));
        !is_same_style(old, style) || unknown("own", &old.own) == unknown("fitted", &old.fitted)
    }

    /// Changes light and colour by hand, which leaves the style as strong as it is.
    pub(crate) fn change(mut self, change: impl FnOnce(&mut Adjustments)) -> Self {
        let before = self.adjustments.clone();
        change(&mut self.adjustments);
        self.style = self.style.map(|style| style.with_own_change(&before, &self.adjustments));
        self
    }

    /// `exposing` tells how an exposure changes the light of the photo.
    #[must_use]
    pub fn with_amount(self, setting: Setting, value: f64, exposing: Exposing) -> Self {
        self.change(|adjustments| {
            if let Some(place) = setting.place(adjustments) {
                *place = setting.within_limits(value);
            }
            if setting == Setting::Exposure && adjustments.exposure != 0.0 {
                adjustments.process = exposing.process();
            }
        })
    }

    /// How a further exposure changes the light of a photo with these `masks`. `newest` is what
    /// [`newest_process`](elea_protocol::newest_process) gives.
    #[must_use]
    pub fn exposing(&self, masks: &[Mask], newest: Option<u8>) -> Exposing {
        Exposing::of(&self.adjustments, masks, newest)
    }

    /// Made to agree with the `masks` on how exposure changes light, after a change; `before` is that of the state it
    /// began with. From the light starts only what asks for some.
    #[must_use]
    pub fn settled(mut self, masks: &[Mask], before: Exposing) -> Self {
        settle(&mut self.adjustments, self.style.as_mut(), masks, Some(before));
        if !self.asks_for_light(masks) {
            self.base = Base::Picture;
        }
        self
    }

    /// Whether it or one of its `masks` asks for other light than that of the picture.
    #[must_use]
    pub fn asks_for_light(&self, masks: &[Mask]) -> bool {
        asks_for_light(&self.adjustments, self.style.as_ref(), masks)
    }

    /// From `to`, with the temperatures that do the same there, also in the `masks` over it.
    #[must_use]
    pub fn carried(mut self, to: Base, masks: &mut [Mask]) -> Self {
        self.base.carry(to, &mut self.adjustments, self.style.as_mut(), masks);
        self.starting_from(to)
    }

    /// The points of a tone curve, both 0 to 255, at least those at its ends.
    #[must_use]
    pub fn curve(&self, channel: Channel) -> Vec<CurvePoint> {
        channel.points(&self.adjustments)
    }

    /// Points of a tone curve at equal distances, close enough to be joined by straight lines.
    #[must_use]
    pub fn curve_line(&self, channel: Channel) -> Vec<CurvePoint> {
        let points = self.curve(channel);
        let at = |part: u8| {
            let x = f64::from(part) / f64::from(CURVE_PARTS);
            CurvePoint::new(x * CURVE_END, height(&points, x) * CURVE_END)
        };
        (0..=CURVE_PARTS).map(at).collect()
    }

    /// With a point of a curve moved, as far as its neighbours leave room.
    #[must_use]
    pub fn with_point_moved(self, channel: Channel, index: usize, x: f64, y: f64) -> Self {
        let points = moved(self.curve(channel), index, x, y);
        self.with_curve(channel, points)
    }

    /// With a point more on a curve at `x`, at the height `y`, and its index; `None` when there is no room for it.
    #[must_use]
    pub fn with_point(self, channel: Channel, x: f64, y: f64) -> Option<(Self, usize)> {
        let (points, index) = with_point(self.curve(channel), x, Some(y))?;
        Some((self.with_curve(channel, points), index))
    }

    /// With a point in the middle of the widest gap, where the curve is, and its index.
    #[must_use]
    pub fn with_curve_split(self, channel: Channel) -> Option<(Self, usize)> {
        let points = self.curve(channel);
        let middle = widest_gap(&points);
        let (points, index) = with_point(points, middle, None)?;
        Some((self.with_curve(channel, points), index))
    }

    /// Without a point of a curve, unless it is one of its ends.
    #[must_use]
    pub fn without_point(self, channel: Channel, index: usize) -> Self {
        let mut points = self.curve(channel);
        if index == 0 || index + 1 >= points.len() {
            return self;
        }
        points.remove(index);
        self.with_curve(channel, points)
    }

    fn with_curve(self, channel: Channel, points: Vec<CurvePoint>) -> Self {
        self.change(|adjustments| channel.set(adjustments, points))
    }

    /// Whether there is anything to take back in a section.
    #[must_use]
    pub fn has(&self, section: Section) -> bool {
        self.clone().without(section).adjustments != self.adjustments
    }

    #[must_use]
    pub fn without(self, section: Section) -> Self {
        self.change(|adjustments| match section {
            Section::Curves => adjustments.curves = Curves::default(),
            Section::Ranges => adjustments.ranges = ColorRanges::default(),
            Section::Grading => adjustments.grading = Grading::default(),
        })
    }
}

/// Whether both are the same look or preset, whatever is changed beside it.
pub(crate) fn is_same_style(one: &EditStyle, other: &EditStyle) -> bool {
    one.adjustments == other.adjustments && one.name == other.name
}

/// A style as it is instead of fitted, on a photo with the light and colour `own`, which start from `base`.
pub(crate) fn exactly(base: Base, adjustments: Adjustments, name: Option<String>, own: Adjustments) -> EditStyle {
    let fitted = base.laid(&adjustments).styled(&own);
    EditStyle { fitted, ..EditStyle::exactly(adjustments, name, own) }
}

fn written(value: &impl serde::Serialize) -> Value {
    // Of plain numbers and texts, which JSON holds.
    serde_json::to_value(value).unwrap_or_else(|_| json!({}))
}

/// `raw` with what this version changed in it from `before` to `after`. The rest stays to the last digit.
fn patched(raw: &Value, before: &Value, after: &Value) -> Value {
    if before == after && !raw.is_null() {
        return raw.clone();
    }
    let (Value::Object(fields), Value::Object(new)) = (raw, after) else { return after.clone() };
    let none = Map::new();
    let old = before.as_object().unwrap_or(&none);
    let mut fields = fields.clone();
    // What was changed back to neutral is left out.
    for name in old.keys().filter(|name| !new.contains_key(*name)) {
        let left = patched(&fields.remove(name).unwrap_or_default(), &old[name], &json!({}));
        // A look is nothing without its name.
        if name != "look" && left.as_object().is_some_and(|left| !left.is_empty()) {
            fields.insert(name.clone(), left);
        }
    }
    for (name, value) in new {
        let known = old.get(name).unwrap_or(&Value::Null);
        // Another look has nothing of the one before.
        let is_other = name == "look" && known.get("name") != value.get("name");
        let raw = if is_other { &Value::Null } else { fields.get(name).unwrap_or(&Value::Null) };
        let value = patched(raw, known, value);
        fields.insert(name.clone(), value);
    }
    Value::Object(fields)
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Look, MaskAdjustments, PROCESS};

    use super::*;

    const OLD: Exposing = Exposing::First(None);

    fn colour(adjustments: &Value, style: &Value) -> Colour {
        let settings = Settings::made(None, &PhotoEdit::none(), [adjustments.clone(), style.clone()]);
        Colour::of(Some(&settings.expect("an edit")))
    }

    fn heated(temperature: f64) -> Adjustments {
        Adjustments { temperature, ..Adjustments::default() }
    }

    /// Light and colour and the style as they are sent.
    fn sent(colour: &Colour) -> [Value; 2] {
        colour.settings(None, &PhotoEdit::none().turned_by(1)).expect("it is turned").colour()
    }

    #[test]
    fn only_an_exposure_says_how_it_changes_light() {
        let new = Exposing::First(Some(PROCESS));
        let half = json!({ "strength": 50.0, "own": { "tint": 2.0 }, "fitted": { "tint": 2.0, "contrast": 8.0 } });
        let plain = colour(&json!({ "tint": 2.0, "contrast": 4.0 }), &half);
        let tinted = plain.clone().with_amount(Setting::Tint, 3.0, new);
        assert_eq!([&tinted.adjustments, &tinted.own()].map(|settings| settings.process), [None; 2]);
        let exposed = plain.with_amount(Setting::Exposure, -1.0, new);
        let style = exposed.style.clone().expect("the style stays");
        for settings in [&exposed.adjustments, &style.own, &style.fitted] {
            assert_eq!((settings.exposure, settings.process), (-1.0, Some(PROCESS)));
        }
        let none = exposed.with_amount(Setting::Exposure, 0.0, new).settled(&[], new);
        assert_eq!(sent(&none), [json!({ "tint": 2.0, "contrast": 4.0 }), half]);
    }

    #[test]
    fn whatever_is_changed_all_that_a_later_version_wrote_stays_to_the_last_digit() {
        let light = json!({
            "exposure": 0.300_000_000_000_000_04, "tint": 0, "haze": { "amount": 12 },
            "ranges": { "red": { "hue": 5.0, "width": 3 }, "cyan": { "hue": 1.0 } },
            "grading": { "global": { "saturation": 9.0 } }, "look": { "name": "dusk", "strength": 50.0, "seed": 7 },
        });
        let style = json!({
            "strength": 50.0, "grain": 5, "adjustments": { "look": { "name": "dusk", "strength": 100.0, "seed": 7 } },
            "own": { "exposure": 0.3, "haze": 1 }, "fitted": { "exposure": 0.3, "look": { "name": "dusk", "strength": 100.0 } },
        });
        let before = colour(&light, &style);
        assert_eq!(sent(&before), [light.clone(), style.clone()]);

        let after = before
            .clone()
            .with_amount(Setting::Contrast, 5.0, OLD)
            .with_amount(Setting::Range(0, ColorPart::Hue), 0.0, OLD)
            .with_amount(Setting::Range(1, ColorPart::Luminance), -3.0, OLD)
            .without(Section::Grading);
        let [changed, style_after] = sent(&after);
        let mut expected = light.clone();
        expected["contrast"] = json!(5.0);
        expected["ranges"] = json!({ "red": { "width": 3 }, "cyan": { "hue": 1.0 }, "orange": { "luminance": -3.0 } });
        expected.as_object_mut().expect("fields").remove("grading");
        assert_eq!(changed, expected);
        assert_eq!((&style_after["grain"], &style_after["own"]["haze"]), (&json!(5), &json!(1)));
        assert_eq!((&style_after["own"]["contrast"], &style_after["fitted"]["contrast"]), (&json!(5.0), &json!(5.0)));
        assert_eq!(style_after["adjustments"], style["adjustments"]);

        let look = |name: &str| Some(Look { name: name.to_owned(), lut: None, strength: 50.0 });
        let weaker = before.clone().change(|adjustments| {
            adjustments.look = look("dusk").map(|look| Look { strength: 20.0, ..look });
        });
        assert_eq!(sent(&weaker)[0]["look"], json!({ "name": "dusk", "strength": 20.0, "seed": 7 }));
        let other = before.clone().change(|adjustments| adjustments.look = look("mist"));
        assert_eq!(sent(&other)[0]["look"], json!({ "name": "mist", "strength": 50.0 }));
        let without = before.change(|adjustments| adjustments.look = None);
        assert_eq!(sent(&without)[0].get("look"), None);
    }

    #[test]
    fn what_starts_from_the_light_does_so_until_nobody_asks_for_some() {
        let warm = colour(&json!({ "temperature": 60.0, "haze": 1 }), &Value::Null).starting_from(Base::Light);
        let edit = warm.settings(None, &PhotoEdit::none());
        assert_eq!((json!(edit)["raw"].clone(), Colour::of(edit.as_ref()).base), (json!(1), Base::Light));
        let changed = warm.clone().with_amount(Setting::Contrast, 5.0, OLD).settled(&[], OLD);
        assert_eq!(changed.base, Base::Light);
        let plain = warm.clone().with_amount(Setting::Temperature, 0.0, OLD).settled(&[], OLD);
        assert_eq!((plain.base, sent(&plain)[0].clone()), (Base::Picture, json!({ "haze": 1 })));
        let edit = plain.settings(edit.as_ref(), &PhotoEdit::none());
        assert_eq!(json!(edit).get("raw"), None, "nor does the edit it had");
        let mask = |temperature| {
            let adjustments = MaskAdjustments { temperature, ..MaskAdjustments::default() };
            Mask { adjustments, ..Mask::default() }
        };
        let light = plain.starting_from(Base::Light);
        assert_eq!(light.clone().settled(&[mask(-10.0)], OLD).base, Base::Light);
        assert_eq!(light.settled(&[mask(0.0)], OLD).base, Base::Picture);

        let mut masks = [mask(20.0)];
        let there = warm.carried(Base::Picture, &mut masks);
        assert!((there.adjustments.temperature - Base::Light.acting(&heated(60.0)).temperature).abs() < 1e-9);
        assert_eq!((there.base, sent(&there)[0]["haze"].clone()), (Base::Picture, json!(1)));
        assert!(masks[0].adjustments.temperature > 20.0);
    }

    #[test]
    fn a_preset_is_laid_on_the_light_exactly_as_on_the_picture() {
        let of = |base| {
            let style = EditStyle { exact: false, ..EditStyle::exactly(heated(90.0), None, Adjustments::default()) };
            Colour::default().starting_from(base).laid(style, 100.0).laid_exactly()
        };
        let [picture, light] = [Base::Picture, Base::Light].map(of);
        assert_eq!(picture.adjustments, heated(90.0));
        assert!(light.adjustments.temperature < 70.0);
        assert!((Base::Light.acting(&light.adjustments).temperature - 90.0).abs() < 1e-9);
        assert_eq!(light.style.map(|style| (style.adjustments, style.exact)), Some((heated(90.0), true)));
    }

    #[test]
    fn another_style_has_nothing_of_the_one_before() {
        let before = colour(&json!({ "tint": 3.0 }), &json!({ "strength": 50.0, "name": "Mine", "grain": 5 }));
        let style = before.style.clone().expect("a style");
        let other = Colour { style: Some(EditStyle { name: Some("Yours".to_owned()), ..style }), ..before.clone() };
        assert_eq!(sent(&other)[1], json!({ "strength": 50.0, "name": "Yours" }));
        assert_eq!(sent(&Colour { style: None, ..before })[1], Value::Null);
    }

    #[test]
    fn a_style_keeps_what_a_later_version_wrote_beside_it_and_loses_what_it_wrote_into_the_one_before() {
        let own = json!({ "exposure": 0.300_000_000_000_000_04, "haze": 7 });
        let golden = EditStyle::exactly(
            Adjustments { contrast: 10.0, ..Adjustments::default() },
            None,
            Adjustments { exposure: 0.300_000_000_000_000_04, ..Adjustments::default() },
        );
        for (light, style) in [
            (own.clone(), Value::Null),
            (
                json!({ "exposure": 0.300_000_000_000_000_04, "haze": 7, "tint": 4.0, "glow": 3 }),
                json!({
                    "strength": 100.0, "name": "Mine", "own": own, "adjustments": { "tint": 4.0, "glow": 3 },
                    "fitted": { "exposure": 0.300_000_000_000_000_04, "haze": 7, "tint": 4.0, "glow": 3 },
                }),
            ),
        ] {
            let before = colour(&light, &style);
            assert_eq!(before.own().exposure, 0.300_000_000_000_000_04);
            let laid = before.clone().with_style(Some(golden.clone()));
            let with_contrast = json!({ "exposure": 0.300_000_000_000_000_04, "haze": 7, "contrast": 10.0 });
            let [light_after, style_after] = sent(&laid);
            assert_eq!(light_after, with_contrast);
            assert_eq!((&style_after["own"], &style_after["fitted"]), (&own, &with_contrast));
            assert!(laid.is_mixable());
            assert_eq!(sent(&laid.with_style(None)), [own.clone(), Value::Null]);
        }
    }

    #[test]
    fn only_a_way_known_from_end_to_end_can_be_gone_in_part() {
        let style =
            |fitted: &Value| json!({ "strength": 100.0, "name": "Mine", "own": { "haze": 1 }, "fitted": fitted });
        assert!(Colour::default().is_mixable());
        assert!(colour(&json!({ "tint": 3.0 }), &style(&json!({ "haze": 1, "tint": 3.0 }))).is_mixable());
        let later = colour(&json!({ "haze": 9, "tint": 3.0 }), &style(&json!({ "haze": 9, "tint": 3.0 })));
        assert!(!later.is_mixable());
        assert!(later.with_style(None).is_mixable());
    }

    #[test]
    fn a_look_without_a_style_beside_it_was_laid_on_exactly() {
        let before = colour(&json!({ "tint": 3.0, "look": { "name": "dusk", "strength": 40.0 } }), &Value::Null);
        let style = before.found_style().expect("a style");
        assert!(style.exact);
        assert_eq!(style.strength, 40.0);
        assert_eq!(before.own(), Adjustments { tint: 3.0, ..Adjustments::default() });
        let stronger = before.clone().with_style(Some(EditStyle { strength: 80.0, ..style }));
        assert_eq!(stronger.adjustments.look.as_ref().map(|look| look.strength), Some(80.0));
        assert_eq!(sent(&before.with_style(None)), [json!({ "tint": 3.0 }), Value::Null]);
    }

    #[test]
    fn a_slider_keeps_to_its_ends_and_what_is_neutral_is_left_out() {
        let plain = Colour::default();
        let ends = [
            (Setting::Exposure, 9.0, 5.0),
            (Setting::EvenLight, -4.0, 0.0),
            (Setting::Sharpness, -4.0, 0.0),
            (Setting::SharpnessRadius, 0.0, 0.5),
            (Setting::SharpnessRadius, f64::NAN, 1.0),
            (Setting::SharpnessProtection, 400.0, 100.0),
            (Setting::Noise, 400.0, 100.0),
            (Setting::ColorNoise, -4.0, 0.0),
            (Setting::Tone(3, ColorPart::Hue), 400.0, 360.0),
            (Setting::Balance, f64::NAN, 0.0),
            (Setting::Blending, f64::NAN, 50.0),
            (Setting::VignetteMidpoint, -4.0, 0.0),
            (Setting::VignetteFeather, 400.0, 100.0),
            (Setting::VignetteRoundness, -400.0, -100.0),
            (Setting::Grain, -4.0, 0.0),
            (Setting::GrainSize, 400.0, 100.0),
            (Setting::GrainRoughness, -4.0, 0.0),
            (Setting::Exposure, 0.333_3, 0.33),
        ];
        for (setting, value, kept) in ends {
            let set = plain.clone().with_amount(setting, value, OLD);
            assert_eq!(setting.of(&set.adjustments), kept, "{setting:?}");
            assert!(set.adjustments.is_valid());
            assert_eq!(set.with_amount(setting, setting.neutral(), OLD), plain, "{setting:?}");
        }
        assert_eq!(plain.clone().with_amount(Setting::Range(8, ColorPart::Hue), 5.0, OLD), plain, "there are eight");
        assert_eq!(
            plain
                .with_amount(Setting::Tint, 5.0, OLD)
                .with_amount(Setting::Tint, 0.0, OLD)
                .settings(None, &PhotoEdit::none()),
            None
        );
    }

    #[test]
    fn points_of_a_curve_stay_apart_and_in_order() {
        let line = Channel::Red.points(&Adjustments::default());
        assert_eq!(line, CurvePoint::STRAIGHT);
        let (points, index) = with_point(line.clone(), 100.0, None).expect("room");
        assert_eq!((points[1], index), (CurvePoint::new(100.0, 100.0), 1));
        assert_eq!(with_point(points.clone(), 103.0, None), None, "too close");
        assert_eq!((with_point(points.clone(), 0.0, None), with_point(points.clone(), 300.0, None)), (None, None));
        assert_eq!(widest_gap(&points), 177.5);

        assert_eq!(moved(points.clone(), 1, 300.0, -5.0)[1], CurvePoint::new(251.0, 0.0));
        assert_eq!(moved(points.clone(), 0, 200.0, 10.0)[0], CurvePoint::new(96.0, 10.0));
        assert_eq!(moved(points.clone(), 7, 1.0, 1.0), points);
        assert_eq!(moved(points.clone(), 1, f64::NAN, 1.0), points);

        let mut full = points;
        while let Some((more, _)) = with_point(full.clone(), widest_gap(&full), None) {
            full = more;
        }
        assert_eq!(full.len(), MAX_CURVE_POINTS);
        let set = Colour::default().with_curve(Channel::Red, full);
        assert!(set.adjustments.is_valid());
        assert_eq!(set.with_curve(Channel::Red, line.clone()).adjustments, Adjustments::default());

        for (index, to) in [(0, 30.0), (1, 200.0)] {
            let shorter = moved(line.clone(), index, to, to);
            let set = Colour::default().with_curve(Channel::All, shorter.clone());
            assert_eq!(set.adjustments.curves.master, shorter, "level outside its points");
        }
    }
}
