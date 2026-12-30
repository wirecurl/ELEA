//! What colour a photo has at each place, for the colour ranges of masks.
//!
//! The tint of a place is its colour in Oklab over its lightness there, the same in the sun and in the shade. That of
//! each pixel would leave holes in whatever is noisy, above all in the dark. So it follows from the three channels of a
//! pixel by the coefficients of a guided filter (He, Sun and Tang, "Guided Image Filtering"), which has the edges of the
//! photo itself in every size, also between colours that are equally bright.
#![expect(clippy::cast_possible_truncation, reason = "f32 holds more than a photo does, and tints are small")]

use elea_protocol::{MAX_AMOUNT, TintRange};

use crate::brightness;
use crate::color::{from_oklab, oklab};
use crate::grid::{Means, cells_of, dot, light_of_8, light_of_16, row_of, sides, smooth, softened};
use crate::space::{Matrix, Rgb, Space, apply, encode, inverse};

/// The longer side of the grid the coefficients are worked out on. Twice as many tell nothing more.
pub const SIDE: usize = 512;
/// How far around a place edges count, as a part of the longer side.
const EDGES: usize = 170;
/// Differences below this, squared, are no edges.
const FLAT: f32 = 0.001;
/// Below this lightness a tint counts less and less, as that of the noise in black would be any.
pub const DARK: f64 = 0.15;
/// How far from the colour of a range it is whole, at no tolerance and what all of it adds.
const NEAR: f32 = 0.01;
const TOLERATED: f32 = 0.07;
/// How much further paler and stronger colours of the same hue may be away, as those in a gloss are, and the tint from
/// which on all of that counts: next to grey, paler is another colour.
const STRETCHED: f32 = 2.0;
const VIVID: f32 = 0.12;
/// The lightness in which the colour of a range is shown.
const SHOWN: f64 = 0.7;
/// Steps in a tint of 1, for those that are kept as whole numbers.
const STEPS: f32 = 10_000.0;

/// What a photo has where, for the masks of [`LocalLight`](crate::LocalLight).
#[derive(Debug, Clone, PartialEq)]
pub struct TintMap {
    size: (usize, usize),
    /// What the roots of the light of a pixel are multiplied with for how red it is and what is added, and then the same for
    /// how yellow.
    cells: Vec<[f32; 8]>,
    /// The tint of each cell of a [`Coverage`](crate::Coverage) as a whole, in [`STEPS`].
    tints: Vec<[i16; 2]>,
}

/// Collects the pixels of a photo, row by row in pieces of any length, for its [`TintMap`].
#[derive(Debug)]
pub struct TintSurvey {
    to_working: Matrix,
    means: Means<3>,
}

/// The colour of some light, over its lightness.
pub fn tint(working: Rgb) -> [f64; 2] {
    let [lightness, red, yellow] = oklab(working);
    [red, yellow].map(|part| part / lightness.max(DARK))
}

/// What to show for the colour of a range, in sRGB: as vivid as it is, and as bright as any.
#[must_use]
#[expect(clippy::cast_sign_loss, reason = "0 to 255")]
pub fn swatch(range: TintRange) -> [u8; 3] {
    let [red, yellow] = [range.red, range.yellow].map(|part| part / MAX_AMOUNT * SHOWN);
    let light = apply(&inverse(&Space::Srgb.to_working()), from_oklab([SHOWN, red, yellow]));
    let (part, grey) = Space::Srgb.reach(light);
    light.map(|channel| (encode((grey + part * (channel - grey)).clamp(0.0, 1.0)) * 255.0).round() as u8)
}

impl TintSurvey {
    /// For a photo of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32), space: Space) -> Self {
        let full = sides(full);
        Self { to_working: space.to_working(), means: Means::new(full, cells_of(full, brightness::SIDE)) }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        light_of_8(pixels).for_each(|light| self.means.add(light));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        light_of_16(pixels).for_each(|light| self.means.add(light));
    }

    /// The map, once all pixels were added.
    #[must_use]
    pub fn map(self) -> TintMap {
        let shown = self.means.size();
        let fine = self.means.done();
        let size = cells_of(shown, SIDE);
        let mut coarse = Means::new(shown, size);
        for light in &fine {
            coarse.add(*light);
        }
        let coarse = coarse.done();
        let tints: Vec<_> = coarse
            .iter()
            .map(|light| tint(apply(&self.to_working, light.map(f64::from))).map(|part| part as f32))
            .collect();
        let roots: Vec<_> = coarse.iter().map(|light| light.map(f32::sqrt)).collect();
        let cells = guided(&roots, &tints, size.0, (size.0.max(size.1) / EDGES).max(1));
        let tints = (0..shown.1).flat_map(|row| {
            let cells = row_of(&cells, size, row, shown.1);
            let lights = &fine[row * shown.0..][..shown.0];
            (0..shown.0)
                .map(|column| {
                    let cell = crate::local::at(&cells, column, shown.0);
                    tint_of(cell, lights[column]).map(|part| (part * STEPS).round() as i16)
                })
                .collect::<Vec<_>>()
        });
        TintMap { tints: tints.collect(), size, cells }
    }
}

