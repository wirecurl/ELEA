//! Editing photos: their turn, crop, light and colour, without a store, a network or a file. The desktop app and the
//! phone share it, so both find the settings the server would.

mod close_up;
mod colour;
mod darkroom;
mod draft;
pub mod draw;
mod editor;
mod eye_tool;
mod history;
mod improvements;
mod light;
mod looks;
pub mod masks;
mod photo_part;
mod picture;
mod raster;
mod recent;
pub mod refine;
mod settings;
pub mod spot_shape;
mod spot_tool;
mod spots;
pub mod stroke;

pub use close_up::Excerpt;
pub use colour::{Channel, ColorPart, Colour, Section, Setting};
pub use darkroom::{Coverages, Darkroom, Development};
pub use draft::{Draft, Grip, Ratio, Rect, Size, Tilt};
pub use editor::{CopiedColour, Editor, EditorState, EditorStep, Finish, Levelling, MaskHold, SpotPart, steps_of};
pub use elea_color::Unpicked;
pub use elea_level::{Level, level};
pub use elea_retouch::Area;
pub use elea_retouch::MAX_EYES;
pub use eye_tool::{EyeAnswer, EyeMark, EyeMarks, EyeNotice, EyeTask, EyeTool};
pub use history::{Phrase, Stage, StyleWords, Version, Words, history_of, versions, words_of};
pub use improvements::{
    ForWhom, Improved, Improvement, Laid, Somebody, Unsuited, for_whom, improvement_in, starts_on_sky,
    starts_on_subject, with_improvement,
};
pub use light::{Lighting, Sensor, SensorLight};
pub use looks::{Fitting, FittingProblem, Ground, Offer, Preset, Presets, Sitting, without_exposure};
pub use photo_part::PhotoPart;
pub use picture::{Edits, Picture, file_size};
pub use raster::{Image, SizeMismatch, bounded, raster, scaled};
pub use recent::Recent;
pub use settings::Settings;
pub use spot_tool::{SpotAnswer, SpotMarks, SpotNotice, SpotSearch, SpotTool, SpotTrail, Under};
pub use spots::{Retouching, retouch};
