//! The line around a stroke, for showing where a spot is.

use std::f64::consts::{PI, TAU};

use crate::stroke::Stroke;
use crate::{Place, sum};

/// How far apart the places of the line are beside a stroke, in radii, and around a point of it, in radians.
const STEP: f64 = 0.3;
const TURN: f64 = PI / 16.0;

/// The line around all that is within `radius` of the stroke through `points`. It has several parts where the stroke
/// crosses itself; one that is closed ends where it begins.
#[must_use]
pub fn outline(points: &[Place], radius: f64) -> Vec<Vec<Place>> {
    let stroke = Stroke::new(points);
    let mut lines: Vec<Vec<Place>> = Vec::new();
    for place in walk(points, radius).into_iter().filter(|place| !stroke.is_near(*place, radius * 0.999)) {
        // On the inner side of a bend a little is left out, across which the line goes on.
        match lines.last_mut() {
            Some(line) if line.last().is_some_and(|last| is_beside(*last, place, radius)) => line.push(place),
            _ => lines.push(vec![place]),
        }
    }
    // The walk comes back to where it began.
    if let Some(mut line) = lines.pop() {
        let first = lines.first().unwrap_or(&line)[0];
        if line.last().is_some_and(|last| is_beside(*last, first, radius)) {
            let rest = if lines.is_empty() { vec![first] } else { lines.remove(0) };
            line.extend(rest);
        }
        lines.push(line);
    }
    lines
}

fn is_beside(one: Place, other: Place, radius: f64) -> bool {
    far([one, other]) < 2.1 * STEP * radius
}

fn far([one, other]: [Place; 2]) -> f64 {
    (one[0] - other[0]).hypot(one[1] - other[1])
}

/// Places so far beside a stroke, along one side of it and back along the other.
fn walk(points: &[Place], radius: f64) -> Vec<Place> {
    let turned = |at: Place, angle: f64| sum(at, [radius * angle.sin(), -radius * angle.cos()]);
    let arc = |at: Place, from: f64, by: f64| {
        let steps = (by / TURN).ceil().max(1.0) as u32;
        (1..=steps).map(move |step| turned(at, from + by * f64::from(step) / f64::from(steps)))
    };
    let there = points.windows(2).map(|pair| [pair[0], pair[1]]);
    let back = points.windows(2).rev().map(|pair| [pair[1], pair[0]]);
    let ways: Vec<_> = there.chain(back).filter(|way| far(*way) > 0.0).collect();
    if ways.is_empty() {
        return points.first().map(|at| arc(*at, 0.0, TAU).collect()).unwrap_or_default();
    }
    let angle = |[from, to]: [Place; 2]| (to[1] - from[1]).atan2(to[0] - from[0]);
    let mut places = Vec::new();
    for (index, way) in ways.iter().enumerate() {
        let [from, to] = *way;
        let here = angle(*way);
        let steps = (far(*way) / (STEP * radius)).ceil() as u32;
        places.extend((0..=steps).map(|step| {
            let part = f64::from(step) / f64::from(steps);
            turned([from[0] + part * (to[0] - from[0]), from[1] + part * (to[1] - from[1])], here)
        }));
        let bend = (angle(ways[(index + 1) % ways.len()]) - here).rem_euclid(TAU);
        // The other way it bends towards this side, where nothing is to go around.
        if bend < PI + 1e-6 {
            places.extend(arc(to, here, bend));
        }
    }
    places
}
