//! Drawing the spots of a photo.

use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::thread::available_parallelism;

use elea_protocol::RetouchSpot;
use elea_retouch::{Area, Photo, Rgb, Spot, are_valid, colors, heal, rgba};

use crate::raster::Image;

/// More cores do not make it quicker.
const THREADS: usize = 8;

/// Draws spots into a picture of a whole photo as its file is, in any size. One that cannot have them stays as it is.
pub fn retouch(picture: &mut Image, spots: &[RetouchSpot]) {
    let spots: Vec<Spot> = spots.iter().map(Spot::from).collect();
    let size = (picture.width, picture.height);
    let is_whole = picture.pixels.len() as u64 == u64::from(size.0) * u64::from(size.1) * 4;
    if spots.is_empty() || !is_whole || !are_valid(&spots, size) {
        return;
    }
    // Spots show what the file had where others are drawn, so all of them wait until nothing reads it any more.
    let drawn = Mutex::new(Vec::new());
    let threads = available_parallelism().map_or(1, usize::from).min(THREADS);
    let Ok(()) = heal(&Pixels(picture), &spots, Area::whole(size), threads, |area, pixels| {
        drawn.lock().unwrap_or_else(PoisonError::into_inner).push((area, rgba(pixels)));
        Ok(())
    });
    for (area, pixels) in drawn.into_inner().unwrap_or_else(PoisonError::into_inner) {
        let length = area.width() as usize * 4;
        for (row, pixels) in (area.top..).zip(pixels.chunks_exact(length)) {
            let start = place(size.0, area.left, row);
            picture.pixels[start..start + length].copy_from_slice(pixels);
        }
    }
}

struct Pixels<'a>(&'a Image);

impl Photo for Pixels<'_> {
    type Error = Infallible;

    fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    fn read(&self, area: Area) -> Result<Vec<Rgb>, Infallible> {
        let row = |row| {
            let start = place(self.0.width, area.left, row);
            colors(&self.0.pixels[start..start + area.width() as usize * 4], 4)
        };
        Ok((area.top..area.bottom).flat_map(row).collect())
    }
}

/// Where a pixel is in a picture.
fn place(width: u32, column: u32, row: u32) -> usize {
    (row as usize * width as usize + column as usize) * 4
}

#[cfg(test)]
pub(crate) mod tests {
    use elea_protocol::RetouchPiece;

    use super::*;

    pub fn spot(at: [f64; 2], radius: f64, from: [f64; 2]) -> RetouchSpot {
        RetouchSpot { radius, copies: false, pieces: vec![RetouchPiece { points: vec![at], from }] }
    }

    /// A wall that gets brighter to the right, with dark dust of 10 pixels across around `places`.
    pub fn wall((width, height): (u32, u32), places: &[[u32; 2]]) -> Image {
        let is_dust =
            |x: u32, y: u32| places.iter().any(|[across, down]| x.abs_diff(*across).max(y.abs_diff(*down)) < 5);
        let pixel = |x: u32, y: u32| {
            let light = u8::try_from(100 + 100 * x / width).expect("a byte");
            if is_dust(x, y) { [10, 10, 10, 255] } else { [light, light, light / 2, 255] }
        };
        let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y))).collect();
        Image { width, height, pixels }
    }

    #[test]
    fn spots_hide_what_is_under_them_and_nothing_else_changes() {
        let size = (400, 200);
        let mut picture = wall(size, &[[100, 60], [300, 0], [399, 199]]);
        let spots = [
            spot([0.25, 0.15], 0.03, [0.1, 0.1]),
            spot([0.75, 0.0], 0.03, [0.1, 0.1]),
            spot([0.9975, 0.4975], 0.03, [-0.1, -0.1]),
        ];
        retouch(&mut picture, &spots);
        let clean = wall(size, &[]);
        assert!(picture.pixels.iter().zip(&clean.pixels).all(|(one, other)| one.abs_diff(*other) <= 1));
        let far = |index: usize| index % 400 > 120 && index % 400 < 280;
        let same = |picture: &Image| {
            let pixels = picture.pixels.as_chunks::<4>().0.iter().enumerate();
            pixels.filter(|(index, _)| far(*index)).map(|(_, pixel)| *pixel).collect::<Vec<_>>()
        };
        assert_eq!(same(&picture), same(&clean));
    }

    #[test]
    fn a_picture_that_cannot_have_the_spots_stays_as_it_is() {
        let picture = wall((400, 200), &[[100, 60]]);
        let low = spot([0.25, 0.8], 0.03, [0.1, -0.1]);
        let mut same = picture.clone();
        retouch(&mut same, &[low]);
        retouch(&mut same, &[]);
        assert_eq!(same, picture);
        let mut broken = Image { height: 300, ..picture };
        let before = broken.clone();
        retouch(&mut broken, &[spot([0.25, 0.15], 0.03, [0.1, 0.1])]);
        assert_eq!(broken, before);
    }
}
