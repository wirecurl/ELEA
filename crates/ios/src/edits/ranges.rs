//! What of a mask its ranges of brightness and colour leave.

use std::sync::Arc;

use elea_library::{BrightnessRange, Mask, MaskHold, NEW_TOLERANCE, TintRange, masks, swatch};

use super::editor::{PhotoEditor, lock};
use super::pick::Picking;

/// How bright the photo is where a mask is, from 0 to 100, or everywhere but there.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskRange {
    pub low: f64,
    pub high: f64,
    pub is_inverted: bool,
}

impl From<BrightnessRange> for MaskRange {
    fn from(BrightnessRange { low, high, inverted }: BrightnessRange) -> Self {
        Self { low, high, is_inverted: inverted }
    }
}

/// Which colour the photo has where a mask is, or everywhere but there.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct MaskTint {
    /// What to show for it.
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    /// How different other colours may be, 0 to 100.
    pub tolerance: f64,
    pub is_inverted: bool,
}

impl From<TintRange> for MaskTint {
    fn from(range: TintRange) -> Self {
        let [red, green, blue] = swatch(range);
        Self { red, green, blue, tolerance: range.tolerance, is_inverted: range.inverted }
    }
}

/// The tolerance a colour begins with.
#[uniffi::export]
pub fn usual_tolerance() -> f64 {
    NEW_TOLERANCE
}

#[uniffi::export]
impl PhotoEditor {
    /// Whether the server draws masks that are left in a colour.
    pub fn draws_tints(&self) -> bool {
        self.library.account().is_some_and(|account| account.draws_mask_colours())
    }

    /// Leaves a mask only where the photo is so bright, from 0 to 100, or everywhere but there if it was so. Until
    /// [`Self::let_go`] all of it is one step.
    pub fn set_mask_range(&self, index: u32, low: f64, high: f64) {
        self.change_range(index, Some(MaskHold::Brightness), |mask| masks::with_brightness(mask, low, high));
    }

    pub fn invert_mask_range(&self, index: u32) {
        self.change_range(index, None, |mask| {
            let brightness = mask.brightness.map(|range| BrightnessRange { inverted: !range.inverted, ..range });
            Mask { brightness, ..mask }
        });
    }

    /// Leaves a mask however bright the photo is.
    pub fn clear_mask_range(&self, index: u32) {
        self.change_range(index, None, |mask| Mask { brightness: None, ..mask });
    }

    /// Leaves a mask only where the photo has the colour of a place in what the crop leaves of it, as tolerant as before, or
    /// everywhere but there if it was so.
    pub fn pick_mask_tint(&self, index: u32, x: f64, y: f64) -> Picking {
        let (at, room) = (self.in_frame(x, y), Arc::clone(&lock(&self.negative).room));
        lock(&self.editor).pick_tint(&room, index as usize, at).into()
    }

    /// Until [`Self::let_go`] all of it is one step.
    pub fn set_mask_tolerance(&self, index: u32, tolerance: f64) {
        self.change_range(index, Some(MaskHold::Tolerance), |mask| masks::with_tolerance(mask, tolerance));
    }

    pub fn invert_mask_tint(&self, index: u32) {
        self.change_range(index, None, |mask| {
            let color = mask.color.map(|range| TintRange { inverted: !range.inverted, ..range });
            Mask { color, ..mask }
        });
    }

    /// Leaves a mask whatever colour the photo has.
    pub fn clear_mask_tint(&self, index: u32) {
        self.change_range(index, None, |mask| Mask { color: None, ..mask });
    }
}

impl PhotoEditor {
    fn change_range(&self, index: u32, hold: Option<MaskHold>, change: impl FnOnce(Mask) -> Mask) {
        lock(&self.editor).change_mask(index as usize, hold, change);
    }
}
