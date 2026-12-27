//! The straight edges in a picture.

/// The longest side edges are looked for in. More pixels hardly make a line more exact but take longer.
pub const LONGEST: usize = 640;
/// Brightness has to change by this much from one pixel to the next for there to be an edge, of 255.
const FAINTEST: f32 = 4.0;
/// The cosine of how much the edge at a pixel may point another way than the line it is to belong to: 22.5 degrees.
const ALONG: f32 = 0.923_879_5;
/// The shortest line, in halves of the diagonal. Of what is round only shorter pieces are straight.
const SHORTEST: f64 = 0.05;
/// How far the pixels of a line may lie beside it on average, in pixels.
const WIDEST: f64 = 1.1;
/// How far it may bend, in pixels, and for its length: a lens bends the long ones.
const MOST_BENT: f64 = 0.45;
const BENT_BY_LENS: f64 = 0.006;

/// A straight edge. Its points count from the centre of the picture in halves of its diagonal, `x` to the right and `y`
/// down; seen from `from` to `to`, the brighter side is always the same.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub from: (f64, f64),
    pub to: (f64, f64),
}

impl Line {
    pub fn length(&self) -> f64 {
        (self.to.0 - self.from.0).hypot(self.to.1 - self.from.1)
    }

    /// Where it points, as a vector of length 1.
    pub fn direction(&self) -> (f64, f64) {
        let length = self.length();
        ((self.to.0 - self.from.0) / length, (self.to.1 - self.from.1) / length)
    }

    pub fn middle(&self) -> (f64, f64) {
        (f64::midpoint(self.from.0, self.to.0), f64::midpoint(self.from.1, self.to.1))
    }
}

/// Brightness, row by row.
struct Grey {
    width: usize,
    height: usize,
    values: Vec<f32>,
}

/// The edge at a pixel: how strong it is, and where it runs to.
#[derive(Clone, Copy, Default)]
struct Edge {
    strength: f32,
    across: f32,
    down: f32,
}

/// The lines of a picture of RGBA pixels.
pub fn lines(pixels: &[u8], width: usize, height: usize) -> Vec<Line> {
    let grey = Grey::of(pixels, width, height).softened();
    let half = (grey.width as f64).hypot(grey.height as f64) / 2.0;
    let edges = grey.edges();
    let mut free: Vec<bool> = edges.iter().map(|edge| edge.strength >= FAINTEST).collect();
    let mut found = Vec::new();
    let mut region = Vec::new();
    for seed in strongest_first(&edges) {
        if !free[seed] {
            continue;
        }
        grow(seed, &edges, &mut free, grey.width, &mut region);
        if (region.len() as f64) < SHORTEST * half {
            continue;
        }
        if let Some(Line { from, to }) =
            fitted(&region, &edges, grey.width).filter(|line| line.length() >= SHORTEST * half)
        {
            // The edge at a pixel is the one between it and the next.
            let at = |(x, y): (f64, f64)| {
                ((x + 1.0 - grey.width as f64 / 2.0) / half, (y + 1.0 - grey.height as f64 / 2.0) / half)
            };
            found.push(Line { from: at(from), to: at(to) });
        }
    }
    found
}

impl Grey {
    /// Scaled down to [`LONGEST`], each pixel the mean of those it covers.
    fn of(pixels: &[u8], width: usize, height: usize) -> Self {
        let brightness = |[red, green, blue, _]: &[u8; 4]| {
            0.299 * f32::from(*red) + 0.587 * f32::from(*green) + 0.114 * f32::from(*blue)
        };
        let rows: Vec<f32> = pixels.as_chunks::<4>().0.iter().map(brightness).collect();
        let longest = width.max(height);
        if longest <= LONGEST {
            return Self { width, height, values: rows };
        }
        let small = |side: usize| (side * LONGEST).div_ceil(longest).max(1);
        let (across, down) = (small(width), small(height));
        let narrow = shrunk(&rows, width, across);
        let turned = transposed(&narrow, across);
        let low = shrunk(&turned, height, down);
        Self { width: across, height: down, values: transposed(&low, down) }
    }

    /// Without the steps of single pixels, which would point edges their own way.
    fn softened(self) -> Self {
        let Self { width, height, values } = self;
        let across = |values: &[f32], width: usize| -> Vec<f32> {
            values
                .chunks_exact(width)
                .flat_map(|row| {
                    (0..width).map(|x| (row[x.saturating_sub(1)] + 2.0 * row[x] + row[(x + 1).min(width - 1)]) / 4.0)
                })
                .collect()
        };
        let turned = transposed(&across(&values, width), width);
        Self { width, height, values: transposed(&across(&turned, height), height) }
    }

    /// The edge between each pixel and the three to its right and below; none in the last row and column.
    fn edges(&self) -> Vec<Edge> {
        let Self { width, height, values } = self;
        let mut edges = vec![Edge::default(); values.len()];
        for y in 0..height.saturating_sub(1) {
            for x in 0..width.saturating_sub(1) {
                let at = y * width + x;
                let rising = values[at + width + 1] - values[at];
                let falling = values[at + 1] - values[at + width];
                let (right, below) = (f32::midpoint(rising, falling), f32::midpoint(rising, -falling));
                let strength = (right * right + below * below).sqrt();
                if strength > 0.0 {
                    edges[at] = Edge { strength, across: -below / strength, down: right / strength };
                }
            }
        }
        edges
    }
}

