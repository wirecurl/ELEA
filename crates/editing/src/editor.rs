//! Editing one photo: every state it went through since it was opened, to go back and forth between.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use elea_color::{Aim, Base, GrainPattern, Unpicked};
use elea_level::Level;
use elea_protocol::{
    Adjustments, BrushStroke, CurvePoint, EditStyle, Exposing, MAX_AMOUNT, Mask, MaskSubject, Perspective, PhotoEdit,
    Projection, RedEye, RetouchSpot, TintRange, newest_process,
};
use serde::{Deserialize, Serialize};

use crate::colour::{Channel, ColorPart, Colour, Section, Setting};
use crate::darkroom::Darkroom;
use crate::draft::{Draft, Grip, Ratio, Rect, Size, Tilt};
use crate::draw;
use crate::history::{Stage, Words, words_of};
use crate::improvements::{ForWhom, Improved, Improvement, Laid, Somebody, for_whom, improvement_in, with_improvement};
use crate::looks::Ground;
use crate::masks::{Full, Joining, MaskMap, ShapePlace, begun_at, joined_as, shape_at, with_further, with_shape};
use crate::raster::{Image, SizeMismatch};
use crate::settings::is_same;
use crate::spots::Retouching;
use crate::{Settings, Subjects};

/// Pauses this short between two changes of the same thing, as with an arrow key, do not make two steps.
const PAUSE: Duration = Duration::from_secs(1);
/// The most steps the server takes with one edit, and the most bytes of them that surely fit into a request.
const MAX_STEPS: usize = 200;
const MAX_BYTES: usize = 800_000;

/// What was changed: one change after the other of the same thing is one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Crop,
    Straighten,
    Tilt(Tilt),
    Amount(Setting),
    Curve(Channel),
    Strength,
    /// Of the mask at that place.
    Mask(usize, MaskHold),
    Improvement(Improved),
    /// Of the spot at that place.
    Spot(usize, SpotPart),
}

/// What of a mask changes while a slider or its shape is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskHold {
    /// The shape at that place among those of the mask.
    Shape(usize),
    /// How softly the circle of that one ends.
    Feather(usize),
    Brightness,
    Tolerance,
    Amount(Setting),
}

/// What of a spot changes while its slider or its source is dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotPart {
    Size,
    Source,
}

/// What is done to a photo.
#[derive(Debug, Clone)]
struct Work {
    draft: Draft,
    colour: Colour,
    masks: Vec<Mask>,
    retouching: Retouching,
}

#[derive(Debug, Clone)]
struct Step {
    work: Work,
    subject: Option<Subject>,
    /// The step an undo leads to.
    before: usize,
    /// Whether it is an earlier edit that was gone back to, rather than made of the step before.
    restored: bool,
}

impl Work {
    /// Whether it wants other light than that of the picture, somewhere at least.
    fn asks_for_light(&self) -> bool {
        self.colour.asks_for_light(&self.masks)
    }
}

/// Until when a change of the same thing still belongs to the last step.
#[derive(Debug, Clone, Copy)]
enum Joins {
    Never,
    /// While it is dragged.
    Always,
    Until(Instant),
}

/// Going back only moves to another step. Nothing is ever taken out, so the steps saved with the edit tell all of it.
#[derive(Debug, Clone)]
pub struct Editor {
    size: Size,
    /// The edit the photo was opened with.
    saved: Option<Settings>,
    /// Whether the server could not draw that, so saving it again tries again.
    failed: bool,
    steps: Vec<Step>,
    at: usize,
    /// The steps a redo leads to, the next one last.
    ahead: Vec<usize>,
    joins: Joins,
    /// The draft a drag began with.
    held: Option<Draft>,
    /// What a drag over the photo changes: what it was at first and how far it goes along.
    aimed: Vec<(Setting, f64, f64)>,
    /// How the first exposure of the photo changes light.
    newest: Option<u8>,
    /// Whether the light on the sensor behind the photo is there and shows.
    has_light: bool,
}

/// A state of a photo in the editor; its file as it is without an edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorStep {
    pub edit: Option<Settings>,
    /// The preset that was laid on it with this step.
    pub preset: Option<String>,
}

/// The light and colour of a photo, to be given to another one.
#[derive(Debug, Clone)]
pub struct CopiedColour(Colour);

impl CopiedColour {
    /// Of a photo with this edit, or none; `None` when it has the light and colour of its file.
    #[must_use]
    pub fn of(settings: Option<&Settings>) -> Option<Self> {
        Self::from_colour(&Colour::of(settings))
    }

    fn from_colour(colour: &Colour) -> Option<Self> {
        (!colour.adjustments.is_neutral() || !colour.is_all_known()).then(|| Self(colour.clone()))
    }

    /// The edit of another photo, or none, with this light and colour and their style in the place of its own. It may start
    /// from the light behind that photo only if it `has_light`.
    #[must_use]
    pub fn laid_on(&self, edit: Option<&Settings>, has_light: bool) -> Option<Settings> {
        let (own, masks) = edit.map(|edit| (edit.base(), edit.masks())).unwrap_or_default();
        let Ok(base) = own.after_copy(self.0.base, &masks, || Ok::<_, Infallible>(has_light));
        Settings::coloured(edit, self.0.clone().carried(base, &mut []))
    }

    /// An edit with nothing else.
    #[must_use]
    pub fn alone(&self) -> Option<Settings> {
        self.laid_on(None, true)
    }
}

/// What an [`Editor`] shows. The crop is in pixels of the photo after its quarter turns, as the frame is.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the state")]
pub struct EditorState {
    /// Of the photo as displayed.
    pub width: f64,
    pub height: f64,
    /// From its pixels to where they show in the frame.
    pub placing: Projection,
    pub straighten: f64,
    /// As the photo is mirrored and turned.
    pub tilt: Perspective,
    pub frame_width: f64,
    pub frame_height: f64,
    pub crop: Rect,
    /// The whole pixels the server will cut out.
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub ratio: Ratio,
    pub upright: bool,
    pub has_orientation: bool,
    /// Whether the photo shows as its file is.
    pub plain: bool,
    /// Whether closing would lose something.
    pub unsaved: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// What an edit leaves of a photo, its vignette and its grain at a moment.
#[derive(Debug, Clone)]
pub struct Finish(PhotoEdit);

impl Finish {
    /// The pattern of the grain over a picture of this size, for any strength; `None` without grain. Takes a while.
    #[must_use]
    pub fn grain(&self, size: (u32, u32)) -> Option<GrainPattern> {
        GrainPattern::new(&self.0.adjustments.grain, size)
    }

    /// What is seen of a `picture` of the whole photo in light and colour, in `size` pixels, which `grain` was found for.
    pub fn draw(&self, picture: Image, size: (u32, u32), grain: Option<&GrainPattern>) -> Result<Image, SizeMismatch> {
        draw::shown(picture, &self.0, size, grain)
    }

    /// The place with the most contrast near the middle of what this shows of the photo of `room`, in parts of its
    /// sides: there noise and sharpness are seen best. Of an even photo it is the middle. The first call takes a while.
    #[must_use]
    pub fn busiest(&self, room: &Darkroom) -> (f64, f64) {
        room.busiest(&self.0)
    }
}

/// What came of levelling a photo by its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Levelling {
    Changed,
    /// It was so already.
    Level,
    /// Nothing in it tells.
    Unclear,
}

impl Editor {
    /// An editor of a photo of `size` pixels as displayed that nobody edited yet.
    #[must_use]
    pub fn of(size: (u32, u32)) -> Self {
        Self::new((size.0.max(1), size.1.max(1)), None, false)
    }

    /// Of a photo of a size as displayed, with the edit it has. `failed` when the server could not draw that.
    #[must_use]
    pub fn new((width, height): (u32, u32), saved: Option<Settings>, failed: bool) -> Self {
        let size = Size { width: f64::from(width), height: f64::from(height) };
        let draft = Draft::of(&Settings::geometry_of(saved.as_ref()), size);
        let masks = saved.as_ref().map(Settings::masks).unwrap_or_default();
        let retouching = saved.as_ref().map(Settings::retouching).unwrap_or_default();
        let work = Work { draft, colour: Colour::of(saved.as_ref()), masks, retouching };
        let steps = vec![Step { work, subject: None, before: 0, restored: false }];
        Self {
            size,
            saved,
            failed,
            steps,
            at: 0,
            ahead: Vec::new(),
            joins: Joins::Never,
            held: None,
            aimed: Vec::new(),
            newest: None,
            has_light: false,
        }
    }

    /// For a server with this `editing`.
    #[must_use]
    pub fn drawn_by(self, editing: u32) -> Self {
        Self { newest: newest_process(editing), ..self }
    }

    /// Has the photo drawn from the light behind it from now on, where it asks for other light than its picture has. If it
    /// does so already, but only since it was opened or an earlier edit was gone back to, it goes on from the light in one
    /// step more, which looks alike. Nothing may be dragged meanwhile.
    pub fn start_from_light(&mut self) {
        self.has_light = true;
        let Step { work, .. } = &self.steps[self.at];
        // It was gone back from the light already.
        let was_undone = |(index, step): (usize, &Step)| {
            index != self.at && step.before == self.at && step.work.colour.base == Base::Light
        };
        if work.colour.base == Base::Light || !self.asks_anew() || self.steps.iter().enumerate().any(was_undone) {
            return;
        }
        let mut masks = work.masks.clone();
        let colour = work.colour.clone().carried(Base::Light, &mut masks);
        self.change_to(Work { colour, masks, ..work.clone() }, None);
    }

    /// Whether the photo asks for other light, but did not when it was opened or gone back to.
    fn asks_anew(&self) -> bool {
        let mut at = self.at;
        if !self.steps[at].work.asks_for_light() {
            return false;
        }
        while at > 0 && !self.steps[at].restored {
            at = self.steps[at].before;
            if !self.steps[at].work.asks_for_light() {
                return true;
            }
        }
        false
    }

    /// Has the photo drawn from its picture from now on. What was done on the light looks as close to it as that comes.
    /// Nothing may be dragged meanwhile.
    pub fn leave_light(&mut self) {
        self.has_light = false;
        for Step { work: Work { colour, masks, .. }, .. } in &mut self.steps {
            *colour = std::mem::take(colour).carried(Base::Picture, masks);
        }
    }

    /// What light and colour start from: what they started from when they asked for other light, else whatever there is.
    #[must_use]
    pub fn base(&self) -> Base {
        self.base_after(self.work())
    }

    /// What a change of `work` starts from.
    fn base_after(&self, work: &Work) -> Base {
        match (work.asks_for_light(), self.has_light) {
            (true, _) => work.colour.base,
            (false, true) => Base::Light,
            (false, false) => Base::Picture,
        }
    }

    #[must_use]
    pub fn state(&self) -> EditorState {
        let Work { draft, colour, masks, retouching } = self.work();
        let opened = &self.steps[0].work;
        let frame = draft.frame(self.size);
        let edit = draft.edit(self.size);
        let pixels = edit.crop_of(whole(frame.width), whole(frame.height));
        EditorState {
            width: self.size.width,
            height: self.size.height,
            placing: edit.projection(self.size.width, self.size.height),
            straighten: draft.straighten,
            tilt: draft.tilt(),
            frame_width: frame.width,
            frame_height: frame.height,
            crop: draft.crop(self.size),
            pixel_width: pixels.width,
            pixel_height: pixels.height,
            ratio: draft.ratio,
            upright: draft.upright,
            has_orientation: draft.has_orientation(),
            plain: colour.settings(None, &edit).is_none() && masks.is_empty() && retouching.is_empty(),
            unsaved: !is_same(&edit, &Settings::geometry_of(self.saved.as_ref()))
                || *colour != opened.colour
                || *masks != opened.masks
                || *retouching != opened.retouching,
            can_undo: self.at > 0,
            can_redo: !self.ahead.is_empty(),
        }
    }

    /// Turns the photo clockwise by quarters.
    pub fn turn(&mut self, quarters: u8) {
        self.change(self.draft().turned(quarters), None);
    }

    pub fn mirror(&mut self) {
        self.change(self.draft().mirrored(), None);
    }

    /// Straightens by `degrees`, or as far towards it as the photo is large enough for.
    pub fn straighten(&mut self, degrees: f64) {
        self.change(self.draft().straightened(self.size, degrees), Some(Subject::Straighten));
    }

    /// Tilts the photo one way, as it is shown, by -100 to 100, or as far towards it as it is large enough for.
    pub fn tilt(&mut self, way: Tilt, amount: f64) {
        self.change(self.draft().tilted(self.size, way, amount), Some(Subject::Tilt(way)));
    }

