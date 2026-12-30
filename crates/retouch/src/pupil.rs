//! Finding the pupil that somebody points at.
//!
//! No amount of red tells a pupil from skin: that is as red in warm light as a pale pupil in daylight. So what is looked
//! for is a round thing that is clearly redder than all that is right around it, and around which there is an iris: a
//! colour that is no mixture of that of the pupil and what is further away, as the edge of a red dot on skin is.
//!
//! Only what goes beyond grey counts as red. It is taken once in parts of how bright a pixel is, which shows a pale pupil,
//! and once as it is, which shows one before a dark brown iris.

use std::ops::RangeInclusive;

use crate::eye::{DARK, EYE_RADII, Eye, LEAST, glow};
use crate::photo::{Area, Photo};
use crate::usual::{distance, median};
use crate::{Place, rounded};

/// How large a pupil is in the copy that it is looked for in, in pixels. In the photo itself it may be smaller.
const RADII: RangeInclusive<f64> = 4.0..=9.5;
const SMALLEST: f64 = 1.1;
/// How much further than twice the largest pupil the copy reaches, in pixels.
const AROUND: f64 = 36.0;
/// By how much the least reds differ that are tried, and down to which.
const STEP: f32 = 1.08;
const FAINTEST: f32 = 0.08;
/// How much redder a pupil is than what is right around it, in all directions but two of eight, and usually.
const JUMP: f32 = 1.8;
const USUAL_JUMP: f32 = 2.0;
/// How much more in what the red around it usually differs by.
const CLEAR: f32 = 5.0;
/// How far an iris is from any mixture of the pupil and what is beyond, in parts of how bright that is.
const THIRD: f32 = 0.12;
/// How much of the red of a pupil there is around it at most.
const LEFT: f32 = 0.25;
/// How much a pupil glows at least, and how much more than skin.
const RED: f32 = 1.35;
const OF_SKIN: f32 = 1.12;
/// How much more red than green and blue there is in a pupil at least, as shadows and noise may glow as much.
const MORE: f32 = 0.12;
/// How long a pupil is at most for its width, and one with half of it under a lid. That has to be so much redder than
/// what is around it, as fingers and folds are long as well.
const LONGEST: [f64; 2] = [1.4, 2.3];
const LONG_JUMP: f32 = 4.0;
/// On how many of eight sides there is an iris at least.
const SIDES: usize = 3;
/// How much of an ellipse as long and as wide it fills.
const FULL: f64 = 0.86;
/// How much further a pupil reaches at most than its reddest part, beside a pixel.
const GROWN: f64 = 1.15;
/// From how many times the radius of a pupil on what is found around it is another thing.
const WITHIN: f64 = 1.4;
/// How far on the way from what is around a pupil to what is in it begins what is drawn.
const BEGIN: f32 = 0.15;

/// The part of a photo that a pupil is looked for in, in a size that suits it.
struct Copy {
    /// How many pixels of the photo each of its own is long.
    every: u32,
    left: u32,
    top: u32,
    width: usize,
    height: usize,
    colors: Vec<[f32; 3]>,
    /// Whether it ends at the left, top, right and bottom because the photo does.
    ends: [bool; 4],
}

/// What is looked at.
struct Look<'a> {
    colors: &'a [[f32; 3]],
    glows: Vec<f32>,
    /// How red each pixel is in the way that is tried: none is as much as grey.
    reds: Vec<f32>,
    radii: RangeInclusive<f64>,
    /// Where somebody pointed at.
    at: Place,
}

/// Pixels that glow more than others around them.
struct Glow {
    middle: [f64; 2],
    radius: f64,
    inside: f32,
    /// The most that is around it.
    around: f32,
    /// How red it is half way between, in the way it was found.
    half: f32,
    jump: f32,
    /// How far it is from where somebody pointed at.
    off: f64,
}

