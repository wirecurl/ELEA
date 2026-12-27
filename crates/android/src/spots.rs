//! Spots of a photo while they are set and moved. Kotlin keeps them as the server has them, and asks here how they lie
//! and what they are to show.

use elea_editing::spot_shape::{self, in_photo, mark_shown, radius_of, room_beside, size_of};
use elea_editing::stroke::points_along;
use elea_protocol::{PhotoEdit, RetouchPiece, RetouchSpot};
use elea_retouch::{Finder, Found, Picture, Piece, Place, Spot, outline};
use jni::Env;
use jni::objects::{JByteArray, JDoubleArray, JIntArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;
use crate::{Error, Rows};

static FINDERS: Held<Finder> = Held::new();

/// Something that Kotlin has checked.
fn read<T: DeserializeOwned>(env: &Env, sent: &JString) -> Result<T, Error> {
    serde_json::from_str(&text(env, sent)?).map_err(|_| Error::Edit)
}

fn places(env: &Env, numbers: &JDoubleArray) -> Result<Vec<Place>, Error> {
    let mut places = vec![[0.0; 2]; numbers.len(env)? / 2];
    numbers.get_region(env, 0, places.as_flattened_mut())?;
    Ok(places)
}

fn numbers<'local>(env: &mut Env<'local>, places: &[Place]) -> Result<JDoubleArray<'local>, Error> {
    let array = env.new_double_array(places.len() * 2)?;
    array.set_region(env, 0, places.as_flattened())?;
    Ok(array)
}

fn size(width: jint, height: jint) -> Result<(u32, u32), Error> {
    Ok(Rows::new(0..height, width, height)?.full)
}

exported! { "elea.engine.Native"
    fn spot_radius<'local>(_env, size: jdouble) -> jdouble {
        Ok(radius_of(size))
    }

    fn spot_size<'local>(_env, radius: jdouble) -> jdouble {
        Ok(size_of(radius))
    }

    /// Where each spot is marked in what an edit leaves of a photo of this size, and the way to its source from there:
    /// four numbers, which are none when nothing of it shows.
    fn spot_marks<'local>(
        env,
        spots: JString<'local>,
        geometry: JString<'local>,
        width: jint,
        height: jint,
    ) -> JDoubleArray<'local> {
        let size = size(width, height)?;
        let (spots, edit): (Vec<RetouchSpot>, PhotoEdit) = (read(env, &spots)?, read(env, &geometry)?);
        let marks = spots.iter().flat_map(|spot| {
            mark_shown(spot, &edit, size).map_or([[f64::NAN; 2]; 2], |mark| [mark.place, mark.from])
        });
        let marks: Vec<_> = marks.collect();
        numbers(env, &marks)
    }

    /// Whether a photo of this size may have all of these.
    fn are_spots<'local>(env, spots: JString<'local>, width: jint, height: jint) -> jboolean {
        let (width, height) = size(width, height)?;
        Ok(RetouchSpot::are_valid(&read::<Vec<_>>(env, &spots)?, width, height))
    }

    /// The lines around a stroke, as JSON.
    fn stroke_outline<'local>(env, points: JDoubleArray<'local>, radius: jdouble) -> JString<'local> {
        let lines = outline(&places(env, &points)?, radius);
        Ok(env.new_string(json!(lines).to_string())?)
    }

    /// The stroke where a finger went that is to become a spot beside `spots` and strokes of so many points that are to
    /// become some; empty when the photo takes no more.
    fn spot_stroke<'local>(
        env,
        path: JDoubleArray<'local>,
        radius: jdouble,
        spots: JString<'local>,
        strokes: JIntArray<'local>,
        width: jint,
        height: jint,
    ) -> JDoubleArray<'local> {
        let size = size(width, height)?;
        let mut counts = vec![0; strokes.len(env)?];
        strokes.get_region(env, 0, &mut counts)?;
        let counts: Vec<_> = counts.into_iter().map(|count| usize::try_from(count).unwrap_or(0)).collect();
        let room = room_beside(&read::<Vec<RetouchSpot>>(env, &spots)?, &counts);
        let path: Vec<_> = places(env, &path)?.into_iter().map(|place| in_photo(place, size)).collect();
        numbers(env, &points_along(&path, radius, room))
    }

    /// A stroke as much further on as it can be in a photo of this size.
    fn moved_stroke<'local>(
        env,
        points: JDoubleArray<'local>,
        right: jdouble,
        down: jdouble,
        width: jint,
        height: jint,
    ) -> JDoubleArray<'local> {
        let moved = spot_shape::moved_stroke(&places(env, &points)?, [right, down], size(width, height)?);
        numbers(env, &moved)
    }

    /// A spot that shows what is as much further on; null when that would be too close to it.
    fn with_source_moved<'local>(
        env,
        spot: JString<'local>,
        right: jdouble,
        down: jdouble,
        width: jint,
        height: jint,
    ) -> JString<'local> {
        let spot: RetouchSpot = read(env, &spot)?;
        match spot_shape::with_source_moved(&spot, [right, down], size(width, height)?) {
            Some(moved) => Ok(env.new_string(json!(moved).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// Has patches looked for in a picture of all of a photo of the full size.
    fn finder<'local>(
        env,
        pixels: JByteArray<'local>,
        width: jint,
        height: jint,
        full_width: jint,
        full_height: jint,
    ) -> jlong {
        let rows = Rows::new(0..height, width, height)?;
        let picture = Picture::of_bytes(rows.full, 4, &rows.read(env, &pixels)?).ok_or(Error::Rows)?;
        Ok(FINDERS.keep(Finder::new(&picture, size(full_width, full_height)?)))
    }

    fn close_finder<'local>(_env, finder: jlong) -> () {
        FINDERS.close(finder);
        Ok(())
    }

    /// The pieces of a stroke that lie clear of the other spots, and how badly they fit; null when there are none.
    fn find_patches<'local>(
        env,
        finder: jlong,
        points: JDoubleArray<'local>,
        radius: jdouble,
        others: JString<'local>,
    ) -> JString<'local> {
        let (points, others) = (places(env, &points)?, read::<Vec<RetouchSpot>>(env, &others)?);
        let others: Vec<_> = others.iter().map(Spot::from).collect();
        let Some(Found { pieces, misfit }) = FINDERS.get(finder)?.find(&points, radius, &others) else {
            return Ok(JString::null());
        };
        let pieces: Vec<_> = pieces.into_iter().map(|Piece { points, from }| RetouchPiece { points, from }).collect();
        Ok(env.new_string(json!({ "pieces": pieces, "misfit": misfit }).to_string())?)
    }

    /// How badly the patches of a spot fit beside the others; no number when one shows what they or it hides.
    fn misfit<'local>(env, finder: jlong, spot: JString<'local>, others: JString<'local>) -> jdouble {
        let (spot, others): (RetouchSpot, Vec<RetouchSpot>) = (read(env, &spot)?, read(env, &others)?);
        let others: Vec<_> = others.iter().map(Spot::from).collect();
        Ok(FINDERS.get(finder)?.misfit(&Spot::from(&spot), &others).unwrap_or(f64::NAN))
    }
}
