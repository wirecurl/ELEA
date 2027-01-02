//! What an editor shows of a photo while its light and colour change.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use elea_color::{
    Aim, Base, BrightnessMap, Coverage, DetailMap, LightMap, Lut, Maps, MaskLayer, MissingSubject, Needs, Patch,
    SkyTones, Space, Subject, SubjectMap, SubjectTones, TintMap, Unpicked,
};
use elea_detail::{Amounts, Detail};
use elea_protocol::{
    Adjustments, BrushStroke, MAX_AMOUNT, MAX_MASKS, MAX_SUBJECTS, Mask, MaskAdjustments, MaskPart, MaskShape,
    MaskSubject, PhotoEdit, TintRange,
};
use elea_retouch::{Area, Finder, Picture};
use image::imageops;

use crate::draw::{self, Light, Recipe};
use crate::improvements::{Improved, Improvement, Unsuited, starts_on_sky, starts_on_subject};
use crate::light::{Behind, Lighting, SensorLight};
use crate::masks::part_of;
use crate::raster::{Image, SizeMismatch, raster, shrunk};
use crate::recent::Recent;
use crate::refine::refine;
use crate::spots::{Retouching, retouch, retouch_again};

/// The longer side of what is drawn without a graphics card, so that a change stays quick.
const PLAIN_SIDE: u32 = 1_152;
/// About as many pixels are enough to count.
const COUNTED: u32 = 20_000;
/// The same to read how the colours of a subject are, on the web as well.
const READ: u32 = 40_000;
/// How many bars a histogram has.
const BINS: usize = 64;
/// How many shapes it is kept of where they are: enough for one of each mask, the parts of the one that is changed, and
/// some from before the last changes.
const SHAPES: usize = 2 * MAX_MASKS;
/// How many samples along each side the tables of a photo with masks have while something moves.
const QUICK: usize = 17;
/// How many maps of subjects are kept at hand: those of the masks of an edit, and as many for another state.
const SUBJECTS: usize = 2 * MAX_SUBJECTS;
/// The table of a photo and those of its masks.
const TABLES: usize = MAX_MASKS + 1;

/// Where the masks of a photo are.
#[derive(Debug)]
pub struct Coverages {
    full: (u32, u32),
    subject: Option<Arc<SubjectMap>>,
    /// Without what each does to the ones before it.
    shapes: Recent<MaskPart, Coverage>,
    /// Those of several parts together.
    combined: Recent<Mask, Coverage>,
}

impl Coverages {
    /// For a photo of `full` pixels across and down as its file is displayed. Its masks may be of the `subject`, which is
    /// that of one state of its pixels: for another map or after retouching it takes new ones.
    #[must_use]
    pub fn new(full: (u32, u32), subject: Option<Arc<SubjectMap>>) -> Self {
        Self { full, subject, shapes: Recent::new(SHAPES), combined: Recent::new(MAX_MASKS) }
    }

    /// How much of a mask is where, without its ranges.
    pub fn of(&self, mask: &Mask) -> Result<Arc<Coverage>, MissingSubject> {
        if mask.parts.is_empty() {
            return self.shape(mask.shape());
        }
        let place = Mask { brightness: None, color: None, adjustments: MaskAdjustments::default(), ..mask.clone() };
        self.combined.get(place, |mask| self.with_parts(&*self.shape(mask.shape())?, &mask.parts))
    }

    fn shape(&self, shape: MaskShape<'_>) -> Result<Arc<Coverage>, MissingSubject> {
        let alone = part_of(shape);
        self.shapes.get(alone, |_| Coverage::of(shape, self.full, self.subject.as_ref()))
    }

    fn with_parts(&self, shape: &Coverage, parts: &[MaskPart]) -> Result<Coverage, MissingSubject> {
        parts.iter().try_fold(shape.clone(), |all, part| Ok(all.with(&*self.shape(part.shape())?, part.subtracts)))
    }

    /// The same with a stroke of one of its shapes that is still being drawn.
    pub fn with_stroke(&self, mask: &Mask, shape: usize, stroke: &BrushStroke) -> Result<Coverage, MissingSubject> {
        let drawn = |shape: MaskShape<'_>| {
            Ok::<_, MissingSubject>(self.shape(shape)?.with_stroke(stroke, shape.inverted, self.full))
        };
        let own = self.shape(mask.shape())?;
        let Some(index) = shape.checked_sub(1) else { return self.with_parts(&drawn(mask.shape())?, &mask.parts) };
        let (before, rest) = mask.parts.split_at(index.min(mask.parts.len()));
        let below = self.with_parts(&own, before)?;
        let Some((part, above)) = rest.split_first() else { return Ok(below) };
        self.with_parts(&below.with(&drawn(part.shape())?, part.subtracts), above)
    }
}

/// The picture a photo is edited on, without its edit but for its retouching and what is done about noise and sharpness.
#[derive(Debug)]
pub struct Darkroom {
    known: Arc<Known>,
    light: Option<Arc<Behind>>,
    /// Without all that.
    file: Arc<Image>,
    retouching: Retouching,
    /// With that alone.
    healed: Arc<Image>,
    /// The same as it is shown, where that differs.
    shown: Arc<OnceLock<Image>>,
    amounts: Amounts,
    picture: Arc<Image>,
    small: OnceLock<Image>,
    tiny: OnceLock<Image>,
    map: OnceLock<LightMap>,
    detail: OnceLock<DetailMap>,
    brightness: OnceLock<BrightnessMap>,
    tints: OnceLock<TintMap>,
    /// Where the masks with a subject are, by the name of its map. They end at the edges of the picture.
    of_subjects: Recent<String, Coverages>,
}

/// What was found out about a photo, whatever its retouching.
#[derive(Debug)]
struct Known {
    space: Space,
    /// How many times as large as its file the picture is.
    scale: f64,
    /// Of the masks without a subject.
    coverages: Coverages,
    /// Where the server found subjects in the photo, by the names of their maps.
    subjects: RwLock<HashMap<String, Subject>>,
    /// Quick ones and fine ones, which a slider leaves alone.
    tables: [Recent<Adjustments, Lut>; 2],
    finder: OnceLock<Option<Finder>>,
}

/// Light and colour, ready to be drawn with: without masks on any photo, else on the one these are of.
#[derive(Debug, Clone)]
pub struct Development {
    adjustments: Adjustments,
    lighting: Lighting,
    lut: Arc<Lut>,
    /// What is changed in the light behind the photo.
    relight: Option<Arc<Lut>>,
    masks: Vec<MaskLayer>,
    needs: Needs,
    /// Whether the look of the light and colour is in it.
    pub complete: bool,
}

impl Darkroom {
    /// For a picture in sRGB as large as its file.
    #[must_use]
    pub fn new(picture: Image) -> Self {
        Self::scaled(picture, 1.0, Space::Srgb)
    }

    /// For a picture in `space` that is `scale` times as large as its file.
    #[must_use]
    pub fn scaled(picture: Image, scale: f64, space: Space) -> Self {
        let known = Known {
            space,
            scale,
            coverages: Coverages::new((picture.width, picture.height), None),
            subjects: RwLock::default(),
            tables: [Recent::new(TABLES), Recent::new(TABLES)],
            finder: OnceLock::new(),
        };
        let picture = Arc::new(picture);
        let amounts = Amounts::from(&Adjustments::default());
        let (known, file) = (Arc::new(known), Arc::clone(&picture));
        Self::with(known, None, file, Retouching::default(), (picture, Arc::default()), amounts)
    }

    /// The same photo with this light behind it, or none.
    #[must_use]
    pub fn lit(&self, light: Option<SensorLight>) -> Self {
        let light = light.map(|light| Arc::new(Behind::new(light, &self.retouching)));
        let healed = (Arc::clone(&self.healed), Arc::clone(&self.shown));
        let (known, file) = (Arc::clone(&self.known), Arc::clone(&self.file));
        Self::with(known, light, file, self.retouching.clone(), healed, self.amounts)
    }

    /// The light behind the photo, without its retouching.
    #[must_use]
    pub fn light(&self) -> Option<&SensorLight> {
        self.light.as_ref().map(|behind| behind.light())
    }

