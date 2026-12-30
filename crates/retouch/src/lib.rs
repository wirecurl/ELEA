//! Spots of a photo that show another part of it instead: dust, a pimple, a cable in the sky.
//!
//! All places are parts of the longer side of the photo as its file is displayed, `[x, y]` from its upper left corner,
//! and which of them count never depends on how many pixels there are, so a small copy shows what the photo does. With
//! `r` the radius of a spot:
//!
//! 1. **The outline** of a piece is a line around its stroke, at [`AROUND`] radii but at least [`CLEAR`] beyond its
//!    edge, with a place every quarter radius. A place does not count that is outside the photo, here or at the
//!    patch, or within another piece or spot, for that is to be covered itself.
//! 2. At each of them the mean colour of a disc of a fifth of a radius, less that of the same disc at the patch, is how
//!    much brighter it is here. The colours are the numbers of the file, close to roots of light.
//! 3. Between them that difference is a mean of the places within 4 radii, weighted by `1 / (d² + (r/8)²)` less what
//!    that is at 4 radii, `d` being how far away they are. A place counts less the more its difference is unlike that
//!    of the others there, by `1 / (1 + (u/m)²)`: `u` is how far it is from their median and `m` three times the median
//!    of that, at least 0.04. This is what the patch is changed by, but never to a tone more than 0.02 brighter or
//!    darker than all that is around the spot. It is worked out six times a radius and drawn between these. A spot that
//!    copies skips it.
//! 4. The patch covers all of the photo within 0.7 radii of the stroke and fades to nothing at one, smoothly. Where
//!    pieces of a stroke meet, each has that much of the spot, times how much nearer it is: all of it for the nearest,
//!    smoothly down to nothing for one that is a radius further away.
//! 5. Spots cover one another in their order. Each of them shows the file, never what another spot made of it, so any
//!    part of a photo can be drawn alone.
//! 6. Half of one grain and half of another are less than either: with `w` the parts that everything has in a pixel,
//!    its fine detail is divided by the root of the sum of `w²`.
//!
//! The way to the patch is rounded to whole pixels, which keeps its grain and sharpness.
//!
//! Eyes that a flash made red come after the spots, in what these left: `eye.rs` says how one is drawn and
//! [`find_eye`] how it is found, which [`EyeSearch`] has done in the picture that tells.
//!
//! `cases.json` beside this crate's manifest holds what both make of a made picture, for whoever draws them otherwise.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in a picture, far below where a number gets inexact, and colours"
)]

mod eye;
mod find;
mod heal;
mod outline;
mod parts;
mod photo;
mod pupil;
mod redraw;
mod search;
mod stroke;
mod usual;

pub use eye::{EYE_RADII, Eye, LEAST, MAX_EYES, are_valid_eyes, darken};
pub use find::{Finder, Found, POOR};
pub use heal::heal;
pub use outline::outline;
pub use parts::{Missing, Parts, needed};
pub use photo::{Area, Photo, Picture, Rgb, colors, rgba};
pub use pupil::{find_eye, searched};
pub use redraw::to_redraw;
pub use search::{EyeFound, EyeSearch};
pub use stroke::{off_stroke, simplified};

/// The most spots of a photo.
pub const MAX_SPOTS: usize = 100;
/// The most pieces of a spot, and of all spots of a photo together.
pub const MAX_PIECES: usize = 12;
pub const MAX_PIECES_TOGETHER: usize = 200;
/// The most points of all spots of a photo together, and how long their strokes are at most, one after the other.
pub const MAX_POINTS: usize = 3000;
pub const MAX_LENGTH: f64 = 20.0;
/// The least and the largest radius of a spot.
pub const RADII: [f64; 2] = [0.002, 0.05];
/// How many radii a patch is away at least.
pub const NEAREST: f64 = 2.0;

/// How far from its stroke the outline of a spot is, in radii.
pub const AROUND: f64 = 1.2;
/// How far beyond the edge of a spot its outline is at least: two pixels of a copy of 1000, so that what the spot is to
/// hide does not blur into it.
pub const CLEAR: f64 = 0.002;

/// What a place that is found is rounded to: a tenth of a pixel of a photo of 100 megapixels.
const DIGITS: f64 = 1e5;
/// What the arithmetic of another app may differ by.
const TOLERANCE: f64 = 1e-6;
/// How far valid spots may reach over the edges: apps may know the sides of a photo only from those of its preview,
/// which are rounded, and a photo may take over the spots of a small copy.
const EDGE: f64 = 0.01;

/// A place, or the way from one to another.
pub type Place = [f64; 2];

