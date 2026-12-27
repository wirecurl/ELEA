//! Strokes: lines from point to point, or a single one.

use crate::{AROUND, CLEAR, Place, Spot, TOLERANCE, is_inside, sum};

/// So many stretches are looked at one by one; of more only those in a box that is near.
const TOGETHER: usize = 16;
/// How far apart the places of an outline are, in radii.
pub const STEP: f64 = 0.25;

/// From one point to the next.
#[derive(Debug, Clone, Copy)]
pub struct Stretch {
    from: Place,
    way: Place,
    /// The square of its length.
    length: f64,
}

impl Stretch {
    fn new([ax, ay]: Place, [bx, by]: Place) -> Self {
        let way = [bx - ax, by - ay];
        Self { from: [ax, ay], way, length: way[0] * way[0] + way[1] * way[1] }
    }

    fn at(&self, part: f64) -> Place {
        [self.from[0] + part * self.way[0], self.from[1] + part * self.way[1]]
    }

    /// The square of how far a place is from it.
    pub fn off(&self, [x, y]: Place) -> f64 {
        let (x, y) = (x - self.from[0], y - self.from[1]);
        let along = x * self.way[0] + y * self.way[1];
        let part = if self.length > 0.0 { (along / self.length).clamp(0.0, 1.0) } else { 0.0 };
        let (x, y) = (x - part * self.way[0], y - part * self.way[1]);
        x * x + y * y
    }
}

/// How far a place is from the stroke through `points`.
#[must_use]
pub fn off_stroke(place: Place, points: &[Place]) -> f64 {
    let stroke = Stroke::new(points);
    stroke.stretches.iter().map(|stretch| stretch.off(place)).fold(f64::INFINITY, f64::min).sqrt()
}

/// The points of a stroke without those that lie so close to the line between the ones around them. There is at least
/// one if there was any.
#[must_use]
pub fn simplified(points: &[Place], loose: f64) -> Vec<Place> {
    let Some(last) = points.len().checked_sub(1) else { return Vec::new() };
    let mut kept = vec![false; points.len()];
    (kept[0], kept[last]) = (true, true);
    let mut open = vec![(0, last)];
    while let Some((first, last)) = open.pop() {
        let stretch = Stretch::new(points[first], points[last]);
        let mut furthest = None;
        let mut distance = loose;
        for (index, point) in points.iter().enumerate().take(last).skip(first + 1) {
            let off = stretch.off(*point).sqrt();
            if off > distance {
                (furthest, distance) = (Some(index), off);
            }
        }
        if let Some(furthest) = furthest {
            kept[furthest] = true;
            open.extend([(first, furthest), (furthest, last)]);
        }
    }
    let mut left: Vec<_> = points.iter().zip(kept).filter(|(_, kept)| *kept).map(|(point, _)| *point).collect();
    // Of a dab, one is enough.
    if let [from, to] = left[..]
        && Stretch::new(from, to).length.sqrt() <= loose
    {
        left.truncate(1);
    }
    left
}

/// The least and the largest of the coordinates of places.
fn bounds(places: impl Iterator<Item = Place>) -> [Place; 2] {
    places.fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[low, high], place| {
        [
            std::array::from_fn(|axis| low[axis].min(place[axis])),
            std::array::from_fn(|axis| high[axis].max(place[axis])),
        ]
    })
}

#[derive(Debug, Clone)]
pub struct Stroke {
    stretches: Vec<Stretch>,
    /// What each [`TOGETHER`] of them lie in.
    boxes: Vec<[Place; 2]>,
}

impl Stroke {
    pub fn new(points: &[Place]) -> Self {
        let stretches: Vec<_> = match points {
            [only] => vec![Stretch::new(*only, *only)],
            _ => points.windows(2).map(|pair| Stretch::new(pair[0], pair[1])).collect(),
        };
        let ends = |stretch: &Stretch| [stretch.from, stretch.at(1.0)];
        let boxes = stretches.chunks(TOGETHER).map(|near| bounds(near.iter().flat_map(ends))).collect();
        Self { stretches, boxes }
    }

    /// The part it is in with `margin` around.
    pub fn bounds(&self, margin: f64) -> [Place; 2] {
        let [low, high] = bounds(self.boxes.iter().flatten().copied());
        [low.map(|at| at - margin), high.map(|at| at + margin)]
    }

    /// Its stretches that come nearer than `reach` to a place.
    pub fn near(&self, place: Place, reach: f64) -> impl Iterator<Item = &Stretch> {
        self.stretches
            .chunks(TOGETHER)
            .zip(&self.boxes)
            .filter(move |(_, [low, high])| {
                let off = |axis: usize| (low[axis] - place[axis]).max(place[axis] - high[axis]).max(0.0);
                off(0) * off(0) + off(1) * off(1) < reach * reach
            })
            .flat_map(|(stretches, _)| stretches)
            .filter(move |stretch| stretch.off(place) < reach * reach)
    }

