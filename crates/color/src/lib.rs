//! What the light and colour settings of a photo do to a pixel, the same on every client.
//!
//! A pixel goes through these steps. Its numbers are linear light with the primaries of `ProPhoto` RGB and the white
//! of D65, which hold every colour of sRGB and Display P3; `encoded` means through the curve of sRGB.
//!
//! 1. Exposure and white balance multiply light. What rises above white is rolled off instead of cut. With a
//!    [`process`](elea_protocol::Adjustments::process) of 2 exposure comes before that and changes the light in front of
//!    the camera instead: the curve of a usual one is undone for it and gone through again.
//! 2. Whites, blacks, highlights, shadows, contrast and the master curve bend one curve over encoded values. The
//!    largest and the smallest channel follow it and the middle one keeps its place between them, so hues stay.
//! 3. The curves of the channels bend each encoded channel on its own.
//! 4. Colour ranges, vibrance, saturation and grading work in Oklab, where equal steps look equal and grey is 0.
//! 5. A look is drawn over the result: a built-in one is a set of these settings, an imported one a table over encoded
//!    sRGB. Its strength mixes it with the picture before it.
//! 6. Colours the photo's own space cannot show move towards the grey of the same brightness until it can.
//!
//! Before these steps [`LocalLight`] may take away haze, even out the light of areas and make the differences within them
//! stronger, by what is around a pixel. After them [`Corners`] may darken the corners of what the crop leaves,
//! and [`Grains`] may lie over it.
//!
//! A [`Mask`](elea_protocol::Mask) gives a part of the photo these steps with further settings of its own. [`Coverage`]
//! tells how much of it is where, [`BrightnessMap`] and [`TintMap`] where its ranges of brightness and colour leave it, and
//! [`LocalLight`] lays it on the photo.
//!
//! What a sensor saw is taken to the colours of a screen by [`SensorColors`] first and may then get the light its camera
//! gave the small picture in the file, by a [`CameraCurve`], or as much as a [`WhiteSurvey`] says. That belongs to drawing
//! the photo, not to its settings, and only what develops RAWs does it.
//!
//! [`Develop`] is that function. Nobody runs it for each pixel: [`Lut`] samples it once and every client only looks
//! pixels up. `cases.json` beside this crate's manifest holds settings with what they make of single colours, to test
//! another implementation against.
//!
//! For a camera file whose sensor data was developed, [`Relight`] tells what white balance and a darker exposure make of
//! the light itself, and [`LocalLight`] changes the camera's picture by it. A [`Rendering`] learns from the photo what the
//! camera made of its light, and a [`FullMap`] guesses the light where the sensor was full.
//!
//! [`fitted`] and [`corrected`] choose settings for one photo by what this function would make of it, and a [`Patch`] of it
//! tells what somebody tapped.

mod base;
mod brighten;
mod brightness;
mod camera;
mod color;
mod cube;
mod curve;
mod detail;
mod develop;
mod even;
mod exposure;
mod fit;
mod grain;
mod grid;
mod local;
mod looks;
mod lut;
mod mask;
mod pick;
mod raw;
mod roots;
mod sensor;
mod share;
mod sky;
mod space;
mod subject;
mod surroundings;
mod tint;
mod vignette;

pub use base::{Base, asks_for_light, leave_light};
pub use brighten::WhiteSurvey;
pub use brightness::{BrightnessMap, BrightnessSurvey};
pub use camera::{CameraCurve, ToneSurvey, Tones};
pub use color::Aim;
pub use cube::{Cube, CubeError, MAX_CUBE_SIZE, MAX_CUBE_TEXT};
pub use curve::Spline;
pub use detail::{DetailMap, DetailSurvey, Fine};
pub use develop::{Develop, UnknownLook};
pub use even::{LightMap, Survey};
pub use fit::{Picture, corrected, fitted, with_style};
pub use grain::{GrainPattern, Grains};
pub use local::{LocalLight, Maps, Needs};
pub use looks::{built_in_look_keys, built_in_looks};
pub use lut::Lut;
pub use mask::{Coverage, MaskLayer, NotDrawn};
pub use pick::{NEW_TOLERANCE, Patch, Unpicked};
pub use raw::{Areas, FullMap, FullSurvey, MOST_LIGHT, Miss, Relight, Rendering, Sample, beside_light, coded, uncoded};
pub use sensor::SensorColors;
pub use share::shared;
pub use sky::SkyTones;
pub use space::Space;
pub use subject::{Edges, MissingSubject, Subject, SubjectMap, SubjectSurvey};
pub use surroundings::{SubjectTones, Surroundings};
pub use tint::{TintMap, TintSurvey, Tints, swatch};
pub use vignette::{Corners, Shape};
