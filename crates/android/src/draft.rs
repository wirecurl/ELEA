//! The turn and crop of a photo while they are made. Kotlin keeps a draft as its numbers, for it is asked with each move
//! of a finger.

use elea_editing::{Draft, Grip, Level, Ratio, Rect, Size, Tilt};
use elea_protocol::{CropArea, Perspective};
use jni::Env;
use jni::objects::JDoubleArray;
use jni::sys::{jboolean, jdouble, jint};

use crate::Error;
use crate::export::exported;

/// As `CropRatio` in Kotlin has them.
const RATIOS: [Ratio; 6] =
    [Ratio::Free, Ratio::Original, Ratio::Square, Ratio::FourToThree, Ratio::ThreeToTwo, Ratio::SixteenToNine];

fn whole(number: f64) -> Result<u8, Error> {
    (0..=u8::MAX).find(|whole| (f64::from(*whole) - number).abs() < 0.5).ok_or(Error::Edit)
}

fn read(env: &Env, numbers: &JDoubleArray) -> Result<(Draft, Size), Error> {
    let mut all = [0.0; 13];
    if numbers.len(env)? != all.len() {
        return Err(Error::Edit);
    }
    numbers.get_region(env, 0, &mut all)?;
    let [photo_width, photo_height, mirrored, quarter_turns, ratio, upright, rest @ ..] = all;
    let [straighten, vertical, horizontal, left, top, width, height] = rest;
    let draft = Draft {
        mirrored: whole(mirrored)? != 0,
        quarter_turns: whole(quarter_turns)?,
        straighten,
        perspective: Perspective { vertical, horizontal },
        area: CropArea { left, top, width, height },
        ratio: *RATIOS.get(usize::from(whole(ratio)?)).ok_or(Error::Edit)?,
        upright: whole(upright)? != 0,
    };
    Ok((draft, Size { width: photo_width, height: photo_height }))
}

fn array<'local>(env: &mut Env<'local>, numbers: &[f64]) -> Result<JDoubleArray<'local>, Error> {
    let array = env.new_double_array(numbers.len())?;
    array.set_region(env, 0, numbers)?;
    Ok(array)
}

fn place(ratio: Ratio) -> Result<u8, Error> {
    (0..).zip(RATIOS).find(|(_, known)| *known == ratio).map(|(place, _)| place).ok_or(Error::Edit)
}

/// The numbers of what `change` makes of a draft; none where the photo is too small for it.
fn changed<'local>(
    env: &mut Env<'local>,
    numbers: &JDoubleArray,
    change: impl FnOnce(Draft, Size) -> Option<Draft>,
) -> Result<JDoubleArray<'local>, Error> {
    let (draft, size) = read(env, numbers)?;
    let Some(draft) = change(draft, size) else { return array(env, &[]) };
    let Draft { mirrored, quarter_turns, straighten, perspective, area, ratio, upright } = draft;
    let Perspective { vertical, horizontal } = perspective;
    let CropArea { left, top, width, height } = area;
    let [mirrored, upright] = [mirrored, upright].map(|is| f64::from(u8::from(is)));
    let [quarter_turns, ratio] = [quarter_turns, place(ratio)?].map(f64::from);
    let lying = [size.width, size.height, mirrored, quarter_turns, ratio, upright, straighten, vertical, horizontal];
    array(env, &[&lying[..], &[left, top, width, height]].concat())
}

exported! { "elea.engine.Native"
    /// The crop of a draft in pixels of its frame, and then in parts of that.
    fn draft_crop<'local>(env, draft: JDoubleArray<'local>) -> JDoubleArray<'local> {
        let (draft, size) = read(env, &draft)?;
        let Rect { left, top, width, height } = draft.crop(size);
        let parts = draft.edit(size).crop;
        array(env, &[left, top, width, height, parts.left, parts.top, parts.width, parts.height])
    }

    /// The place of the ratio its crop has just now; -1 for none of them.
    fn near_ratio<'local>(env, draft: JDoubleArray<'local>) -> jint {
        let (draft, size) = read(env, &draft)?;
        draft.near_ratio(size).map_or(Ok(-1), |ratio| place(ratio).map(jint::from))
    }

    fn turned_draft<'local>(env, draft: JDoubleArray<'local>, quarters: jint) -> JDoubleArray<'local> {
        let quarters = u8::try_from(quarters).map_err(|_| Error::Edit)?;
        changed(env, &draft, |draft, _| Some(draft.turned(quarters)))
    }

    fn mirrored_draft<'local>(env, draft: JDoubleArray<'local>) -> JDoubleArray<'local> {
        changed(env, &draft, |draft, _| Some(draft.mirrored()))
    }

    fn straightened_draft<'local>(env, draft: JDoubleArray<'local>, degrees: jdouble) -> JDoubleArray<'local> {
        changed(env, &draft, |draft, size| Some(draft.straightened(size, degrees)))
    }

    fn tilted_draft<'local>(
        env,
        draft: JDoubleArray<'local>,
        is_vertical: jboolean,
        amount: jdouble,
    ) -> JDoubleArray<'local> {
        let way = if is_vertical { Tilt::Vertical } else { Tilt::Horizontal };
        changed(env, &draft, |draft, size| Some(draft.tilted(size, way, amount)))
    }

    /// Empty, as is what follows, when the photo is too small for it.
    fn levelled_draft<'local>(
        env,
        draft: JDoubleArray<'local>,
        straighten: jdouble,
        vertical: jdouble,
        horizontal: jdouble,
    ) -> JDoubleArray<'local> {
        changed(env, &draft, |draft, size| draft.levelled(size, Level { straighten, vertical, horizontal }))
    }

    fn draft_with_ratio<'local>(env, draft: JDoubleArray<'local>, ratio: jint) -> JDoubleArray<'local> {
        let ratio = *usize::try_from(ratio).ok().and_then(|ratio| RATIOS.get(ratio)).ok_or(Error::Edit)?;
        changed(env, &draft, |draft, size| draft.with_ratio(size, ratio))
    }

    fn draft_with_upright<'local>(env, draft: JDoubleArray<'local>, upright: jboolean) -> JDoubleArray<'local> {
        changed(env, &draft, |draft, size| draft.with_upright(size, upright))
    }

    /// Drags a side or corner of the crop, or all of it for a grip of neither.
    fn dragged_draft<'local>(
        env,
        draft: JDoubleArray<'local>,
        across: jint,
        down: jint,
        x: jdouble,
        y: jdouble,
    ) -> JDoubleArray<'local> {
        let side = |side: jint| i8::try_from(side).map_err(|_| Error::Edit);
        let grip = Grip { x: side(across)?, y: side(down)? };
        changed(env, &draft, |draft, size| Some(draft.dragged(size, grip, x, y)))
    }

    fn zoomed_draft<'local>(
        env,
        draft: JDoubleArray<'local>,
        factor: jdouble,
        x: jdouble,
        y: jdouble,
    ) -> JDoubleArray<'local> {
        changed(env, &draft, |draft, size| Some(draft.zoomed(size, factor, x, y)))
    }
}