/// The pupil closest to a place, no further away than `reach`, all in parts of the longer side; `None` when there is
/// none that surely is one. Those with a radius of up to `most` are looked for, and maybe larger ones.
pub fn find_eye<P: Photo>(photo: &P, at: Place, reach: f64, most: f64) -> Result<Option<Eye>, P::Error> {
    let long = f64::from(photo.size().0.max(photo.size().1));
    let mut best: Option<(Glow, Eye)> = None;
    for every in copies(long, most) {
        let scale = f64::from(every) / long;
        if let Some(copy) = Copy::read(photo, at.map(|at| at * long), reach * long, every)?
            && let Some(mut found) = copy.search(at.map(|at| at * long), reach / scale)
            && drawn(found.radius) * scale <= EYE_RADII[1]
        {
            let place = [copy.left, copy.top].map(|at| f64::from(at) / long);
            let eye = Eye {
                at: rounded([0, 1].map(|axis| place[axis] + found.middle[axis] * scale)),
                radius: (drawn(found.radius) * scale).max(EYE_RADII[0]),
                least: f64::from(found.around + BEGIN * (found.inside - found.around)).clamp(LEAST[0], LEAST[1]),
            };
            // One of another copy is compared in parts of the photo.
            found.off *= scale;
            found.radius *= scale;
            if best.as_ref().is_none_or(|(best, _)| found.is_better(best, reach)) {
                best = Some((found, eye));
            }
        }
    }
    Ok(best.map(|(_, eye)| eye))
}

/// The part of a photo of `size` pixels that [`find_eye`] reads.
#[must_use]
pub fn searched(size: (u32, u32), at: Place, reach: f64, most: f64) -> Area {
    let long = f64::from(size.0.max(size.1));
    copies(long, most)
        .last()
        .map_or(Area::whole((0, 0)), |every| around(size, at.map(|at| at * long), reach * long, every))
}

/// How many pixels of a photo each one of the copies is long that pupils of up to so large a radius are looked for in.
fn copies(long: f64, most: f64) -> impl Iterator<Item = u32> {
    let most = most.min(EYE_RADII[1]) * long;
    std::iter::successors(Some(1_u32), |every| every.checked_mul(2))
        .take_while(move |every| f64::from(*every) * *RADII.start() <= most)
}

/// The part of a photo that such a copy is made of, all in pixels.
fn around(size: (u32, u32), at: Place, reach: f64, every: u32) -> Area {
    let half = reach + (2.0 * RADII.end() + AROUND) * f64::from(every);
    let along = |at: f64, side: u32| {
        let from = ((at - half).max(0.0) as u32) / every * every;
        (from, ((at + half).max(0.0).ceil() as u32).min(side))
    };
    let ((left, right), (top, bottom)) = (along(at[0], size.0), along(at[1], size.1));
    Area { left, top, right, bottom }
}

/// The radius of what is drawn, which fades from its edge to that of the pupil, for one of so many pixels and what is
/// between it and the iris.
pub fn drawn(radius: f64) -> f64 {
    (radius + 1.0) * 1.25
}

impl Glow {
    /// Whether it is clearly closer to where somebody pointed at, or as close and clearer. One within the other needs only
    /// half of that, as an iris may be redder than the white around it.
    fn is_better(&self, than: &Self, reach: f64) -> bool {
        let part = if self.radius * WITHIN < than.radius {
            0.5
        } else if than.radius * WITHIN < self.radius {
            2.0
        } else {
            1.0
        };
        self.off < than.off - reach / 4.0 || (self.off < than.off + reach / 4.0 && self.jump > part * than.jump)
    }
}

