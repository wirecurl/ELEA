//! Pictures and spots for the tests.

use std::sync::Mutex;

use elea_retouch::{Area, Photo, Picture, Piece, Place, Rgb, Spot, are_valid, heal};

/// A picture of what `color` says about each column and row.
pub fn picture((width, height): (u32, u32), color: impl Fn(u32, u32) -> [f64; 3]) -> Picture {
    let pixels = (0..height).flat_map(|row| (0..width).map(move |column| (column, row)));
    let pixels = pixels.map(|(column, row)| color(column, row).map(|value| (value * 65535.0) as u16)).collect();
    Picture::new((width, height), pixels).expect("as many pixels as it says")
}

/// Noise from -1 to 1 that is the same every time.
pub fn noise(column: u32, row: u32) -> f64 {
    let mut value = column.wrapping_mul(0x9E37_79B1) ^ row.wrapping_mul(0x85EB_CA77);
    value = (value ^ (value >> 15)).wrapping_mul(0x2C1B_3C6D);
    value = (value ^ (value >> 12)).wrapping_mul(0x297A_2D39);
    f64::from((value ^ (value >> 15)) % 2001) / 1000.0 - 1.0
}

/// Skin in a light that falls off to the right, with grain.
pub fn skin(column: u32, row: u32) -> [f64; 3] {
    let light = 1.0 - f64::from(column) / 4000.0 + 0.02 * noise(column, row);
    [0.8 * light, 0.6 * light, 0.5 * light]
}

pub fn spot(at: Place, radius: f64, from: Place) -> Spot {
    Spot { radius, copies: false, pieces: vec![Piece { points: vec![at], from }] }
}

/// The pixels of a photo with these spots, drawn all at once.
pub fn healed(photo: &Picture, spots: &[Spot]) -> Vec<Rgb> {
    assert!(are_valid(spots, photo.size()), "{spots:?}");
    let mut pixels = whole(photo);
    draw(photo, spots, Area::whole(photo.size()), 1, &mut pixels);
    pixels
}

pub fn whole(photo: &Picture) -> Vec<Rgb> {
    let Ok(pixels) = photo.read(Area::whole(photo.size()));
    pixels
}

/// Draws the spots in a part of `pixels`, which are those of the whole photo.
pub fn draw(photo: &Picture, spots: &[Spot], within: Area, threads: usize, pixels: &mut [Rgb]) {
    let pixels = Mutex::new(pixels);
    let lay = |area: Area, drawn: &[Rgb]| {
        assert_eq!(area.within(within), area, "nothing outside is touched");
        lay(photo.size(), &mut pixels.lock().expect("no panic"), area, drawn);
        Ok(())
    };
    let Ok(()) = heal(photo, spots, within, threads, lay);
}

/// Puts the pixels of an area among those of a picture.
pub fn lay((width, _): (u32, u32), pixels: &mut [Rgb], area: Area, drawn: &[Rgb]) {
    for (row, drawn) in (area.top..area.bottom).zip(drawn.chunks_exact(area.width() as usize)) {
        let start = (row * width + area.left) as usize;
        pixels[start..start + drawn.len()].copy_from_slice(drawn);
    }
}

/// How far a pixel is from a place, in radii.
pub fn far(photo: &Picture, index: usize, [x, y]: Place, radius: f64) -> f64 {
    let (width, height) = photo.size();
    let (column, row) = (index as u32 % width, index as u32 / width);
    let long = f64::from(width.max(height));
    ((f64::from(column) + 0.5) / long - x).hypot((f64::from(row) + 0.5) / long - y) / radius
}

/// The mean of the pixels up to so many radii around a place, and how far they are from it in general, as parts of
/// white.
pub fn tone(photo: &Picture, pixels: &[Rgb], at: Place, radius: f64, [from, to]: [f64; 2]) -> (f64, f64) {
    let near = pixels.iter().enumerate().filter(|(index, _)| (from..to).contains(&far(photo, *index, at, radius)));
    let near: Vec<_> = near.map(|(_, [_, green, _])| f64::from(*green) / 65535.0).collect();
    let mean = near.iter().sum::<f64>() / near.len() as f64;
    let spread = near.iter().map(|value| (value - mean).powi(2)).sum::<f64>() / near.len() as f64;
    (mean, spread.sqrt())
}
