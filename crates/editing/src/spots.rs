//! Drawing the spots of a photo and its eyes that are red no more.

use std::convert::Infallible;
use std::sync::{Mutex, PoisonError};
use std::thread::available_parallelism;

use elea_protocol::{RedEye, RetouchSpot};
use elea_retouch::{Area, Eye, Photo, Rgb, Spot, are_valid, are_valid_eyes, colors, darken, heal, rgba, to_redraw};

use crate::raster::Image;
use crate::refine;

/// More cores do not make it quicker.
const THREADS: usize = 8;

/// What is done to parts of a photo before all else: spots show another part of it, then pupils get dark.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Retouching {
    pub spots: Vec<RetouchSpot>,
    pub eyes: Vec<RedEye>,
}

impl Retouching {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spots.is_empty() && self.eyes.is_empty()
    }
}

/// Draws it into a picture of a whole photo as its file is, in any size. One that cannot have it stays as it is.
pub fn retouch(picture: &mut Image, retouching: &Retouching) {
    let pixels = Pixels::of(picture);
    if let Some(drawable) = pixels.drawable(retouching) {
        let whole = Area::whole(pixels.size);
        let Ok(healed) = drawable.healed(&pixels, whole);
        finish(&mut picture.pixels, whole, healed, &drawable);
    }
}

/// Draws it into `picture`, which shows `file` with what was done `before`. Only what differs is drawn.
pub(crate) fn retouch_again(file: &Image, picture: &mut Image, before: &Retouching, retouching: &Retouching) {
    let pixels = Pixels::of(file);
    let (Some(before), Some(after)) = (pixels.drawable(before), pixels.drawable(retouching)) else {
        picture.clone_from(file);
        retouch(picture, retouching);
        return;
    };
    let whole = Area::whole(pixels.size);
    // They may overlap, so each is done before the next one begins.
    for area in after.changes(&before) {
        let mut drawn = pixels.cut(area);
        let Ok(healed) = after.healed(&pixels, area);
        finish(&mut drawn, area, healed, &after);
        lay(&mut picture.pixels, whole, [(area, drawn)]);
    }
}

/// Lays what was `healed` into the pixels of an `area` of the file and darkens the eyes in it.
pub(crate) fn finish(
    pixels: &mut [u8],
    area: Area,
    healed: Vec<(Area, Vec<u8>)>,
    Drawable { eyes, size, .. }: &Drawable,
) {
    lay(pixels, area, healed);
    for eye in eyes {
        let part = eye.area(*size).within(area);
        if !part.is_empty() {
            let mut colours = colors(&cut(pixels, area, part), 4);
            darken(std::slice::from_ref(eye), *size, part, &mut colours);
            lay(pixels, area, [(part, rgba(&colours))]);
        }
    }
}

/// Lays parts of a photo into the pixels of an area that has them.
pub(crate) fn lay(pixels: &mut [u8], area: Area, parts: impl IntoIterator<Item = (Area, Vec<u8>)>) {
    for (part, drawn) in parts {
        let length = part.width() as usize * 4;
        for (row, drawn) in (part.top - area.top..).zip(drawn.chunks_exact(length)) {
            let start = place(area.width(), part.left - area.left, row);
            pixels[start..start + length].copy_from_slice(drawn);
        }
    }
}

/// The pixels of a part of an area.
pub(crate) fn cut(pixels: &[u8], area: Area, part: Area) -> Vec<u8> {
    refine::cut(pixels, area, part).flatten().copied().collect()
}

/// Whether these are as many bytes as the pixels of an area have.
pub(crate) fn has_all(pixels: &[u8], area: Area) -> bool {
    pixels.len() as u64 == u64::from(area.width()) * u64::from(area.height()) * 4
}

/// What can be drawn into a photo of this size.
pub(crate) struct Drawable {
    size: (u32, u32),
    pub spots: Vec<Spot>,
    eyes: Vec<Eye>,
}

impl Drawable {
    /// `None` for what a photo of this size cannot have.
    pub fn new(Retouching { spots, eyes }: &Retouching, size: (u32, u32)) -> Option<Self> {
        let (spots, eyes): (Vec<_>, Vec<_>) =
            (spots.iter().map(Spot::from).collect(), eyes.iter().map(Eye::from).collect());
        (are_valid(&spots, size) && are_valid_eyes(&eyes, size)).then_some(Self { size, spots, eyes })
    }

    /// Where a photo looks different than with what was done `before`. These may overlap.
    pub fn changes(&self, before: &Self) -> Vec<Area> {
        let same = before.eyes.iter().zip(&self.eyes).take_while(|(before, after)| before == after).count();
        let eyes = before.eyes[same..].iter().chain(&self.eyes[same..]).map(|eye| eye.area(self.size));
        to_redraw(&before.spots, &self.spots, self.size).into_iter().chain(eyes).collect()
    }

    /// What the spots make of an area. They show what the photo had where others are drawn, so all of them are done
    /// before any is laid on it.
    pub fn healed<P: Photo>(&self, photo: &P, area: Area) -> Result<Vec<(Area, Vec<u8>)>, P::Error> {
        let drawn = Mutex::new(Vec::new());
        let threads = available_parallelism().map_or(1, usize::from).min(THREADS);
        heal(photo, &self.spots, area, threads, |area, pixels| {
            drawn.lock().unwrap_or_else(PoisonError::into_inner).push((area, rgba(pixels)));
            Ok(())
        })?;
        Ok(drawn.into_inner().unwrap_or_else(PoisonError::into_inner))
    }
}

