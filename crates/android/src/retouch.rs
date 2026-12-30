//! Drawing the spots and eyes of a photo of which the app has a part at hand and can read the rest.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::available_parallelism;

use elea_protocol::{RedEye, RetouchSpot};
use elea_retouch::{
    Area, Eye, Parts, Photo, Rgb, Spot, are_valid, are_valid_eyes, colors, darken, heal, needed, rgba, to_redraw,
};
use jni::Env;
use jni::objects::{JByteArray, JIntArray, JString};
use jni::sys::{jint, jlong};
use serde::{Deserialize, Serialize};

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::{Error, Rows};

/// More cores do not make it quicker.
const THREADS: usize = 8;

/// What is done to a photo before all else, as Kotlin has it.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Retouch {
    #[serde(default)]
    pub spots: Vec<RetouchSpot>,
    #[serde(default)]
    pub eyes: Vec<RedEye>,
}

impl From<Retouch> for elea_editing::Retouching {
    fn from(Retouch { spots, eyes }: Retouch) -> Self {
        Self { spots, eyes }
    }
}

struct Drawable {
    spots: Vec<Spot>,
    eyes: Vec<Eye>,
}

impl Drawable {
    fn read(env: &Env, sent: &JString) -> Result<Self, Error> {
        let Retouch { spots, eyes } = serde_json::from_str(&text(env, sent)?).map_err(|_| Error::Edit)?;
        Ok(Self { spots: spots.iter().map(Spot::from).collect(), eyes: eyes.iter().map(Eye::from).collect() })
    }

    fn fits(&self, size: (u32, u32)) -> bool {
        are_valid(&self.spots, size) && are_valid_eyes(&self.eyes, size)
    }

    /// Where a photo looks different than with what was done `before`.
    fn changes(&self, before: &Self, size: (u32, u32)) -> Vec<Area> {
        let same = before.eyes.iter().zip(&self.eyes).take_while(|(before, eye)| before == eye).count();
        let eyes = before.eyes[same..].iter().chain(&self.eyes[same..]).map(|eye| eye.area(size));
        to_redraw(&before.spots, &self.spots, size).into_iter().chain(eyes).collect()
    }

    /// What of a photo has to be there to draw this within an area.
    fn needs(&self, size: (u32, u32), within: Area) -> Vec<Area> {
        let eyes = self.eyes.iter().map(|eye| eye.area(size).within(within)).filter(|area| !area.is_empty());
        needed(&self.spots, size, within).into_iter().chain(eyes).collect()
    }

    /// What this makes of an area, later ones over earlier ones.
    fn draw(&self, photo: &Parts, within: Area) -> Result<Vec<Drawn>, Error> {
        let healed = Mutex::new(Vec::new());
        let threads = available_parallelism().map_or(1, usize::from).min(THREADS);
        let lay = |area: Area, pixels: &[Rgb]| {
            held(&healed).push((area, rgba(pixels)));
            Ok(())
        };
        heal(photo, &self.spots, within, threads, lay).map_err(|_| Error::Rows)?;
        let mut drawn = healed.into_inner().unwrap_or_else(PoisonError::into_inner);
        for eye in &self.eyes {
            let area = eye.area(photo.size()).within(within);
            if !area.is_empty() {
                let mut pixels = colors(&shown(photo, &drawn, area)?, 4);
                darken(std::slice::from_ref(eye), photo.size(), area, &mut pixels);
                drawn.push((area, rgba(&pixels)));
            }
        }
        Ok(drawn)
    }
}

/// An area and its pixels, RGBA.
type Drawn = (Area, Vec<u8>);

/// The pixels of an area of the photo with what was `drawn` over it.
fn shown(photo: &Parts, drawn: &[Drawn], area: Area) -> Result<Vec<u8>, Error> {
    let mut pixels = rgba(&photo.read(area).map_err(|_| Error::Rows)?);
    let start =
        |of: Area, left: u32, row: u32| ((row - of.top) as usize * of.width() as usize + (left - of.left) as usize) * 4;
    for (there, bytes) in drawn {
        let both = there.within(area);
        if both.is_empty() {
            continue;
        }
        let length = both.width() as usize * 4;
        for row in both.top..both.bottom {
            let (from, to) = (start(*there, both.left, row), start(area, both.left, row));
            pixels[to..to + length].copy_from_slice(&bytes[from..from + length]);
        }
    }
    Ok(pixels)
}

/// What is to be drawn within some areas of a photo.
struct Retouching {
    drawable: Drawable,
    size: (u32, u32),
    within: Vec<Area>,
    parts: Mutex<Parts>,
    drawn: Mutex<Vec<Drawn>>,
}

static RETOUCHINGS: Held<Retouching> = Held::new();

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change is complete by itself.
    what.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// Begins to draw a [`Retouch`] within an area of a photo of this size, or what of that is not as with the one
    /// `before` unless that is null; 0 when they cannot be its.
    fn retouching<'local>(
        env,
        retouch: JString<'local>,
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
        let drawable = Drawable::read(env, &retouch)?;
        let before = if before.is_null() { None } else { Some(Drawable::read(env, &before)?) };
        if !drawable.fits(size) || before.as_ref().is_some_and(|before| !before.fits(size)) {
            return Ok(0);
        }
        let within = match before {
            Some(before) => drawable.changes(&before, size).into_iter().map(|area| area.within(whole)).collect(),
            None => vec![whole],
        };
        let within = within.into_iter().filter(|area: &Area| !area.is_empty()).collect();
        let parts = Mutex::new(Parts::new(size));
        Ok(RETOUCHINGS.keep(Retouching { drawable, size, within, parts, drawn: Mutex::default() }))
    }

    /// The areas of the photo it has to be told the pixels of, four numbers each.
    fn retouching_needs<'local>(env, retouching: jlong) -> JIntArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let Retouching { drawable, size, within, .. } = &*retouching;
        numbers(env, within.iter().flat_map(|area| drawable.needs(*size, *area)))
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

    /// Draws them. The areas that changed, four numbers each, later ones over earlier ones.
    fn retouch<'local>(env, retouching: jlong) -> JIntArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let Retouching { drawable, within, parts, drawn, .. } = &*retouching;
        for area in within {
            let parts = drawable.draw(&held(parts), *area)?;
            held(drawn).extend(parts);
        }
        numbers(env, held(drawn).iter().map(|(area, _)| *area))
    }

    /// The pixels of one of the areas that changed.
    fn retouched<'local>(env, retouching: jlong, index: jint) -> JByteArray<'local> {
        let retouching = RETOUCHINGS.get(retouching)?;
        let drawn = held(&retouching.drawn);
        let (_, pixels) = usize::try_from(index).ok().and_then(|index| drawn.get(index)).ok_or(Error::Rows)?;
        Ok(env.byte_array_from_slice(pixels)?)
    }

    fn close_retouching<'local>(_env, retouching: jlong) -> () {
        RETOUCHINGS.close(retouching);
        Ok(())
    }
}
