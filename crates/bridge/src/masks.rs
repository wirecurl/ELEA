//! Masks of a photo in the editor. C++ names them by their places and points in pixels of the frame of the crop.

use std::sync::Arc;

use elea_library::masks::{self, GradientEnd, MaskGrip, MaskKind, MaskMap, MaskName, Radius};
use elea_library::stroke::{Brush, room_in};
use elea_library::{
    BrightnessRange, BrushStroke, Coverage, MAX_AMOUNT, MAX_MASKS, Mask, MaskHold, NEW_TOLERANCE, Setting, TintRange,
};

use crate::{Darkroom, Development, Editor, at, empty_image, ffi, of_index, picked, place};

/// How many masks share a picture: one in each of its channels.
const CHANNELS: usize = 4;

pub struct Stroke {
    /// Of the mask it belongs to.
    index: usize,
    brush: Brush,
    /// In parts of the longer side of the photo.
    radius: f64,
    map: MaskMap,
    path: Vec<[f64; 2]>,
    /// How many points it may have.
    room: usize,
}

#[derive(PartialEq)]
pub struct MaskArea {
    mask: Mask,
    stroke: Option<BrushStroke>,
}

impl From<MaskKind> for ffi::MaskKind {
    fn from(kind: MaskKind) -> Self {
        match kind {
            MaskKind::Gradient => Self::Gradient,
            MaskKind::Circle => Self::Circle,
            MaskKind::Brush => Self::Brush,
        }
    }
}

pub(crate) fn most_masks() -> usize {
    MAX_MASKS
}

pub(crate) const fn new_tolerance() -> f64 {
    NEW_TOLERANCE
}

pub(crate) fn number(name: &MaskName) -> u32 {
    u32::try_from(name.number).unwrap_or(u32::MAX)
}

fn spots(points: Vec<[f64; 2]>) -> Vec<ffi::Spot> {
    points.into_iter().map(|[x, y]| ffi::Spot { x, y }).collect()
}

fn brush_of(&ffi::Brush { size, softness, erases }: &ffi::Brush) -> Brush {
    Brush { size, softness: softness.clamp(0.0, MAX_AMOUNT), erases }
}

pub(crate) fn brush_radius(editor: &Editor, brush: &ffi::Brush, x: f64, y: f64, scaling: f64) -> f64 {
    let long = editor.0.mask_map().scale_at([x, y]) * scaling;
    brush_of(brush).radius_on(long) * long
}

impl Editor {
    fn mask(&self, index: u32) -> Option<&Mask> {
        self.0.masks().get(at(index))
    }

    pub(crate) fn masks(&self) -> Vec<ffi::MaskSummary> {
        let masks = self.0.masks();
        let summary = |(index, mask): (usize, &Mask)| {
            let name = masks::mask_name(masks, index)?;
            Some(ffi::MaskSummary {
                kind: name.kind.into(),
                number: number(&name),
                inverted: mask.inverted,
                low: mask.brightness.map_or(0.0, |range| range.low),
                high: mask.brightness.map_or(MAX_AMOUNT, |range| range.high),
                has_colour: mask.color.is_some(),
                colour: mask.color.map_or([0; 3], elea_library::swatch),
                tolerance: mask.color.map_or(0.0, |range| range.tolerance),
                angle: mask.circle.map_or(0.0, |circle| circle.angle),
            })
        };
        masks.iter().enumerate().filter_map(summary).collect()
    }

    pub(crate) fn add_mask(&mut self, kind: ffi::MaskKind) -> i32 {
        let geometry = self.0.geometry();
        let mask = match kind {
            ffi::MaskKind::Gradient => masks::new_gradient(&geometry, self.0.size()),
            ffi::MaskKind::Circle => masks::new_circle(&geometry, self.0.size()),
            // It begins with its first stroke.
            _ => return -1,
        };
        place(self.0.add_mask(mask))
    }

    pub(crate) fn duplicate_mask(&mut self, index: u32) -> i32 {
        let mask = self.mask(index).cloned();
        place(mask.and_then(|mask| self.0.add_mask(mask)))
    }

    pub(crate) fn remove_mask(&mut self, index: u32) {
        self.0.remove_mask(at(index));
    }

    pub(crate) fn invert_mask(&mut self, index: u32) {
        self.0.change_mask(at(index), None, masks::inverted);
    }

    pub(crate) fn mask_amount(&self, index: u32, setting: ffi::LightSetting) -> f64 {
        let Some(mask) = self.mask(index) else { return 0.0 };
        match setting {
            ffi::LightSetting::MaskFeather => mask.circle.map_or(0.0, |circle| circle.feather),
            _ => masks::mask_amount(mask, of_index(setting, 0)),
        }
    }

