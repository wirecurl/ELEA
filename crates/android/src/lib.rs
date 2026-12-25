//! What the Android app has Rust compute, so that it finds the numbers of the server and the desktop app. Kotlin calls it
//! through `elea.engine.Native`.
//!
//! Pixels are RGBA with 8 bits each and come as some rows of a photo, for an app gets little memory for arrays.

mod colour;
mod export;
mod held;
mod history;
mod looks;

use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use elea_color::{Cube, LightMap, Lut, Maps, Space, Survey, built_in_look_keys};
use elea_editing::{FittingProblem, draw};
use elea_protocol::Adjustments;
use half::f16;
use jni::Env;
use jni::objects::{JByteArray, JString};
use jni::sys::{jboolean, jint, jlong};

use export::exported;
use held::Held;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Java(#[from] jni::errors::Error),
    #[error("no such rows of a photo")]
    Rows,
    #[error("no such setting")]
    Setting,
    #[error("no such look")]
    Look,
    #[error("no such edit")]
    Edit,
    #[error("no such history")]
    History,
    #[error("it was closed")]
    Closed,
}

/// Where a photo is how bright, for evening out its light.
struct Light {
    survey: Mutex<Option<Survey>>,
    map: OnceLock<LightMap>,
}

/// Light and colour, ready to be drawn with.
struct Development {
    adjustments: Adjustments,
    space: Space,
    lut: Lut,
    light: Option<Arc<Light>>,
}

/// That of an imported look, under its SHA-256.
struct Table {
    name: String,
    cube: Arc<Cube>,
}

static LIGHTS: Held<Light> = Held::new();
static TABLES: Held<Table> = Held::new();
static DEVELOPMENTS: Held<Development> = Held::new();

impl Light {
    /// The first call ends the survey.
    fn map(&self) -> Result<&LightMap, Error> {
        if let Some(survey) = self.survey.lock().unwrap_or_else(PoisonError::into_inner).take() {
            return Ok(self.map.get_or_init(|| survey.map()));
        }
        self.map.get().ok_or(Error::Closed)
    }
}

/// The table under a SHA-256, if that is what is `held`.
fn table_named(name: &str, held: jlong) -> Result<Arc<Cube>, FittingProblem> {
    let table = TABLES.get(held).ok().filter(|table| table.name == name).ok_or(FittingProblem::Offline)?;
    Ok(Arc::clone(&table.cube))
}

/// The table the look of `adjustments` needs, if it needs one.
fn table_for(adjustments: &Adjustments, held: jlong) -> Result<Option<Arc<Cube>>, FittingProblem> {
    let name = adjustments.look.as_ref().and_then(|look| look.lut.as_ref());
    name.map(|name| table_named(name, held)).transpose()
}

/// Rows of a photo that Kotlin has the pixels of.
struct Rows {
    first: usize,
    full: (u32, u32),
    bytes: usize,
}

impl Rows {
    fn new(rows: Range<jint>, width: jint, height: jint) -> Result<Self, Error> {
        let positive = |number: jint| u32::try_from(number).ok().filter(|number| *number > 0).ok_or(Error::Rows);
        let full = (positive(width)?, positive(height)?);
        if rows.start < 0 || rows.end > height {
            return Err(Error::Rows);
        }
        let count = positive(rows.end.saturating_sub(rows.start))?;
        let bytes = (full.0 as usize).checked_mul(count as usize * 4).ok_or(Error::Rows)?;
        Ok(Self { first: usize::try_from(rows.start).map_err(|_| Error::Rows)?, full, bytes })
    }

    /// The array may be longer.
    fn read(&self, env: &mut Env, pixels: &JByteArray) -> Result<Vec<u8>, Error> {
        if pixels.len(env)? < self.bytes {
            return Err(Error::Rows);
        }
        let mut bytes = vec![0_u8; self.bytes];
        pixels.get_region(env, 0, bytemuck::cast_slice_mut(&mut bytes))?;
        Ok(bytes)
    }
}

/// Texels as four halves each, in rows of `width` that are filled up to the end of the last.
fn texture(texels: impl Iterator<Item = [f32; 3]>, width: usize) -> Vec<u8> {
    let mut halves: Vec<f16> = texels.flat_map(|[r, g, b]| [r, g, b, 1.0]).map(f16::from_f32).collect();
    halves.resize(halves.len().next_multiple_of(width * 4), f16::ONE);
    halves.into_iter().flat_map(f16::to_ne_bytes).collect()
}

const fn space(is_display_p3: jboolean) -> Space {
    if is_display_p3 { Space::DisplayP3 } else { Space::Srgb }
}

