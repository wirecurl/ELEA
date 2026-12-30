//! Finding out how the picture a camera showed lies on the light its sensor saw.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use elea_align::{EDGE, Ranks, Warp, align};

use crate::Media;
use crate::confine::Reach;
use crate::edit::blocking;
use crate::error::Error;
use crate::files::vips_input;
use crate::metadata::Orientation;
use crate::raster::{HEADER, Raster};
use crate::raw::Developed;
use crate::render::VIPS_TIMEOUT;

impl Media {
    /// How `shown`, the picture of a camera file, lies on `picture`, what [`Media::develop`] made of its sensor data once
    /// that is upright. `None` if the two do not belong together or show too little to tell.
    pub async fn align(&self, shown: &Path, picture: &Path, developed: &Developed) -> Result<Option<Warp>, Error> {
        let edge = EDGE.to_string();
        let shown = self.pixels(shown, &[&edge, "--size", "down", "--export-profile", "srgb"]).await?;
        let work = self.work_dir()?;
        let small = work.path().join("small.v");
        let scale = (f64::from(EDGE) / f64::from(developed.width.max(developed.height))).min(1.0);
        let args: [OsString; 4] =
            ["resize".into(), vips_input(picture)?, small.clone().into(), scale.to_string().into()];
        self.vips(&args, Reach { read: &[picture], work: Some(work.path()) }, VIPS_TIMEOUT).await?;
        let (orientation, threads) = (developed.orientation, self.limits.threads_per_job);
        blocking(move || {
            let brightness: Vec<u16> = shown.grey().into_iter().map(|grey| u16::from(grey) * 257).collect();
            let shown = Ranks::of(shown.width, &brightness);
            let (width, brightness) = brightness_of(&small)?;
            let (width, brightness) = upright(width, &brightness, orientation);
            Ok(align(&shown, &Ranks::of(width, &brightness), threads))
        })
        .await
    }
}

/// Of a picture of three channels of 16 bits, and how wide it is.
fn brightness_of(picture: &Path) -> Result<(usize, Vec<u16>), Error> {
    let raster = Raster::read(picture)?;
    let size = usize::try_from(raster.row() * u64::from(raster.height)).map_err(io::Error::other)?;
    let mut bytes = vec![0; size];
    File::open(picture)?.read_exact_at(&mut bytes, HEADER)?;
    let (values, _) = bytes.as_chunks::<2>();
    let brightness = values.as_chunks::<3>().0.iter().map(|pixel| {
        let [red, green, blue] = pixel.map(|value| u32::from(u16::from_ne_bytes(value)));
        u16::try_from((3 * red + 6 * green + blue) / 10).unwrap_or(u16::MAX)
    });
    Ok((usize::try_from(raster.width).map_err(io::Error::other)?, brightness.collect()))
}

/// Turns the pixels of a picture the way it is shown, and tells how wide it is then.
fn upright(width: usize, pixels: &[u16], orientation: Orientation) -> (usize, Vec<u16>) {
    use Orientation::{FlipHorizontal, FlipVertical, Normal, Rotate90, Rotate180, Rotate270, Transpose, Transverse};
    let height = pixels.len() / width;
    let turned = matches!(orientation, Transpose | Rotate90 | Transverse | Rotate270);
    let (columns, rows) = if turned { (height, width) } else { (width, height) };
    let from = |column: usize, row: usize| {
        let (right, low) = (width - 1, height - 1);
        let (x, y) = match orientation {
            Normal => (column, row),
            FlipHorizontal => (right - column, row),
            Rotate180 => (right - column, low - row),
            FlipVertical => (column, low - row),
            Transpose => (row, column),
            Rotate90 => (row, low - column),
            Transverse => (right - row, low - column),
            Rotate270 => (right - row, column),
        };
        pixels[y * width + x]
    };
    (
        columns,
        (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row))).map(|(x, y)| from(x, y)).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_turned_as_exif_says() {
        let lying = [1, 2, 3, 4, 5, 6];
        let turned: [(u64, usize, [u16; 6]); 8] = [
            (1, 3, [1, 2, 3, 4, 5, 6]),
            (2, 3, [3, 2, 1, 6, 5, 4]),
            (3, 3, [6, 5, 4, 3, 2, 1]),
            (4, 3, [4, 5, 6, 1, 2, 3]),
            (5, 2, [1, 4, 2, 5, 3, 6]),
            (6, 2, [4, 1, 5, 2, 6, 3]),
            (7, 2, [6, 3, 5, 2, 4, 1]),
            (8, 2, [3, 6, 2, 5, 1, 4]),
        ];
        for (value, width, pixels) in turned {
            let orientation = Orientation::from_exif(value).expect("one of the eight");
            assert_eq!(upright(3, &lying, orientation), (width, pixels.to_vec()), "{value}");
        }
    }
}