    /// The codes of the light behind the photo with the spots of that, a picture of all of it in any size.
    #[must_use]
    pub fn codes(&self) -> Option<&Image> {
        self.light.as_ref().map(|behind| behind.codes())
    }

    /// The same photo with this `retouching` in the place of what it has here.
    #[must_use]
    pub fn retouched(&self, retouching: &Retouching) -> Self {
        self.redone(retouching, self.amounts)
    }

    /// The same photo with this `retouching` and `amounts` in the place of what it has here. Only what differs is drawn.
    #[must_use]
    pub fn redone(&self, retouching: &Retouching, amounts: Amounts) -> Self {
        let healed = if *retouching == self.retouching {
            (Arc::clone(&self.healed), Arc::clone(&self.shown))
        } else if retouching.is_empty() {
            (Arc::clone(&self.file), Arc::default())
        } else {
            let mut healed = Arc::clone(&self.healed);
            retouch_again(&self.file, Arc::make_mut(&mut healed), &self.retouching, retouching);
            (healed, Arc::default())
        };
        let light = self.light.as_ref().map(|behind| {
            let is_same = retouching.spots == self.retouching.spots;
            if is_same { Arc::clone(behind) } else { Arc::new(behind.redone(retouching)) }
        });
        Self::with(self.known.clone(), light, Arc::clone(&self.file), retouching.clone(), healed, amounts)
    }

    /// For finding what spots are to show. The first call takes a while. None of a picture without all its pixels.
    #[must_use]
    pub fn finder(&self) -> Option<&Finder> {
        let Image { width, height, pixels } = &*self.file;
        let size = (*width, *height);
        let make = || Some(Finder::new(&Picture::of_bytes(size, 4, pixels)?, size));
        self.known.finder.get_or_init(make).as_ref()
    }

    fn with(
        known: Arc<Known>,
        light: Option<Arc<Behind>>,
        file: Arc<Image>,
        retouching: Retouching,
        (healed, shown): (Arc<Image>, Arc<OnceLock<Image>>),
        amounts: Amounts,
    ) -> Self {
        let picture = match Detail::new(&amounts, known.scale) {
            Some(detail) => {
                let mut picture = Image::clone(&healed);
                refine(&mut picture, &detail);
                Arc::new(picture)
            }
            None => Arc::clone(&healed),
        };
        Self {
            known,
            light,
            file,
            retouching,
            healed,
            shown,
            amounts,
            picture,
            small: OnceLock::new(),
            tiny: OnceLock::new(),
            map: OnceLock::new(),
            detail: OnceLock::new(),
            brightness: OnceLock::new(),
            tints: OnceLock::new(),
            of_subjects: Recent::new(SUBJECTS),
        }
    }

    /// Lets masks be of the subject that the server found in `map`. The rooms made of this one know it, too.
    pub fn learn_subject(&self, map: &str, subject: Subject) {
        self.known.subjects.write().unwrap_or_else(PoisonError::into_inner).insert(map.to_owned(), subject);
    }

    /// The same for all that another room of the same photo knows.
    pub fn learn_subjects_of(&self, other: &Self) {
        if !Arc::ptr_eq(&self.known, &other.known) {
            let theirs = other.known.subjects.read().unwrap_or_else(PoisonError::into_inner).clone();
            self.known.subjects.write().unwrap_or_else(PoisonError::into_inner).extend(theirs);
        }
    }

    /// Whether masks can be of the subject in `map`.
    #[must_use]
    pub fn knows_subject(&self, map: &str) -> bool {
        self.subject(map).is_some()
    }

    fn subject(&self, map: &str) -> Option<Subject> {
        self.known.subjects.read().unwrap_or_else(PoisonError::into_inner).get(map).cloned()
    }

    /// How strong each improvement of `subject` begins in the photo without its edit, or why it does not suit that; `None`
    /// when next to nothing of the subject is there, or nobody knows where.
    #[must_use]
    pub fn starts_on(&self, subject: &MaskSubject) -> Option<[(Improvement, Result<u8, Unsuited>); 3]> {
        let place = self.subject(&subject.map)?;
        let mut small = shrunk(&self.file, side_of(&self.file, READ));
        draw::show(&mut small, self.space());
        let colours = draw::colors(&small.pixels);
        let size = (small.width, small.height);
        match Improved::of(subject.kind) {
            Improved::Sky => SkyTones::new(&colours, size, &place).map(|sky| starts_on_sky(&sky)),
            Improved::Subject => SubjectTones::new(&colours, size, &place).map(|tones| starts_on_subject(&tones)),
        }
    }

    /// Gives `find` what knows where a mask is.
    fn covering<T>(
        &self,
        mask: &Mask,
        find: impl FnOnce(&Coverages) -> Result<T, MissingSubject>,
    ) -> Result<T, MissingSubject> {
        let Some(subject) = mask.subject() else { return find(&self.known.coverages) };
        let coverages = self.of_subjects.get(subject.map.clone(), |map| {
            let map = draw::subject_map(&self.picture, &self.subject(map).ok_or(MissingSubject)?);
            Ok(Coverages::new((self.picture.width, self.picture.height), Some(Arc::new(map))))
        })?;
        find(&coverages)
    }

    /// The space of the numbers of [`picture`](Self::picture) and of [`file`](Self::file). Whatever is drawn here is in
    /// sRGB.
    #[must_use]
    pub fn space(&self) -> Space {
        self.known.space
    }

    #[must_use]
    pub fn picture(&self) -> &Image {
        &self.picture
    }

    /// With its retouching, but with the noise and the sharpness of the file, in sRGB.
    #[must_use]
    pub fn healed(&self) -> &Image {
        if self.space() == Space::Srgb {
            return &self.healed;
        }
        self.shown.get_or_init(|| {
            let mut shown = Image::clone(&self.healed);
            draw::show(&mut shown, self.space());
            shown
        })
    }

    /// The temperature and the tint that make grey what lies at `place`, in parts of the longer side of the photo; `None`
    /// beside it. They are those of an edit that starts from `base`.
    #[must_use]
    pub fn white_at(&self, place: [f64; 2], base: Base) -> Option<Result<[f64; 2], Unpicked>> {
        Some(Patch::white(&self.patch_at(place)?, self.space(), base))
    }

    /// The range of colours around what lies at `place`, in parts of the longer side of the photo; `None` beside it.
    #[must_use]
    pub fn tint_at(&self, place: [f64; 2]) -> Option<Result<TintRange, Unpicked>> {
        Some(Patch::range(&self.patch_at(place)?, self.space()))
    }

    /// The colour ranges that change what lies at `place` with these `adjustments`; `None` where that is grey and beside
    /// the photo.
    #[must_use]
    pub fn aim_at(&self, place: [f64; 2], adjustments: &Adjustments) -> Option<Aim> {
        Patch::aim(&self.patch_at(place)?, self.space(), adjustments)
    }

    /// The pixels that count for a place, RGBA.
    fn patch_at(&self, place: [f64; 2]) -> Option<Vec<u8>> {
        let Image { width, height, pixels } = &*self.healed;
        let patch = Patch::around(place, (*width, *height))?;
        let [left, top, across, down] = [patch.left, patch.top, patch.width, patch.height].map(|side| side as usize);
        let rows = pixels.chunks_exact(*width as usize * 4).skip(top).take(down);
        Some(rows.flat_map(|row| &row[left * 4..(left + across) * 4]).copied().collect())
    }

    /// Without the retouching, too.
    #[must_use]
    pub fn file(&self) -> &Image {
        &self.file
    }

    #[must_use]
    pub fn retouching(&self) -> &Retouching {
        &self.retouching
    }

    #[must_use]
    pub fn amounts(&self) -> Amounts {
        self.amounts
    }

    /// What is where in the photo, for evening out its light. The first call takes a while.
    #[must_use]
    pub fn map(&self) -> &LightMap {
        self.map.get_or_init(|| draw::light_map(&self.picture, self.space()))
    }

    /// As [`map`](Self::map), for its texture, its clarity and its haze.
    #[must_use]
    pub fn detail(&self) -> &DetailMap {
        self.detail.get_or_init(|| draw::detail_map(&self.picture, self.space()))
    }

