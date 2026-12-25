//! What a photo has where, for texture, clarity and dehazing: none of it depends on how far a slider is, so it is made
//! once for a photo and all three are drawn from it.
//!
//! As for the light of [`LightMap`](crate::LightMap), most of it is coefficients of guided filters, which are smooth
//! and follow the edges of the photo itself once they are applied to it. Texture alone needs a finer map, and is what
//! differs from its surroundings there but for edges. So nothing shines around a mountain against the sky.
//!
//! Haze is the pale light that is left in an area even where it is darkest.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and channels, all small and not negative"
)]

use std::borrow::Cow;

use crate::color::oklab;
use crate::grid::{
    Means, between, cells_of, dot, guided, light_of_8, light_of_16, luminance_of, mixed, row_of, sides, smooth,
    softened, stops,
};
use crate::space::{Matrix, Space, apply};

/// The longer side of the map of areas and of the finer one.
const SIDE: usize = 512;
const FINE_SIDE: usize = 2048;
/// How far the areas reach that clarity works within and that haze lies in, as parts of the longer side.
const CLARITY_AREA: usize = 40;
const HAZE_AREA: usize = 40;
/// How far around a place without a colour is seen whether it is skin, for large faces and for small ones.
const SKIN_AREAS: [usize; 2] = [16, 32];
/// Texture is finer than this part of the longer side.
const TEXTURE_AREA: usize = 400;
/// Differences below these, in stops squared, are no edges.
const CLARITY_DETAIL: f32 = 0.6;
const HAZE_DETAIL: f32 = 0.03;
const TEXTURE_DETAIL: f32 = 0.15;
/// The strongest texture, in stops.
pub const COARSE: f32 = 0.5;
/// How bright the light in haze is at least. That of a night is none.
const DAY: f32 = 0.35;
/// An area darker than this part of it has none, or all that is dark would become black.
const DARK: f32 = 0.35;
/// How much of the haze goes at most.
pub const CLEARED: f32 = 0.8;

/// What a photo has where, for [`LocalLight`](crate::LocalLight).
#[derive(Debug, Clone, PartialEq)]
pub struct DetailMap {
    size: (usize, usize),
    /// Of the area around each cell: its light is that of the pixel times the first plus the second, and its haze is
    /// that light times the third plus the fourth, 0 to 1.
    cells: Vec<[f32; 4]>,
    fine: Fine,
    /// The light in the haze.
    air: [f32; 3],
    /// How many stops the photo gets darker without its haze.
    lost: f32,
}

/// The finer map: 255 steps of texture around 128, and how much of an area is skin.
#[derive(Debug, Clone, PartialEq)]
pub struct Fine {
    pub size: (usize, usize),
    pub cells: Vec<[u8; 2]>,
}

/// Collects the pixels of a photo, row by row in pieces of any length, for its [`DetailMap`].
#[derive(Debug)]
pub struct DetailSurvey {
    space: Space,
    luminance: [f32; 3],
    colors: Means<3>,
    lights: Means<1>,
}

impl DetailSurvey {
    /// For a photo of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32), space: Space) -> Self {
        let full = sides(full);
        Self {
            space,
            luminance: luminance_of(space),
            colors: Means::new(full, cells_of(full, SIDE)),
            lights: Means::new(full, cells_of(full, FINE_SIDE)),
        }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        light_of_8(pixels).for_each(|light| self.add(light));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        light_of_16(pixels).for_each(|light| self.add(light));
    }

    fn add(&mut self, light: [f32; 3]) {
        self.colors.add(light);
        self.lights.add([dot(self.luminance, light)]);
    }

    /// The map, once all pixels were added.
    #[must_use]
    pub fn map(self) -> DetailMap {
        let (size, fine) = (self.colors.size(), self.lights.size());
        let colors = self.colors.done();
        let lights: Vec<f32> = colors.iter().map(|color| dot(self.luminance, *color)).collect();
        let levels: Vec<f32> = lights.iter().map(|light| stops(*light)).collect();
        let long = size.0.max(size.1);

        let (slopes, offsets) = guided(&levels, &levels, size.0, (long / CLARITY_AREA).max(1), CLARITY_DETAIL);
        let tints = tints(&colors, self.space);
        let haze = Haze::new(&colors, &lights, &tints, size, self.luminance);
        let radius = (long / 16).max(1);
        let (veils, rests) = guided(&levels, &haze.parts, size.0, radius, HAZE_DETAIL);
        let cells = slopes.into_iter().zip(offsets).zip(veils.into_iter().zip(rests));
        let cells = cells.map(|((slope, offset), (veil, rest))| [slope, offset, veil, rest]).collect();

        let light: Vec<f32> = self.lights.done().into_iter().map(|[light]| stops(light)).collect();
        let skin = skin(&tints, size);
        DetailMap { size, cells, fine: Fine::new(&light, fine, &skin, size), air: haze.air, lost: haze.lost }
    }
}

