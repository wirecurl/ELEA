use elea_retouch::{Finder, MAX_PIECES, NEAREST, POOR, Picture, Place, Spot, are_valid, off_stroke, simplified};

use crate::made::{healed, noise, picture, skin, spot};

const SIZE: (u32, u32) = (1000, 700);

fn finder(photo: &Picture) -> Finder {
    Finder::new(photo, elea_retouch::Photo::size(photo))
}

fn found(finder: &Finder, points: &[Place], radius: f64, others: &[Spot]) -> Option<(Spot, f64)> {
    let found = finder.find(points, radius, others)?;
    Some((Spot { radius, copies: false, pieces: found.pieces }, found.misfit))
}

#[test]
fn a_patch_is_found_right_beside_a_spot_on_skin() {
    let finder = finder(&picture(SIZE, skin));
    for at in [[0.4, 0.3], [0.0, 0.0], [1.0, 0.7], [0.5, 0.0]] {
        let (spot, misfit) = found(&finder, &[at], 0.01, &[]).expect("room");
        assert!(are_valid(std::slice::from_ref(&spot), SIZE), "{at:?}: {spot:?}");
        assert!(misfit < POOR / 2.0, "{at:?}: {misfit}");
        let [x, y] = spot.pieces[0].from;
        assert!(x.hypot(y) < 0.1, "{at:?}: {spot:?}");
        let again = finder.misfit(&spot, &[]).expect("room");
        assert!((again - misfit).abs() < 1e-3, "{at:?}: {misfit} and now {again}");
    }
}

#[test]
fn a_patch_lies_clear_of_all_spots() {
    let finder = finder(&picture(SIZE, skin));
    let mut spots: Vec<Spot> = Vec::new();
    for index in 0..30 {
        let at = [0.4 + 0.031 * f64::from(index % 6), 0.3 + 0.031 * f64::from(index / 6)];
        let (spot, _) = found(&finder, &[at], 0.012, &spots).expect("room further away");
        let patch = [at[0] + spot.pieces[0].from[0], at[1] + spot.pieces[0].from[1]];
        for other in &spots {
            let [x, y] = other.pieces[0].points[0];
            assert!((patch[0] - x).hypot(patch[1] - y) > 0.024, "{index}");
        }
        spots.push(spot);
    }
    assert!(are_valid(&spots, SIZE));
    let (over, others) = (spot([0.6, 0.3], 0.01, [-0.045, 0.0]), &spots[..]);
    assert_eq!(finder.misfit(&over, others), None, "its patch lies in a spot");
    assert!(finder.misfit(&over, &[]).is_some());
}

/// A light wall and a dark one, whose edge goes up at a slant.
fn edge(column: u32, row: u32) -> [f64; 3] {
    let is_left = f64::from(column) < 300.0 + 0.4 * f64::from(row);
    let tone = if is_left { 0.8 } else { 0.25 };
    [tone + 0.01 * noise(column, row); 3]
}

#[test]
fn a_spot_on_an_edge_is_covered_with_more_of_the_edge() {
    let finder = finder(&picture(SIZE, edge));
    let (spot, misfit) = found(&finder, &[[0.42, 0.3]], 0.02, &[]).expect("room");
    let [x, y] = spot.pieces[0].from;
    assert!((x - 0.4 * y).abs() < 0.002, "{spot:?}");
    assert!(misfit < POOR, "{misfit}");
    let beside = Spot { pieces: vec![elea_retouch::Piece { points: vec![[0.42, 0.3]], from: [0.1, 0.0] }], ..spot };
    let misfit = finder.misfit(&beside, &[]).expect("room");
    assert!(misfit > 2.0 * POOR, "a patch of the dark wall: {misfit}");
}

#[test]
fn what_there_is_only_once_has_no_good_patch() {
    let eye = |column: u32, row: u32| {
        let off = (f64::from(column) - 400.0).hypot(f64::from(row) - 300.0);
        if off < 25.0 { [0.1, 0.2, 0.3] } else { skin(column, row) }
    };
    let finder = finder(&picture(SIZE, eye));
    let (_, misfit) = found(&finder, &[[0.42, 0.3]], 0.015, &[]).expect("room");
    assert!(misfit > POOR, "{misfit}");
    let (_, misfit) = found(&finder, &[[0.46, 0.3]], 0.015, &[]).expect("room");
    assert!(misfit < POOR, "beside it all is well: {misfit}");
}