/// Each row of `width` values as `to` of them, which are the means of those they cover.
fn shrunk(values: &[f32], width: usize, to: usize) -> Vec<f32> {
    let step = width as f64 / to as f64;
    let mut result = Vec::with_capacity(values.len() / width * to);
    for row in values.chunks_exact(width) {
        for x in 0..to {
            let (start, end) = (x as f64 * step, (x + 1) as f64 * step);
            let mut sum = 0.0;
            let mut at = start as usize;
            while at < width && (at as f64) < end {
                let covered = end.min((at + 1) as f64) - start.max(at as f64);
                sum += f64::from(row[at]) * covered.max(0.0);
                at += 1;
            }
            result.push((sum / step) as f32);
        }
    }
    result
}

fn transposed(values: &[f32], width: usize) -> Vec<f32> {
    let height = values.len() / width;
    (0..width).flat_map(|x| (0..height).map(move |y| values[y * width + x])).collect()
}

/// The pixels with an edge, about by its strength: sorting them exactly would take longer than all the rest.
fn strongest_first(edges: &[Edge]) -> Vec<usize> {
    let rank = |edge: &Edge| (edge.strength * 4.0) as usize;
    let mut ranks = vec![Vec::new(); 4 * 256];
    for (at, edge) in edges.iter().enumerate().filter(|(_, edge)| edge.strength >= FAINTEST) {
        ranks[rank(edge)].push(at);
    }
    ranks.into_iter().rev().flatten().collect()
}

/// Collects the pixels around `seed` whose edges point the same way, and takes them.
fn grow(seed: usize, edges: &[Edge], free: &mut [bool], width: usize, region: &mut Vec<usize>) {
    region.clear();
    region.push(seed);
    free[seed] = false;
    let Edge { mut across, mut down, .. } = edges[seed];
    let mut next = 0;
    while let Some(&at) = region.get(next) {
        next += 1;
        // The last row and column have no edges, so there is a pixel on each side.
        for row in [at.wrapping_sub(width), at, at + width] {
            for near in [row.wrapping_sub(1), row, row + 1] {
                if !free.get(near).copied().unwrap_or(false) {
                    continue;
                }
                let edge = edges[near];
                let length = (across * across + down * down).sqrt();
                if edge.across * across + edge.down * down >= ALONG * length {
                    free[near] = false;
                    across += edge.across;
                    down += edge.down;
                    region.push(near);
                }
            }
        }
    }
}

/// The line through pixels; `None` when they are too wide or bent for one.
fn fitted(region: &[usize], edges: &[Edge], width: usize) -> Option<Line> {
    let points = region.iter().map(|&at| {
        let Edge { strength, across, down } = edges[at];
        ((at % width) as f64, (at / width) as f64, f64::from(strength), f64::from(across), f64::from(down))
    });
    let mut weight = 0.0;
    let (mut x, mut y) = (0.0, 0.0);
    let mut way = (0.0, 0.0);
    for (px, py, strength, across, down) in points.clone() {
        weight += strength;
        x += strength * px;
        y += strength * py;
        way = (way.0 + across, way.1 + down);
    }
    let (x, y) = (x / weight, y / weight);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for (px, py, strength, ..) in points.clone() {
        let (dx, dy) = (px - x, py - y);
        xx += strength * dx * dx;
        xy += strength * dx * dy;
        yy += strength * dy * dy;
    }
    // The direction in which they spread the most.
    let angle = 0.5 * (2.0 * xy).atan2(xx - yy);
    let (mut down, mut across) = angle.sin_cos();
    if across * way.0 + down * way.1 < 0.0 {
        (across, down) = (-across, -down);
    }
    let (mut first, mut last) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut beside = 0.0;
    for (px, py, strength, ..) in points.clone() {
        let along = (px - x) * across + (py - y) * down;
        let off = (py - y) * across - (px - x) * down;
        first = first.min(along);
        last = last.max(along);
        beside += strength * off * off;
    }
    let length = last - first;
    if (beside / weight).sqrt() > WIDEST + length * BENT_BY_LENS / 2.0 {
        return None;
    }
    // Where its thirds lie beside the line: those of an arc lie on both sides of it.
    let mut thirds = [(0.0, 0.0); 3];
    for (px, py, strength, ..) in points {
        let along = (px - x) * across + (py - y) * down;
        let off = (py - y) * across - (px - x) * down;
        let third = &mut thirds[(((along - first) / length * 3.0) as usize).min(2)];
        *third = (third.0 + strength * off, third.1 + strength);
    }
    let [start, middle, end] = thirds.map(|(sum, weight)| if weight > 0.0 { sum / weight } else { 0.0 });
    if (middle - f64::midpoint(start, end)).abs() > MOST_BENT.max(length * BENT_BY_LENS) {
        return None;
    }
    Some(Line { from: (x + first * across, y + first * down), to: (x + last * across, y + last * down) })
}
