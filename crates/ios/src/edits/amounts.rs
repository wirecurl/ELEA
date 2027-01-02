use elea_library::Setting;

use super::editor::{PhotoEditor, lock};

/// A number of light and colour that has a slider.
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
}

impl From<Amount> for Setting {
    fn from(amount: Amount) -> Self {
        match amount {
            Amount::Exposure => Self::Exposure,
            Amount::Contrast => Self::Contrast,
            Amount::Highlights => Self::Highlights,
            Amount::Shadows => Self::Shadows,
            Amount::Whites => Self::Whites,
            Amount::Blacks => Self::Blacks,
            Amount::EvenLight => Self::EvenLight,
            Amount::Temperature => Self::Temperature,
            Amount::Tint => Self::Tint,
            Amount::Vibrance => Self::Vibrance,
            Amount::Saturation => Self::Saturation,
        }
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
    let setting = Setting::from(amount);
    let (least, greatest) = setting.limits();
    Scale { least, greatest, neutral: setting.neutral() }
}

#[uniffi::export]
impl PhotoEditor {
    pub fn amount(&self, amount: Amount) -> f64 {
        lock(&self.editor).amount(amount.into())
    }

    /// Sets a number, or as far towards it as its slider goes. Until [`Self::let_go`] all of it is one step.
    pub fn set_amount(&self, amount: Amount, value: f64) {
        lock(&self.editor).set_amount(amount.into(), value);
    }
}
