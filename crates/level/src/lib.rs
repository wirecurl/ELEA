//! How a photo has to be turned and tilted for what is upright in it to stand upright, found by its lines alone.
//!
//! What is upright runs to one point in the picture. Where that lies tells how the camera was tilted. Without anything
//! upright a horizon tells how it was turned. It rather finds nothing than something wrong.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in a picture, far below where a float gets inexact"
)]

mod family;
mod lines;

use family::Family;
use lines::{LONGEST, Line, lines};

/// The smallest side of a picture in which lines say anything, in pixels, once it is as small as they are looked for in.
const TINIEST: usize = 64;
/// What a perspective of 100 stands for, as a tangent, and how far its camera is from the picture, as in the edit.
const STEEPEST: f64 = 0.577_350_269_189_625_8;
const DISTANCE: f64 = 1.2;

/// How far from upright a line may be to be asked about it, as a tangent: 27 degrees.
const NEARLY: f64 = 0.51;
/// The most a photo is turned by what is upright in it, and by a horizon, in degrees. More was meant to be so, or is no
/// horizon.
const MOST_TURNED: f64 = 10.0;
const MOST_LEVELLED: f64 = 7.0;
/// The most it is tilted, of 100. A camera that looked up steeper was meant to.
const MOST_TILTED: f64 = 55.0;
const MOST_TILTED_ACROSS: f64 = 20.0;
/// How much of the length of all lines that are about upright has to agree on where that is, and of those that are about
/// level on one wall.
const MOST_OF_THEM: f64 = 0.45;
const NEARLY_ALL: f64 = 0.7;

/// How far a piece of a horizon may lie beside it, in halves of the diagonal.
const SMOOTH: f64 = 0.006;

/// What has to be done to a photo as it lies, in the numbers of its edit. All are 0 for one that is level.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Level {
    /// Degrees clockwise, in tenths.
    pub straighten: f64,
    /// Whole numbers from -100 to 100.
    pub vertical: f64,
    pub horizontal: f64,
}

/// How a photo of RGBA pixels has to be turned and tilted once it is mirrored and then turned clockwise by quarters;
/// `None` when nothing in it tells.
#[must_use]
pub fn level(pixels: &[u8], (width, height): (u32, u32), mirrored: bool, quarter_turns: u8) -> Option<Level> {
    let (width, height) = (width as usize, height as usize);
    if width.checked_mul(height).and_then(|count| count.checked_mul(4)) != Some(pixels.len()) {
        return None;
    }
    let longest = width.max(height).max(1);
    if width.min(height) * LONGEST.min(longest) / longest < TINIEST {
        return None;
    }
    let half = (width as f64).hypot(height as f64) / 2.0;
    let seen = |(mut x, mut y): (f64, f64)| {
        if mirrored {
            x = -x;
        }
        for _ in 0..quarter_turns % 4 {
            (x, y) = (-y, x);
        }
        (x, y)
    };
    let lines: Vec<Line> = lines(pixels, width, height)
        .into_iter()
        .map(|line| Line { from: seen(line.from), to: seen(line.to) })
        .collect();
    let (across, down) = if quarter_turns % 2 == 1 { (height, width) } else { (width, height) };
    let frame = (across as f64 / half, down as f64 / half);
    match uprights(&lines, frame) {
        Some(family) => by_uprights(&lines, &family, frame),
        None => by_horizon(&lines, frame),
    }
}

/// What stands upright, if that is certain.
fn uprights(lines: &[Line], (across, down): (f64, f64)) -> Option<Family> {
    let steep: Vec<Line> = lines.iter().copied().filter(|line| slant(line).recip().abs() < NEARLY).collect();
    let all: f64 = steep.iter().map(Line::length).sum();
    Family::of(&steep).filter(|family| {
        family.is_certain()
            && family.length > MOST_OF_THEM * all
            && family.length > 0.35 * down
            && family.spread > 0.45 * across
    })
}

/// `None` when the photo was not taken to be upright.
fn by_uprights(lines: &[Line], family: &Family, (_, down): (f64, f64)) -> Option<Level> {
    let vertical = -DISTANCE * family.meet / (1.0 + family.lean * family.lean);
    let (horizontal, vertical) = facing(lines, family, down).unwrap_or((family.lean * vertical, vertical));
    let (horizontal, vertical) = (whole(horizontal), whole(vertical));
    let turned = degrees(straight(family.lean, horizontal, vertical));
    let is_meant = turned.abs() > MOST_TURNED || vertical.abs() > MOST_TILTED || horizontal.abs() > MOST_TILTED_ACROSS;
    (!is_meant).then(|| tidied(turned, vertical, horizontal))
}

