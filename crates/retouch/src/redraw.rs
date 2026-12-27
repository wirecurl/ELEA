//! What has to be drawn again.

use crate::Spot;
use crate::heal::area_of;
use crate::photo::Area;
use crate::stroke::{Stroke, do_meet, outline_off};

/// The parts of a photo of `size` pixels that look different once it has the spots `after` instead of `before`: where
/// spots came, went, moved or changed, and those beside them, whose surroundings count or not depending on these. They
/// may overlap.
#[must_use]
pub fn to_redraw(before: &[Spot], after: &[Spot], size: (u32, u32)) -> Vec<Area> {
    let same = before.iter().zip(after).take_while(|(before, after)| before == after).count();
    let (gone, new) = (&before[same..], &after[same..]);
    let kept = gone.iter().rev().zip(new.iter().rev()).take_while(|(before, after)| before == after).count();
    let (gone, new) = (&gone[..gone.len() - kept], &new[..new.len() - kept]);
    let strokes = |spot: &Spot| {
        let radius = spot.radius;
        spot.pieces.iter().map(move |piece| (Stroke::new(&piece.points), radius)).collect::<Vec<_>>()
    };
    let changed: Vec<_> = gone.iter().chain(new).flat_map(strokes).collect();
    let is_beside = |(stroke, radius): &(Stroke, f64)| {
        let around = stroke.bounds(outline_off(*radius));
        changed.iter().any(|(stroke, radius)| do_meet(stroke.bounds(*radius), around))
    };
    let beside: Vec<_> =
        after[..same].iter().chain(&after[after.len() - kept..]).flat_map(strokes).filter(is_beside).collect();
    let long = f64::from(size.0.max(size.1));
    changed
        .iter()
        .chain(&beside)
        .map(|(stroke, radius)| area_of(stroke.bounds(*radius), long, Area::whole(size)))
        .filter(|area| !area.is_empty())
        .collect()
}
