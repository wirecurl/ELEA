//! Drawing spots.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::photo::{Area, Cutout, Photo, Rgb, disc, disc_area};
use crate::stroke::{Outlined, Stretch, outlined};
use crate::usual::Usual;
use crate::{Place, Spot, sides};

/// How large a disc is whose mean is the colour of a place, in radii.
const DISC: f64 = 0.2;
/// How far the places of an outline reach, in radii.
const REACH: f64 = 4.0;
/// Keeps the nearest place from deciding alone, in radii.
const SOFT: f64 = 0.125;
/// On how much of the way from its edge to its middle a spot fades.
const FADE: f32 = 0.3;
/// How much brighter or darker than all around it a spot may be, of 65535.
const TONES: f32 = 0.02 * 65535.0;
/// How far apart the nine pixels are whose mean a pixel differs from by its grain, in parts of the longer side.
const GRAIN: f64 = 0.0005;

/// How often in a radius the difference is worked out.
const OFTEN: f64 = 6.0;
/// So many cells of it are worked out together, in both directions.
const CELLS: usize = 8;
const NODES: usize = (CELLS + 1) * (CELLS + 1);
/// The pixels that are drawn at once, and those that look for the nearest stretches together.
const TILE: u32 = 128;
const NEAR: u32 = 16;

/// Draws the spots that are in `within`. `lay` gets each part of the photo that they change once, with all its pixels.
/// Up to `threads` of them work at the same time.
///
/// The photo has to go on having the pixels it had, whatever becomes of what `lay` gets.
pub fn heal<P: Photo>(
    photo: &P,
    spots: &[Spot],
    within: Area,
    threads: usize,
    lay: impl Fn(Area, &[Rgb]) -> Result<(), P::Error> + Sync,
) -> Result<(), P::Error> {
    let size = photo.size();
    let within = within.within(Area::whole(size));
    if within.is_empty() || spots.is_empty() {
        return Ok(());
    }
    let outlined = outlined_in(spots, size, within);
    let healed = measured(photo, healed(&outlined, spots, size), within, threads)?;
    shared(&tiles(&healed, within), threads, |(tile, spots)| draw(photo, spots, *tile, &lay))?;
    Ok(())
}

/// Tells what [`heal`] reads of a photo of `size` pixels, some of it more than once.
pub fn tell_read(spots: &[Spot], size: (u32, u32), within: Area, mut tell: impl FnMut(Area)) {
    let within = within.within(Area::whole(size));
    if within.is_empty() {
        return;
    }
    let outlined = outlined_in(spots, size, within);
    let healed = healed(&outlined, spots, size);
    for piece in healed.iter().flatten().filter(|piece| !piece.piece.outline.is_empty()) {
        for place in &piece.piece.outline {
            piece.discs(*place).into_iter().for_each(|place| tell(disc_area(size, place, piece.radius * DISC)));
        }
        for block in piece.blocks(within) {
            let (start, length) = piece.patch(block);
            tell(Cutout::area(size, start, [length; 2]));
        }
    }
    let grain = grain_of(size);
    let mut tell_layer = |area: Area, arrow: [i64; 2]| {
        let (start, sides) = around(area, arrow, grain);
        tell(Cutout::area(size, start, sides));
    };
    for (tile, spots) in tiles(&healed, within) {
        let drawn = || spots.iter().filter_map(|pieces| Some((pieces, area_in(pieces, tile)?)));
        let Some(area) = drawn().map(|(_, area)| area).reduce(Area::with) else { continue };
        tell_layer(area, [0, 0]);
        for (pieces, area) in drawn() {
            for piece in pieces {
                tell_layer(area, piece.arrow);
            }
        }
    }
}

fn outlined_in(spots: &[Spot], size: (u32, u32), within: Area) -> Vec<Vec<Outlined>> {
    let long = f64::from(size.0.max(size.1));
    outlined(spots, sides(size), |stroke, spot| !area_of(stroke.bounds(spot.radius), long, within).is_empty())
}