/// All those of a photo, RGBA.
#[derive(Clone, Copy)]
pub(crate) struct Pixels<'a> {
    pub size: (u32, u32),
    pub bytes: &'a [u8],
}

impl<'a> Pixels<'a> {
    fn of(picture: &'a Image) -> Self {
        Self { size: (picture.width, picture.height), bytes: &picture.pixels }
    }

    pub fn is_whole(self) -> bool {
        has_all(self.bytes, Area::whole(self.size))
    }

    fn cut(self, area: Area) -> Vec<u8> {
        cut(self.bytes, Area::whole(self.size), area)
    }

    /// `None` unless all its pixels are there and it can have it.
    fn drawable(self, retouching: &Retouching) -> Option<Drawable> {
        Drawable::new(retouching, self.size).filter(|_| self.is_whole())
    }
}

impl Photo for Pixels<'_> {
    type Error = Infallible;

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read(&self, area: Area) -> Result<Vec<Rgb>, Infallible> {
        let row = |row| {
            let start = place(self.size.0, area.left, row);
            colors(&self.bytes[start..start + area.width() as usize * 4], 4)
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

    pub fn with_spots(spots: &[RetouchSpot]) -> Retouching {
        Retouching { spots: spots.to_vec(), eyes: Vec::new() }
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
        retouch(&mut picture, &with_spots(&spots));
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
    fn a_red_pupil_gets_dark_after_the_spots_and_nothing_beside_it_changes() {
        let mut picture = wall((400, 200), &[]);
        let at = |x: usize, y: usize| (y * 400 + x) * 4;
        for (x, y) in (190..210).flat_map(|x| (90..110).map(move |y| (x, y))) {
            picture.pixels[at(x, y)..][..3].copy_from_slice(&[200, 40, 50]);
        }
        let file = picture.clone();
        let eyes = vec![RedEye { at: [0.5, 0.25], radius: 0.05, least: 1.5 }];
        // It shows a part of the pupil elsewhere, where no eye is.
        let copy = RetouchSpot { copies: true, ..spot([0.25, 0.25], 0.01, [0.25, 0.0]) };
        let retouching = Retouching { spots: vec![copy], eyes };
        retouch(&mut picture, &retouching);
        assert_eq!(picture.pixels[at(100, 100)..][..4], [200, 40, 50, 255]);
        let [red, green, blue] = [0, 1, 2].map(|channel| picture.pixels[at(200, 100) + channel]);
        assert!(red < 40 && green < 40 && blue < 40, "{red} {green} {blue}");
        for place in [at(185, 100), at(215, 100), at(200, 85)] {
            assert_eq!(picture.pixels[place..][..4], file.pixels[place..][..4]);
        }
        retouch_again(&file, &mut picture, &retouching, &Retouching::default());
        assert!(picture == file, "to the last byte");
    }

    #[test]
    fn spots_that_change_look_as_if_all_were_drawn_anew() {
        let file = wall((400, 200), &[[100, 60], [130, 60], [300, 100], [399, 199]]);
        let one = spot([0.25, 0.15], 0.03, [0.1, 0.1]);
        let beside = spot([0.325, 0.15], 0.03, [0.1, 0.1]);
        let far = spot([0.75, 0.25], 0.03, [-0.1, -0.1]);
        let moved = spot([0.75, 0.25], 0.03, [0.1, 0.1]);
        let low = spot([0.25, 0.8], 0.03, [0.1, -0.1]);
        let eye = |across: f64, radius: f64| RedEye { at: [across, 0.15], radius, least: 1.1 };
        let states = [
            with_spots(&[]),
            with_spots(&[one.clone(), far.clone()]),
            // One eye in a spot and one that overlaps it.
            Retouching { spots: vec![one, beside.clone(), moved], eyes: vec![eye(0.26, 0.02), eye(0.29, 0.03)] },
            Retouching { spots: vec![beside.clone(), far.clone()], eyes: vec![eye(0.29, 0.03)] },
            Retouching { spots: vec![beside, far], eyes: vec![eye(0.29, 0.02), eye(0.6, 0.02)] },
            with_spots(&[low]),
        ];
        for before in &states {
            for after in &states {
                let [mut again, mut anew] = [file.clone(), file.clone()];
                retouch(&mut again, before);
                retouch_again(&file, &mut again, before, after);
                retouch(&mut anew, after);
                assert!(again == anew, "{before:?} {after:?}");
            }
        }
    }

    #[test]
    fn a_picture_that_cannot_have_the_spots_stays_as_it_is() {
        let picture = wall((400, 200), &[[100, 60]]);
        let low = spot([0.25, 0.8], 0.03, [0.1, -0.1]);
        let mut same = picture.clone();
        retouch(&mut same, &with_spots(&[low]));
        retouch(&mut same, &with_spots(&[]));
        let outside = RedEye { at: [0.25, 0.7], radius: 0.02, least: 1.1 };
        retouch(&mut same, &Retouching { eyes: vec![outside], ..Retouching::default() });
        assert_eq!(same, picture);
        let mut broken = Image { height: 300, ..picture };
        let before = broken.clone();
        retouch(&mut broken, &with_spots(&[spot([0.25, 0.15], 0.03, [0.1, 0.1])]));
        assert_eq!(broken, before);
    }
}
