use elea_library::{ColorPart, MAX_TILT, Setting, Tilt};
use elea_protocol::MAX_STRAIGHTEN;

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
    /// In degrees, clockwise.
    Straighten,
    /// The perspective of the photo as it is seen, however it is turned.
    Vertical,
    Horizontal,
}

enum Place {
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
            Amount::Straighten => return Self::Straighten,
            Amount::Vertical => return Self::Tilt(Tilt::Vertical),
            Amount::Horizontal => return Self::Tilt(Tilt::Horizontal),
        };
        Self::Colour(setting)
    }
}

/// How far a slider goes.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Scale {
    pub least: f64,
    pub greatest: f64,
    /// Where it changes nothing.
    pub neutral: f64,
}

#[uniffi::export]
pub fn scale_of(amount: Amount) -> Scale {
    let even = |greatest: f64| Scale { least: -greatest, greatest, neutral: 0.0 };
    match amount.into() {
        Place::Colour(setting) => {
            let (least, greatest) = setting.limits();
            Scale { least, greatest, neutral: setting.neutral() }
        }
        Place::Straighten => even(MAX_STRAIGHTEN),
        Place::Tilt(_) => even(MAX_TILT),
    }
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
