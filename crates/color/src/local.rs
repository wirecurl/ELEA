//! What a pixel becomes by where it is: even light, dehazing, clarity and texture, all of them before the table, and the
//! tables of masks beside that of the photo.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use std::borrow::Cow;
use std::ptr;
use std::sync::Arc;

use elea_protocol::{Adjustments, MAX_AMOUNT, MAX_EXPOSURE, MAX_MASKS, Mask};

use crate::brightness::{BrightnessMap, Range};
use crate::detail::{CLEARED, COARSE, DetailMap, Fine};
use crate::even::{LightMap, change};
use crate::grid::{between, dot, lights, luminance_of, mixed, sides, stops};
use crate::lut::{Lut, byte};
use crate::mask::MaskLayer;
use crate::raw::changed;
use crate::space::{Space, encode};
use crate::subject::{self, SubjectMap};
use crate::tint::{TintMap, Tints, tint_of};

/// Steps of the table over the root of light, of which the eye tells far fewer.
const ROOTS: usize = 4096;
/// How much stronger differences within an area get at most, and how many stops of them count.
const CLARITY: f32 = 1.0;
const CLEAR: f32 = 1.4;
/// How much stronger texture gets, and how much of it goes.
const TEXTURE: f32 = 1.6;
const SMOOTHED: f32 = 0.85;
/// How much of what clarity and texture add stays away from skin.
const SPARED: f32 = 0.5;
/// How much of a channel haze can be, so that nothing drowns.
const DENSE: f32 = 0.85;
/// How softly dehazing ends at the brightness of the haze, as a part of that, and how much of the colour below it comes
/// out.
const EDGE: f32 = 0.15;
const TINTED: f32 = 0.6;
/// How much of the light that goes with the haze comes back.
const REPAID: f32 = 0.6;
/// How much haze can be added.
const HAZED: f32 = 0.3;

/// What settings need beside their table: maps of the photo, and those of the masks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "settings may need each of them without the others")]
pub struct Needs {
    pub light: bool,
    pub detail: bool,
    pub brightness: bool,
    pub tints: bool,
    pub subject: bool,
    pub masks: bool,
}

/// The maps of a photo that its settings need. What one is missing for is not drawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct Maps<'a> {
    pub light: Option<&'a LightMap>,
    pub detail: Option<&'a DetailMap>,
    pub brightness: Option<&'a BrightnessMap>,
    pub tints: Option<&'a TintMap>,
}

/// Changes the light of a photo by its maps and then looks its colours up in a table.
///
/// A mask has a table of its own, made with the settings of the photo and its own together. The photo moves from what
/// its table makes of a pixel towards what that of a mask does by as much of the mask as is there, and the ways of all
/// masks add up. So a mask over all of the photo does what the same settings of the photo do, and the order of masks does
/// not matter. What comes before the tables is done once, with the amounts of the photo and of the masks there.
#[derive(Debug)]
pub struct LocalLight<'a> {
    table: Table<'a>,
    amounts: Amounts,
    even: Option<Even<'a>>,
    detail: Option<Detail<'a>>,
    masks: Vec<Masked<'a>>,
    brightness: Option<&'a BrightnessMap>,
    tints: Option<&'a TintMap>,
    subjects: Vec<Found<'a>>,
    /// Width and height of the photo.
    full: (usize, usize),
    luminance: [f32; 3],
}

/// The settings that count before the table.
#[derive(Debug, Clone, Copy)]
struct Amounts {
    texture: f32,
    clarity: f32,
    dehaze: f32,
    exposure: f32,
}

#[derive(Debug)]
struct Table<'a> {
    lut: &'a Lut,
    exposure: f32,
    /// The places in the table by the root of the light.
    places: Vec<f32>,
    relight: Option<Relit<'a>>,
}

/// The table of what the light of the sensor changes in a picture, and the places in it of all codes.
#[derive(Debug)]
struct Relit<'a> {
    lut: &'a Lut,
    places: Vec<f32>,
}

#[derive(Debug)]
struct Masked<'a> {
    table: Table<'a>,
    layer: &'a MaskLayer,
    /// What the mask adds to the amounts of the photo.
    more: Amounts,
}

/// A subject that masks are of.
#[derive(Debug)]
struct Found<'a> {
    map: &'a SubjectMap,
    /// 1 for the masks that are of it, 0 for the others.
    masks: Parts,
}

