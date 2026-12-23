//! Where the detector sees text: patches of its map become rectangles in the photo, turned as the lines are.

use crate::photo::{Point, cells};

/// From here on the map says text. Low, so thin and pale letters are found; what is no text is told by [`MIN_SCORE`]
/// and by the recogniser.
const TEXT: f32 = 0.2;
/// A patch whose mean is below this is mostly not text.
const MIN_SCORE: f32 = 0.4;
/// Smaller patches, in cells of the map, are specks.
const MIN_CELLS: usize = 10;
const MIN_HEIGHT: f32 = 3.0;
/// The detector learned to see the middle of the lines only; this share of area over outline brings them back.
const SPREAD: f32 = 1.4;
/// A patch less long than this many heights may be a single character, which is upright more often than not.
const SHORT: f32 = 1.5;
/// How far from vertical a line may lean, as the sine, and still be one written up or down.
const UPWARDS: f32 = 0.35;
/// How much a line has to bend, in its heights, to be read along its bend.
const BENT: f32 = 0.35;
/// In how many places along a line its bend is measured, and how many of them have to show text.
const PLACES: usize = 32;
const MIN_PLACES: usize = 8;

/// The map of the detector: how likely each cell shows text.
pub struct Map<'a> {
    pub values: &'a [f32],
    pub width: usize,
    /// How many pixels of the photo a cell covers.
    pub scale: Point,
}

/// A line of text in the photo, in its pixels from the outer corner of the first.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// Where the line begins, at its upper edge.
    pub origin: Point,
    /// Along the line, of unit length.
    pub along: Point,
    pub length: f32,
    pub height: f32,
    pub bend: Option<Bend>,
}

/// The middle of a bent line: `y = a x² + b x + c` along and across its region, the text being `height` high there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bend {
    pub parabola: [f32; 3],
    pub start: f32,
    pub end: f32,
    pub height: f32,
}

impl Bend {
    pub fn middle(&self, x: f32) -> f32 {
        let [a, b, c] = self.parabola;
        (a * x + b) * x + c
    }

    pub fn slope(&self, x: f32) -> f32 {
        2.0 * self.parabola[0] * x + self.parabola[1]
    }
}

impl Region {
    /// The point `x` along the line and `y` down from its upper edge.
    pub fn at(&self, x: f32, y: f32) -> Point {
        Point {
            x: self.origin.x + x * self.along.x - y * self.along.y,
            y: self.origin.y + x * self.along.y + y * self.along.x,
        }
    }

    /// From where the text begins along its upper edge and back along its lower one.
    pub fn corners(&self) -> [Point; 4] {
        [self.at(0.0, 0.0), self.at(self.length, 0.0), self.at(self.length, self.height), self.at(0.0, self.height)]
    }

    /// The same region read from its other end.
    pub fn turned(&self) -> Self {
        let bend = self.bend.map(|bend| {
            let [a, b, c] = bend.parabola;
            // `y = f(x)` becomes `height - f(length - x)`.
            let parabola = [-a, 2.0 * a * self.length + b, self.height - (a * self.length + b) * self.length - c];
            Bend { parabola, start: self.length - bend.end, end: self.length - bend.start, height: bend.height }
        });
        Self {
            origin: self.at(self.length, self.height),
            along: Point { x: -self.along.x, y: -self.along.y },
            bend,
            ..*self
        }
    }
}

/// The lines in `map`, at most `limit`, the largest first.
pub fn regions(map: &Map, limit: usize) -> Vec<Region> {
    let mut patches = patches(map);
    patches.sort_by_key(|patch| std::cmp::Reverse(patch.len()));
    patches.iter().filter_map(|patch| region(patch, map)).take(limit).collect()
}

/// The cells of each connected patch of text that is large and sure enough.
fn patches(map: &Map) -> Vec<Vec<(usize, usize)>> {
    if map.width == 0 {
        return Vec::new();
    }
    let height = map.values.len() / map.width;
    let mut open: Vec<bool> = map.values[..height * map.width].iter().map(|&value| value > TEXT).collect();
    let mut found = Vec::new();
    for start in 0..open.len() {
        if !std::mem::take(&mut open[start]) {
            continue;
        }
        let mut patch = vec![(start % map.width, start / map.width)];
        let (mut next, mut sum) = (0, 0.0);
        while let Some(&(x, y)) = patch.get(next) {
            next += 1;
            sum += map.values[y * map.width + x];
            for row in y.saturating_sub(1)..(y + 2).min(height) {
                for column in x.saturating_sub(1)..(x + 2).min(map.width) {
                    if std::mem::take(&mut open[row * map.width + column]) {
                        patch.push((column, row));
                    }
                }
            }
        }
        if patch.len() >= MIN_CELLS && sum / cells(patch.len()) >= MIN_SCORE {
            found.push(patch);
        }
    }
    found
}

