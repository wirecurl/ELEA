//! The light on the sensor behind a photo, from which an edit may start.

use std::borrow::Cow;
use std::convert::Infallible;
use std::sync::Arc;

use elea_color::{Base, Lut, Relight, Rendering, Space, beside_light, shared};
use elea_protocol::{Adjustments, MAX_MASKS};
use elea_retouch::Area;

use crate::raster::{Image, shrunk};
use crate::recent::Recent;
use crate::spots::{Retouching, retouch_again};

/// How many smaller copies of the light are kept.
const COPIES: usize = 3;

/// What the camera made of the light of one photo, and what edits last changed in that.
#[derive(Debug)]
pub struct Sensor {
    rendering: Rendering,
    tables: Recent<(Adjustments, Space, usize), Lut>,
    keeps_finest: bool,
}

impl Sensor {
    /// The finest tables are large, and only something with memory to spare `keeps_finest`.
    #[must_use]
    pub fn new(rendering: Rendering, keeps_finest: bool) -> Self {
        Self { rendering, tables: Recent::new(MAX_MASKS + 1), keeps_finest }
    }
}

/// Where the light and colour of a photo are drawn: on its picture or, where that is at hand, on the light behind it.
/// On the picture by default.
#[derive(Debug, Clone, Default)]
pub struct Lighting {
    base: Base,
    lit: Option<Lit>,
}

#[derive(Debug, Clone)]
struct Lit {
    sensor: Arc<Sensor>,
    space: Space,
    /// Of the tables, along each side.
    size: usize,
}

impl Lighting {
    /// Without the light: what starts from that is drawn on the picture, as close as that comes.
    #[must_use]
    pub const fn of(base: Base) -> Self {
        Self { base, lit: None }
    }

    /// With the light that `sensor` tells of, which only what starts from it needs. `space` is that of the picture, and
    /// the tables have `size` samples along each side, or as many as they need at least.
    #[must_use]
    pub fn new(base: Base, sensor: Option<Arc<Sensor>>, space: Space, size: usize) -> Self {
        let sensor = sensor.filter(|_| base == Base::Light);
        Self { base, lit: sensor.map(|sensor| Lit { sensor, space, size: size.max(Relight::LEAST_SIZE) }) }
    }

    /// Whether pixels are drawn from their light.
    #[must_use]
    pub const fn is_lit(&self) -> bool {
        self.lit.is_some()
    }

    /// What of the settings is drawn on the picture.
    #[must_use]
    pub fn left(&self, settings: &Adjustments) -> Adjustments {
        if self.is_lit() { beside_light(settings) } else { self.base.acting(settings) }
    }

    /// What they change in the light; `None` for nothing, and without any.
    #[must_use]
    pub fn relight(&self, settings: &Adjustments) -> Option<Arc<Lut>> {
        let Lit { sensor, space, size } = self.lit.as_ref()?;
        let relight = Relight::new(&sensor.rendering, *space, settings)?;
        if *size == Lut::SIZE && !sensor.keeps_finest {
            return Some(Arc::new(relight.table(*size)));
        }
        let table = sensor.tables.get(asked(settings, *space, *size), |_| Ok::<_, Infallible>(relight.table(*size)));
        Some(table.unwrap_or_else(|never| match never {}))
    }

    /// The same with the finest tables, where they were made for these settings already.
    pub(crate) fn finest_if_known(self, settings: &[Adjustments]) -> Self {
        let is_known = |Lit { sensor, space, .. }: &Lit| {
            settings.iter().all(|settings| {
                Relight::new(&sensor.rendering, *space, settings).is_none()
                    || sensor.tables.has(&asked(settings, *space, Lut::SIZE))
            })
        };
        let finest = |lit: Lit| if is_known(&lit) { Lit { size: Lut::SIZE, ..lit } } else { lit };
        Self { lit: self.lit.map(finest), ..self }
    }
}