    /// Straightens and tilts the photo in one step, as the lines of its file tell in this `room`; `tilts` when its
    /// perspective can change, too.
    pub fn level(&mut self, room: &Darkroom, tilts: bool) -> Levelling {
        let draft = self.draft();
        let Image { width, height, pixels } = room.file();
        let found = elea_level::level(pixels, (*width, *height), draft.mirrored, draft.quarter_turns);
        let wanted = found.map(|found| {
            let Perspective { vertical, horizontal } = draft.tilt();
            if tilts { found } else { Level { vertical, horizontal, ..found } }
        });
        match wanted.and_then(|wanted| draft.levelled(self.size, wanted)) {
            None => Levelling::Unclear,
            Some(next) if is_same(&next.edit(self.size), &draft.edit(self.size)) => Levelling::Level,
            Some(next) => {
                self.change(next, None);
                Levelling::Changed
            }
        }
    }

    /// Whether the photo is large enough to be cut to a ratio.
    #[must_use]
    pub fn takes_ratio(&self, ratio: Ratio) -> bool {
        self.draft().with_ratio(self.size, ratio).is_some()
    }

    pub fn set_ratio(&mut self, ratio: Ratio) {
        if let Some(draft) = self.draft().with_ratio(self.size, ratio) {
            self.change(draft, None);
        }
    }

    pub fn set_upright(&mut self, upright: bool) {
        if let Some(draft) = self.draft().with_upright(self.size, upright) {
            self.change(draft, None);
        }
    }

    /// Takes hold of the crop as it is, for [`Self::drag`].
    pub fn grab(&mut self) {
        self.held = Some(self.draft());
    }

    /// Drags the crop, or a side or corner of it, by pixels of the photo since [`Self::grab`], so what a pointer lost at
    /// an edge comes back with it.
    pub fn drag(&mut self, grip: Grip, x: f64, y: f64) {
        let from = self.held.unwrap_or_else(|| self.draft());
        self.change(from.dragged(self.size, grip, x, y), Some(Subject::Crop));
    }

    /// Has the crop show the photo `factor` times as large around a point of it, as two fingers do bit by bit.
    pub fn zoom(&mut self, factor: f64, x: f64, y: f64) {
        self.change(self.draft().zoomed(self.size, factor, x, y), Some(Subject::Crop));
    }

    /// The ratio the crop has just now, whether it is kept to it or not.
    #[must_use]
    pub fn near_ratio(&self) -> Option<Ratio> {
        self.draft().near_ratio(self.size)
    }

    /// The end of a drag or of a key press.
    pub fn settle(&mut self) {
        self.held = None;
        if matches!(self.joins, Joins::Always) {
            self.joins = Joins::Until(Instant::now() + PAUSE);
        }
    }

    /// Light and colour with the style in them.
    #[must_use]
    pub fn adjustments(&self) -> &Adjustments {
        &self.colour().adjustments
    }

    /// The same with what only a later version knows of them.
    #[must_use]
    pub fn colour(&self) -> &Colour {
        &self.work().colour
    }

    #[must_use]
    pub fn amount(&self, setting: Setting) -> f64 {
        setting.of(self.adjustments())
    }

    /// The vignette to lay over what the crop leaves of the photo, as [`draw::veil`] draws it in this `size`.
    #[must_use]
    pub fn veil(&self, size: (u32, u32)) -> Option<Image> {
        draw::veil(&self.adjustments().vignette, size)
    }

    /// What comes last as it is now, to be drawn elsewhere.
    #[must_use]
    pub fn finish(&self) -> Finish {
        Finish(PhotoEdit { adjustments: self.adjustments().clone(), ..self.draft().edit(self.size) })
    }

    /// Sets a number of light and colour, or as far towards it as its slider goes.
    pub fn set_amount(&mut self, setting: Setting, value: f64) {
        let subject = Some(Subject::Amount(setting));
        self.change_colour(self.colour().clone().with_amount(setting, value, self.exposing(subject)), subject);
    }

    /// Sets the temperature and the tint in one step so that what lies at a point of the frame becomes grey, as the photo
    /// is in this `room`; `None` beside it.
    pub fn pick_white(&mut self, room: &Darkroom, at: [f64; 2]) -> Option<Result<(), Unpicked>> {
        let found = room.white_at(self.mask_map().to_photo(at), self.base())?;
        Some(found.map(|[temperature, tint]| {
            let exposing = self.exposing(None);
            let colour = self.colour().clone().with_amount(Setting::Temperature, temperature, exposing);
            self.change_colour(colour.with_amount(Setting::Tint, tint, exposing), None);
        }))
    }

    /// Leaves the mask at `index` only where the photo has the colour it has at a point of the frame, in this `room`, with
    /// the tolerance there was, or everywhere but there if it was so; `None` beside it.
    pub fn pick_tint(&mut self, room: &Darkroom, index: usize, at: [f64; 2]) -> Option<Result<(), Unpicked>> {
        let found = room.tint_at(self.mask_map().to_photo(at))?;
        Some(found.map(|found| {
            self.change_mask(index, None, |mask| {
                let TintRange { tolerance, inverted, .. } = mask.color.unwrap_or(found);
                Mask { color: Some(TintRange { tolerance, inverted, ..found }), ..mask }
            });
        }))
    }

    /// Takes hold of this part of the colour ranges that change what lies at a point of the frame, as the photo is in
    /// this `room`, for [`move_aimed`](Self::move_aimed). `None` where there is no colour.
    pub fn aim(&mut self, room: &Darkroom, at: [f64; 2], part: ColorPart) -> Option<Aim> {
        let aim = room.aim_at(self.mask_map().to_photo(at), &self.colour().base.acting(self.adjustments()));
        let ranges = aim.map(|Aim { range, beside }| [Some((range, 1.0)), beside]);
        let held = |(range, share)| {
            let setting = Setting::Range(range, part);
            (setting, self.amount(setting), share)
        };
        self.aimed = ranges.into_iter().flatten().flatten().map(held).collect();
        aim
    }

    /// Changes what is held by so much from what it was.
    pub fn move_aimed(&mut self, by: f64) {
        let Some((setting, ..)) = self.aimed.first() else { return };
        let subject = Some(Subject::Amount(*setting));
        let exposing = self.exposing(subject);
        let turned = |colour: Colour, (setting, from, share): &(Setting, f64, f64)| {
            colour.with_amount(*setting, (from + by * share).round(), exposing)
        };
        let colour = self.aimed.iter().fold(self.colour().clone(), turned);
        self.change_colour(colour, subject);
    }

    /// Whether there is anything to reset in a section.
    #[must_use]
    pub fn has_section(&self, section: Section) -> bool {
        self.colour().has(section)
    }

    pub fn reset_section(&mut self, section: Section) {
        self.change_colour(self.colour().clone().without(section), None);
    }

    /// The points of a tone curve, both 0 to 255, at least those at its ends.
    #[must_use]
    pub fn curve(&self, channel: Channel) -> Vec<CurvePoint> {
        self.colour().curve(channel)
    }

    /// Points of a tone curve at equal distances, close enough to be joined by straight lines.
    #[must_use]
    pub fn curve_line(&self, channel: Channel) -> Vec<CurvePoint> {
        self.colour().curve_line(channel)
    }

    /// Moves a point of a curve, as far as its neighbours leave room.
    pub fn move_point(&mut self, channel: Channel, index: usize, x: f64, y: f64) {
        let colour = self.colour().clone().with_point_moved(channel, index, x, y);
        self.change_colour(colour, Some(Subject::Curve(channel)));
    }

    /// Puts a point on a curve at `x`, at the height `y`; its index, or `None` when there is no room for it. What a drag
    /// makes of the point still belongs to the same step.
    pub fn add_point(&mut self, channel: Channel, x: f64, y: f64) -> Option<usize> {
        let (colour, index) = self.colour().clone().with_point(channel, x, y)?;
        self.change_colour(colour, Some(Subject::Curve(channel)));
        Some(index)
    }

    /// Puts a point in the middle of the widest gap, where the curve is.
    pub fn split_curve(&mut self, channel: Channel) -> Option<usize> {
        let (colour, index) = self.colour().clone().with_curve_split(channel)?;
        self.change_colour(colour, None);
        Some(index)
    }

    /// Takes a point off a curve, unless it is one of its ends.
    pub fn remove_point(&mut self, channel: Channel, index: usize) {
        self.change_colour(self.colour().clone().without_point(channel, index), None);
    }

    /// The look or preset in light and colour, or the correction.
    #[must_use]
    pub fn style(&self) -> Option<EditStyle> {
        self.colour().found_style()
    }

    /// What styles are laid on.
    #[must_use]
    pub fn ground(&self) -> Ground {
        let Work { draft, colour, masks, .. } = self.work();
        let exposing = Exposing::of(&colour.own(), masks, self.newest);
        let own = colour.own();
        Ground { own, base: self.base(), geometry: draft.edit(self.size), size: self.size, exposing }
    }

    /// Lays so many percent of a style on the photo in the place of the one there was. It has to be made for the
    /// [ground](Self::ground) the photo has now.
    pub fn lay(&mut self, style: EditStyle, strength: f64) {
        self.change_colour(self.colour().clone().laid(style, strength), None);
    }

    pub fn remove_style(&mut self) {
        self.change_colour(self.colour().clone().with_style(None), None);
    }

    /// Lays the style on exactly as it is instead of fitted, as strong as it was.
    pub fn lay_exactly(&mut self) {
        self.change_colour(self.colour().clone().laid_exactly(), None);
    }

    /// Whether [`Self::set_strength`] can do it: not for what a later version laid on in a way only it knows.
    #[must_use]
    pub fn can_change_strength(&self) -> bool {
        self.colour().is_mixable()
    }

    /// How much there is of the style, in percent.
    #[must_use]
    pub fn strength(&self) -> f64 {
        self.style().map_or(MAX_AMOUNT, |style| style.strength)
    }

    /// Sets how much there is of the style, in percent.
    pub fn set_strength(&mut self, strength: f64) {
        self.change_colour(self.colour().clone().with_strength(strength), Some(Subject::Strength));
    }

    /// `None` when the photo has the light and colour of its file.
    #[must_use]
    pub fn copy_colour(&self) -> Option<CopiedColour> {
        CopiedColour::from_colour(self.colour())
    }

    /// Gives the photo the light and colour of another, and its style.
    pub fn paste_colour(&mut self, CopiedColour(colour): &CopiedColour) {
        self.change_colour(colour.clone().carried(self.base(), &mut []), None);
    }

    #[must_use]
    pub fn masks(&self) -> &[Mask] {
        &self.work().masks
    }

    /// In the photo as its file is displayed.
    #[must_use]
    pub fn spots(&self) -> &[RetouchSpot] {
        &self.work().retouching.spots
    }

    /// The same for eyes that are red no more.
    #[must_use]
    pub fn eyes(&self) -> &[RedEye] {
        &self.work().retouching.eyes
    }

    #[must_use]
    pub fn retouching(&self) -> &Retouching {
        &self.work().retouching
    }

    /// Adds a spot as the last one; whether the photo can have it.
    pub fn add_spot(&mut self, spot: RetouchSpot) -> bool {
        self.change_spots([self.spots(), &[spot]].concat(), None)
    }

    /// Puts another spot in the place of one; whether the photo can have it. Without a `part` it is a step of its own.
    pub fn change_spot(&mut self, index: usize, part: Option<SpotPart>, spot: RetouchSpot) -> bool {
        let mut spots = self.spots().to_vec();
        let Some(place) = spots.get_mut(index) else { return false };
        *place = spot;
        self.change_spots(spots, part.map(|part| Subject::Spot(index, part)))
    }

    pub fn remove_spot(&mut self, index: usize) {
        let mut spots = self.spots().to_vec();
        if index < spots.len() {
            spots.remove(index);
            self.change_spots(spots, None);
        }
    }

    /// Whether these are the spots now.
    fn change_spots(&mut self, spots: Vec<RetouchSpot>, subject: Option<Subject>) -> bool {
        let (width, height) = self.size();
        let is_valid = RetouchSpot::are_valid(&spots, width, height);
        if is_valid {
            self.change_retouching(Retouching { spots, ..self.retouching().clone() }, subject);
        }
        is_valid
    }

