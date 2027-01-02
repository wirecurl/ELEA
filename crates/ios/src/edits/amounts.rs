use elea_library::{ColorPart, MAX_TILT, Setting, Tilt};
use elea_protocol::{MAX_STRAIGHTEN, PERSPECTIVE_SINCE};

use super::editor::{PhotoEditor, lock};

/// Hues whose colours are changed apart from the others, in the order of the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ColourRange {
    Red,
    Orange,
    Yellow,
    Green,
    Aqua,
    Blue,
    Purple,
    Magenta,
}

impl ColourRange {
    pub(super) const ALL: [Self; 8] =
        [Self::Red, Self::Orange, Self::Yellow, Self::Green, Self::Aqua, Self::Blue, Self::Purple, Self::Magenta];
}

/// What gets a colour of its own, in the order of the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Tone {
    Shadows,
    Midtones,
    Highlights,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ColourPart {
    Hue,
    Saturation,
    Luminance,
}

impl From<ColourPart> for ColorPart {
    fn from(part: ColourPart) -> Self {
        match part {
            ColourPart::Hue => Self::Hue,
            ColourPart::Saturation => Self::Saturation,
            ColourPart::Luminance => Self::Luminance,
        }
    }
}

/// A number of an edit that has a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Amount {
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    EvenLight,
    Temperature,
    Tint,
    Vibrance,
    Saturation,
    Range {
        range: ColourRange,
        part: ColourPart,
    },
    Tone {
        tone: Tone,
        part: ColourPart,
    },
    /// Above 0 more tones count as light, below 0 more as dark.
    Balance,
    /// How far the tones run into each other.
    Blending,
    Texture,
    Clarity,
    Dehaze,
    Sharpness,
    /// In pixels of the file.
    SharpnessRadius,
    /// How far it leaves smooth areas alone.
    SharpnessProtection,
    Noise,
    ColourNoise,
    /// Below 0 the corners get darker, above 0 brighter.
    Vignette,
    VignetteMidpoint,
    VignetteFeather,
    VignetteRoundness,
    Grain,
    GrainSize,
    GrainRoughness,
    /// In degrees, clockwise.
    Straighten,
    /// The perspective of the photo as it is seen, however it is turned.
    Vertical,
    Horizontal,
}

pub(super) enum Place {
    Colour(Setting),
    Straighten,
    Tilt(Tilt),
}

impl From<Amount> for Place {
    fn from(amount: Amount) -> Self {
        let setting = match amount {
            Amount::Exposure => Setting::Exposure,
            Amount::Contrast => Setting::Contrast,
            Amount::Highlights => Setting::Highlights,
            Amount::Shadows => Setting::Shadows,
            Amount::Whites => Setting::Whites,
            Amount::Blacks => Setting::Blacks,
            Amount::EvenLight => Setting::EvenLight,
            Amount::Temperature => Setting::Temperature,
            Amount::Tint => Setting::Tint,
            Amount::Vibrance => Setting::Vibrance,
            Amount::Saturation => Setting::Saturation,
            Amount::Range { range, part } => Setting::Range(range as usize, part.into()),
            Amount::Tone { tone, part } => Setting::Tone(tone as usize, part.into()),
            Amount::Balance => Setting::Balance,
            Amount::Blending => Setting::Blending,
            Amount::Texture => Setting::Texture,
            Amount::Clarity => Setting::Clarity,
            Amount::Dehaze => Setting::Dehaze,
            Amount::Sharpness => Setting::Sharpness,
            Amount::SharpnessRadius => Setting::SharpnessRadius,
            Amount::SharpnessProtection => Setting::SharpnessProtection,
            Amount::Noise => Setting::Noise,
            Amount::ColourNoise => Setting::ColorNoise,
            Amount::Vignette => Setting::Vignette,
            Amount::VignetteMidpoint => Setting::VignetteMidpoint,
            Amount::VignetteFeather => Setting::VignetteFeather,
            Amount::VignetteRoundness => Setting::VignetteRoundness,
            Amount::Grain => Setting::Grain,
            Amount::GrainSize => Setting::GrainSize,
            Amount::GrainRoughness => Setting::GrainRoughness,
            Amount::Straighten => return Self::Straighten,
            Amount::Vertical => return Self::Tilt(Tilt::Vertical),
            Amount::Horizontal => return Self::Tilt(Tilt::Horizontal),
        };
        Self::Colour(setting)
    }
}

/// From which level of editing on a server draws grain.
const GRAIN_SINCE: u32 = 2;

/// From which on it takes noise from photos and makes them sharper.
const REFINING_SINCE: u32 = 6;

/// How far a slider goes, and how.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Scale {
    pub least: f64,
    pub greatest: f64,
    /// Where it changes nothing.
    pub neutral: f64,
    /// The least that it changes.
    pub step: f64,
    /// From one place that a finger feels to the next, counted from 0: that it moves, and no humming.
    pub mark: f64,
}

#[uniffi::export]
pub fn scale_of(amount: Amount) -> Scale {
    let (step, mark) = match amount {
        // In stops.
        Amount::Exposure => (0.05, 0.25),
        Amount::SharpnessRadius => (0.1, 0.5),
        // A mark for each degree.
        Amount::Straighten => (0.1, 1.0),
        // All the way round.
        Amount::Tone { part: ColourPart::Hue, .. } => (1.0, 15.0),
        _ => (1.0, 5.0),
    };
    let even = |greatest: f64| (-greatest, greatest, 0.0);
    let (least, greatest, neutral) = match amount.into() {
        Place::Colour(setting) => {
            let (least, greatest) = setting.limits();
            (least, greatest, setting.neutral())
        }
        Place::Straighten => even(MAX_STRAIGHTEN),
        Place::Tilt(_) => even(MAX_TILT),
    };
    Scale { least, greatest, neutral, step, mark }
}

#[uniffi::export]
impl PhotoEditor {
    pub fn amount(&self, amount: Amount) -> f64 {
        let editor = lock(&self.editor);
        match amount.into() {
            Place::Colour(setting) => editor.amount(setting),
            Place::Straighten => editor.state().straighten,
            Place::Tilt(Tilt::Vertical) => editor.state().tilt.vertical,
            Place::Tilt(Tilt::Horizontal) => editor.state().tilt.horizontal,
        }
    }

    /// Whether the server draws what a number changes, without which it is not to be changed. What the edit has of it
    /// stays.
    pub fn draws(&self, amount: Amount) -> bool {
        let since = match amount {
            Amount::Vertical | Amount::Horizontal => PERSPECTIVE_SINCE,
            Amount::Sharpness
            | Amount::SharpnessRadius
            | Amount::SharpnessProtection
            | Amount::Noise
            | Amount::ColourNoise => REFINING_SINCE,
            Amount::Grain | Amount::GrainSize | Amount::GrainRoughness => GRAIN_SINCE,
            _ => return true,
        };
        self.library.account().is_some_and(|account| account.editing >= since)
    }

    /// Sets a number, or as far towards it as its slider goes and the photo is large enough for. Until [`Self::let_go`]
    /// all of it is one step.
    pub fn set_amount(&self, amount: Amount, value: f64) {
        let mut editor = lock(&self.editor);
        match amount.into() {
            Place::Colour(setting) => editor.set_amount(setting, value),
            Place::Straighten => editor.straighten(value),
            Place::Tilt(way) => editor.tilt(way, value),
        }
    }
}
