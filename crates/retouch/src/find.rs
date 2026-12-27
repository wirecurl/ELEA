//! Where the patch of a spot comes from. The way to it is kept with the spot, so a photo looks as it did whatever
//! becomes of this.

use std::f64::consts::TAU;

use crate::photo::{Corners, Cutout, Picture};
use crate::stroke::{STEP, Stroke, length, outline_off, simplified};
use crate::usual::{Usual, distance, median};
use crate::{
    MAX_LENGTH, MAX_PIECES, NEAREST, Photo, Piece, Place, Spot, TOLERANCE, are_valid, has_patch, is_stroke, rounded,
    sides, sum,
};

/// From which misfit on a person should look at what a patch does. Of 900 random places in 13 photos and drawn faces
/// two thirds were below, with hardly a flaw to be seen; from 16 / 255 on one of two was visibly spoilt.
pub const POOR: f64 = 8.0 / 255.0;
/// The longer side of the copy that is searched.
const LONG: u32 = 1024;
/// How far a patch is from its spot at least beyond both radii: what rounding and the pixels of a small copy take.
const APART: f64 = 0.004;
/// How far away patches are looked for, in radii, and in how many directions. Both are finer for a stroke of several
/// pieces, whose ways are not improved one by one.
const NEAR: [f64; 8] = [2.1, 2.5, 3.0, 3.6, 4.4, 5.4, 6.6, 8.0];
const FAR: [f64; 10] = [2.1, 2.5, 3.0, 3.6, 4.4, 5.4, 6.6, 8.0, 10.0, 12.5];
/// How long the bits are that a stroke is searched in, in radii.
const BIT: f64 = 5.0;
/// How much better another patch has to be than to go on with that of the bit before.
const CHANGE: f64 = 0.004;
/// How much worse a patch is for each radius that it is further away.
const PER_RADIUS: f64 = 0.02;

/// How far beside a straight line a point is still on it.
const STRAIGHT: f64 = 2e-5;

/// How many places around a stroke are compared at most; more say no more. A few are enough where many bits are.
const MANY: usize = 160;
const FEW: usize = 32;

/// A photo in which patches are looked for.
#[derive(Debug, Clone)]
pub struct Finder {
    /// Of the photo.
    full: (u32, u32),
    sides: Place,
    /// Of the copy.
    size: (u32, u32),
    sums: Corners,
}

/// The patches of a stroke.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub pieces: Vec<Piece>,
    /// How badly the worst of them fits: about how far its tones are from what is around the spot, from 0 to 1.
    pub misfit: f64,
}

/// Where a bit of a stroke is compared with a patch, in pixels.
struct Bit {
    points: Vec<Place>,
    edge: Vec<([i64; 2], [f32; 3])>,
    /// Places where the spot ends, as those inside.
    seam: Vec<([i64; 2], [f32; 3], Vec<f32>)>,
    /// Places inside, each with how much of the tone of each place at the edge is expected there.
    inner: Vec<([i64; 2], Vec<f32>)>,
    /// How far the tones at the edge usually are from what those beside them make expect.
    rough: f32,
}

/// How a step at the seam counts in the search. Where a spot cuts into something, no patch goes on with that, and one
/// that is wrong all around the spot is worse: so by the whole of it a large step counts little more than one that is
/// seen. But only by the steps themselves does the search find the way to where an edge goes on.
#[derive(Clone, Copy)]
enum By {
    Steps,
    Whole,
}

/// What a stroke that is looked for has around it.
struct Around<'a> {
    finder: &'a Finder,
    stroke: Stroke,
    radius: f64,
    others: Vec<(Stroke, f64)>,
}

impl Finder {
    /// `picture` shows a photo of `full` pixels in any size.
    #[must_use]
    pub fn new(picture: &Picture, full: (u32, u32)) -> Self {
        let small = picture.reduced(LONG);
        let size = small.size();
        let Ok(cutout) = Cutout::read(&small, [0, 0], [size.0 as usize, size.1 as usize]);
        Self { full, sides: sides(full), size, sums: cutout.sums() }
    }

    fn long(&self) -> f64 {
        f64::from(self.size.0.max(self.size.1))
    }

