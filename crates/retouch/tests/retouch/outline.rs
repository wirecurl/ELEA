use elea_retouch::{Place, outline};

const RADIUS: f64 = 0.02;

/// How far a place is from the stretch between two others.
fn off([x, y]: Place, [[ax, ay], [bx, by]]: [Place; 2]) -> f64 {
    let way = [bx - ax, by - ay];
    let length = way[0] * way[0] + way[1] * way[1];
    let part = if length > 0.0 { ((x - ax) * way[0] + (y - ay) * way[1]) / length } else { 0.0 }.clamp(0.0, 1.0);
    (x - ax - part * way[0]).hypot(y - ay - part * way[1])
}

fn off_stroke(place: Place, points: &[Place]) -> f64 {
    let alone = off(place, [points[0]; 2]);
    points.windows(2).map(|pair| off(place, [pair[0], pair[1]])).fold(alone, f64::min)
}

/// The lines around a stroke, once it is certain that all of them are a radius away from it.
fn lines(points: &[Place]) -> Vec<Vec<Place>> {
    let lines = outline(points, RADIUS);
    for place in lines.iter().flatten() {
        let off = off_stroke(*place, points);
        assert!((off - RADIUS).abs() < 0.01 * RADIUS, "{place:?} is {off} away");
    }
    for pair in lines.iter().flat_map(|line| line.windows(2)) {
        let [[ax, ay], [bx, by]] = [pair[0], pair[1]];
        assert!((ax - bx).hypot(ay - by) < 0.7 * RADIUS, "a gap in {pair:?}");
    }
    lines
}

fn is_closed(line: &[Place]) -> bool {
    line.len() > 8 && line.first() == line.last()
}

#[test]
fn a_dab_has_a_circle_around_it_and_a_stroke_one_line() {
    let bent = [[0.2, 0.2], [0.4, 0.2], [0.5, 0.35], [0.45, 0.6], [0.7, 0.6]];
    let strokes: [&[Place]; 5] =
        [&[[0.3, 0.3]], &[[0.3, 0.3], [0.3, 0.3]], &[[0.2, 0.2], [0.5, 0.25]], &bent, &[[0.2, 0.2], [0.205, 0.2]]];
    for points in strokes {
        let lines = lines(points);
        assert_eq!(lines.len(), 1, "{points:?}");
        assert!(is_closed(&lines[0]), "{points:?}");
    }
    let high = lines(&bent).concat().iter().map(|place| place[1]).fold(0.0, f64::max);
    assert!((high - 0.62).abs() < 1e-3, "{high}");
}

#[test]
fn a_stroke_that_crosses_itself_has_no_line_in_it() {
    let lines = lines(&[[0.2, 0.2], [0.5, 0.2], [0.5, 0.5], [0.35, 0.5], [0.35, 0.1]]);
    assert!(lines.len() > 1);
    let inner = lines.iter().flatten().any(|[x, y]| (x - 0.42).abs() < 0.03 && (y - 0.22).abs() < 1e-3);
    assert!(inner, "what it goes around has a line, too");
}
