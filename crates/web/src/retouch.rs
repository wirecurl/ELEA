//! Drawing the spots of photos and finding what they are to show. `apps/web/src/lib/retouch` calls it.
//!
//! Spots come as numbers of 64 bits, one after the other: how many they are, then of each its radius, 1 if it copies,
//! how many pieces it has, and of each piece the way to its patch, how many points it has, and these. Eyes come as how
//! many they are, then of each its place, its radius and its least glow.

use std::ptr;
use std::sync::Mutex;

use elea_retouch::{
    Area, Eye, EyeFound, EyeSearch, Finder, Parts, Photo, Picture, Piece, Place, Spot, are_valid, are_valid_eyes,
    colors, heal, needed, rgba, to_redraw,
};

use crate::{held, taken};

static PARTS: Mutex<Option<Parts>> = Mutex::new(None);
static FINDER: Mutex<Option<Finder>> = Mutex::new(None);
static ANSWER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Begins with a photo of this size, of which nothing is there yet.
#[unsafe(no_mangle)]
pub extern "C" fn begin(width: u32, height: u32) {
    *held(&PARTS) = Some(Parts::new((width, height)));
}

/// Takes the RGBA pixels of an area of the photo. Whether they are one.
#[unsafe(no_mangle)]
pub extern "C" fn part(left: u32, top: u32, right: u32, bottom: u32) -> bool {
    let pixels = colors(&taken(), 4);
    held(&PARTS).as_mut().is_some_and(|parts| parts.add(Area { left, top, right, bottom }, pixels))
}

/// How many bytes the last answer has.
#[unsafe(no_mangle)]
pub extern "C" fn length() -> usize {
    held(&ANSWER).len()
}

/// The areas of a photo of this size that drawing what is within one takes, each as four numbers of 32 bits; null when
/// these are no spots of it.
#[unsafe(no_mangle)]
pub extern "C" fn areas(width: u32, height: u32, left: u32, top: u32, right: u32, bottom: u32) -> *const u8 {
    let size = (width, height);
    answer(spots(&taken(), size).map(|spots| {
        let areas = needed(&spots, size, Area { left, top, right, bottom });
        areas.into_iter().flat_map(bytes).collect()
    }))
}

/// Draws the spots within an area of the photo: what they change, each part as its area and its RGBA pixels; null when
/// these are no spots of it or something of the photo is missing.
#[unsafe(no_mangle)]
pub extern "C" fn draw(left: u32, top: u32, right: u32, bottom: u32) -> *const u8 {
    let numbers = taken();
    let parts = held(&PARTS);
    let drawn = parts.as_ref().and_then(|parts| {
        let spots = spots(&numbers, parts.size())?;
        let drawn = Mutex::new(Vec::new());
        let lay = |area, pixels: &[_]| {
            let mut drawn = held(&drawn);
            drawn.extend(bytes(area));
            drawn.extend(rgba(pixels));
            Ok(())
        };
        heal(parts, &spots, Area { left, top, right, bottom }, 1, lay).ok()?;
        drawn.into_inner().ok()
    });
    answer(drawn)
}

/// The areas of a photo of this size that look different with other spots, as [`areas`] tells some. First come the spots
/// it had and then those it has. Null when either are no spots of it.
#[unsafe(no_mangle)]
pub extern "C" fn changes(width: u32, height: u32) -> *const u8 {
    let bytes = taken();
    let mut numbers = numbers(&bytes);
    let mut spots = || list(&mut numbers, spot).filter(|spots| are_valid(spots, (width, height)));
    let areas = spots().zip(spots()).map(|(before, after)| to_redraw(&before, &after, (width, height)));
    answer(areas.map(|areas| areas.into_iter().flat_map(self::bytes).collect()))
}

/// Takes the RGBA pixels of a small copy of a photo, in which [`find`] is to look. Whether they are one.
#[unsafe(no_mangle)]
pub extern "C" fn look(width: u32, height: u32, full_width: u32, full_height: u32) -> bool {
    let picture = Picture::of_bytes((width, height), 4, &taken());
    let finder = picture.map(|picture| Finder::new(&picture, (full_width, full_height)));
    let is_one = finder.is_some();
    *held(&FINDER) = finder;
    is_one
}

/// The patches for a stroke of this radius, whose points come before the other spots: how badly they fit and the pieces,
/// as numbers in the same order as in spots. Null when there is no room for any.
#[unsafe(no_mangle)]
pub extern "C" fn find(radius: f64) -> *const u8 {
    let bytes = taken();
    let mut numbers = numbers(&bytes);
    let found = held(&FINDER).as_ref().and_then(|finder| {
        let (points, others) = (list(&mut numbers, place)?, list(&mut numbers, spot)?);
        let found = finder.find(&points, radius, &others)?;
        let pieces = found.pieces.iter().flat_map(|Piece { points, from }| {
            #[expect(clippy::cast_precision_loss, reason = "a few thousand")]
            let count = points.len() as f64;
            from.iter().copied().chain([count]).chain(points.iter().flatten().copied()).collect::<Vec<_>>()
        });
        #[expect(clippy::cast_precision_loss, reason = "a dozen")]
        let count = found.pieces.len() as f64;
        Some([found.misfit, count].into_iter().chain(pieces).flat_map(f64::to_le_bytes).collect())
    });
    answer(found)
}