impl Copy {
    fn read<P: Photo>(photo: &P, at: Place, reach: f64, every: u32) -> Result<Option<Self>, P::Error> {
        let size = photo.size();
        let Area { left, top, right, bottom } = around(size, at, reach, every);
        let (width, height) = (right.saturating_sub(left) / every, bottom.saturating_sub(top) / every);
        if width < 3 || height < 3 {
            return Ok(None);
        }
        let mut colors = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height {
            let strip =
                Area { left, top: top + row * every, right: left + width * every, bottom: top + (row + 1) * every };
            let pixels = photo.read(strip)?;
            let mut sums = vec![[0_u64; 3]; width as usize];
            for line in pixels.chunks_exact(strip.width() as usize) {
                for (sum, pixels) in sums.iter_mut().zip(line.chunks_exact(every as usize)) {
                    for pixel in pixels {
                        sum.iter_mut().zip(pixel).for_each(|(sum, value)| *sum += u64::from(*value));
                    }
                }
            }
            let share = (u64::from(every).pow(2) * 65535) as f32;
            colors.extend(sums.into_iter().map(|sum| sum.map(|value| value as f32 / share)));
        }
        let ends = [left == 0, top == 0, right + every > size.0, bottom + every > size.1];
        Ok(Some(Self { every, left, top, width: width as usize, height: height as usize, colors, ends }))
    }

    /// Each pixel as the mean of those around it.
    fn smoothed(&self) -> Vec<[f32; 3]> {
        let along = |at: usize, side: usize| at.saturating_sub(1)..(at + 2).min(side);
        let mean = |index: usize| {
            let (mut sum, mut count) = ([0.0; 3], 0.0);
            for row in along(index / self.width, self.height) {
                for column in along(index % self.width, self.width) {
                    let color = self.colors[row * self.width + column];
                    sum = std::array::from_fn(|channel| sum[channel] + color[channel]);
                    count += 1.0;
                }
            }
            sum.map(|sum| sum / count)
        };
        (0..self.colors.len()).map(mean).collect()
    }

    fn search(&self, at: Place, reach: f64) -> Option<Glow> {
        let place = [self.left, self.top];
        let at = [0, 1].map(|axis| (at[axis] - f64::from(place[axis])) / f64::from(self.every));
        let look = |colors: &[[f32; 3]], radii: RangeInclusive<f64>| {
            let glows: Vec<f32> = colors.iter().map(|color| glow(*color)).collect();
            // A dark iris may glow as much as a pupil before it, which has more red all the same.
            let more = colors.iter().map(|[red, green, blue]| red - green.max(*blue)).collect();
            let reds = [glows.iter().map(|glow| glow - 1.0).collect(), more];
            let found = reds.map(|reds| {
                self.brightest(&Look { colors, glows: glows.clone(), reds, radii: radii.clone(), at }, reach)
            });
            better(found, reach)
        };
        let small = if self.every == 1 { look(&self.colors, SMALLEST..=*RADII.start()) } else { None };
        better([look(&self.smoothed(), RADII), small], reach)
    }

    /// The best pupil among all that glow more than some amount and more than what is around them.
    fn brightest(&self, look: &Look, reach: f64) -> Option<Glow> {
        let mut best: Option<Glow> = None;
        let near = self.near(look.at, reach);
        let mut least = near.iter().map(|index| look.reds[*index]).fold(0.0, f32::max) / STEP;
        while least > FAINTEST {
            let mut seen = vec![false; look.reds.len()];
            for start in &near {
                if look.reds[*start] < least || seen[*start] {
                    continue;
                }
                let pixels = self.joined(&look.reds, least, *start, &mut seen);
                if let Some(found) = pixels.and_then(|pixels| self.judged(look, &pixels))
                    && best.as_ref().is_none_or(|best| found.is_better(best, reach))
                {
                    best = Some(found);
                }
            }
            least /= STEP;
        }
        best.map(|found| self.grown(look, found))
    }

