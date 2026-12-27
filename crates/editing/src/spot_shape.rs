//! Spots as they are set and moved over a photo. Places are parts of its longer side, `[x, y]` from its upper left corner,
//! and sizes go from 1 to 100, each step the same part larger than the one before.

use elea_protocol::{PhotoEdit, RetouchPiece, RetouchSpot};
pub use elea_retouch::MAX_SPOTS;
use elea_retouch::{MAX_POINTS, Place, RADII, Spot};

use crate::masks::shown;

pub const SPOT_SIZES: [f64; 2] = [1.0, 100.0];
pub const NEW_SPOT_SIZE: f64 = 45.0;
/// What a place is rounded to: a tenth of a pixel of a photo of 100 megapixels.
const DIGITS: f64 = 1e5;

/// Where a spot is marked, and the way from there to what it shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub place: Place,
    pub from: Place,
}

impl Mark {
    /// Where that is.
    #[must_use]
    pub fn source(&self) -> Place {
        sum(self.place, self.from)
    }
}

/// How much larger each step is than the one before, as a logarithm.
fn growth() -> f64 {
    (RADII[1] / RADII[0]).ln() / (SPOT_SIZES[1] - SPOT_SIZES[0])
}

#[must_use]
pub fn radius_of(size: f64) -> f64 {
    let size = size.clamp(SPOT_SIZES[0], SPOT_SIZES[1]);
    rounded(RADII[0] * ((size - SPOT_SIZES[0]) * growth()).exp())
}

#[must_use]
pub fn size_of(radius: f64) -> f64 {
    (SPOT_SIZES[0] + (radius / RADII[0]).ln() / growth()).round()
}

/// The points of all of a stroke.
#[must_use]
pub fn stroke_of(spot: &RetouchSpot) -> Vec<Place> {
    let points = |(index, piece)| -> &[Place] {
        let RetouchPiece { points, .. }: &RetouchPiece = piece;
        // Each piece begins where the one before ends.
        if index == 0 { points } else { points.get(1..).unwrap_or_default() }
    };
    spot.pieces.iter().enumerate().flat_map(points).copied().collect()
}

/// What a piece shows, in its place.
#[must_use]
pub fn source_of(piece: &RetouchPiece) -> Vec<Place> {
    piece.points.iter().map(|point| sum(*point, piece.from)).collect()
}

/// How many points another spot may have beside `spots` and strokes of so many points that are to become some; none when
/// there are as many as a photo can have.
#[must_use]
pub fn room_beside(spots: &[RetouchSpot], strokes: &[usize]) -> usize {
    if spots.len() + strokes.len() >= MAX_SPOTS {
        return 0;
    }
    let points = spots.iter().flat_map(|spot| &spot.pieces).map(|piece| piece.points.len()).sum::<usize>();
    MAX_POINTS.saturating_sub(points + strokes.iter().sum::<usize>())
}

/// Where a spot is marked: the place of its stroke nearest to the middle that `is_seen`. None when nothing of it is.
#[must_use]
pub fn mark_of(spot: &RetouchSpot, is_seen: impl Fn(Place) -> bool) -> Option<Mark> {
    let mut length = 0.0;
    let mut marks = Vec::new();
    for RetouchPiece { points, from } in &spot.pieces {
        let mark = |place| Mark { place, from: *from };
        marks.extend(points.first().map(|point| (length, mark(*point))));
        for pair in points.windows(2) {
            let way = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
            let far = way[0].hypot(way[1]);
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a stroke is short")]
            let steps = (far / spot.radius).ceil().max(1.0) as u32;
            marks.extend((1..=steps).map(|step| {
                let part = f64::from(step) / f64::from(steps);
                (length + part * far, mark(sum(pair[0], way.map(|way| part * way))))
            }));
            length += far;
        }
    }
    let seen = marks.into_iter().filter(|(_, mark)| is_seen(mark.place));
    seen.min_by(|(one, _), (other, _)| (one - length / 2.0).abs().total_cmp(&(other - length / 2.0).abs()))
        .map(|(_, mark)| mark)
}

/// [`mark_of`] a spot in what an edit leaves of a photo of `size` pixels.
#[must_use]
pub fn mark_shown(spot: &RetouchSpot, edit: &PhotoEdit, size: (u32, u32)) -> Option<Mark> {
    let ([left, top, width, height], map) = shown(edit, size);
    mark_of(spot, |place| {
        let [x, y] = map.to_frame(place);
        (left..=left + width).contains(&x) && (top..=top + height).contains(&y)
    })
}

/// The nearest place in a photo of `size` pixels.
#[must_use]
pub fn in_photo(place: Place, size: (u32, u32)) -> Place {
    let sides = sides(size);
    [0, 1].map(|axis| place[axis].clamp(0.0, sides[axis]))
}

/// A stroke as much further on, as far as its points stay in a photo of `size` pixels.
#[must_use]
pub fn moved_stroke(points: &[Place], by: Place, size: (u32, u32)) -> Vec<Place> {
    let sides = sides(size);
    let by = [0, 1].map(|axis| {
        let along = || points.iter().map(|point| point[axis]);
        // What came from another app may reach over an edge.
        let least = (-along().fold(f64::INFINITY, f64::min)).min(0.0);
        let most = (sides[axis] - along().fold(f64::NEG_INFINITY, f64::max)).max(0.0);
        by[axis].max(least).min(most)
    });
    points.iter().map(|point| sum(*point, by).map(rounded)).collect()
}