#[derive(Debug)]
struct Even<'a> {
    map: &'a LightMap,
    amount: f32,
}

#[derive(Debug)]
struct Detail<'a> {
    map: &'a DetailMap,
    luminance: [f32; 3],
    fine: Cow<'a, Fine>,
}

impl Needs {
    #[must_use]
    pub fn of(adjustments: &Adjustments, masks: &[Mask]) -> Self {
        let masks: Vec<_> = masks.iter().filter(|mask| !mask.adjustments.is_neutral()).collect();
        let Adjustments { even_light, texture, clarity, dehaze, .. } = *adjustments;
        let more = masks.iter().map(|mask| mask.adjustments).flat_map(|more| [more.texture, more.clarity, more.dehaze]);
        Self {
            light: even_light != 0.0,
            detail: [texture, clarity, dehaze].into_iter().chain(more).any(|amount| amount != 0.0),
            brightness: masks.iter().any(|mask| mask.brightness.is_some()),
            tints: masks.iter().any(|mask| mask.color.is_some()),
            subject: masks.iter().any(|mask| mask.shapes().any(|shape| shape.subject.is_some())),
            masks: !masks.is_empty(),
        }
    }

    /// Whether they need none, so that each pixel is changed the same wherever it is.
    #[must_use]
    pub fn nothing(self) -> bool {
        !self.light && !self.detail && !self.masks
    }
}

impl Amounts {
    fn of(adjustments: &Adjustments) -> Self {
        let part = |amount: f64| (amount / MAX_AMOUNT) as f32;
        let Adjustments { texture, clarity, dehaze, exposure, .. } = *adjustments;
        Self { texture: part(texture), clarity: part(clarity), dehaze: part(dehaze), exposure: exposure as f32 }
    }

    /// These and what `more` returns for each number of two amounts.
    fn with(self, other: Self, more: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            texture: more(self.texture, other.texture),
            clarity: more(self.clarity, other.clarity),
            dehaze: more(self.dehaze, other.dehaze),
            exposure: more(self.exposure, other.exposure),
        }
    }

    /// Two masks may lead beyond the ends together.
    fn within_ends(self) -> Self {
        let Self { texture, clarity, dehaze, exposure } = self;
        let [texture, clarity, dehaze] = [texture, clarity, dehaze].map(|amount| amount.clamp(-1.0, 1.0));
        let most = MAX_EXPOSURE as f32;
        Self { texture, clarity, dehaze, exposure: exposure.clamp(-most, most) }
    }
}

impl<'a> Table<'a> {
    fn new(lut: &'a Lut, exposure: f32) -> Self {
        let place = |root: usize| lut.place(encode((root as f64 / ROOTS as f64).powi(2)));
        // One more than there are roots, to mix the last one with.
        Self { lut, exposure, places: (0..=ROOTS).chain([ROOTS]).map(place).collect(), relight: None }
    }

    /// Its settings are then without a darker exposure.
    fn relight(&mut self, lut: Option<&'a Lut>) {
        self.relight = lut.map(|lut| Relit { lut, places: lut.shapes(u16::MAX.into()) });
        self.exposure = self.exposure.max(0.0);
    }

    /// The linear light of the picture after what that of the sensor changes in it.
    fn changed(&self, light: [f32; 3], code: Option<[u16; 3]>) -> [f32; 3] {
        let (Some(relight), Some(code)) = (&self.relight, code) else { return light };
        let change = relight.lut.color(code.map(|channel| relight.places[usize::from(channel)]));
        std::array::from_fn(|channel| changed(light[channel], change[channel]))
    }

    /// The place in the table of a pixel with this light, once it has `gain` times as much.
    fn lit(&self, light: [f32; 3], gain: f32) -> [f32; 3] {
        // White stays white, whatever the gain.
        let most = light[0].max(light[1]).max(light[2]) * self.exposure.exp2();
        let factor = gain / (1.0 + most.min(1.0) * (gain - 1.0));
        self.place(light.map(|channel| root(channel * factor)))
    }

    fn place(&self, roots: [f32; 3]) -> [f32; 3] {
        roots.map(|root| {
            let (low, high) = (self.places[root as usize], self.places[root as usize + 1]);
            low + (high - low) * root.fract()
        })
    }
}

/// The root of light in steps of the table of places.
fn root(light: f32) -> f32 {
    light.min(1.0).sqrt() * ROOTS as f32
}

