//! Lines that are parallel in the world, and the point they run to in the picture.

use crate::lines::Line;

/// How far a line may point past the point its family runs to, as a tangent: half a degree.
const OFF: f64 = 0.008_727;
/// The ends of a line are known to about that, in halves of the diagonal.
const BLUR: f64 = 0.001_2;
/// How far lines have to be apart to be two of them, in halves of the diagonal.
const THIN: f64 = 0.04;
/// The chance that a line runs to a point it has nothing to do with, if it is about upright.
const BY_CHANCE: f64 = 0.075;
/// How many families may be expected where there are none.
const BY_CHANCE_AT_ALL: f64 = 0.01;
/// The largest standard error of a lean: a bit less than a degree.
const MOST_VAGUE: f64 = 0.015;
/// How many of the longest lines are tried with each other.
const TRIED: usize = 70;
/// How often the point is found again from the lines that run to it.
const ROUNDS: usize = 12;

/// Lines that run about up and down. The point they meet in is `(lean, 1) / meet` from the centre, or infinitely far
/// away where `meet` is 0.
#[derive(Debug, Clone, Copy)]
pub struct Family {
    /// The slope of the one through the centre, to the right for each step down.
    pub lean: f64,
    pub meet: f64,
    /// The standard errors of both.
    pub lean_error: f64,
    pub meet_error: f64,
    /// The length of its lines.
    pub length: f64,
    /// How many of them lie apart, of all that do, and the distance between the outer ones.
    pub apart: usize,
    pub of: usize,
    pub spread: f64,
}

impl Family {
    /// Whether it is neither chance nor too vague.
    pub fn is_certain(&self) -> bool {
        self.expected() < BY_CHANCE_AT_ALL && self.lean_error < MOST_VAGUE && self.meet_error < 3.0 * MOST_VAGUE
    }

    /// How many families as large are to be expected among as many lines that have nothing to do with each other: any
    /// two of them make one.
    fn expected(&self) -> f64 {
        let (apart, of) = (self.apart as f64, self.of as f64);
        let mut chance = 1.0;
        for index in 0..self.apart {
            chance *= (of - index as f64) / (apart - index as f64) * BY_CHANCE;
        }
        // The largest of the sum over all that are at least as large, and what the others add to it at most.
        let one = chance * (1.0 - BY_CHANCE).powf(of - apart);
        let ratio = (of - apart) / (apart + 1.0) * BY_CHANCE / (1.0 - BY_CHANCE);
        if ratio >= 1.0 { f64::INFINITY } else { of * (of - 1.0) / 2.0 * one / (1.0 - ratio) }
    }

    /// How far a line points past it, as a tangent.
    fn past(lean: f64, meet: f64, line: &Line) -> f64 {
        let (x, y) = line.middle();
        let (across, down) = line.direction();
        let (to_x, to_y) = (lean - meet * x, 1.0 - meet * y);
        ((across * to_y - down * to_x) / (across * to_x + down * to_y)).abs()
    }

    /// How sure it is that a line belongs to it, 0 to 1.
    fn holds(lean: f64, meet: f64, line: &Line) -> f64 {
        let off = Self::past(lean, meet, line) / (OFF + BLUR / line.length());
        (1.0 - off * off).max(0.0)
    }

    /// That of the `lines` most of their length belongs to, if any two of them meet.
    pub fn of(lines: &[Line]) -> Option<Self> {
        let mut found = most_agreed(&longest_first(lines)[..lines.len().min(TRIED)])?;
        for _ in 0..ROUNDS {
            let [lean, meet, ..] = found;
            let held: Vec<(&Line, f64)> = lines.iter().map(|line| (line, Self::holds(lean, meet, line))).collect();
            found = solved(&held)?;
        }
        let [lean, meet, lean_error, meet_error] = found;
        let is_member = |line: &Line| Self::holds(lean, meet, line) > 0.0;
        let (mut first, mut last, mut length) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
        for line in lines.iter().filter(|line| is_member(line)) {
            // Where it crosses the horizontal through the centre.
            let (x, y) = line.middle();
            let place = (x - lean * y) / (1.0 - meet * y).max(0.1);
            first = first.min(place);
            last = last.max(place);
            length += line.length();
        }
        let (apart, of) = apart(lines, is_member);
        Some(Self { lean, meet, lean_error, meet_error, length, apart, of, spread: last - first })
    }
}

fn longest_first(lines: &[Line]) -> Vec<&Line> {
    let mut longest: Vec<&Line> = lines.iter().collect();
    longest.sort_by(|one, other| other.length().total_cmp(&one.length()));
    longest
}

/// The point of two of the lines that the most of all runs to.
fn most_agreed(lines: &[&Line]) -> Option<[f64; 4]> {
    let pairs =
        lines.iter().enumerate().flat_map(|(index, one)| lines[index + 1..].iter().map(move |other| (one, other)));
    let mut best = None;
    let mut most = 0.0;
    for (one, other) in pairs {
        let Some(found) = solved(&[(one, 1.0), (other, 1.0)]) else { continue };
        let held: f64 = lines.iter().map(|line| line.length() * Family::holds(found[0], found[1], line)).sum();
        if held > most {
            (best, most) = (Some(found), held);
        }
    }
    best
}

/// How many lines lie apart that are `such`, and how many there are at all. Pieces of one count once, and so do the edges
/// of what is thin.
fn apart(lines: &[Line], such: impl Fn(&Line) -> bool) -> (usize, usize) {
    let mut apart: Vec<&Line> = Vec::new();
    for line in longest_first(lines) {
        let beside = |other: &&Line| {
            let ((x, y), (across, down)) = (other.middle(), other.direction());
            [line.from, line.to].iter().all(|(px, py)| ((px - x) * down - (py - y) * across).abs() < THIN)
        };
        if !apart.iter().any(beside) {
            apart.push(line);
        }
    }
    (apart.iter().filter(|line| such(line)).count(), apart.len())
}

/// The lean and the meet that lines agree on the most, by weight, and their standard errors.
fn solved(lines: &[(&Line, f64)]) -> Option<[f64; 4]> {
    // Each line asks for: by_lean * lean + by_meet * meet = is.
    let mut squares = [0.0; 3];
    let mut sums = [0.0; 2];
    for (line, held) in lines {
        let ((x, y), (across, down)) = (line.middle(), line.direction());
        let (by_lean, by_meet, is) = (down, across * y - down * x, across);
        let error = OFF / 4.0 + BLUR / line.length();
        let weight = held * line.length() / (error * error);
        squares[0] += weight * by_lean * by_lean;
        squares[1] += weight * by_lean * by_meet;
        squares[2] += weight * by_meet * by_meet;
        sums[0] += weight * by_lean * is;
        sums[1] += weight * by_meet * is;
    }
    let determinant = squares[0] * squares[2] - squares[1] * squares[1];
    if determinant <= 1e-9 * squares[0] * squares[2] {
        return None;
    }
    let lean = (sums[0] * squares[2] - sums[1] * squares[1]) / determinant;
    let meet = (sums[1] * squares[0] - sums[0] * squares[1]) / determinant;
    Some([lean, meet, (squares[2] / determinant).sqrt(), (squares[0] / determinant).sqrt()])
}
