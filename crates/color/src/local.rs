//! What a pixel becomes by what is around it: even light, dehazing, clarity and texture, all of them before the table.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use std::borrow::Cow;

use elea_protocol::{Adjustments, MAX_AMOUNT};

use crate::detail::{CLEARED, COARSE, DetailMap, Fine};
use crate::even::{LightMap, change};
use crate::grid::{between, dot, lights, luminance_of, mixed, sides, stops};
use crate::lut::Lut;
use crate::space::{Space, encode};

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

/// Which maps of a photo settings need beside their table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Needs {
    pub light: bool,
    pub detail: bool,
}

/// The maps of a photo that its settings need. What one is missing for is not drawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct Maps<'a> {
    pub light: Option<&'a LightMap>,
    pub detail: Option<&'a DetailMap>,
}

/// Changes the light of a photo by its maps and then looks its colours up in a table.
#[derive(Debug)]
pub struct LocalLight<'a> {
    lut: &'a Lut,
    even: Option<Even<'a>>,
    detail: Option<Detail<'a>>,
    /// Width and height of the photo.
    full: (usize, usize),
    luminance: [f32; 3],
    exposure: f32,
    /// The places in the table by the root of the light.
    places: Vec<f32>,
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
    texture: f32,
    clarity: f32,
    dehaze: f32,
}

impl Needs {
    #[must_use]
    pub fn of(adjustments: &Adjustments) -> Self {
        let Adjustments { even_light, texture, clarity, dehaze, .. } = *adjustments;
        Self { light: even_light != 0.0, detail: [texture, clarity, dehaze].into_iter().any(|amount| amount != 0.0) }
    }

    /// Whether they need none.
    #[must_use]
    pub fn nothing(self) -> bool {
        !self.light && !self.detail
    }
}

impl<'a> LocalLight<'a> {
    /// `lut` is the table of `adjustments` for `space`, and `maps` of a photo that is `full` pixels across and down.
    #[must_use]
    pub fn new(adjustments: &Adjustments, space: Space, lut: &'a Lut, maps: Maps<'a>, full: (u32, u32)) -> Self {
        let place = |root: usize| lut.place(encode((root as f64 / ROOTS as f64).powi(2)));
        let part = |amount: f64| (amount / MAX_AMOUNT) as f32;
        let (needs, full) = (Needs::of(adjustments), sides(full));
        Self {
            lut,
            even: maps.light.filter(|_| needs.light).map(|map| Even { map, amount: part(adjustments.even_light) }),
            detail: maps.detail.filter(|_| needs.detail).map(|map| Detail {
                map,
                luminance: luminance_of(space),
                fine: map.fine().fitting(full),
                texture: part(adjustments.texture),
                clarity: part(adjustments.clarity),
                dehaze: part(adjustments.dehaze),
            }),
            full,
            luminance: luminance_of(space),
            exposure: adjustments.exposure as f32,
            // One more than there are roots, to mix the last one with.
            places: (0..=ROOTS).chain([ROOTS]).map(place).collect(),
        }
    }

    /// Changes pixels of 8 bits per channel, red, green and blue in turn. `first` is the place of the first of them in
    /// the photo, counted row by row.
    pub fn apply_8(&self, pixels: &mut [u8], first: usize) {
        let lights = lights(u8::MAX.into());
        let read = |pixel: &[u8; 3]| pixel.map(|channel| lights[usize::from(channel)]);
        self.apply(pixels.as_chunks_mut::<3>().0, first, read, |color| color);
    }

    /// Changes pixels of 16 bits per channel in the byte order of this machine, as [`Lut::apply_16`] does.
    pub fn apply_16(&self, pixels: &mut [u8], first: usize) {
        let lights = lights(u16::MAX);
        let read = |[r0, r1, g0, g1, b0, b1]: &[u8; 6]| {
            [[*r0, *r1], [*g0, *g1], [*b0, *b1]].map(|bytes| lights[usize::from(u16::from_ne_bytes(bytes))])
        };
        self.apply(pixels.as_chunks_mut::<6>().0, first, read, |[red, green, blue]| {
            [red, red, green, green, blue, blue]
        });
    }