fn region(patch: &[(usize, usize)], map: &Map) -> Option<Region> {
    let cell = f32::midpoint(map.scale.x, map.scale.y);
    let points: Vec<Point> = patch
        .iter()
        .map(|&(x, y)| Point { x: (cells(x) + 0.5) * map.scale.x, y: (cells(y) + 0.5) * map.scale.y })
        .collect();
    let tight = around(&hull(patch, &points), cell)?;
    if tight.length.min(tight.height) < MIN_HEIGHT * cell {
        return None;
    }
    let tight = upright(&tight);
    let wide = widened(&tight, spread(tight.length, tight.height));
    let bend = bend(&points, &wide, map.scale.x * map.scale.y);
    Some(Region { bend, ..wide })
}

/// How far the detector's patch of these sides lies within the text.
fn spread(length: f32, height: f32) -> f32 {
    length * height * SPREAD / (2.0 * (length + height))
}

fn widened(region: &Region, by: f32) -> Region {
    Region {
        origin: region.at(-by, -by),
        length: region.length + 2.0 * by,
        height: region.height + 2.0 * by,
        ..region.clone()
    }
}

/// The corners of the convex hull of the patch, from the ends of its rows.
fn hull(patch: &[(usize, usize)], points: &[Point]) -> Vec<Point> {
    let mut rows = std::collections::BTreeMap::<usize, (Point, Point)>::new();
    for (&(_, y), &point) in patch.iter().zip(points) {
        let ends = rows.entry(y).or_insert((point, point));
        if point.x < ends.0.x {
            ends.0 = point;
        }
        if point.x > ends.1.x {
            ends.1 = point;
        }
    }
    let side = |ends: &mut dyn Iterator<Item = Point>| {
        let mut side = Vec::<Point>::new();
        for point in ends {
            while let [.., a, b] = side[..]
                && (b.x - a.x) * (point.y - a.y) - (b.y - a.y) * (point.x - a.x) <= 0.0
            {
                side.pop();
            }
            side.push(point);
        }
        side
    };
    // Down the right ends and up the left ones turns the same way all around.
    let mut hull = side(&mut rows.values().map(|ends| ends.1));
    hull.extend(side(&mut rows.values().rev().map(|ends| ends.0)));
    hull.dedup();
    hull
}

/// The smallest rectangle around the cells whose middles have this hull.
fn around(hull: &[Point], cell: f32) -> Option<Region> {
    let edges = hull.iter().zip(hull.iter().cycle().skip(1));
    let mut best: Option<Region> = None;
    for (from, to) in edges {
        let length = (to.x - from.x).hypot(to.y - from.y);
        // A single row has an edge there and one back, so there is a direction unless all is one cell.
        if length <= f32::EPSILON {
            continue;
        }
        let along = Point { x: (to.x - from.x) / length, y: (to.y - from.y) / length };
        let (mut left, mut right, mut top, mut bottom) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for point in hull {
            let (x, y) = (point.x * along.x + point.y * along.y, point.y * along.x - point.x * along.y);
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
        }
        let (length, height) = (right - left + cell, bottom - top + cell);
        if best.as_ref().is_none_or(|best| length * height < best.length * best.height) {
            let (left, top) = (left - cell / 2.0, top - cell / 2.0);
            let origin = Point { x: left * along.x - top * along.y, y: left * along.y + top * along.x };
            best = Some(Region { origin, along, length, height, bend: None });
        }
    }
    best
}

/// The rectangle with its sides named as text is written: along its longer side from left to right, or upwards when it
/// stands; a short one as close to upright as it gets.
fn upright(region: &Region) -> Region {
    let quarter = |region: &Region| Region {
        origin: region.at(region.length, 0.0),
        along: Point { x: -region.along.y, y: region.along.x },
        length: region.height,
        height: region.length,
        bend: None,
    };
    let (longer, shorter) = (region.length.max(region.height), region.length.min(region.height));
    if longer < SHORT * shorter {
        let sides = std::iter::successors(Some(region.clone()), |region| Some(quarter(region))).take(4);
        return sides.max_by(|a, b| a.along.x.total_cmp(&b.along.x)).unwrap_or_else(|| region.clone());
    }
    let region = if region.length >= region.height { region.clone() } else { quarter(region) };
    let backwards = if region.along.x.abs() < UPWARDS { region.along.y > 0.0 } else { region.along.x < 0.0 };
    if backwards { region.turned() } else { region }
}