/// How much of each mask there is.
type Parts = [f32; MAX_MASKS];

/// How much of the masks there is in the cells of a row, with nothing of the subject and with all of it.
struct Covered {
    none: Vec<Parts>,
    all: Vec<Parts>,
}

impl Covered {
    /// That at a pixel of `width`, with so much of each of the `subjects`.
    fn at<'a>(&self, column: usize, width: usize, subjects: impl Iterator<Item = (f32, &'a Parts)>) -> Parts {
        let none = at(&self.none, column, width);
        let mut parts = none;
        let mut all = None;
        for (share, masks) in subjects {
            let all = all.get_or_insert_with(|| at(&self.all, column, width));
            for (index, part) in parts.iter_mut().enumerate() {
                *part += (all[index] - none[index]) * masks[index] * share;
            }
        }
        parts
    }
}

impl<'a> LocalLight<'a> {
    /// `lut` is the table of `adjustments` for `space`, `masks` are those of the photo, and `maps` are of a photo that is
    /// `full` pixels across and down.
    #[must_use]
    pub fn new(
        adjustments: &Adjustments,
        space: Space,
        lut: &'a Lut,
        masks: &'a [MaskLayer],
        maps: Maps<'a>,
        full: (u32, u32),
    ) -> Self {
        let (amounts, full) = (Amounts::of(adjustments), sides(full));
        let even = (adjustments.even_light / MAX_AMOUNT) as f32;
        let masks: Vec<_> = masks
            .iter()
            .filter(|layer| layer.range.is_none() || maps.brightness.is_some())
            .filter(|layer| layer.tints.is_none() || maps.tints.is_some())
            .take(MAX_MASKS)
            .map(|layer| {
                let together = Amounts::of(&layer.adjustments);
                let more = together.with(amounts, |together, photo| together - photo);
                Masked { table: Table::new(&layer.lut, together.exposure), layer, more }
            })
            .collect();
        let mut subjects: Vec<Found<'_>> = Vec::new();
        for (index, mask) in masks.iter().enumerate() {
            let Some(map) = mask.layer.coverage.subject() else { continue };
            let known = subjects.iter().position(|found| ptr::eq(found.map, Arc::as_ptr(map)));
            let known = known.unwrap_or_else(|| {
                subjects.push(Found { map, masks: Parts::default() });
                subjects.len() - 1
            });
            subjects[known].masks[index] = 1.0;
        }
        let detailed = |Amounts { texture, clarity, dehaze, .. }: Amounts| {
            [texture, clarity, dehaze].iter().any(|amount| *amount != 0.0)
        };
        let has_detail = detailed(amounts) || masks.iter().any(|mask| detailed(mask.more));
        Self {
            table: Table::new(lut, amounts.exposure),
            amounts,
            even: maps.light.filter(|_| even != 0.0).map(|map| Even { map, amount: even }),
            detail: maps.detail.filter(|_| has_detail).map(|map| Detail {
                map,
                luminance: luminance_of(space),
                fine: map.fine().fitting(full),
            }),
            brightness: maps.brightness.filter(|_| masks.iter().any(|mask| mask.layer.range.is_some())),
            tints: maps.tints.filter(|_| masks.iter().any(|mask| mask.layer.tints.is_some())),
            subjects,
            masks,
            full,
            luminance: luminance_of(space),
        }
    }

    /// For a photo whose sensor data is at hand. `relight` is the table of its settings, if they change what the light
    /// tells; `lut` and the masks were made knowing of the light.
    #[must_use]
    pub fn relit(mut self, relight: Option<&'a Lut>) -> Self {
        self.table.relight(relight);
        for mask in &mut self.masks {
            mask.table.relight(mask.layer.relight());
        }
        self
    }

    /// Changes pixels of 8 bits per channel, red, green and blue in turn. `first` is the place of the first of them in
    /// the photo, counted row by row.
    pub fn apply_8(&self, pixels: &mut [u8], first: usize) {
        self.relight_8(pixels, &[], first);
    }

    /// As [`apply_8`](Self::apply_8), with the coded light of each pixel.
    pub fn relight_8(&self, pixels: &mut [u8], codes: &[[u16; 3]], first: usize) {
        let lights = lights(u8::MAX.into());
        let read = |pixel: &[u8; 3]| pixel.map(|channel| lights[usize::from(channel)]);
        self.apply(pixels.as_chunks_mut::<3>().0, codes, first, read, |color| color);
    }