fn healed<'a>(outlined: &'a [Vec<Outlined>], spots: &[Spot], size: (u32, u32)) -> Vec<Vec<Healed<'a>>> {
    let long = f64::from(size.0.max(size.1));
    let of_spot = |(pieces, spot): (&'a Vec<Outlined>, &Spot)| {
        pieces.iter().map(|piece| Healed::new(piece, spot.copies, long)).collect()
    };
    outlined.iter().zip(spots).map(of_spot).collect()
}

/// What is drawn at once, with the pieces of each spot that are in it or right beside.
fn tiles<'a, 'b>(healed: &'a [Vec<Healed<'b>>], within: Area) -> Vec<(Area, Vec<Vec<&'a Healed<'b>>>)> {
    let mut tiles = BTreeMap::<[u32; 2], Vec<Vec<&Healed<'_>>>>::new();
    for pieces in healed {
        let mut of_spot = BTreeMap::<[u32; 2], Vec<&Healed<'_>>>::new();
        for piece in pieces {
            for [column, row] in piece.squares(f64::from(TILE), within) {
                of_spot.entry([row as u32, column as u32]).or_default().push(piece);
            }
        }
        for (tile, pieces) in of_spot {
            tiles.entry(tile).or_default().push(pieces);
        }
    }
    let area = |[row, column]: [u32; 2]| {
        let (left, top) = (column * TILE, row * TILE);
        Area { left, top, right: left + TILE, bottom: top + TILE }.within(within)
    };
    tiles.into_iter().map(|(tile, spots)| (area(tile), spots)).collect()
}

/// What of a tile the pieces of a spot are in.
fn area_in(pieces: &[&Healed<'_>], tile: Area) -> Option<Area> {
    pieces.iter().map(|piece| piece.area(tile)).filter(|area| !area.is_empty()).reduce(Area::with)
}

/// How far apart the pixels of a photo are that tell its grain.
fn grain_of((width, height): (u32, u32)) -> i64 {
    (f64::from(width.max(height)) * GRAIN).round().max(1.0) as i64
}

/// Works out by how much each piece changes its patch.
fn measured<'a, P: Photo>(
    photo: &P,
    mut healed: Vec<Vec<Healed<'a>>>,
    within: Area,
    threads: usize,
) -> Result<Vec<Vec<Healed<'a>>>, P::Error> {
    let places: Vec<_> = healed
        .iter()
        .flatten()
        .flat_map(|piece| piece.piece.outline.iter().map(move |place| (piece, *place)))
        .collect();
    let mut rims = shared(&places, threads, |(piece, place)| piece.rim(photo, *place))?.into_iter();
    drop(places);
    for piece in healed.iter_mut().flatten() {
        piece.rims = Rims::new(rims.by_ref().take(piece.piece.outline.len()).collect(), piece.radius * REACH);
    }
    let squares = |piece: &Healed<'a>| match piece.rims.all.as_slice() {
        [] => BTreeSet::new(),
        _ => piece.blocks(within),
    };
    let squares: Vec<_> = healed.iter().flatten().map(squares).collect();
    let blocks: Vec<_> = healed
        .iter()
        .flatten()
        .zip(&squares)
        .flat_map(|(piece, blocks)| blocks.iter().map(move |block| (piece, *block)))
        .collect();
    let mut fields = shared(&blocks, threads, |(piece, block)| piece.field(photo, *block))?.into_iter();
    drop(blocks);
    for (piece, blocks) in healed.iter_mut().flatten().zip(squares) {
        piece.fields = blocks.into_iter().zip(fields.by_ref()).collect();
    }
    Ok(healed)
}

/// The pixels of a part of a photo with a longer side of `long` pixels, as far as they are `within` an area.
pub fn area_of([low, high]: [Place; 2], long: f64, within: Area) -> Area {
    let [left, top] = low.map(|at| (at * long).floor().max(0.0) as u32);
    let [right, bottom] = high.map(|at| (at * long).ceil().max(0.0) as u32);
    Area { left, top, right, bottom }.within(within)
}

