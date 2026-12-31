//! The light on the sensor behind a photo, from which an edit may start.

use std::convert::Infallible;
use std::sync::Arc;

use elea_color::{Base, Lut, Relight, Rendering, Space, beside_light};
use elea_editing::Recent;
use elea_protocol::{Adjustments, MAX_MASKS};
use jni::objects::JString;
use jni::sys::jlong;

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;

/// What the camera made of the light of one photo, and what edits last changed in that.
pub(crate) struct Sensor {
    rendering: Rendering,
    tables: Recent<(Adjustments, Space, usize), Lut>,
}

pub(crate) static SENSORS: Held<Sensor> = Held::new();

/// Where the light and colour of a photo are drawn: on its picture or, where that is at hand, on the light behind it.
pub(crate) struct Lighting {
    base: Base,
    sensor: Option<Arc<Sensor>>,
}

impl Lighting {
    /// Without a `sensor` what starts from the light is drawn on the picture, as close as that comes.
    pub fn new(base: Base, sensor: Option<Arc<Sensor>>) -> Self {
        Self { base, sensor: sensor.filter(|_| base == Base::Light) }
    }

    /// Whether pixels are drawn from their light.
    pub const fn is_lit(&self) -> bool {
        self.sensor.is_some()
    }

    /// What of the settings is drawn on the picture.
    pub fn left(&self, settings: &Adjustments) -> Adjustments {
        if self.is_lit() { beside_light(settings) } else { self.base.acting(settings) }
    }

    /// What they change in the light; `None` for nothing, and without any.
    pub fn relight(&self, settings: &Adjustments, space: Space, size: usize) -> Option<Arc<Lut>> {
        let Sensor { rendering, tables } = self.sensor.as_deref()?;
        let relight = Relight::new(rendering, space, settings)?;
        let size = size.max(Relight::LEAST_SIZE);
        // The finest are asked for once a finger has let go, and are large.
        if size == Lut::SIZE {
            return Some(Arc::new(relight.table(size)));
        }
        let (temperature, tint, exposure) = (settings.temperature, settings.tint, settings.exposure.min(0.0));
        let asked = Adjustments { temperature, tint, exposure, ..Adjustments::default() };
        let table = tables.get((asked, space, size), |_| Ok::<_, Infallible>(relight.table(size)));
        Some(table.unwrap_or_else(|never| match never {}))
    }
}

exported! { "elea.engine.Native"
    /// Keeps what a camera made of the light of a photo, as the server tells it; 0 for what this version cannot read.
    fn sensor<'local>(env, rendering: JString<'local>) -> jlong {
        let rendering = serde_json::from_str(&text(env, &rendering)?).ok();
        Ok(rendering.map_or(0, |rendering| SENSORS.keep(Sensor { rendering, tables: Recent::new(MAX_MASKS + 1) })))
    }

    fn close_sensor<'local>(_env, sensor: jlong) -> () {
        SENSORS.close(sensor);
        Ok(())
    }
}