/// The spot showing what is as much further on, as far as that stays in a photo of `size` pixels; none when it would come
/// too close to the spot.
#[must_use]
pub fn with_source_moved(spot: &RetouchSpot, by: Place, size: (u32, u32)) -> Option<RetouchSpot> {
    let moved = Spot::from(spot).with_patches_moved(by, size)?;
    let pieces = spot.pieces.iter().zip(moved.pieces);
    let pieces = pieces.map(|(piece, moved)| RetouchPiece { from: moved.from, ..piece.clone() }).collect();
    Some(RetouchSpot { pieces, ..*spot })
}

fn sides((width, height): (u32, u32)) -> Place {
    let long = f64::from(width.max(height).max(1));
    [f64::from(width) / long, f64::from(height) / long]
}

fn sum([x, y]: Place, [across, down]: Place) -> Place {
    [x + across, y + down]
}

fn rounded(value: f64) -> f64 {
    (value * DIGITS).round() / DIGITS
}

#[cfg(test)]
mod tests {
    use std::slice::from_ref;

    use elea_protocol::CropArea;

    use super::*;

    const SIZE: (u32, u32) = (3000, 2000);

    fn cable() -> RetouchSpot {
        let piece = |points: &[Place], from| RetouchPiece { points: points.to_vec(), from };
        let pieces = vec![
            piece(&[[0.1, 0.2], [0.3, 0.2]], [0.0, 0.1]),
            piece(&[[0.3, 0.2], [0.5, 0.2], [0.5, 0.4]], [0.1, 0.1]),
        ];
        RetouchSpot { radius: 0.01, copies: true, pieces }
    }

    #[test]
    fn a_size_is_the_radius_of_its_step() {
        assert_eq!([1.0, 100.0, 0.0, 200.0].map(radius_of), [RADII[0], RADII[1], RADII[0], RADII[1]]);
        for step in 1..=100 {
            assert_eq!(size_of(radius_of(f64::from(step))), f64::from(step));
        }
    }

    #[test]
    fn a_stroke_is_one_thing_whatever_its_pieces() {
        let stroke = stroke_of(&cable());
        assert_eq!(stroke, [[0.1, 0.2], [0.3, 0.2], [0.5, 0.2], [0.5, 0.4]]);
        assert_eq!(source_of(&cable().pieces[0]), [[0.1, 0.2 + 0.1], [0.3, 0.2 + 0.1]]);
    }

    #[test]
    fn a_spot_is_marked_at_the_middle_of_what_is_seen_of_it() {
        let mark = mark_of(&cable(), |_| true).expect("a mark");
        assert!((mark.place[0] - 0.4).abs() < 1e-9, "{mark:?}");
        assert_eq!((mark.place[1], mark.from), (0.2, [0.1, 0.1]));
        let left = mark_of(&cable(), |[x, _]| x < 0.2).expect("a mark");
        assert!(left.place[0] > 0.18, "{left:?}");
        assert_eq!(left.from, [0.0, 0.1]);
        assert_eq!(mark_of(&cable(), |_| false), None);
        let dot = RetouchSpot { pieces: vec![RetouchPiece { points: vec![[0.2, 0.2]], from: [0.1, 0.0] }], ..cable() };
        assert_eq!(mark_of(&dot, |_| true).map(|mark| mark.source()), Some([0.2 + 0.1, 0.2]));
    }

    #[test]
    fn a_mark_is_in_what_the_crop_leaves() {
        let cropped = |left| {
            let crop = CropArea { left, top: 0.0, width: 0.2, height: 1.0 };
            mark_shown(&cable(), &PhotoEdit { crop, ..PhotoEdit::none() }, SIZE)
        };
        let mark = cropped(0.0).expect("a mark");
        assert!((0.18..=0.2).contains(&mark.place[0]), "{mark:?}");
        assert_eq!(cropped(0.7), None);
        assert_eq!(mark_shown(&cable(), &PhotoEdit::none(), SIZE), mark_of(&cable(), |_| true));
    }

    #[test]
    fn what_is_moved_stays_in_the_photo() {
        let moved = moved_stroke(&[[0.1, 0.2], [0.3, 0.6]], [-0.5, 0.5], SIZE);
        assert_eq!(moved, [[0.0, 0.26667], [0.2, 0.66667]]);
        assert_eq!(in_photo([1.2, -0.1], SIZE), [1.0, 0.0]);
        let spot = with_source_moved(&cable(), [0.0, 0.05], SIZE).expect("a spot");
        assert_eq!((spot.pieces[0].from, spot.pieces[1].from, spot.copies), ([0.0, 0.15], [0.1, 0.15], true));
        let far = with_source_moved(&cable(), [0.0, 9.0], SIZE).expect("a spot");
        assert!(RetouchSpot::are_valid(from_ref(&far), SIZE.0, SIZE.1));
        assert_eq!(with_source_moved(&cable(), [0.0, -0.1], SIZE), None, "onto the spot");
    }

    #[test]
    fn there_is_room_for_what_neither_spots_nor_strokes_take() {
        assert_eq!(room_beside(&[], &[]), MAX_POINTS);
        assert_eq!(room_beside(&[cable()], &[4, 1]), MAX_POINTS - 10);
        assert_eq!(room_beside(&vec![cable(); 98], &[1]), MAX_POINTS - 98 * 5 - 1);
        assert_eq!(room_beside(&vec![cable(); 98], &[1, 1]), 0);
        assert_eq!(room_beside(&[], &[MAX_POINTS + 1]), 0);
    }
}