/// How far each cell is from grey towards red and towards yellow, over its lightness: the same for a bright and a dark
/// thing of one colour.
fn tints(colors: &[[f32; 3]], space: Space) -> Vec<[f32; 2]> {
    let to_working: Matrix = space.to_working();
    let tint = |color: &[f32; 3]| {
        let [lightness, a, b] = oklab(apply(&to_working, color.map(f64::from)));
        [a, b].map(|axis| (axis / lightness.max(0.02)) as f32)
    };
    colors.iter().map(tint).collect()
}

/// How much each cell looks like skin of whatever tone, 0 to 1: by its colour alone, since how bright it is says nothing.
/// Sand, wood and brick look the same. In cool light pale skin is as blue as grey things are, and in the shade the
/// darkest skin has no colour at all: what has none is skin where most of what has one around it clearly is.
fn skin(tints: &[[f32; 2]], (width, height): (usize, usize)) -> Vec<f32> {
    let grey = |[a, b]: [f32; 2]| 1.0 - smooth((a.hypot(b) - 0.03) / 0.03);
    let (sum, weight) = tints.iter().fold((0.0, 1e-3), |(sum, weight), tint| {
        let part = grey(*tint);
        (sum + part * tint[1], weight + part)
    });
    let cool = (sum / weight).clamp(-0.04, 0.0);
    let looks = |[a, b]: &[f32; 2]| {
        let red = smooth((a + 0.03) / 0.022) * (1.0 - smooth((a - 0.17) / 0.05));
        red * smooth((b - cool + 0.012) / 0.018) * (1.0 - smooth((b - 0.16) / 0.04))
    };
    let looks: Vec<f32> = tints.iter().map(looks).collect();
    let colored = |[a, b]: &[f32; 2]| smooth((a.hypot(*b) - 0.08) / 0.05);
    let clear: Vec<f32> = looks.iter().map(|looks| smooth((looks - 0.75) / 0.2)).collect();
    let told: Vec<f32> = tints.iter().zip(&clear).map(|(tint, clear)| colored(tint).max(*clear)).collect();
    let mut cells = looks;
    for area in SKIN_AREAS {
        let radius = (width.max(height) / area).max(1);
        let around = |values: &[f32]| softened(&softened(values, width, radius), width, radius);
        let shares = around(&clear).into_iter().zip(around(&told)).map(|(skin, told)| skin / told.max(0.4));
        for ((cell, share), tint) in cells.iter_mut().zip(shares).zip(tints) {
            *cell = cell.max(smooth((share - 0.4) / 0.3) * (1.0 - colored(tint)));
        }
    }
    softened(&cells, width, 2)
}

/// The haze of a photo.
struct Haze {
    /// How much of the light in each cell it is.
    parts: Vec<f32>,
    air: [f32; 3],
    lost: f32,
}

impl Haze {
    fn new(colors: &[[f32; 3]], lights: &[f32], tints: &[[f32; 2]], size: (usize, usize), luminance: [f32; 3]) -> Self {
        let radius = (size.0.max(size.1) / HAZE_AREA).max(1);
        let pale = |[a, b]: &[f32; 2]| 1.0 - smooth((a.hypot(*b) - 0.05) / 0.13);
        let veils: Vec<f32> =
            opened(lights, size.0, radius).into_iter().zip(tints).map(|(light, tint)| light * pale(tint)).collect();
        let mut sorted = veils.clone();
        sorted.sort_by(f32::total_cmp);
        let bright = sorted[(sorted.len() - 1) * 98 / 100].max(DAY);
        let part = |veil: f32| {
            let part = (veil / bright).min(1.0);
            part * smooth(part / DARK)
        };
        let parts: Vec<f32> = veils.into_iter().map(part).collect();

        let mut air = [1e-3; 3];
        for (color, part) in colors.iter().zip(&parts) {
            let weight = smooth((part - 0.7) / 0.3);
            air.iter_mut().zip(color).for_each(|(sum, channel)| *sum += weight * channel);
        }
        let light = dot(luminance, air);
        // Half of its colour, as what is grey in it would else become the opposite.
        let air = air.map(|channel| bright * f32::midpoint(1.0, channel / light));
        let lost = |(light, part): (&f32, &f32)| {
            let part = CLEARED * part;
            let clear = light - (bright - light).max(0.0) * part / (1.0 - part);
            stops(*light) - stops(clear.max(0.1 * light))
        };
        let lost = lights.iter().zip(&parts).map(lost).sum::<f32>() / lights.len() as f32;
        Self { parts, air, lost: lost.clamp(0.0, 2.0) }
    }
}