/// What a table depends on.
fn asked(settings: &Adjustments, space: Space, size: usize) -> (Adjustments, Space, usize) {
    let (temperature, tint, exposure) = (settings.temperature, settings.tint, settings.exposure.min(0.0));
    (Adjustments { temperature, tint, exposure, ..Adjustments::default() }, space, size)
}

/// A picture of the light behind all of a photo, in the codes of the server, which are no colours.
#[derive(Debug, Clone)]
pub struct SensorLight {
    codes: Arc<Image>,
    sensor: Arc<Sensor>,
}

impl SensorLight {
    #[must_use]
    pub fn new(codes: Image, rendering: Rendering) -> Self {
        Self { codes: Arc::new(codes), sensor: Arc::new(Sensor::new(rendering, true)) }
    }

    /// With the JSON of its rendering.
    pub fn told(codes: Image, rendering: &[u8]) -> serde_json::Result<Self> {
        Ok(Self::new(codes, serde_json::from_slice(rendering)?))
    }
}

/// The light behind a photo with the spots of that, whose light comes from where that of the photo does. Red eyes leave it
/// as it is.
#[derive(Debug)]
pub(crate) struct Behind {
    light: SensorLight,
    retouching: Retouching,
    healed: Arc<Image>,
    /// By their longer sides.
    copies: Recent<u32, Image>,
}

impl Behind {
    pub fn new(light: SensorLight, retouching: &Retouching) -> Self {
        let healed = Arc::clone(&light.codes);
        Self { light, retouching: Retouching::default(), healed, copies: Recent::new(COPIES) }.redone(retouching)
    }

    /// With this `retouching` in the place of what it has. Only what differs is drawn.
    pub fn redone(&self, Retouching { spots, .. }: &Retouching) -> Self {
        let retouching = Retouching { spots: spots.clone(), eyes: Vec::new() };
        let mut healed = Arc::clone(&self.healed);
        if retouching.is_empty() {
            healed = Arc::clone(&self.light.codes);
        } else if retouching != self.retouching {
            retouch_again(&self.light.codes, Arc::make_mut(&mut healed), &self.retouching, &retouching);
        }
        Self { light: self.light.clone(), retouching, healed, copies: Recent::new(COPIES) }
    }

    pub const fn light(&self) -> &SensorLight {
        &self.light
    }

    pub fn sensor(&self) -> Arc<Sensor> {
        Arc::clone(&self.light.sensor)
    }

    pub fn codes(&self) -> &Image {
        &self.healed
    }

    /// The code behind each pixel of a part of the photo in the size `full`, RGBA.
    pub fn under(&self, full: (u32, u32), part: Area) -> Cow<'_, [u8]> {
        if full == (self.healed.width, self.healed.height) && part == Area::whole(full) {
            return Cow::Borrowed(&self.healed.pixels);
        }
        let side = full.0.max(full.1);
        if side >= self.healed.width.max(self.healed.height) {
            return Cow::Owned(stretched(&self.healed, full, part));
        }
        let copy = self.copies.get(side, |side| Ok::<_, Infallible>(shrunk(&self.healed, *side)));
        Cow::Owned(stretched(&copy.unwrap_or_else(|never| match never {}), full, part))
    }
}

/// A part of a picture that is drawn as large as `full`, each pixel between the nearest of the picture.
fn stretched(picture: &Image, full: (u32, u32), part: Area) -> Vec<u8> {
    let columns: Vec<_> = (part.left..part.right).map(|column| between(column, full.0, picture.width)).collect();
    let row = picture.width as usize * 4;
    let mut drawn = vec![0; columns.len() * (part.bottom - part.top) as usize * 4];
    shared((part.top..).zip(drawn.chunks_exact_mut((columns.len() * 4).max(1))), |(line, drawn)| {
        let (above, below, down) = between(line, full.1, picture.height);
        let [above, below] = [above, below].map(|line| picture.pixels[line * row..][..row].as_chunks::<4>().0);
        for ((left, right, across), pixel) in columns.iter().zip(drawn.as_chunks_mut::<4>().0) {
            for (channel, code) in pixel.iter_mut().enumerate() {
                let along = |line: &[[u8; 4]]| {
                    let [left, right] = [left, right].map(|place| f32::from(line[*place][channel]));
                    left + (right - left) * across
                };
                let (above, below) = (along(above), along(below));
                *code = byte(above + (below - above) * down);
            }
        }
    });
    drawn
}