    pub(crate) fn set_mask_amount(&mut self, index: u32, setting: ffi::LightSetting, value: f64) {
        if setting == ffi::LightSetting::MaskFeather {
            self.0.change_mask(at(index), Some(MaskHold::Feather), |mask| masks::with_feather(mask, value));
            return;
        }
        let setting: Setting = of_index(setting, 0);
        self.0.change_mask(at(index), Some(MaskHold::Amount(setting)), |mask| {
            masks::with_mask_amount(mask, setting, value)
        });
    }

    pub(crate) fn set_mask_range(&mut self, index: u32, low: f64, high: f64) {
        self.0.change_mask(at(index), Some(MaskHold::Brightness), |mask| masks::with_brightness(mask, low, high));
    }

    pub(crate) fn invert_mask_range(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| {
            let brightness = mask.brightness.map(|range| BrightnessRange { inverted: !range.inverted, ..range });
            Mask { brightness, ..mask }
        });
    }

    pub(crate) fn invert_mask_colour(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| {
            let color = mask.color.map(|range| TintRange { inverted: !range.inverted, ..range });
            Mask { color, ..mask }
        });
    }

    pub(crate) fn pick_mask_colour(&mut self, room: &Darkroom, index: u32, x: f64, y: f64) -> ffi::Pick {
        picked(self.0.pick_tint(&room.0, at(index), [x, y]))
    }

    pub(crate) fn set_mask_tolerance(&mut self, index: u32, tolerance: f64) {
        self.0.change_mask(at(index), Some(MaskHold::Tolerance), |mask| masks::with_tolerance(mask, tolerance));
    }

    pub(crate) fn clear_mask_colour(&mut self, index: u32) {
        self.0.change_mask(at(index), None, |mask| Mask { color: None, ..mask });
    }

    pub(crate) fn mask_outline(&self, index: u32, reach: f64) -> ffi::MaskOutline {
        let outline = self.mask(index).map(|mask| masks::outline(mask, &self.0.mask_map(), reach)).unwrap_or_default();
        ffi::MaskOutline { grips: spots(outline.grips), lines: spots(outline.lines) }
    }

    pub(crate) fn mask_edge(&self, index: u32, x: f64, y: f64) -> ffi::Spot {
        let map = self.0.mask_map();
        let circle = self.mask(index).and_then(|mask| mask.circle);
        let [x, y] = circle.map_or([x, y], |circle| map.to_frame(masks::edge_towards(&circle, map.to_photo([x, y]))));
        ffi::Spot { x, y }
    }

    pub(crate) fn drag_mask(&mut self, index: u32, grip: ffi::MaskGrip, x: f64, y: f64) {
        let grip = match grip {
            ffi::MaskGrip::From => MaskGrip::End(GradientEnd::From),
            ffi::MaskGrip::To => MaskGrip::End(GradientEnd::To),
            ffi::MaskGrip::Width => MaskGrip::Side(Radius::Width),
            ffi::MaskGrip::Height => MaskGrip::Side(Radius::Height),
            ffi::MaskGrip::Edge => MaskGrip::Edge,
            ffi::MaskGrip::Turn => MaskGrip::Turn,
            _ => MaskGrip::Whole,
        };
        let point = self.0.mask_map().to_photo([x, y]);
        self.0.change_mask(at(index), Some(MaskHold::Shape), |mask| masks::dragged(mask, grip, point));
    }

    pub(crate) fn turn_mask(&mut self, index: u32, degrees: f64) {
        self.0.change_mask(at(index), Some(MaskHold::Shape), |mask| masks::turned_by(mask, degrees));
    }

    pub(crate) fn takes_stroke(&self, index: u32) -> bool {
        room_in(self.0.masks(), at(index)) > 0
    }

    pub(crate) fn begin_stroke(&self, index: u32, brush: &ffi::Brush, x: f64, y: f64, scaling: f64) -> Box<Stroke> {
        let map = self.0.mask_map();
        let index = at(index);
        let brush = brush_of(brush).on(self.0.masks().get(index).unwrap_or(&Mask::default()));
        let radius = brush.radius_on(map.scale_at([x, y]) * scaling);
        let path = vec![map.to_photo([x, y])];
        Box::new(Stroke { index, brush, radius, map, path, room: room_in(self.0.masks(), index) })
    }

    pub(crate) fn add_stroke(&mut self, stroke: &Stroke) -> i32 {
        let index = stroke.index.min(self.0.masks().len());
        let fits = stroke.drawn().is_some_and(|drawn| self.0.add_stroke(index, drawn));
        place(fits.then_some(index))
    }

    pub(crate) fn area(&self, index: u32) -> Box<MaskArea> {
        Box::new(MaskArea { mask: self.mask(index).cloned().unwrap_or_default(), stroke: None })
    }

    pub(crate) fn painted_area(&self, stroke: &Stroke) -> Box<MaskArea> {
        let mask = self.0.masks().get(stroke.index).cloned().unwrap_or_default();
        Box::new(MaskArea { mask, stroke: stroke.drawn() })
    }
}