    /// The same with what a glint cuts off from it: all that hangs together with it and is at least half as red.
    fn grown(&self, look: &Look, found: Glow) -> Glow {
        let half = found.half;
        let near = self.near(found.middle, found.radius);
        let Some(start) = near.into_iter().max_by(|a, b| look.reds[*a].total_cmp(&look.reds[*b])) else {
            return found;
        };
        let pixels = self.joined(&look.reds, half, start, &mut vec![false; look.reds.len()]).unwrap_or_default();
        let radius = pixels.iter().map(|index| self.off(*index, found.middle)).fold(0.0, f64::max);
        if radius > found.radius * GROWN + 1.0 { found } else { Glow { radius: radius.max(found.radius), ..found } }
    }

    /// The pixels no further than `reach` from a place.
    fn near(&self, at: Place, reach: f64) -> Vec<usize> {
        let is_near = |index: &usize| self.off(*index, at) <= reach.max(1.0);
        (0..self.colors.len()).filter(is_near).collect()
    }

    fn off(&self, index: usize, at: Place) -> f64 {
        let (column, row) = (index % self.width, index / self.width);
        (column as f64 + 0.5 - at[0]).hypot(row as f64 + 0.5 - at[1])
    }

    /// The pixels that glow at least so much and hang together with one, with the holes in them; none when they reach
    /// the end of the copy, but for that of the photo.
    fn joined(&self, glows: &[f32], least: f32, start: usize, seen: &mut [bool]) -> Option<Vec<usize>> {
        let most = (std::f64::consts::PI * (RADII.end() * 1.3).powi(2)) as usize;
        let mut pixels = vec![start];
        seen[start] = true;
        let mut next = 0;
        let mut is_whole = true;
        while next < pixels.len() {
            for (index, is_inside) in self.beside(pixels[next]) {
                is_whole &= is_inside;
                if is_inside && !seen[index] && glows[index] >= least {
                    seen[index] = true;
                    pixels.push(index);
                }
            }
            next += 1;
        }
        (is_whole && pixels.len() <= most).then(|| self.filled(&pixels))
    }

    /// The four pixels beside one, and whether each of them is in the copy or beyond the photo; those beyond are itself.
    fn beside(&self, index: usize) -> [(usize, bool); 4] {
        let (column, row) = (index % self.width, index / self.width);
        let [left, top, right, bottom] = self.ends;
        [
            if column > 0 { (index - 1, true) } else { (index, left) },
            if row > 0 { (index - self.width, true) } else { (index, top) },
            if column + 1 < self.width { (index + 1, true) } else { (index, right) },
            if row + 1 < self.height { (index + self.width, true) } else { (index, bottom) },
        ]
    }

    /// The same with all that they enclose.
    fn filled(&self, pixels: &[usize]) -> Vec<usize> {
        let columns = || pixels.iter().map(|index| index % self.width);
        let rows = || pixels.iter().map(|index| index / self.width);
        let (left, right) = (columns().min().unwrap_or(0), columns().max().unwrap_or(0));
        let (top, bottom) = (rows().min().unwrap_or(0), rows().max().unwrap_or(0));
        // With an edge around it, from which all is reached that is not enclosed.
        let (width, height) = (right - left + 3, bottom - top + 3);
        let mut is_open = vec![true; width * height];
        for index in pixels {
            is_open[(index / self.width - top + 1) * width + index % self.width - left + 1] = false;
        }
        let mut waiting = vec![0];
        is_open[0] = false;
        let mut outside = vec![false; width * height];
        while let Some(index) = waiting.pop() {
            outside[index] = true;
            let (column, row) = (index % width, index / width);
            let beside = [
                (column > 0).then(|| index - 1),
                (column + 1 < width).then(|| index + 1),
                (row > 0).then(|| index - width),
                (row + 1 < height).then(|| index + width),
            ];
            for index in beside.into_iter().flatten() {
                if std::mem::take(&mut is_open[index]) {
                    waiting.push(index);
                }
            }
        }
        let inside = (1..height - 1).flat_map(|row| (1..width - 1).map(move |column| (column, row)));
        inside
            .filter(|(column, row)| !outside[row * width + column])
            .map(|(column, row)| (row - 1 + top) * self.width + column - 1 + left)
            .collect()
    }