/// As [`grid::guided`](crate::grid::guided), by three guides for two targets.
fn guided(guides: &[[f32; 3]], targets: &[[f32; 2]], width: usize, radius: usize) -> Vec<[f32; 8]> {
    let mean = |of: &dyn Fn(usize) -> f32| -> Vec<f32> {
        softened(&(0..guides.len()).map(of).collect::<Vec<_>>(), width, radius)
    };
    let guide = [0, 1, 2].map(|channel| mean(&|at| guides[at][channel]));
    let target = [0, 1].map(|part| mean(&|at| targets[at][part]));
    let squares = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)]
        .map(|(one, other)| (one, other, mean(&|at| guides[at][one] * guides[at][other])));
    let both = [0, 1].map(|part| [0, 1, 2].map(|channel| mean(&|at| guides[at][channel] * targets[at][part])));
    let mut cells = vec![[0.0; 8]; guides.len()];
    for (at, cell) in cells.iter_mut().enumerate() {
        let middle = [0, 1, 2].map(|channel| guide[channel][at]);
        let [rr, rg, rb, gg, gb, bb] = [0, 1, 2, 3, 4, 5].map(|index| {
            let (one, other, mean) = &squares[index];
            mean[at] - middle[*one] * middle[*other] + if one == other { FLAT } else { 0.0 }
        });
        // The inverse of a symmetric matrix, whose diagonal is never 0.
        let minors = [gg * bb - gb * gb, rb * gb - rg * bb, rg * gb - rb * gg];
        let least = dot([rr, rg, rb], minors);
        let rows = [
            minors,
            [minors[1], rr * bb - rb * rb, rg * rb - rr * gb],
            [minors[2], rg * rb - rr * gb, rr * gg - rg * rg],
        ];
        for part in 0..2 {
            let along = [0, 1, 2].map(|channel| both[part][channel][at] - middle[channel] * target[part][at]);
            let slopes = rows.map(|row| dot(row, along) / least);
            cell[part * 4..][..3].copy_from_slice(&slopes);
            cell[part * 4 + 3] = target[part][at] - dot(slopes, middle);
        }
    }
    let blurred = [0, 1, 2, 3, 4, 5, 6, 7]
        .map(|index| softened(&cells.iter().map(|cell| cell[index]).collect::<Vec<_>>(), width, radius));
    (0..cells.len()).map(|at| std::array::from_fn(|index| blurred[index][at])).collect()
}

/// The tint of a pixel with this light.
pub fn tint_of(cell: [f32; 8], light: [f32; 3]) -> [f32; 2] {
    let roots = light.map(f32::sqrt);
    let [red, green, blue, more, ..] = cell;
    let [.., yellow_red, yellow_green, yellow_blue, yellow_more] = cell;
    [dot([red, green, blue], roots) + more, dot([yellow_red, yellow_green, yellow_blue], roots) + yellow_more]
}

impl TintMap {
    /// How many cells there are across and down.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// What the roots of red, green and blue are multiplied with and what is added, for how red a pixel is, cell by cell
    /// and row by row, and then all that again for how yellow it is: for drawing on a graphics card.
    pub fn texels(&self) -> impl Iterator<Item = [f32; 4]> {
        let half = |from: usize| self.cells.iter().map(move |cell| std::array::from_fn(|index| cell[from + index]));
        half(0).chain(half(4))
    }

    pub(crate) fn tints(&self) -> impl Iterator<Item = [f32; 2]> {
        self.tints.iter().map(|tint| tint.map(|part| f32::from(part) / STEPS))
    }

    pub(crate) fn row(&self, row: usize, rows: usize) -> Vec<[f32; 8]> {
        row_of(&self.cells, self.size, row, rows)
    }
}

/// The colours of a range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tints {
    /// A tint and 1, times these, are within 1 of the middle where there is all of the range, and beyond 2 where there is
    /// nothing of it.
    rows: [[f32; 3]; 2],
    /// Whether it leaves everything but them.
    pub(crate) inverted: bool,
}

impl From<TintRange> for Tints {
    fn from(TintRange { red, yellow, tolerance, inverted }: TintRange) -> Self {
        let [red, yellow, tolerance] = [red, yellow, tolerance].map(|amount| (amount / MAX_AMOUNT) as f32);
        let strength = red.hypot(yellow);
        let (cos, sin) = if strength > 0.0 { (red / strength, yellow / strength) } else { (1.0, 0.0) };
        let near = NEAR + TOLERATED * tolerance;
        let along = near * (1.0 + (STRETCHED - 1.0) * (strength / VIVID).min(1.0).powi(2));
        Self { rows: [[cos / along, sin / along, -strength / along], [-sin / near, cos / near, 0.0]], inverted }
    }
}

impl Tints {
    /// The two rows, for a shader.
    #[must_use]
    pub fn rows(self) -> [[f32; 3]; 2] {
        self.rows
    }

    /// How much is left of a mask where the photo has this tint.
    #[must_use]
    pub fn leaves(self, [red, yellow]: [f32; 2]) -> f32 {
        let [along, across] = self.rows.map(|row| dot(row, [red, yellow, 1.0]));
        let beyond = smooth(along.hypot(across) - 1.0);
        if self.inverted { beyond } else { 1.0 - beyond }
    }
}