    /// Adds an eye as the last one, or puts it in the place of the one at `index`; whether the photo can have it.
    pub fn set_eye(&mut self, index: usize, eye: RedEye) -> bool {
        let mut eyes = self.eyes().to_vec();
        match eyes.get_mut(index) {
            Some(place) => *place = eye,
            None => eyes.push(eye),
        }
        let (width, height) = self.size();
        let is_valid = RedEye::are_valid(&eyes, width, height);
        if is_valid {
            self.change_retouching(Retouching { eyes, ..self.retouching().clone() }, None);
        }
        is_valid
    }

    pub fn remove_eye(&mut self, index: usize) {
        let mut retouching = self.retouching().clone();
        if index < retouching.eyes.len() {
            retouching.eyes.remove(index);
            self.change_retouching(retouching, None);
        }
    }

    fn change_retouching(&mut self, retouching: Retouching, subject: Option<Subject>) {
        self.change_to(Work { retouching, ..self.work().clone() }, subject);
    }

    /// Adds a mask as the last one; its place, or `None` when the photo has as many as it can or none can be so.
    pub fn add_mask(&mut self, mask: Mask) -> Option<usize> {
        let index = self.masks().len();
        let masks = [self.masks(), &[mask]].concat();
        self.change_masks(masks, None).then_some(index)
    }

    /// Changes a mask; not to one that no photo can have. Without a `part` it is a step of its own.
    pub fn change_mask(&mut self, index: usize, part: Option<MaskHold>, change: impl FnOnce(Mask) -> Mask) {
        let mut masks = self.masks().to_vec();
        if let Some(mask) = masks.get_mut(index) {
            *mask = change(std::mem::take(mask));
            self.change_masks(masks, part.map(|part| Subject::Mask(index, part)));
        }
    }

    pub fn remove_mask(&mut self, index: usize) {
        let mut masks = self.masks().to_vec();
        if index < masks.len() {
            masks.remove(index);
            self.change_masks(masks, None);
        }
    }

    /// Adds a shape, given as a mask of its own, to those of a mask; its place among them, or `None` when it has no room.
    pub fn add_shape(&mut self, index: usize, alone: Mask, joining: Joining) -> Option<usize> {
        let mut masks = self.masks().to_vec();
        let mask = masks.get_mut(index)?;
        *mask = with_further(std::mem::take(mask), alone, joining);
        let last = mask.parts.len();
        self.change_masks(masks, None).then_some(last)
    }

    /// Changes one shape of a mask, given to `change` as a mask of its own; else as [`Self::change_mask`].
    pub fn change_shape(&mut self, place: ShapePlace, hold: Option<MaskHold>, change: impl FnOnce(Mask) -> Mask) {
        let ShapePlace { mask, shape } = place;
        if let Some(alone) = self.masks().get(mask).and_then(|mask| shape_at(mask, shape)) {
            self.change_mask(mask, hold, |mask| with_shape(mask, shape, change(alone)));
        }
    }

    /// Has a further shape of a mask do something else to those before it.
    pub fn join_shape(&mut self, place: ShapePlace, joining: Joining) {
        self.change_mask(place.mask, None, |mut mask| {
            if let Some(part) = place.shape.checked_sub(1).and_then(|index| mask.parts.get_mut(index)) {
                *part = joined_as(std::mem::take(part), joining);
            }
            mask
        });
    }

    /// Takes a further shape from a mask; with the first one all of the mask goes, as the others only change that.
    pub fn remove_shape(&mut self, ShapePlace { mask, shape }: ShapePlace) {
        let Some(index) = shape.checked_sub(1) else { return self.remove_mask(mask) };
        self.change_mask(mask, None, |mut mask| {
            if index < mask.parts.len() {
                mask.parts.remove(index);
            }
            mask
        });
    }

    /// Adds a stroke to a shape, or begins with it the mask after the last one or the next shape of a mask, which that
    /// joins as said; whether it fits.
    pub fn add_stroke(&mut self, place: ShapePlace, joining: Joining, stroke: BrushStroke) -> bool {
        let Some(begun) = begun_at(self.masks(), place, joining) else { return false };
        let Some(mut alone) = shape_at(&begun, place.shape) else { return false };
        alone.strokes.push(stroke);
        let mut masks = self.masks().to_vec();
        masks.truncate(place.mask);
        masks.push(with_shape(begun, place.shape, alone));
        masks.extend(self.masks().iter().skip(place.mask + 1).cloned());
        self.change_masks(masks, None)
    }

    /// The improvement the photo has.
    #[must_use]
    pub fn improvement(&self, improved: Improved) -> Option<Laid> {
        improvement_in(self.masks(), improved, self.base())
    }

    /// Whom the next one of persons or of the subject is for.
    #[must_use]
    pub fn for_whom(&self, somebody: Somebody<'_>) -> ForWhom {
        for_whom(self.masks(), somebody, self.base())
    }

    /// Puts another improvement of `subject`, 1 to 100 strong, in the place of the one the photo has, or none. What follows
    /// one that is `held` by a slider belongs to the same step.
    pub fn improve(&mut self, next: Option<(Improvement, u8)>, subject: &MaskSubject, held: bool) -> Result<(), Full> {
        let masks = with_improvement(self.masks(), next, subject, self.base())?;
        self.change_masks(masks, held.then(|| Subject::Improvement(Improved::of(subject.kind))));
        Ok(())
    }

    /// What [`Self::improve`] would make of the photo.
    pub fn improved_stage(&self, next: Option<(Improvement, u8)>, subject: &MaskSubject) -> Result<Stage, Full> {
        let masks = with_improvement(self.masks(), next, subject, self.base())?;
        Ok(self.stage_of(self.lit(Work { masks, ..self.work().clone() }, None)))
    }

    /// How large the photo is as its file is displayed.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (whole(self.size.width), whole(self.size.height))
    }

    /// How the photo lies now, for making a mask.
    #[must_use]
    pub fn geometry(&self) -> PhotoEdit {
        self.draft().edit(self.size)
    }

    /// Where its masks are in the frame.
    #[must_use]
    pub fn mask_map(&self) -> MaskMap {
        MaskMap::of(&self.geometry(), self.size.width, self.size.height)
    }

    /// Whether these are the masks now.
    fn change_masks(&mut self, masks: Vec<Mask>, subject: Option<Subject>) -> bool {
        let is_valid = Mask::are_valid(&masks);
        if is_valid {
            self.change_light(Work { masks, ..self.work().clone() }, subject);
        }
        is_valid
    }

    /// Shows the photo as its file is.
    pub fn reset(&mut self) {
        let draft = Draft::of(&PhotoEdit::none(), self.size);
        let retouching = Retouching::default();
        self.change_to(Work { draft, colour: Colour::default(), masks: Vec::new(), retouching }, None);
    }

    pub fn undo(&mut self) {
        if self.at > 0 {
            self.ahead.push(self.at);
            self.at = self.steps[self.at].before;
            self.joins = Joins::Never;
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.ahead.pop() {
            self.at = next;
            self.joins = Joins::Never;
        }
    }

    /// The states since the photo was opened, the first of them as it was then, and what each changed in the one before.
    #[must_use]
    pub fn stages(&self) -> Vec<(Words, Stage)> {
        let stages: Vec<Stage> = self.steps.iter().map(|step| self.stage_of(step.work.clone())).collect();
        words_of(&stages, self.size()).into_iter().zip(stages).collect()
    }

    fn stage_of(&self, Work { draft, colour, masks, retouching }: Work) -> Stage {
        Stage::new(draft.edit(self.size), colour).with_masks(masks).with_retouching(retouching)
    }

    /// Which of the [stages](Self::stages) is shown.
    #[must_use]
    pub fn stage(&self) -> usize {
        self.at
    }

    /// Goes to one of the [stages](Self::stages); an undo leads on from there.
    pub fn go_to(&mut self, stage: usize) {
        if stage != self.at && stage < self.steps.len() {
            self.at = stage;
            self.ahead.clear();
            self.joins = Joins::Never;
        }
    }

    /// Shows the photo as it was once, which is a step of its own. Not when a later version made it so.
    pub fn go_back_to(&mut self, stage: &Stage) {
        if stage.is_known {
            let Stage { geometry, colour, masks, retouching, .. } = stage.clone();
            let before = self.steps.len();
            self.change_to(Work { draft: Draft::of(&geometry, self.size), colour, masks, retouching }, None);
            if let Some(step) = self.steps.last_mut().filter(|_| before < self.at + 1) {
                step.restored = true;
            }
        }
    }

    /// Whether there is something to send: a change, or an edit to have drawn once more.
    #[must_use]
    pub fn is_worth_saving(&self) -> bool {
        self.failed || self.state().unsaved
    }

    /// The edit to save, none for the file as it is, and how it came to be; the last step is the edit. When nobody
    /// touched light and colour here they stay as `now` has them, what the photo shows by now, and so do masks and retouching.
    #[must_use]
    pub fn result(&self, now: Option<&Settings>) -> (Option<Settings>, Vec<EditorStep>) {
        let opened = &self.steps[0].work;
        let is_as_opened = |same: fn(&Work, &Work) -> bool| self.steps.iter().all(|step| same(&step.work, opened));
        // What masks have it say of their exposure is no change of light and colour.
        let alone = |work: &Work| work.colour.clone().settled(&[], work.colour.exposing(&[], None));
        let is_lit_as_opened = self.steps.iter().all(|step| alone(&step.work) == alone(opened));
        let is_masked_as_opened = is_as_opened(|work, opened| work.masks == opened.masks);
        let (now_colour, now_masks) = (Colour::of(now), now.map(Settings::masks).unwrap_or_default());
        let retouching = is_as_opened(|work, opened| work.retouching == opened.retouching)
            .then(|| now.map(Settings::retouching).unwrap_or_default());
        let shown = now_colour.exposing(&now_masks, self.newest);
        let stage = |Step { work, .. }: &Step| {
            let (colour, masks) = match (is_lit_as_opened, is_masked_as_opened) {
                (true, true) => (now_colour.clone(), now_masks.clone()),
                (false, false) => (work.colour.clone(), work.masks.clone()),
                (is_colour_from_now, _) => {
                    // What comes from now and what was done here have to start from the same.
                    let base = if work.asks_for_light() { work.colour.base } else { now_colour.base };
                    let mut masks = now_masks.clone();
                    let mut colour = now_colour.clone().carried(base, &mut masks);
                    if is_colour_from_now {
                        masks.clone_from(&work.masks);
                    } else {
                        colour = work.colour.clone().starting_from(base);
                    }
                    (colour.settled(&masks, shown), masks)
                }
            };
            Stage::new(work.draft.edit(self.size), colour)
                .with_masks(masks)
                .with_retouching(retouching.as_ref().unwrap_or(&work.retouching).clone())
        };
        let stages: Vec<Stage> = self.steps.iter().map(stage).collect();
        let steps = steps_of(&stages, self.at, now);
        (steps.last().and_then(|step| step.edit.clone()), steps)
    }

    /// Whether [`Self::result`] over `now` would lose what a later version than one that draws these `subjects` wrote into
    /// the edit of the photo since it was opened.
    #[must_use]
    pub fn overlooks(&self, now: Option<&Settings>, subjects: Subjects) -> bool {
        let unknown = |edit: Option<&Settings>| edit.and_then(|edit| edit.unknown(subjects));
        let is_new = unknown(now).filter(|now| unknown(self.saved.as_ref()).as_ref() != Some(now));
        is_new.is_some_and(|new| unknown(self.result(now).0.as_ref()) != Some(new))
    }

    fn work(&self) -> &Work {
        &self.steps[self.at].work
    }

    fn draft(&self) -> Draft {
        self.work().draft
    }

    fn change(&mut self, draft: Draft, subject: Option<Subject>) {
        self.change_to(Work { draft, ..self.work().clone() }, subject);
    }

    fn change_colour(&mut self, colour: Colour, subject: Option<Subject>) {
        self.change_light(Work { colour, ..self.work().clone() }, subject);
    }

    fn change_light(&mut self, work: Work, subject: Option<Subject>) {
        self.change_to(self.lit(work, subject), subject);
    }

    /// With what a change of its light, its colour or its masks starts from.
    fn lit(&self, work: Work, subject: Option<Subject>) -> Work {
        let base = self.base_after(self.before(subject));
        let colour = work.colour.starting_from(base).settled(&work.masks, self.exposing(subject));
        Work { colour, ..work }
    }

    /// How an exposure changes light [before](Self::before) a change of `subject`.
    fn exposing(&self, subject: Option<Subject>) -> Exposing {
        let Work { colour, masks, .. } = self.before(subject);
        colour.exposing(masks, self.newest)
    }

    /// The state before the step that a change of `subject` makes or belongs to: on its way a slider passes 0, where nothing
    /// tells any more how the exposure changed light and what the temperature was measured on.
    fn before(&self, subject: Option<Subject>) -> &Work {
        let step = &self.steps[self.at];
        if self.goes_on(subject) { &self.steps[step.before].work } else { &step.work }
    }

    /// Whether a change of `subject` still belongs to the last step.
    fn goes_on(&self, subject: Option<Subject>) -> bool {
        let is_in_time = match self.joins {
            Joins::Never => false,
            Joins::Always => true,
            Joins::Until(end) => Instant::now() < end,
        };
        is_in_time && subject.is_some() && self.at == self.steps.len() - 1 && self.steps[self.at].subject == subject
    }

    fn change_to(&mut self, work: Work, subject: Option<Subject>) {
        let now = self.work();
        let is_lying_so = is_same(&work.draft.edit(self.size), &now.draft.edit(self.size));
        let is_drawn_so = work.colour == now.colour && work.masks == now.masks && work.retouching == now.retouching;
        if is_lying_so && is_drawn_so {
            // The ratio and the like are no part of the photo yet.
            self.steps[self.at].work.draft = work.draft;
            return;
        }
        let last = self.steps.len() - 1;
        if self.goes_on(subject) {
            self.steps[last].work = work;
            self.joins = Joins::Always;
            return;
        }
        if self.at != last {
            // The state gone back to follows the ones left behind, so that the steps read in order.
            let back = self.steps[self.at].clone();
            self.steps.push(back);
        }
        self.steps.push(Step { work, subject, before: self.steps.len() - 1, restored: false });
        self.at = self.steps.len() - 1;
        self.ahead.clear();
        self.joins = if subject.is_some() { Joins::Always } else { Joins::Never };
    }
}