    /// As [`map`](Self::map), for the brightness ranges of its masks.
    #[must_use]
    pub fn brightness(&self) -> &BrightnessMap {
        self.brightness.get_or_init(|| draw::brightness_map(&self.picture, self.space()))
    }

    /// As [`map`](Self::map), for the colour ranges of its masks.
    #[must_use]
    pub fn tints(&self) -> &TintMap {
        self.tints.get_or_init(|| draw::tint_map(&self.picture, self.space()))
    }

    /// How what starts from `base` is drawn here, with tables of so many samples along each side.
    #[must_use]
    pub fn lighting(&self, base: Base, size: usize) -> Lighting {
        Lighting::new(base, self.light.as_ref().map(|behind| behind.sensor()), self.space(), size)
    }

    /// Light and colour with masks, which start from `base`, coarsely unless `fine` or known that way already. `make` makes
    /// a table of so many samples along each side for the space of the photo, or none when its look is not to be had. Only
    /// the tables of what changed are made.
    #[must_use]
    pub fn development(
        &self,
        base: Base,
        adjustments: &Adjustments,
        masks: &[Mask],
        fine: bool,
        make: impl Fn(&Adjustments, usize) -> Option<Lut>,
    ) -> Development {
        let masked = masks.iter().filter(|mask| !mask.adjustments.is_neutral());
        let all: Vec<_> =
            [adjustments.clone()].into_iter().chain(masked.map(|mask| mask.adjustments.on(adjustments))).collect();
        let lighting = self.lighting(base, if fine { Lut::SIZE } else { QUICK }).finest_if_known(&all);
        // All tables have as many samples, and so have all of what is changed in the light.
        let fine = fine || all.iter().all(|settings| self.known.tables[1].has(&lighting.left(settings)));
        let (tables, steps) = (&self.known.tables[usize::from(fine)], if fine { Lut::SIZE } else { QUICK });
        let lut = |adjustments: &Adjustments| {
            tables.get(adjustments.clone(), |adjustments| make(adjustments, steps).ok_or(())).ok()
        };
        Development::new(adjustments, lighting, lut).masked(masks, self, lut)
    }

    /// Where a mask is, as far as its ranges leave it, with a stroke of one of its shapes that is still being drawn.
    pub fn area(&self, mask: &Mask, stroke: Option<(usize, &BrushStroke)>) -> Result<Arc<Coverage>, MissingSubject> {
        let mut coverage = match stroke {
            Some((shape, stroke)) => {
                Arc::new(self.covering(mask, |coverages| coverages.with_stroke(mask, shape, stroke))?)
            }
            None => self.covering(mask, |coverages| coverages.of(mask))?,
        };
        if let Some(range) = mask.brightness {
            coverage = Arc::new(coverage.within(range, self.brightness()));
        }
        if let Some(range) = mask.color {
            coverage = Arc::new(coverage.tinted(range, self.tints()));
        }
        Ok(coverage)
    }

    fn maps(&self, needs: Needs) -> Maps<'_> {
        Maps {
            light: needs.light.then(|| self.map()),
            detail: needs.detail.then(|| self.detail()),
            brightness: needs.brightness.then(|| self.brightness()),
            tints: needs.tints.then(|| self.tints()),
        }
    }

    /// The photo with light and colour but no vignette and no grain, no larger than is quick without a graphics card.
    #[must_use]
    pub fn drawn(&self, development: &Development) -> Image {
        self.developed(self.small().clone(), development)
    }

    /// The same with all its pixels.
    #[must_use]
    pub fn drawn_whole(&self, development: &Development) -> Image {
        self.developed(Image::clone(&self.picture), development)
    }

    pub(crate) fn small(&self) -> &Image {
        self.small.get_or_init(|| self.shrunk(PLAIN_SIDE))
    }

    /// Gives the pixels of a part of the whole photo in the size `full` the light and colour, and shows them in sRGB.
    pub(crate) fn develop_part(&self, pixels: &mut [u8], part: Area, full: (u32, u32), development: &Development) {
        let codes = self.under(development, full, part);
        let recipe = self.recipe(development, codes.as_deref());
        draw::develop_part(pixels, part.width() as usize, [part.left as usize, part.top as usize], full, recipe);
        draw::show_pixels(pixels, self.space());
    }

    /// How much of the photo is how bright in red, green and blue, from dark to bright as parts of the fullest bar. A
    /// vignette lies around the whole of it, and grain is left out.
    #[must_use]
    pub fn histogram(&self, development: &Development) -> [Vec<f32>; 3] {
        let tiny = || self.shrunk(side_of(&self.picture, COUNTED));
        let mut picture = self.developed(self.tiny.get_or_init(tiny).clone(), development);
        draw::vignette(&mut picture, &development.adjustments.vignette);
        let mut bins = [[0_u16; BINS]; 3];
        for pixel in picture.pixels.as_chunks::<4>().0 {
            for (bins, channel) in bins.iter_mut().zip(pixel) {
                let bin = &mut bins[usize::from(*channel) * BINS / 256];
                *bin = bin.saturating_add(1);
            }
        }
        // What is all black or all white would press everything else flat.
        let most = bins.iter().flat_map(|bins| &bins[1..BINS - 1]).max().copied().unwrap_or(0).max(1);
        bins.map(|bins| bins.iter().map(|count| (f32::from(*count) / f32::from(most)).min(1.0)).collect())
    }

    fn shrunk(&self, side: u32) -> Image {
        shrunk(&self.picture, side)
    }

    /// The photo with this `retouching`, shrunk so far that the shorter side of what `edit` shows of it is about `side`
    /// pixels long.
    pub(crate) fn for_squares(&self, edit: &PhotoEdit, retouching: &Retouching, side: u32) -> Image {
        let Image { width, height, .. } = *self.picture;
        let turned = if edit.quarter_turns.is_multiple_of(2) { (width, height) } else { (height, width) };
        let shown = edit.crop_of(turned.0, turned.1);
        let edge = u64::from(shown.width.min(shown.height).max(1));
        let long = u64::from(width.max(height));
        let side = u32::try_from((long * u64::from(side)).div_ceil(edge).min(long)).unwrap_or(u32::MAX);
        if *retouching == self.retouching {
            return self.shrunk(side);
        }
        let mut picture = shrunk(&self.file, side);
        retouch(&mut picture, retouching);
        picture
    }

    /// Gives a copy of the whole photo of any size the light and colour, and shows it in sRGB.
    fn developed(&self, mut picture: Image, development: &Development) -> Image {
        let full = (picture.width, picture.height);
        let codes = self.under(development, full, Area::whole(full));
        draw::develop(&mut picture, self.recipe(development, codes.as_deref()));
        draw::show(&mut picture, self.space());
        picture
    }

    /// The codes behind a part of the photo in the size `full`, for what is drawn from its light.
    fn under(&self, development: &Development, full: (u32, u32), part: Area) -> Option<Cow<'_, [u8]>> {
        Some(self.light.as_ref().filter(|_| development.is_lit())?.under(full, part))
    }

    fn recipe<'a>(&'a self, development: &'a Development, codes: Option<&'a [u8]>) -> Recipe<'a> {
        let Development { adjustments, lut, relight, masks, needs, .. } = development;
        let light = codes.map(|codes| Light { relight: relight.as_deref(), codes });
        Recipe { adjustments, space: self.space(), lut, masks, maps: self.maps(*needs), light }
    }

    /// The middle of what `edit` shows of `picture`, which is all of the photo in any size, as a square of `side` pixels.
    pub(crate) fn square(
        &self,
        picture: Image,
        edit: &PhotoEdit,
        development: &Development,
        side: u32,
    ) -> Result<Image, SizeMismatch> {
        let mut shown = draw::cropped(self.developed(picture, development), edit)?;
        draw::finish(&mut shown, &development.adjustments);
        let shown = raster(shown)?;
        let edge = shown.width().min(shown.height());
        let (left, top) = ((shown.width() - edge) / 2, (shown.height() - edge) / 2);
        let square = imageops::crop_imm(&shown, left, top, edge, edge).to_image();
        Ok(imageops::thumbnail(&square, side, side).into())
    }
}