exported! { "elea.engine.Native"
    /// Begins to look at a photo of this size.
    fn light<'local>(_env, width: jint, height: jint, is_display_p3: jboolean) -> jlong {
        let Rows { full, .. } = Rows::new(0..height, width, height)?;
        let survey = Mutex::new(Some(Survey::new(full, space(is_display_p3))));
        Ok(LIGHTS.keep(Light { survey, map: OnceLock::new() }))
    }

    /// Its next rows, from the first to the last.
    fn survey<'local>(
        env,
        light: jlong,
        pixels: JByteArray<'local>,
        row: jint,
        rows: jint,
        width: jint,
        height: jint,
    ) -> () {
        let bytes = Rows::new(row..row.saturating_add(rows), width, height)?.read(env, &pixels)?;
        let light = LIGHTS.get(light)?;
        let mut survey = light.survey.lock().unwrap_or_else(PoisonError::into_inner);
        draw::survey(survey.as_mut().ok_or(Error::Closed)?, &bytes);
        Ok(())
    }

    /// How many cells the map of a photo has across, once it is known whole.
    fn map_width<'local>(_env, light: jlong) -> jint {
        jint::try_from(LIGHTS.get(light)?.map()?.size().0).map_err(|_| Error::Rows)
    }

    /// The map as a texture.
    fn map<'local>(env, light: jlong) -> JByteArray<'local> {
        let light = LIGHTS.get(light)?;
        let map = light.map()?;
        Ok(env.byte_array_from_slice(&texture(map.cells().iter().copied(), map.size().0))?)
    }

    fn close_light<'local>(_env, light: jlong) -> () {
        LIGHTS.close(light);
        Ok(())
    }

    /// Whether light is evened out, for which a photo has to be looked at first.
    fn evens<'local>(env, adjustments: JString<'local>) -> jboolean {
        let adjustments: Option<Adjustments> = serde_json::from_str(&adjustments.try_to_string(env)?).ok();
        Ok(adjustments.is_some_and(|adjustments| adjustments.even_light != 0.0))
    }

    /// Whether this version knows their look, and with an imported one can draw it once it has the table.
    fn knows<'local>(env, adjustments: JString<'local>) -> jboolean {
        let adjustments: Option<Adjustments> = serde_json::from_str(&adjustments.try_to_string(env)?).ok();
        Ok(adjustments.is_some_and(|adjustments| {
            adjustments.look.is_none_or(|look| look.lut.is_some() || built_in_look_keys().contains(&look.name))
        }))
    }

    /// Keeps the table of an imported look; 0 when these are not the bytes of one.
    fn look_table<'local>(env, name: JString<'local>, bytes: JByteArray<'local>) -> jlong {
        let name = name.try_to_string(env)?;
        let cube = Cube::from_bytes(&env.convert_byte_array(&bytes)?);
        Ok(cube.map_or(0, |cube| TABLES.keep(Table { name, cube: Arc::new(cube) })))
    }

    fn close_look_table<'local>(_env, table: jlong) -> () {
        TABLES.close(table);
        Ok(())
    }

    /// The SHA-256 of the table the look in these needs; null when it needs none.
    fn table_name<'local>(env, adjustments: JString<'local>) -> JString<'local> {
        let adjustments: Option<Adjustments> = serde_json::from_str(&adjustments.try_to_string(env)?).ok();
        match adjustments.and_then(|adjustments| adjustments.look?.lut) {
            Some(name) => Ok(env.new_string(name)?),
            None => Ok(JString::null()),
        }
    }

    /// 0 with a look or a form of settings this version does not know, and without the `table` the look needs. `light`
    /// is 0 without a survey, which leaves the light as uneven as it is.
    fn development<'local>(
        env,
        adjustments: JString<'local>,
        is_display_p3: jboolean,
        size: jint,
        light: jlong,
        table: jlong,
    ) -> jlong {
        let Ok(adjustments) = serde_json::from_str(&adjustments.try_to_string(env)?) else { return Ok(0) };
        let Ok(table) = table_for(&adjustments, table) else { return Ok(0) };
        let size = usize::try_from(size).ok().filter(|size| (2..=Lut::SIZE).contains(size)).ok_or(Error::Rows)?;
        let space = space(is_display_p3);
        let light = if light == 0 { None } else { Some(LIGHTS.get(light)?) };
        let Some(lut) = draw::lut(&adjustments, table, space, size) else { return Ok(0) };
        Ok(DEVELOPMENTS.keep(Development { adjustments, space, lut, light }))
    }

    /// Changes rows of the photo in place.
    fn develop<'local>(
        env,
        development: jlong,
        pixels: JByteArray<'local>,
        row: jint,
        rows: jint,
        width: jint,
        height: jint,
    ) -> () {
        let rows = Rows::new(row..row.saturating_add(rows), width, height)?;
        let mut bytes = rows.read(env, &pixels)?;
        let development = DEVELOPMENTS.get(development)?;
        let Development { adjustments, space, lut, light } = &*development;
        let map = match light {
            Some(light) if adjustments.even_light != 0.0 => Some(light.map()?),
            _ => None,
        };
        let maps = Maps { light: map, detail: None };
        draw::develop_rows(&mut bytes, rows.first, rows.full, adjustments, *space, lut, maps);
        pixels.set_region(env, 0, bytemuck::cast_slice(&bytes))?;
        Ok(())
    }

    /// The table as a texture: the places along a side, then the colours.
    fn table<'local>(env, development: jlong, width: jint) -> JByteArray<'local> {
        let width = usize::try_from(width).ok().filter(|width| *width > 0).ok_or(Error::Rows)?;
        let development = DEVELOPMENTS.get(development)?;
        #[expect(clippy::cast_possible_truncation, reason = "halves are less exact still")]
        let shaper = development.lut.shaper().iter().map(|place| [*place as f32; 3]);
        Ok(env.byte_array_from_slice(&texture(shaper.chain(development.lut.values().iter().copied()), width))?)
    }

    fn close_development<'local>(_env, development: jlong) -> () {
        DEVELOPMENTS.close(development);
        Ok(())
    }
}

#[cfg(debug_assertions)]
exported! { "elea.engine.Panics"
    /// For the test of what Kotlin gets then.
    ///
    /// # Panics
    /// Always.
    fn panic<'local>(_env) -> () {
        panic!("on purpose")
    }
}
