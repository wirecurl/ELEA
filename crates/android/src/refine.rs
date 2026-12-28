//! Noise reduction and sharpening of a part of a photo.

use std::sync::{Mutex, PoisonError};

use elea_color::shared;
use elea_detail::{Amounts, Detail};
use elea_protocol::Adjustments;
use elea_retouch::Area;
use jni::objects::{JByteArray, JIntArray, JString};
use jni::sys::{jdouble, jint, jlong};

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::retouch::{area, numbers};
use crate::{Error, Rows};

/// The most pixels across and down that a core draws at a time, for which it holds some 16 MB.
const TILE: u32 = 384;

static REFININGS: Held<Detail> = Held::new();

/// What of a photo of this size it takes to draw a part of it.
fn needed(detail: &Detail, part: Area, (width, height): (u32, u32)) -> Result<Area, Error> {
    let side = |from: u32, to: u32, side: u32| {
        let needed = detail.needed(from as usize..to as usize, side as usize);
        let place = |place| u32::try_from(place).map_err(|_| Error::Rows);
        Ok::<_, Error>((place(needed.start)?, place(needed.end)?))
    };
    if part.right > width || part.bottom > height {
        return Err(Error::Rows);
    }
    let ((left, right), (top, bottom)) = (side(part.left, part.right, width)?, side(part.top, part.bottom, height)?);
    Ok(Area { left, top, right, bottom })
}

/// A side in as few pieces of about the same length as [`TILE`] allows.
fn pieces(from: u32, to: u32) -> impl Iterator<Item = (u32, u32)> + Clone {
    let length = (to - from).div_ceil((to - from).div_ceil(TILE));
    (from..to).step_by(length as usize).map(move |start| (start, (start + length).min(to)))
}

/// The pixels in RGBA of the part `inner` of those that lie at `outer`.
fn cut(pixels: &[u8], outer: Area, inner: Area) -> impl Iterator<Item = &[u8]> {
    let stride = outer.width() as usize * 4;
    let from = (inner.left - outer.left) as usize * 4;
    let lines = pixels.chunks_exact(stride).skip((inner.top - outer.top) as usize).take(inner.height() as usize);
    lines.map(move |line| &line[from..from + inner.width() as usize * 4])
}

/// Draws `part` of a photo of which `pixels` has what is `told`, both in RGBA.
fn draw(detail: &Detail, pixels: &[u8], told: Area, part: Area, size: (u32, u32)) -> Result<Vec<u8>, Error> {
    let across = pieces(part.left, part.right);
    let tiles = pieces(part.top, part.bottom)
        .flat_map(|(top, bottom)| across.clone().map(move |(left, right)| Area { left, top, right, bottom }));
    let tiles: Vec<_> = tiles.map(|tile| Ok((tile, needed(detail, tile, size)?))).collect::<Result<_, Error>>()?;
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
    Ok(drawn.into_inner().unwrap_or_else(PoisonError::into_inner))
}

exported! { "elea.engine.Native"
    /// Begins to take noise out of a picture and to sharpen it as `adjustments` say. It is `scale` times as large as its
    /// file. 0 when they leave it as it is.
    fn refining<'local>(env, adjustments: JString<'local>, scale: jdouble) -> jlong {
        let adjustments: Adjustments = serde_json::from_str(&text(env, &adjustments)?).unwrap_or_default();
        Ok(Detail::new(&Amounts::from(&adjustments), scale).map_or(0, |detail| REFININGS.keep(detail)))
    }

    /// The area of a picture of this size that it has to be told to draw a part of it, four numbers.
    fn refining_needs<'local>(
        env,
        refining: jlong,
        width: jint,
        height: jint,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> JIntArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let needed = needed(&*REFININGS.get(refining)?, area([left, top, right, bottom])?, size)?;
        numbers(env, std::iter::once(needed))
    }

    /// Draws a part of a picture of this size from the pixels of what it needs.
    fn refine<'local>(
        env,
        refining: jlong,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> JByteArray<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let (detail, part) = (REFININGS.get(refining)?, area([left, top, right, bottom])?);
        let told = needed(&detail, part, size)?;
        let signed = |number: u32| jint::try_from(number).map_err(|_| Error::Rows);
        let rows = signed(told.height())?;
        let bytes = Rows::new(0..rows, signed(told.width())?, rows)?.read(env, &pixels)?;
        Ok(env.byte_array_from_slice(&draw(&detail, &bytes, told, part, size)?)?)
    }

    fn close_refining<'local>(_env, refining: jlong) -> () {
        REFININGS.close(refining);
        Ok(())
    }
}
