//! Telling the persons of a photo apart with `EoMT`: where each is, not who.

use elea_ml_protocol::{MAX_PERSONS, Outcome, Person};
use image::{Luma, RgbImage};
use ort::session::Session;

use crate::eomt;
use crate::map::{self, Shares, step};
use crate::models::Failed;
use crate::photo;

/// Which class of `EoMT` is a person.
const PERSON: usize = 0;
/// How sure it has to be. Below this are mostly decorations, things far away and people in a crowd.
const LEAST_SURE: f32 = 0.85;
/// How much of a photo a person covers at least, and how much of its longer side: a smaller one is a few pixels in its
/// map.
const LEAST_AREA: f32 = 0.005;
const LEAST_LENGTH: f32 = 0.1;
/// Two that share more than this of the smaller one are the same person seen twice.
const TWICE: f32 = 0.6;
/// It is somewhat sure of places well beyond the edge, where a mask would leave a seam. Between these the edge is narrow.
const EDGE: [f32; 2] = [0.4, 0.75];

/// The persons of a photo from left to right, the largest when there are too many.
pub fn find(session: &mut Session, photo: &RgbImage) -> Result<Outcome, Failed> {
    let seen = eomt::look(session, photo, |seen| {
        let sure = seen.classes.iter().enumerate().filter(|(_, classes)| classes[PERSON] >= LEAST_SURE);
        sure.map(|(index, classes)| Ok((classes[PERSON], seen.place(index)?))).collect::<Result<Vec<_>, Failed>>()
    })?;
    let size = map::size(photo.dimensions());
    let all = together(&seen);
    let places: Vec<Shares> = clear(seen).iter().map(|place| map::scaled(place, size)).collect();
    let mut persons = Vec::new();
    for map in apart(&places) {
        // One that others cover altogether has no place of its own.
        if let Some([left, top, width, height]) = frame(&map) {
            persons.push(Person { map: map::encoded(&map)?, left, top, width, height });
        }
    }
    let middle = |person: &Person| person.left + person.width / 2.0;
    persons.sort_by(|one, other| middle(one).total_cmp(&middle(other)).then(one.top.total_cmp(&other.top)));
    let everyone = all.filter(|_| persons.len() > 1).map(|all| map::encoded(&narrowed(&map::scaled(&all, size))));
    Ok(Outcome::Persons { persons, everyone: everyone.transpose()? })
}

/// Where anybody is of those that may be persons, whatever their size and however many they are.
fn together(seen: &[(f32, Shares)]) -> Option<Shares> {
    let mut places = seen.iter().map(|(_, place)| place);
    let mut all = places.next()?.clone();
    for place in places {
        for (all, share) in all.iter_mut().zip(place.iter()) {
            // Both are half sure of where two touch, and it is somebody all the same.
            *all = (*all + share).min(1.0);
        }
    }
    Some(all)
}

fn narrowed(place: &Shares) -> Shares {
    Shares::from_fn(place.width(), place.height(), |x, y| Luma([step(place.get_pixel(x, y).0[0], EDGE[0], EDGE[1])]))
}

/// Of what may be persons, by how sure that is, those that are large enough, each once.
fn clear(mut seen: Vec<(f32, Shares)>) -> Vec<Shares> {
    seen.sort_by(|(one, _), (other, _)| other.total_cmp(one));
    let mut kept: Vec<(usize, Shares)> = Vec::new();
    for (_, place) in seen {
        let cells = covered(&place).count();
        let Some([.., width, height]) = frame(&place) else { continue };
        let (across, down) = (photo::pixels(place.width()), photo::pixels(place.height()));
        let is_large = photo::cells(cells) >= LEAST_AREA * photo::cells(place.len())
            && (width * across).max(height * down) >= LEAST_LENGTH * across.max(down);
        let is_known = kept.iter().any(|(others, other)| {
            let both =
                place.iter().zip(other.iter()).filter(|&(&one, &other)| is_there(one) && is_there(other)).count();
            photo::cells(both) > TWICE * photo::cells(cells.min(*others))
        });
        if is_large && !is_known {
            kept.push((cells, place));
        }
    }
    kept.sort_by_key(|&(cells, _)| std::cmp::Reverse(cells));
    kept.truncate(MAX_PERSONS);
    kept.into_iter().map(|(_, place)| place).collect()
}