    fn tone(&self, at: [i64; 2], half: i64) -> [f32; 3] {
        self.sums.mean(at, half).map(|value| value / 65535.0)
    }

    fn has(&self, [column, row]: [i64; 2]) -> bool {
        column >= 0 && row >= 0 && column < i64::from(self.size.0) && row < i64::from(self.size.1)
    }

    /// The patches for a stroke through `points`, that lie clear of the other spots; none when there is no room for
    /// any or no spot may have this stroke.
    #[must_use]
    pub fn find(&self, points: &[Place], radius: f64, others: &[Spot]) -> Option<Found> {
        if !is_stroke(points, radius, self.sides) || length(points) > MAX_LENGTH {
            return None;
        }
        // A stroke that was found before has points where its pieces met.
        let points = simplified(points, STRAIGHT);
        let around = Around::new(self, &points, radius, others);
        let bits = bits(&points, radius * BIT);
        let most = if bits.len() > 1 { FEW } else { MANY };
        let bits: Vec<_> = bits.into_iter().map(|points| around.bit(points, most)).collect();
        let pieces = match bits.as_slice() {
            [only] => vec![around.best(only)?],
            _ => around.pieces(&bits)?,
        };
        let misfit = around.misfit(&pieces)?;
        let told = |Piece { points: cut, from }: Piece| {
            let last = cut.len() - 1;
            // Those where it was only cut for the search say nothing.
            let told = cut.iter().enumerate().filter(|(at, point)| [0, last].contains(at) || points.contains(point));
            Piece { points: told.map(|(_, point)| rounded(*point)).collect(), from: rounded(from) }
        };
        Some(Found { pieces: pieces.into_iter().map(told).collect(), misfit })
    }

    /// [`Found::misfit`] of a spot as it is; none when a patch lies in what the spot or another one hides, or the
    /// spot may not be as it is.
    #[must_use]
    pub fn misfit(&self, spot: &Spot, others: &[Spot]) -> Option<f64> {
        if !are_valid(std::slice::from_ref(spot), self.full) {
            return None;
        }
        let points: Vec<_> = spot.pieces.iter().flat_map(|piece| &piece.points).copied().collect();
        Around::new(self, &points, spot.radius, others).misfit(&spot.pieces)
    }
}

impl<'a> Around<'a> {
    fn new(finder: &'a Finder, points: &[Place], radius: f64, others: &[Spot]) -> Self {
        let stroke = |spot: &Spot| {
            let radius = spot.radius;
            spot.pieces.iter().map(move |piece| (Stroke::new(&piece.points), radius)).collect::<Vec<_>>()
        };
        Self { finder, stroke: Stroke::new(points), radius, others: others.iter().flat_map(stroke).collect() }
    }

    /// Half the side of the squares that are compared.
    fn half(&self) -> i64 {
        (self.radius * 0.2 * self.finder.long()).round() as i64
    }

    fn pixel(&self, place: Place) -> [i64; 2] {
        place.map(|at| (at * self.finder.long()).floor() as i64)
    }

    /// `most` is how many places at the edge are asked.
    fn bit(&self, points: Vec<Place>, most: usize) -> Bit {
        /// More points of a stroke say no more.
        const POINTS: usize = 40;
        let stroke = Stroke::new(&points);
        let places = |off: f64| {
            let places = stroke.around(&points, off, self.radius * STEP).into_iter();
            let places = places
                .filter(|place| !self.stroke.is_near(*place, off * 0.96))
                .filter(|place| !self.others.iter().any(|(stroke, radius)| stroke.is_near(*place, *radius)))
                .map(|place| self.pixel(place))
                .filter(|at| self.finder.has(*at));
            let places: Vec<_> = places.collect();
            places.iter().step_by(places.len().div_ceil(most).max(1)).copied().collect::<Vec<_>>()
        };
        let edge: Vec<_> =
            places(outline_off(self.radius)).into_iter().map(|at| (at, self.finder.tone(at, self.half()))).collect();
        let seam = places(self.radius)
            .into_iter()
            .map(|at| (at, self.finder.tone(at, self.half() / 2), self.expected(at, &edge, None)))
            .collect();
        // The squares that are compared there leave little out.
        let rings = [(1, 0.0), (6, 0.4), (12, 0.8)].into_iter().flat_map(|(count, off)| {
            (0..count)
                .map(move |index| f64::from(index) / f64::from(count) * TAU)
                .map(move |angle| [off * angle.cos(), off * angle.sin()])
        });
        let inner = points
            .iter()
            .step_by(points.len().div_ceil(POINTS))
            .flat_map(|point| rings.clone().map(|ring| self.pixel(sum(*point, ring.map(|off| off * self.radius)))))
            .filter(|at| self.finder.has(*at))
            .map(|at| (at, self.expected(at, &edge, None)))
            .collect();
        let rough = (0..edge.len()).map(|index| {
            let (at, tone) = edge[index];
            let parts = self.expected(at, &edge, Some(index));
            distance(tone, mixed(edge.iter().map(|(_, tone)| *tone), &parts))
        });
        let rough = median(rough);
        Bit { points, edge, seam, inner, rough }
    }

