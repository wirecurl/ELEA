//! What the light on the sensor changes in a photo. `apps/web/src/lib/relight` calls it.

use std::ptr;
use std::sync::Mutex;

use elea_color::{Lut, Relight, Rendering, Space};
use elea_protocol::Adjustments;
use serde::Deserialize;

use crate::{held, taken};

static TABLE: Mutex<Vec<f32>> = Mutex::new(Vec::new());

/// What JavaScript writes, as JSON.
#[derive(Deserialize)]
struct Wanted {
    rendering: Rendering,
    adjustments: Adjustments,
}

/// The table of the settings with `size` samples along each side: the places of its shaper, then its samples. `wide` is
/// whether the photo is in Display P3 and not in sRGB. Null when they ask for no other light or cannot be read.
#[unsafe(no_mangle)]
pub extern "C" fn relight(size: usize, wide: bool) -> *const f32 {
    let table = |wanted: Wanted| {
        let space = if wide { Space::DisplayP3 } else { Space::Srgb };
        Some(Relight::new(&wanted.rendering, space, &wanted.adjustments)?.table(size))
    };
    let wanted = serde_json::from_slice(&taken()).ok().filter(|_| (2..=Lut::SIZE).contains(&size));
    wanted.and_then(table).map_or(ptr::null(), |lut| {
        let mut table = held(&TABLE);
        *table =
            lut.shaper().iter().map(|place| narrow(*place)).chain(lut.values().iter().flatten().copied()).collect();
        table.as_ptr()
    })
}

#[expect(clippy::cast_possible_truncation, reason = "from 0 to 1")]
fn narrow(place: f64) -> f32 {
    place as f32
}