/// How the photo differs from the patch at a place of the outline.
struct Rim {
    /// In pixels.
    place: Place,
    difference: [f32; 3],
    here: [f32; 3],
    /// How much it counts.
    trust: f32,
}

impl Rim {
    /// The square of how far a place is from it.
    fn off(&self, [x, y]: Place) -> f64 {
        (self.place[0] - x).powi(2) + (self.place[1] - y).powi(2)
    }
}

/// The places of an outline, which are found by where they are: a long stroke has many thousand.
struct Rims {
    all: Vec<Rim>,
    reach: f64,
    /// Which of them are in each square with a side of `reach`.
    squares: HashMap<[i64; 2], Vec<usize>>,
}

impl Rims {
    /// Finds out how much each place counts among those in its reach, too.
    fn new(all: Vec<Rim>, reach: f64) -> Self {
        let mut squares = HashMap::<_, Vec<_>>::new();
        for (index, rim) in all.iter().enumerate() {
            squares.entry(rim.place.map(|at| (at / reach).floor() as i64)).or_default().push(index);
        }
        let mut rims = Self { all, reach, squares };
        let trust = |rim: &Rim| {
            let near: Vec<_> = rims.near(rim.place, reach).into_iter().map(|rim| rim.difference).collect();
            Usual::of(&near, 65535.0).map_or(1.0, |usual| usual.trust(rim.difference))
        };
        let trusts: Vec<_> = rims.all.iter().map(trust).collect();
        rims.all.iter_mut().zip(trusts).for_each(|(rim, trust)| rim.trust = trust);
        rims
    }

    /// Those nearer than `far` to a place, in their order: what is summed up in another differs in its last digits.
    fn near(&self, place: Place, far: f64) -> Vec<&Rim> {
        let [columns, rows] = place.map(|at| {
            let square = |at: f64| (at / self.reach).floor() as i64;
            square(at - far)..=square(at + far)
        });
        let squares = columns.flat_map(|column| rows.clone().map(move |row| [column, row]));
        let near = squares.filter_map(|square| self.squares.get(&square)).flatten().copied();
        let mut near: Vec<_> = near.filter(|index| self.all[*index].off(place) < far * far).collect();
        near.sort_unstable();
        near.into_iter().map(|index| &self.all[index]).collect()
    }
}

/// By how much a patch is changed at the corners of cells.
type Field = Box<[[f32; 3]; NODES]>;

/// A piece in a photo of some size.
struct Healed<'a> {
    piece: &'a Outlined,
    copies: bool,
    long: f64,
    /// In pixels, as the rest.
    radius: f64,
    arrow: [i64; 2],
    /// How large a cell is of those whose corners the difference is worked out at.
    gap: f64,
    rims: Rims,
    fields: HashMap<[i64; 2], Field>,
}

impl<'a> Healed<'a> {
    fn new(piece: &'a Outlined, copies: bool, long: f64) -> Self {
        let radius = piece.radius * long;
        Self {
            piece,
            copies,
            long,
            radius,
            arrow: piece.from.map(|way| (way * long).round() as i64),
            gap: (radius / OFTEN).max(1.0),
            rims: Rims::new(Vec::new(), radius * REACH),
            fields: HashMap::new(),
        }
    }

