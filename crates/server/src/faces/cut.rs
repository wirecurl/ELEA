//! Cutting a face out of a photo, for lists of people.

use std::fs::File;
use std::io::{self, BufReader, Write as _};
use std::path::Path;

use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageError};

use super::{Area, Turn};

/// The side of a cut-out in pixels: twice the largest size the apps show a face at.
const SIDE: u32 = 256;
/// How much larger the cut-out is than the box around the face, which ends at the forehead and the chin.
const ROOM: f64 = 1.7;
const QUALITY: u8 = 85;

#[derive(Debug)]
pub enum CutError {
    /// The photo is not there.
    Missing,
    Image(ImageError),
    Io(io::Error),
}

impl std::fmt::Display for CutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("the photo is missing"),
            Self::Image(error) => write!(f, "cannot read the photo: {error}"),
            Self::Io(error) => write!(f, "cannot write the face: {error}"),
        }
    }
}

impl std::error::Error for CutError {}

impl From<io::Error> for CutError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Writes the face at `area` of the JPEG at `preview`, turned by `turn`, to `target`, whose directory is created.
/// Blocks.
pub fn cut_out(preview: &Path, area: Area, turn: Turn, target: &Path) -> Result<(), CutError> {
    let file = match File::open(preview) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(CutError::Missing),
        Err(error) => return Err(error.into()),
    };
    let decoder = JpegDecoder::new(BufReader::new(file)).map_err(CutError::Image)?;
    let photo = DynamicImage::from_decoder(decoder).map_err(CutError::Image)?;
    let (left, top, side) = square(area, photo.dimensions());
    let face = photo.crop_imm(left, top, side, side).resize_exact(SIDE, SIDE, FilterType::CatmullRom);
    let face = if turn.mirrored { face.fliph() } else { face };
    let face = match turn.quarters {
        1 => face.rotate90(),
        2 => face.rotate180(),
        3 => face.rotate270(),
        _ => face,
    }
    .into_rgb8();
    let dir = target.parent().ok_or_else(|| io::Error::other("the target has no directory"))?;
    std::fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    face.write_with_encoder(JpegEncoder::new_with_quality(&mut staged, QUALITY)).map_err(CutError::Image)?;
    staged.flush()?;
    staged.persist(target).map_err(|error| error.error)?;
    Ok(())
}

/// The square around the face, as large as the photo allows and moved inside it: its left and top edge and its side.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "every value is clamped to the size of the photo"
)]
fn square(area: Area, (width, height): (u32, u32)) -> (u32, u32, u32) {
    let (photo_width, photo_height) = (f64::from(width), f64::from(height));
    let face = (area.width * photo_width).max(area.height * photo_height);
    let side = (face * ROOM).clamp(1.0, photo_width.min(photo_height).max(1.0));
    let at = |start: f64, length: f64, photo: f64| {
        ((start + length / 2.0) * photo - side / 2.0).clamp(0.0, (photo - side).max(0.0))
    };
    let (left, top) = (at(area.left, area.width, photo_width), at(area.top, area.height, photo_height));
    let side = (side.round() as u32).max(1);
    ((left as u32).min(width.saturating_sub(side)), (top as u32).min(height.saturating_sub(side)), side)
}

#[cfg(test)]
mod tests {
    use super::{Area, CutError, SIDE, Turn, cut_out, square};
    use crate::testing::fixtures;

    #[test]
    fn the_square_has_room_around_the_face_and_stays_inside_the_photo() {
        let area = |left, top, width, height| Area { left, top, width, height };
        assert_eq!(square(area(0.4, 0.4, 0.1, 0.2), (1000, 1000)), (280, 330, 340));
        assert_eq!(square(area(0.0, 0.0, 0.1, 0.1), (1000, 1000)), (0, 0, 170));
        assert_eq!(square(area(0.9, 0.95, 0.1, 0.1), (1000, 1000)), (830, 830, 170));
        assert_eq!(square(area(-0.1, 0.1, 1.2, 0.8), (400, 300)), (50, 0, 300));
        assert_eq!(square(area(0.5, 0.5, 0.0, 0.0), (1, 1)), (0, 0, 1));
    }

    #[test]
    fn cuts_the_face_out_of_the_photo() {
        let dir = tempfile::tempdir().expect("directory");
        let photo = fixtures::faces(dir.path(), "photo.jpg", &["red"], 0);
        let target = dir.path().join("faces/face.jpg");
        let area = Area { left: 32.0 / 480.0, top: 64.0 / 240.0, width: 64.0 / 480.0, height: 64.0 / 240.0 };

        cut_out(&photo, area, Turn::default(), &target).expect("cut out");

        let face = image::open(&target).expect("a picture").into_rgb8();
        assert_eq!(face.dimensions(), (SIDE, SIDE));
        let (centre, corner) = (face.get_pixel(SIDE / 2, SIDE / 2), face.get_pixel(2, 2));
        assert!(centre[0] > 200 && centre[1] < 60, "{centre:?}");
        assert!(corner[0] < 60, "{corner:?}");
        assert_eq!(std::fs::read_dir(dir.path().join("faces")).expect("faces").count(), 1, "nothing is left beside it");
    }

    #[test]
    fn a_face_is_turned_as_the_edit_of_its_photo_turns_it() {
        let dir = tempfile::tempdir().expect("directory");
        let (photo, target) = (dir.path().join("photo.jpg"), dir.path().join("face.jpg"));
        // Red in the top left quarter alone.
        let picture =
            image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([if x < 32 && y < 32 { 255 } else { 0 }, 0, 0]));
        picture.save(&photo).expect("a photo");
        let area = Area { left: 0.0, top: 0.0, width: 1.0, height: 1.0 };
        for (mirrored, quarters, red) in [
            (false, 0, (0, 0)),
            (false, 1, (1, 0)),
            (false, 2, (1, 1)),
            (false, 3, (0, 1)),
            (true, 0, (1, 0)),
            (true, 1, (1, 1)),
        ] {
            cut_out(&photo, area, Turn { mirrored, quarters }, &target).expect("cut out");

            let face = image::open(&target).expect("a picture").into_rgb8();
            for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let level = face.get_pixel(SIDE / 4 + x * SIDE / 2, SIDE / 4 + y * SIDE / 2)[0];
                assert_eq!(level > 128, (x, y) == red, "{mirrored} {quarters} {x} {y}: {level}");
            }
        }
    }

    #[test]
    fn a_missing_or_broken_photo_makes_no_face() {
        let dir = tempfile::tempdir().expect("directory");
        let (photo, target) = (dir.path().join("photo.jpg"), dir.path().join("face.jpg"));
        let area = Area { left: 0.1, top: 0.1, width: 0.1, height: 0.1 };
        assert!(matches!(cut_out(&photo, area, Turn::default(), &target), Err(CutError::Missing)));
        std::fs::write(&photo, b"not a jpeg").expect("written");
        assert!(matches!(cut_out(&photo, area, Turn::default(), &target), Err(CutError::Image(_))));
        assert!(!target.exists());
    }
}
