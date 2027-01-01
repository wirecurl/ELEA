//! Finding the sky of a photo with two models. `EoMT` tells what is where, but roughly. The sky segmentation model
//! draws the edge along twigs and roofs, but takes other bright and even things for sky. So the first says where the
//! second counts.

use elea_ml_protocol::Outcome;
use image::RgbImage;
use image::imageops::{FilterType, resize};
use ort::session::Session;
use ort::value::Tensor;

use crate::eomt;
use crate::map::{self, Shares};
use crate::models::{Failed, runtime};
use crate::photo;

/// Which classes of `EoMT` are a tree and the sky.
const TREE: usize = 116;
const SKY: usize = 119;
/// The other model takes a square of this side, whatever the shape of the photo.
const EDGES_SIDE: u32 = 320;
/// Up to here a place is no sky, however clear the edge.
const LEAST: f32 = 0.3;
/// Less of a photo than this is no sky.
const LEAST_AREA: f32 = 0.01;
/// How far from a place counts as near it, in pixels of the map.
const NEAR: usize = 4;

/// Where `EoMT` sees sky and trees, in the size of the map.
pub struct Guess {
    sky: Shares,
    trees: Shares,
}

/// Where the sky may be, or `None` where there is none.
pub fn guess(session: &mut Session, photo: &RgbImage) -> Result<Option<Guess>, Failed> {
    let whole = map::size(photo.dimensions());
    let guess = eomt::look(session, photo, |seen| {
        Ok(Guess { sky: map::scaled(&seen.whole(SKY)?, whole), trees: map::scaled(&seen.whole(TREE)?, whole) })
    })?;
    Ok(guess.sky.iter().any(|&share| share > LEAST).then_some(guess))
}

/// The map of the sky, whose edges the other model draws where `guess` has some of it near.
pub fn refined(session: &mut Session, photo: &RgbImage, guess: &Guess) -> Result<Outcome, Failed> {
    let squashed = resize(photo, EDGES_SIDE, EDGES_SIDE, FilterType::Triangle);
    let side = EDGES_SIDE as usize;
    let input = Tensor::from_array(([1, 3, side, side], map::planes(squashed.as_raw()))).map_err(runtime)?;
    let outputs = session.run(ort::inputs![input]).map_err(runtime)?;
    // The others are coarser ones on the way to the first.
    let (_, values) = outputs[0].try_extract_tensor::<f32>().map_err(runtime)?;
    let edges = map::scaled(&map::shares((EDGES_SIDE, EDGES_SIDE), values.to_vec())?, guess.sky.dimensions());
    let sky = joined(guess, &edges);
    if sky.iter().any(|share| share.is_nan()) {
        return Err(runtime("the model answered without a map"));
    }
    let area = photo::cells(sky.iter().filter(|&&share| share > 0.5).count());
    let found = area >= LEAST_AREA * photo::cells(sky.len());
    Ok(Outcome::Subject { map: if found { Some(map::encoded(&sky)?) } else { None } })
}

fn joined(Guess { sky, trees }: &Guess, edges: &Shares) -> Shares {
    let (most, least) = (around(sky, f32::max), around(sky, f32::min));
    let is_clear = sky.iter().any(|&share| share > 0.8);
    Shares::from_fn(sky.width(), sky.height(), |x, y| {
        let [sky, tree, edge, most, least] =
            [sky, trees, edges, &most, &least].map(|shares| shares.get_pixel(x, y).0[0]);
        // Between leaves there is sky that EoMT takes for tree, far from any that it sees.
        let gaps = if is_clear { step(tree + sky, 0.5, 0.8) * step(tree, 0.1, 0.4) } else { 0.0 };
        image::Luma([(edge * step(most, LEAST, 0.7).max(gaps)).max(step(least, 0.8, 0.95))])
    })
}

/// From each place the one of those near it that `choose` takes.
fn around(shares: &Shares, choose: fn(f32, f32) -> f32) -> Shares {
    let line = |values: Vec<f32>| -> Vec<f32> {
        let near = |at: usize| &values[at.saturating_sub(NEAR)..(at + NEAR + 1).min(values.len())];
        (0..values.len()).map(|at| near(at).iter().copied().reduce(choose).unwrap_or_default()).collect()
    };
    let (width, height) = shares.dimensions();
    let rows: Vec<Vec<f32>> =
        (0..height).map(|y| line((0..width).map(|x| shares.get_pixel(x, y).0[0]).collect())).collect();
    let columns: Vec<Vec<f32>> = (0..width as usize).map(|x| line(rows.iter().map(|row| row[x]).collect())).collect();
    Shares::from_fn(width, height, |x, y| image::Luma([columns[x as usize][y as usize]]))
}

/// From 0 at `from` and below to 1 at `to` and above, without a bend.
fn step(value: f32, from: f32, to: f32) -> f32 {
    let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of this many pixels each.
    fn row(shares: &[(f32, u32)]) -> Shares {
        let values: Vec<f32> = shares.iter().flat_map(|&(share, count)| (0..count).map(move |_| share)).collect();
        let width = u32::try_from(values.len()).expect("a short row");
        map::shares((width, 1), values).expect("a row")
    }

    fn at(shares: &Shares, x: u32) -> f32 {
        shares.get_pixel(x, 0).0[0]
    }

    #[test]
    fn the_edge_counts_only_near_what_may_be_sky() {
        let guess = Guess { sky: row(&[(1.0, 20), (0.0, 30)]), trees: row(&[(0.0, 50)]) };
        let sky = joined(&guess, &row(&[(0.9, 10), (0.2, 5), (1.0, 7), (0.0, 8), (1.0, 20)]));
        assert!(at(&sky, 5) > 0.999 && at(&sky, 12) > 0.999, "in the middle of the sky it does not count");
        assert!(at(&sky, 21) > 0.999, "a little beyond what was guessed");
        assert!(at(&sky, 26) < 0.001 && at(&sky, 40) < 0.001, "a bright wall far from the sky");
    }

    #[test]
    fn between_leaves_is_sky_only_in_a_photo_with_a_clear_one() {
        let edges = row(&[(1.0, 60)]);
        let trees = || row(&[(0.0, 20), (0.9, 40)]);
        let clear = joined(&Guess { sky: row(&[(0.9, 20), (0.1, 40)]), trees: trees() }, &edges);
        assert!(at(&clear, 50) > 0.999);
        let unclear = joined(&Guess { sky: row(&[(0.7, 20), (0.1, 40)]), trees: trees() }, &edges);
        assert!(at(&unclear, 50) < 0.001);
    }

    #[test]
    fn what_is_near_reaches_four_pixels_each_way_and_ends_with_the_map() {
        let mut shares = Shares::new(12, 9);
        shares.put_pixel(6, 4, image::Luma([1.0]));
        let most = around(&shares, f32::max);
        for (x, y, expected) in [(2, 0, 1.0), (10, 8, 1.0), (6, 4, 1.0), (1, 4, 0.0), (11, 4, 0.0)] {
            assert_eq!(most.get_pixel(x, y).0, [expected], "{x}, {y}");
        }
        assert!(around(&shares, f32::min).iter().all(|&share| share == 0.0));
        assert_eq!(around(&row(&[(0.5, 1)]), f32::min), row(&[(0.5, 1)]));
    }
}
