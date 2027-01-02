//! Masks of a photo while they are made. Kotlin keeps them as the server has them, and asks here where they lie and what
//! becomes of them when they are dragged and painted.

use std::collections::HashMap;
use std::sync::{Arc, PoisonError, RwLock};

use elea_color::{Coverage, Lut, MaskLayer, MissingSubject, Space};
use elea_editing::masks::{self, GradientEnd, MaskGrip, MaskMap, MaskOutline, Radius, ShapePlace};
use elea_editing::stroke::{Brush, room_in};
use elea_editing::{Coverages, Lighting, Recent, draw};
use elea_protocol::{Adjustments, BrushStroke, MAX_MASKS, Mask, PhotoEdit};
use jni::Env;
use jni::objects::{JByteArray, JDoubleArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::{BRIGHTNESSES, EDGES, Error, Rows, TINTS, table_for};

/// What is worked out of the masks of one photo.
pub(crate) struct Places {
    full: (u32, u32),
    /// Of the masks without a subject.
    coverages: Coverages,
    /// Of those with one, by the name of its map.
    of_subjects: RwLock<HashMap<String, Arc<Coverages>>>,
    tables: Recent<(Adjustments, Space, usize), Lut>,
}

pub(crate) static PLACES: Held<Places> = Held::new();

impl Places {
    fn covering<T>(
        &self,
        mask: &Mask,
        find: impl FnOnce(&Coverages) -> Result<T, MissingSubject>,
    ) -> Result<T, MissingSubject> {
        let Some(subject) = mask.subject() else { return find(&self.coverages) };
        let known = self.of_subjects.read().unwrap_or_else(PoisonError::into_inner).get(&subject.map).cloned();
        find(&*known.ok_or(MissingSubject)?)
    }

    /// Those of `masks` that change something, on a photo with the light and colour `photo` in this `lighting`; `None`
    /// without the `table` the look of that needs.
    pub fn layers(
        &self,
        masks: &[Mask],
        photo: &Adjustments,
        lighting: &Lighting,
        space: Space,
        size: usize,
        table: jlong,
    ) -> Option<Vec<MaskLayer>> {
        let layer = |mask: &Mask| {
            let settings = mask.adjustments.on(photo);
            let lut = self.lut(&lighting.left(&settings), space, size, table)?;
            let layer = MaskLayer::new(mask, photo, lut, self.covering(mask, |coverages| coverages.of(mask)).ok()?);
            Some(layer.relit(lighting.relight(&settings)))
        };
        masks.iter().filter(|mask| !mask.adjustments.is_neutral()).map(layer).collect()
    }

    fn lut(&self, adjustments: &Adjustments, space: Space, size: usize, table: jlong) -> Option<Arc<Lut>> {
        let make = |adjustments: &Adjustments| {
            let cube = table_for(adjustments, table).map_err(|_| ())?;
            draw::lut(adjustments, cube, space, size).ok_or(())
        };
        // The finest are asked for once a finger has let go, and are large.
        if size == Lut::SIZE {
            return make(adjustments).ok().map(Arc::new);
        }
        self.tables.get((adjustments.clone(), space, size), |(adjustments, ..)| make(adjustments)).ok()
    }
}

/// A mask or some, which Kotlin has checked.
pub(crate) fn read<T: DeserializeOwned>(env: &Env, sent: &JString) -> Result<T, Error> {
    serde_json::from_str(&text(env, sent)?).map_err(|_| Error::Mask)
}

/// Which one of some Kotlin means.
fn place(index: jint) -> Result<usize, Error> {
    usize::try_from(index).map_err(|_| Error::Mask)
}

fn written<'local>(env: &mut Env<'local>, mask: &Mask) -> Result<JString<'local>, Error> {
    Ok(env.new_string(json!(mask).to_string())?)
}

