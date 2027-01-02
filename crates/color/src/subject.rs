//! Where the subject of a photo is, for the masks that are of it.
//!
//! What finds a subject sees a small picture and tells where it is roughly. The coefficients of a guided filter by all three
//! channels (He, Sun and Tang, "Guided Image Filtering") carry that to the edges of the photo itself in every size, down to
//! single hairs. By brightness alone they would leave a glow between things that are equally bright.
#![expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "places in a picture and parts of 1"
)]

use crate::brightness;
use crate::grid::{Means, between, cells_of, dot, followed, light_of_8, light_of_16, mixed, row_of, sides};

/// The most cells along the longer side of a map that was found.
const MOST: u32 = 1024;
/// The longer side of the grid the coefficients are worked out on. Twice as many tell nothing more.
const SIDE: usize = 512;
/// How far around a place edges count, as a part of the longer side.
const EDGES: usize = 170;
/// Differences below this, squared, are no edges.
const FLAT: f32 = 0.0001;
/// So close to nothing and to all, a place is that. Else what a photo shows next to an edge would show in its mask.
const NEARLY: f32 = 0.1;
/// From here on, more of a cell is of the subject than not.
const MOSTLY: u8 = 128;
/// How far the sides of a map may be off, as parts of them, to be those of a photo of the same shape. An edit goes over to
/// duplicates that differ as much, and none of them is to have a strip without subject at its end.
const SAME_SHAPE: f32 = 0.01;

/// Where a subject was found: how much of each cell it is, row by row, for a photo as its file is displayed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    size: (usize, usize),
    cells: Vec<u8>,
}

/// A mask is of a subject whose map is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the map of the subject is missing")]
pub struct MissingSubject;

/// Where the subject is in a photo of any size, for a [`Coverage`](crate::Coverage).
#[derive(Debug, Clone, PartialEq)]
pub struct SubjectMap {
    size: (usize, usize),
    /// What the roots of the light of a pixel are multiplied with, and what is added.
    cells: Vec<[f32; 4]>,
    /// How much of each cell of a coverage it is.
    parts: Vec<u8>,
}

/// Collects the pixels of a photo, row by row in pieces of any length, for the maps of its subjects.
#[derive(Debug)]
pub struct SubjectSurvey {
    means: Means<3>,
}

/// What a photo shows, for carrying subjects to its edges.
#[derive(Debug)]
pub struct Edges {
    /// How many cells a coverage has, and the light in each.
    shown: (usize, usize),
    lights: Vec<[f32; 3]>,
    /// The same for the coefficients, as roots of light.
    size: (usize, usize),
    roots: Vec<[f32; 3]>,
}

impl Subject {
    /// Whether a map may have this many cells across and down.
    #[must_use]
    pub fn is_size((width, height): (u32, u32)) -> bool {
        [width, height].iter().all(|side| (1..=MOST).contains(side))
    }

    /// `None` for what is no map of a subject.
    #[must_use]
    pub fn new(size: (u32, u32), cells: Vec<u8>) -> Option<Self> {
        let own = sides(size);
        (Self::is_size(size) && cells.len() == own.0 * own.1).then_some(Self { size: own, cells })
    }

    /// How many cells it has across and down.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// How much of each cell is of it, 0 to 255, row by row.
    #[must_use]
    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// The same for the one at a place, which is in parts of the longer side of the photo.
    #[must_use]
    pub fn part_at(&self, place: [f64; 2]) -> u8 {
        let [column, row] = place.map(|side| side * self.long());
        let is_there = column >= 0.0 && row >= 0.0 && column < self.size.0 as f64 && row < self.size.1 as f64;
        if is_there { self.cells[row as usize * self.size.0 + column as usize] } else { 0 }
    }

    /// The place on it that is closest to the middle of it, which something else may hide. `None` when it is nowhere.
    #[must_use]
    pub fn middle(&self) -> Option<[f64; 2]> {
        let own = || {
            let cells = self.cells.iter().enumerate().filter(|(_, cell)| **cell >= MOSTLY);
            cells.map(|(index, _)| [index % self.size.0, index / self.size.0].map(|side| side as f64 + 0.5))
        };
        let (count, [across, down]) =
            own().fold((0.0, [0.0; 2]), |(count, [x, y]), [column, row]| (count + 1.0, [x + column, y + row]));
        let away = |[column, row]: &[f64; 2]| (column - across / count).powi(2) + (row - down / count).powi(2);
        let nearest = own().min_by(|one, other| away(one).total_cmp(&away(other)))?;
        Some(nearest.map(|side| side / self.long()))
    }

    fn long(&self) -> f64 {
        self.size.0.max(self.size.1) as f64
    }

