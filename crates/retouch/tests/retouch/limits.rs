use elea_retouch::{MAX_LENGTH, MAX_PIECES, MAX_PIECES_TOGETHER, MAX_POINTS, MAX_SPOTS, Piece, RADII, Spot, are_valid};

use crate::made::spot;

const SIZE: (u32, u32) = (6000, 4000);

fn is_valid(spot: Spot) -> bool {
    are_valid(&[spot], SIZE)
}

fn stroke(pieces: &[&[[f64; 2]]]) -> Spot {
    let piece = |points: &&[[f64; 2]]| Piece { points: points.to_vec(), from: [0.0, 0.05] };
    Spot { radius: 0.01, copies: false, pieces: pieces.iter().map(piece).collect() }
}

#[test]
fn numbers_out_of_their_ranges_are_not_valid() {
    assert!(is_valid(spot([0.5, 0.3], 0.01, [0.1, 0.0])));
    for radius in [RADII[0], RADII[1]] {
        assert!(is_valid(spot([0.5, 0.3], radius, [0.11, 0.0])), "{radius}");
    }
    for radius in [0.0, -0.01, 0.0019, 0.0501, f64::NAN, f64::INFINITY] {
        assert!(!is_valid(spot([0.5, 0.3], radius, [0.11, 0.0])), "{radius}");
    }
    for number in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e300, -1e300] {
        for spot in [
            spot([number, 0.3], 0.01, [0.1, 0.0]),
            spot([0.5, number], 0.01, [0.1, 0.0]),
            spot([0.5, 0.3], 0.01, [number, 0.0]),
            spot([0.5, 0.3], 0.01, [0.1, number]),
        ] {
            assert!(!is_valid(spot.clone()), "{spot:?}");
        }
    }
}

#[test]
fn a_patch_is_beside_its_spot() {
    assert!(!is_valid(spot([0.5, 0.3], 0.01, [0.0, 0.0])));
    assert!(!is_valid(spot([0.5, 0.3], 0.01, [0.0199, 0.0])));
    assert!(is_valid(spot([0.5, 0.3], 0.01, [0.02, 0.0])));
    assert!(is_valid(spot([0.5, 0.3], 0.01, [-0.012, 0.016])));
}

#[test]
fn all_of_it_that_is_in_the_photo_is_there_at_the_patch_too() {
    // The photo is 1 wide and 2/3 high.
    for (at, from, valid) in [
        ([0.5, 0.3], [0.489, 0.0], true),
        ([0.5, 0.3], [0.505, 0.0], false),
        ([0.5, 0.3], [-0.505, 0.0], false),
        ([0.5, 0.3], [0.0, 0.356], true),
        ([0.5, 0.3], [0.0, 0.37], false),
        ([0.5, 0.3], [0.0, -0.305], false),
        // Only what is left of the spot at the edge needs a patch.
        ([0.0, 0.3], [0.99, 0.0], true),
        ([0.0, 0.3], [0.0, 0.1], true),
        ([0.0, 0.3], [-0.1, 0.0], false),
        ([1.0, 2.0 / 3.0], [-0.02, 0.0], true),
        ([1.0, 2.0 / 3.0], [-0.99, -0.65], true),
        // Outside.
        ([-0.02, 0.3], [0.1, 0.0], false),
        ([0.5, 0.68], [0.0, -0.1], false),
        ([1.02, 0.3], [-0.1, 0.0], false),
    ] {
        assert_eq!(is_valid(spot(at, 0.01, from)), valid, "{at:?} from {from:?}");
    }
}

/// Apps may know the photo only from a preview, whose sides are rounded.
#[test]
fn a_photo_may_be_a_little_smaller_than_an_app_took_it_for() {
    let (seen, photo) = ((1024, 683), (6000, 4000));
    let side = 683.0 / 1024.0;
    let spots = [spot([0.5, side], 0.01, [0.1, 0.0]), spot([0.2, 0.3], 0.01, [0.0, side - 0.31])];
    assert!(are_valid(&spots, seen) && are_valid(&spots, photo));
    assert!(are_valid(&spots, (100, 66)));
}