/// The two pixels of a side of `there` pixels that the middle of one lies between where there are `side`, and how far it
/// is on the way to the second.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the side")]
fn between(at: u32, side: u32, there: u32) -> (usize, usize, f32) {
    let last = there.saturating_sub(1);
    let place = ((f64::from(at) + 0.5) / f64::from(side) * f64::from(there) - 0.5).clamp(0.0, f64::from(last));
    let first = place as u32;
    (first as usize, (first + 1).min(last) as usize, (place - f64::from(first)) as f32)
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "between two bytes")]
fn byte(code: f32) -> u8 {
    code.round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::tests::LitCases;

    /// Its codes rise to the right and down.
    fn slope(width: u32, height: u32) -> Image {
        let at = |place: u32, side: u32, most: u32| u8::try_from((2 * place + 1) * most / (2 * side)).expect("a byte");
        let pixel = |x: u32, y: u32| [at(x, width, 200), at(y, height, 160), 7, 255];
        let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y))).collect();
        Image { width, height, pixels }
    }

    fn behind(codes: Image) -> Behind {
        Behind::new(SensorLight::new(codes, LitCases::read().rendering), &Retouching::default())
    }

    #[test]
    fn the_light_lies_under_a_photo_of_any_size() {
        let light = behind(slope(200, 100));
        assert!(matches!(light.under((200, 100), Area::whole((200, 100))), Cow::Borrowed(_)));
        for full in [(400, 200), (333, 167), (100, 50), (61, 31), (201, 100)] {
            let wanted = slope(full.0, full.1).pixels;
            let whole = light.under(full, Area::whole(full));
            assert_eq!(whole.len(), wanted.len());
            // Beyond the middle of its last pixels the light stays as it is.
            let off = whole.iter().zip(&wanted).map(|(one, other)| one.abs_diff(*other)).max();
            assert!(off <= Some(2), "{full:?}: {off:?}");
            let part = Area { left: 11, top: 7, right: 50, bottom: 30 };
            let row = full.0 as usize * 4;
            let cut: Vec<u8> = whole.chunks(row).skip(7).take(23).flat_map(|row| &row[44..200]).copied().collect();
            assert!(*light.under(full, part) == *cut, "{full:?}");
        }
        let single = behind(slope(1, 1));
        assert_eq!(single.under((2, 2), Area::whole((2, 2))).as_ref(), [100, 80, 7, 255].repeat(4));
    }

    #[test]
    fn the_finest_tables_are_kept_only_where_there_is_memory_for_them() {
        let warm = Adjustments { temperature: 40.0, ..Adjustments::default() };
        for keeps_finest in [false, true] {
            let sensor = Arc::new(Sensor::new(LitCases::read().rendering, keeps_finest));
            let lighting = |size| Lighting::new(Base::Light, Some(Arc::clone(&sensor)), Space::Srgb, size);
            let table = |size| lighting(size).relight(&warm).expect("another light");
            assert!(Arc::ptr_eq(&table(17), &table(Relight::LEAST_SIZE)), "none that turns grey walls red");
            assert_eq!(Arc::ptr_eq(&table(Lut::SIZE), &table(Lut::SIZE)), keeps_finest);
            let brighter = Adjustments { exposure: 1.0, contrast: 20.0, ..warm.clone() };
            let again = lighting(33).relight(&brighter).expect("another light");
            assert!(Arc::ptr_eq(&table(33), &again), "by nothing else than what it changes");
        }
        let without = Lighting::new(Base::Light, None, Space::Srgb, 33);
        assert!(!without.is_lit() && without.relight(&warm).is_none());
        assert_eq!(without.left(&warm), Base::Light.acting(&warm));
    }
}