    /// The columns and rows of the squares of this `side` that it is in or right beside, without those outside
    /// `within`.
    fn squares(&self, side: f64, within: Area) -> BTreeSet<[i64; 2]> {
        // Half a step further along the stroke than a place on it, a spot is no wider than this.
        let margin = self.radius * 1.2 + 1.0;
        let bounds = [[within.left, within.right], [within.top, within.bottom]].map(|range| range.map(f64::from));
        let mut squares = BTreeSet::new();
        let mut last = None;
        for place in self.piece.stroke.along(self.piece.radius) {
            let [columns, rows] = std::array::from_fn(|axis| {
                let at = place[axis] * self.long;
                let (from, to) = ((at - margin).max(bounds[axis][0]), (at + margin).min(bounds[axis][1] - 0.5));
                ((from / side).floor() as i64, if from > to { i64::MIN } else { (to / side).floor() as i64 })
            });
            if last.replace((columns, rows)) != Some((columns, rows)) {
                squares
                    .extend((columns.0..=columns.1).flat_map(|column| (rows.0..=rows.1).map(move |row| [column, row])));
            }
        }
        squares
    }

    /// The blocks of cells that it needs to be drawn within an area.
    fn blocks(&self, within: Area) -> BTreeSet<[i64; 2]> {
        self.squares(CELLS as f64 * self.gap, within)
    }

    /// The middles of the discs that are compared for a place of the outline: here and at the patch.
    fn discs(&self, place: Place) -> [Place; 2] {
        let here = place.map(|at| at * self.long);
        [here, std::array::from_fn(|axis| here[axis] + self.arrow[axis] as f64)]
    }

    fn rim<P: Photo>(&self, photo: &P, place: Place) -> Result<Rim, P::Error> {
        let radius = self.radius * DISC;
        let [place, there] = self.discs(place);
        let (here, there) = (disc(photo, place, radius)?, disc(photo, there, radius)?);
        Ok(Rim { place, difference: std::array::from_fn(|channel| here[channel] - there[channel]), here, trust: 1.0 })
    }

    /// Half the side of the squares whose means are the tones of the patch.
    fn half(&self) -> i64 {
        (self.radius * DISC).max(1.0).round() as i64
    }

    fn corner(&self, block: [i64; 2]) -> Place {
        block.map(|at| (at * CELLS as i64) as f64 * self.gap)
    }

    /// Where what a block of cells needs of the patch begins, and how long and high that is.
    fn patch(&self, block: [i64; 2]) -> ([i64; 2], usize) {
        let (corner, half) = (self.corner(block), self.half());
        let start = [0, 1].map(|axis| corner[axis].floor() as i64 + self.arrow[axis] - half);
        (start, (CELLS as f64 * self.gap).ceil() as usize + 2 + 2 * half as usize)
    }

    fn field<P: Photo>(&self, photo: &P, block: [i64; 2]) -> Result<Field, P::Error> {
        let (corner, half) = (self.corner(block), self.half());
        let side = CELLS as f64 * self.gap;
        let (start, length) = self.patch(block);
        let patch = Cutout::inside(photo, start, [length; 2])?;

        let reach = self.radius * REACH;
        let near = self.rims.near(corner.map(|at| at + side / 2.0), reach + side * std::f64::consts::FRAC_1_SQRT_2);
        let soft = (self.radius * SOFT).powi(2);
        let node = |index: usize| {
            let place = [index % (CELLS + 1), index / (CELLS + 1)];
            let place = std::array::from_fn(|axis| corner[axis] + place[axis] as f64 * self.gap);
            // No pixel of the spot has this corner.
            if !self.piece.stroke.is_near(place.map(|at| at / self.long), (self.radius + 1.5 * self.gap) / self.long) {
                return [0.0; 3];
            }
            let within = near.iter().map(|rim| (*rim, rim.off(place))).filter(|(_, far)| *far < reach * reach);
            let mut around = Around::new();
            for (rim, far) in within {
                around.add(rim, (1.0 / (far + soft) - 1.0 / (reach * reach + soft)) as f32);
            }
            if around.all == 0.0 {
                self.rims.all.iter().for_each(|rim| around.add(rim, 1.0));
            }
            let middle = [0, 1].map(|axis| place[axis].floor() as i64 + self.arrow[axis]);
            around.fitted(patch.mean(middle, half))
        };
        Ok(Box::new(std::array::from_fn(node)))
    }