#[test]
fn a_stroke_goes_on_where_it_stopped() {
    let (start, middle, end) = ([0.3, 0.3], [0.4, 0.3], [0.5, 0.35]);
    assert!(is_valid(stroke(&[&[start, middle], &[middle, end]])));
    assert!(is_valid(stroke(&[&[start], &[start, end]])));
    assert!(!is_valid(stroke(&[&[start, middle], &[end]])));
    assert!(!is_valid(stroke(&[&[start, middle], &[[0.4001, 0.3], end]])));
    assert!(!is_valid(stroke(&[])));
    assert!(!is_valid(stroke(&[&[]])));
    assert!(!is_valid(stroke(&[&[start, middle], &[]])));
    assert!(!is_valid(stroke(&[&[], &[start]])));
}

#[test]
fn there_are_only_so_many() {
    let point: &[[f64; 2]] = &[[0.5, 0.3]];
    let with = |pieces: usize| stroke(&vec![point; pieces]);
    assert!(are_valid(&[], SIZE));
    assert!(is_valid(with(MAX_PIECES)) && !is_valid(with(MAX_PIECES + 1)));
    assert!(are_valid(&vec![with(1); MAX_SPOTS], SIZE) && !are_valid(&vec![with(1); MAX_SPOTS + 1], SIZE));
    let half = MAX_PIECES_TOGETHER / 10;
    assert!(are_valid(&vec![with(10); half], SIZE));
    assert!(!are_valid(&[vec![with(10); half], vec![with(1)]].concat(), SIZE));

    let points = vec![[0.5, 0.3]; MAX_POINTS - 1];
    assert!(are_valid(&[stroke(&[&points]), with(1)], SIZE));
    assert!(!are_valid(&[stroke(&[&points]), with(2)], SIZE));

    let across: Vec<_> = (0..=(MAX_LENGTH / 0.8) as u32).map(|index| [0.1 + 0.8 * f64::from(index % 2), 0.3]).collect();
    assert!(is_valid(stroke(&[&across])));
    let back = [across.clone(), vec![[0.5, 0.3]]].concat();
    assert!(!is_valid(stroke(&[&back])), "longer strokes take longer to draw");
}

#[test]
fn a_spot_needs_room_beside_it() {
    let narrow = (100_000, 300);
    assert!(are_valid(&[spot([0.5, 0.001], 0.05, [0.2, 0.0])], narrow));
    assert!(!are_valid(&[spot([0.5, 0.001], 0.05, [0.0, 0.2])], narrow));
    assert!(!are_valid(&[spot([0.0, 0.0], 0.05, [0.2, 0.0])], (0, 0)));
}

#[test]
fn patches_move_together_and_stay_in_the_photo() {
    let mut held = stroke(&[&[[0.3, 0.3], [0.4, 0.3]], &[[0.4, 0.3], [0.5, 0.3]]]);
    held.pieces[1].from = [0.1, -0.05];
    let ways = |spot: &Spot| spot.pieces.iter().map(|piece| piece.from).collect::<Vec<_>>();
    let moved = held.with_patches_moved([0.123_456_78, 0.1], SIZE).expect("room");
    assert_eq!(ways(&moved), [[0.12346, 0.15], [0.22346, 0.05]]);
    assert_eq!(Spot { pieces: held.pieces.clone(), ..moved }, held);
    // The second one ends at 0.51 and may go on by 0.39, the first one ends at 0.31 of 2/3.
    let moved = held.with_patches_moved([9.0, 9.0], SIZE).expect("room");
    assert_eq!(ways(&moved), [[0.39, 0.35667], [0.49, 0.25667]]);
    assert!(is_valid(moved));
    assert_eq!(held.with_patches_moved([0.0, -0.05], SIZE), None, "the first would lie on the stroke");
}