impl Development {
    /// `lut` makes the table of light and colour for the space of the photo, or none when their look is not to be had. Then
    /// all else is shown. `lighting` is that of the photo.
    ///
    /// # Panics
    /// When there is no table without a look either.
    #[must_use]
    pub fn new(adjustments: &Adjustments, lighting: Lighting, lut: impl Fn(&Adjustments) -> Option<Arc<Lut>>) -> Self {
        let left = lighting.left(adjustments);
        let relight = lighting.relight(adjustments);
        let of = |adjustments: Adjustments, lut, complete| {
            let needs = Needs::of(&adjustments, &[]);
            Self { adjustments, lighting, lut, relight, masks: Vec::new(), needs, complete }
        };
        if let Some(lut) = lut(&left) {
            return of(adjustments.clone(), lut, true);
        }
        let adjustments = Adjustments { look: None, ..adjustments.clone() };
        let lut = lut(&Adjustments { look: None, ..left }).expect("only a look can be missing");
        of(adjustments, lut, false)
    }

    /// With the masks of the photo of `room`. `lut` is the one of [`Self::new`].
    #[must_use]
    pub fn masked(self, masks: &[Mask], room: &Darkroom, lut: impl Fn(&Adjustments) -> Option<Arc<Lut>>) -> Self {
        let mut complete = self.complete;
        let mut layers = Vec::new();
        for mask in masks.iter().filter(|mask| !mask.adjustments.is_neutral()) {
            let settings = mask.adjustments.on(&self.adjustments);
            match lut(&self.lighting.left(&settings)).zip(room.covering(mask, |coverages| coverages.of(mask)).ok()) {
                Some((lut, coverage)) => {
                    let layer = MaskLayer::new(mask, &self.adjustments, lut, coverage);
                    layers.push(layer.relit(self.lighting.relight(&settings)));
                }
                // Its look was there a moment ago, and no editor opens without the map of its subject.
                None => complete = false,
            }
        }
        let needs = Needs::of(&self.adjustments, masks);
        Self { masks: layers, needs, complete, ..self }
    }

    #[must_use]
    pub fn lut(&self) -> &Lut {
        &self.lut
    }

    /// Whether it is drawn from the light behind the photo.
    #[must_use]
    pub const fn is_lit(&self) -> bool {
        self.lighting.is_lit()
    }

    /// What it changes in that, beside what its masks do.
    #[must_use]
    pub fn relight(&self) -> Option<&Lut> {
        self.relight.as_deref()
    }

    /// How far light is evened out, 0 to 1.
    #[must_use]
    pub fn even_light(&self) -> f64 {
        self.adjustments.even_light / MAX_AMOUNT
    }

    /// Texture, clarity and dehazing, -1 to 1.
    #[must_use]
    pub fn detail(&self) -> [f64; 3] {
        detail_of(&self.adjustments)
    }

    /// In stops.
    #[must_use]
    pub fn exposure(&self) -> f64 {
        self.adjustments.exposure
    }

    /// The masks that change something.
    #[must_use]
    pub fn masks(&self) -> &[MaskLayer] {
        &self.masks
    }

    /// What each of them adds to texture, clarity, dehazing and exposure, as [`Self::detail`] and [`Self::exposure`]
    /// have them.
    #[must_use]
    pub fn mask_amounts(&self) -> Vec<[f64; 4]> {
        let of = |adjustments: &Adjustments| {
            let [texture, clarity, dehaze] = detail_of(adjustments);
            [texture, clarity, dehaze, adjustments.exposure]
        };
        let own = of(&self.adjustments);
        let more = |mask: &MaskLayer| {
            let there = of(mask.adjustments());
            [0, 1, 2, 3].map(|index| there[index] - own[index])
        };
        self.masks.iter().map(more).collect()
    }

    /// What it takes beside the tables.
    #[must_use]
    pub fn needs(&self) -> Needs {
        self.needs
    }
}

fn detail_of(&Adjustments { texture, clarity, dehaze, .. }: &Adjustments) -> [f64; 3] {
    [texture, clarity, dehaze].map(|amount| amount / MAX_AMOUNT)
}