    /// The pixels it covers of some.
    fn area(&self, within: Area) -> Area {
        area_of(self.piece.stroke.bounds(self.piece.radius), self.long, within)
    }

    /// How far the pixels of an area are from its stroke, in radii: less than one for those that it covers.
    fn far(&self, area: Area) -> Vec<f32> {
        let (stroke, radius) = (&self.piece.stroke, self.piece.radius);
        let place = |column: f64, row: f64| [column / self.long, row / self.long];
        let mut all = vec![1.0; area.pixels()];
        for top in (area.top..area.bottom).step_by(NEAR as usize) {
            for left in (area.left..area.right).step_by(NEAR as usize) {
                let block = Area { left, top, right: left + NEAR, bottom: top + NEAR }.within(area);
                let middle =
                    place(f64::from(block.left + block.right) / 2.0, f64::from(block.top + block.bottom) / 2.0);
                let half = f64::from(block.width()).hypot(f64::from(block.height())) / 2.0 / self.long;
                let near: Vec<Stretch> = stroke.near(middle, radius + half).copied().collect();
                if near.is_empty() {
                    continue;
                }
                for row in block.top..block.bottom {
                    for column in block.left..block.right {
                        let place = place(f64::from(column) + 0.5, f64::from(row) + 0.5);
                        let far = near.iter().map(|stretch| stretch.off(place)).fold(f64::INFINITY, f64::min);
                        let index = (row - area.top) as usize * area.width() as usize + (column - area.left) as usize;
                        all[index] = (far.sqrt() / radius).min(1.0) as f32;
                    }
                }
            }
        }
        all
    }

    /// The column and row of the cell that a pixel is in, and where in it.
    fn cell(&self, place: Place) -> ([i64; 2], [f32; 2]) {
        // Not `floor`, which takes several times as long. No pixel has a place below zero.
        let at = place.map(|at| at / self.gap);
        let cell = at.map(|at| at as i64);
        (cell, [(at[0] - cell[0] as f64) as f32, (at[1] - cell[1] as f64) as f32])
    }
}

/// By how much a patch is changed at a place in a cell.
fn change(field: &Field, cell: [i64; 2], [across, down]: [f32; 2]) -> [f32; 3] {
    let [column, row] = cell.map(|at| at as usize % CELLS);
    let above = row * (CELLS + 1) + column;
    let below = above + CELLS + 1;
    std::array::from_fn(|channel| {
        let along = |node: usize| {
            let (left, right) = (field[node][channel], field[node + 1][channel]);
            left + across * (right - left)
        };
        along(above) + down * (along(below) - along(above))
    })
}

/// What is around a place: the weighted differences, and the darkest and brightest tones.
struct Around {
    sum: [f32; 3],
    all: f32,
    low: [f32; 3],
    high: [f32; 3],
}

impl Around {
    fn new() -> Self {
        Self { sum: [0.0; 3], all: 0.0, low: [f32::INFINITY; 3], high: [f32::NEG_INFINITY; 3] }
    }

    fn add(&mut self, rim: &Rim, weight: f32) {
        let weight = weight * rim.trust;
        for channel in 0..3 {
            self.sum[channel] += weight * rim.difference[channel];
            self.low[channel] = self.low[channel].min(rim.here[channel]);
            self.high[channel] = self.high[channel].max(rim.here[channel]);
        }
        self.all += weight;
    }

    /// By how much a patch is changed where it is like `patch`.
    fn fitted(&self, patch: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|channel| {
            let tone = patch[channel] + self.sum[channel] / self.all;
            tone.clamp(self.low[channel] - TONES, self.high[channel] + TONES) - patch[channel]
        })
    }
}

/// What a pixel is made of so far.
#[derive(Clone, Copy)]
struct Mixed {
    color: [f32; 3],
    /// What of the colour is grain.
    grain: [f32; 3],
    /// The sum of the squares of the parts that everything has in it.
    squares: f32,
    /// How much of it is covered.
    covered: f32,
}