/// What to send of the `stages` since a photo was opened, the first of them as it was then: how it came to be the one
/// `at`, which ends them. Further settings are those of `now`, what the photo shows by now. None without any stages.
#[must_use]
pub fn steps_of(stages: &[Stage], at: usize, now: Option<&Settings>) -> Vec<EditorStep> {
    let (Some(start), Some(shown)) = (stages.first(), stages.get(at)) else { return Vec::new() };
    let mut told: Vec<&Stage> = stages.iter().skip(1).collect();
    if at != stages.len() - 1 || told.is_empty() {
        told.push(shown);
    }
    told.dedup_by(|next, step| {
        is_same(&next.geometry, &step.geometry)
            && next.colour == step.colour
            && next.masks == step.masks
            && next.retouching == step.retouching
    });
    // Of two alike the later one was left out, so the last may differ from what is shown by rounding.
    if let Some(last) = told.last_mut() {
        *last = shown;
    }
    let mut before = &start.colour.style;
    let steps: Vec<EditorStep> = told
        .into_iter()
        .map(|stage| {
            let colour = &stage.colour;
            // Of a preset only the step that laid it on or changed its strength is one of it.
            let laid = colour.style.as_ref().filter(|style| before.as_ref() != Some(*style));
            let preset = laid.and_then(|style| style.name.clone());
            before = &colour.style;
            EditorStep { edit: stage.settings(now), preset }
        })
        .collect();
    sendable(&steps)
}

/// As many steps as the server takes, evenly fewer when there are more, the last always among them.
fn sendable(steps: &[EditorStep]) -> Vec<EditorStep> {
    let sizes: Vec<usize> = steps.iter().map(|step| serde_json::to_vec(step).map_or(0, |json| json.len())).collect();
    let mut most = steps.len().min(MAX_STEPS);
    loop {
        let kept = spread(steps.len(), most);
        if most <= 1 || kept.iter().map(|index| sizes[*index]).sum::<usize>() <= MAX_BYTES {
            return kept.into_iter().map(|index| steps[index].clone()).collect();
        }
        most = most.div_ceil(2);
    }
}

/// `count` of the places before `of` at even distances, the last always among them.
fn spread(of: usize, count: usize) -> Vec<usize> {
    let last = of - 1;
    (0..count).map(|index| if count == 1 { last } else { index * last / (count - 1) }).collect()
}

/// A side of a photo, which was whole to begin with.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it came from a u32")]
pub(crate) fn whole(side: f64) -> u32 {
    side as u32
}

#[cfg(test)]
mod tests {
    use elea_protocol::{CURVE_END, MAX_MASKS, MaskAdjustments, PROCESS, PROCESS_SINCE, SubjectKind};
    use serde_json::{Value, json};

    use super::*;
    use crate::history::Phrase;
    use crate::masks::{
        MaskKind, MaskName, joining_of, mask_amount, middle_of, moved_to, new_circle, new_gradient, with_mask_amount,
    };
    use crate::settings::tests::{dust, eye, settings};

    const SIZE: (u32, u32) = (4000, 3000);
    const RIGHT: Grip = Grip { x: 1, y: 0 };

    fn turns(steps: &[EditorStep]) -> Vec<u8> {
        steps.iter().map(|step| Settings::geometry_of(step.edit.as_ref()).quarter_turns).collect()
    }

    #[test]
    fn retouching_stays_through_all_else_and_go_with_the_edit() {
        let saved = settings(&json!({ "retouch": [dust()], "eyes": [eye(0.4)] }));
        let retouching = saved.retouching();
        let mut editor = Editor::new(SIZE, Some(saved.clone()), false);
        assert_eq!(editor.retouching(), &retouching);
        assert!(!editor.state().unsaved && !editor.state().plain);
        editor.turn(1);
        editor.set_amount(Setting::Contrast, 20.0);
        assert_eq!(editor.result(Some(&saved)).0.expect("an edit").retouching(), retouching);
        assert!(editor.result(None).0.expect("an edit").retouching().is_empty(), "as the photo has none by now");

        editor.reset();
        assert!(editor.retouching().is_empty() && editor.state().plain && editor.state().unsaved);
        let (edit, steps) = editor.result(Some(&saved));
        assert_eq!((edit, steps.len()), (None, 3));
        assert_eq!(steps[1].edit.as_ref().map(Settings::retouching), Some(retouching.clone()));
        editor.undo();
        assert_eq!(editor.retouching(), &retouching);

        let (_, first) = editor.stages().swap_remove(0);
        editor.reset();
        editor.go_back_to(&first);
        assert_eq!((editor.retouching(), editor.state().unsaved), (&retouching, false));
        let only = Settings::with_retouching(None, &retouching);
        let editor = Editor::new(SIZE, only.clone(), false);
        assert!(!editor.state().plain);
        assert_eq!(editor.result(only.as_ref()).0, only);
    }

    #[test]
    fn each_eye_is_a_step() {
        let mut editor = Editor::new(SIZE, None, false);
        let at = |across: f64| serde_json::from_value::<RedEye>(eye(across)).expect("an eye");
        assert!(editor.set_eye(0, at(0.2)) && editor.set_eye(1, at(0.5)));
        assert!(editor.set_eye(0, at(0.3)) && !editor.set_eye(2, at(2.0)));
        editor.remove_eye(1);
        editor.remove_eye(1);
        assert_eq!(editor.eyes(), [at(0.3)]);
        let told: Vec<_> = editor.stages().into_iter().skip(1).flat_map(|(words, _)| words.phrases).collect();
        assert_eq!(told, [Phrase::EyesAdded(1), Phrase::EyesAdded(1), Phrase::EyeChanged, Phrase::EyesRemoved(1)]);
        editor.undo();
        editor.undo();
        assert_eq!(editor.eyes(), [at(0.2), at(0.5)]);
    }

    #[test]
    fn a_spot_is_set_changed_and_removed_in_steps_of_their_own() {
        let mut editor = Editor::new(SIZE, None, false);
        let at = |x: f64, from: f64| {
            serde_json::from_value::<RetouchSpot>(
                json!({ "radius": 0.01, "pieces": [{ "points": [[x, 0.3]], "from": [from, 0.0] }] }),
            )
            .expect("a spot")
        };
        assert!(editor.add_spot(at(0.2, 0.1)) && editor.add_spot(at(0.5, 0.1)));
        for from in [0.11, 0.12, 0.13] {
            assert!(editor.change_spot(1, Some(SpotPart::Source), at(0.5, from)));
        }
        editor.settle();
        assert!(editor.change_spot(0, None, at(0.2, 0.2)));
        assert!(!editor.change_spot(0, None, at(0.2, 0.01)), "it shows itself");
        assert!(!editor.change_spot(2, None, at(0.2, 0.2)) && !editor.add_spot(at(2.0, 0.1)));
        editor.remove_spot(0);
        editor.remove_spot(1);
        assert_eq!(editor.spots(), [at(0.5, 0.13)]);
        let told: Vec<_> = editor.stages().into_iter().skip(1).flat_map(|(words, _)| words.phrases).collect();
        let changed = Phrase::SpotChanged;
        let expected =
            [Phrase::SpotsAdded(1), Phrase::SpotsAdded(1), changed.clone(), changed, Phrase::SpotsRemoved(1)];
        assert_eq!(told, expected);
        editor.undo();
        editor.undo();
        editor.undo();
        assert_eq!(editor.spots(), [at(0.2, 0.1), at(0.5, 0.1)]);
    }

    #[test]
    fn steps_are_undone_and_done_again() {
        let mut editor = Editor::new(SIZE, None, false);
        let start = editor.state();
        assert!(!start.unsaved && start.plain && !start.can_undo && !start.can_redo);
        editor.undo();
        editor.turn(1);
        editor.mirror();
        let mirrored = editor.state();
        assert!(mirrored.unsaved && mirrored.can_undo && !mirrored.plain);
        assert_eq!((mirrored.frame_width, mirrored.pixel_width), (3000.0, 3000));
        editor.undo();
        assert_eq!((editor.draft().quarter_turns, editor.draft().mirrored), (1, false));
        editor.undo();
        assert_eq!(EditorState { can_redo: false, ..editor.state() }, start);
        editor.redo();
        editor.redo();
        assert_eq!(editor.state(), mirrored);
        editor.redo();
        assert_eq!(editor.state(), mirrored);
    }

    #[test]
    fn a_style_is_laid_on_what_the_user_set_and_comes_off_it_again() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.set_amount(Setting::Exposure, 0.5);
        let ground = editor.ground();
        let own = ground.own.clone();
        assert_eq!(editor.strength(), 100.0);
        editor.set_strength(20.0);
        editor.lay_exactly();
        assert!(editor.state().can_undo && editor.ground() == ground && editor.style().is_none());