/// The values without what is brighter than its surroundings and smaller than `radius` both ways, edges where they were.
fn opened(values: &[f32], width: usize, radius: usize) -> Vec<f32> {
    let pass = |values: &[f32], pick: fn(f32, f32) -> f32| -> Vec<f32> {
        // Turned by a quarter each time.
        let across = |values: &[f32], width: usize| {
            let height = values.len() / width;
            let mut result = vec![0.0; values.len()];
            for (row, line) in values.chunks(width).enumerate() {
                for column in 0..width {
                    let around = &line[column.saturating_sub(radius)..(column + radius + 1).min(width)];
                    result[column * height + row] = around.iter().copied().fold(line[column], pick);
                }
            }
            result
        };
        across(&across(values, width), values.len() / width)
    };
    pass(&pass(values, f32::min), f32::max)
}

impl Fine {
    /// Of the light of its cells in stops, with `skin` from a map of another size.
    fn new(lights: &[f32], size: (usize, usize), skin: &[f32], skin_size: (usize, usize)) -> Self {
        let (width, height) = size;
        let long = width.max(height);
        // Finer than that is for sharpening, and not to be seen in a smaller copy.
        let smooth = softened(lights, width, long.div_ceil(FINE_SIDE));
        let (slopes, offsets) = guided(&smooth, &smooth, width, (long / TEXTURE_AREA).max(1), TEXTURE_DETAIL);
        let columns: Vec<_> = (0..width).map(|column| between(column, width, skin_size.0)).collect();
        let skins: Vec<[f32; 1]> = skin.iter().map(|part| [*part]).collect();
        let mut cells = Vec::with_capacity(lights.len());
        for row in 0..height {
            let skins = row_of(&skins, skin_size, row, height);
            for (column, (left, right, part)) in columns.iter().enumerate() {
                let index = row * width + column;
                let off = smooth[index] - slopes[index] * smooth[index] - offsets[index];
                let texture = off / (1.0 + (off / COARSE).powi(2)).sqrt() / COARSE;
                let [skin] = mixed(skins[*left], skins[*right], *part);
                cells.push([(128.5 + 127.0 * texture) as u8, (255.0 * skin + 0.5) as u8]);
            }
        }
        Self { size, cells }
    }

    /// For a copy of the photo that is `full` pixels across and down, which has no use for finer cells than its own.
    pub(crate) fn fitting(&self, full: (usize, usize)) -> Cow<'_, Self> {
        if full.0 >= self.size.0 && full.1 >= self.size.1 {
            return Cow::Borrowed(self);
        }
        let mut means = Means::new(self.size, (full.0.min(self.size.0), full.1.min(self.size.1)));
        self.cells.iter().for_each(|cell| means.add(cell.map(f32::from)));
        let size = means.size();
        Cow::Owned(Self {
            size,
            cells: means.done().into_iter().map(|cell| cell.map(|part| (part + 0.5) as u8)).collect(),
        })
    }

    /// The cells between which `row` of `rows` lies, mixed: texture from -1 to 1, and skin.
    pub(crate) fn row(&self, row: usize, rows: usize) -> Vec<[f32; 2]> {
        let (above, below, part) = between(row, rows, self.size.1);
        let line = |row: usize| &self.cells[row * self.size.0..][..self.size.0];
        let cells = line(above).iter().zip(line(below));
        let cells = cells.map(|(above, below)| mixed(above.map(f32::from), below.map(f32::from), part));
        cells.map(|[texture, skin]| [(texture - 128.0) / 127.0, skin / 255.0]).collect()
    }
}

impl DetailMap {
    /// How many cells there are across and down.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// The cells row by row, for drawing on a graphics card.
    #[must_use]
    pub fn cells(&self) -> &[[f32; 4]] {
        &self.cells
    }

    #[must_use]
    pub fn fine(&self) -> &Fine {
        &self.fine
    }

    /// The light in the haze, and how many stops the photo gets darker without it.
    #[must_use]
    pub fn haze(&self) -> ([f32; 3], f32) {
        (self.air, self.lost)
    }

    pub(crate) fn row(&self, row: usize, rows: usize) -> Vec<[f32; 4]> {
        row_of(&self.cells, self.size, row, rows)
    }
}