impl Mixed {
    const NOTHING: Self = Self { color: [0.0; 3], grain: [0.0; 3], squares: 0.0, covered: 0.0 };

    /// Puts something beside what is there.
    fn add(&mut self, part: f32, with: &Self) {
        for channel in 0..3 {
            self.color[channel] += part * with.color[channel];
            self.grain[channel] += part * with.grain[channel];
        }
        self.squares += part * part * with.squares;
        self.covered += part;
    }

    /// Puts something over all that is there.
    fn cover(&mut self, part: f32, with: &Self) {
        let mut covered = Self::NOTHING;
        covered.add(1.0 - part, self);
        covered.add(part, with);
        *self = covered;
    }

    /// As if it covered all of the pixel.
    fn whole(self) -> Self {
        let share = self.covered.recip();
        Self {
            color: self.color.map(|value| value * share),
            grain: self.grain.map(|value| value * share),
            squares: self.squares * share * share,
            covered: 1.0,
        }
    }

    fn color(self) -> Rgb {
        let more = self.squares.sqrt().recip() - 1.0;
        std::array::from_fn(|channel| {
            (self.color[channel] + more * self.grain[channel] + 0.5).clamp(0.0, 65535.0) as u16
        })
    }
}

/// A spot in a tile.
struct Drawn<'a> {
    /// What of the tile it is in.
    area: Area,
    /// Its pieces and how far each pixel is from them, and how far from the nearest.
    pieces: Vec<(&'a Healed<'a>, Vec<f32>)>,
    nearest: Vec<f32>,
}

impl<'a> Drawn<'a> {
    fn new(pieces: &[&'a Healed<'a>], tile: Area) -> Option<Self> {
        let area = area_in(pieces, tile)?;
        let pieces: Vec<_> = pieces.iter().map(|piece| (*piece, piece.far(area))).collect();
        let mut nearest = vec![1.0; area.pixels()];
        for (_, far) in &pieces {
            nearest.iter_mut().zip(far).for_each(|(nearest, far): (&mut f32, _)| *nearest = nearest.min(*far));
        }
        Some(Self { area, pieces, nearest })
    }

    /// How much of the spot a piece has in a pixel.
    fn part(&self, far: f32, index: usize) -> f32 {
        if far >= 1.0 { 0.0 } else { covered(far) * smooth(1.0 - (far - self.nearest[index])) }
    }
}

