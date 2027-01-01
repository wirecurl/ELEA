//! Looks, presets and the correction, fitted to a photo.

use std::sync::Arc;

use elea_color::{Lut, Space};
use elea_editing::{Darkroom, Development, Ground, Image, Lighting, Offer, Presets, Retouching, Sitting, draw};
use elea_protocol::{Adjustments, EditStyle, Exposing, PhotoEdit};
use jni::Env;
use jni::objects::{JByteArray, JString};
use jni::sys::{jboolean, jdouble, jint, jlong};
use serde_json::{Value, json};

use crate::colour::{exposing_from, read, text, written};
use crate::export::exported;
use crate::held::Held;
use crate::retouch::Retouch;
use crate::{Error, Rows, found, table_for, table_named};

/// Samples along each side of a table for something as small as a tile.
const TILE_TABLE: usize = 17;

/// What styles are judged by, and what tiles show.
pub(crate) struct Subject {
    /// All of the photo, small, in sRGB.
    pub room: Darkroom,
    thumbnail: Image,
}

struct Seated {
    subject: Arc<Subject>,
    /// That of the photo with its spots; none when it has none.
    retouched: Option<Darkroom>,
    sitting: Sitting,
}

impl Seated {
    fn room(&self) -> &Darkroom {
        self.retouched.as_ref().unwrap_or(&self.subject.room)
    }
}

static PRESETS: Held<Presets> = Held::new();
pub(crate) static SUBJECTS: Held<Subject> = Held::new();
static SITTINGS: Held<Seated> = Held::new();

fn image(env: &mut Env, pixels: &JByteArray, width: jint, height: jint) -> Result<Image, Error> {
    let rows = Rows::new(0..height, width, height)?;
    let (width, height) = rows.full;
    Ok(Image { width, height, pixels: rows.read(env, pixels)? })
}

fn style_from(env: &Env, style: &JString) -> Result<EditStyle, Error> {
    serde_json::from_str(&text(env, style)?).map_err(|_| Error::Look)
}

/// What of a photo with this light and colour, whose edit is `geometry` of a file of this size, a style is laid on.
/// Without one, for what does not depend on it, `geometry` is null.
fn ground(
    env: &Env,
    colour: &JString,
    exposing: Exposing,
    geometry: &JString,
    [width, height]: [jint; 2],
) -> Result<Ground, Error> {
    let colour = read(&text(env, colour)?);
    if geometry.is_null() {
        return Ok(Ground::new(&colour, exposing, PhotoEdit::none(), (1, 1)));
    }
    let geometry = serde_json::from_str(&text(env, geometry)?).map_err(|_| Error::Edit)?;
    Ok(Ground::new(&colour, exposing, geometry, Rows::new(0..height, width, height)?.full))
}

fn described(offer: &Offer) -> Value {
    match offer {
        Offer::Correction => json!({ "id": offer.id() }),
        Offer::Look(key) => json!({ "id": offer.id(), "look": key }),
        Offer::Preset(preset) => json!({
            "id": preset.id,
            "name": preset.name,
            "group": preset.group,
            "table": preset.adjustments.look.as_ref().and_then(|look| look.lut.as_ref()),
            "notes": preset.notes,
        }),
    }
}

/// The table of light and colour for a tile; `None` without the one their look needs.
pub(crate) fn tile_lut(adjustments: &Adjustments, table: jlong) -> Option<Arc<Lut>> {
    let table = table_for(adjustments, table).ok()?;
    draw::lut(adjustments, table, Space::Srgb, TILE_TABLE).map(Arc::new)
}

/// What there is to say of the style in light and colour.
fn told(style: &EditStyle, is_mixable: bool) -> Value {
    json!({
        "name": style.name,
        "look": style.adjustments.look.as_ref().map(|look| &look.name),
        "isCorrection": style.adjustments.is_neutral(),
        "isExact": style.exact,
        "strength": style.strength,
        "isMixable": is_mixable,
    })
}

