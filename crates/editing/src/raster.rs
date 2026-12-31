//! Decoded pixels.

use image::{DynamicImage, RgbaImage};

/// Decoded pixels, RGBA with 8 bits per channel and no padding between rows.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the photo has another size than its pixels")]
pub struct SizeMismatch;

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height)
    }
}

impl From<RgbaImage> for Image {
    fn from(picture: RgbaImage) -> Self {
        Self { width: picture.width(), height: picture.height(), pixels: picture.into_raw() }
    }
}

impl From<DynamicImage> for Image {
    fn from(picture: DynamicImage) -> Self {
        picture.into_rgba8().into()
    }
}

/// An image scaled down as by [`scaled`].
pub fn bounded(image: Image, bound: Option<u32>) -> Result<Image, SizeMismatch> {
    Ok(scaled(raster(image)?.into(), bound).into())
}

/// Scales an image down so that neither side exceeds `bound`.
#[must_use]
pub fn scaled(image: DynamicImage, bound: Option<u32>) -> DynamicImage {
    match bound {
        Some(bound) if image.width() > bound || image.height() > bound => image.thumbnail(bound, bound),
        _ => image,
    }
}

/// A copy no larger than `side`.
pub(crate) fn shrunk(picture: &Image, side: u32) -> Image {
    // It has as many pixels as its size says, or there would be none to shrink.
    bounded(picture.clone(), Some(side)).unwrap_or_else(|_| picture.clone())
}

pub fn raster(image: Image) -> Result<RgbaImage, SizeMismatch> {
    RgbaImage::from_raw(image.width, image.height, image.pixels).ok_or(SizeMismatch)
}