    /// How much of each place at the edge there is in what is expected at a place, as in drawing.
    fn expected(&self, at: [i64; 2], edge: &[([i64; 2], [f32; 3])], without: Option<usize>) -> Vec<f32> {
        let soft = (self.radius * self.finder.long() / 8.0).powi(2);
        let parts = edge.iter().enumerate().map(|(index, (place, _))| {
            let far = ((place[0] - at[0]).pow(2) + (place[1] - at[1]).pow(2)) as f64;
            if without == Some(index) { 0.0 } else { (far + soft).recip() as f32 }
        });
        let parts: Vec<_> = parts.collect();
        let all: f32 = parts.iter().sum();
        parts.into_iter().map(|part| part / all).collect()
    }

    /// Whether the patch of a bit is in the photo and clear of all that spots hide.
    fn is_free(&self, bit: &Bit, from: Place) -> bool {
        has_patch(&bit.points, self.radius, from, self.finder.sides, TOLERANCE)
            && Stroke::new(&bit.points).along(self.radius).map(|point| sum(point, from)).all(|place| {
                !self.stroke.is_near(place, NEAREST * self.radius + APART)
                    && !self.others.iter().any(|(stroke, radius)| stroke.is_near(place, radius + self.radius))
            })
    }

    /// The square of how badly a patch fits a bit, if it may be there: how large a step there is where the spot ends
    /// once it is drawn, a part of how much it has to be changed, and what is in the patch that its own outline does
    /// not make expect.
    fn of(&self, bit: &Bit, from: Place, step_of: impl Fn(f64) -> f64) -> Option<f64> {
        if bit.edge.len() < 4 || !self.is_free(bit, from) {
            return None;
        }
        let arrow = from.map(|way| (way * self.finder.long()).round() as i64);
        let there = |at: [i64; 2]| [at[0] + arrow[0], at[1] + arrow[1]];
        let is_there: Vec<_> = bit.edge.iter().map(|(at, _)| self.finder.has(there(*at))).collect();
        let known: Vec<_> = is_there.iter().copied().filter(|is_there| *is_there).collect();
        if known.len() * 4 < bit.edge.len() * 3 {
            return None;
        }
        let tones: Vec<_> = bit.edge.iter().map(|(at, _)| self.finder.tone(there(*at), self.half())).collect();
        let difference =
            |here: [f32; 3], there: [f32; 3]| std::array::from_fn(|channel| here[channel] - there[channel]);
        let differences: Vec<[f32; 3]> =
            bit.edge.iter().zip(&tones).map(|((_, here), there)| difference(*here, *there)).collect();
        let all: Vec<_> = differences.iter().zip(&is_there).filter(|(_, is)| **is).map(|(one, _)| *one).collect();
        let usual = Usual::of(&all, 1.0)?;
        let trusts: Vec<_> = differences
            .iter()
            .zip(&is_there)
            .map(|(difference, is_there)| if *is_there { usual.trust(*difference) } else { 0.0 })
            .collect();
        let square = |far: f32| f64::from(far * far);

        let (mut step, mut level) = (0.0, 0.0);
        for (at, here, parts) in &bit.seam {
            let parts: Vec<_> = parts.iter().zip(&trusts).map(|(part, trust)| part * trust).collect();
            let all: f32 = parts.iter().sum();
            let change = mixed(differences.iter().copied(), &parts).map(|change| change / all);
            let there = self.finder.tone(there(*at), self.half() / 2);
            let far = (distance(difference(*here, there), change) - bit.rough).max(0.0);
            step += step_of(square(far)) / bit.seam.len() as f64;
            let change = distance(change, [0.0; 3]);
            level += (0.15 * square(change) + square((change - 0.12).max(0.0))) / bit.seam.len() as f64;
        }
        let (mut strange, mut worst) = (0.0, 0.0_f64);
        for (at, parts) in &bit.inner {
            let tone = self.finder.tone(there(*at), self.half());
            let mut far = distance(tone, mixed(tones.iter().copied(), parts));
            // Between the two sides of an edge that goes through the patch neither of them is expected.
            if far > 2.0 * bit.rough {
                far = tones.iter().map(|there| distance(tone, *there)).fold(far, f32::min);
            }
            let far = square((far - 2.0 * bit.rough).max(0.0));
            strange += far / bit.inner.len() as f64;
            worst = worst.max(far);
        }
        Some(step + level + strange + worst / 4.0)
    }