/// How long the longer side of a picture is when it is shrunk to about so many pixels.
fn side_of(picture: &Image, pixels: u32) -> u32 {
    let (long, short) = (picture.width.max(picture.height), picture.width.min(picture.height).max(1));
    let side = (u64::from(pixels) * u64::from(long) / u64::from(short)).isqrt();
    u32::try_from(side).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use elea_color::Relight;
    use elea_protocol::{
        BrightnessRange, CropArea, Look, MaskCircle, MaskGradient, RetouchSpot, SubjectKind, Vignette,
    };

    use super::*;
    use crate::draw::tests::{LitCase, LitCases};
    use crate::masks::{shape_at, with_shape};
    use crate::spots::tests::{spot, wall, with_spots};
    use crate::{Excerpt, Stage};

    const SPACE: Space = Space::Srgb;

    /// Dark on its left, bright on its right.
    fn room(width: u32, height: u32) -> Darkroom {
        let pixel = |x: u32| if x < width / 2 { [20, 24, 30, 255] } else { [200, 190, 180, 255] };
        Darkroom::new(Image { width, height, pixels: (0..width * height).flat_map(|at| pixel(at % width)).collect() })
    }

    fn table(adjustments: &Adjustments) -> Option<Arc<Lut>> {
        draw::lut(adjustments, None, SPACE, 33).map(Arc::new)
    }

    fn developed(adjustments: &Adjustments) -> Development {
        Development::new(adjustments, Lighting::default(), table)
    }

    fn developed_with(adjustments: &Adjustments, masks: &[Mask], room: &Darkroom) -> Development {
        let table = |adjustments: &Adjustments| draw::lut(adjustments, None, SPACE, Lut::SIZE).map(Arc::new);
        Development::new(adjustments, Lighting::default(), table).masked(masks, room, table)
    }

    fn exposed(mask: Mask, exposure: f64) -> Mask {
        Mask { adjustments: MaskAdjustments { exposure, ..mask.adjustments }, ..mask }
    }

    fn known_in(room: &Darkroom, kind: SubjectKind, cells: [u8; 2]) -> MaskSubject {
        let subject = MaskSubject { map: format!("{cells:?}"), kind };
        room.learn_subject(&subject.map, Subject::new((1, 2), cells.to_vec()).expect("a map"));
        subject
    }

    #[test]
    fn improvements_begin_as_the_photo_without_its_edit_has_it() {
        // Blue above, and green below.
        let (width, height) = (600, 400);
        let pixel = |at: u32| if at < width * height / 2 { [140, 175, 225, 255] } else { [60, 90, 40, 255] };
        let picture = Image { width, height, pixels: (0..width * height).flat_map(pixel).collect() };
        let room = Darkroom::new(picture.clone());
        let sky = known_in(&room, SubjectKind::Sky, [255, 0]);
        let starts = room.starts_on(&sky).expect("a sky");
        let expected = [
            (Improvement::Bluer, Ok(60)),
            (Improvement::Dramatic, Err(Unsuited::NoClouds)),
            (Improvement::Evening, Err(Unsuited::OnlyBlue)),
        ];
        assert_eq!(starts, expected);

        let below = known_in(&room, SubjectKind::Everyone, [0, 255]);
        let improvements = room.starts_on(&below).expect("somebody").map(|(improvement, _)| improvement);
        assert_eq!(improvements, Improved::Subject.improvements());

        let meadow = (1..=9).map(|place| spot([f64::from(place) / 10.0, 0.15], 0.05, [0.0, 0.35]));
        let meadow: Vec<_> = meadow.map(|spot| RetouchSpot { copies: true, ..spot }).collect();
        let retouched = room.retouched(&with_spots(&meadow));
        assert_ne!(retouched.healed.pixels, room.healed.pixels);
        assert_eq!(retouched.starts_on(&sky), Some(starts), "its spots are no part of that");
        let wide = Darkroom::scaled(picture, 1.0, Space::DisplayP3);
        let bluer = wide.starts_on(&known_in(&wide, SubjectKind::Sky, [255, 0])).expect("a sky")[0];
        assert_eq!(bluer, (Improvement::Bluer, Ok(55)), "the same numbers are of more colour there");

        assert_eq!(room.starts_on(&known_in(&room, SubjectKind::Sky, [0, 0])), None, "nothing of it is there");
        assert_eq!(room.starts_on(&MaskSubject { map: "elsewhere".to_owned(), ..sky }), None);
    }

    /// The left of a photo, which it makes darker.
    fn left(to: f64) -> Mask {
        Mask {
            gradient: Some(MaskGradient { from: [to - 0.1, 0.0], to: [to, 0.0] }),
            adjustments: MaskAdjustments { exposure: -2.0, clarity: 20.0, ..MaskAdjustments::default() },
            ..Mask::default()
        }
    }

    #[test]
    fn a_small_picture_is_drawn_as_the_whole_one_would_be() {
        let room = room(2400, 40);
        let even = Adjustments { even_light: 80.0, exposure: 0.5, ..Adjustments::default() };
        let development = developed(&even);
        assert_eq!((development.even_light(), development.exposure()), (0.8, 0.5));
        let detail = Adjustments { texture: 10.0, clarity: -20.0, dehaze: 100.0, ..Adjustments::default() };
        assert_eq!(developed(&detail).detail(), [0.1, -0.2, 1.0]);
        let small = room.drawn(&development);
        assert_eq!((small.width, small.height), (1152, 19));
        let mut whole = room.picture().clone();
        let maps = draw::OwnMaps::of(&whole, Needs::of(&even, &[]), SPACE);
        draw::develop(&mut whole, Recipe { maps: maps.maps(), ..room.recipe(&development, None) });
        for part in [1, 3, 5, 7] {
            let at = |picture: &Image| {
                let place = usize::try_from((picture.height / 2 * picture.width + picture.width * part / 8) * 4);
                picture.pixels[place.expect("a place")..][..4].to_vec()
            };
            let (small, whole) = (at(&small), at(&whole));
            assert!(small.iter().zip(&whole).all(|(one, other)| one.abs_diff(*other) < 3), "{small:?} {whole:?}");
        }
        assert_ne!(room.drawn(&developed(&Adjustments::default())), small, "each time from the photo itself");
    }

    #[test]
    fn noise_and_sharpness_follow_the_spots_in_the_measure_of_the_file() {
        let picture = wall((400, 200), &[[100, 60], [300, 100]]);
        let amounts = Amounts { sharpness: 80.0, radius: 2.0, protection: 0.0, noise: 40.0, color_noise: 40.0 };
        let none = Amounts::from(&Adjustments::default());
        let spots = with_spots(&[spot([0.25, 0.3], 0.03, [0.1, 0.1])]);
        let file = Darkroom::scaled(picture.clone(), 0.5, SPACE);
        assert_eq!((file.picture(), file.amounts()), (&picture, none));

        let both = file.redone(&spots, amounts);
        let mut healed = picture.clone();
        retouch(&mut healed, &spots);
        let mut refined = healed.clone();
        refine(&mut refined, &Detail::new(&amounts, 0.5).expect("something to do"));
        assert_ne!(refined, healed);
        assert_eq!((both.file(), both.healed(), both.picture()), (&picture, &healed, &refined));
        assert_ne!(
            Darkroom::new(picture.clone()).redone(&spots, amounts).picture(),
            &refined,
            "less in a smaller copy"
        );

        assert_eq!(file.redone(&with_spots(&[]), amounts).retouched(&spots).picture(), &refined, "one after the other");
        assert_eq!(both.retouched(&with_spots(&[])).picture(), file.redone(&with_spots(&[]), amounts).picture());
        assert_eq!(both.redone(&spots, none).picture(), &healed, "from the file each time");
        assert_eq!(both.redone(&with_spots(&[]), none).picture(), &picture);
    }

    #[test]
    fn whatever_shows_of_a_photo_in_display_p3_is_in_srgb() {
        let (flame, grey) = ([250, 90, 20, 255], [128, 128, 128, 255]);
        let (width, height) = (400, 200);
        let halves = |left: [u8; 4]| Image {
            width,
            height,
            pixels: (0..width * height).flat_map(|at| if at % width < width / 2 { left } else { grey }).collect(),
        };
        let mut shown_flame = flame;
        Space::DisplayP3.show_8(&mut shown_flame, 4);
        assert_ne!(shown_flame, flame);
        let (wide, shown) = (halves(flame), halves(shown_flame));
        let room = Darkroom::scaled(wide.clone(), 1.0, Space::DisplayP3);
        assert_eq!((room.picture(), room.file(), room.healed()), (&wide, &wide, &shown));
        assert_eq!(Darkroom::new(wide.clone()).healed(), &wide, "one in sRGB stays as it is");

        // The table of no changes is off by a step here and there.
        let table = |adjustments: &Adjustments| draw::lut(adjustments, None, Space::DisplayP3, 33).map(Arc::new);
        let plain = Development::new(&Adjustments::default(), Lighting::default(), table);
        let near = |one: &Image, other: &Image| {
            (one.width, one.height) == (other.width, other.height)
                && one.pixels.iter().zip(&other.pixels).all(|(one, other)| one.abs_diff(*other) < 3)
        };
        assert!(near(&room.drawn(&plain), &shown));
        let square = room.square(room.picture().clone(), &PhotoEdit::none(), &plain, 200).expect("a square");
        let middle = Darkroom::new(shown.clone());
        let expected = middle.square(shown.clone(), &PhotoEdit::none(), &developed(&Adjustments::default()), 200);
        assert!(near(&square, &expected.expect("a square")));
        let fullest = |bins: &[Vec<f32>; 3]| bins.each_ref().map(|bins| bins.iter().rposition(|bin| *bin > 0.9));
        assert_eq!(fullest(&room.histogram(&plain)), fullest(&middle.histogram(&developed(&Adjustments::default()))));
        let part = Area { left: 150, top: 50, right: 250, bottom: 100 };
        let excerpt =
            Excerpt::new(&wide.pixels, (width, height), &with_spots(&[]), part, Space::DisplayP3).expect("a part");
        let cut = imageops::crop_imm(&raster(shown).expect("whole"), 150, 50, 100, 50).to_image().into();
        assert_eq!(excerpt.plain(), cut);
        assert!(near(&room.close_up(&excerpt, &room.amounts(), &plain), &cut));

        // Spots show in the same way, and stay while the sharpness changes.
        let copy = elea_protocol::RetouchSpot { copies: true, ..spot([0.25, 0.25], 0.05, [0.5, 0.0]) };
        let healed = room.retouched(&with_spots(&[copy]));
        assert_eq!(healed.healed().pixels[((100 * 400 + 100) * 4)..][..4], grey);
        let sharper = healed.redone(healed.retouching(), Amounts { sharpness: 50.0, ..healed.amounts() });
        assert!(std::ptr::eq(sharper.healed(), healed.healed()));
        assert_eq!(healed.retouched(&with_spots(&[])).healed(), room.healed());
    }

    #[test]
    fn a_histogram_counts_what_is_shown() {
        let room = room(1200, 800);
        let fullest = |histogram: &[f32]| (0..BINS).filter(|bin| histogram[*bin] > 0.9).collect::<Vec<_>>();
        let plain = room.histogram(&developed(&Adjustments::default()));
        assert_eq!(plain.each_ref().map(|channel| fullest(channel)), [vec![5, 50], vec![6, 47], vec![7, 45]]);
        assert!(plain.iter().all(|channel| channel.len() == BINS));
        let white = room.histogram(&developed(&Adjustments { exposure: 5.0, ..Adjustments::default() }));
        assert_eq!(fullest(&white[0]).last(), Some(&63), "what is cut off is as high as the rest at most");
        let vignette = Vignette { amount: -100.0, ..Vignette::default() };
        let framed = room.histogram(&developed(&Adjustments { vignette, ..Adjustments::default() }));
        let between = |histogram: &[Vec<f32>; 3]| histogram[0][30..40].iter().sum::<f32>();
        assert!(between(&framed) > between(&plain) + 0.5, "{} {}", between(&framed), between(&plain));
    }

    #[test]
    fn detail_is_that_of_the_whole_photo_and_a_vignette_lies_around_what_is_left_of_it() {
        let room = room(400, 200);
        let half = PhotoEdit { crop: CropArea { width: 0.5, ..CropArea::WHOLE }, ..PhotoEdit::none() };
        let square = |adjustments: Adjustments| {
            let square = room.square(room.picture().clone(), &half, &developed(&adjustments), 200).expect("a square");
            move |x: usize, y: usize| square.pixels.as_chunks::<4>().0[y * 200 + x]
        };
        // Bright enough to see it in the dark half.
        let clarity = |clarity: f64| square(Adjustments { clarity, exposure: 2.5, ..Adjustments::default() });
        let (soft, bright) = (clarity(-100.0), clarity(0.0));
        assert!(soft(199, 100)[0] > bright(199, 100)[0] + 3, "beside what the crop took away");
        assert!(soft(10, 100)[0].abs_diff(bright(10, 100)[0]) < 2);
        let plain = square(Adjustments::default());
        let vignette = Vignette { amount: 100.0, ..Vignette::default() };
        let framed = square(Adjustments { vignette, ..Adjustments::default() });
        assert_eq!(framed(100, 100), plain(100, 100));
        assert!([(0, 0), (199, 0), (0, 199), (199, 199)].iter().all(|(x, y)| framed(*x, *y)[0] > 100));
    }

    #[test]
    fn a_mask_changes_its_part_of_the_photo_alone() {
        let room = room(1200, 400);
        let plain = Adjustments { exposure: 0.5, ..Adjustments::default() };
        let masked = |mask: &Mask| developed(&plain).masked(std::slice::from_ref(mask), &room, table);
        let at = |picture: &Image, x: usize| {
            let row = usize::try_from(picture.width * (picture.height / 2)).expect("a place");
            picture.pixels.as_chunks::<4>().0[row + x][0]
        };
        let (before, after) = (room.drawn(&developed(&plain)), room.drawn(&masked(&left(0.8))));
        assert!(at(&after, 600) < at(&before, 600) - 40 && at(&after, 1100) == at(&before, 1100));
        assert_ne!(room.histogram(&masked(&left(0.8))), room.histogram(&developed(&plain)));

        let bright =
            Mask { brightness: Some(BrightnessRange { low: 60.0, high: 100.0, inverted: false }), ..left(0.8) };
        let sky = room.drawn(&masked(&bright));
        assert_eq!((at(&sky, 700), at(&sky, 100)), (at(&after, 700), at(&before, 100)));

        let none = Mask { adjustments: MaskAdjustments::default(), ..left(0.8) };
        assert_eq!(room.drawn(&masked(&none)), before);
    }

    #[test]
    fn where_a_mask_is_is_worked_out_again_only_when_that_changes() {
        let coverages = Coverages::new((120, 80), None);
        let first = coverages.of(&left(0.5)).expect("no subject");
        let brightness = Some(BrightnessRange { low: 60.0, high: 100.0, inverted: false });
        let changed = Mask { brightness, adjustments: MaskAdjustments::default(), ..left(0.5) };
        assert!(Arc::ptr_eq(&first, &coverages.of(&changed).expect("no subject")));
        let inverted = coverages.of(&Mask { inverted: true, ..left(0.5) }).expect("no subject");
        assert_ne!(first, inverted);
        // One that is used stays, whatever else is looked at.
        for step in 0..40 {
            assert_ne!(coverages.of(&left(0.6 + f64::from(step) / 100.0)).expect("no subject"), first);
            assert!(Arc::ptr_eq(&first, &coverages.of(&left(0.5)).expect("no subject")));
        }
        assert!(!Arc::ptr_eq(&inverted, &coverages.of(&Mask { inverted: true, ..left(0.5) }).expect("no subject")));
    }

    #[test]
    fn moving_a_part_leaves_what_is_known_of_the_others() {
        let coverages = Coverages::new((1200, 800), None);
        let drawn = |from: f64| MaskPart {
            strokes: vec![BrushStroke { radius: 0.05, softness: 50.0, erases: false, points: vec![[from, 0.3]] }],
            ..MaskPart::default()
        };
        let mask = |moved: f64| {
            let circle = Some(MaskCircle { centre: [moved, 0.3], radii: [0.2, 0.1], angle: 0.0, feather: 50.0 });
            let within = MaskPart { subtracts: true, inverted: true, circle, ..MaskPart::default() };
            Mask { parts: [vec![within], (0..6).map(|n| drawn(f64::from(n) / 10.0)).collect()].concat(), ..left(0.5) }
        };
        let _first = coverages.of(&mask(0.0)).expect("no subject");
        let known = || {
            [left(0.5).shape(), drawn(0.0).shape(), drawn(0.5).shape()].map(|shape| {
                let MaskShape { gradient, strokes, inverted, .. } = shape;
                let (gradient, strokes) = (gradient.copied(), strokes.to_vec());
                coverages.shapes.has(&MaskPart { gradient, strokes, inverted, ..MaskPart::default() })
            })
        };
        assert_eq!(known(), [true; 3]);
        for step in 0..40 {
            let mask = mask(f64::from(step) / 50.0);
            assert_eq!(
                *coverages.of(&mask).expect("no subject"),
                Coverage::new(&mask, (1200, 800), None).expect("no subject")
            );
            assert_eq!(known(), [true; 3]);
        }
    }

    #[test]
    fn a_stroke_that_is_drawn_shows_in_its_shape_beneath_the_ones_after_it() {
        let coverages = Coverages::new((1000, 500), None);
        let circle = Some(MaskCircle { centre: [0.8, 0.2], radii: [0.1, 0.1], angle: 0.0, feather: 0.0 });
        let taken = MaskPart { subtracts: true, circle, ..MaskPart::default() };
        let added = MaskPart { gradient: left(0.7).gradient, ..MaskPart::default() };
        let mask = Mask { parts: vec![taken, added], ..left(0.5) };
        let stroke = BrushStroke { radius: 0.05, softness: 0.0, erases: false, points: vec![[0.2, 0.2], [0.9, 0.2]] };
        for (shape, cells) in [[255, 255, 0, 0], [255, 163, 0, 0], [255, 255, 255, 0]].into_iter().enumerate() {
            let shown = coverages.with_stroke(&mask, shape, &stroke).expect("no subject");
            assert_eq!([100, 640, 890, 990].map(|x| shown.cells()[200 * 1000 + x]), cells, "{shape}");
            let mut alone = shape_at(&mask, shape).expect("a shape");
            alone.strokes.push(stroke.clone());
            let kept = coverages.of(&with_shape(mask.clone(), shape, alone)).expect("no subject");
            let off = shown.cells().iter().zip(kept.cells().iter()).map(|(one, other)| one.abs_diff(*other)).max();
            assert!(off <= Some(1), "{shape}: {off:?} steps, of which one is rounding");
        }
        assert!(
            coverages.with_stroke(&mask, 3, &stroke).expect("no subject") == *coverages.of(&mask).expect("no subject"),
            "there is no such shape"
        );
    }

    #[test]
    fn spots_take_the_place_of_the_ones_before_and_leave_what_was_found_out() {
        let dusty = Darkroom::new(wall((400, 200), &[[100, 60]]));
        let spots = with_spots(&[spot([0.25, 0.15], 0.03, [0.1, 0.1])]);
        let clean = dusty.retouched(&spots);
        assert_eq!((clean.retouching(), clean.file()), (&spots, dusty.picture()));
        assert_ne!(clean.picture(), dusty.picture());
        let elsewhere = clean.retouched(&with_spots(&[spot([0.75, 0.15], 0.03, [0.1, 0.1])]));
        let at = |room: &Darkroom| room.picture().pixels[(60 * 400 + 100) * 4];
        assert!(at(&dusty) == 10 && at(&clean) > 100 && at(&elsewhere) == 10, "each time from the file");
        assert_eq!(clean.retouched(&with_spots(&[])).picture(), dusty.picture());
        assert_ne!(clean.map(), dusty.map(), "light is evened out by what shows");

        let make = |adjustments: &Adjustments, steps| draw::lut(adjustments, None, SPACE, steps);
        let before = dusty.development(Base::Picture, &Adjustments::default(), &[left(0.5)], false, make);
        let after = clean.development(Base::Picture, &Adjustments::default(), &[left(0.5)], false, |_, _| None);
        assert!(after.complete, "the tables are there already");
        assert!(std::ptr::eq(before.lut(), after.lut()));
        assert!(Arc::ptr_eq(
            &dusty.known.coverages.of(&left(0.5)).expect("no subject"),
            &clean.known.coverages.of(&left(0.5)).expect("no subject")
        ));
    }

    #[test]
    fn a_square_of_a_state_has_the_spots_of_that() {
        let dusty = Darkroom::new(wall((400, 400), &[[200, 200]]));
        let spots = with_spots(&[spot([0.5, 0.5], 0.03, [0.1, 0.1])]);
        let retouched = Stage::original().with_retouching(spots.clone());
        let middle = |room: &Darkroom, stage: &Stage| {
            let tile = stage.tile(room, 100, table).expect("a square");
            tile.pixels[(50 * 100 + 50) * 4]
        };
        for room in [&dusty, &dusty.retouched(&spots)] {
            assert!(middle(room, &retouched) > 100 && middle(room, &Stage::original()) < 60);
        }
    }

    #[test]
    fn only_the_tables_of_what_changed_are_made() {
        let room = room(120, 80);
        let made = RefCell::new(Vec::new());
        let develop = |adjustments: &Adjustments, masks: &[Mask], fine: bool| {
            let development = room.development(Base::Picture, adjustments, masks, fine, |adjustments, steps| {
                made.borrow_mut().push(steps);
                draw::lut(adjustments, None, SPACE, steps)
            });
            (development, made.take())
        };
        let masks = [left(0.5), exposed(left(0.8), 1.0)];
        let plain = Adjustments::default();
        assert_eq!(develop(&plain, &masks, false).1, [QUICK; 3]);
        assert_eq!(develop(&plain, &[masks[0].clone(), exposed(masks[1].clone(), 2.0)], false).1, [QUICK]);
        assert_eq!(develop(&plain, &masks, false).1, [0; 0]);
        let (fine, tables) = develop(&plain, &masks, true);
        assert_eq!((tables, fine.masks().len()), (vec![Lut::SIZE; 3], 2));
        assert_eq!(develop(&plain, &masks, true).1, [0; 0]);
        let known = develop(&plain, &masks, false);
        assert_eq!((known.1, known.0.lut().size()), (vec![], Lut::SIZE), "no coarser than it was seen before");
        assert_eq!(room.drawn(&fine), room.drawn(&developed_with(&plain, &masks, &room)));
        assert_eq!(develop(&Adjustments { contrast: 5.0, ..plain }, &masks, false).1, [QUICK; 3], "all start from it");
    }

    #[test]
    fn an_area_ends_where_the_range_does_and_has_the_stroke_being_drawn() {
        let room = room(1024, 512);
        let at = |area: &Coverage, x: usize| area.cells()[area.size().0 * 100 + x];
        let all = room.area(&left(0.9), None).expect("no subject");
        assert_eq!((at(&all, 100), at(&all, 700), at(&all, 1000)), (255, 255, 0));
        let bright =
            Mask { brightness: Some(BrightnessRange { low: 60.0, high: 100.0, inverted: false }), ..left(0.9) };
        let area = room.area(&bright, None).expect("no subject");
        assert_eq!((at(&area, 100), at(&area, 700), at(&area, 1000)), (0, 255, 0));
        let stroke = BrushStroke { radius: 0.05, softness: 0.0, erases: false, points: vec![[0.976, 0.098]] };
        let area = room.area(&bright, Some((0, &stroke))).expect("no subject");
        assert_eq!((at(&area, 100), at(&area, 1000)), (0, 255));
    }

    #[test]
    fn a_range_of_colour_leaves_an_area_and_what_is_drawn_there() {
        // A red wall beside a green one, and grey below.
        let pixel = |at: u32| match (at % 400 < 200, at / 400 < 150) {
            (true, true) => [170, 60, 60, 255],
            (false, true) => [60, 130, 70, 255],
            (_, false) => [120, 120, 120, 255],
        };
        let room = Darkroom::new(Image { width: 400, height: 300, pixels: (0..400 * 300).flat_map(pixel).collect() });
        let picked = room.tint_at([0.1, 0.1]).expect("in the photo").expect("a colour");
        assert_eq!(room.tint_at([0.1, 0.8]), None);
        let mask = Mask { color: Some(picked), ..left(0.9) };
        let area = room.area(&mask, None).expect("no subject");
        let at = |x: usize, y: usize| area.cells()[y * 400 + x];
        assert_eq!([at(100, 70), at(300, 70), at(100, 250)], [255, 0, 0]);
        let plain = Adjustments::default();
        let [before, after] =
            [developed(&plain), developed(&plain).masked(&[mask], &room, table)].map(|light| room.drawn(&light));
        let changed =
            |x: usize, y: usize| before.pixels[(y * 400 + x) * 4..][..3] != after.pixels[(y * 400 + x) * 4..][..3];
        assert_eq!([changed(100, 70), changed(300, 70), changed(100, 250)], [true, false, false]);
    }

    #[test]
    fn a_mask_is_drawn_without_the_look_the_photo_cannot_have_either() {
        let look = Look { name: "Film".to_owned(), lut: Some("0".repeat(64)), strength: 100.0 };
        let missing = Adjustments { look: Some(look), exposure: 1.0, ..Adjustments::default() };
        let known = Adjustments { look: None, ..missing.clone() };
        let room = room(40, 40);
        let drawn = |adjustments: &Adjustments| {
            let development = developed(adjustments).masked(&[left(0.5)], &room, table);
            (room.drawn(&development), development.complete)
        };
        assert_eq!((drawn(&missing).0, drawn(&missing).1), (drawn(&known).0, false));
        assert!(drawn(&known).1);
        let gone = developed(&known).masked(&[left(0.5)], &room, |_| None);
        assert!(!gone.complete && room.drawn(&gone) == room.drawn(&developed(&known)));
    }

    #[test]
    fn without_its_look_all_else_is_shown() {
        let look = Look { name: "Film".to_owned(), lut: Some("0".repeat(64)), strength: 100.0 };
        let brighter = Adjustments { exposure: 1.0, ..Adjustments::default() };
        let missing = developed(&Adjustments { look: Some(look), ..brighter.clone() });
        assert!(!missing.complete && developed(&brighter).complete);
        let room = room(40, 40);
        assert_eq!(room.drawn(&missing), room.drawn(&developed(&brighter)));
    }

    /// The camera and the photo made up for `raw-cases.json`, with the light behind that.
    fn lit() -> (Darkroom, Vec<LitCase>) {
        let LitCases { rendering, picture, sensor, cases } = LitCases::read();
        (Darkroom::new(picture.picture()).lit(Some(SensorLight::new(sensor.picture(), rendering))), cases)
    }

    fn drawn_from(base: Base, room: &Darkroom, LitCase { adjustments, masks, .. }: &LitCase) -> Image {
        let make = |adjustments: &Adjustments, steps| draw::lut(adjustments, None, room.space(), steps);
        room.drawn(&room.development(base, adjustments, masks, true, make))
    }

    #[test]
    fn a_photo_is_drawn_from_the_light_behind_it_as_on_the_server() {
        let (room, cases) = lit();
        let picture = room.lit(None);
        for case in &cases {
            case.assert_is(&drawn_from(Base::Light, &room, case));
            let plain = drawn_from(Base::Picture, &picture, case);
            assert!(
                plain == drawn_from(Base::Picture, &room, case),
                "only what starts from it: {:?}",
                case.adjustments
            );
            assert!(plain != drawn_from(Base::Light, &room, case), "{:?}", case.adjustments);
        }
        let acting = LitCase { adjustments: Base::Light.acting(&cases[1].adjustments), ..cases[1].clone() };
        let near = drawn_from(Base::Light, &picture, &cases[1]);
        assert!(near == drawn_from(Base::Picture, &picture, &acting), "as close as the picture comes without it");
    }

    #[test]
    fn a_spot_heals_the_light_behind_a_photo_and_red_eyes_leave_it() {
        let lamp = |width: u32| wall((width, width / 2), &[[width / 4, width / 5]]);
        let light = SensorLight::new(lamp(200), LitCases::read().rendering);
        let room = Darkroom::new(lamp(400)).lit(Some(light));
        let codes = |room: &Darkroom| room.codes().expect("a light").clone();
        let spots = with_spots(&[spot([0.25, 0.2], 0.04, [0.1, 0.0])]);
        let mut healed = lamp(200);
        retouch(&mut healed, &spots);
        assert_ne!(healed, lamp(200));
        let clean = room.retouched(&spots);
        assert!(codes(&clean) == healed && codes(&room) == lamp(200));

        let eyes = vec![elea_protocol::RedEye { at: [0.5, 0.2], radius: 0.05, least: 0.5 }];
        let dark = clean.retouched(&Retouching { eyes, ..spots.clone() });
        assert_eq!(codes(&dark), healed);
        let sharper = dark.redone(dark.retouching(), Amounts { sharpness: 50.0, ..dark.amounts() });
        assert!(std::ptr::eq(sharper.codes().expect("a light"), dark.codes().expect("a light")), "nothing to draw");
        assert_eq!(codes(&sharper.retouched(&with_spots(&[]))), lamp(200), "each time from what there was");

        // Another picture of the photo gets the same light, whatever is healed first.
        let other = Darkroom::new(lamp(600)).lit(clean.light().cloned());
        assert_eq!(codes(&other), lamp(200));
        assert_eq!(codes(&other.retouched(&spots)), healed);
        assert_eq!(codes(&Darkroom::new(lamp(400)).retouched(&spots).lit(clean.light().cloned())), healed);
        assert!(clean.lit(None).codes().is_none() && clean.lit(None).picture() == clean.picture());
    }

    #[test]
    fn a_change_of_the_light_leaves_the_tables_of_the_picture() {
        let (room, _) = lit();
        let made = RefCell::new(Vec::new());
        let develop = |temperature: f64, fine: bool| {
            let photo = Adjustments { temperature, contrast: 10.0, ..Adjustments::default() };
            let development = room.development(Base::Light, &photo, &[left(0.5)], fine, |adjustments, steps| {
                made.borrow_mut().push(steps);
                draw::lut(adjustments, None, SPACE, steps)
            });
            let relit = [development.relight(), development.masks()[0].relight()];
            (relit.map(|relight| relight.map(Lut::size)), development.lut().size(), made.take())
        };
        let coarse = [Some(Relight::LEAST_SIZE); 2];
        let (finest, none) = ([Some(Lut::SIZE); 2], Vec::<usize>::new());
        assert_eq!(develop(10.0, false), (coarse, QUICK, vec![QUICK; 2]));
        assert_eq!(develop(20.0, false), (coarse, QUICK, none.clone()));
        assert_eq!(develop(20.0, true), (finest, Lut::SIZE, vec![Lut::SIZE; 2]));
        assert_eq!(develop(20.0, false), (finest, Lut::SIZE, none.clone()), "no coarser than it was seen before");
        assert_eq!(develop(30.0, false), (coarse, Lut::SIZE, none), "only what changed");
        let neutral = room.development(Base::Light, &Adjustments::default(), &[], false, |all, steps| {
            draw::lut(all, None, SPACE, steps)
        });
        assert!(neutral.is_lit() && neutral.relight().is_none());
    }

    const MAP: &str = "0a";

    /// A red wall with a green one from the middle on, the first of which is the subject.
    fn walls() -> Darkroom {
        let pixel = |x: u32| if x < 200 { [190, 60, 60, 255] } else { [40, 130, 60, 255] };
        let picture =
            Image { width: 400, height: 200, pixels: (0..400 * 200).flat_map(|at| pixel(at % 400)).collect() };
        let room = Darkroom::new(picture);
        let cells = (0..64 * 32).map(|cell| if cell % 64 < 32 { 255 } else { 0 }).collect();
        room.learn_subject(MAP, Subject::new((64, 32), cells).expect("a map"));
        room
    }

    fn of_subject(inverted: bool) -> Mask {
        let subject = Some(MaskSubject { map: MAP.to_owned(), kind: SubjectKind::Subject });
        exposed(Mask { subject, inverted, ..Mask::default() }, -3.0)
    }

    fn red_at(picture: &Image, x: usize, y: usize) -> u8 {
        picture.pixels[(y * picture.width as usize + x) * 4]
    }

    #[test]
    fn a_mask_of_the_subject_ends_at_its_edge_and_that_of_the_background_begins_there() {
        let room = walls();
        let plain = room.drawn(&developed(&Adjustments::default()));
        for inverted in [false, true] {
            let shown = room.drawn(&developed_with(&Adjustments::default(), &[of_subject(inverted)], &room));
            for x in [10, 194, 205, 390] {
                let (shown, plain) = (red_at(&shown, x, 100), red_at(&plain, x, 100));
                let is_dark = (x < 200) != inverted;
                assert!(
                    if is_dark { shown < plain / 3 * 2 } else { shown == plain },
                    "{inverted} {x}: {shown} of {plain}"
                );
            }
        }
        let circle = MaskCircle { centre: [0.25, 0.25], radii: [0.1, 0.1], angle: 0.0, feather: 0.0 };
        let taken = MaskPart { subtracts: true, circle: Some(circle), ..MaskPart::default() };
        let shown = room.drawn(&developed_with(
            &Adjustments::default(),
            &[Mask { parts: vec![taken], ..of_subject(false) }, left(0.1)],
            &room,
        ));
        assert!(red_at(&shown, 100, 100) == red_at(&plain, 100, 100) && red_at(&shown, 100, 10) < 90);
    }

    #[test]
    fn a_mask_of_the_subject_follows_every_change_of_the_retouching_and_its_undoing() {
        let room = walls();
        // Green comes over the edge, which is nowhere to be seen there any more.
        let copy = elea_protocol::RetouchSpot { copies: true, ..spot([0.45, 0.25], 0.05, [0.2, 0.0]) };
        let cells = |room: &Darkroom| room.area(&of_subject(false), None).expect("its map").cells().into_owned();
        let before = cells(&room);
        let covered = room.retouched(&with_spots(&[copy]));
        let after = cells(&covered);
        let at = |cells: &[u8], x: usize| cells[100 * 400 + x];
        assert!(at(&after, 198) + 20 < at(&before, 198), "{} {}", at(&after, 198), at(&before, 198));
        let anew = Darkroom::new(covered.picture().clone());
        anew.learn_subjects_of(&room);
        assert_eq!(after, cells(&anew));
        assert_eq!(before, cells(&covered.retouched(&with_spots(&[]))), "undone");
        assert_eq!(before, cells(&room));
        let sharper = room.redone(room.retouching(), Amounts { sharpness: 100.0, ..room.amounts() });
        let anew = Darkroom::new(sharper.picture().clone());
        anew.learn_subjects_of(&room);
        assert_eq!(cells(&sharper), cells(&anew));
        let stroke = BrushStroke { radius: 0.05, softness: 0.0, erases: true, points: vec![[0.1, 0.25]] };
        let drawn = covered.area(&of_subject(false), Some((0, &stroke))).expect("its map");
        assert!(at(&drawn.cells(), 40) == 0 && at(&drawn.cells(), 198) == at(&after, 198));
    }

    #[test]
    fn nothing_is_drawn_for_a_subject_whose_map_is_missing() {
        let room = walls();
        let unknown = Darkroom::new(room.file().clone());
        assert!(room.knows_subject(MAP) && !unknown.knows_subject(MAP));
        assert_eq!(unknown.area(&of_subject(false), None), Err(MissingSubject));
        let masks = [of_subject(false), left(0.5)];
        let development = developed_with(&Adjustments::default(), &masks, &unknown);
        assert_eq!((development.complete, development.masks().len()), (false, 1));
        unknown.learn_subjects_of(&room);
        let development = developed_with(&Adjustments::default(), &masks, &unknown);
        assert_eq!((development.complete, development.masks().len()), (true, 2));
        let sharper = room.redone(room.retouching(), Amounts { sharpness: 50.0, ..room.amounts() });
        assert!(sharper.knows_subject(MAP), "all rooms made of one know it");
    }
}
