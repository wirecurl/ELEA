//! Drawing the spots of a photo of which the app has a part at hand and can read the rest.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::available_parallelism;

use elea_protocol::RetouchSpot;
use elea_retouch::{Area, Parts, Rgb, Spot, are_valid, colors, heal, needed, rgba, to_redraw};
use jni::Env;
use jni::objects::{JByteArray, JIntArray, JString};
use jni::sys::{jint, jlong};

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::{Error, Rows};

/// More cores do not make it quicker.
const THREADS: usize = 8;

/// Spots that are to be drawn within some areas of a photo.
struct Retouching {
    spots: Vec<Spot>,
    size: (u32, u32),
    within: Vec<Area>,
    parts: Mutex<Parts>,
    drawn: Mutex<Vec<(Area, Vec<Rgb>)>>,
}

static RETOUCHINGS: Held<Retouching> = Held::new();

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change is complete by itself.
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read(env: &Env, spots: &JString) -> Result<Vec<Spot>, Error> {
    let spots: Vec<RetouchSpot> = serde_json::from_str(&text(env, spots)?).map_err(|_| Error::Edit)?;
    Ok(spots.iter().map(Spot::from).collect())
}

pub(crate) fn area([left, top, right, bottom]: [jint; 4]) -> Result<Area, Error> {
    let side = |number| u32::try_from(number).map_err(|_| Error::Rows);
    let area = Area { left: side(left)?, top: side(top)?, right: side(right)?, bottom: side(bottom)? };
    if area.is_empty() { Err(Error::Rows) } else { Ok(area) }
}

/// Four numbers for each of them.
pub(crate) fn numbers<'local>(
    env: &mut Env<'local>,
    areas: impl Iterator<Item = Area>,
) -> Result<JIntArray<'local>, Error> {
    let numbers = areas.flat_map(|Area { left, top, right, bottom }| [left, top, right, bottom]);
    let numbers: Vec<jint> =
        numbers.map(|number| jint::try_from(number).map_err(|_| Error::Rows)).collect::<Result<_, _>>()?;
    let array = env.new_int_array(numbers.len())?;
    array.set_region(env, 0, &numbers)?;
    Ok(array)
}

exported! { "elea.engine.Native"
    /// Begins to draw spots within an area of a photo of this size, or what of that is not as with the spots `before`
    /// unless that is null; 0 when they cannot be its.
    fn retouching<'local>(
        env,
        spots: JString<'local>,
        before: JString<'local>,
        width: jint,
        height: jint,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> jlong {
        let size = Rows::new(0..height, width, height)?.full;
        let whole = area([left, top, right, bottom])?;
        let spots = read(env, &spots)?;
        let before = if before.is_null() { None } else { Some(read(env, &before)?) };
        if !are_valid(&spots, size) || before.as_ref().is_some_and(|before| !are_valid(before, size)) {
            return Ok(0);
        }
        let within = match before {
            Some(before) => to_redraw(&before, &spots, size).into_iter().map(|area| area.within(whole)).collect(),
            None => vec![whole],
        };
        let within = within.into_iter().filter(|area: &Area| !area.is_empty()).collect();
        let parts = Mutex::new(Parts::new(size));
        Ok(RETOUCHINGS.keep(Retouching { spots, size, within, parts, drawn: Mutex::default() }))
    }

    /// The areas of the photo it has to be told the pixels of, four numbers each.
    fn retouching_needs<'local>(env, retouching: jlong) -> JIntArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let Retouching { spots, size, within, .. } = &*retouching;
        numbers(env, within.iter().flat_map(|area| needed(spots, *size, *area)))
    }

    /// The areas in which all of them are drawn, four numbers each.
    fn retouching_areas<'local>(env, retouching: jlong) -> JIntArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        numbers(env, retouching.within.iter().copied())
    }

    /// Tells it the pixels of one of them.
    fn tell_retouching<'local>(
        env,
        retouching: jlong,
        pixels: JByteArray<'local>,
        left: jint,
        top: jint,
        right: jint,
        bottom: jint,
    ) -> () {
        let area = area([left, top, right, bottom])?;
        let bytes = Rows::new(0..bottom - top, right - left, bottom - top)?.read(env, &pixels)?;
        let is_part = held(&RETOUCHINGS.get(retouching)?.parts).add(area, colors(&bytes, 4));
        if is_part { Ok(()) } else { Err(Error::Rows) }
    }

    /// Draws them. The areas that changed, four numbers each.
    fn retouch<'local>(env, retouching: jlong) -> JIntArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let Retouching { spots, within, parts, drawn, .. } = &*retouching;
        let threads = available_parallelism().map_or(1, usize::from).min(THREADS);
        let lay = |area: Area, pixels: &[Rgb]| {
            held(drawn).push((area, pixels.to_vec()));
            Ok(())
        };
        for area in within {
            heal(&*held(parts), spots, *area, threads, lay).map_err(|_| Error::Rows)?;
        }
        numbers(env, held(drawn).iter().map(|(area, _)| *area))
    }

    /// The pixels of one of the areas that changed.
    fn retouched<'local>(env, retouching: jlong, index: jint) -> JByteArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let drawn = held(&retouching.drawn);
        let (_, pixels) = usize::try_from(index).ok().and_then(|index| drawn.get(index)).ok_or(Error::Rows)?;
        Ok(env.byte_array_from_slice(&rgba(pixels))?)
    }

    fn close_retouching<'local>(_env, retouching: jlong) -> () {
        RETOUCHINGS.close(retouching);
        Ok(())
    }
}