    /// Changes pixels of 16 bits per channel in the byte order of this machine, as [`Lut::apply_16`] does.
    pub fn apply_16(&self, pixels: &mut [u8], first: usize) {
        self.relight_16(pixels, &[], first);
    }

    /// As [`apply_16`](Self::apply_16), with the coded light of each pixel.
    pub fn relight_16(&self, pixels: &mut [u8], codes: &[[u16; 3]], first: usize) {
        let lights = lights(u16::MAX);
        let read = |[r0, r1, g0, g1, b0, b1]: &[u8; 6]| {
            [[*r0, *r1], [*g0, *g1], [*b0, *b1]].map(|bytes| lights[usize::from(u16::from_ne_bytes(bytes))])
        };
        self.apply(pixels.as_chunks_mut::<6>().0, codes, first, read, |[red, green, blue]| {
            [red, red, green, green, blue, blue]
        });
    }

    fn apply<P>(
        &self,
        mut pixels: &mut [P],
        codes: &[[u16; 3]],
        first: usize,
        read: impl Fn(&P) -> [f32; 3],
        write: impl Fn([u8; 3]) -> P,
    ) {
        let (width, height) = self.full;
        let (mut row, mut start) = (first / width, first % width);
        let mut codes = codes.iter().copied();
        while !pixels.is_empty() {
            let (line, rest) = pixels.split_at_mut((width - start).min(pixels.len()));
            let even = self.even.as_ref().map(|even| (even.map.row(row, height), even.amount));
            let detail =
                self.detail.as_ref().map(|detail| (detail, detail.map.row(row, height), detail.fine.row(row, height)));
            let covered = self.covered(row);
            let brightness = covered.as_ref().and(self.brightness).map(|map| map.row(row, height));
            let tints = covered.as_ref().and(self.tints).map(|map| map.row(row, height));
            let subjects: Vec<_> = (covered.iter().flat_map(|_| &self.subjects))
                .map(|found| (found.map.row(row, height), &found.masks))
                .collect();
            for (column, pixel) in (start..).zip(line) {
                let mut light = read(pixel);
                let code = codes.next();
                let luminance = dot(self.luminance, light);
                let parts = covered.as_ref().map(|cells| {
                    let brightness = brightness.as_ref().map(|cells| {
                        let [slope, offset] = at(cells, column, width);
                        slope * luminance.sqrt() + offset
                    });
                    let tint = tints.as_ref().map(|cells| tint_of(at(cells, column, width), light));
                    let subjects = (subjects.iter())
                        .map(|(cells, masks)| (subject::part_of(at(cells, column, width), light), *masks));
                    self.parts(cells.at(column, width, subjects), brightness, tint)
                });
                let amounts = parts.as_ref().map_or(self.amounts, |parts| self.amounts_at(parts));
                let own = stops(luminance);
                let mut more = 0.0;
                if let Some((detail, cells, fine)) = &detail {
                    let (cell, fine) = (at(cells, column, width), at(fine, column, width));
                    more = detail.stops(own, cell, fine, amounts);
                    light = detail.cleared(light, own, cell, amounts.dehaze);
                }
                if let Some((cells, amount)) = &even {
                    // Exposure comes later, but what it makes bright is to count as that.
                    let [slope, offset, flat] = at(cells, column, width);
                    let area = slope * own + offset;
                    more += amount * change(area + amounts.exposure, own - area, 1.0 - flat);
                }
                *pixel = write(match parts {
                    Some(parts) => self.masked(&parts, light, code, more),
                    None => self.table.lut.fast(self.table.lit(self.table.changed(light, code), more.exp2())),
                });
            }
            (pixels, row, start) = (rest, row + 1, 0);
        }
    }

    /// How much of the masks there is in the cells of a row, or `None` when that is nothing.
    fn covered(&self, row: usize) -> Option<Covered> {
        let mut covered = Covered { none: Vec::new(), all: Vec::new() };
        let mut covers = false;
        for (index, mask) in self.masks.iter().enumerate() {
            let cells = mask.layer.coverage.row(row, self.full.1);
            covered.none.resize(cells.len(), [0.0; MAX_MASKS]);
            covered.all.resize(cells.len(), [0.0; MAX_MASKS]);
            for ((none, all), part) in covered.none.iter_mut().zip(&mut covered.all).zip(cells) {
                [none[index], all[index]] = part;
                covers |= part.iter().any(|part| *part > 0.0);
            }
        }
        covers.then_some(covered)
    }