    /// How much of it there is in the cells of a photo that are `size` across and down, 0 to 1.
    ///
    /// It is made for the shape of the photo and fills it. Under another photo it stays where it is in parts of the longer
    /// side, as all other shapes of a mask do, and there is nothing of it beyond its end.
    pub(crate) fn in_cells(&self, size: (usize, usize)) -> Vec<f32> {
        let scale = self.size.0.max(self.size.1) as f32 / size.0.max(size.1) as f32;
        let covered = |own: usize, cells: usize| {
            // A side of both may have been rounded by a cell.
            let rounded = (scale + 1.0).max(own as f32 * SAME_SHAPE);
            let off = own as f32 - cells as f32 * scale;
            if off.abs() <= rounded { cells } else { (own as f32 / scale).round().max(1.0) as usize }
        };
        let (width, height) = (covered(self.size.0, size.0), covered(self.size.1, size.1));
        let value = |column: usize, row: usize| f32::from(self.cells[row * self.size.0 + column]) / 255.0;
        let mut parts = Vec::with_capacity(size.0 * size.1);
        for row in 0..size.1 {
            let (above, below, down) = between(row.min(height - 1), height, self.size.1);
            for column in 0..size.0 {
                let (left, right, across) = between(column.min(width - 1), width, self.size.0);
                let line = |row: usize| mixed([value(left, row)], [value(right, row)], across);
                let [part] = mixed(line(above), line(below), down);
                parts.push(if row < height && column < width { part } else { 0.0 });
            }
        }
        parts
    }
}

impl SubjectSurvey {
    /// For a photo of `full` pixels across and down, neither of which is 0.
    #[must_use]
    pub fn new(full: (u32, u32)) -> Self {
        let full = sides(full);
        Self { means: Means::new(full, cells_of(full, brightness::SIDE)) }
    }

    /// The next pixels of 8 bits per channel, red, green and blue in turn.
    pub fn add_8(&mut self, pixels: &[u8]) {
        light_of_8(pixels).for_each(|light| self.means.add(light));
    }

    /// The next pixels of 16 bits per channel in the byte order of this machine.
    pub fn add_16(&mut self, pixels: &[u8]) {
        light_of_16(pixels).for_each(|light| self.means.add(light));
    }

    /// What they show, once all were added.
    #[must_use]
    pub fn edges(self) -> Edges {
        let shown = self.means.size();
        let lights = self.means.done();
        let size = cells_of(shown, SIDE);
        let mut coarse = Means::new(shown, size);
        for light in &lights {
            coarse.add(*light);
        }
        let roots = coarse.done().iter().map(|light| light.map(f32::sqrt)).collect();
        Edges { shown, lights, size, roots }
    }
}

impl Edges {
    /// Where a subject is in the photo.
    #[must_use]
    pub fn map(&self, subject: &Subject) -> SubjectMap {
        let Self { shown, lights, size, roots } = self;
        let (shown, size) = (*shown, *size);
        let targets: Vec<_> = subject.in_cells(size).into_iter().map(|part| [part]).collect();
        let cells = followed(roots, &targets, size.0, (size.0.max(size.1) / EDGES).max(1), FLAT);
        let cells: Vec<_> = cells.into_iter().map(|[cell]| cell).collect();
        let parts = (0..shown.1).flat_map(|row| {
            let cells = row_of(&cells, size, row, shown.1);
            let lights = &lights[row * shown.0..][..shown.0];
            (0..shown.0)
                .map(|column| {
                    let part = part_of(crate::local::at(&cells, column, shown.0), lights[column]);
                    (part * 255.0 + 0.5) as u8
                })
                .collect::<Vec<_>>()
        });
        SubjectMap { parts: parts.collect(), size, cells }
    }
}

/// How much of the subject a pixel with this light is.
pub fn part_of([red, green, blue, more]: [f32; 4], light: [f32; 3]) -> f32 {
    let part = dot([red, green, blue], light.map(f32::sqrt)) + more;
    ((part - NEARLY) / (1.0 - 2.0 * NEARLY)).clamp(0.0, 1.0)
}

impl SubjectMap {
    /// How many cells there are across and down.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    /// What the roots of red, green and blue are multiplied with and what is added, cell by cell and row by row: for drawing
    /// on a graphics card.
    #[must_use]
    pub fn texels(&self) -> &[[f32; 4]] {
        &self.cells
    }

    pub(crate) fn parts(&self) -> &[u8] {
        &self.parts
    }

    pub(crate) fn row(&self, row: usize, rows: usize) -> Vec<[f32; 4]> {
        row_of(&self.cells, self.size, row, rows)
    }
}