    /// Whether pixels are a pupil.
    fn judged(&self, look: &Look, pixels: &[usize]) -> Option<Glow> {
        let Look { colors, glows, reds, at, .. } = look;
        let (middle, long, wide, full) = self.shape(pixels);
        if long > LONGEST[1] * wide || full < FULL {
            return None;
        }
        let radius = pixels.iter().map(|index| self.off(*index, middle)).fold(0.0, f64::max);
        if !look.radii.contains(&radius) {
            return None;
        }
        let glowing = median(pixels.iter().map(|index| glows[*index]));
        let more = median(pixels.iter().map(|index| colors[*index][0] - colors[*index][1].max(colors[*index][2])));
        if glowing < RED || more < MORE {
            return None;
        }
        let inside = median(pixels.iter().map(|index| reds[*index]));
        let mut is_inside = vec![false; colors.len()];
        for index in pixels {
            is_inside[*index] = true;
        }
        let ring = |from: f64, to: f64| {
            let mut sectors: [Vec<usize>; 8] = Default::default();
            for (index, is_inside) in is_inside.iter().enumerate() {
                if (from..to).contains(&self.off(index, middle)) && !is_inside {
                    let (x, y) = ((index % self.width) as f64 + 0.5, (index / self.width) as f64 + 0.5);
                    let turn = (y - middle[1]).atan2(x - middle[0]) / std::f64::consts::TAU + 0.5;
                    sectors[(turn * 8.0) as usize % 8].push(index);
                }
            }
            sectors
        };
        let beside = ring(radius + 0.5, radius * 1.5 + 1.0);
        let around = |sector: &Vec<usize>| {
            let usual = median(sector.iter().map(|index| reds[*index]));
            (usual, median(sector.iter().map(|index| (reds[*index] - usual).abs())))
        };
        let (mut around, mut noise): (Vec<f32>, Vec<f32>) =
            beside.iter().filter(|sector| !sector.is_empty()).map(around).unzip();
        around.sort_unstable_by(f32::total_cmp);
        noise.sort_unstable_by(f32::total_cmp);
        let (most, usual) = (*around.get(around.len().checked_sub(3)?)?, around[around.len() / 2]);
        let jump = if long > LONGEST[0] * wide { LONG_JUMP } else { JUMP };
        if inside < jump * most || inside < USUAL_JUMP * usual || inside - most < CLEAR * noise[noise.len() / 2] {
            return None;
        }
        let usual = |sector: &[usize]| median(sector.iter().map(|index| reds[*index]));
        let own = usual_color(&pixels.iter().map(|index| colors[*index]));
        let close = ring(radius, radius * 1.5 + 0.5);
        let far = ring(long * 2.0 + 1.0, long * 3.6 + 1.0);
        let has_iris: [bool; 8] = std::array::from_fn(|at| {
            let [close, far] = [&close[at], &far[at]];
            is_third(colors, own, close, far) && usual(close) - usual(far) < LEFT * (inside - usual(far))
        });
        // On two sides, as what is on one may be a shadow.
        let is_across = |at: usize| (3..6).any(|by| has_iris[(at + by) % 8] || far[(at + by) % 8].is_empty());
        let sides = has_iris.iter().filter(|has_iris| **has_iris).count();
        if sides < SIDES || !(0..8).any(|at| has_iris[at] && is_across(at)) {
            return None;
        }
        // Neither the iris nor skin, which may glow more, is to change, unless an iris glows as much as the pupil.
        let third = |sectors: &[Vec<usize>; 8]| {
            let glow = |sector: &Vec<usize>| median(sector.iter().map(|index| glows[*index]));
            let mut usual: Vec<f32> = sectors.iter().filter(|sector| !sector.is_empty()).map(glow).collect();
            usual.sort_unstable_by(f32::total_cmp);
            usual.len().checked_sub(3).map(|index| usual[index])
        };
        let skin = third(&far).unwrap_or(1.0);
        if glowing < OF_SKIN * skin {
            return None;
        }
        let around = third(&beside).unwrap_or(1.0).min(glowing / OF_SKIN).max(skin);
        Some(Glow {
            middle,
            radius,
            inside: glowing,
            around,
            half: f32::midpoint(inside, most),
            jump: inside / most.max(FAINTEST),
            off: ((middle[0] - at[0]).hypot(middle[1] - at[1]) - radius).max(0.0),
        })
    }