/// The bend of the line whose cells of `area` lie at `points`, if it is bent enough to matter.
fn bend(points: &[Point], region: &Region, area: f32) -> Option<Bend> {
    if region.length < SHORT * region.height {
        return None;
    }
    let mut places = [(0.0, 0.0, 0.0); PLACES];
    for point in points {
        let (dx, dy) = (point.x - region.origin.x, point.y - region.origin.y);
        let (x, y) = (dx * region.along.x + dy * region.along.y, dy * region.along.x - dx * region.along.y);
        // Cut off to a place that exists.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let place = ((x / region.length * cells(PLACES)) as usize).min(PLACES - 1);
        places[place].0 += x;
        places[place].1 += y;
        places[place].2 += 1.0;
    }
    let middles: Vec<(f32, f32)> =
        places.iter().filter(|place| place.2 > 0.0).map(|&(x, y, count)| (x / count, y / count)).collect();
    if middles.len() < MIN_PLACES {
        return None;
    }
    let parabola = parabola(&middles, region.length)?;
    let (start, end) = (middles[0].0, middles[middles.len() - 1].0);
    let bend = Bend { parabola, start, end, height: 0.0 };
    // A shallow arc is as long as its chord with 8/3 of the square of its sag over it.
    let sag = (bend.middle(f32::midpoint(start, end)) - f32::midpoint(bend.middle(start), bend.middle(end))).abs();
    let chord = (end - start).hypot(bend.middle(end) - bend.middle(start));
    let length = chord + 8.0 / 3.0 * sag * sag / chord;
    let height = cells(points.len()) * area / length;
    if sag < BENT * height {
        return None;
    }
    let by = spread(length, height);
    Some(Bend { start: start - by, end: end + by, height: height + 2.0 * by, ..bend })
}

/// The parabola closest to the points by least squares, solved in lengths of the line to keep its digits.
fn parabola(points: &[(f32, f32)], length: f32) -> Option<[f32; 3]> {
    let mut rows = [[0.0_f64; 4]; 3];
    for &(x, y) in points {
        let x = f64::from(x / length);
        let powers = [x * x, x, 1.0];
        for (row, power) in rows.iter_mut().zip(powers) {
            for (sum, other) in row.iter_mut().zip([powers[0], powers[1], powers[2], f64::from(y)]) {
                *sum += power * other;
            }
        }
    }
    let solve = |column: usize| {
        let at = |row: usize, other: usize| rows[row][if other == column { 3 } else { other }];
        determinant(at)
    };
    let whole = determinant(|row, column| rows[row][column]);
    if whole.abs() < 1e-9 {
        return None;
    }
    // Back to single precision, which the photo's coordinates fit.
    #[expect(clippy::cast_possible_truncation)]
    let [a, b, c] = [0, 1, 2].map(|column| (solve(column) / whole) as f32);
    Some([a / (length * length), b / length, c])
}