#[test]
fn a_cable_gets_as_many_patches_as_it_passes_things() {
    // Sky above a wall of bricks, each a tone of its own.
    let wall = |column: u32, row: u32| {
        let tone = if row < 350 { 0.85 } else { 0.4 + 0.1 * noise(column / 60, row / 25) };
        let grain = 0.01 * noise(column, row);
        let is_cable = (f64::from(row) - 100.0 - 0.5 * f64::from(column)).abs() < 3.0;
        if is_cable { [0.05; 3] } else { [tone + grain; 3] }
    };
    let photo = picture(SIZE, wall);
    let points: Vec<_> = (0..=10).map(|index| 0.1 * f64::from(index)).map(|x| [x, 0.1 + 0.5 * x]).collect();
    let (spot, _) = found(&finder(&photo), &points, 0.008, &[]).expect("room");
    assert!(are_valid(std::slice::from_ref(&spot), SIZE), "{spot:?}");
    assert!((2..=MAX_PIECES).contains(&spot.pieces.len()), "{}", spot.pieces.len());
    let ends = (spot.pieces[0].points[0], *spot.pieces[spot.pieces.len() - 1].points.last().expect("points"));
    assert_eq!(ends, (points[0], points[10]));
    let along: Vec<_> = spot.pieces.iter().flat_map(|piece| &piece.points).copied().collect();
    assert_eq!(along.len(), 2 * spot.pieces.len(), "a straight line has only its ends and where pieces meet");
    assert_eq!(found(&finder(&photo), &along, 0.008, &[]).expect("room").0, spot, "again");
    let pixels = healed(&photo, &[spot]);
    for (index, pixel) in pixels.iter().enumerate() {
        let (tone, row) = (f64::from(pixel[1]) / 65535.0, index / SIZE.0 as usize);
        let expected = if row < 340 { 0.83..0.87 } else { 0.2..0.95 };
        assert!(expected.contains(&tone), "{tone} in row {row}");
    }
}

#[test]
fn a_stroke_loses_only_the_points_that_say_nothing() {
    let wave: Vec<_> = (0..=100).map(|x| 0.01 * f64::from(x)).map(|x| [x, 0.3 + 0.1 * (6.0 * x).sin()]).collect();
    let few = simplified(&wave, 0.003);
    assert!(few.len() < 20 && few.first() == wave.first() && few.last() == wave.last(), "{few:?}");
    assert!(wave.iter().all(|point| off_stroke(*point, &few) <= 0.003));
    assert_eq!(simplified(&[[0.1, 0.1], [0.1, 0.1005]], 0.001), [[0.1, 0.1]]);
    assert_eq!(simplified(&[], 0.001), Vec::<Place>::new());
    assert!((off_stroke([0.3, 0.2], &[[0.3, 0.1]]) - 0.1).abs() < 1e-9);
}

#[test]
fn nothing_is_found_where_there_is_no_room() {
    let narrow = finder(&picture((1000, 60), skin));
    assert!(narrow.find(&[[0.5, 0.03]], 0.05, &[]).is_some(), "along it");
    assert_eq!(narrow.find(&[[0.0, 0.03], [1.0, 0.03]], 0.05, &[]), None, "it covers all of the photo");
    let photo = finder(&picture(SIZE, skin));
    let across: Vec<_> = (0..8).flat_map(|row| [[0.0, 0.1 * f64::from(row)], [1.0, 0.1 * f64::from(row)]]).collect();
    assert_eq!(photo.find(&across, 0.05, &[]), None, "it leaves too little");
}

#[test]
fn no_patch_is_looked_for_what_may_be_no_spot() {
    let finder = finder(&picture(SIZE, skin));
    let at = [0.5, 0.3];
    for (points, radius) in [
        (vec![], 0.01),
        (vec![[f64::NAN, 0.3]], 0.01),
        (vec![at, [0.5, f64::INFINITY]], 0.01),
        (vec![[1.2, 0.3]], 0.01),
        (vec![at], 0.0),
        (vec![at], f64::NAN),
        (vec![at], 0.2),
        ((0..100).map(|index| [f64::from(index % 2), 0.3]).collect(), 0.01),
    ] {
        assert_eq!(finder.find(&points, radius, &[]), None, "{points:?}, {radius}");
    }
    for spot in [spot(at, 0.01, [0.0, 0.0]), spot(at, 0.01, [0.9, 0.0]), spot(at, f64::NAN, [0.1, 0.0])] {
        assert_eq!(finder.misfit(&spot, &[]), None, "{spot:?}");
    }
    let (near, _) = found(&finder, &[at], 0.05, &[]).expect("room");
    let [x, y] = near.pieces[0].from;
    assert!(x.hypot(y) >= NEAREST * 0.05);
}

/// Where a patch is found is kept with the spot, so apps with copies of other sizes need not agree, but the patch of
/// one has to be a good one for all.
#[test]
fn a_patch_found_in_a_preview_fits_the_photo() {
    let photo = picture((3000, 2100), edge);
    let (small, large) = (Finder::new(&photo.reduced(512), (3000, 2100)), finder(&photo));
    let (spot, misfit) = found(&small, &[[0.12, 0.05]], 0.015, &[]).expect("room");
    assert!(are_valid(std::slice::from_ref(&spot), (3000, 2100)));
    let there = large.misfit(&spot, &[]).expect("room");
    assert!(misfit < POOR && there < POOR, "{misfit} and {there}");
}
