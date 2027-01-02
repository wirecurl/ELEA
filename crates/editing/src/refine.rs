//! Noise reduction and sharpening of a part of a photo.

use std::sync::{Mutex, PoisonError};

use elea_color::shared;
use elea_detail::{Amounts, Detail, MAX_AMOUNT, RADII};
use elea_retouch::Area;

use crate::raster::Image;

/// The most pixels across and down that a core draws at a time, for which it holds some 16 MB.
const TILE: u32 = 384;

/// The amounts that need most of what is around a part.
pub(crate) const MOST: Amounts = Amounts {
    sharpness: MAX_AMOUNT,
    radius: RADII[1],
    protection: MAX_AMOUNT,
    noise: MAX_AMOUNT,
    color_noise: MAX_AMOUNT,
};

/// As [`needed`], whatever the amounts are, for a copy of the photo that is `scale` times as large as its file.
#[must_use]
pub fn most_needed(scale: f64, part: Area, size: (u32, u32)) -> Option<Area> {
    needed(&Detail::new(&MOST, scale)?, part, size)
}

/// What of a photo of this size it takes to draw a part of it. `None` for a part that is empty or not all in it.
#[must_use]
pub fn needed(detail: &Detail, part: Area, (width, height): (u32, u32)) -> Option<Area> {
    if part.is_empty() || part.right > width || part.bottom > height {
        return None;
    }
    let side = |from: u32, to: u32, side: u32| {
        let needed = detail.needed(from as usize..to as usize, side as usize);
        Some((u32::try_from(needed.start).ok()?, u32::try_from(needed.end).ok()?))
    };
    let ((left, right), (top, bottom)) = (side(part.left, part.right, width)?, side(part.top, part.bottom, height)?);
    Some(Area { left, top, right, bottom })
}

/// Draws `part` of a photo of this size, both in RGBA. `pixels` are those of the area `told`; `None` if that has not all
/// it [needs](needed).
#[must_use]
pub fn draw(detail: &Detail, pixels: &[u8], told: Area, part: Area, size: (u32, u32)) -> Option<Vec<u8>> {
    let needed_of = |part| needed(detail, part, size).filter(|needed| needed.within(told) == *needed);
    if pixels.len() != told.width() as usize * told.height() as usize * 4 || needed_of(part).is_none() {
        return None;
    }
    let across = pieces(part.left, part.right);
    let tiles = pieces(part.top, part.bottom)
        .flat_map(|(top, bottom)| across.clone().map(move |(left, right)| Area { left, top, right, bottom }));
    let tiles: Vec<_> = tiles.map(|tile| Some((tile, needed_of(tile)?))).collect::<Option<_>>()?;
    let stride = part.width() as usize * 4;
    let drawn = Mutex::new(vec![u8::MAX; stride * part.height() as usize]);
    shared(tiles.into_iter(), |(tile, read)| {
        let colors: Vec<[u8; 3]> =
            cut(pixels, told, read).flat_map(|line| line.as_chunks::<4>().0).map(|&[r, g, b, _]| [r, g, b]).collect();
        let width = read.width() as usize;
        let colors = detail.draw(&colors, width);
        let lines = colors.chunks_exact(width).skip((tile.top - read.top) as usize);
        let from = (tile.left - part.left) as usize * 4;
        let mut drawn = drawn.lock().unwrap_or_else(PoisonError::into_inner);
        let rows = drawn.chunks_exact_mut(stride).skip((tile.top - part.top) as usize).take(tile.height() as usize);
        for (row, line) in rows.zip(lines) {
            let line = &line[(tile.left - read.left) as usize..][..tile.width() as usize];
            for (pixel, color) in row[from..].as_chunks_mut::<4>().0.iter_mut().zip(line) {
                pixel[..3].copy_from_slice(color);
            }
        }
    });
    Some(drawn.into_inner().unwrap_or_else(PoisonError::into_inner))
}