    fn apply<P>(
        &self,
        mut pixels: &mut [P],
        first: usize,
        read: impl Fn(&P) -> [f32; 3],
        write: impl Fn([u8; 3]) -> P,
    ) {
        let (width, height) = self.full;
        let (mut row, mut start) = (first / width, first % width);
        while !pixels.is_empty() {
            let (line, rest) = pixels.split_at_mut((width - start).min(pixels.len()));
            let even = self.even.as_ref().map(|even| (even.map.row(row, height), even.amount));
            let detail =
                self.detail.as_ref().map(|detail| (detail, detail.map.row(row, height), detail.fine.row(row, height)));
            for (column, pixel) in (start..).zip(line) {
                let mut light = read(pixel);
                let own = stops(dot(self.luminance, light));
                let mut more = 0.0;
                if let Some((detail, cells, fine)) = &detail {
                    let (cell, fine) = (at(cells, column, width), at(fine, column, width));
                    more = detail.stops(own, cell, fine);
                    light = detail.cleared(light, own, cell);
                }
                if let Some((cells, amount)) = &even {
                    // Exposure comes later, but what it makes bright is to count as that.
                    let [slope, offset, flat] = at(cells, column, width);
                    let area = slope * own + offset;
                    more += amount * change(area + self.exposure, own - area, 1.0 - flat);
                }
                *pixel = write(self.lut.fast(self.lit(light, more)));
            }
            (pixels, row, start) = (rest, row + 1, 0);
        }
    }

    /// The place in the table of a pixel with this light, once it has so many `stops` more.
    fn lit(&self, light: [f32; 3], stops: f32) -> [f32; 3] {
        let gain = stops.exp2();
        // White stays white, whatever the gain.
        let most = light[0].max(light[1]).max(light[2]) * self.exposure.exp2();
        let factor = gain / (1.0 + most.min(1.0) * (gain - 1.0));
        light.map(|channel| {
            let root = (channel * factor).min(1.0).sqrt() * ROOTS as f32;
            let (low, high) = (self.places[root as usize], self.places[root as usize + 1]);
            low + (high - low) * root.fract()
        })
    }
}

/// What the cells of a row have at a pixel of `width`.
fn at<const N: usize>(cells: &[[f32; N]], column: usize, width: usize) -> [f32; N] {
    let (left, right, part) = between(column, width, cells.len());
    mixed(cells[left], cells[right], part)
}

impl Detail<'_> {
    /// How many stops a pixel with the light `own` gets.
    fn stops(&self, own: f32, [slope, offset, ..]: [f32; 4], [texture, skin]: [f32; 2]) -> f32 {
        let off = own - (slope * own + offset);
        let clarity = self.clarity * CLARITY * off / (1.0 + (off / CLEAR).powi(2)).sqrt();
        let texture = self.texture * if self.texture > 0.0 { TEXTURE } else { SMOOTHED } * COARSE * texture;
        let spared = |amount: f32| if amount > 0.0 { 1.0 - SPARED * skin } else { 1.0 };
        let (_, lost) = self.map.haze();
        clarity * spared(self.clarity) + texture * spared(self.texture) + REPAID * lost * self.dehaze.max(0.0)
    }

    /// The light of a pixel without the haze, or with more.
    fn cleared(&self, light: [f32; 3], own: f32, [slope, offset, veil, rest]: [f32; 4]) -> [f32; 3] {
        let (air, _) = self.map.haze();
        if self.dehaze <= 0.0 {
            return mixed(light, air, HAZED * -self.dehaze);
        }
        let area = slope * own + offset;
        let part = CLEARED * self.dehaze * (veil * area + rest).clamp(0.0, 1.0);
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