        let style = Adjustments { contrast: 20.0, ..Adjustments::default() };
        let fitted = Adjustments { contrast: 10.0, ..own.clone() };
        let exact = EditStyle::exactly(style, Some("Mine".to_owned()), own.clone());
        editor.lay(EditStyle { exact: false, fitted: fitted.clone(), ..exact.clone() }, 100.0);
        assert_eq!((editor.adjustments(), editor.ground()), (&fitted, ground.clone()));
        for strength in [80.0, 60.0, 50.0] {
            editor.set_strength(strength);
        }
        editor.settle();
        assert_eq!((editor.amount(Setting::Contrast), editor.amount(Setting::Exposure)), (5.0, 0.5));
        editor.lay_exactly();
        assert_eq!((editor.amount(Setting::Contrast), editor.strength()), (10.0, 50.0));
        assert_eq!(editor.style(), Some(EditStyle { strength: 50.0, ..exact }));
        editor.remove_style();
        assert_eq!((editor.style(), editor.adjustments()), (None, &own));
        let names = |editor: &Editor| editor.result(None).1.into_iter().map(|step| step.preset).collect::<Vec<_>>();
        let mine = Some("Mine".to_owned());
        assert_eq!(names(&editor), [None, mine.clone(), mine.clone(), mine, None], "one step for the slider");
        editor.undo();
        editor.undo();
        assert_eq!((editor.strength(), editor.style().map(|style| style.exact)), (50.0, Some(false)));
    }

    #[test]
    fn what_was_gone_back_from_stays_among_the_steps_and_the_shown_one_ends_them() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.turn(1);
        editor.turn(1);
        editor.undo();
        assert_eq!(turns(&editor.result(None).1), [1, 2, 1]);
        editor.turn(3);
        assert_eq!(turns(&editor.result(None).1), [1, 2, 1, 0]);
        assert_eq!(editor.result(None).0, None, "turned back, it is no edit");
        assert!(!editor.state().unsaved && !editor.state().can_redo);
        editor.undo();
        assert_eq!(editor.draft().quarter_turns, 1);
    }

    #[test]
    fn any_stage_can_be_gone_to_and_nothing_after_it_is_lost() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.turn(1);
        editor.set_amount(Setting::Tint, 5.0);
        editor.settle();
        editor.undo();
        editor.go_to(2);
        assert!(editor.state().unsaved && !editor.state().can_redo && editor.stage() == 2);
        editor.go_to(0);
        assert!(editor.state().plain && !editor.state().can_undo);
        editor.go_to(9);
        editor.mirror();
        let phrases: Vec<Phrase> = editor.stages().into_iter().flat_map(|(words, _)| words.phrases).collect();
        let tint = Phrase::Amount(Setting::Tint, 5.0);
        assert_eq!(phrases, [Phrase::Nothing, Phrase::Turned, tint.clone(), Phrase::Reset, Phrase::Mirrored]);

        let (_, tinted) = editor.stages().swap_remove(2);
        editor.go_back_to(&tinted);
        assert!(editor.stage() == 5 && editor.stages()[5].1.is_same(&tinted));
        assert_eq!(editor.stages()[5].0, Words { phrases: vec![Phrase::Mirrored, Phrase::Turned], more: 1 });
        editor.undo();
        assert!(editor.draft().mirrored);
        editor.go_back_to(&editor.stages()[4].1);
        assert_eq!(editor.stages().len(), 6, "it is so already");
    }

    #[test]
    fn a_drag_is_one_step_that_begins_where_it_was_grabbed() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.grab();
        for x in [-100.0, -9000.0, -500.0] {
            editor.drag(RIGHT, x, 0.0);
        }
        editor.settle();
        assert_eq!(editor.state().pixel_width, 3500);
        // By keys right after it, each from where the crop is by then.
        editor.drag(RIGHT, -100.0, 0.0);
        editor.settle();
        assert_eq!(editor.state().pixel_width, 3400);
        editor.straighten(3.0);
        editor.straighten(5.0);
        assert_eq!(editor.result(None).1.len(), 2);
        editor.undo();
        assert_eq!((editor.state().pixel_width, editor.state().straighten.abs() < 1e-9), (3400, true));
        editor.undo();
        assert!(editor.state().plain);
    }

    #[test]
    fn two_fingers_zoom_and_move_the_photo_in_one_step() {
        let mut editor = Editor::new(SIZE, None, false);
        for _ in 0..3 {
            editor.zoom(1.25, 2000.0, 1500.0);
            editor.drag(Grip { x: 0, y: 0 }, 10.0, 0.0);
        }
        editor.settle();
        let crop = editor.state().crop;
        assert!((crop.width - 4000.0 / 1.25_f64.powi(3)).abs() < 1e-6, "{crop:?}");
        assert!(crop.left + crop.width / 2.0 > 2010.0, "{crop:?}");
        assert_eq!(editor.near_ratio(), Some(Ratio::FourToThree));
        editor.undo();
        assert!(editor.state().plain && !editor.state().can_undo);
    }

    #[test]
    fn each_way_of_a_perspective_is_a_step_that_goes_back_and_is_reset() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.turn(1);
        for amount in [10.0, 30.0, 45.0] {
            editor.tilt(Tilt::Vertical, amount);
        }
        editor.tilt(Tilt::Horizontal, -5.0);
        editor.settle();
        let (edit, steps) = editor.result(None);
        assert_eq!((steps.len(), editor.state().tilt), (3, Perspective { vertical: 45.0, horizontal: -5.0 }));
        let tilt = Settings::geometry_of(edit.as_ref()).perspective;
        assert_eq!(tilt, Some(Perspective { vertical: 5.0, horizontal: 45.0 }), "in the photo before it was turned");
        assert_eq!(Editor::new(SIZE, edit, false).state().tilt, editor.state().tilt);
        editor.undo();
        assert_eq!(editor.state().tilt, Perspective { vertical: 45.0, horizontal: 0.0 });
        editor.reset();
        assert!(editor.state().plain && editor.state().tilt.is_neutral());
    }

    /// Upright bars as a camera sees them that looks up and is turned a little.
    fn bars((width, height): (u32, u32)) -> Darkroom {
        let half = f64::from(width).hypot(f64::from(height)) / 2.0;
        let pixels = (0..height).flat_map(|y| {
            (0..width).flat_map(move |x| {
                let across = (f64::from(x) - f64::from(width) / 2.0) / half;
                let down = (f64::from(y) - f64::from(height) / 2.0) / half;
                let foot = (across + 0.03 * down) / (1.0 + 0.15 * down);
                let bright = if (foot * 8.0).rem_euclid(1.0) < 0.5 { 200 } else { 60 };
                [bright, bright, bright, 255]
            })
        });
        Darkroom::new(Image { width, height, pixels: pixels.collect() })
    }

    #[test]
    fn levelling_a_photo_is_one_step_that_can_be_taken_further_by_hand() {
        let room = bars((800, 600));
        let mut editor = Editor::new(SIZE, None, false);
        editor.set_ratio(Ratio::Square);
        assert_eq!(editor.level(&room, true), Levelling::Changed);
        let found = editor.state();
        assert!(found.straighten.abs() > 0.5 && found.tilt.vertical.abs() > 5.0, "{found:?}");
        assert_eq!((found.ratio, editor.result(None).1.len()), (Ratio::Square, 2));
        assert_eq!((editor.level(&room, true), editor.result(None).1.len()), (Levelling::Level, 2));
        editor.straighten(found.straighten + 1.0);
        editor.undo();
        assert_eq!(editor.state().straighten.to_bits(), found.straighten.to_bits());
        editor.undo();
        assert!(editor.state().tilt.is_neutral() && editor.state().straighten == 0.0);
    }

    #[test]
    fn levelling_leaves_the_perspective_where_the_server_draws_none() {
        let mut editor = Editor::new(SIZE, None, false);
        assert_eq!(editor.level(&bars((800, 600)), false), Levelling::Changed);
        assert!(editor.state().tilt.is_neutral() && editor.state().straighten != 0.0);
    }

    #[test]
    fn a_photo_that_tells_nothing_or_is_too_small_is_not_levelled() {
        let grey = Darkroom::new(Image { width: 400, height: 300, pixels: [128, 128, 128, 255].repeat(120_000) });
        let mut editor = Editor::new(SIZE, None, false);
        editor.straighten(5.0);
        assert_eq!((editor.level(&grey, true), editor.result(None).1.len()), (Levelling::Unclear, 1));
        assert!(editor.state().straighten > 4.9);
        let mut tiny = Editor::new((80, 65), None, false);
        assert_eq!(tiny.level(&bars((800, 600)), true), Levelling::Unclear);
        assert!(tiny.state().plain);
    }

    /// From left to right a grey card in the light of a lamp, a red wall, a window and the night.
    fn lamplit() -> Darkroom {
        let pixel = |x: u32| match x / 100 {
            0 => [200, 180, 150, 255],
            1 => [220, 30, 20, 255],
            2 => [255, 255, 250, 255],
            _ => [9, 8, 6, 255],
        };
        Darkroom::new(Image { width: 400, height: 300, pixels: (0..120_000).flat_map(|at| pixel(at % 400)).collect() })
    }

    #[test]
    fn what_should_be_grey_is_found_however_the_photo_lies() {
        let room = lamplit();
        let mut plain = Editor::new(SIZE, None, false);
        assert_eq!(plain.pick_white(&room, [500.0, 1500.0]), Some(Ok(())));
        let found = [Setting::Temperature, Setting::Tint].map(|setting| plain.amount(setting));
        assert!(found[0] < -20.0, "{found:?}");
        assert_eq!(plain.result(None).1.len(), 1, "both are one step");
        assert_eq!(plain.pick_white(&room, [500.0, 1500.0]), Some(Ok(())));
        assert_eq!(plain.result(None).1.len(), 1, "it was so already");
        plain.undo();
        assert!(plain.state().plain);

        let mut lying = Editor::new(SIZE, None, false);
        lying.turn(1);
        lying.mirror();
        lying.tilt(Tilt::Vertical, 40.0);
        lying.straighten(7.0);
        lying.set_amount(Setting::Exposure, 1.0);
        lying.add_mask(new_circle(&lying.geometry(), SIZE)).expect("a mask");
        let card = lying.mask_map().to_frame([0.125, 0.375]);
        assert_eq!(lying.pick_white(&room, card), Some(Ok(())));
        assert_eq!([Setting::Temperature, Setting::Tint].map(|setting| lying.amount(setting)), found);
        assert_eq!((lying.amount(Setting::Exposure), lying.masks().len()), (1.0, 1));
    }

    #[test]
    fn what_cannot_be_grey_changes_nothing() {
        let room = lamplit();
        let mut editor = Editor::new(SIZE, None, false);
        for (x, reason) in [
            (1500.0, Some(Err(Unpicked::TooColourful))),
            (2500.0, Some(Err(Unpicked::TooBright))),
            (3500.0, Some(Err(Unpicked::TooDark))),
            (4001.0, None),
            (-1.0, None),
        ] {
            assert_eq!(editor.pick_white(&room, [x, 1500.0]), reason, "at {x}");
        }
        assert!(editor.state().plain && !editor.state().can_undo);
    }

    #[test]
    fn a_drag_changes_the_ranges_of_what_it_began_on() {
        // A red wall and a sea between aqua and blue beside something grey.
        let pixel = |x: u32| match x / 100 {
            0 => [190, 30, 40, 255],
            1 => [40, 140, 170, 255],
            _ => [128, 128, 128, 255],
        };
        let pixels = (0..120_000).flat_map(|at| pixel(at % 400)).collect();
        let room = Darkroom::new(Image { width: 400, height: 300, pixels });
        let saturation = |editor: &Editor, range| editor.amount(Setting::Range(range, ColorPart::Saturation));
        let mut editor = Editor::new(SIZE, None, false);
        editor.move_aimed(10.0);
        assert!(!editor.state().can_undo, "nothing is held yet");

        let wall = editor.aim(&room, [500.0, 1500.0], ColorPart::Saturation);
        assert_eq!(wall, Some(Aim { range: 0, beside: None }));
        assert!(!editor.state().can_undo, "it is only chosen");
        for by in [3.0, 20.0, 250.0, -30.0] {
            editor.move_aimed(by);
        }
        editor.settle();
        assert_eq!((0..8).map(|range| saturation(&editor, range)).collect::<Vec<_>>()[..3], [-30.0, 0.0, 0.0]);

        let sea = editor.aim(&room, [1500.0, 1500.0], ColorPart::Saturation).expect("a colour");
        assert_eq!((sea.range, sea.beside.map(|(range, _)| range)), (4, Some(5)));
        editor.move_aimed(40.0);
        editor.settle();
        let (aqua, blue) = (saturation(&editor, 4), saturation(&editor, 5));
        assert_eq!(aqua, 40.0);
        assert!(blue > 5.0 && blue < aqua, "{blue}");
        assert_eq!(saturation(&editor, 0), -30.0);
        assert_eq!(editor.result(None).1.len(), 2, "each drag is a step");

        // It goes on from there, and another part does not touch this one.
        editor.aim(&room, [1500.0, 1500.0], ColorPart::Luminance);
        editor.move_aimed(-10.0);
        assert_eq!(editor.amount(Setting::Range(4, ColorPart::Luminance)), -10.0);
        assert_eq!(saturation(&editor, 4), aqua);

        assert_eq!(editor.aim(&room, [3000.0, 1500.0], ColorPart::Hue), None);
        editor.move_aimed(50.0);
        assert_eq!(editor.amount(Setting::Range(4, ColorPart::Luminance)), -10.0, "grey holds nothing");
        assert_eq!(editor.aim(&room, [-10.0, 1500.0], ColorPart::Hue), None);
    }

    #[test]
    fn picking_a_ratio_the_crop_has_already_is_no_step() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.set_ratio(Ratio::Original);
        let state = editor.state();
        assert!(state.ratio == Ratio::Original && !state.unsaved && !state.can_undo && state.has_orientation);
        editor.set_upright(true);
        assert_eq!((editor.state().pixel_width, editor.state().pixel_height), (2250, 3000));
        let mut tiny = Editor::new((60, 40), None, false);
        assert!(!tiny.takes_ratio(Ratio::Square) && tiny.takes_ratio(Ratio::Free));
        tiny.set_ratio(Ratio::Square);
        assert_eq!(tiny.state().ratio, Ratio::Free);
    }

    #[test]
    fn light_and_colour_stay_with_whatever_a_later_version_wrote() {
        let before = settings(&json!({}));
        let mut editor = Editor::new(SIZE, Some(before.clone()), false);
        assert!(!editor.is_worth_saving());
        assert_eq!(editor.result(Some(&before)).0, Some(before.clone()));
        editor.turn(1);
        let elsewhere = settings(&json!({ "adjustments": { "tint": 5.0, "haze": 1 }, "lens": 3 }));
        let (edit, steps) = editor.result(Some(&elsewhere));
        let colour = |edit: Option<&Settings>| edit.map(Settings::colour);
        assert_eq!(
            colour(edit.as_ref()),
            colour(Some(&elsewhere)),
            "changed elsewhere while the photo was turned here"
        );
        assert_eq!(colour(steps[0].edit.as_ref()), colour(Some(&elsewhere)));

        editor.set_amount(Setting::Tint, 3.0);
        let mut expected = before.colour();
        expected[0]["tint"] = json!(3.0);
        let (edit, steps) = editor.result(Some(&elsewhere));
        assert_eq!((colour(edit.as_ref()), steps.len()), (Some(expected), 2));
        assert!(
            edit.is_some_and(|edit| edit.is_of_a_later_version(Subjects::Unknown)),
            "what else was done to it stays"
        );

        editor.reset();
        assert!(editor.state().plain && editor.is_worth_saving());
        assert_eq!(editor.result(Some(&before)).0, None, "the file as it is");
        assert!(Editor::new(SIZE, Some(before), true).is_worth_saving(), "to have it drawn once more");
    }

    #[test]
    fn light_and_colour_are_steps_as_turns_are() {
        let mut editor = Editor::new(SIZE, None, false);
        for value in [0.5, 1.0, 1.5] {
            editor.set_amount(Setting::Exposure, value);
        }
        editor.settle();
        editor.set_amount(Setting::Contrast, 10.0);
        editor.set_amount(Setting::Contrast, 10.0);
        assert!(editor.state().unsaved && !editor.state().plain && !editor.has_section(Section::Curves));
        assert_eq!(editor.result(None).1.len(), 2, "a drag is one step");

        assert_eq!(editor.add_point(Channel::All, 100.0, 150.0), Some(1));
        editor.move_point(Channel::All, 1, 120.0, 160.0);
        editor.settle();
        assert_eq!(editor.result(None).1.len(), 3, "a point is dragged with the press that made it");
        assert_eq!(editor.split_curve(Channel::All), Some(2));
        let line = editor.curve_line(Channel::All);
        assert!(line.len() == 65 && line[64] == CurvePoint::new(CURVE_END, CURVE_END) && line[20].y > line[20].x);
        editor.remove_point(Channel::All, 2);
        editor.remove_point(Channel::All, 0);
        assert_eq!(editor.curve(Channel::All)[1], CurvePoint::new(120.0, 160.0));
        assert_eq!(editor.curve(Channel::All).len(), 3, "an end stays");
        editor.reset_section(Section::Curves);
        assert!(!editor.has_section(Section::Curves));
        editor.undo();
        assert!(editor.has_section(Section::Curves));
        for _ in 0..4 {
            editor.undo();
        }
        assert_eq!((editor.amount(Setting::Exposure), editor.amount(Setting::Contrast)), (1.5, 0.0));
        editor.undo();
        assert!(editor.state().plain && !editor.state().unsaved);
    }

    fn exposed(mask: Mask, by: f64) -> Mask {
        with_mask_amount(mask, Setting::Exposure, by)
    }

    /// An editor of a photo with a circle, with its place.
    fn masked() -> (Editor, Mask) {
        let circle = exposed(new_circle(&PhotoEdit::none(), SIZE), 1.0);
        (Editor::new(SIZE, Settings::with_masks(None, std::slice::from_ref(&circle)), false), circle)
    }

    #[test]
    fn masks_are_steps_and_a_drag_of_one_is_one_step() {
        let mut editor = Editor::of(SIZE);
        assert_eq!(editor.add_mask(new_circle(&PhotoEdit::none(), SIZE)), Some(0));
        assert!(editor.state().unsaved && !editor.state().plain, "though it changes nothing yet");
        for by in [0.5, 1.0, 2.0] {
            editor.change_mask(0, Some(MaskHold::Amount(Setting::Exposure)), |mask| exposed(mask, by));
        }
        editor.change_mask(0, Some(MaskHold::Shape(0)), |mask| moved_to(mask, [0.2, 0.2]));
        editor.change_mask(0, Some(MaskHold::Shape(0)), |mask| moved_to(mask, [0.3, 0.2]));
        editor.settle();
        editor.change_mask(0, None, |mask| Mask { inverted: true, ..mask });
        editor.change_mask(0, None, |mask| mask);
        editor.change_mask(3, None, |mask| Mask { inverted: false, ..mask });
        let (edit, steps) = editor.result(None);
        assert_eq!((steps.len(), edit.map(|edit| edit.masks())), (4, Some(editor.masks().to_vec())));
        editor.undo();
        editor.undo();
        assert_eq!(
            (middle_of(&editor.masks()[0]), mask_amount(&editor.masks()[0], Setting::Exposure)),
            (Some([0.5, 0.375]), 2.0)
        );
        editor.add_mask(new_gradient(&PhotoEdit::none(), SIZE));
        editor.change_mask(1, Some(MaskHold::Amount(Setting::Exposure)), |mask| exposed(mask, 1.0));
        editor.change_mask(0, Some(MaskHold::Amount(Setting::Exposure)), |mask| exposed(mask, 1.0));
        editor.undo();
        assert_eq!(mask_amount(&editor.masks()[1], Setting::Exposure), 1.0, "each mask has steps of its own");
        editor.remove_mask(0);
        editor.remove_mask(5);
        assert_eq!(editor.masks().len(), 1);
        let words: Vec<_> = editor.stages().pop().expect("a stage").0.phrases;
        assert_eq!(words, [Phrase::MaskRemoved(MaskName { kind: MaskKind::Circle, number: 1 })]);
    }

    #[test]
    fn a_stroke_is_a_step_and_the_first_one_begins_a_mask() {
        let (mut editor, circle) = masked();
        let stroke = |x: f64| BrushStroke { radius: 0.05, softness: 20.0, erases: false, points: vec![[x, 0.3]] };
        assert!(
            editor.add_stroke(own(0), Joining::Add, stroke(0.1))
                && editor.add_stroke(own(0), Joining::Add, stroke(0.2))
        );
        assert!(editor.add_stroke(own(1), Joining::Add, stroke(0.3)));
        let strokes = |editor: &Editor| editor.masks().iter().map(|mask| mask.strokes.len()).collect::<Vec<_>>();
        assert_eq!((strokes(&editor), editor.masks()[0].circle), (vec![2, 1], circle.circle));
        editor.undo();
        editor.undo();
        assert_eq!(strokes(&editor), [1]);
        assert!(!editor.add_stroke(own(0), Joining::Add, BrushStroke { points: vec![], ..stroke(0.1) }));
        assert_eq!(strokes(&editor), [1]);
        editor.turn(1);
        assert_eq!(editor.mask_map().to_frame([0.0, 0.0]), [3000.0, 0.0]);
    }

    fn own(mask: usize) -> ShapePlace {
        ShapePlace { mask, shape: 0 }
    }

    #[test]
    fn a_mask_gets_shapes_that_are_changed_and_taken_away_alone() {
        let (mut editor, circle) = masked();
        let at = |shape| ShapePlace { mask: 0, shape };
        let line = new_gradient(&PhotoEdit::none(), SIZE);
        assert_eq!(editor.add_shape(0, line.clone(), Joining::Subtract), Some(1));
        assert_eq!(editor.add_shape(3, line.clone(), Joining::Add), None);
        let dab = |x: f64| BrushStroke { radius: 0.05, softness: 20.0, erases: false, points: vec![[x, 0.3]] };
        assert!(!editor.add_stroke(at(3), Joining::Add, dab(0.1)), "there is none before it");
        assert!(
            editor.add_stroke(at(2), Joining::Within, dab(0.1)) && editor.add_stroke(at(2), Joining::Add, dab(0.2))
        );
        let parts = |editor: &Editor| editor.masks()[0].parts.clone();
        assert_eq!(parts(&editor).iter().map(joining_of).collect::<Vec<_>>(), [Joining::Subtract, Joining::Within]);
        assert_eq!((parts(&editor)[1].strokes.len(), editor.masks()[0].strokes.len()), (2, 0));

        let before = editor.steps.len();
        for x in [0.1, 0.2, 0.3] {
            editor.change_shape(at(1), Some(MaskHold::Shape(1)), |shape| moved_to(shape, [x, 0.5]));
        }
        editor.change_shape(at(0), Some(MaskHold::Shape(0)), |shape| moved_to(shape, [0.4, 0.4]));
        editor.change_shape(at(7), None, |shape| moved_to(shape, [0.9, 0.9]));
        assert_eq!(editor.steps.len(), before + 2, "one for each shape that moved");
        assert_eq!(middle_of(&editor.masks()[0]), Some([0.4, 0.4]));
        let moved = parts(&editor)[0].gradient.expect("a gradient");
        assert!((f64::midpoint(moved.from[0], moved.to[0]) - 0.3).abs() < 1e-9 && parts(&editor)[0].subtracts);

        editor.join_shape(at(1), Joining::Within);
        editor.join_shape(at(0), Joining::Within);
        assert_eq!(joining_of(&parts(&editor)[0]), Joining::Within);
        assert!(!editor.masks()[0].inverted, "nothing is before the first");
        editor.change_shape(at(1), None, |shape| Mask { inverted: !shape.inverted, ..shape });
        assert_eq!(joining_of(&parts(&editor)[0]), Joining::Subtract);

        editor.remove_shape(at(1));
        assert_eq!(parts(&editor).iter().map(joining_of).collect::<Vec<_>>(), [Joining::Within]);
        editor.remove_shape(at(5));
        editor.remove_shape(at(0));
        assert!(editor.masks().is_empty() && circle.parts.is_empty());
    }

    #[test]
    fn no_photo_gets_masks_the_server_would_refuse() {
        let (mut editor, circle) = masked();
        for index in 1..MAX_MASKS {
            assert_eq!(editor.add_mask(circle.clone()), Some(index));
        }
        assert_eq!((editor.add_mask(circle.clone()), editor.masks().len()), (None, MAX_MASKS));
        editor.remove_mask(0);
        assert_eq!(editor.add_mask(Mask::default()), None, "it is nowhere");
        editor.change_mask(0, None, |_| Mask::default());
        assert_eq!(editor.masks()[0], circle);
    }

    #[test]
    fn only_setting_everything_back_takes_masks_away() {
        let (mut editor, circle) = masked();
        let copied = CopiedColour::of(Some(&settings(&json!({})))).expect("light and colour");
        editor.paste_colour(&copied);
        let look = Adjustments { contrast: 20.0, ..Adjustments::default() };
        editor.lay(EditStyle::exactly(look, Some("Mine".to_owned()), editor.ground().own), 100.0);
        editor.remove_style();
        editor.turn(1);
        assert_eq!(editor.masks(), std::slice::from_ref(&circle));
        let saved = Settings::with_masks(None, std::slice::from_ref(&circle));
        let edit = editor.result(saved.as_ref()).0;
        assert_eq!(copied.laid_on(edit.as_ref(), false).map(|edit| edit.masks()), Some(vec![circle.clone()]));
        assert!(CopiedColour::of(saved.as_ref()).is_none());

        editor.reset();
        assert!(editor.state().plain && editor.masks().is_empty());
        assert_eq!(editor.result(edit.as_ref()).0, None);
        editor.undo();
        assert_eq!(editor.masks().len(), 1);
    }

    fn sky() -> MaskSubject {
        MaskSubject { map: "5b".repeat(32), kind: SubjectKind::Sky }
    }

    #[test]
    fn an_improvement_is_a_step_and_its_slider_another() {
        let mut editor = Editor::of(SIZE);
        let strength = |editor: &Editor| {
            editor.improvement(Improved::Sky).map(|laid| (laid.improvement, laid.strength, laid.subject))
        };
        assert_eq!(editor.improve(Some((Improvement::Evening, 60)), &sky(), false), Ok(()));
        for held in [50, 30, 20] {
            assert_eq!(editor.improve(Some((Improvement::Evening, held)), &sky(), true), Ok(()));
        }
        assert_eq!(strength(&editor), Some((Improvement::Evening, 20, sky())));
        assert_eq!((editor.stages().len(), editor.improvement(Improved::Subject)), (3, None));
        editor.undo();
        assert_eq!(strength(&editor), Some((Improvement::Evening, 60, sky())));

        let someone = MaskSubject { kind: SubjectKind::Everyone, ..sky() };
        assert_eq!(editor.improve(Some((Improvement::Brighter, 40)), &someone, true), Ok(()));
        assert_eq!(editor.improve(Some((Improvement::Evening, 70)), &sky(), true), Ok(()));
        editor.undo();
        assert_eq!(
            strength(&editor).map(|(_, strength, _)| strength),
            Some(60),
            "that of the sky has steps of its own"
        );
        assert!(editor.improvement(Improved::Subject).is_some());
        assert_eq!(editor.improve(None, &someone, false), Ok(()));
        assert_eq!(editor.improve(None, &sky(), false), Ok(()));
        assert!(editor.masks().is_empty() && editor.state().plain);
    }

    #[test]
    fn an_improvement_without_room_changes_nothing() {
        let mut editor = Editor::of(SIZE);
        for _ in 1..MAX_MASKS {
            editor.add_mask(new_circle(&PhotoEdit::none(), SIZE));
        }
        let steps = editor.stages().len();
        assert_eq!(editor.improved_stage(Some((Improvement::Evening, 60)), &sky()).err(), Some(Full::Masks));
        assert_eq!(editor.improve(Some((Improvement::Evening, 60)), &sky(), false), Err(Full::Masks));
        assert_eq!((editor.masks().len(), editor.stages().len()), (MAX_MASKS - 1, steps));
        assert_eq!(editor.improve(Some((Improvement::Bluer, 60)), &sky(), false), Ok(()), "it takes but one");
    }

    #[test]
    fn a_picture_of_an_improvement_shows_what_laying_it_on_does() {
        for has_light in [false, true] {
            let mut editor = Editor::of(SIZE).drawn_by(PROCESS_SINCE);
            if has_light {
                editor.start_from_light();
            }
            editor.turn(1);
            for next in [Some((Improvement::Evening, 35)), Some((Improvement::Dramatic, 80)), None] {
                let promised = editor.improved_stage(next, &sky()).expect("room for it");
                assert_eq!(editor.improve(next, &sky(), false), Ok(()));
                assert!(promised.is_same(&editor.stages()[editor.stage()].1), "{next:?}");
                let laid = editor.improvement(Improved::Sky).map(|laid| (laid.improvement, laid.strength));
                assert_eq!(laid, next, "from the light: {has_light}");
            }
        }
    }

    #[test]
    fn masks_nobody_touched_stay_as_the_photo_has_them_by_now() {
        let (mut editor, circle) = masked();
        editor.set_amount(Setting::Tint, 3.0);
        let elsewhere = Settings::with_masks(None, &[circle.clone(), circle.clone()]);
        let (edit, steps) = editor.result(elsewhere.as_ref());
        assert_eq!(edit.map(|edit| (edit.masks().len(), edit.adjustments().tint)), Some((2, 3.0)));
        assert_eq!(steps[0].edit.as_ref().map(|edit| edit.masks().len()), Some(2));
        assert!(editor.result(None).0.is_some_and(|edit| edit.masks().is_empty()), "taken away elsewhere");

        editor.change_mask(0, None, |mask| Mask { inverted: true, ..mask });
        let (edit, steps) = editor.result(elsewhere.as_ref());
        assert_eq!(edit.map(|edit| edit.masks()), Some(vec![Mask { inverted: true, ..circle.clone() }]));
        assert_eq!(steps[0].edit.as_ref().map(Settings::masks), Some(vec![circle]), "the step before it");
    }

    #[test]
    fn going_back_to_a_stage_brings_its_masks_back() {
        let (mut editor, circle) = masked();
        editor.remove_mask(0);
        let (_, first) = editor.stages().swap_remove(0);
        assert!(!first.is_same(&editor.stages()[1].1));
        editor.go_back_to(&first);
        assert_eq!((editor.masks(), editor.stage()), (std::slice::from_ref(&circle), 2));
        assert!(!editor.state().unsaved);
    }

    #[test]
    fn what_a_later_version_wrote_since_the_photo_was_opened_is_not_overlooked() {
        let edit = |adjustments: Value, lens: Option<i32>| {
            let mut edit = json!(PhotoEdit::none().turned_by(1));
            edit["adjustments"] = adjustments;
            edit.as_object_mut().expect("an object").extend(lens.map(|lens| ("lens".to_owned(), json!(lens))));
            Settings::of(edit)
        };
        let hazy = |haze: i32| edit(json!({ "contrast": 5.0, "haze": haze }), None);
        let mut editor = Editor::new(SIZE, hazy(1), false);
        editor.turn(1);
        let overlooks = |editor: &Editor, now: Option<Settings>| editor.overlooks(now.as_ref(), Subjects::All);
        assert!(!overlooks(&editor, hazy(2)), "light and colour nobody touched stay as they are by now");
        editor.set_amount(Setting::Tint, 3.0);
        assert!(overlooks(&editor, hazy(2)));
        assert!(!overlooks(&editor, hazy(1)) && !overlooks(&editor, None), "nothing of it is new");
        assert!(!overlooks(&editor, edit(json!({ "contrast": 9.0 }), None)), "all of it is known");
        assert!(!overlooks(&editor, edit(json!({ "haze": 1 }), Some(3))), "it goes along");
        editor.reset();
        assert!(overlooks(&editor, hazy(2)) && !overlooks(&editor, hazy(1)));
    }

    #[test]
    fn a_copy_takes_the_style_along_and_leaves_the_crop() {
        let before = settings(&json!({}));
        let style = json!({ "strength": 100.0, "name": "Mine", "fitted": before.colour()[0], "grain": 2 });
        let styled = Settings::made(None, &PhotoEdit::none(), [before.colour()[0].clone(), style]).expect("an edit");
        let copied = Editor::new(SIZE, Some(styled.clone()), false).copy_colour().expect("light and colour");
        let mut editor = Editor::new(SIZE, None, false);
        editor.turn(1);
        assert!(editor.copy_colour().is_none(), "a turn is none");
        editor.paste_colour(&copied);
        editor.set_amount(Setting::Vibrance, 5.0);
        editor.mirror();
        let (edit, steps) = editor.result(None);
        let presets: Vec<Option<&str>> = steps.iter().map(|step| step.preset.as_deref()).collect();
        assert_eq!(presets, [None, Some("Mine"), Some("Mine"), None]);
        assert_eq!(steps[1].edit.as_ref().map(Settings::colour), Some(styled.colour()));
        assert_eq!(edit.as_ref().map(|edit| Settings::geometry_of(Some(edit)).mirrored), Some(true));
    }

    #[test]
    fn a_copy_replaces_the_light_and_colour_of_an_edit_and_nothing_else_of_it() {
        let style = json!({ "strength": 100.0, "name": "Mine", "fitted": { "tint": 4.0 }, "grain": 2 });
        let copied = [json!({ "tint": 4.0, "haze": 3 }), style.clone()];
        let from = Settings::made(None, &PhotoEdit::none().turned_by(2), copied.clone());
        let copy = CopiedColour::of(from.as_ref()).expect("light and colour");
        assert!(CopiedColour::of(None).is_none());
        assert!(CopiedColour::of(Settings::turned_by(None, 1).as_ref()).is_none(), "a turn is none");

        assert_eq!(copy.laid_on(None, false).map(|edit| edit.colour()), Some(copied.clone()));
        let own = json!({
            "mirrored": true, "quarterTurns": 1, "straighten": 0.0, "sparkle": 1,
            "crop": { "left": 0.0, "top": 0.0, "width": 0.5, "height": 1.0 },
            "adjustments": { "contrast": 9.0 },
        });
        let own = Settings::with_style(own, Some(json!({ "strength": 40.0 }))).expect("an edit");
        let laid = copy.laid_on(Some(&own), false).expect("an edit");
        assert_eq!(laid.colour(), copied, "all of it, also what this version does not know");
        assert!(is_same(&Settings::geometry_of(Some(&laid)), &Settings::geometry_of(Some(&own))));
        assert!(laid.is_of_a_later_version(Subjects::Unknown), "what a later version set stays");
    }

    #[test]
    fn what_only_a_later_version_knows_of_light_and_colour_is_told_and_copied() {
        let of = |adjustments: &Value, style: &Value| {
            let style = (!style.is_null()).then(|| style.clone());
            let edit = json!({
                "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
                "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 }, "adjustments": adjustments,
            });
            Editor::new(SIZE, Settings::with_style(edit, style), false)
        };
        let warm = json!({ "strength": 100.0, "fitted": { "tint": 4.0 } });
        let later_style = json!({ "strength": 100.0, "fitted": { "tint": 4.0 }, "grain": 2 });
        for (adjustments, style, is_known) in [
            (json!({ "tint": 4.0 }), json!(null), true),
            (json!({ "tint": 4.0 }), warm, true),
            (json!({ "tint": 4.0 }), later_style, false),
            (json!({ "haze": 3 }), json!(null), false),
            (json!({ "contrast": 9.0, "grain": { "amount": 5.0, "colour": 1 } }), json!(null), false),
        ] {
            let mut editor = of(&adjustments, &style);
            let copied = editor.copy_colour().expect("light and colour");
            for _ in 0..2 {
                assert_eq!(editor.colour().is_all_known(), is_known, "{adjustments} {style}");
                editor.set_amount(Setting::Clarity, 7.0);
                editor.settle();
            }
            let mut other = Editor::new(SIZE, None, false);
            assert!(other.colour().is_all_known());
            other.paste_colour(&copied);
            let colour = other.result(None).0.map(|edit| edit.colour());
            assert_eq!(colour, Some([adjustments, style]), "all of it");
            assert_eq!(other.colour().is_all_known(), is_known);
            other.undo();
            assert!(other.colour().is_all_known());
        }
    }

    fn raw(editor: &Editor) -> Option<Value> {
        json!(editor.result(None).0).get("raw").cloned()
    }

    fn warm(editor: &mut Editor, temperature: f64) {
        editor.set_amount(Setting::Temperature, temperature);
        editor.settle();
    }

    #[test]
    fn only_what_asks_for_other_light_starts_from_that_and_only_once_it_is_there() {
        let mut editor = Editor::new(SIZE, None, false);
        editor.start_from_light();
        assert_eq!((editor.stages().len(), editor.base()), (1, Base::Light), "nothing to go on with");
        editor.turn(1);
        editor.set_amount(Setting::Contrast, 20.0);
        editor.set_amount(Setting::Exposure, 1.0);
        assert_eq!(raw(&editor), None);
        editor.set_amount(Setting::Exposure, -1.0);
        assert_eq!(raw(&editor), Some(json!(1)));
        editor.set_amount(Setting::Exposure, 0.0);
        assert_eq!(raw(&editor), None, "on its way back");
        warm(&mut editor, 60.0);
        assert_eq!((raw(&editor), editor.amount(Setting::Temperature)), (Some(json!(1)), 60.0));
        editor.leave_light();
        assert_eq!((raw(&editor), editor.base()), (None, Base::Picture));

        let without = Editor::new(SIZE, None, false);
        assert_eq!(without.base(), Base::Picture);
    }

    #[test]
    fn what_asked_for_other_light_before_stays_with_what_it_started_from() {
        let own = settings(&json!({ "adjustments": { "temperature": 20.0 } }));
        let mut editor = Editor::new(SIZE, Some(own.clone()), false);
        editor.start_from_light();
        assert_eq!((editor.stages().len(), editor.state().unsaved), (1, false));
        warm(&mut editor, 40.0);
        assert_eq!(raw(&editor), None);
        editor.set_amount(Setting::Temperature, 0.0);
        editor.set_amount(Setting::Temperature, 30.0);
        editor.settle();
        assert_eq!(raw(&editor), None, "on its way it passed 0");
        warm(&mut editor, 0.0);
        editor.turn(1);
        warm(&mut editor, 30.0);
        assert_eq!(raw(&editor), Some(json!(1)), "asked for anew");

        editor.go_back_to(&Editor::new(SIZE, Some(own.clone()), false).stages().swap_remove(0).1);
        editor.start_from_light();
        assert_eq!((raw(&editor), editor.amount(Setting::Temperature)), (None, 20.0), "as it was once");
    }

    #[test]
    fn light_that_comes_while_someone_edits_is_one_step_that_looks_alike() {
        let mut editor = Editor::new(SIZE, None, false);
        warm(&mut editor, 80.0);
        editor.add_mask(Mask {
            adjustments: MaskAdjustments { temperature: 15.0, ..MaskAdjustments::default() },
            ..new_circle(&editor.geometry(), SIZE)
        });
        let count = editor.stages().len();
        editor.start_from_light();
        assert_eq!((editor.stages().len(), raw(&editor)), (count + 1, Some(json!(1))));
        let now = Base::Light.acting(editor.adjustments()).temperature;
        assert!((now - 80.0).abs() < 1e-9);
        let there = editor.masks()[0].adjustments.on(editor.adjustments());
        assert!((Base::Light.acting(&there).temperature - 95.0).abs() < 1e-9);
        editor.start_from_light();
        assert_eq!(editor.stages().len(), count + 1, "once");

        editor.undo();
        editor.start_from_light();
        assert_eq!((raw(&editor), editor.stage()), (None, count - 1), "it was undone");
        editor.set_amount(Setting::Temperature, 70.0);
        assert_eq!(raw(&editor), None);
        editor.go_to(count);
        editor.leave_light();
        assert!((editor.adjustments().temperature - 80.0).abs() < 1e-9, "alike once more");
        assert!(editor.stages().iter().all(|(_, stage)| stage.colour().base == Base::Picture));
    }

    #[test]
    fn what_changed_elsewhere_starts_from_the_same_as_what_is_done_here() {
        let mask = |temperature: f64| Mask {
            adjustments: MaskAdjustments { temperature, ..MaskAdjustments::default() },
            ..new_circle(&PhotoEdit::none(), SIZE)
        };
        let lit = |edit: &Settings| {
            let mut edit = json!(edit);
            edit["raw"] = json!(1);
            Settings::of(edit).expect("an edit")
        };
        let mut editor = Editor::new(SIZE, None, false);
        editor.start_from_light();
        editor.add_mask(mask(60.0));
        let saved = editor.result(None).0.expect("an edit");
        assert_eq!((saved.base(), saved.masks()[0].adjustments.temperature), (Base::Light, 60.0));

        // Here a mask, there a temperature on the picture.
        let warm = settings(&json!({ "adjustments": { "temperature": 80.0 } }));
        let both = editor.result(Some(&warm)).0.expect("an edit");
        assert_eq!((both.base(), both.masks()[0].adjustments.temperature), (Base::Light, 60.0));
        assert!((both.base().acting(&both.adjustments()).temperature - 80.0).abs() < 1e-9);

        // Here contrast, there a mask on the light.
        let masked = lit(&Settings::with_masks(None, &[mask(60.0)]).expect("an edit"));
        let mut editor = Editor::new(SIZE, None, false);
        editor.set_amount(Setting::Contrast, 10.0);
        let both = editor.result(Some(&masked)).0.expect("an edit");
        assert_eq!((both.base(), both.masks()), (Base::Light, masked.masks()));

        // Without anything done here it stays as it is there, also when the light is gone.
        let mut editor = Editor::new(SIZE, Some(masked.clone()), false);
        editor.leave_light();
        assert!(!editor.state().unsaved);
        editor.turn(1);
        let turned = editor.result(Some(&masked)).0.expect("an edit");
        assert_eq!((turned.base(), turned.masks()), (Base::Light, masked.masks()));
    }

    #[test]
    fn a_white_and_a_copy_are_on_the_scale_of_what_the_photo_starts_from() {
        let lamp = Image { width: 40, height: 30, pixels: [240, 170, 70, 255].repeat(40 * 30) };
        let room = Darkroom::new(lamp);
        let picked = |has_light: bool| {
            let mut editor = Editor::new((40, 30), None, false);
            if has_light {
                editor.start_from_light();
            }
            let result = editor.pick_white(&room, [20.0, 15.0]);
            (result, editor)
        };
        let (found, lit) = picked(true);
        assert_eq!((found, raw(&lit)), (Some(Ok(())), Some(json!(1))));
        assert_eq!(picked(false).0, Some(Err(Unpicked::TooColourful)), "further than a picture goes");
        let acting = lit.base().acting(lit.adjustments()).temperature;
        assert!(acting < -MAX_AMOUNT, "{acting}");

        let copied = lit.copy_colour().expect("light and colour");
        let mut editor = Editor::new(SIZE, None, false);
        editor.start_from_light();
        editor.paste_colour(&copied);
        assert_eq!(raw(&editor), Some(json!(1)));
        assert_eq!(editor.ground().base, Base::Light);
    }

    #[test]
    fn a_copy_from_the_light_does_the_same_on_the_picture() {
        let edit = json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "raw": 1,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 }, "adjustments": { "temperature": 60.0 },
        });
        let lit = Settings::of(edit).expect("an edit");
        let copy = CopiedColour::of(Some(&lit)).expect("light and colour");
        let acting = Base::Light.acting(&lit.adjustments()).temperature;
        let laid = copy.laid_on(None, false).expect("an edit");
        assert_eq!((laid.adjustments().temperature, json!(laid).get("raw")), (acting, None));
        let mut editor = Editor::new(SIZE, None, false);
        editor.paste_colour(&copy);
        assert_eq!(editor.adjustments().temperature, acting);
        for (edit, has_light) in [(Some(&lit), false), (None, true)] {
            let there = copy.laid_on(edit, has_light).expect("an edit");
            assert_eq!((there.adjustments().temperature, &json!(there)["raw"]), (60.0, &json!(1)), "to the last digit");
        }
        assert_eq!(copy.alone(), Some(lit));
        let own = settings(&json!({ "adjustments": { "temperature": 20.0 } }));
        let over = copy.laid_on(Some(&own), true).expect("an edit");
        assert_eq!((over.base(), over.adjustments().temperature), (Base::Light, 60.0), "its own light goes");
        let masked = Settings::with_masks(
            None,
            &[Mask {
                adjustments: MaskAdjustments { temperature: 15.0, ..MaskAdjustments::default() },
                ..new_circle(&PhotoEdit::none(), SIZE)
            }],
        );
        let under = copy.laid_on(masked.as_ref(), true).expect("an edit");
        assert_eq!((under.base(), under.adjustments().temperature), (Base::Picture, acting), "its mask stays");
    }

    fn exposed_edit(adjustments: &Value, masks: &[Mask]) -> Option<Settings> {
        let edit = Settings::made(None, &PhotoEdit::none(), [adjustments.clone(), Value::Null]);
        Settings::with_masks(edit.as_ref(), masks)
    }

    fn process(editor: &Editor) -> Option<u8> {
        editor.adjustments().process
    }

    #[test]
    fn the_first_exposure_is_a_new_one_and_so_is_the_next_after_none_was_left() {
        for (editing, newest) in [(PROCESS_SINCE, Some(PROCESS)), (PROCESS_SINCE - 1, None)] {
            let mut editor = Editor::new(SIZE, None, false).drawn_by(editing);
            editor.set_amount(Setting::Contrast, 5.0);
            assert_eq!(process(&editor), None);
            editor.set_amount(Setting::Exposure, -1.0);
            assert_eq!(process(&editor), newest);
            editor.settle();
            editor.set_amount(Setting::Contrast, 6.0);
            editor.set_amount(Setting::Exposure, 0.0);
            assert_eq!(process(&editor), None, "there is none to tell of");
            editor.undo();
            assert_eq!((editor.amount(Setting::Exposure), process(&editor)), (-1.0, newest));
        }
    }

    #[test]
    fn an_exposure_from_before_stays_as_it_is_until_none_is_left() {
        let before = exposed_edit(&json!({ "exposure": 1.0 }), &[]);
        let mut editor = Editor::new(SIZE, before, false).drawn_by(PROCESS_SINCE);
        editor.turn(1);
        editor.set_amount(Setting::Contrast, 5.0);
        // A drag over 0 and beyond.
        for exposure in [0.5, 0.0, -0.5] {
            editor.set_amount(Setting::Exposure, exposure);
            assert_eq!(process(&editor), None, "{exposure}");
        }
        editor.add_mask(exposed(new_circle(&PhotoEdit::none(), SIZE), 1.0));
        assert_eq!(process(&editor), None);
        editor.remove_mask(0);
        editor.set_amount(Setting::Exposure, 0.0);
        editor.set_amount(Setting::Contrast, 6.0);
        editor.set_amount(Setting::Exposure, 0.5);
        assert_eq!(process(&editor), Some(PROCESS));
    }

    #[test]
    fn masks_and_what_is_laid_on_or_pasted_agree_on_how_exposure_changes_light() {
        let circle = new_circle(&PhotoEdit::none(), SIZE);
        let mut editor = Editor::new(SIZE, None, false).drawn_by(PROCESS_SINCE);
        editor.add_mask(circle.clone());
        assert_eq!(process(&editor), None);
        editor.change_mask(0, None, |mask| exposed(mask, 1.0));
        assert_eq!(process(&editor), Some(PROCESS), "the photo says it for its masks");
        assert!(editor.copy_colour().is_none(), "that alone is no light and colour");
        assert!(editor.result(None).0.is_some_and(|edit| edit.is_all_known(Subjects::Unknown)));

        let old = Adjustments { exposure: -1.0, ..Adjustments::default() };
        editor.lay(EditStyle::exactly(old.clone(), None, Adjustments::default()), 50.0);
        let style = editor.style().expect("a style");
        assert_eq!([process(&editor), style.own.process, style.fitted.process], [Some(PROCESS); 3]);
        editor.remove_mask(0);
        assert_eq!(process(&editor), Some(PROCESS));

        let copy = CopiedColour::of(exposed_edit(&json!({ "exposure": -1.0, "process": 2 }), &[]).as_ref());
        let copy = copy.expect("light and colour");
        for (word, kept) in [(json!({}), None), (json!({ "process": 2 }), Some(PROCESS))] {
            let masked = exposed_edit(&word, &[exposed(circle.clone(), 1.0)]);
            let mut editor = Editor::new(SIZE, masked.clone(), false).drawn_by(PROCESS_SINCE);
            editor.paste_colour(&copy);
            assert_eq!((editor.amount(Setting::Exposure), process(&editor)), (-1.0, kept));
            assert_eq!(editor.result(masked.as_ref()).0, copy.laid_on(masked.as_ref(), false));
        }
        assert_eq!(copy.laid_on(None, false).map(|edit| edit.adjustments().process), Some(Some(PROCESS)));
    }

    #[test]
    fn what_changed_elsewhere_agrees_with_what_is_done_here_on_how_exposure_changes_light() {
        let mask = exposed(new_circle(&PhotoEdit::none(), SIZE), 1.0);
        let light = |settings: Option<Settings>| settings.map(|edit| (edit.adjustments(), edit.masks()));
        let opened = || Editor::new(SIZE, exposed_edit(&json!({ "tint": 5.0 }), &[]), false).drawn_by(PROCESS_SINCE);

        let mut editor = opened();
        editor.add_mask(mask.clone());
        assert_eq!(process(&editor), Some(PROCESS));
        for (elsewhere, expected) in [
            (json!({ "tint": 9.0 }), json!({ "tint": 9.0, "process": 2 })),
            (json!({ "tint": 9.0, "exposure": 1.0 }), json!({ "tint": 9.0, "exposure": 1.0 })),
        ] {
            let result = editor.result(exposed_edit(&elsewhere, &[]).as_ref()).0;
            assert_eq!(light(result), light(exposed_edit(&expected, std::slice::from_ref(&mask))));
        }

        let mut editor = opened();
        editor.set_amount(Setting::Exposure, -1.0);
        let elsewhere = exposed_edit(&json!({}), std::slice::from_ref(&mask));
        let expected = exposed_edit(&json!({ "tint": 5.0, "exposure": -1.0 }), std::slice::from_ref(&mask));
        assert_eq!(light(editor.result(elsewhere.as_ref()).0), light(expected));
    }

    #[test]
    fn no_more_steps_are_told_than_the_server_takes() {
        let mut editor = Editor::new(SIZE, None, false);
        for _ in 0..500 {
            editor.turn(1);
            editor.mirror();
        }
        let (edit, steps) = editor.result(None);
        assert_eq!((steps.len(), &steps[MAX_STEPS - 1].edit), (MAX_STEPS, &edit));
        assert_eq!((spread(9, 1), spread(9, 3), spread(2, 2)), (vec![8], vec![0, 4, 8], vec![0, 1]));

        let long = settings(&json!({ "adjustments": { "later": "x".repeat(MAX_BYTES / 3) } }));
        let mut editor = Editor::new(SIZE, Some(long), false);
        for _ in 0..9 {
            editor.turn(1);
        }
        let (edit, steps) = editor.result(None);
        assert_eq!(steps.len(), 9, "nothing of it is left");
        assert!(edit.is_some());
        editor.set_amount(Setting::Tint, 1.0);
        let (edit, steps) = editor.result(None);
        assert_eq!((steps.len(), &steps[1].edit), (2, &edit), "too long for all of them");
    }
}