/// How badly the patches of the first spot fit beside the others, less than zero when one shows what they or it hides.
#[unsafe(no_mangle)]
pub extern "C" fn misfit() -> f64 {
    let bytes = taken();
    let spots = list(&mut numbers(&bytes), spot);
    let misfit = held(&FINDER).as_ref().zip(spots.as_deref()).and_then(|(finder, spots)| {
        let (spot, others) = spots.split_first()?;
        finder.misfit(spot, others)
    });
    misfit.unwrap_or(-1.0)
}

/// The area of a picture of this size that [`eye`] has to be given to look for one there, as [`areas`] tells some.
/// `unsure` is the longer side of the preview when the picture is the file, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn around(width: u32, height: u32, x: f64, y: f64, reach: f64, unsure: u32) -> *const u8 {
    answer(Some(bytes(eye_search([x, y], reach, unsure).area((width, height))).collect()))
}

/// The red eye closest to a place in the picture: 1 if that is sure, and if there is one its numbers in the same order as
/// in eyes; null when something of the picture is missing.
#[unsafe(no_mangle)]
pub extern "C" fn eye(x: f64, y: f64, reach: f64, unsure: u32) -> *const u8 {
    let found = held(&PARTS).as_ref().and_then(|parts| eye_search([x, y], reach, unsure).run(parts).ok());
    let told = |Eye { at: [x, y], radius, least }: Eye| [x, y, radius, least];
    answer(found.map(|EyeFound { eye, is_sure }| {
        let numbers = [f64::from(u8::from(is_sure))].into_iter().chain(eye.map(told).into_iter().flatten());
        numbers.flat_map(f64::to_le_bytes).collect()
    }))
}

/// Darkens red eyes in an area of the photo: its RGBA pixels; null when these are no eyes of it or something is missing.
#[unsafe(no_mangle)]
pub extern "C" fn darken(left: u32, top: u32, right: u32, bottom: u32) -> *const u8 {
    let bytes = taken();
    let area = Area { left, top, right, bottom };
    let parts = held(&PARTS);
    let drawn = parts.as_ref().and_then(|parts| {
        let eyes = list(&mut numbers(&bytes), red_eye).filter(|eyes| are_valid_eyes(eyes, parts.size()))?;
        let mut pixels = parts.read(area).ok()?;
        elea_retouch::darken(&eyes, parts.size(), area, &mut pixels);
        Some(rgba(&pixels))
    });
    answer(drawn)
}

fn eye_search(at: Place, reach: f64, unsure: u32) -> EyeSearch {
    EyeSearch { unsure: (unsure > 0).then_some(unsure), ..EyeSearch::new(at, reach) }
}

fn answer(bytes: Option<Vec<u8>>) -> *const u8 {
    bytes.map_or(ptr::null(), |bytes| {
        let mut answer = held(&ANSWER);
        *answer = bytes;
        answer.as_ptr()
    })
}

fn bytes(Area { left, top, right, bottom }: Area) -> impl Iterator<Item = u8> {
    [left, top, right, bottom].into_iter().flat_map(u32::to_le_bytes)
}

fn numbers(bytes: &[u8]) -> impl Iterator<Item = f64> {
    bytes.as_chunks().0.iter().map(|number| f64::from_le_bytes(*number))
}

/// The spots of a photo of this size; none when they may not be its.
fn spots(bytes: &[u8], size: (u32, u32)) -> Option<Vec<Spot>> {
    list(&mut numbers(bytes), spot).filter(|spots| are_valid(spots, size))
}

fn red_eye(numbers: &mut impl Iterator<Item = f64>) -> Option<Eye> {
    Some(Eye { at: place(numbers)?, radius: numbers.next()?, least: numbers.next()? })
}

fn spot(numbers: &mut impl Iterator<Item = f64>) -> Option<Spot> {
    let (radius, copies) = (numbers.next()?, numbers.next()? != 0.0);
    let pieces = list(numbers, |numbers| {
        let from = place(numbers)?;
        Some(Piece { from, points: list(numbers, place)? })
    })?;
    Some(Spot { radius, copies, pieces })
}

/// As many as the next number says.
fn list<N: Iterator<Item = f64>, T>(numbers: &mut N, one: impl Fn(&mut N) -> Option<T>) -> Option<Vec<T>> {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small number, or it ends too early")]
    let count = numbers.next()? as u32;
    (0..count).map(|_| one(numbers)).collect()
}

fn place(numbers: &mut impl Iterator<Item = f64>) -> Option<Place> {
    Some([numbers.next()?, numbers.next()?])
}
