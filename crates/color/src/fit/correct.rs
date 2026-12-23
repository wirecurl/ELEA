//! What a photo lacks by itself: light, tone and a white that is not white. Careful by design: a photo is dark, warm or
//! soft on purpose more often than not.

use elea_protocol::{Adjustments, ColorRange};

use super::scene::{Cast, Scene, Skin};
use crate::color::smooth;
use crate::develop::whitened;

/// The mean lightness from which a photo is bright enough, and beyond which it is pale.
const ENOUGH: f64 = 0.52;
const PALE: f64 = 0.74;
/// The most stops a photo is brightened by.
const MOST_LIGHT: f64 = 1.8;
/// The hue of skin in a light gold, and that from which it looks sallow.
const GOLDEN: f64 = 54.0;
const SALLOW: f64 = 66.0;

/// Exposure and tone for a photo that looks like `scene`.
pub(super) fn light(scene: &Scene) -> Adjustments {
    let mut wanted = Adjustments::default();
    // Fog and snow have little but light tones, and are to keep them.
    let soft = smooth((scene.low - 0.3) / 0.2) * (1.0 - smooth((scene.chroma - 0.04) / 0.04));

    // Lights in a dark photo say that it is night, or meant to be dark; without any, light is what it lacks.
    let lacking = smooth(scene.lamps / 1.2);
    let enough = ENOUGH + 0.08 * lacking;
    if scene.light < enough {
        // A stop makes everything lighter by the same factor.
        let missing = 3.0 * (enough / scene.light.max(0.05)).log2();
        let sure = 0.7 + 0.3 * smooth((scene.light - 0.15) / 0.2);
        wanted.exposure =
            (missing * (0.1 + 0.6 * lacking) * sure).min(scene.headroom * 0.8).min(scene.lamps).min(MOST_LIGHT);
        // Dark in front of something bright that covers much of the photo, not of a few lamps.
        let backlit = smooth((scene.bright - 0.12) / 0.2) * smooth((scene.dark - 0.2) / 0.25);
        wanted.shadows = 45.0 * backlit + 10.0 * smooth((scene.dark - 0.4) / 0.4);
        wanted.highlights = -20.0 * backlit;
    } else if scene.light > PALE {
        // Snow is as bright, but keeps below white.
        let pale = smooth((scene.light - PALE) / 0.12) * smooth(scene.lost / 0.08) * (1.0 - soft);
        // Pulling the exposure down would turn lost light grey.
        wanted.highlights = -45.0 * pale;
        wanted.shadows = -25.0 * pale;
        wanted.blacks = -20.0 * pale;
    }
    let lost = smooth((scene.bright - 0.25) / 0.3) * smooth((scene.lost - 0.01) / 0.05);
    wanted.highlights = (wanted.highlights - 20.0 * lost).max(-50.0);

    // A veil: no black and no white, though not as pale as fog.
    let exposed = |lightness: f64| lightness * (wanted.exposure / 3.0).exp2();
    let range = (exposed(scene.top) - exposed(scene.low)).min(1.0);
    let flat = smooth((0.62 - range) / 0.25) * (1.0 - 0.8 * soft);
    wanted.contrast = 22.0 * flat;
    wanted.blacks -= 30.0 * flat * smooth((exposed(scene.low) - 0.2) / 0.2);
    wanted.whites = 25.0 * flat * smooth((0.95 - exposed(scene.top)) / 0.15);
    if !scene.toned {
        wanted.vibrance = 9.0 * smooth((0.045 - scene.chroma) / 0.03) * (1.0 - soft);
    }
    wanted
}

/// Temperature and tint against a cast.
pub(super) fn white(cast: Cast) -> [f64; 2] {
    let [a, b] = cast.color;
    let size = a.hypot(b);
    let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
    let around = |middle: f64, width: f64| {
        1.0 - smooth((((hue - middle + 180.0).rem_euclid(360.0) - 180.0).abs() - width / 2.0) / (width / 2.0))
    };
    // Lamps and evenings are warm, shade and dusk are blue, and leaves are green. What is left has no excuse.
    let (warm, leaves, blue) = (around(75.0, 55.0), around(125.0, 30.0), around(255.0, 60.0));
    let tube = around(140.0, 60.0);
    // No common light is strongly teal or magenta, but skies, water and stages are.
    let strange = (1.0 - warm.max(tube).max(blue)) * smooth((size - 0.04) / 0.04);
    let allowed = 0.018 + 0.03 * warm + 0.012 * blue;
    let part = (0.8 - 0.55 * warm - 0.15 * blue - 0.6 * leaves).max(0.1) * (1.0 - 0.95 * strange) * cast.sure;
    let left = 1.0 - part * (1.0 - allowed / size.max(allowed));
    whitened([a, b], [a * left, b * left])
}

/// What the range that skin is in needs to lean it towards a light gold, by a few degrees and a tenth of its colour at
/// most. `turned` is by how many degrees one step of the hue turns it.
pub(super) fn skin(skin: Skin, turned: f64) -> ColorRange {
    let dark = 1.0 - smooth((skin.light - 0.45) / 0.2);
    let turn = if skin.hue < GOLDEN {
        (0.4 * (GOLDEN - skin.hue)).min(8.0)
    } else {
        -(0.3 * (skin.hue - SALLOW)).clamp(0.0, 3.0)
    };
    // Light skin is pale and dark skin rich, but neither is grey.
    let saturation = skin.chroma / skin.light;
    let (least, most) = (0.08 + 0.05 * dark, 0.13 + 0.07 * dark);
    let stronger = (saturation.clamp(least, most) / saturation - 1.0).clamp(-0.12, 0.12) + 0.08 * dark;
    // Light skin glows a little. Dark skin stays as dark as it is.
    let glow = (1.0 - dark) * (1.0 - smooth((skin.light - 0.74) / 0.12));
    ColorRange {
        hue: (skin.sure * turn / turned.max(0.05)).clamp(-25.0, 40.0),
        saturation: 100.0 * skin.sure * stronger,
        luminance: 9.0 * skin.sure * glow,
    }
}