/// A stroke that something else shows instead of the file. What draws spots takes only those of which [`are_valid`]
/// says so.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub radius: f64,
    /// Shows its patches as they are, not fitted to what is around it.
    pub copies: bool,
    /// Each begins where the one before ends.
    pub pieces: Vec<Piece>,
}

/// A part of a stroke with a patch of its own.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub points: Vec<Place>,
    /// The way to the patch.
    pub from: Place,
}

/// Whether these may be the spots of a photo of `size` pixels as displayed.
#[must_use]
pub fn are_valid(spots: &[Spot], size: (u32, u32)) -> bool {
    let pieces = || spots.iter().flat_map(|spot| &spot.pieces);
    let points: usize = pieces().map(|piece| piece.points.len()).sum();
    spots.len() <= MAX_SPOTS
        && pieces().count() <= MAX_PIECES_TOGETHER
        && points <= MAX_POINTS
        && spots.iter().all(|spot| spot.is_valid(sides(size)))
        && pieces().map(|piece| stroke::length(&piece.points)).sum::<f64>() <= MAX_LENGTH + TOLERANCE
}

impl Spot {
    /// The spot with all its patches as much further on, as far as they stay in a photo of `size` pixels; none when one
    /// of them would be too close to it.
    #[must_use]
    pub fn with_patches_moved(&self, by: Place, size: (u32, u32)) -> Option<Self> {
        let sides = sides(size);
        let by: Place = std::array::from_fn(|axis| {
            let (mut least, mut most) = (f64::NEG_INFINITY, f64::INFINITY);
            for Piece { points, from } in &self.pieces {
                let [low, high] = reach(points, self.radius, sides, axis);
                least = least.max(-low - from[axis]);
                most = most.min(sides[axis] - high - from[axis]);
            }
            // What came from another app may reach over an edge.
            by[axis].max(least.min(0.0)).min(most.max(0.0))
        });
        let moved = |piece: &Piece| Piece { points: piece.points.clone(), from: rounded(sum(piece.from, by)) };
        let moved = Self { pieces: self.pieces.iter().map(moved).collect(), ..*self };
        moved.is_valid(sides).then_some(moved)
    }

    /// Comparisons with NaN are false, so none gets past these.
    fn is_valid(&self, sides: Place) -> bool {
        (1..=MAX_PIECES).contains(&self.pieces.len())
            && self.pieces.iter().all(|piece| piece.is_valid(self.radius, sides))
            && self.pieces.windows(2).all(|pair| pair[0].points.last() == pair[1].points.first())
    }
}

impl Piece {
    fn is_valid(&self, radius: f64, sides: Place) -> bool {
        let [x, y] = self.from;
        is_stroke(&self.points, radius, sides)
            && x.hypot(y) >= NEAREST * radius - TOLERANCE
            && has_patch(&self.points, radius, self.from, sides, EDGE)
    }
}

/// Whether a spot may lie on these points.
fn is_stroke(points: &[Place], radius: f64, sides: Place) -> bool {
    (RADII[0]..=RADII[1]).contains(&radius)
        && (1..=MAX_POINTS).contains(&points.len())
        && points.iter().all(|point| is_inside(*point, sides, EDGE))
}

/// Whether there is something in the photo for all of a stroke that is in it.
fn has_patch(points: &[Place], radius: f64, from: Place, sides: Place, edge: f64) -> bool {
    [0, 1].into_iter().all(|axis| {
        let [low, high] = reach(points, radius, sides, axis);
        low + from[axis] >= -edge && high + from[axis] <= sides[axis] + edge
    })
}

/// The least and the largest place on one axis of what a stroke covers of the photo.
fn reach(points: &[Place], radius: f64, sides: Place, axis: usize) -> [f64; 2] {
    let along = || points.iter().map(|point| point[axis]);
    let low = along().fold(f64::INFINITY, f64::min) - radius;
    let high = along().fold(0.0, f64::max) + radius;
    [low.max(0.0), high.min(sides[axis])]
}

/// The sides of a photo of so many pixels in parts of the longer one.
fn sides((width, height): (u32, u32)) -> Place {
    let long = f64::from(width.max(height).max(1));
    [f64::from(width) / long, f64::from(height) / long]
}

fn is_inside(place: Place, sides: Place, edge: f64) -> bool {
    place.iter().zip(sides).all(|(at, side)| (-edge..=side + edge).contains(at))
}

fn rounded(place: Place) -> Place {
    place.map(|at| (at * DIGITS).round() / DIGITS)
}

fn sum([x, y]: Place, [across, down]: Place) -> Place {
    [x + across, y + down]
}