impl Stroke {
    pub(crate) fn go_to(&mut self, x: f64, y: f64) {
        self.path.push(self.map.to_photo([x, y]));
    }

    pub(crate) fn radius_at(&self, x: f64, y: f64, scaling: f64) -> f64 {
        self.radius * self.map.scale_at([x, y]) * scaling
    }

    fn drawn(&self) -> Option<BrushStroke> {
        self.brush.stroke_along(&self.path, self.radius, self.room)
    }
}

impl MaskArea {
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        self == other
    }
}

/// A picture of as many cells as a coverage has.
#[expect(clippy::cast_possible_truncation, reason = "sides of a coverage, all small")]
fn cells((width, height): (usize, usize), pixels: Vec<u8>) -> ffi::Image {
    ffi::Image { width: width as u32, height: height as u32, pixels }
}

/// Of what a product of two channels is divided by.
const HALF: u32 = 255 * 255 / 2;

#[expect(clippy::cast_possible_truncation, reason = "channels of 8 bits, and the places in a table of them")]
impl Darkroom {
    pub(crate) fn area(&self, area: &MaskArea, color: [u8; 4]) -> ffi::Image {
        let area = self.0.area(&area.mask, area.stroke.as_ref());
        let [red, green, blue, alpha] = color.map(u32::from);
        let part = |cell: u8| {
            let alpha = alpha * u32::from(cell);
            let channel = |channel: u32| ((channel * alpha + HALF) / (255 * 255)) as u8;
            [channel(red), channel(green), channel(blue), ((alpha + 127) / 255) as u8]
        };
        let parts: [_; 256] = std::array::from_fn(|cell| part(cell as u8));
        cells(area.size(), area.cells().iter().flat_map(|cell| parts[usize::from(*cell)]).collect())
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics card counts in f32")]
impl Development {
    pub(crate) fn mask_amounts(&self) -> Vec<f32> {
        self.0.mask_amounts().into_iter().flatten().map(|amount| amount as f32).collect()
    }

    pub(crate) fn mask_ranges(&self) -> Vec<f32> {
        self.0.masks().iter().flat_map(elea_library::MaskLayer::range).collect()
    }

    pub(crate) fn mask_inversions(&self) -> Vec<f32> {
        self.0
            .masks()
            .iter()
            .flat_map(elea_library::MaskLayer::inverted_ranges)
            .map(|is| f32::from(u8::from(is)))
            .collect()
    }

    pub(crate) fn mask_tints(&self) -> Vec<f32> {
        self.0.masks().iter().flat_map(|mask| mask.tints().into_iter().flatten()).collect()
    }

    pub(crate) fn covers_as(&self, other: &Self) -> bool {
        let (ours, theirs) = (self.0.masks(), other.0.masks());
        let is_same = |(one, other): (&Arc<Coverage>, &Arc<Coverage>)| Arc::ptr_eq(one, other);
        ours.len() == theirs.len()
            && ours.iter().zip(theirs).all(|(one, other)| is_same((one.coverage(), other.coverage())))
    }

    pub(crate) fn coverage(&self) -> ffi::Image {
        let masks = self.0.masks();
        let Some(first) = masks.first() else { return empty_image() };
        let (width, height) = first.coverage().size();
        let count = width * height;
        let mut pixels = vec![0; count * CHANNELS * masks.len().div_ceil(CHANNELS)];
        for (index, layer) in masks.iter().enumerate() {
            let plane = &mut pixels[index / CHANNELS * count * CHANNELS..][..count * CHANNELS];
            for (pixel, cell) in plane.as_chunks_mut::<CHANNELS>().0.iter_mut().zip(layer.coverage().cells()) {
                pixel[index % CHANNELS] = *cell;
            }
        }
        cells((width, height * masks.len().div_ceil(CHANNELS)), pixels)
    }
}