    /// What the brightness and the tint of the photo leave of the masks.
    fn parts(&self, mut parts: Parts, brightness: Option<f32>, tint: Option<[f32; 2]>) -> Parts {
        if let Some(brightness) = brightness {
            for (part, mask) in parts.iter_mut().zip(&self.masks) {
                *part *= mask.layer.range.map_or(1.0, |range: Range| range.leaves(brightness));
            }
        }
        if let Some(tint) = tint {
            for (part, mask) in parts.iter_mut().zip(&self.masks) {
                *part *= mask.layer.tints.map_or(1.0, |tints: Tints| tints.leaves(tint));
            }
        }
        parts
    }

    fn amounts_at(&self, parts: &Parts) -> Amounts {
        let amounts = parts.iter().zip(&self.masks).filter(|(part, _)| **part > 0.0);
        amounts
            .fold(self.amounts, |amounts, (part, mask)| amounts.with(mask.more, |amount, more| amount + part * more))
            .within_ends()
    }

    /// The colour of a pixel with so much of the masks, once it is `more` stops brighter.
    fn masked(&self, parts: &Parts, light: [f32; 3], code: Option<[u16; 3]>, more: f32) -> [u8; 3] {
        // Without a change the light is the same for all tables.
        let roots = (more == 0.0 && code.is_none()).then(|| light.map(root));
        let color = |table: &Table<'_>| {
            let lit = || table.lit(table.changed(light, code), more.exp2());
            table.lut.color(roots.map_or_else(lit, |roots| table.place(roots)))
        };
        let photo = color(&self.table);
        let mut result = photo;
        for (part, mask) in parts.iter().zip(&self.masks).filter(|(part, _)| **part > 0.0) {
            let whole = color(&mask.table);
            for channel in 0..3 {
                result[channel] += part * (whole[channel] - photo[channel]);
            }
        }
        result.map(byte)
    }
}

/// What the cells of a row have at a pixel of `width`.
pub fn at<const N: usize>(cells: &[[f32; N]], column: usize, width: usize) -> [f32; N] {
    let (left, right, part) = between(column, width, cells.len());
    mixed(cells[left], cells[right], part)
}

impl Detail<'_> {
    /// How many stops a pixel with the light `own` gets.
    fn stops(&self, own: f32, [slope, offset, ..]: [f32; 4], [texture, skin]: [f32; 2], amounts: Amounts) -> f32 {
        let off = own - (slope * own + offset);
        let clarity = amounts.clarity * CLARITY * off / (1.0 + (off / CLEAR).powi(2)).sqrt();
        let texture = amounts.texture * if amounts.texture > 0.0 { TEXTURE } else { SMOOTHED } * COARSE * texture;
        let spared = |amount: f32| if amount > 0.0 { 1.0 - SPARED * skin } else { 1.0 };
        let (_, lost) = self.map.haze();
        clarity * spared(amounts.clarity) + texture * spared(amounts.texture) + REPAID * lost * amounts.dehaze.max(0.0)
    }

    /// The light of a pixel without the haze, or with more.
    fn cleared(&self, light: [f32; 3], own: f32, [slope, offset, veil, rest]: [f32; 4], dehaze: f32) -> [f32; 3] {
        let (air, _) = self.map.haze();
        if dehaze <= 0.0 {
            return mixed(light, air, HAZED * -dehaze);
        }
        let area = slope * own + offset;
        let part = CLEARED * dehaze * (veil * area + rest).clamp(0.0, 1.0);
        let more = part / (1.0 - part);
        // What is as bright as the haze itself stays as it is, or the sky would burn out.
        let clear = |channel: f32, air: f32| {
            let below = (air - channel).max(0.0);
            let veil = more * below * below / (below + EDGE * air);
            channel - veil * channel / (channel.powi(4) + (veil / DENSE).powi(4) + 1e-12).sqrt().sqrt()
        };
        let whole = dot(self.luminance, light);
        let grey = clear(whole, dot(self.luminance, air)) / (whole + 1e-6);
        std::array::from_fn(|index| {
            let channel = light[index];
            channel * grey + (clear(channel, air[index]) - channel * grey) * TINTED
        })
    }
}
