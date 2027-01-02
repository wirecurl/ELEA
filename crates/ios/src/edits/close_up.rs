//! A photo in more pixels than the picture it is edited on has, for when it is enlarged.

use elea_detail::{Amounts, Detail};
use elea_editing::{Area, refine};
use elea_library::FullSize;

use super::PhotoEditor;
use crate::Problem;

/// Whole pixels of a picture, up to but without `right` and `bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct PixelArea {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl From<PixelArea> for Area {
    fn from(PixelArea { left, top, right, bottom }: PixelArea) -> Self {
        Self { left, top, right, bottom }
    }
}

impl From<Area> for PixelArea {
    fn from(Area { left, top, right, bottom }: Area) -> Self {
        Self { left, top, right, bottom }
    }
}

/// The file of a photo without its edit.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Unedited {
    File {
        bytes: Vec<u8>,
    },
    /// The server is making it: it can be asked for again in a moment.
    Making,
}

/// How sharp an edit makes a photo and how much noise it takes from it.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Refinement {
    pub sharpness: f64,
    pub radius: f64,
    pub protection: f64,
    pub noise: f64,
    pub colour_noise: f64,
}

impl Refinement {
    /// `None` when that is nothing.
    pub(super) fn of(amounts: Amounts) -> Option<Self> {
        let Amounts { sharpness, radius, protection, noise, color_noise } = amounts;
        Detail::new(&amounts, 1.0)?;
        Some(Self { sharpness, radius, protection, noise, colour_noise: color_noise })
    }

    fn amounts(self) -> Amounts {
        let Self { sharpness, radius, protection, noise, colour_noise } = self;
        Amounts { sharpness, radius, protection, noise, color_noise: colour_noise }
    }
}

#[uniffi::export]
impl PhotoEditor {
    /// All pixels of the photo: the file it was uploaded as if its MIME type is one of `types`, else what the server makes
    /// of that. Fetched unless it is here.
    pub fn unedited(&self, types: Vec<String>) -> Result<Unedited, Problem> {
        match self.library.full_size(self.key, true, &types) {
            Ok(FullSize::File(bytes)) => Ok(Unedited::File { bytes }),
            // The second is never said of a photo without its edit.
            Ok(FullSize::Making | FullSize::NotDrawn) => Ok(Unedited::Making),
            Err(error) => Err(Problem::of(&error, "")),
        }
    }
}

/// What has to be read of a photo to refine a part of it in any way. Its picture has `width` by `height` pixels and is
/// `scale` times as large as its file. `None` for a part that is empty or not all in it.
#[uniffi::export]
pub fn needed_to_refine(part: PixelArea, width: u32, height: u32, scale: f64) -> Option<PixelArea> {
    refine::most_needed(scale, part.into(), (width, height)).map(PixelArea::from)
}

/// Refines a part of a photo from the pixels at `told`, which has all it needs; both are red, green, blue and a byte that
/// does not count. `None` if that is too little. Takes a while.
#[uniffi::export]
pub fn refine_part(
    refinement: Refinement,
    pixels: Vec<u8>,
    told: PixelArea,
    part: PixelArea,
    width: u32,
    height: u32,
    scale: f64,
) -> Option<Vec<u8>> {
    let detail = Detail::new(&refinement.amounts(), scale)?;
    refine::draw(&detail, &pixels, told.into(), part.into(), (width, height))
}