    /// What a patch costs in the search.
    fn cost(&self, bit: &Bit, from: Place, by: By) -> Option<f64> {
        let far = 1.0 + PER_RADIUS * from[0].hypot(from[1]) / self.radius;
        let step = |step: f64| match by {
            By::Steps => step,
            By::Whole => step / (1.0 + step / 0.02),
        };
        self.of(bit, from, step).map(|cost| cost * far * far)
    }

    fn ways<'b>(&self, far: &'b [f64], directions: u32) -> impl Iterator<Item = Place> + use<'b> {
        let radius = self.radius;
        far.iter().zip([0.0, 0.5].into_iter().cycle()).flat_map(move |(far, shift)| {
            let far = far * radius + APART;
            (0..directions)
                .map(move |index| (f64::from(index) + shift) / f64::from(directions) * TAU)
                .map(move |angle| [far * angle.cos(), far * angle.sin()])
        })
    }

    /// The best patch for a bit alone.
    fn best(&self, bit: &Bit) -> Option<Piece> {
        /// So many of the first ones are improved.
        const TOP: usize = 4;
        let ways: Vec<_> = self.ways(&NEAR, 24).collect();
        let found = [By::Steps, By::Whole].into_iter().flat_map(|by| {
            let mut found: Vec<_> = ways.iter().filter_map(|from| Some((self.cost(bit, *from, by)?, *from))).collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            found.truncate(TOP);
            found.into_iter().map(move |(cost, from)| self.improved(bit, from, cost, by))
        });
        let found = found.filter_map(|(_, from)| Some((self.cost(bit, from, By::Whole)?, from)));
        let (_, from) = found.min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(Piece { points: bit.points.clone(), from })
    }

    /// Goes in small steps to where a patch fits better.
    fn improved(&self, bit: &Bit, from: Place, cost: f64, by: By) -> (f64, Place) {
        let mut best = (cost, from);
        let mut step = self.radius * 0.4;
        while step * self.finder.long() > 0.5 {
            let before = best.0;
            for way in [[step, 0.0], [-step, 0.0], [0.0, step], [0.0, -step]] {
                let from = sum(best.1, way);
                if let Some(cost) = self.cost(bit, from, by)
                    && cost < best.0
                {
                    best = (cost, from);
                }
            }
            if best.0 >= before {
                step /= 2.0;
            }
        }
        best
    }

    /// The patches of a long stroke: for each bit the one that fits, where another one than before has its price.
    fn pieces(&self, bits: &[Bit]) -> Option<Vec<Piece>> {
        let ways: Vec<_> = self.ways(&FAR, 32).collect();
        let costs: Vec<Vec<f64>> = bits
            .iter()
            .map(|bit| ways.iter().map(|from| self.cost(bit, *from, By::Whole).unwrap_or(f64::INFINITY)).collect())
            .collect();
        if costs.iter().any(|costs| costs.iter().all(|cost| cost.is_infinite())) {
            return None;
        }
        let mut change = CHANGE;
        let chosen = loop {
            let chosen = cheapest(&costs, change);
            // One of the bits may have only patches that no other one can have, however dear a change is.
            if chosen.windows(2).filter(|pair| pair[0] != pair[1]).count() < MAX_PIECES {
                break chosen;
            }
            if change > 1.0 {
                return None;
            }
            change *= 1.6;
        };
        let mut pieces: Vec<(usize, Vec<Place>)> = Vec::new();
        for (bit, way) in bits.iter().zip(chosen) {
            match pieces.last_mut() {
                Some((before, points)) if *before == way => points.extend(&bit.points[1..]),
                _ => pieces.push((way, bit.points.clone())),
            }
        }
        let improved = |(way, points): (usize, Vec<Place>)| {
            let bit = self.bit(points, MANY);
            let piece = Piece { points: bit.points.clone(), from: ways[way] };
            let Some(cost) = self.cost(&bit, piece.from, By::Whole) else { return piece };
            let better = Piece { from: self.improved(&bit, piece.from, cost, By::Whole).1, ..piece.clone() };
            // What is better for all of it may be worse for one of its bits.
            let misfit = |piece: &Piece| self.misfit(std::slice::from_ref(piece)).unwrap_or(f64::INFINITY);
            if misfit(&better) < misfit(&piece) { better } else { piece }
        };
        Some(pieces.into_iter().map(improved).collect())
    }

    fn misfit(&self, pieces: &[Piece]) -> Option<f64> {
        let mut worst = 0.0_f64;
        for piece in pieces {
            for points in bits(&piece.points, self.radius * BIT) {
                worst = worst.max(self.of(&self.bit(points, MANY), piece.from, |step| step)?);
            }
        }
        Some(worst.sqrt())
    }
}

