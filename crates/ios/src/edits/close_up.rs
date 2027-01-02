//! A photo in more pixels than the picture it is edited on has, for when it is enlarged.

use std::sync::Arc;

use elea_detail::{Amounts, Detail};
use elea_editing::{Area, PhotoPart, Retouching, refine};
use elea_library::FullSize;

use super::PhotoEditor;
use crate::Problem;

/// The most pixels of a file to read at once for what spots show, 8 MB.
const AT_ONCE: u64 = 2_000_000;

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

/// The spots and eyes of an edit.
#[derive(Debug, uniffi::Object)]
pub struct Retouch(pub(crate) Retouching);

#[uniffi::export]
impl Retouch {
    pub fn is_same(&self, other: Arc<Self>) -> bool {
        self.0 == other.0
    }
}

/// Some pixels of a file: red, green, blue and a byte that does not count.
#[derive(Debug, Clone, uniffi::Record)]
pub struct ReadPixels {
    pub area: PixelArea,
    pub pixels: Vec<u8>,
}

/// What was read of a photo to show a part of it in more pixels, with the spots and eyes of an edit.
#[derive(Debug, uniffi::Object)]
pub struct CloseUpGround(PhotoPart);

/// Of a photo of `width` by `height` pixels, without spots and eyes yet. `None` when it cannot have these pixels.
#[uniffi::export]
pub fn close_up_ground(read: ReadPixels, width: u32, height: u32) -> Option<Arc<CloseUpGround>> {
    PhotoPart::new(read.pixels, read.area.into(), (width, height)).map(|part| Arc::new(CloseUpGround(part)))
}

#[uniffi::export]
impl CloseUpGround {
    /// What else of the photo has to be read for [`Self::retouched`].
    pub fn needed(&self, retouch: &Retouch) -> Vec<PixelArea> {
        self.0.needed(&retouch.0, AT_ONCE).into_iter().map(PixelArea::from).collect()
    }

    /// The same with these spots and eyes in the place of those it has; `None` if something of what that
    /// [needs](Self::needed) is not among the `others`. Takes a while.
    pub fn retouched(&self, retouch: &Retouch, others: Vec<ReadPixels>) -> Option<Arc<Self>> {
        let others = others.into_iter().map(|ReadPixels { area, pixels }| (area.into(), pixels)).collect();
        self.0.retouched(&retouch.0, others).map(|part| Arc::new(Self(part)))
    }

    /// The pixels of a part of it, refined if they are to be, in which case the picture of the photo is `scale` times as
    /// large as its file and the part has all around it that [takes](needed_to_refine). `None` if it does not have that.
    /// Takes a while.
    pub fn pixels(&self, part: PixelArea, refinement: Option<Refinement>, scale: f64) -> Option<Vec<u8>> {
        let detail = refinement.and_then(|refinement| Detail::new(&refinement.amounts(), scale));
        self.0.pixels(detail.as_ref(), part.into())
    }
}