fn numbers<'local>(env: &mut Env<'local>, points: &[[f64; 2]]) -> Result<JDoubleArray<'local>, Error> {
    let array = env.new_double_array(points.len() * 2)?;
    array.set_region(env, 0, points.as_flattened())?;
    Ok(array)
}

fn cells<'local>(env: &mut Env<'local>, coverage: &Coverage) -> Result<JByteArray<'local>, Error> {
    Ok(env.byte_array_from_slice(&coverage.cells())?)
}

exported! { "elea.engine.Native"
    /// A gradient or a circle in the middle of what an edit leaves of a photo of this size.
    fn new_mask<'local>(
        env,
        is_circle: jboolean,
        geometry: JString<'local>,
        width: jint,
        height: jint,
    ) -> JString<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let edit: PhotoEdit = read(env, &geometry)?;
        let mask = if is_circle { masks::new_circle(&edit, size) } else { masks::new_gradient(&edit, size) };
        written(env, &mask)
    }

    /// With what `elea.engine.MaskGrip` counts as `grip` at another place.
    fn dragged_mask<'local>(env, mask: JString<'local>, grip: jint, x: jdouble, y: jdouble) -> JString<'local> {
        let (mask, place) = (read(env, &mask)?, [x, y]);
        let grip = match grip {
            0 => MaskGrip::Whole,
            1 => MaskGrip::End(GradientEnd::From),
            2 => MaskGrip::End(GradientEnd::To),
            3 => MaskGrip::Side(Radius::Width),
            4 => MaskGrip::Side(Radius::Height),
            5 => MaskGrip::Edge,
            6 => MaskGrip::Turn,
            _ => return Err(Error::Mask),
        };
        let mask = masks::dragged(mask, grip, place);
        written(env, &mask)
    }

    fn turned_mask<'local>(env, mask: JString<'local>, degrees: jdouble) -> JString<'local> {
        let mask = masks::turned_by(read(env, &mask)?, degrees);
        written(env, &mask)
    }

    /// The grips of [`MaskOutline`] and then its lines.
    fn mask_outline<'local>(
        env,
        mask: JString<'local>,
        geometry: JString<'local>,
        width: jint,
        height: jint,
        reach: jdouble,
    ) -> JDoubleArray<'local> {
        let (mask, edit): (Mask, PhotoEdit) = (read(env, &mask)?, read(env, &geometry)?);
        let MaskOutline { grips, lines } =
            masks::outline(&mask, &MaskMap::of(&edit, width.into(), height.into()), reach);
        numbers(env, &[grips, lines].concat())
    }

    /// The point on the edge of a circle on the way from its middle to a place.
    fn mask_edge<'local>(env, mask: JString<'local>, x: jdouble, y: jdouble) -> JDoubleArray<'local> {
        let mask: Mask = read(env, &mask)?;
        let circle = mask.circle.ok_or(Error::Mask)?;
        numbers(env, &[masks::edge_towards(&circle, [x, y])])
    }

    /// The radius of a brush in a photo whose longer side has `long` pixels on the screen.
    fn brush_radius<'local>(_env, size: jdouble, long: jdouble) -> jdouble {
        Ok(Brush { size, ..Brush::default() }.radius_on(long))
    }

    /// How many points a further stroke of a shape of the mask at `index` may have.
    fn stroke_room<'local>(env, masks: JString<'local>, index: jint, shape: jint) -> jint {
        let masks: Vec<Mask> = read(env, &masks)?;
        let place = ShapePlace { mask: place(index)?, shape: place(shape)? };
        jint::try_from(room_in(&masks, place)).map_err(|_| Error::Mask)
    }

    /// The stroke that goes where a finger went, whose places are two numbers each; null without any.
    fn stroke_along<'local>(
        env,
        path: JDoubleArray<'local>,
        radius: jdouble,
        softness: jdouble,
        erases: jboolean,
        most: jint,
    ) -> JString<'local> {
        let mut places = vec![[0.0; 2]; path.len(env)? / 2];
        path.get_region(env, 0, places.as_flattened_mut())?;
        let brush = Brush { softness, erases, ..Brush::default() };
        match brush.stroke_along(&places, radius, usize::try_from(most).unwrap_or(0)) {
            Some(stroke) => Ok(env.new_string(json!(stroke).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// Keeps what is worked out of the masks of a photo of this size.
    fn mask_places<'local>(_env, width: jint, height: jint) -> jlong {
        let full = Rows::new(0..height, width, height)?.full;
        let coverages = Coverages::new(full, None);
        let tables = Recent::new(MAX_MASKS + 1);
        Ok(PLACES.keep(Places { full, coverages, of_subjects: RwLock::default(), tables }))
    }

    /// Lets masks be of the subject that has this `name`, whose edges are these.
    fn learn_edges<'local>(env, places: jlong, name: JString<'local>, edges: jlong) -> () {
        let places = PLACES.get(places)?;
        let coverages = Coverages::new(places.full, Some(Arc::clone(EDGES.get(edges)?.map()?)));
        let mut known = places.of_subjects.write().unwrap_or_else(PoisonError::into_inner);
        known.insert(text(env, &name)?, Arc::new(coverages));
        Ok(())
    }

    /// Frees what there is of the subject that has this `name`.
    fn forget_edges<'local>(env, places: jlong, name: JString<'local>) -> () {
        let places = PLACES.get(places)?;
        let mut known = places.of_subjects.write().unwrap_or_else(PoisonError::into_inner);
        known.remove(&text(env, &name)?);
        Ok(())
    }

    fn close_mask_places<'local>(_env, places: jlong) -> () {
        PLACES.close(places);
        Ok(())
    }

    /// How many cells there are across, which is the same for all masks.
    fn coverage_width<'local>(_env, places: jlong) -> jint {
        let empty = Mask::default();
        jint::try_from(PLACES.get(places)?.coverages.of(&empty)?.size().0).map_err(|_| Error::Rows)
    }

    /// How much of a mask is in each cell, in 255 steps, without its ranges: with nothing of the subject anywhere, and for a
    /// mask that is of that the same once more with all of it everywhere.
    fn coverage<'local>(env, places: jlong, mask: JString<'local>) -> JByteArray<'local> {
        let mask: Mask = read(env, &mask)?;
        let coverage = PLACES.get(places)?.covering(&mask, |coverages| coverages.of(&mask))?;
        let [without, with] = coverage.ends();
        let is_of_subject = mask.subject().is_some();
        Ok(env.byte_array_from_slice(&[without, if is_of_subject { with } else { &[] }].concat())?)
    }

    /// The same with its ranges, for which `brightness` and `tints` are maps or 0 while there is none, and with a `stroke`
    /// that is being drawn in one `shape` of it, or null.
    fn mask_area<'local>(
        env,
        places: jlong,
        mask: JString<'local>,
        shape: jint,
        stroke: JString<'local>,
        brightness: jlong,
        tints: jlong,
    ) -> JByteArray<'local> {
        let mask: Mask = read(env, &mask)?;
        let places = PLACES.get(places)?;
        let mut area = if stroke.is_null() {
            places.covering(&mask, |coverages| coverages.of(&mask)).map(|coverage| Coverage::clone(&coverage))
        } else {
            let (shape, stroke) = (place(shape)?, read::<BrushStroke>(env, &stroke)?);
            places.covering(&mask, |coverages| coverages.with_stroke(&mask, shape, &stroke))
        }?;
        if let Some(range) = mask.brightness.filter(|_| brightness != 0) {
            area = area.within(range, BRIGHTNESSES.get(brightness)?.map()?);
        }
        if let Some(range) = mask.color.filter(|_| tints != 0) {
            area = area.tinted(range, TINTS.get(tints)?.map()?);
        }
        cells(env, &area)
    }
}