/// Draws what the pieces of `spots` leave of a tile.
fn draw<P: Photo>(
    photo: &P,
    spots: &[Vec<&Healed<'_>>],
    tile: Area,
    lay: &impl Fn(Area, &[Rgb]) -> Result<(), P::Error>,
) -> Result<(), P::Error> {
    let spots: Vec<_> = spots.iter().filter_map(|pieces| Drawn::new(pieces, tile)).collect();
    let Some(area) = spots.iter().map(|spot| spot.area).reduce(Area::with) else { return Ok(()) };
    let grain = grain_of(photo.size());
    // Only what has several things in it needs its grain.
    let mut is_mixed = vec![false; area.pixels()];
    for spot in &spots {
        for (index, all) in area.indices(spot.area).enumerate() {
            let parts = spot.pieces.iter().filter(|(_, far)| spot.part(far[index], index) > 0.0).count();
            is_mixed[all] |= parts > 1 || (parts > 0 && covered(spot.nearest[index]) < 1.0);
        }
    }
    let mut mixed = Vec::with_capacity(area.pixels());
    layer(photo, area, [0, 0], grain, |index| Some(is_mixed[index]), |_, _, layer| mixed.push(layer))?;
    for spot in &spots {
        let all: Vec<_> = area.indices(spot.area).collect();
        let mut of_spot = vec![Mixed::NOTHING; spot.area.pixels()];
        for (piece, far) in &spot.pieces {
            let mut last = ([-1; 2], None);
            let wanted = |index: usize| (far[index] < 1.0).then(|| is_mixed[all[index]]);
            layer(photo, spot.area, piece.arrow, grain, wanted, |index, place, mut layer| {
                if !piece.copies {
                    let (cell, part) = piece.cell(place);
                    let block = cell.map(|at| at / CELLS as i64);
                    if last.0 != block {
                        last = (block, piece.fields.get(&block));
                    }
                    let change = last.1.map_or([0.0; 3], |field| change(field, cell, part));
                    layer.color.iter_mut().zip(change).for_each(|(value, change)| *value += change);
                }
                of_spot[index].add(spot.part(far[index], index), &layer);
            })?;
        }
        for ((index, drawn), nearest) in all.into_iter().zip(of_spot).zip(&spot.nearest) {
            if drawn.covered > 0.0 {
                mixed[index].cover(covered(*nearest), &drawn.whole());
            }
        }
    }
    lay(area, &mixed.into_iter().map(Mixed::color).collect::<Vec<_>>())
}

/// Tells `each` of the pixels of an area, moved by `arrow`, by their index and place: of those that are `wanted`, which
/// says whether their grain is, too.
fn layer<P: Photo>(
    photo: &P,
    area: Area,
    arrow: [i64; 2],
    grain: i64,
    wanted: impl Fn(usize) -> Option<bool>,
    mut each: impl FnMut(usize, Place, Mixed),
) -> Result<(), P::Error> {
    let (from, size) = around(area, arrow, grain);
    let pixels = Cutout::read(photo, from, size)?;
    let start = from.map(|at| at + grain);
    let width = area.width() as usize;
    for index in 0..area.pixels() {
        let Some(with_grain) = wanted(index) else { continue };
        let (column, row) = (index % width, index / width);
        let at = [start[0] + column as i64, start[1] + row as i64];
        let color = pixels.at(at).map(f32::from);
        let grain = if with_grain { pixels.grain(at, grain) } else { [0.0; 3] };
        let place = [f64::from(area.left) + column as f64 + 0.5, f64::from(area.top) + row as f64 + 0.5];
        each(index, place, Mixed { color, grain, squares: 1.0, covered: 1.0 });
    }
    Ok(())
}

/// Where an area begins that is moved by `arrow` and has the pixels around it that tell the grain, and its sides.
fn around(area: Area, arrow: [i64; 2], grain: i64) -> ([i64; 2], [usize; 2]) {
    let start = [i64::from(area.left) + arrow[0] - grain, i64::from(area.top) + arrow[1] - grain];
    (start, [area.width(), area.height()].map(|side| side as usize + 2 * grain as usize))
}

pub fn smooth(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// How much a spot covers so many radii from its stroke.
fn covered(far: f32) -> f32 {
    smooth((1.0 - far) / FADE)
}

/// What `work` makes of each of the items, in their order, with up to `threads` of them at the same time.
fn shared<T: Sync, R: Send, E: Send>(
    items: &[T],
    threads: usize,
    work: impl Fn(&T) -> Result<R, E> + Sync,
) -> Result<Vec<R>, E> {
    /// Fewer are not worth a thread.
    const LEAST: usize = 4;
    let threads = threads.min(items.len() / LEAST);
    if threads < 2 {
        return items.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let some = || -> Result<Vec<(usize, R)>, E> {
        let mut done = Vec::new();
        while let index = next.fetch_add(1, Ordering::Relaxed)
            && let Some(item) = items.get(index)
        {
            done.push((index, work(item)?));
        }
        Ok(done)
    };
    let mut done = std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads).map(|_| scope.spawn(some)).collect();
        let mut done = Vec::with_capacity(items.len());
        for thread in running {
            done.extend(thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))?);
        }
        Ok(done)
    })?;
    done.sort_unstable_by_key(|(index, _)| *index);
    Ok(done.into_iter().map(|(_, result)| result).collect())
}