/// Gives all of a picture what `detail` says. One without all its pixels stays as it is.
pub fn refine(picture: &mut Image, detail: &Detail) {
    let size = (picture.width, picture.height);
    if let Some(pixels) = draw(detail, &picture.pixels, Area::whole(size), Area::whole(size), size) {
        picture.pixels = pixels;
    }
}

/// A side in as few pieces of about the same length as [`TILE`] allows.
fn pieces(from: u32, to: u32) -> impl Iterator<Item = (u32, u32)> + Clone {
    let length = (to - from).div_ceil((to - from).div_ceil(TILE));
    (from..to).step_by(length as usize).map(move |start| (start, (start + length).min(to)))
}

/// The pixels in RGBA of the part `inner` of those that lie at `outer`.
pub(crate) fn cut(pixels: &[u8], outer: Area, inner: Area) -> impl Iterator<Item = &[u8]> {
    let stride = outer.width() as usize * 4;
    let from = (inner.left - outer.left) as usize * 4;
    let lines = pixels.chunks_exact(stride).skip((inner.top - outer.top) as usize).take(inner.height() as usize);
    lines.map(move |line| &line[from..from + inner.width() as usize * 4])
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMOUNTS: Amounts = Amounts { sharpness: 70.0, radius: 1.5, protection: 20.0, noise: 60.0, color_noise: 60.0 };
    const SIZE: (u32, u32) = (900, 500);

    fn photo() -> Vec<u8> {
        let level = |index: u32| u8::try_from((index.wrapping_mul(0x9E37_79B1) >> 24) / 6 + 90).expect("a byte");
        let pixel = |index: u32| [level(3 * index), level(3 * index + 1), level(3 * index + 2), u8::MAX];
        (0..SIZE.0 * SIZE.1).flat_map(pixel).collect()
    }

    #[test]
    fn a_part_is_as_in_the_whole_photo() {
        let detail = Detail::new(&AMOUNTS, 1.0).expect("something to do");
        let photo = photo();
        let colors: Vec<_> = photo.as_chunks::<4>().0.iter().map(|&[r, g, b, _]| [r, g, b]).collect();
        let whole = detail.draw(&colors, SIZE.0 as usize);
        // The last needs two tiles across and two down.
        for (left, top, right, bottom) in [(0, 0, 1, 1), (200, 130, 340, 290), (890, 490, 900, 500), (10, 40, 880, 460)]
        {
            let part = Area { left, top, right, bottom };
            let told = needed(&detail, part, SIZE).expect("a part of it");
            let pixels: Vec<u8> = cut(&photo, Area::whole(SIZE), told).flatten().copied().collect();
            let drawn = draw(&detail, &pixels, told, part, SIZE).expect("drawn");
            let rows = &whole.as_chunks::<{ SIZE.0 as usize }>().0[top as usize..bottom as usize];
            let expected = rows.iter().flat_map(|row| &row[left as usize..right as usize]);
            assert!(drawn.as_chunks::<4>().0.iter().map(|&[r, g, b, _]| [r, g, b]).eq(expected.copied()), "{part:?}");
            assert!(drawn.iter().skip(3).step_by(4).all(|alpha| *alpha == u8::MAX), "{part:?}");
        }
    }

    #[test]
    fn a_part_that_is_not_there_and_pixels_of_another_one_are_refused() {
        let detail = Detail::new(&AMOUNTS, 1.0).expect("something to do");
        for (left, top, right, bottom) in [(5, 5, 5, 9), (5, 9, 9, 5), (0, 0, 901, 10), (0, 0, 10, 501)] {
            assert_eq!(needed(&detail, Area { left, top, right, bottom }, SIZE), None);
        }
        let photo = photo();
        let whole = Area::whole(SIZE);
        assert!(draw(&detail, &photo, whole, whole, SIZE).is_some());
        assert!(draw(&detail, &photo[4..], whole, whole, SIZE).is_none());
        let right = Area { left: 300, ..whole };
        let pixels: Vec<u8> = cut(&photo, whole, right).flatten().copied().collect();
        assert!(draw(&detail, &pixels, right, right, SIZE).is_none(), "it needs more to its left");
    }
}