/// The map of each, where they touch or cover each other only of the one that is surest to be there.
fn apart(places: &[Shares]) -> Vec<Shares> {
    let map = |(index, place): (usize, &Shares)| {
        Shares::from_fn(place.width(), place.height(), |x, y| {
            let [share] = place.get_pixel(x, y).0;
            let others = places.iter().enumerate().filter(|&(other, _)| other != index);
            let most = others.map(|(_, other)| other.get_pixel(x, y).0[0]).fold(0.0, f32::max);
            let own = (share + 0.02) / (share + most + 0.04);
            Luma([step(share, EDGE[0], EDGE[1]) * step(own, 0.4, 0.6)])
        })
    };
    places.iter().enumerate().map(map).collect()
}

fn is_there(share: f32) -> bool {
    share > 0.5
}

fn covered(place: &Shares) -> impl Iterator<Item = (u32, u32)> {
    place.enumerate_pixels().filter(|(_, _, share)| is_there(share.0[0])).map(|(x, y, _)| (x, y))
}

/// The left, the top, the width and the height of where somebody is, as parts of the photo; `None` for nowhere.
fn frame(place: &Shares) -> Option<[f32; 4]> {
    let around = |[left, top, right, bottom]: [u32; 4], (x, y)| [left.min(x), top.min(y), right.max(x), bottom.max(y)];
    let first = covered(place).next().map(|(x, y)| [x, y, x, y])?;
    let [left, top, right, bottom] = covered(place).fold(first, around);
    let part = |from: u32, to: u32, side: u32| photo::pixels(to - from) / photo::pixels(side);
    let (width, height) = place.dimensions();
    Some([part(0, left, width), part(0, top, height), part(left, right + 1, width), part(top, bottom + 1, height)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A photo of 160 x 120 places with somebody in the rectangle from `left` and `top` on.
    fn place([left, top, width, height]: [u32; 4], share: f32) -> Shares {
        let is_within = |x: u32, y: u32| (left..left + width).contains(&x) && (top..top + height).contains(&y);
        Shares::from_fn(160, 120, |x, y| Luma([if is_within(x, y) { share } else { 0.0 }]))
    }

    fn cells(places: &[Shares]) -> Vec<usize> {
        places.iter().map(|place| covered(place).count()).collect()
    }

    #[test]
    fn who_is_too_small_for_a_map_is_left_out() {
        for (size, is_kept) in [([6, 16], true), ([16, 6], true), ([5, 19], false), ([12, 15], false), ([12, 16], true)]
        {
            let kept = clear(vec![(0.9, place([20, 20, size[0], size[1]], 0.9))]);
            assert_eq!(!kept.is_empty(), is_kept, "{size:?}");
        }
        assert!(clear(vec![(1.0, place([0, 0, 160, 120], 0.5))]).is_empty(), "half sure of every place");
        assert_eq!(clear(Vec::new()).len(), 0);
    }

    #[test]
    fn who_is_seen_twice_counts_once_as_what_is_surer_and_who_is_covered_in_part_still_counts() {
        let (whole, upper) = ([20, 20, 40, 80], [20, 20, 40, 30]);
        for (sure, expected) in [([0.9, 1.0], 1200), ([1.0, 0.9], 3200)] {
            let seen = sure.into_iter().zip([whole, upper]).map(|(sure, area)| (sure, place(area, 0.9)));
            assert_eq!(cells(&clear(seen.collect())), [expected]);
        }
        let beside = vec![(1.0, place(whole, 0.9)), (0.9, place([40, 20, 40, 80], 0.9))];
        assert_eq!(cells(&clear(beside)), [3200, 3200], "they share half");
    }

    #[test]
    fn of_too_many_the_largest_stay() {
        let seen = (0..12).map(|index| (1.0, place([index * 13, 10, 12, 20 + index], 0.9))).collect();
        let kept = clear(seen);
        assert_eq!(cells(&kept), (22..32).rev().map(|height| height * 12).collect::<Vec<_>>());
    }

    #[test]
    fn everyone_is_in_the_map_of_all_who_are_too_many_or_too_small_for_one_of_their_own() {
        let many: Vec<_> = (0..12).map(|index| (1.0, place([index * 13, 10, 12, 20 + index], 0.9))).collect();
        let all = together(&many).expect("a map");
        assert!(clear(many).len() < 12);
        for index in 0..12 {
            assert!(all.get_pixel(index * 13 + 6, 20).0[0] > 0.8, "{index}");
        }
        assert_eq!(all.get_pixel(6, 100).0[0], 0.0);

        let far = together(&[(1.0, place([0, 0, 80, 120], 0.9)), (0.9, place([120, 60, 4, 6], 0.9))]).expect("a map");
        assert!(far.get_pixel(122, 62).0[0] > 0.8);
        assert!(together(&[]).is_none());
    }

    #[test]
    fn everyone_has_no_gap_where_two_touch_and_as_narrow_an_edge_as_one() {
        let both = [(1.0, place([0, 0, 81, 120], 0.5)), (1.0, place([80, 0, 60, 120], 0.5))];
        let all = narrowed(&together(&both).expect("a map"));
        assert!(all.get_pixel(80, 60).0[0] > 0.99);
        for (share, expected) in [(0.4, 0.0), (0.575, 0.5), (0.75, 1.0)] {
            let alone = narrowed(&together(&[(1.0, place([0, 0, 160, 120], share))]).expect("a map"));
            assert!((alone.get_pixel(9, 60).0[0] - expected).abs() < 1e-3, "{share}");
        }
    }

    #[test]
    fn where_two_meet_a_place_is_of_the_surer_one_and_an_edge_is_narrow() {
        let at = |map: &Shares, x: u32| map.get_pixel(x, 60).0[0];
        let maps = apart(&[place([0, 0, 80, 120], 0.95), place([60, 0, 60, 120], 0.6)]);
        assert!(at(&maps[0], 70) > 0.99 && at(&maps[1], 70) < 0.6, "both are seen there");
        assert!(at(&maps[1], 100) > 0.5 && at(&maps[0], 100) == 0.0);

        let even = apart(&[place([0, 0, 90, 120], 0.9), place([70, 0, 60, 120], 0.9)]);
        assert!((at(&even[0], 80) - 0.5).abs() < 1e-3 && (at(&even[1], 80) - 0.5).abs() < 1e-3);

        for (share, expected) in [(0.4, 0.0), (0.575, 0.5), (0.75, 1.0)] {
            assert!((at(&apart(&[place([0, 0, 160, 120], share)])[0], 9) - expected).abs() < 1e-3, "{share}");
        }
        assert_eq!(apart(&[]).len(), 0);
    }

    #[test]
    fn a_frame_is_around_all_of_somebody() {
        let near = |frame: Option<[f32; 4]>, expected: [f32; 4]| {
            frame.is_some_and(|frame| frame.iter().zip(expected).all(|(&one, other)| (one - other).abs() < 1e-6))
        };
        assert!(near(frame(&place([40, 30, 80, 60], 0.9)), [0.25, 0.25, 0.5, 0.5]));
        assert!(near(frame(&place([0, 0, 160, 120], 0.9)), [0.0, 0.0, 1.0, 1.0]));
        let mut hand = place([0, 0, 16, 12], 0.9);
        hand.put_pixel(159, 119, Luma([0.9]));
        assert!(near(frame(&hand), [0.0, 0.0, 1.0, 1.0]));
        assert_eq!(frame(&place([40, 30, 80, 60], 0.5)), None);
    }
}
