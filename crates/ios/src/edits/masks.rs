//! Masks as the graphics chip draws them.

use std::sync::Arc;

use elea_color::{Coverage, MaskLayer, SubjectMap};
use elea_library::Development as Developed;

use super::negative::{Table, Texels, count, texels};

/// A mask that changes something.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Layer {
    /// What becomes of each colour where all of the mask is.
    pub table: Table,
    /// As that of a [`Development`](super::Development).
    pub relight: Option<Table>,
    pub cover: Arc<Cover>,
    /// What the server found in the photo that it is of.
    pub subject: Option<Arc<Found>>,
    pub brightness: Option<BrightnessLeft>,
    pub tints: Option<TintsLeft>,
    /// What it adds to texture, clarity, dehazing and exposure of the photo.
    pub more: Vec<f32>,
}

/// The brightness a mask is left in.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct BrightnessLeft {
    /// 0 to 1.
    pub low: f32,
    pub high: f32,
    /// Whether it is left in all but that.
    pub is_inverted: bool,
}

/// The colours a mask is left in.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TintsLeft {
    /// Two rows of three, which take a tint and 1 to where the colours are within 1 of the middle and fade up to 2.
    pub rows: Vec<f32>,
    pub is_inverted: bool,
}

/// How much of a mask is where, without what its ranges leave of it. It is the same one as long as it stays so.
#[derive(Debug, uniffi::Object)]
pub struct Cover(Arc<Coverage>);

/// The edges of something the server found in a photo. It is the same one as long as the photo is.
#[derive(Debug, uniffi::Object)]
pub struct Found(Arc<SubjectMap>);

/// Cells in rows, each two bytes: how much of the mask there is with nothing of its subject and with all of it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Cells {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[uniffi::export]
impl Cover {
    /// Whether `other` is of the same cells. Quick, and false for some that only look alike.
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn cells(&self) -> Cells {
        let ((width, height), [none, all]) = (self.0.size(), self.0.ends());
        let bytes = none.iter().zip(all).flat_map(|(none, all)| [*none, *all]).collect();
        Cells { width: count(width), height: count(height), bytes }
    }
}

#[uniffi::export]
impl Found {
    /// As that of a [`Cover`].
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// What takes the roots of the light of a pixel and 1 to how much of it a pixel is.
    pub fn edges(&self) -> Texels {
        texels(self.0.size(), self.0.texels().iter().copied())
    }
}

pub(super) fn layers(developed: &Developed) -> Vec<Layer> {
    developed.masks().iter().zip(developed.mask_amounts()).map(|(mask, more)| layer(mask, more)).collect()
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
fn layer(mask: &MaskLayer, more: [f64; 4]) -> Layer {
    let ([low, high], rows) = (mask.range(), mask.tints());
    let [range, tints] = mask.inverted_ranges();
    Layer {
        table: mask.lut().into(),
        relight: mask.relight().map(Table::from),
        cover: Arc::new(Cover(Arc::clone(mask.coverage()))),
        subject: mask.coverage().subject().map(|map| Arc::new(Found(Arc::clone(map)))),
        brightness: (range || low > 0.0 || high < 1.0).then_some(BrightnessLeft { low, high, is_inverted: range }),
        tints: rows
            .iter()
            .flatten()
            .any(|number| *number != 0.0)
            .then(|| TintsLeft { rows: rows.as_flattened().to_vec(), is_inverted: tints }),
        more: more.map(|amount| amount as f32).to_vec(),
    }
}
