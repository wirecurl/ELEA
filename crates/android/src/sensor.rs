//! What a camera made of the light behind a photo, from which an edit may start.

use elea_editing::Sensor;
use jni::objects::JString;
use jni::sys::jlong;

use crate::colour::text;
use crate::export::exported;
use crate::held::Held;

pub(crate) static SENSORS: Held<Sensor> = Held::new();

exported! { "elea.engine.Native"
    /// Keeps what a camera made of the light of a photo, as the server tells it; 0 for what this version cannot read.
    fn sensor<'local>(env, rendering: JString<'local>) -> jlong {
        let rendering = serde_json::from_str(&text(env, &rendering)?).ok();
        Ok(rendering.map_or(0, |rendering| SENSORS.keep(Sensor::new(rendering, false))))
    }

    fn close_sensor<'local>(_env, sensor: jlong) -> () {
        SENSORS.close(sensor);
        Ok(())
    }
}