exported! { "elea.engine.Native"
    /// Keeps the presets of a user, a list as the server sends it.
    fn presets<'local>(env, presets: JString<'local>) -> jlong {
        let presets: Vec<Value> = serde_json::from_str(&text(env, &presets)?).unwrap_or_default();
        Ok(PRESETS.keep(Presets::read(&presets)))
    }

    fn close_presets<'local>(_env, presets: jlong) -> () {
        PRESETS.close(presets);
        Ok(())
    }

    /// `offers`, which are the correction, the built-in looks and the presets, and how many presets only a `later`
    /// version knows.
    fn offers<'local>(env, presets: jlong) -> JString<'local> {
        let presets = PRESETS.get(presets)?;
        let offers: Vec<_> = presets.offers().iter().map(described).collect();
        Ok(env.new_string(json!({ "later": presets.later(), "offers": offers }).to_string())?)
    }

    /// The id of the offer that is in light and colour; null for one there is no more, or none.
    fn laid_offer<'local>(env, presets: jlong, colour: JString<'local>) -> JString<'local> {
        let style = read(&text(env, &colour)?).found_style();
        match style.and_then(|style| PRESETS.get(presets).ok()?.offer_of(&style)) {
            Some(id) => Ok(env.new_string(id)?),
            None => Ok(JString::null()),
        }
    }

    /// What there is to say of the style in light and colour; null without one.
    fn style<'local>(env, colour: JString<'local>) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        match colour.found_style() {
            Some(style) => Ok(env.new_string(told(&style, colour.is_mixable()).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// Light and colour without the style.
    fn own<'local>(env, colour: JString<'local>) -> JString<'local> {
        Ok(env.new_string(written(&read(&text(env, &colour)?).with_style(None)))?)
    }

    /// With so many percent of a style that [`fitting`] gave in the place of the one there was; without any for null.
    fn with_style<'local>(env, colour: JString<'local>, style: JString<'local>, strength: jdouble) -> JString<'local> {
        let colour = read(&text(env, &colour)?);
        let colour = if style.is_null() {
            colour.with_style(None)
        } else {
            let style = serde_json::from_str(&text(env, &style)?).map_err(|_| Error::Look)?;
            colour.laid(style, strength)
        };
        Ok(env.new_string(written(&colour))?)
    }

    /// The style in light and colour as [`fitting`] gives one, to lay it on other photos; null without one.
    fn found_style<'local>(env, colour: JString<'local>) -> JString<'local> {
        match read(&text(env, &colour)?).found_style() {
            Some(style) => Ok(env.new_string(json!(style).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// The SHA-256 of the table that `style` needs to be fitted to a photo with this light and colour; null for none.
    fn table_for_style<'local>(env, colour: JString<'local>, style: JString<'local>) -> JString<'local> {
        let ground = ground(env, &colour, Exposing::First(None), &JString::null(), [0; 2])?;
        let style = style_from(env, &style)?;
        match ground.table_for(&style.adjustments) {
            Some(name) if !style.exact => Ok(env.new_string(name)?),
            _ => Ok(JString::null()),
        }
    }

    /// Light and colour with the `style` of another photo in the place of their own: as it is when it is exact, else
    /// fitted by the thumbnail to what `geometry` shows of the photo, whose file has this `width` and `height`. Null
    /// when the thumbnail or the `table` it needs is missing.
    fn with_style_of_another<'local>(
        env,
        colour: JString<'local>,
        exposing: JString<'local>,
        style: JString<'local>,
        geometry: JString<'local>,
        width: jint,
        height: jint,
        thumbnail: JByteArray<'local>,
        thumbnail_width: jint,
        thumbnail_height: jint,
        table: jlong,
    ) -> JString<'local> {
        let style = style_from(env, &style)?;
        let ground = ground(env, &colour, exposing_from(env, &exposing)?, &geometry, [width, height])?;
        let thumbnail = if thumbnail.is_null() {
            None
        } else {
            Some(image(env, &thumbnail, thumbnail_width, thumbnail_height)?)
        };
        let table = match ground.table_for(&style.adjustments) {
            Some(name) if !style.exact => match table_named(name, table) {
                Ok(table) => Some(table),
                Err(_) => return Ok(JString::null()),
            },
            _ => None,
        };
        match ground.laid(style, thumbnail.as_ref(), table.as_ref()) {
            Some(style) => Ok(env.new_string(written(&read(&text(env, &colour)?).with_style(Some(style))))?),
            None => Ok(JString::null()),
        }
    }

    fn with_strength<'local>(env, colour: JString<'local>, strength: jdouble) -> JString<'local> {
        Ok(env.new_string(written(&read(&text(env, &colour)?).with_strength(strength)))?)
    }

    fn laid_exactly<'local>(env, colour: JString<'local>) -> JString<'local> {
        Ok(env.new_string(written(&read(&text(env, &colour)?).laid_exactly()))?)
    }

    /// Keeps a photo for styles: all of it in sRGB in a size that tiles can be cut from, and its thumbnail, by which
    /// they are fitted.
    fn subject<'local>(
        env,
        photo: JByteArray<'local>,
        width: jint,
        height: jint,
        thumbnail: JByteArray<'local>,
        thumbnail_width: jint,
        thumbnail_height: jint,
    ) -> jlong {
        let room = Darkroom::new(image(env, &photo, width, height)?);
        let thumbnail = image(env, &thumbnail, thumbnail_width, thumbnail_height)?;
        Ok(SUBJECTS.keep(Subject { room, thumbnail }))
    }

    /// Lets masks be of the subject that has this `name`, whose map has these cells. Says whether it is a map of one.
    fn learn_subject<'local>(
        env,
        subject: jlong,
        name: JString<'local>,
        cells: JByteArray<'local>,
        across: jint,
        down: jint,
    ) -> jboolean {
        let Some(found) = found(env, &cells, across, down)? else { return Ok(false) };
        SUBJECTS.get(subject)?.room.learn_subject(&text(env, &name)?, found);
        Ok(true)
    }

    fn close_subject<'local>(_env, subject: jlong) -> () {
        SUBJECTS.close(subject);
        Ok(())
    }

    /// The photo with light and colour of its own and a [`Retouch`], turned and cropped as `geometry` says, for tiles
    /// of `side` pixels. `width` and `height` are those of its file.
    fn sitting<'local>(
        env,
        subject: jlong,
        own: JString<'local>,
        exposing: JString<'local>,
        geometry: JString<'local>,
        retouch: JString<'local>,
        width: jint,
        height: jint,
        side: jint,
    ) -> jlong {
        let subject = SUBJECTS.get(subject)?;
        let own = read(&text(env, &own)?);
        let geometry: PhotoEdit = serde_json::from_str(&text(env, &geometry)?).map_err(|_| Error::Edit)?;
        let retouch: Retouch = serde_json::from_str(&text(env, &retouch)?).map_err(|_| Error::Edit)?;
        let retouching = Retouching::from(retouch);
        let full = Rows::new(0..height, width, height)?.full;
        let side = u32::try_from(side).map_err(|_| Error::Rows)?;
        let ground = Ground::new(&own, exposing_from(env, &exposing)?, geometry, full);
        let retouched = if retouching.is_empty() { None } else { Some(subject.room.retouched(&retouching)) };
        let room = retouched.as_ref().unwrap_or(&subject.room);
        let sitting = Sitting::new(&ground, Ok(&subject.thumbnail), room, side);
        Ok(SITTINGS.keep(Seated { subject, retouched, sitting }))
    }

    fn close_sitting<'local>(_env, sitting: jlong) -> () {
        SITTINGS.close(sitting);
        Ok(())
    }

    /// All of an offer on the photo as a style; null when there is no such offer or its look needs another `table`.
    fn fitting<'local>(env, sitting: jlong, presets: jlong, id: JString<'local>, table: jlong) -> JString<'local> {
        let id = text(env, &id)?;
        let offer = PRESETS.get(presets)?.offers().into_iter().find(|offer| offer.id() == id);
        let sitting = SITTINGS.get(sitting)?;
        let style = offer.and_then(|offer| sitting.sitting.fitting(&offer, |name| table_named(name, table)).style);
        match style {
            Some(style) => Ok(env.new_string(json!(style).to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// The middle of what is shown of the photo with all of `style`, or without one for null, as a square.
    fn tile<'local>(env, sitting: jlong, style: JString<'local>, table: jlong) -> JByteArray<'local> {
        let style: Option<EditStyle> =
            if style.is_null() { None } else { serde_json::from_str(&text(env, &style)?).ok() };
        let seated = SITTINGS.get(sitting)?;
        let development = |adjustments: &Adjustments| {
            Development::new(adjustments, Lighting::default(), |adjustments| tile_lut(adjustments, table))
        };
        let tile = seated.sitting.tile(seated.room(), style.as_ref(), development).map_err(|_| Error::Rows)?;
        Ok(env.byte_array_from_slice(&tile.pixels)?)
    }
}