    /// The middle of pixels, half the length and width of an ellipse like them, and how much of that they fill.
    fn shape(&self, pixels: &[usize]) -> (Place, f64, f64, f64) {
        let count = pixels.len() as f64;
        let place = |index: &usize| [(index % self.width) as f64 + 0.5, (index / self.width) as f64 + 0.5];
        let middle = [0, 1].map(|axis| pixels.iter().map(|index| place(index)[axis]).sum::<f64>() / count);
        let spread = |a: usize, b: usize| {
            pixels.iter().map(|index| (place(index)[a] - middle[a]) * (place(index)[b] - middle[b])).sum::<f64>()
                / count
        };
        // A pixel is a square and no point.
        let (across, down, both) = (spread(0, 0) + 1.0 / 12.0, spread(1, 1) + 1.0 / 12.0, spread(0, 1));
        let (half, root) = (f64::midpoint(across, down), ((across - down) / 2.0).hypot(both));
        let (long, wide) = (2.0 * (half + root).sqrt(), 2.0 * (half - root).max(1.0 / 12.0).sqrt());
        (middle, long, wide, count / (std::f64::consts::PI * long * wide))
    }
}

/// The better one of two, the first when none is.
fn better([one, other]: [Option<Glow>; 2], reach: f64) -> Option<Glow> {
    match (one, other) {
        (Some(one), Some(other)) => Some(if other.is_better(&one, reach) { other } else { one }),
        (one, other) => one.or(other),
    }
}

/// Whether what is close to a pupil is no mixture of its colour and that of what is further away, as the edge of a dot on
/// skin is, but a colour of its own: that of an iris.
fn is_third(colors: &[[f32; 3]], own: [f32; 3], close: &[usize], far: &[usize]) -> bool {
    if close.len() < 2 || far.len() < 4 {
        return false;
    }
    // The brighter part of it, as white and lid may both be there, but no glint.
    let mut far: Vec<[f32; 3]> = far.iter().map(|index| colors[*index]).collect();
    far.sort_unstable_by(|a, b| light(*a).total_cmp(&light(*b)));
    let far = &far[far.len() * 13 / 20..far.len() * 19 / 20];
    let beyond = usual_color(&far.iter().copied());
    let noise = median(far.iter().map(|color| distance(*color, beyond)));
    let way: [f32; 3] = std::array::from_fn(|channel| beyond[channel] - own[channel]);
    let long = way.iter().map(|way| way * way).sum::<f32>().max(f32::EPSILON);
    let off = median(close.iter().map(|index| {
        let color = colors[*index];
        let part = (0..3).map(|channel| (color[channel] - own[channel]) * way[channel]).sum::<f32>() / long;
        distance(color, std::array::from_fn(|channel| own[channel] + part.clamp(0.0, 1.0) * way[channel]))
    }));
    off > (THIRD * (light(beyond) + DARK)).max(3.0 * noise)
}

fn light(color: [f32; 3]) -> f32 {
    color.into_iter().fold(0.0, f32::max)
}

fn usual_color(colors: &(impl Iterator<Item = [f32; 3]> + Clone)) -> [f32; 3] {
    std::array::from_fn(|channel| median(colors.clone().map(|color| color[channel])))
}