/// Which way each bit takes when they cost so much together and every change from one bit to the next `change`.
fn cheapest(costs: &[Vec<f64>], change: f64) -> Vec<usize> {
    let least = |sums: &[f64]| {
        let least = sums.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1));
        least.map_or((0, 0.0), |(way, sum)| (way, *sum))
    };
    let mut sums = vec![0.0; costs.first().map_or(0, Vec::len)];
    let mut before = Vec::with_capacity(costs.len());
    for costs in costs {
        let (best, sum) = least(&sums);
        let from = |way: usize| if sums[way] <= sum + change { (way, sums[way]) } else { (best, sum + change) };
        let ways: Vec<_> = (0..costs.len()).map(from).collect();
        sums = ways.iter().zip(costs).map(|((_, sum), cost)| sum + cost).collect();
        before.push(ways);
    }
    let mut way = least(&sums).0;
    let mut chosen = Vec::with_capacity(before.len());
    for ways in before.iter().rev() {
        chosen.push(way);
        way = ways[way].0;
    }
    chosen.reverse();
    chosen
}

/// Colours mixed by these parts.
fn mixed(tones: impl Iterator<Item = [f32; 3]>, parts: &[f32]) -> [f32; 3] {
    tones
        .zip(parts)
        .fold([0.0; 3], |sum, (tone, part)| [sum[0] + part * tone[0], sum[1] + part * tone[1], sum[2] + part * tone[2]])
}

/// A stroke cut into bits of about this length, each of which begins where the one before ends.
fn bits(points: &[Place], long: f64) -> Vec<Vec<Place>> {
    let count = (length(points) / long).round().max(1.0);
    let each = length(points) / count;
    let mut bits = vec![points[..1].to_vec()];
    let mut left = each;
    for pair in points.windows(2) {
        let (from, way) = (pair[0], [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]]);
        let length = way[0].hypot(way[1]);
        let mut at = 0.0;
        while bits.len() < count as usize && length - at > left {
            at += left;
            let cut = sum(from, way.map(|way| way * at / length));
            if let Some(bit) = bits.last_mut() {
                bit.push(cut);
            }
            bits.push(vec![cut]);
            left = each;
        }
        left -= length - at;
        if let Some(bit) = bits.last_mut() {
            bit.push(pair[1]);
        }
    }
    bits
}