/// The tilt that makes a wall face the camera, when that nearly did.
fn facing(lines: &[Line], uprights: &Family, down: f64) -> Option<(f64, f64)> {
    // Turned on its side, what lies level is upright.
    let on_side = |(x, y): (f64, f64)| (y, x);
    let flat: Vec<Line> = lines
        .iter()
        .filter(|line| slant(line).abs() < NEARLY)
        .map(|line| Line { from: on_side(line.from), to: on_side(line.to) })
        .collect();
    let all: f64 = flat.iter().map(Line::length).sum();
    let levels = Family::of(&flat)
        .filter(|levels| levels.is_certain() && levels.length > NEARLY_ALL * all && levels.spread > 0.4 * down)?;
    // Both families run to a point infinitely far away then: h lean + v = -d meet, h + v lean = -d meet.
    let (first, second) = (-DISTANCE * uprights.meet, -DISTANCE * levels.meet);
    let determinant = uprights.lean * levels.lean - 1.0;
    let horizontal = (first * levels.lean - second) / determinant;
    let vertical = (uprights.lean * second - first) / determinant;
    // For a wall that nearly faced it, both then cross at a right angle.
    let skew = degrees(straight(uprights.lean, whole(horizontal), whole(vertical)))
        + degrees(straight(levels.lean, whole(vertical), whole(horizontal)));
    (whole(horizontal).abs() <= MOST_TILTED_ACROSS && skew.abs() < 1.0).then_some((horizontal, vertical))
}

/// Without anything upright, a straight edge from one side to the other with the sky above it.
fn by_horizon(lines: &[Line], (across, _): (f64, f64)) -> Option<Level> {
    let flat = lines.iter().filter(|line| slant(line).abs() < NEARLY);
    let longest = flat.clone().max_by(|one, other| one.length().total_cmp(&other.length()))?;
    // The sky is brighter than what is below it, and the brighter side is on the left of a line.
    if longest.direction().0 < 0.0 {
        return None;
    }
    let (x, y) = longest.middle();
    let slope = slant(longest);
    let is_part = |line: &&Line| {
        line.direction().0 > 0.0
            && [line.from, line.to].iter().all(|(px, py)| (py - y - slope * (px - x)).abs() < SMOOTH)
    };
    // What stands in front of it parts it.
    let (mut start, mut end, mut seen) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
    for line in flat.filter(is_part) {
        start = start.min(line.from.0);
        end = end.max(line.to.0);
        seen += line.to.0 - line.from.0;
    }
    // Where much else is straight, such a line is rather the edge of a ceiling or a table.
    let others: f64 = lines.iter().filter(|line| (slant(line) - slope).abs() > 0.02).map(Line::length).sum();
    if seen < 0.65 * across || end - start < 0.85 * across || others > 0.15 * seen {
        return None;
    }
    let turned = -degrees(slope);
    (turned.abs() <= MOST_LEVELLED).then(|| tidied(turned, 0.0, 0.0))
}

/// How much further down a line gets with each step to the right.
fn slant(line: &Line) -> f64 {
    let (across, down) = line.direction();
    down / across
}

fn whole(tangent: f64) -> f64 {
    (tangent / STEEPEST * 100.0).round()
}

fn degrees(tangent: f64) -> f64 {
    tangent.atan().to_degrees()
}

/// The slope that what is upright has left once it is tilted.
fn straight(lean: f64, horizontal: f64, vertical: f64) -> f64 {
    let (h, v) = (horizontal / 100.0 * STEEPEST, vertical / 100.0 * STEEPEST);
    let along = (h * lean + v) / (1.0 + (1.0 + h * h + v * v).sqrt());
    (lean + h * along) / (1.0 + v * along)
}

/// In steps of the edit, and nothing where it would hardly be seen.
fn tidied(turned: f64, vertical: f64, horizontal: f64) -> Level {
    let straighten = (turned * 10.0).round() / 10.0;
    let straighten = if straighten.abs() < 0.15 { 0.0 } else { straighten };
    let (vertical, horizontal) =
        if vertical.abs() < 3.0 && horizontal.abs() < 3.0 { (0.0, 0.0) } else { (vertical + 0.0, horizontal + 0.0) };
    Level { straighten, vertical, horizontal }
}