    pub fn is_near(&self, place: Place, reach: f64) -> bool {
        self.near(place, reach).next().is_some()
    }

    /// Places on it, no further apart than `step`.
    pub fn along(&self, step: f64) -> impl Iterator<Item = Place> {
        self.stretches.iter().flat_map(move |stretch| {
            let steps = (stretch.length.sqrt() / step).ceil().max(1.0) as u32;
            (0..=steps).map(move |index| stretch.at(f64::from(index) / f64::from(steps)))
        })
    }

    /// Places so far from it, no further apart than `step`. It has these `points`.
    pub fn around(&self, points: &[Place], off: f64, step: f64) -> Vec<Place> {
        let round = (std::f64::consts::TAU * off / step).ceil() as u32;
        let turns: Vec<_> = (0..round)
            .map(|index| f64::from(index) / f64::from(round) * std::f64::consts::TAU)
            .map(|angle| [off * angle.cos(), off * angle.sin()])
            .collect();
        let ends = points.iter().flat_map(|point| turns.iter().map(|turn| sum(*point, *turn)));
        let beside = self.stretches.iter().flat_map(|stretch| {
            let length = stretch.length.sqrt();
            let steps = (length / step).ceil() as u32;
            let aside = [stretch.way[1] / length * off, -stretch.way[0] / length * off];
            (0..steps).flat_map(move |index| {
                let at = stretch.at((f64::from(index) + 0.5) / f64::from(steps));
                [sum(at, aside), sum(at, [-aside[0], -aside[1]])]
            })
        });
        ends.chain(beside).filter(|place| !self.is_near(*place, off * 0.999)).collect()
    }
}

/// How far from its stroke the outline of a spot with this radius is.
pub fn outline_off(radius: f64) -> f64 {
    (radius * AROUND).max(radius + CLEAR)
}

/// Whether two boxes have a place in common.
pub fn do_meet([low, high]: [Place; 2], [other_low, other_high]: [Place; 2]) -> bool {
    [0, 1].into_iter().all(|axis| low[axis] <= other_high[axis] && other_low[axis] <= high[axis])
}

pub fn length(points: &[Place]) -> f64 {
    points.windows(2).map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1])).sum()
}

/// A piece with what of its surroundings counts.
#[derive(Debug)]
pub struct Outlined {
    pub stroke: Stroke,
    pub radius: f64,
    pub from: Place,
    pub outline: Vec<Place>,
}

/// All pieces of `spots`, spot by spot, for a photo with these sides. The outline is only worked out for those that are
/// `wanted`.
pub fn outlined(spots: &[Spot], sides: Place, wanted: impl Fn(&Stroke, &Spot) -> bool) -> Vec<Vec<Outlined>> {
    let strokes: Vec<Vec<Stroke>> =
        spots.iter().map(|spot| spot.pieces.iter().map(|piece| Stroke::new(&piece.points)).collect()).collect();
    let beside = |own: (usize, usize)| {
        let around = strokes[own.0][own.1].bounds(outline_off(spots[own.0].radius));
        let strokes = strokes.iter().zip(spots).enumerate().flat_map(|(spot, (strokes, Spot { radius, .. }))| {
            strokes.iter().enumerate().map(move |(piece, stroke)| ((spot, piece), stroke, *radius))
        });
        strokes
            .filter(move |(piece, stroke, radius)| *piece != own && do_meet(stroke.bounds(*radius), around))
            .map(|(_, stroke, radius)| (stroke, radius))
            .collect::<Vec<_>>()
    };
    let one = |own: (usize, usize)| {
        let (spot, stroke) = (&spots[own.0], &strokes[own.0][own.1]);
        let piece = &spot.pieces[own.1];
        let outline = if spot.copies || !wanted(stroke, spot) {
            Vec::new()
        } else {
            let mut outline = stroke.around(&piece.points, outline_off(spot.radius), spot.radius * STEP);
            let beside = beside(own);
            outline.retain(|place| {
                is_inside(*place, sides, TOLERANCE)
                    && is_inside(sum(*place, piece.from), sides, TOLERANCE)
                    && !beside.iter().any(|(stroke, radius)| stroke.is_near(*place, *radius))
            });
            outline
        };
        Outlined { stroke: stroke.clone(), radius: spot.radius, from: piece.from, outline }
    };
    spots
        .iter()
        .enumerate()
        .map(|(spot, Spot { pieces, .. })| (0..pieces.len()).map(|piece| one((spot, piece))).collect())
        .collect()
}
