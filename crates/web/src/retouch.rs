//! Drawing the spots of photos. `apps/web/src/lib/retouch` calls it.
//!
//! Spots come as numbers of 64 bits, one after the other: how many they are, then of each its radius, 1 if it copies,
//! how many pieces it has, and of each piece the way to its patch, how many points it has, and these.

use std::ptr;
use std::sync::Mutex;

use elea_retouch::{Area, Parts, Piece, Place, Spot, are_valid, colors, heal, needed, rgba};

use crate::{held, taken};

static PARTS: Mutex<Option<Parts>> = Mutex::new(None);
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
        let spots = spots(&numbers, elea_retouch::Photo::size(parts))?;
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

/// The spots of a photo of this size; none when they may not be its.
fn spots(bytes: &[u8], size: (u32, u32)) -> Option<Vec<Spot>> {
    let mut numbers = bytes.as_chunks().0.iter().map(|number| f64::from_le_bytes(*number));
    let spots = list(&mut numbers, |numbers| {
        let (radius, copies) = (numbers.next()?, numbers.next()? != 0.0);
        let pieces = list(numbers, |numbers| {
            let from = place(numbers)?;
            Some(Piece { from, points: list(numbers, place)? })
        });
        Some(Spot { radius, copies, pieces: pieces? })
    })?;
    are_valid(&spots, size).then_some(spots)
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