fn determinant(at: impl Fn(usize, usize) -> f64) -> f64 {
    at(0, 0) * (at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)) - at(0, 1) * (at(1, 0) * at(2, 2) - at(1, 2) * at(2, 0))
        + at(0, 2) * (at(1, 0) * at(2, 1) - at(1, 1) * at(2, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 200;
    const HEIGHT: usize = 160;

    /// A map that shows text where `text` says so.
    fn drawn(text: impl Fn(f32, f32) -> bool) -> Vec<f32> {
        (0..WIDTH * HEIGHT)
            .map(|cell| if text(cells(cell % WIDTH), cells(cell / WIDTH)) { 0.9 } else { 0.05 })
            .collect()
    }

    fn found(values: &[f32]) -> Vec<Region> {
        regions(&Map { values, width: WIDTH, scale: Point { x: 2.0, y: 2.0 } }, 10)
    }

    fn near(a: f32, b: f32, by: f32) -> bool {
        (a - b).abs() <= by
    }

    /// Whether a cell lies in the bar around (100, 80) of these sides, turned by `degrees` clockwise.
    fn bar(degrees: f32, length: f32, height: f32) -> impl Fn(f32, f32) -> bool {
        let (sin, cos) = degrees.to_radians().sin_cos();
        move |x, y| {
            let (x, y) = (x - 100.0, y - 80.0);
            (x * cos + y * sin).abs() <= length / 2.0 && (y * cos - x * sin).abs() <= height / 2.0
        }
    }

    #[test]
    fn a_line_is_found_with_the_edge_the_detector_leaves_out() {
        let [line] = &found(&drawn(|x, y| (50.0..150.0).contains(&x) && (70.0..80.0).contains(&y)))[..] else {
            panic!("one line")
        };

        let by = 200.0 * 20.0 * SPREAD / (2.0 * 220.0);
        assert!(near(line.origin.x, 100.0 - by, 0.01) && near(line.origin.y, 140.0 - by, 0.01), "{line:?}");
        assert!(near(line.length, 200.0 + 2.0 * by, 0.01) && near(line.height, 20.0 + 2.0 * by, 0.01), "{line:?}");
        assert_eq!((line.along, line.bend), (Point { x: 1.0, y: 0.0 }, None));
    }

    #[test]
    fn lines_are_read_from_left_to_right_and_standing_ones_upwards() {
        for (degrees, reads) in
            [(0.0, 0.0), (30.0, 30.0), (-60.0, -60.0), (90.0, -90.0), (80.0, -100.0), (-85.0, -85.0)]
        {
            let [line] = &found(&drawn(bar(degrees, 100.0, 12.0)))[..] else { panic!("one line at {degrees}") };

            let angle = line.along.y.atan2(line.along.x).to_degrees();
            assert!(near(angle, reads, 2.0), "{degrees} reads at {angle}");
            assert!(line.length > 3.0 * line.height, "{line:?}");
            let middle = line.at(line.length / 2.0, line.height / 2.0);
            assert!(near(middle.x, 201.0, 2.0) && near(middle.y, 161.0, 2.0), "{middle:?}");
        }
    }

    #[test]
    fn a_single_character_stands_upright() {
        for degrees in [0.0, 20.0, 90.0, 170.0] {
            let [line] = &found(&drawn(bar(degrees, 20.0, 26.0)))[..] else { panic!("one at {degrees}") };
            assert!(line.along.x > 0.7, "{degrees}: {line:?}");
        }
    }

    #[test]
    fn specks_hairlines_and_doubts_are_no_text() {
        let mut doubtful = drawn(|_, _| false);
        doubtful[5000..5100].fill(0.3);
        doubtful[5200..5300].fill(0.3);
        doubtful[5400..5500].fill(0.3);

        assert_eq!(found(&drawn(|x, y| x < 3.0 && y < 3.0)), []);
        assert_eq!(found(&drawn(|_, y| near(y, 40.0, 0.5))), []);
        assert_eq!(found(&doubtful), []);
        assert_eq!(found(&drawn(|_, _| false)), []);
        assert_eq!(found(&vec![f32::NAN; WIDTH * HEIGHT]), []);
        assert_eq!(regions(&Map { values: &[], width: 0, scale: Point { x: 1.0, y: 1.0 } }, 10), []);
    }

    #[test]
    fn the_largest_lines_come_first_and_only_so_many() {
        let values = drawn(|x, y| y % 12.0 < 6.0 && x < 60.0 + y);
        let map = Map { values: &values, width: WIDTH, scale: Point { x: 1.0, y: 1.0 } };

        let lines = regions(&map, 3);

        assert_eq!(lines.len(), 3);
        assert!(lines.windows(2).all(|pair| pair[0].length >= pair[1].length), "{lines:?}");
        assert!(lines[0].origin.y > 100.0, "{lines:?}");
    }

    #[test]
    fn an_arc_is_followed_from_either_end() {
        // Part of a ring around (100, 150) with a radius of 100, twelve cells wide.
        let arc = drawn(|x, y| near((x - 100.0).hypot(y - 150.0), 100.0, 6.0) && y < 90.0);

        let [line] = &found(&arc)[..] else { panic!("one line") };
        let bend = line.bend.expect("bent");
        let turned = line.turned();
        let back = turned.bend.expect("bent");

        assert!(near(bend.height, 24.0 + 2.0 * 24.0 * SPREAD / 2.0, 6.0), "{bend:?}");
        for share in [0.2, 0.5, 0.8] {
            let x = bend.start + share * (bend.end - bend.start);
            let point = line.at(x, bend.middle(x));
            assert!(near((point.x - 201.0).hypot(point.y - 301.0), 200.0, 6.0), "{point:?} at {share}");
            let x = back.end - share * (back.end - back.start);
            let same = turned.at(x, back.middle(x));
            assert!(near(same.x, point.x, 0.1) && near(same.y, point.y, 0.1), "{same:?} and {point:?}");
        }
    }

    #[test]
    fn turning_twice_changes_nothing() {
        let bend = Bend { parabola: [0.01, -0.5, 20.0], start: 5.0, end: 90.0, height: 12.0 };
        let region = Region {
            origin: Point { x: 10.0, y: 20.0 },
            along: Point { x: 0.8, y: 0.6 },
            length: 100.0,
            height: 30.0,
            bend: Some(bend),
        };

        let twice = region.turned().turned();

        for (a, b) in region.corners().iter().zip(twice.corners()) {
            assert!(near(a.x, b.x, 0.001) && near(a.y, b.y, 0.001));
        }
        let twice = twice.bend.expect("bent");
        assert!(near(twice.middle(30.0), bend.middle(30.0), 0.001) && near(twice.start, 5.0, 0.001), "{twice:?}");
        let corners = region.turned().corners();
        assert!(near(corners[0].x, region.corners()[2].x, 0.001), "begins at the opposite corner");
    }
}
